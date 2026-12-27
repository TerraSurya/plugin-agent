//! One private receipt per profile, operation and plugin. A pending receipt is
//! evidence of intent only. Always check the native result before claiming it.
use super::*;
use crate::plugins::Registration;
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Read;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Install,
    RegisterMarketplace,
    Adopt,
    Recover,
    AlreadyManaged,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Identity {
    host: String,
    profile: PathBuf,
    id: String,
    source: String,
    package: PathBuf,
    version: String,
    revision: String,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    #[serde(default)]
    history: lifecycle::History,
    identity: Identity,
    action: Action,
    previous_enabled: Option<bool>,
    verified: bool,
    enabled: Option<bool>,
}

const STATE: &str = "cannot safely access the profile installation record";
const DRIFT: &str = "registration, package or profile differs from the installation record";
const PENDING: &str = "native change not verified. Inspect the host and repeat the preview to reconcile the pending record";

fn record(profile: &Path, host: PlatformTarget, id: &str, setup: bool) -> Result<PathBuf, String> {
    let kind = if setup { "marketplaces" } else { "installs" };
    checked(
        &profile
            .join("plugin-agent/records")
            .join(host.as_str())
            .join(kind)
            .join(format!("{id}.json")),
    )
}

fn read(path: &Path) -> Result<Option<Receipt>, String> {
    if !path.try_exists().map_err(|_| STATE)? {
        return Ok(None);
    }
    if !path.is_file() {
        return Err(STATE.into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(65537).read_to_end(&mut bytes))
        .map_err(|_| STATE)?;
    if bytes.len() > 65536 {
        return Err(STATE.into());
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| STATE.into())
}

fn save(path: &Path, receipt: &Receipt) -> Result<(), String> {
    let parent = path.parent().ok_or(STATE)?;
    fs::create_dir_all(parent).map_err(|_| STATE)?;
    let temp = tempfile::NamedTempFile::new_in(parent).map_err(|_| STATE)?;
    serde_json::to_writer(&temp, receipt).map_err(|_| STATE)?;
    temp.as_file().sync_all().map_err(|_| STATE)?;
    temp.persist(path).map_err(|_| STATE)?;
    File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|_| STATE.into())
}

impl Identity {
    fn cache(&self, host: PlatformTarget) -> Result<PathBuf, String> {
        let root = if host == Antigravity {
            self.profile.join("plugins").join(&self.id)
        } else {
            slug(&self.source).map_err(|_| DRIFT)?;
            if !super::super::label(&self.version) || matches!(self.version.as_str(), "." | "..") {
                return Err(DRIFT.into());
            }
            self.profile
                .join("plugins/cache")
                .join(&self.source)
                .join(&self.id)
                .join(&self.version)
        };
        checked(&root)
    }

    fn matches(&self, host: PlatformTarget, row: &Registration) -> Result<bool, String> {
        let cache = self.cache(host)?;
        let (selector, location) = if host == Antigravity {
            (self.id.clone(), &cache)
        } else {
            (format!("{}@{}", self.id, self.source), &self.package)
        };
        if row.plugin.id != selector
            || (host != Antigravity && row.plugin.source.as_ref() != Some(&self.source))
            || row.plugin.version.as_ref() != Some(&self.version)
            || row.location.as_ref() != Some(location)
            || (host == ClaudeCode && row.scope.as_deref() != Some("user"))
            || row.scope.as_deref().is_some_and(|s| s != "user")
            || row.duplicate
            || package::cache_revision(host, &cache)? != self.revision
        {
            return Err(DRIFT.into());
        }
        row.enabled.ok_or_else(|| DRIFT.into())
    }
}

pub(in crate::plugins) fn mark_managed(host: PlatformTarget, inventory: &mut Inventory) {
    let Ok(profile) = profile(host) else { return };
    for row in &mut inventory.installed {
        let id = row.plugin.id.split('@').next().unwrap_or_default();
        if slug(id).is_err() || row.duplicate {
            continue;
        }
        let Ok(Some(receipt)) = record(&profile, host, id, false).and_then(|p| read(&p)) else {
            continue;
        };
        let identity = receipt.identity;
        row.managed = receipt.verified
            && receipt.history.pending.is_none()
            && receipt.enabled.is_some()
            && identity.host == host.as_str()
            && identity.profile == profile
            && identity.id == id
            && identity.matches(host, row).is_ok();
    }
}

impl Plan {
    pub fn plan_id(&self) -> Result<String, String> {
        if self.status == Status::Blocked {
            return Err("blocked plan".into());
        }
        let bytes = serde_json::to_vec(self).map_err(|_| "cannot encode plan")?;
        Ok(pa_core::sha256_hex(&bytes))
    }

    fn identity(&self) -> Result<Identity, String> {
        Ok(Identity {
            host: self.target.into(),
            profile: self.profile.clone(),
            id: self.id.clone(),
            source: self.source.clone(),
            package: self.package.clone().ok_or(DRIFT)?,
            version: self.version.clone().ok_or(DRIFT)?,
            revision: self.revision.clone().ok_or(DRIFT)?,
        })
    }

