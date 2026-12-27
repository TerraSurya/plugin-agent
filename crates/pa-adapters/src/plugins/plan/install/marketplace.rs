//! Claude Code user marketplace registration is independent of installation.
use super::*;
use serde_json::json;

const MAX_COPY_DEPTH: usize = 32;
const MAX_COPY_ENTRIES: usize = 4096;
const MAX_COPY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct UnregisterPreview {
    pub target: &'static str,
    pub scope: &'static str,
    pub profile: PathBuf,
    pub id: String,
    pub source: String,
    pub destination: PathBuf,
    pub commands: Vec<Vec<String>>,
    pub notes: Vec<String>,
}

impl UnregisterPreview {
    pub fn plan_id(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|_| "cannot encode unregister plan")?;
        Ok(pa_core::sha256_hex(&bytes))
    }
}

pub(super) fn unregister_preview(
    host: PlatformTarget,
    id: &str,
) -> Result<UnregisterPreview, String> {
    if host != ClaudeCode {
        return Err("local marketplace unregistration is only supported for Claude Code".into());
    }
    slug(id).map_err(|_| "invalid plugin ID")?;
    let source = format!("pa-{id}");
    slug(&source).map_err(|_| DRIFT)?;
    let profile = profile(host)?;
    let inventory = discover(host, false)?;
    if inventory
        .installed
        .iter()
        .any(|r| same_plugin(&r.plugin.id, id))
    {
        return Err(
            "remove the installed plugin before unregistering its local marketplace".into(),
        );
    }
    let destination = checked(&profile.join("plugin-agent/marketplaces").join(&source))?;
    let registered = markets(host, "claude")?
        .into_iter()
        .any(|m| m["name"] == source);
    let has_dir = destination.try_exists().map_err(|_| STATE)?;
    let setup_path = record(&profile, host, id, true)?;
    let has_receipt = setup_path.try_exists().map_err(|_| STATE)?;
    if !registered && !has_dir && !has_receipt {
        return Err("no managed local marketplace found for this plugin".into());
    }
    let mut commands = Vec::new();
    let mut notes = Vec::new();
    if registered {
        commands.push(vec![
            "claude".into(),
            "plugin".into(),
            "marketplace".into(),
            "remove".into(),
            "--scope".into(),
            "user".into(),
            source.clone(),
        ]);
        notes.push(format!("Unregister user marketplace '{source}'."));
    }
    if has_dir {
        notes.push(format!(
            "Delete staged marketplace directory {}.",
            destination.display()
        ));
    }
    Ok(UnregisterPreview {
        target: host.as_str(),
        scope: "global",
        profile,
        id: id.into(),
        source,
        destination,
        commands,
        notes,
    })
}

pub(super) fn unregister_apply(
    host: PlatformTarget,
    id: &str,
    approval: &str,
) -> Result<UnregisterPreview, String> {
    let profile = profile(host)?;
    let root = checked(&profile.join("plugin-agent"))?;
    fs::create_dir_all(&root).map_err(|_| STATE)?;
    let _lock = lock(&root)?;
    let preview = unregister_preview(host, id)?;
    if preview.plan_id()? != approval {
        return Err("plan changed. Review a fresh --dry-run".into());
    }
    if let Some(args) = preview.commands.first() {
        let mut cmd = Command::new(&args[0]);
        cmd.args(&args[1..]).current_dir(&profile);
        capture(&mut cmd, Duration::from_secs(60))
            .map_err(|_| "failed unregistering local marketplace")?;
    }
    if preview.destination.try_exists().map_err(|_| STATE)? {
        let dest = checked(&preview.destination)?;
        fs::remove_dir_all(dest).map_err(|_| STATE)?;
    }
    let setup_path = record(&profile, host, id, true)?;
    if setup_path.try_exists().map_err(|_| STATE)? {
        fs::remove_file(&setup_path).map_err(|_| STATE)?;
    }
    Ok(preview)
}

impl Plan {
    pub(in crate::plugins::plan) fn setup_command(&mut self, root: &Path) -> Vec<String> {
        self.permissions.insert(0,format!(
            "Approval required to stage a copy in {} and register the marketplace. Preview installation separately.",
            root.display()
        ));
        vec![
            "claude".into(),
            "plugin".into(),
            "marketplace".into(),
            "add".into(),
            "--scope".into(),
            "user".into(),
            root.display().to_string(),
        ]
    }

    fn destination(&self) -> Result<PathBuf, String> {
        checked(
            &self
                .profile
                .join("plugin-agent/marketplaces")
                .join(&self.source),
        )
    }

    fn index(&self) -> String {
        json!({"name":self.source,"owner":{"name":"Plugin Agent"},
            "plugins":[{"name":self.id,"source":format!("./{}",self.id),"description":"Local plugin managed by Plugin Agent"}]}).to_string()
    }

