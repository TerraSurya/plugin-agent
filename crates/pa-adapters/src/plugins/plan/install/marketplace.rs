//! Claude Code user marketplace registration is independent of installation.
use super::*;
use serde_json::json;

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

    pub(super) fn stage(&self) -> Result<(), String> {
        let root = self.destination()?;
        if root.try_exists().map_err(|_| STATE)? {
            return self.validate_copy(&root);
        }
        let parent = root.parent().ok_or(STATE)?;
        fs::create_dir_all(parent).map_err(|_| STATE)?;
        let stage = tempfile::tempdir_in(parent).map_err(|_| STATE)?;
        let meta = stage.path().join(".claude-plugin");
        fs::create_dir(&meta).map_err(|_| STATE)?;
        fs::write(meta.join("marketplace.json"), self.index()).map_err(|_| STATE)?;
        copy(&self.identity()?.package, &stage.path().join(&self.id))?;
        self.validate_copy(stage.path())?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{CWD, RenameFlags, renameat_with};
            renameat_with(CWD, stage.path(), CWD, &root, RenameFlags::NOREPLACE)
                .map_err(|_| STATE)?;
            let _ = stage.keep();
        }
        Ok(())
    }
}

fn copy(src: &Path, dst: &Path) -> Result<(), String> {
    let mut dirs = vec![(src.to_owned(), dst.to_owned())];
    while let Some((from, to)) = dirs.pop() {
        fs::create_dir(&to).map_err(|_| STATE)?;
        for entry in fs::read_dir(from).map_err(|_| STATE)? {
            let entry = entry.map_err(|_| STATE)?;
            let dest = to.join(entry.file_name());
            let kind = entry.file_type().map_err(|_| STATE)?;
            if kind.is_dir() {
                dirs.push((entry.path(), dest))
            } else if kind.is_file() {
                fs::copy(entry.path(), dest).map_err(|_| STATE)?;
            } else {
                return Err(DRIFT.into());
            }
        }
    }
    Ok(())
}