    pub(super) fn reconcile(
        &mut self,
        host: PlatformTarget,
        source: Source,
        mut inventory: Inventory,
        markets: &[Value],
        adopt: bool,
    ) -> Result<(), String> {
        let setup = host == ClaudeCode && matches!(source, Source::Package(_));
        let mut receipt = read(&record(&self.profile, host, &self.id, setup)?)?;
        if let Some(change) = receipt.as_ref().and_then(|r| r.history.pending.as_ref()) {
            return Err(format!(
                "unfinished {:?} operation. Repeat its lifecycle preview",
                change.operation
            ));
        }
        // Native removal can leave a version cache (notably Claude Code).
        // It is reusable only for the previously verified, identical payload.
        let removed = !setup
            && receipt
                .as_ref()
                .is_some_and(|r| r.verified && r.enabled.is_none());
        let previous = if removed { receipt.take() } else { None };
        inventory
            .installed
            .retain(|r| same_plugin(&r.plugin.id, &self.id));
        if inventory.installed.len() > 1
            || (!inventory.installed.is_empty() && (setup || (!adopt && receipt.is_none())))
        {
            self.resolve(host, source, inventory, markets);
            return Ok(());
        }
        if let Some(row) = inventory.installed.pop() {
            let path = match source {
                Source::Marketplace(name) => package::registered(host, markets, &name, &self.id)?,
                Source::Package(p) => checked(&p)?,
            };
            self.inspect(host, path, None)?;
            let identity = self.identity()?;
            let enabled = identity.matches(host, &row)?;
            self.previous_enabled = Some(enabled);
            self.action = match receipt {
                Some(r) if r.identity != identity => return Err(DRIFT.into()),
                Some(r) if r.verified => Action::AlreadyManaged,
                Some(r)
                    if (r.action == Action::Install && enabled)
                        || (r.action == Action::Adopt
                            && adopt
                            && r.previous_enabled == Some(enabled)) =>
                {
                    Action::Recover
                }
                None if adopt => Action::Adopt,
                _ => return Err(DRIFT.into()),
            };
            let notice = match self.action {
                Action::Adopt => "Adopt this registration and record ownership",
                Action::Recover => "Verify the interrupted change and finish its record",
                _ => "Already managed",
            };
            self.permissions.insert(0, format!(
                "{notice}. Keep the existing registration (enabled={enabled}). No native changes."
            ));
            self.status = Status::Preview;
            return Ok(());
        }
        if adopt {
            return Err("adoption requires one matching user registration".into());
        }
        if let Some(old) = &receipt {
            if setup
                && old.verified
                && old.action == Action::RegisterMarketplace
                && markets
                    .iter()
                    .any(|m| m["name"] == format!("pa-{}", self.id))
            {
                let has_installed_install = record(&self.profile, host, &self.id, false)
                    .and_then(|p| read(&p))
                    .ok()
                    .flatten()
                    .is_some_and(|r| r.enabled.is_some());
                if !has_installed_install {
                    self.refresh_setup(host, source, markets)?;
                    return Ok(());
                }
            }
            if old.verified || old.action == Action::Adopt {
                return Err(DRIFT.into());
            }
            if setup {
                self.resume_setup(host, source, markets, inventory, old)?;
                return Ok(());
            }
        }
        self.resolve(host, source, inventory, markets);
        if self.status == Status::Blocked {
            return Ok(());
        }
        let identity = self.identity()?;
        if let Some(old) = receipt {
            if old.action != Action::Install || old.identity != identity {
                return Err(DRIFT.into());
            }
            self.permissions.insert(
                0,
                "A previous attempt is pending. Check the host before retrying installation."
                    .into(),
            );
        }
        if !setup && identity.cache(host)?.try_exists().map_err(|_| STATE)? {
            if host == ClaudeCode
                && previous.is_some_and(|r| r.identity == identity)
                && package::cache_revision(host, &identity.cache(host)?)? == identity.revision
            {
                return Ok(());
            }
            return Err(
                "unregistered native cache already exists. Resolve it in the host first".into(),
            );
        }
        Ok(())
    }
}

pub mod lifecycle;
mod marketplace;

fn verify(host: PlatformTarget, plan: &Plan, receipt: &mut Receipt) -> Result<(), String> {
    let id = &receipt.identity;
    let observed = discover(host, false)?;
    let mut rows = observed
        .installed
        .iter()
        .filter(|r| same_plugin(&r.plugin.id, &id.id));
    if plan.action == Action::RegisterMarketplace {
        if rows.next().is_some() {
            return Err(DRIFT.into());
        }
        plan.verify_marketplace(&markets(host, "claude")?)?;
    } else {
        let enabled = id.matches(host, rows.next().ok_or(DRIFT)?)?;
        if rows.next().is_some() || enabled != receipt.previous_enabled.unwrap_or(true) {
            return Err(DRIFT.into());
        }
        receipt.enabled = Some(enabled);
    }
    if package::inspect(host, &checked(&id.package)?, &id.id)?.revision != id.revision {
        return Err(DRIFT.into());
    }
    receipt.verified = true;
    Ok(())
}