    fn validate_copy(&self, root: &Path) -> Result<(), String> {
        let index = checked(&root.join(".claude-plugin/marketplace.json"))?;
        let package = checked(&root.join(&self.id))?;
        if !index.is_file()
            || index.metadata().map_err(|_| STATE)?.len() != self.index().len() as u64
            || fs::read_to_string(index).map_err(|_| STATE)? != self.index()
            || package::inspect(ClaudeCode, &package, &self.id)?.revision
                != self.identity()?.revision
        {
            return Err(DRIFT.into());
        }
        Ok(())
    }

    pub(super) fn verify_marketplace(&self, markets: &[Value]) -> Result<(), String> {
        let root = self.destination()?;
        if package::registered(ClaudeCode, markets, &self.source, &self.id)? != root.join(&self.id)
        {
            return Err(DRIFT.into());
        }
        self.validate_copy(&root)
    }

    pub(super) fn resume_setup(
        &mut self,
        host: PlatformTarget,
        source: Source,
        markets: &[Value],
        inventory: Inventory,
        old: &Receipt,
    ) -> Result<(), String> {
        let Source::Package(path) = source else {
            return Err(DRIFT.into());
        };
        self.inspect(host, checked(&path)?, None)?;
        self.source = format!("pa-{}", self.id);
        slug(&self.source).map_err(|_| DRIFT)?;
        if old.action != Action::RegisterMarketplace || old.identity != self.identity()? {
            return Err(DRIFT.into());
        }
        self.permissions
            .insert(0, "Recover an interrupted marketplace registration.".into());
        self.action = Action::RegisterMarketplace;
        self.status = Status::MarketplaceApprovalRequired;
        if markets.iter().any(|m| m["name"] == self.source) {
            self.verify_marketplace(markets)?;
            self.permissions.insert(
                0,
                "Confirm the existing marketplace registration. No installation.".into(),
            );
        } else {
            if inventory
                .available
                .unwrap_or_default()
                .iter()
                .any(|o| same_plugin(&o.id, &self.id))
            {
                return Err("select the existing marketplace first".into());
            }
            let root = self.destination()?;
            if root.try_exists().map_err(|_| STATE)? {
                self.validate_copy(&root)?;
            }
            let command = self.setup_command(&root);
            self.commands.push(command);
        }
        Ok(())
    }

    pub(super) fn refresh_setup(
        &mut self,
        host: PlatformTarget,
        source: Source,
        markets: &[Value],
    ) -> Result<(), String> {
        let Source::Package(path) = source else {
            return Err(DRIFT.into());
        };
        self.inspect(host, checked(&path)?, None)?;
        let name = format!("pa-{}", self.id);
        slug(&name).map_err(|_| DRIFT)?;
        self.source = name.clone();
        self.action = Action::RegisterMarketplace;
        self.status = Status::MarketplaceApprovalRequired;
        let root = self.destination()?;
        if !markets.iter().any(|m| m["name"] == name) {
            return Err("managed local marketplace is not registered".into());
        }
        self.permissions.insert(
            0,
            format!(
                "Refresh staged local marketplace '{name}' at {} with the reviewed package.",
                root.display()
            ),
        );
        Ok(())
    }

    pub(super) fn stage(&self) -> Result<(), String> {
        #[cfg(not(target_os = "linux"))]
        {
            return Err("staging local marketplaces requires Linux".into());
        }
        #[cfg(target_os = "linux")]
        {
            let root = self.destination()?;
            let existing = root.try_exists().map_err(|_| STATE)?;
            if existing && self.validate_copy(&root).is_ok() {
                return Ok(());
            }
            let parent = root.parent().ok_or(STATE)?;
            fs::create_dir_all(parent).map_err(|_| STATE)?;
            let stage = tempfile::tempdir_in(parent).map_err(|_| STATE)?;
            let next = stage.path().join("next");
            fs::create_dir(&next).map_err(|_| STATE)?;
            let meta = next.join(".claude-plugin");
            fs::create_dir(&meta).map_err(|_| STATE)?;
            fs::write(meta.join("marketplace.json"), self.index()).map_err(|_| STATE)?;
            copy(&self.identity()?.package, &next.join(&self.id))?;
            self.validate_copy(&next)?;
            if existing {
                let backup = stage.path().join("previous");
                fs::rename(&root, &backup).map_err(|_| STATE)?;
                if let Err(err) = fs::rename(&next, &root) {
                    let _ = fs::rename(&backup, &root);
                    return Err(format!("{STATE}: {err}"));
                }
            } else {
                use rustix::fs::{CWD, RenameFlags, renameat_with};
                renameat_with(CWD, &next, CWD, &root, RenameFlags::NOREPLACE).map_err(|_| STATE)?;
            }
            Ok(())
        }
    }
}

