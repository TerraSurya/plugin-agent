//! Rebuild plans from native inventory and local packages before committing.
mod install;
pub(super) use install::mark_managed;
pub use install::{Action, apply, lifecycle};
mod package;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pa_core::PlatformTarget::{self, Antigravity, ClaudeCode, Codex};
use serde::Serialize;
use serde_json::Value;

use super::{Inventory, capabilities, capture, discover};
use crate::builder::{safe, slug};

#[derive(Clone, Debug)]
pub enum Source {
    Marketplace(String),
    Package(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Preview,
    Blocked,
    MarketplaceApprovalRequired,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub target: &'static str,
    pub scope: &'static str,
    pub profile: PathBuf,
    pub id: String,
    pub source: String,
    pub package: Option<PathBuf>,
    pub version: Option<String>,
    pub revision: Option<String>,
    pub permissions: Vec<String>,
    pub conflicts: Vec<String>,
    /// Native argv for review. Only a fresh internal plan may drive a process.
    pub commands: Vec<Vec<String>>,
    pub status: Status,
    pub action: Action,
    pub previous_enabled: Option<bool>,
}

fn profile(host: PlatformTarget) -> Result<PathBuf, String> {
    let (variable, default) = match host {
        Codex => ("CODEX_HOME", ".codex"),
        ClaudeCode => ("CLAUDE_CONFIG_DIR", ".claude"),
        Antigravity => ("HOME", ".gemini/config"),
        _ => return Err("unsupported host".into()),
    };
    let custom = std::env::var_os(variable).filter(|_| host != Antigravity);
    let path = match custom {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("missing HOME")?).join(default),
    };
    if !path.is_absolute() {
        return Err("host profile must be an absolute path".into());
    }
    checked(&path)
}

fn checked(path: &Path) -> Result<PathBuf, String> {
    let path = safe(path).map_err(|_| "unsafe path or symbolic link")?;
    if !path
        .to_str()
        .is_some_and(|s| !s.chars().any(char::is_control))
    {
        return Err("invalid path".into());
    }
    Ok(path)
}

fn markets(host: PlatformTarget, program: &str) -> Result<Vec<Value>, String> {
    let data = capture(
        Command::new(program).args(["plugin", "marketplace", "list", "--json"]),
        Duration::from_secs(30),
    )
    .map_err(|_| "cannot list registered marketplaces")?;
    let mut result: Value =
        serde_json::from_slice(&data).map_err(|_| "invalid marketplace response")?;
    if host == Codex {
        result = result
            .get_mut("marketplaces")
            .ok_or("invalid marketplace list")?
            .take();
    }
    serde_json::from_value(result).map_err(|_| "invalid marketplace list".into())
}

/// The host, plugin and source must be selected explicitly. This path has
/// no project root, no install subprocess and no configuration writer.
pub fn global(host: PlatformTarget, id: &str, source: Source) -> Result<Plan, String> {
    review(host, id, source, false)
}

pub fn review(host: PlatformTarget, id: &str, source: Source, adopt: bool) -> Result<Plan, String> {
    let caps = capabilities(host);
    let program = caps
        .executable
        .filter(|_| caps.install == super::Support::Supported)
        .ok_or("global install preview unsupported for this target or OS")?;
    slug(id).map_err(|_| "invalid plugin ID")?;
    match &source {
        Source::Marketplace(name) => {
            if host == Antigravity {
                return Err("Antigravity requires a local package".into());
            }
            slug(name).map_err(|_| "invalid marketplace name")?;
        }
        Source::Package(_) if host == Codex => {
            return Err("Codex requires a registered marketplace".into());
        }
        _ => {}
    }
    let profile = profile(host)?;
    let inventory = discover(host, host != Antigravity)?;
    let registrations = if host == Antigravity {
        vec![]
    } else {
        markets(host, program)?
    };
    let mut plan = Plan::new(host, id, &source, profile);
    if let Err(reason) = plan.reconcile(host, source, inventory, &registrations, adopt) {
        plan.status = Status::Blocked;
        plan.commands.clear();
        plan.conflicts.push(reason);
    }
    Ok(plan)
}

#[cfg(test)]
fn resolve(
    host: PlatformTarget,
    id: &str,
    source: Source,
    profile: PathBuf,
    inventory: Inventory,
    markets: &[Value],
) -> Plan {
    let mut plan = Plan::new(host, id, &source, profile);
    plan.resolve(host, source, inventory, markets);
    plan
}

impl Plan {
    fn new(host: PlatformTarget, id: &str, source: &Source, profile: PathBuf) -> Self {
        Self {
            target: host.as_str(),
            scope: "global",
            profile,
            id: id.to_owned(),
            source: match source {
                Source::Marketplace(name) => name.clone(),
                Source::Package(_) => "local package".into(),
            },
            package: None,
            version: None,
            revision: None,
            permissions: vec![],
            commands: vec![],
            conflicts: vec![],
            status: Status::Blocked,
            action: Action::Install,
            previous_enabled: None,
        }
    }
}

