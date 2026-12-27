//! Reconcile one managed registration. The host owns its configuration and
//! caches. The receipt stores one undo point and, during a write, its intent.
use super::*;
use crate::plugins::Support;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    Enable,
    Disable,
    Update,
    Remove,
    Rollback,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub version: String,
    pub revision: String,
    /// None denotes an absent registration.
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub operation: Operation,
    pub before: State,
    pub after: State,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct History {
    last: Option<Change>,
    pub(super) pending: Option<Change>,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub target: &'static str,
    pub scope: &'static str,
    pub profile: PathBuf,
    pub id: String,
    pub source: String,
    pub package: PathBuf,
    pub change: Change,
    pub permissions: Vec<String>,
    pub commands: Vec<Vec<String>>,
    pub pending: bool,
}

impl Preview {
    pub fn plan_id(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|_| "cannot encode lifecycle plan")?;
        Ok(pa_core::sha256_hex(&bytes))
    }
}

impl Identity {
    fn at(&self, state: &State) -> Self {
        Self {
            version: state.version.clone(),
            revision: state.revision.clone(),
            ..self.clone()
        }
    }

    fn source_info(&self, host: PlatformTarget) -> Result<package::Info, String> {
        if host != Antigravity {
            let cli = capabilities(host).executable.ok_or("unsupported host")?;
            let entries = markets(host, cli)?;
            if package::registered(host, &entries, &self.source, &self.id)? != self.package {
                return Err("marketplace source changed".into());
            }
        }
        package::inspect(host, &checked(&self.package)?, &self.id)
    }

    fn observed(&self, host: PlatformTarget, row: Option<&Registration>, state: &State) -> bool {
        match (row, state.enabled) {
            (None, None) => true,
            (Some(r), Some(enabled)) => self.at(state).matches(host, r) == Ok(enabled),
            _ => false,
        }
    }
}

impl Receipt {
    fn current(&self) -> State {
        State {
            version: self.identity.version.clone(),
            revision: self.identity.revision.clone(),
            enabled: self.enabled,
        }
    }

    fn change(&self, op: Operation, host: PlatformTarget) -> Result<Change, String> {
        use Operation::*;
        let before = self.current();
        if before.enabled.is_none() && op != Rollback {
            return Err("plugin already removed".into());
        }
        let mut after = before.clone();
        match op {
            Enable | Disable => after.enabled = Some(op == Enable),
            Remove => after.enabled = None,
            Update => {
                let info = self.identity.source_info(host)?;
                if info.version == before.version {
                    return Err("update requires a different package version".into());
                }
                after.version = info.version;
                after.revision = info.revision;
            }
            Rollback => match &self.history.last {
                Some(last) if last.operation != Rollback && last.after == before => {
                    after = last.before.clone()
                }
                None if self.action == Action::Install => after.enabled = None,
                _ => return Err("no reversible managed change for this registration".into()),
            },
        }
        if after == before {
            return Err("plugin is already in the requested state".into());
        }
        if before.enabled.is_none() && after.enabled == Some(false) {
            return Err("cannot safely restore a disabled registration without enabling it".into());
        }
        Ok(Change {
            operation: op,
            before,
            after,
        })
    }
}

fn command(host: PlatformTarget, id: &Identity, change: &Change) -> Result<Vec<String>, String> {
    if change.before.enabled.is_none() {
        // Restoring a removed plugin must also satisfy current native offer policy.
        let source = if host == Antigravity {
            Source::Package(id.package.clone())
        } else {
            Source::Marketplace(id.source.clone())
        };
        let mut plan = Plan::new(host, &id.id, &source, id.profile.clone());
        let inventory = discover(host, host != Antigravity)?;
        let entries = if host == Antigravity {
            vec![]
        } else {
            markets(host, capabilities(host).executable.ok_or(DRIFT)?)?
        };
        plan.resolve(host, source, inventory, &entries);
        if plan.status != Status::Preview || plan.identity()? != id.at(&change.after) {
            return Err("restore requires the original source and a permitted install plan".into());
        }
        return plan.commands.pop().ok_or_else(|| DRIFT.into());
    }
    let selector = format!("{}@{}", id.id, id.source);
    let toggle = if change.after.enabled == Some(true) {
        "enable"
    } else {
        "disable"
    };
    let args = match (host, change.before.enabled, change.after.enabled) {
        (Codex, Some(_), None) => vec!["codex", "plugin", "remove", &selector],
        (Antigravity, Some(_), None) => vec!["agy", "plugin", "uninstall", &id.id],
        (Antigravity, Some(_), Some(_)) => vec!["agy", "plugin", toggle, &id.id],
        (ClaudeCode, Some(_), None) => vec![
            "claude",
            "plugin",
            "uninstall",
            "--scope",
            "user",
            "--keep-data",
            &selector,
        ],
        (ClaudeCode, Some(_), Some(_)) => {
            let verb = if change.before.version != change.after.version {
                "update"
            } else {
                toggle
            };
            vec!["claude", "plugin", verb, "--scope", "user", &selector]
        }
        _ => return Err("unsupported native transition".into()),
    };
    Ok(args.into_iter().map(String::from).collect())
}