fn open_regular_nofollow(path: &Path) -> Result<File, String> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, Mode, OFlags, openat};
        let fd = openat(
            CWD,
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| DRIFT)?;
        let file = File::from(fd);
        if !file.metadata().map_err(|_| STATE)?.is_file() {
            return Err(DRIFT.into());
        }
        Ok(file)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let meta = fs::symlink_metadata(path).map_err(|_| STATE)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(DRIFT.into());
        }
        let file = File::open(path).map_err(|_| STATE)?;
        if !file.metadata().map_err(|_| STATE)?.is_file() {
            return Err(DRIFT.into());
        }
        Ok(file)
    }
}

fn copy(src: &Path, dst: &Path) -> Result<(), String> {
    let src_meta = fs::symlink_metadata(src).map_err(|_| STATE)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_dir() {
        return Err(DRIFT.into());
    }
    let mut dirs = vec![(src.to_owned(), dst.to_owned(), 0usize)];
    let mut entry_count = 0usize;
    let mut remaining_bytes = MAX_COPY_BYTES;
    while let Some((from, to, depth)) = dirs.pop() {
        if depth > MAX_COPY_DEPTH {
            return Err("package exceeds maximum directory depth".into());
        }
        fs::create_dir(&to).map_err(|_| STATE)?;
        for entry in fs::read_dir(from).map_err(|_| STATE)? {
            entry_count += 1;
            if entry_count > MAX_COPY_ENTRIES {
                return Err("package exceeds maximum entry count".into());
            }
            let entry = entry.map_err(|_| STATE)?;
            let src_child = entry.path();
            let meta = fs::symlink_metadata(&src_child).map_err(|_| STATE)?;
            if meta.file_type().is_symlink() {
                return Err(DRIFT.into());
            }
            let dest = to.join(entry.file_name());
            if meta.is_dir() {
                dirs.push((src_child, dest, depth + 1));
            } else if meta.is_file() {
                let mut reader = open_regular_nofollow(&src_child)?;
                let mut contents = Vec::new();
                reader
                    .by_ref()
                    .take(remaining_bytes.saturating_add(1))
                    .read_to_end(&mut contents)
                    .map_err(|_| STATE)?;
                remaining_bytes = remaining_bytes
                    .checked_sub(contents.len() as u64)
                    .ok_or("package exceeds maximum byte size")?;
                let mut writer = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&dest)
                    .map_err(|_| STATE)?;
                std::io::Write::write_all(&mut writer, &contents).map_err(|_| STATE)?;
                #[cfg(unix)]
                {
                    let perms = reader.metadata().map_err(|_| STATE)?.permissions();
                    let _ = writer.set_permissions(perms);
                }
            } else {
                return Err(DRIFT.into());
            }
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn copy_rejects_symlinks_and_depth_limit() {
        let base = tempfile::tempdir().unwrap();
        let src = base.path().join("src");
        let dst = base.path().join("dst");
        fs::create_dir_all(&src).unwrap();
        let outside = base.path().join("secret");
        fs::write(&outside, "nope").unwrap();
        std::os::unix::fs::symlink(&outside, src.join("link")).unwrap();
        assert!(copy(&src, &dst).is_err());

        let deep_src = base.path().join("deep");
        let mut cur = deep_src.clone();
        for i in 0..=MAX_COPY_DEPTH + 1 {
            cur = cur.join(format!("d{i}"));
        }
        fs::create_dir_all(&cur).unwrap();
        assert!(copy(&deep_src, &base.path().join("deep-dst")).is_err());
    }

    #[test]
    fn stage_refreshes_existing_marketplace_directory() {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path().join("sample");
        let meta = pkg.join(".claude-plugin");
        fs::create_dir_all(&meta).unwrap();
        fs::write(
            meta.join("plugin.json"),
            r#"{"name":"sample","version":"1.0.0"}"#,
        )
        .unwrap();
        let profile = dir.path().join("profile");
        let mut plan1 = Plan::new(
            ClaudeCode,
            "sample",
            &Source::Package(pkg.clone()),
            profile.clone(),
        );
        plan1.source = "pa-sample".into();
        plan1.inspect(ClaudeCode, pkg.clone(), None).unwrap();
        plan1.stage().unwrap();

        fs::write(
            meta.join("plugin.json"),
            r#"{"name":"sample","version":"2.0.0"}"#,
        )
        .unwrap();
        let mut plan2 = Plan::new(
            ClaudeCode,
            "sample",
            &Source::Package(pkg.clone()),
            profile.clone(),
        );
        plan2.source = "pa-sample".into();
        plan2.inspect(ClaudeCode, pkg, None).unwrap();
        plan2.stage().unwrap();

        let staged_manifest =
            profile.join("plugin-agent/marketplaces/pa-sample/sample/.claude-plugin/plugin.json");
        let raw = fs::read_to_string(staged_manifest).unwrap();
        assert!(raw.contains("2.0.0"));
    }
}