fn reviewed(
    host: PlatformTarget,
    id: &str,
    source: Source,
    adopt: bool,
    approval: &str,
) -> Result<Plan, String> {
    let plan = review(host, id, source, adopt)?;
    if plan.status == Status::Blocked {
        return Err(format!("blocked: {}", plan.conflicts.join(", ")));
    }
    if plan.plan_id()? != approval {
        return Err("plan changed. Review a fresh --dry-run before applying".into());
    }
    Ok(plan)
}

/// Only accept user selections and a digest. No caller-provided argv or paths
/// from the journal are ever passed to the native CLI.
pub fn apply(
    host: PlatformTarget,
    id: &str,
    source: Source,
    adopt: bool,
    approval: &str,
) -> Result<Plan, String> {
    let initial = reviewed(host, id, source.clone(), adopt, approval)?;
    let root = checked(&initial.profile.join("plugin-agent"))?;
    fs::create_dir_all(&root).map_err(|_| STATE)?;
    let _lock = lock(&root)?;
    let plan = reviewed(host, id, source, adopt, approval)?;
    if plan.action == Action::AlreadyManaged {
        return Ok(plan);
    }
    let setup = plan.action == Action::RegisterMarketplace;
    let path = record(&plan.profile, host, id, setup)?;
    let mut receipt = if plan.action == Action::Recover {
        read(&path)?.ok_or(DRIFT)?
    } else {
        Receipt {
            identity: plan.identity()?,
            action: plan.action,
            previous_enabled: plan.previous_enabled,
            history: lifecycle::History::default(),
            verified: false,
            enabled: None,
        }
    };
    save(&path, &receipt)?;
    if setup {
        plan.stage()?;
    }
    if let Some(args) = plan.commands.first() {
        let mut command = Command::new(&args[0]);
        // Run writes outside the caller's project. Keep the user's original
        // directory for discovery so project conflicts still block approval.
        command.current_dir(&plan.profile).args(&args[1..]);
        capture(&mut command, Duration::from_secs(120)).map_err(|_| PENDING)?;
    }
    verify(host, &plan, &mut receipt).map_err(|_| PENDING)?;
    save(&path, &receipt)?;
    Ok(plan)
}

#[cfg(target_os = "linux")]
fn lock(root: &Path) -> Result<File, String> {
    // A kernel lock on the profile directory is released even on interruption.
    use rustix::fs::{FlockOperation, flock};
    let dir = File::open(root).map_err(|_| STATE)?;
    flock(&dir, FlockOperation::NonBlockingLockExclusive)
        .map_err(|_| "profile installation already in progress")?;
    Ok(dir)
}

#[cfg(not(target_os = "linux"))]
fn lock(_: &Path) -> Result<File, String> {
    Err("global installs require Linux".into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn interrupted_setup_can_only_reuse_the_reviewed_marketplace() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("sample");
        let meta = package.join(".claude-plugin");
        fs::create_dir_all(&meta).unwrap();
        fs::write(
            meta.join("plugin.json"),
            r#"{"name":"sample","version":"1"}"#,
        )
        .unwrap();
        let source = Source::Package(package);
        let profile = dir.path().join("profile");
        let preview = |markets: &[Value]| -> Result<Plan, String> {
            let mut plan = Plan::new(ClaudeCode, "sample", &source, profile.clone());
            let inventory = Inventory {
                target: "claude-code",
                installed: vec![],
                available: Some(vec![]),
            };
            plan.reconcile(ClaudeCode, source.clone(), inventory, markets, false)?;
            Ok(plan)
        };
        let initial = preview(&[]).unwrap();
        let path = record(&profile, ClaudeCode, "sample", true).unwrap();
        let receipt = Receipt {
            identity: initial.identity().unwrap(),
            action: initial.action,
            previous_enabled: None,
            history: lifecycle::History::default(),
            verified: false,
            enabled: None,
        };
        save(&path, &receipt).unwrap();
        initial.stage().unwrap();
        let retry = preview(&[]).unwrap();
        assert_eq!(retry.commands, initial.commands);
        assert_ne!(retry.plan_id(), initial.plan_id());
        let root = profile.join("plugin-agent/marketplaces/pa-sample");
        let registered = json!({"name":"pa-sample","installLocation":root});
        let recover = preview(std::slice::from_ref(&registered)).unwrap();
        assert_eq!(recover.action, Action::RegisterMarketplace);
        assert!(recover.commands.is_empty());
        fs::write(root.join("sample/extra"), "changed").unwrap();
        assert!(preview(&[registered]).is_err());
        assert!(preview(&[]).is_err());
    }

    #[test]
    fn profile_lock_is_exclusive_and_released_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let guard = lock(dir.path()).unwrap();
        assert!(lock(dir.path()).is_err());
        drop(guard);
        assert!(lock(dir.path()).is_ok());
    }
}