fn registration(host: PlatformTarget, id: &str) -> Result<Option<Registration>, String> {
    let inventory = discover(host, false)?;
    let mut matches = inventory
        .installed
        .into_iter()
        .filter(|r| same_plugin(&r.plugin.id, id));
    let first = matches.next();
    if matches.next().is_some() {
        return Err("multiple registrations. Resolve scope conflicts first".into());
    }
    Ok(first)
}

fn notices(host: PlatformTarget, id: &Identity, change: &Change) -> Result<Vec<String>, String> {
    if change.after.enabled.is_none() {
        let mut notes = vec![
            "Remove the user registration. Keep shared marketplaces. Native caches may change."
                .into(),
        ];
        if change.before.enabled == Some(false) {
            notes.push("Automatic restore is unavailable for a disabled registration.".into());
        }
        return Ok(notes);
    }
    if change.before.enabled == Some(true) && change.after.enabled == Some(false) {
        return Ok(vec!["Disable this registration across projects.".into()]);
    }
    let expected = id.at(&change.after);
    let cache = expected.cache(host)?;
    let is_enable_toggle = change.before.enabled == Some(false)
        && change.after.enabled == Some(true)
        && change.before.version == change.after.version
        && change.before.revision == change.after.revision;
    if is_enable_toggle {
        if !cache.try_exists().map_err(|_| STATE)?
            || package::cache_revision(host, &cache)? != expected.revision
        {
            return Err("target cache differs from the reviewed package".into());
        }
        return match expected.source_info(host) {
            Ok(info) if info.revision == expected.revision && info.version == expected.version => {
                Ok(info.permissions)
            }
            _ => Ok(vec![
                "Using verified local cached package (marketplace version differs or unavailable)."
                    .into(),
            ]),
        };
    }
    let info = expected.source_info(host)?;
    if info.revision != expected.revision || info.version != expected.version {
        return Err("source does not offer the required version and fingerprint".into());
    }
    if cache.try_exists().map_err(|_| STATE)?
        && package::cache_revision(host, &cache)? != expected.revision
    {
        return Err("target cache differs from the reviewed package".into());
    }
    Ok(info.permissions)
}

fn supported(host: PlatformTarget, op: Operation) -> Result<(), String> {
    let caps = capabilities(host);
    let support = match op {
        Operation::Enable => caps.enable,
        Operation::Disable => caps.disable,
        Operation::Remove => caps.remove,
        Operation::Update => caps.update,
        Operation::Rollback => caps.rollback,
    };
    if support != Support::Supported {
        return Err(format!("{op:?} unsupported for {host} on this system"));
    }
    Ok(())
}