fn same_plugin(selector: &str, id: &str) -> bool {
    selector.split('@').next() == Some(id)
}

impl Plan {
    /// Shell-quoted text for human review. Consumers use the structured argv.
    pub fn command_lines(&self) -> impl Iterator<Item = String> + '_ {
        self.commands.iter().map(|args| command_line(args))
    }

    fn resolve(
        &mut self,
        host: PlatformTarget,
        source: Source,
        inventory: Inventory,
        markets: &[Value],
    ) {
        for entry in inventory.installed {
            if same_plugin(&entry.plugin.id, &self.id) {
                self.conflicts.push(format!(
                    "{} (scope {}, {}). Select a scope and resolve this registration first.",
                    entry.plugin.id,
                    entry.scope.as_deref().unwrap_or("unknown"),
                    if entry.managed {
                        "managed"
                    } else {
                        "unmanaged"
                    }
                ));
            }
        }
        if !self.conflicts.is_empty() {
            return;
        }
        match self.preview(
            host,
            source,
            inventory.available.unwrap_or_default(),
            markets,
        ) {
            Ok((status, command)) => {
                self.status = status;
                self.commands.push(command);
            }
            Err(reason) => self.conflicts.push(reason),
        }
    }

    fn inspect(
        &mut self,
        host: PlatformTarget,
        path: PathBuf,
        version: Option<String>,
    ) -> Result<(), String> {
        let info = package::inspect(host, &path, &self.id)?;
        if version.is_some_and(|v| v != info.version) {
            return Err("offer and package versions differ".into());
        }
        self.package = Some(path);
        self.version = Some(info.version);
        self.revision = Some(info.revision);
        self.permissions = info.permissions;
        Ok(())
    }

    fn preview(
        &mut self,
        host: PlatformTarget,
        source: Source,
        offers: Vec<super::Offer>,
        markets: &[Value],
    ) -> Result<(Status, Vec<String>), String> {
        let local = matches!(source, Source::Package(_));
        let (path, version) = match source {
            Source::Marketplace(name) => {
                let selector = format!("{}@{name}", self.id);
                let mut matching = offers.iter().filter(|o| o.id == selector);
                let offer = matching
                    .next()
                    .ok_or("selected plugin is unavailable from this marketplace")?;
                if !offer.installable {
                    return Err("host policy does not allow this installation".into());
                }
                if matching.next().is_some() || offer.source.as_deref() != Some(&name) {
                    return Err("ambiguous marketplace offer".into());
                }
                (
                    package::registered(host, markets, &name, &self.id)?,
                    offer.version.clone(),
                )
            }
            Source::Package(dir) => {
                if host == ClaudeCode && offers.iter().any(|o| same_plugin(&o.id, &self.id)) {
                    return Err("select an existing marketplace offering this plugin first".into());
                }
                (checked(&dir)?, None)
            }
        };
        self.inspect(host, path.clone(), version)?;
        let selector = format!("{}@{}", self.id, self.source);
        let args = match host {
            Codex => vec!["codex", "plugin", "add", &selector],
            ClaudeCode if local => {
                let name = format!("pa-{}", self.id);
                slug(&name)
                    .map_err(|_| "generated marketplace name exceeds the supported length")?;
                if markets.iter().any(|m| m["name"] == name) {
                    return Err("local marketplace name already registered".into());
                }
                let root = checked(&self.profile.join("plugin-agent/marketplaces").join(&name))?;
                if root
                    .try_exists()
                    .map_err(|_| "cannot verify marketplace destination")?
                    || root.starts_with(&path)
                {
                    return Err(
                        "local marketplace destination conflicts with existing files".into(),
                    );
                }
                self.source = name;
                self.action = Action::RegisterMarketplace;
                return Ok((
                    Status::MarketplaceApprovalRequired,
                    self.setup_command(&root),
                ));
            }
            ClaudeCode => vec!["claude", "plugin", "install", "--scope", "user", &selector],
            Antigravity => vec![
                "agy",
                "plugin",
                "install",
                path.to_str().ok_or("invalid package path")?,
            ],
            _ => return Err("unsupported host".into()),
        };
        self.permissions.insert(
            0,
            "Install for this user across projects and update the host profile.".into(),
        );
        Ok((
            Status::Preview,
            args.into_iter().map(String::from).collect(),
        ))
    }
}

pub fn command_line(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-@_./".contains(&c))
                && !arg.is_empty()
            {
                arg.clone()
            } else {
                format!("'{}'", arg.replace(char::from(39), "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
