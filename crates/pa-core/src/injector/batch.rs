//! A sync keeps file contents in memory until the last metadata save succeeds.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::{
    atomic_write_bytes, atomic_write_with_permissions, refuse_symlink_ancestors,
};

struct Change {
    path: PathBuf,
    before: Option<(Vec<u8>, fs::Permissions)>,
    after: Option<Vec<u8>>,
}

#[derive(Default)]
pub(super) struct FileBatch {
    changes: Vec<Change>,
    index: BTreeMap<PathBuf, usize>,
}

fn io_error(path: &Path, source: std::io::Error) -> CoreError {
    CoreError::Io {
        path: path.to_owned(),
        source,
    }
}

fn snapshot(path: &Path) -> CoreResult<Option<(Vec<u8>, fs::Permissions)>> {
    if let Some(parent) = path.parent() {
        refuse_symlink_ancestors(parent)?;
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            let bytes = fs::read(path).map_err(|e| io_error(path, e))?;
            Ok(Some((bytes, meta.permissions())))
        }
        Ok(_) => Err(CoreError::PathGuard {
            path: path.to_owned(),
            message: "sync requires a regular file or a missing path".into(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(path, e)),
    }
}

impl Change {
    // Avoid overwriting an intervening edit, including during recovery.
    fn check(&self, expected: Option<&[u8]>) -> CoreResult<()> {
        let current = snapshot(&self.path)?;
        if current.as_ref().map(|(bytes, _)| bytes.as_slice()) != expected {
            return Err(CoreError::PathGuard {
                path: self.path.clone(),
                message: "file changed during sync".into(),
            });
        }
        Ok(())
    }

    fn apply(&self) -> CoreResult<()> {
        self.check(self.before.as_ref().map(|(bytes, _)| bytes.as_slice()))?;
        match &self.after {
            Some(bytes) => atomic_write_bytes(&self.path, bytes),
            None => fs::remove_file(&self.path).map_err(|e| io_error(&self.path, e)),
        }
    }

    fn restore(&self) -> CoreResult<()> {
        self.check(self.after.as_deref())?;
        match &self.before {
            Some((bytes, perms)) => {
                atomic_write_with_permissions(&self.path, bytes, Some(perms.clone()))
            }
            None => fs::remove_file(&self.path).map_err(|e| io_error(&self.path, e)),
        }
    }
}

impl FileBatch {
    pub(super) fn stage(&mut self, path: PathBuf, after: Option<Vec<u8>>) -> CoreResult<()> {
        // Linked worktrees can share one Git exclusion file.
        if let Some(index) = self.index.get(&path) {
            if self.changes[*index].after == after {
                return Ok(());
            }
            return Err(CoreError::ConfigMerge {
                path,
                message: "incompatible writes to the same sync destination".into(),
            });
        }
        let before = snapshot(&path)?;
        if before.as_ref().map(|(bytes, _)| bytes.as_slice()) != after.as_deref() {
            self.index.insert(path.clone(), self.changes.len());
            self.changes.push(Change {
                path,
                before,
                after,
            });
        }
        Ok(())
    }

    pub(super) fn commit(self, finish: impl FnOnce() -> CoreResult<()>) -> CoreResult<()> {
        self.commit_using(Change::apply, finish)
    }

    fn commit_using(
        self,
        mut apply: impl FnMut(&Change) -> CoreResult<()>,
        finish: impl FnOnce() -> CoreResult<()>,
    ) -> CoreResult<()> {
        let mut applied = 0;
        let result = self
            .changes
            .iter()
            .try_for_each(|change| {
                apply(change)?;
                applied += 1;
                Ok(())
            })
            .and_then(|()| finish());
        if let Err(cause) = result {
            let failures: Vec<_> = self.changes[..applied]
                .iter()
                .rev()
                .filter_map(|change| change.restore().err())
                .map(|err| err.to_string())
                .collect();
            if failures.is_empty() {
                return Err(cause);
            }
            return Err(CoreError::Rollback {
                cause: Box::new(cause),
                failures: failures.join(" | "),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::injector::*;
    use crate::{
        ConfigFormat, ConfigKeyPatch, DesiredConfigPatch, InjectionMode, ProjectManifest, RiskTier,
    };

    fn payload(path: &str, content: &[u8]) -> DesiredInjection {
        DesiredInjection {
            component_id: path.into(),
            source_id: "fixture".into(),
            source_url: "local".into(),
            commit_sha: None,
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: path.into(),
            content: content.into(),
            scope_paths: vec![],
        }
    }

    fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        crate::walk_files_no_symlinks(root)
            .unwrap()
            .into_iter()
            .map(|path| {
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect()
    }

    #[test]
    fn later_write_and_metadata_failures_restore_both_targets() {
        let primary = super::super::tests::temp_dir("batch-primary");
        let member = super::super::tests::temp_dir("batch-member");
        let members = std::slice::from_ref(&member);
        let manifest = ProjectManifest::default();
        let overlay = BTreeMap::new();
        let old = [
            payload("update.md", b"old"),
            payload("remove.md", b"remove"),
        ];
        apply_multi_target_injection(
            &primary,
            members,
            &[],
            &old,
            &overlay,
            Some(&manifest),
            false,
        )
        .unwrap();
        fs::write(primary.join(".mcp.json"), b"{ \"unrelated\" : true }\n").unwrap();
        // Exercise absent as well as pre-existing metadata.
        fs::remove_file(member.join(MANIFEST_REL_PATH)).unwrap();
        fs::remove_file(member.join(".git/info/exclude")).unwrap();
        let original = [files(&primary), files(&member)];

        let mut new = payload("new.md", b"local");
        new.mode = InjectionMode::LocalOverlay;
        let desired = [new, payload("update.md", b"changed")];
        let patches = [DesiredConfigPatch {
            component_id: "server".into(),
            source_id: "fixture".into(),
            source_url: "local".into(),
            commit_sha: "abc".into(),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: ".mcp.json".into(),
            format: ConfigFormat::Json,
            patches: vec![ConfigKeyPatch {
                key_path: "/mcpServers/demo".into(),
                serialized_value: r#"{"command":"echo"}"#.into(),
            }],
        }];
        let updated = ProjectManifest {
            token_budget: Some(1234),
            ..manifest
        };
        let prepare = || {
            prepare_multi_target_injection(
                &primary,
                members,
                &[],
                &desired,
                &patches,
                &overlay,
                Some(&updated),
                false,
            )
            .unwrap()
        };
        for rel in [
            "update.md",
            ".mcp.json",
            ".git/info/exclude",
            LOCKFILE_REL_PATH,
            MANIFEST_REL_PATH,
        ] {
            let fail_at = member.join(rel);
            let err = prepare()
                .batch
                .commit_using(
                    |change| {
                        if change.path == fail_at {
                            assert_eq!(fs::read(primary.join("update.md")).unwrap(), b"changed");
                            assert!(!primary.join("remove.md").exists());
                            assert!(primary.join("new.md").is_file());
                            assert!(
                                fs::read_to_string(primary.join(".mcp.json"))
                                    .unwrap()
                                    .contains("demo")
                            );
                            assert_ne!(files(&primary), original[0]);
                            return Err(io_error(
                                &fail_at,
                                std::io::Error::other("injected write failure"),
                            ));
                        }
                        change.apply()
                    },
                    || panic!("failed write must prevent the final save"),
                )
                .unwrap_err();
            assert!(matches!(err, CoreError::Io { path, .. } if path == fail_at));
            assert_eq!(
                [files(&primary), files(&member)],
                original,
                "failure at {rel}"
            );
        }

        let err = prepare()
            .commit_with(|_| {
                assert!(member.join(MANIFEST_REL_PATH).exists());
                Err(io_error(
                    &primary,
                    std::io::Error::other("final save failed"),
                ))
            })
            .unwrap_err();
        assert!(err.to_string().contains("final save failed"));
        assert_eq!([files(&primary), files(&member)], original);
    }

    #[test]
    fn recovery_preserves_intervening_edits_and_reports_incomplete_rollback() {
        let root = super::super::tests::temp_dir("batch-recovery");
        let mut batch = FileBatch::default();
        let first = root.join("first");
        let second = root.join("second");
        batch.stage(first.clone(), Some(vec![1])).unwrap();
        batch.stage(second.clone(), Some(vec![2])).unwrap();
        let err = batch
            .commit(|| {
                fs::write(&second, b"external edit").unwrap();
                Err(io_error(&root, std::io::Error::other("original failure")))
            })
            .unwrap_err();
        assert!(!first.exists());
        assert_eq!(fs::read(second).unwrap(), b"external edit");
        let message = err.to_string();
        for expected in ["rollback incomplete", "second", "original failure"] {
            assert!(message.contains(expected), "{message}");
        }
    }
}