fn prepare(host: PlatformTarget, id: &str, op: Operation) -> Result<(Preview, Receipt), String> {
    supported(host, op)?;
    slug(id).map_err(|_| "invalid plugin ID")?;
    let profile = profile(host)?;
    let receipt = read(&record(&profile, host, id, false)?)?
        .ok_or("unmanaged plugin. Review explicit adoption first")?;
    let identity = &receipt.identity;
    if !receipt.verified {
        return Err("finish the interrupted install before managing this plugin".into());
    }
    if identity.profile != profile
        || identity.host != host.as_str()
        || identity.id != id
        || !identity.package.is_absolute()
        || (host != Antigravity && slug(&identity.source).is_err())
    {
        return Err(DRIFT.into());
    }
    let row = registration(host, id)?;
    let pending = receipt.history.pending.as_ref();
    if let Some(intent) = pending {
        if intent.operation != op {
            return Err(format!(
                "unfinished {:?} operation. Repeat that preview first",
                intent.operation
            ));
        }
    }
    let before = receipt.current();
    let landed = pending.is_some_and(|intent| {
        intent.before == before && identity.observed(host, row.as_ref(), &intent.after)
    });
    let (change, commands, permissions) = if landed {
        (
            pending.cloned().ok_or(DRIFT)?,
            vec![],
            vec![
                "The native change is visible. Verify it and finish the pending record only."
                    .into(),
            ],
        )
    } else {
        if !identity.observed(host, row.as_ref(), &before) {
            return Err(DRIFT.into());
        }
        let change = receipt.change(op, host)?;
        if pending.is_some_and(|intent| intent != &change) {
            return Err("pending action differs from the current source".into());
        }
        let mut permissions = notices(host, identity, &change)?;
        if pending.is_some() {
            permissions.insert(
                0,
                "Previous attempt pending. Review before retrying.".into(),
            )
        }
        let argv = command(host, identity, &change)?;
        (change, vec![argv], permissions)
    };
    let plan = Preview {
        target: host.as_str(),
        scope: "global",
        profile,
        id: id.into(),
        source: identity.source.clone(),
        package: identity.package.clone(),
        change,
        permissions,
        commands,
        pending: pending.is_some(),
    };
    Ok((plan, receipt))
}

pub fn preview(host: PlatformTarget, id: &str, op: Operation) -> Result<Preview, String> {
    prepare(host, id, op).map(|p| p.0)
}

const INTERRUPTED: &str =
    "native result not verified. Inspect the user profile and repeat the same lifecycle preview";

pub fn apply(
    host: PlatformTarget,
    id: &str,
    op: Operation,
    approval: &str,
) -> Result<Preview, String> {
    let profile = profile(host)?;
    supported(host, op)?;
    let _lock = lock(&checked(&profile.join("plugin-agent"))?)?;
    let (mut plan, mut receipt) = prepare(host, id, op)?;
    if plan.plan_id()? != approval {
        return Err("plan changed. Review a fresh --dry-run".into());
    }
    let path = record(&profile, host, id, false)?;
    if let Some(args) = plan.commands.first() {
        receipt.history.pending = Some(plan.change.clone());
        save(&path, &receipt)?;
        let mut cmd = Command::new(&args[0]);
        cmd.args(&args[1..]).current_dir(&profile);
        capture(&mut cmd, Duration::from_secs(120)).map_err(|_| INTERRUPTED)?;
    }
    let row = registration(host, id).map_err(|_| INTERRUPTED)?;
    if !receipt
        .identity
        .observed(host, row.as_ref(), &plan.change.after)
    {
        return Err(INTERRUPTED.into());
    }
    if plan.change.after.enabled.is_some()
        && (plan.change.after.enabled == Some(true)
            || plan.change.before.version != plan.change.after.version)
    {
        notices(host, &receipt.identity, &plan.change).map_err(|_| INTERRUPTED)?;
    }
    receipt.identity = receipt.identity.at(&plan.change.after);
    receipt.enabled = plan.change.after.enabled;
    receipt.history = History {
        last: Some(plan.change.clone()),
        pending: None,
    };
    save(&path, &receipt)?;
    plan.pending = false;
    Ok(plan)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReconcileResolution {
    /// Native change matched `intent.after`; finalize the pending receipt.
    AdoptObserved,
    /// Native state still matches `intent.before`; abort pending intent safely.
    AbortPending,
    /// Receipt is unverified or host drifted outside `before`/`after`; remove stale receipt.
    ClearUnverified,
}

#[derive(Debug, Serialize)]
pub struct ReconcilePreview {
    pub target: &'static str,
    pub scope: &'static str,
    pub profile: PathBuf,
    pub id: String,
    pub source: String,
    pub package: PathBuf,
    pub resolution: ReconcileResolution,
    pub pending_operation: Option<Operation>,
    pub observed_enabled: Option<bool>,
    pub observed_version: Option<String>,
    pub notes: Vec<String>,
    setup: bool,
}

impl ReconcilePreview {
    pub fn plan_id(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|_| "cannot encode reconcile plan")?;
        Ok(pa_core::sha256_hex(&bytes))
    }
}

