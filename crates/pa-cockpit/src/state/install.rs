//! Global operations only use the native adapters. Project scopes hand off to
//! the existing Sync & Diff workflow after an explicit choice.
use super::{Message, os::spawn_blocking_task};
use iced::Task;
use pa_adapters::plugins::{
    self, Inventory, Support,
    plan::{
        self, Plan, Source, Status,
        lifecycle::{self, Operation},
    },
};
use pa_core::{
    InjectionMode,
    PlatformTarget::{self, Antigravity, ClaudeCode, Codex},
};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Install,
    Adopt,
    Manage(Operation),
    Reconcile,
}

impl Intent {
    pub fn label(self) -> &'static str {
        use Operation::*;
        match self {
            Self::Install => "Install",
            Self::Adopt => "Adopt",
            Self::Manage(Enable) => "Enable",
            Self::Manage(Disable) => "Disable",
            Self::Manage(Update) => "Update",
            Self::Manage(Remove) => "Remove",
            Self::Manage(Rollback) => "Rollback",
            Self::Reconcile => "Reconcile",
        }
    }
}

#[derive(Debug)]
pub enum Review {
    Installation(Plan),
    Change(lifecycle::Preview),
    Reconcile(lifecycle::ReconcilePreview),
}

impl Review {
    pub fn approval(&self) -> Option<String> {
        match self {
            Self::Installation(p)
                if p.status == Status::Blocked || p.action == plan::Action::AlreadyManaged =>
            {
                None
            }
            Self::Installation(p) => p.plan_id().ok(),
            Self::Change(p) => p.plan_id().ok(),
            Self::Reconcile(p) => p.plan_id().ok(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    List,
    Preview,
    Apply,
}

#[derive(Debug)]
pub struct Form {
    pub target: PlatformTarget,
    pub mode: Option<InjectionMode>,
    pub intent: Intent,
    pub plugin: String,
    pub source: String,
    pub package: bool,
    pub pending: Option<Pending>,
    pub inventory: Option<Arc<Inventory>>,
    pub result: Option<Result<Arc<Review>, String>>,
    pub verified: bool,
}

impl Form {
    pub(super) fn global_host(
        target: PlatformTarget,
        preference: PlatformTarget,
    ) -> PlatformTarget {
        [target, preference]
            .into_iter()
            .find(|&host| plugins::capabilities(host).inventory == Support::Supported)
            .unwrap_or(Codex)
    }

    pub(crate) fn new(preference: PlatformTarget) -> Self {
        let target = Self::global_host(preference, Codex);
        Self {
            target,
            mode: None,
            intent: Intent::Install,
            plugin: String::new(),
            source: String::new(),
            package: target == Antigravity,
            pending: None,
            inventory: None,
            result: None,
            verified: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Host(PlatformTarget),
    Scope(Option<InjectionMode>),
    Intent(Intent),
    Plugin(String),
    Package(bool),
    Source(String),
    Refresh,
    UseMarketplace,
    Select(usize),
    Preview,
    Apply(String),
    Finished(Result<Arc<Review>, String>),
    Listed(Result<Arc<Inventory>, String>),
}

impl Form {
    pub fn can_list(&self) -> bool {
        self.mode.is_none()
            && self.pending.is_none()
            && plugins::capabilities(self.target).inventory == Support::Supported
    }

    pub fn can_manage(&self) -> bool {
        self.mode.is_none() && plugins::capabilities(self.target).install == Support::Supported
    }

    pub fn ready(&self) -> bool {
        self.can_manage()
            && self.pending.is_none()
            && !self.plugin.trim().is_empty()
            && (matches!(self.intent, Intent::Manage(_) | Intent::Reconcile)
                || !self.source.trim().is_empty())
    }

    pub fn approval(&self) -> Option<String> {
        if self.verified || !self.ready() {
            return None;
        }
        self.result.as_ref()?.as_ref().ok()?.approval()
    }

    fn review(&mut self, approval: Option<String>) -> Task<Message> {
        self.pending = Some(if approval.is_some() {
            Pending::Apply
        } else {
            Pending::Preview
        });
        self.inventory = None;
        let host = self.target;
        let id = self.plugin.trim().to_owned();
        let intent = self.intent;
        let trimmed_source = self.source.trim();
        let source = if self.package {
            Source::Package(crate::config::expand_tilde(trimmed_source))
        } else {
            Source::Marketplace(trimmed_source.to_owned())
        };
        spawn_blocking_task(
            move || match intent {
                Intent::Reconcile => match approval {
                    Some(token) => lifecycle::reconcile_apply(host, &id, &token),
                    None => lifecycle::reconcile_preview(host, &id),
                }
                .map(Review::Reconcile),
                Intent::Manage(op) => match approval {
                    Some(token) => lifecycle::apply(host, &id, op, &token),
                    None => lifecycle::preview(host, &id, op),
                }
                .map(Review::Change),
                Intent::Install | Intent::Adopt => match approval {
                    Some(token) => plan::apply(host, &id, source, intent == Intent::Adopt, &token),
                    None => plan::review(host, &id, source, intent == Intent::Adopt),
                }
                .map(Review::Installation),
            },
            move |result| {
                Message::Install(Action::Finished(
                    result
                        .unwrap_or_else(|| {
                            Err("Operation interrupted. Preview again to check the host.".into())
                        })
                        .map(Arc::new),
                ))
            },
        )
    }

    pub(super) fn sync_host_if_idle(&mut self, target: PlatformTarget) {
        if self.pending.is_none() && self.target != target {
            self.change_host(target);
        }
    }

    fn change_host(&mut self, target: PlatformTarget) {
        self.target = target;
        self.package = target == Antigravity;
        self.source.clear();
        self.inventory = None;
        self.result = None;
        self.verified = false;
        self.intent = Intent::Install;
    }

    pub(super) fn update(&mut self, preference: PlatformTarget, action: Action) -> Task<Message> {
        if let Some(pending) = self.pending {
            match (pending, action) {
                (Pending::Apply | Pending::Preview, Action::Finished(result)) => {
                    self.verified = pending == Pending::Apply && result.is_ok();
                    self.result = Some(result);
                }
                (Pending::List, Action::Listed(result)) => match result {
                    Ok(entries) => self.inventory = Some(entries),
                    Err(reason) => self.result = Some(Err(reason)),
                },
                _ => return Task::none(),
            }
            self.pending = None;
            return Task::none();
        }
        if !self.can_manage()
            && !matches!(action, Action::Host(_) | Action::Scope(_) | Action::Refresh)
        {
            return Task::none();
        }
        if let Action::Apply(token) = &action
            && self.approval().as_ref() != Some(token)
        {
            return Task::none();
        }
        if let Action::UseMarketplace = action
            && self.verified
            && let Some(Ok(r)) = &self.result
            && let Review::Installation(p) = r.as_ref()
            && p.action == plan::Action::RegisterMarketplace
        {
            self.package = false;
            self.source = p.source.clone();
        }
        self.result = None;
        self.verified = false;
        match action {
            Action::Host(host) => self.change_host(host),
            Action::Scope(mode) => {
                self.mode = mode;
                if mode.is_none() {
                    self.sync_host_if_idle(Self::global_host(self.target, preference));
                }
            }
            Action::Intent(intent) => {
                if self.target == ClaudeCode && self.package && intent == Intent::Adopt {
                    self.package = false;
                    self.source.clear();
                }
                self.intent = intent;
            }
            Action::Package(value) if self.target == ClaudeCode => {
                self.package = value;
                self.source.clear();
            }
            Action::Plugin(value) => self.plugin = value,
            Action::Source(value) => self.source = value,
            Action::Select(idx) => {
                if let Some(entry) = self
                    .inventory
                    .as_ref()
                    .and_then(|list| list.installed.get(idx))
                {
                    self.plugin = entry
                        .plugin
                        .id
                        .split('@')
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    self.package = self.target == Antigravity;
                    self.source = if self.package {
                        String::new()
                    } else {
                        entry.plugin.source.clone().unwrap_or_default()
                    };
                }
            }
            Action::Refresh if self.can_list() => {
                self.inventory = None;
                self.pending = Some(Pending::List);
                let host = self.target;
                return spawn_blocking_task(
                    move || plugins::discover(host, false),
                    |r| {
                        Message::Install(Action::Listed(
                            r.unwrap_or_else(|| Err("Inventory interrupted".into()))
                                .map(Arc::new),
                        ))
                    },
                );
            }
            Action::Preview if self.ready() => return self.review(None),
            Action::Apply(token) => return self.review(Some(token)),
            _ => {}
        }
        Task::none()
    }
}
#[test]
fn changing_source_clears_the_previous_preview() {
    let mut form = Form::new(Codex);
    let _ = form.update(Codex, Action::Plugin("sample".into()));
    let _ = form.update(Codex, Action::Source("team".into()));
    assert!(form.ready());
    form.result = Some(Err("old error".into()));
    let _ = form.update(Codex, Action::Host(ClaudeCode));
    assert!(!form.ready() && form.result.is_none() && !form.package);
    let _ = form.update(Codex, Action::Source("team".into()));
    let _ = form.update(Codex, Action::Package(true));
    assert!(form.package && form.source.is_empty());
    let _ = form.update(Codex, Action::Host(Antigravity));
    assert!(form.package && form.plugin == "sample");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(action: plan::Action, status: Status) -> Form {
        let plan = Plan {
            target: "claude-code",
            scope: "global",
            profile: "profile".into(),
            id: "sample".into(),
            source: "pa-sample".into(),
            package: Some("package".into()),
            version: Some("1".into()),
            revision: Some("revision".into()),
            permissions: vec![],
            conflicts: vec![],
            commands: vec![],
            status,
            action,
            previous_enabled: None,
        };
        Form {
            target: ClaudeCode,
            plugin: "sample".into(),
            source: "package".into(),
            package: true,
            result: Some(Ok(Arc::new(Review::Installation(plan)))),
            ..Form::new(Codex)
        }
    }

    #[test]
    fn project_handoff_drops_the_previous_host_review() {
        let mut form = preview(plan::Action::Install, Status::Preview);
        form.verified = true;
        form.sync_host_if_idle(PlatformTarget::OpenCode);
        assert!(form.result.is_none() && !form.verified);
    }

    #[test]
    fn opencode_global_inventory_cannot_preview_or_apply_changes() {
        let mut form = Form {
            target: PlatformTarget::OpenCode,
            plugin: "demo".into(),
            source: "team".into(),
            ..Form::new(Codex)
        };
        for intent in [
            Intent::Install,
            Intent::Adopt,
            Intent::Reconcile,
            Intent::Manage(Operation::Remove),
        ] {
            let _ = form.update(Codex, Action::Intent(intent));
            assert!(!form.ready());
            let _ = form.update(Codex, Action::Preview);
            let _ = form.update(Codex, Action::Apply("stale".into()));
            assert!(form.pending.is_none() && form.approval().is_none());
        }
        assert_eq!(form.can_list(), cfg!(target_os = "linux"));
        form.pending = Some(Pending::List);
        let _ = form.update(Codex, Action::Finished(Err("stale".into())));
        assert_eq!(form.pending, Some(Pending::List));
        assert!(!form.can_list());
        form.pending = None;
        let _ = form.update(Codex, Action::Scope(Some(InjectionMode::LocalOverlay)));
        assert!(!form.can_list());
        assert_eq!(form.target, PlatformTarget::OpenCode);
    }

    #[test]
    fn only_the_current_review_can_be_confirmed() {
        let mut form = preview(plan::Action::Install, Status::Preview);
        let token = form.approval().unwrap();
        let _ = form.update(Codex, Action::Apply("stale".into()));
        assert!(form.pending.is_none());
        let _ = form.update(Codex, Action::Plugin("another".into()));
        let _ = form.update(Codex, Action::Apply(token));
        assert!(form.pending.is_none() && form.result.is_none());
        assert!(
            preview(plan::Action::AlreadyManaged, Status::Preview)
                .approval()
                .is_none()
        );
        assert!(
            preview(plan::Action::Install, Status::Blocked)
                .approval()
                .is_none()
        );
    }

    #[test]
    fn marketplace_registration_needs_a_new_install_preview() {
        let mut form = preview(
            plan::Action::RegisterMarketplace,
            Status::MarketplaceApprovalRequired,
        );
        form.verified = true;
        assert!(form.approval().is_none());
        let _ = form.update(Codex, Action::UseMarketplace);
        assert_eq!(form.source, "pa-sample");
        assert!(form.ready() && !form.package && form.approval().is_none());
    }

    #[test]
    fn operation_changes_invalidate_reviews_and_pending_jobs_cannot_be_retargeted() {
        let mut form = preview(plan::Action::Install, Status::Preview);
        let _ = form.update(Codex, Action::Intent(Intent::Manage(Operation::Rollback)));
        assert!(form.result.is_none());
        let _ = form.update(Codex, Action::Source(String::new()));
        assert!(form.ready());
        form.pending = Some(Pending::Apply);
        let _ = form.update(Codex, Action::Scope(Some(InjectionMode::LocalOverlay)));
        let _ = form.update(Codex, Action::Host(Codex));
        assert_eq!(form.target, ClaudeCode);
        assert!(form.mode.is_none() && !form.ready());
        let _ = form.update(Codex, Action::Finished(Err("denied".into())));
        assert!(form.pending.is_none() && !form.verified && form.approval().is_none());
    }
}
