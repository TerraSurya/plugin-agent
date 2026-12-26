//! In-memory form. No project selection, persistent settings or apply path.
use super::{Message, os::spawn_blocking_task};
use iced::Task;
use pa_adapters::plugins::plan::{self, Plan, Source};
use pa_core::PlatformTarget::{self, Antigravity, ClaudeCode, Codex};

#[derive(Debug)]
pub struct Form {
    pub target: PlatformTarget,
    pub plugin: String,
    pub source: String,
    pub package: bool,
    pub busy: bool,
    pub result: Option<Result<Plan, String>>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            target: Codex,
            plugin: String::new(),
            source: String::new(),
            package: false,
            busy: false,
            result: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Host(PlatformTarget),
    Plugin(String),
    Package(bool),
    Source(String),
    Preview,
    Finished(Box<Result<Plan, String>>),
}

impl Form {
    pub fn ready(&self) -> bool {
        !self.busy && !self.plugin.trim().is_empty() && !self.source.trim().is_empty()
    }
    pub(super) fn update(&mut self, action: Action) -> Task<Message> {
        if self.busy {
            if let Action::Finished(result) = action {
                self.result = Some(*result);
                self.busy = false;
            }
            return Task::none();
        }
        self.result = None;
        match action {
            Action::Host(host) => {
                self.target = host;
                self.package = host == Antigravity;
                self.source.clear();
            }
            Action::Package(value) if self.target == ClaudeCode => {
                self.package = value;
                self.source.clear();
            }
            Action::Plugin(value) => self.plugin = value,
            Action::Source(value) => self.source = value,
            Action::Preview if self.ready() => {
                self.busy = true;
                let host = self.target;
                let plugin = self.plugin.clone();
                let source = if self.package {
                    Source::Package(self.source.clone().into())
                } else {
                    Source::Marketplace(self.source.clone())
                };
                return spawn_blocking_task(
                    move || plan::global(host, &plugin, source),
                    |result| {
                        Message::Install(Action::Finished(Box::new(
                            result.unwrap_or_else(|| Err("Preview worker stopped".into())),
                        )))
                    },
                );
            }
            _ => {}
        }
        Task::none()
    }
}

#[test]
fn changing_source_clears_the_previous_preview() {
    let mut form = Form::default();
    let _ = form.update(Action::Plugin("sample".into()));
    let _ = form.update(Action::Source("team".into()));
    assert!(form.ready());
    form.result = Some(Err("old error".into()));
    let _ = form.update(Action::Host(ClaudeCode));
    assert!(!form.ready() && form.result.is_none() && !form.package);
    let _ = form.update(Action::Source("team".into()));
    let _ = form.update(Action::Package(true));
    assert!(form.package && form.source.is_empty());
    let _ = form.update(Action::Host(Antigravity));
    assert!(form.package && form.plugin == "sample");
}