fn plan_reconcile(
    host: PlatformTarget,
    id: &str,
    profile: PathBuf,
    setup: bool,
    receipt: &Receipt,
    row: Option<&Registration>,
) -> Result<(ReconcilePreview, Option<Receipt>), String> {
    let observed_enabled = row.and_then(|r| r.enabled);
    let observed_version = row.and_then(|r| r.plugin.version.clone());
    if let Some(intent) = &receipt.history.pending {
        if receipt.identity.observed(host, row, &intent.after) {
            let mut next = Receipt {
                history: History {
                    last: Some(intent.clone()),
                    pending: None,
                },
                identity: receipt.identity.at(&intent.after),
                action: receipt.action,
                previous_enabled: receipt.previous_enabled,
                verified: true,
                enabled: intent.after.enabled,
            };
            if next.enabled.is_none() {
                next.previous_enabled = None;
            }
            return Ok((
                ReconcilePreview {
                    target: host.as_str(),
                    scope: "global",
                    profile,
                    id: id.into(),
                    source: receipt.identity.source.clone(),
                    package: receipt.identity.package.clone(),
                    resolution: ReconcileResolution::AdoptObserved,
                    pending_operation: Some(intent.operation),
                    observed_enabled,
                    observed_version,
                    notes: vec![
                        "Live host state matches the pending target; finalize receipt without running host commands.".into(),
                    ],
                    setup,
                },
                Some(next),
            ));
        }
        if receipt.identity.observed(host, row, &intent.before) {
            let next = Receipt {
                history: History {
                    last: receipt.history.last.clone(),
                    pending: None,
                },
                identity: receipt.identity.clone(),
                action: receipt.action,
                previous_enabled: receipt.previous_enabled,
                verified: receipt.verified,
                enabled: receipt.enabled,
            };
            return Ok((
                ReconcilePreview {
                    target: host.as_str(),
                    scope: "global",
                    profile,
                    id: id.into(),
                    source: receipt.identity.source.clone(),
                    package: receipt.identity.package.clone(),
                    resolution: ReconcileResolution::AbortPending,
                    pending_operation: Some(intent.operation),
                    observed_enabled,
                    observed_version,
                    notes: vec![
                        "Live host state still matches the prior state; abort pending intent without running host commands.".into(),
                    ],
                    setup,
                },
                Some(next),
            ));
        }
        return Ok((
            ReconcilePreview {
                target: host.as_str(),
                scope: "global",
                profile,
                id: id.into(),
                source: receipt.identity.source.clone(),
                package: receipt.identity.package.clone(),
                resolution: ReconcileResolution::ClearUnverified,
                pending_operation: Some(intent.operation),
                observed_enabled,
                observed_version,
                notes: vec![
                    "Live host state drifted outside both prior and target states; clear stale receipt so you can re-adopt or reinstall.".into(),
                ],
                setup,
            },
            None,
        ));
    }
    if !receipt.verified {
        return Ok((
            ReconcilePreview {
                target: host.as_str(),
                scope: "global",
                profile,
                id: id.into(),
                source: receipt.identity.source.clone(),
                package: receipt.identity.package.clone(),
                resolution: ReconcileResolution::ClearUnverified,
                pending_operation: None,
                observed_enabled,
                observed_version,
                notes: vec![
                    "Clear the unverified interrupted receipt without running host commands."
                        .into(),
                ],
                setup,
            },
            None,
        ));
    }
    Err("no pending or unverified receipt requires reconciliation".into())
}

fn prepare_reconcile(
    host: PlatformTarget,
    id: &str,
) -> Result<(ReconcilePreview, Option<Receipt>, PathBuf), String> {
    slug(id).map_err(|_| "invalid plugin ID")?;
    let profile = profile(host)?;
    let install_path = record(&profile, host, id, false)?;
    let setup_path = record(&profile, host, id, true)?;
    let (path, setup, receipt) = match read(&install_path)? {
        Some(r) if r.history.pending.is_some() || !r.verified => (install_path, false, r),
        _ => match read(&setup_path)? {
            Some(r) if r.history.pending.is_some() || !r.verified => (setup_path, true, r),
            _ => return Err("no pending or unverified receipt requires reconciliation".into()),
        },
    };
    let row = if setup { None } else { registration(host, id)? };
    let (preview, next) = plan_reconcile(host, id, profile, setup, &receipt, row.as_ref())?;
    Ok((preview, next, path))
}

pub fn reconcile_preview(host: PlatformTarget, id: &str) -> Result<ReconcilePreview, String> {
    prepare_reconcile(host, id).map(|p| p.0)
}

pub fn reconcile_apply(
    host: PlatformTarget,
    id: &str,
    approval: &str,
) -> Result<ReconcilePreview, String> {
    let profile = profile(host)?;
    let _lock = lock(&checked(&profile.join("plugin-agent"))?)?;
    let (preview, next, path) = prepare_reconcile(host, id)?;
    if preview.plan_id()? != approval {
        return Err("plan changed. Review a fresh --dry-run".into());
    }
    match next {
        Some(updated) => save(&path, &updated)?,
        None => {
            fs::remove_file(&path).map_err(|_| STATE)?;
            if let Some(parent) = path.parent() {
                File::open(parent)
                    .and_then(|f| f.sync_all())
                    .map_err(|_| STATE)?;
            }
        }
    }
    Ok(preview)
}

pub fn unregister_marketplace_preview(
    host: PlatformTarget,
    id: &str,
) -> Result<marketplace::UnregisterPreview, String> {
    marketplace::unregister_preview(host, id)
}

pub fn unregister_marketplace_apply(
    host: PlatformTarget,
    id: &str,
    approval: &str,
) -> Result<marketplace::UnregisterPreview, String> {
    marketplace::unregister_apply(host, id, approval)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_rollback_uses_the_recorded_version_and_user_scope() {
        let mut receipt = Receipt {
            identity: Identity {
                host: "claude-code".into(),
                profile: "profile".into(),
                id: "sample".into(),
                source: "team".into(),
                package: "package".into(),
                version: "2".into(),
                revision: "current".into(),
            },
            action: Action::Adopt,
            verified: true,
            enabled: Some(true),
            previous_enabled: Some(true),
            history: History::default(),
        };
        assert!(receipt.change(Operation::Rollback, ClaudeCode).is_err());
        let before = State {
            version: "1".into(),
            revision: "prior".into(),
            enabled: Some(true),
        };
        receipt.history.last = Some(Change {
            operation: Operation::Update,
            before: before.clone(),
            after: receipt.current(),
        });
        let undo = receipt.change(Operation::Rollback, ClaudeCode).unwrap();
        assert_eq!(undo.after, before);
        assert_eq!(
            command(ClaudeCode, &receipt.identity, &undo).unwrap(),
            [
                "claude",
                "plugin",
                "update",
                "--scope",
                "user",
                "sample@team"
            ]
        );
        let remove = receipt.change(Operation::Remove, ClaudeCode).unwrap();
        assert_eq!(
            command(ClaudeCode, &receipt.identity, &remove).unwrap(),
            [
                "claude",
                "plugin",
                "uninstall",
                "--scope",
                "user",
                "--keep-data",
                "sample@team"
            ]
        );
    }

    #[test]
    fn reconcile_plans_abort_and_clear_unverified_on_drift() {
        let receipt = Receipt {
            identity: Identity {
                host: "claude-code".into(),
                profile: PathBuf::from("/tmp/profile"),
                id: "sample".into(),
                source: "team".into(),
                package: PathBuf::from("/tmp/pkg"),
                version: "1".into(),
                revision: "rev1".into(),
            },
            action: Action::Install,
            verified: true,
            enabled: Some(true),
            previous_enabled: Some(true),
            history: History {
                last: None,
                pending: Some(Change {
                    operation: Operation::Update,
                    before: State {
                        version: "1".into(),
                        revision: "rev1".into(),
                        enabled: Some(true),
                    },
                    after: State {
                        version: "2".into(),
                        revision: "rev2".into(),
                        enabled: Some(true),
                    },
                }),
            },
        };
        // Host drifted outside both v1 and v2 (e.g. removed / absent) -> ClearUnverified.
        let (preview, next) = plan_reconcile(
            ClaudeCode,
            "sample",
            PathBuf::from("/tmp/profile"),
            false,
            &receipt,
            None,
        )
        .unwrap();
        assert_eq!(preview.resolution, ReconcileResolution::ClearUnverified);
        assert!(next.is_none());

        // Unverified interrupted receipt -> ClearUnverified.
        let unverified = Receipt {
            verified: false,
            history: History::default(),
            ..receipt
        };
        let (preview2, next2) = plan_reconcile(
            ClaudeCode,
            "sample",
            PathBuf::from("/tmp/profile"),
            false,
            &unverified,
            None,
        )
        .unwrap();
        assert_eq!(preview2.resolution, ReconcileResolution::ClearUnverified);
        assert!(next2.is_none());
    }
}
