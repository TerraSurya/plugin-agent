use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Action computed by the diff/sync planner for a single managed target file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncActionKind {
    Create,
    Update,
    Unchanged,
    Remove,
    /// Target file on disk was modified outside Plugin Agent (checksum mismatch).
    ConflictLocalModified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedFileChange {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub previous_hash: Option<String>,
    pub desired_hash: Option<String>,
    pub current_disk_hash: Option<String>,
}

/// Deterministic sync plan produced before mutating any workspace files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPlan {
    pub changes: Vec<PlannedFileChange>,
}

impl SyncPlan {
    pub fn has_conflicts(&self) -> bool {
        self.changes
            .iter()
            .any(|c| c.action == SyncActionKind::ConflictLocalModified)
    }

    pub fn pending_mutation_count(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| !matches!(c.action, SyncActionKind::Unchanged))
            .count()
    }
}

/// Computes lowercase hex SHA-256 hash of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Computes a conflict-aware file sync plan from:
/// - `locked_hashes`: hashes last emitted by Plugin Agent (`lock.json` / local state)
/// - `disk_hashes`: hashes currently present on disk
/// - `desired_hashes`: hashes that the new sync wants to emit
pub fn plan_file_sync(
    locked_hashes: &BTreeMap<String, String>,
    disk_hashes: &BTreeMap<String, String>,
    desired_hashes: &BTreeMap<String, String>,
) -> SyncPlan {
    let mut all_paths = std::collections::BTreeSet::new();
    all_paths.extend(locked_hashes.keys().cloned());
    all_paths.extend(desired_hashes.keys().cloned());

    let mut changes = Vec::with_capacity(all_paths.len());

    for path in all_paths {
        let locked = locked_hashes.get(&path).cloned();
        let disk = disk_hashes.get(&path).cloned();
        let desired = desired_hashes.get(&path).cloned();

        let locally_modified = match (&locked, &disk) {
            (Some(l), Some(d)) => l != d,
            (None, Some(_)) => true,
            _ => false,
        };

        let action = match (&desired, &disk) {
            (Some(_), None) => SyncActionKind::Create,
            (Some(want), Some(cur)) if want == cur => SyncActionKind::Unchanged,
            (Some(_), Some(_)) if locally_modified => SyncActionKind::ConflictLocalModified,
            (Some(_), Some(_)) => SyncActionKind::Update,
            (None, None) => SyncActionKind::Unchanged,
            (None, Some(_)) if locally_modified => SyncActionKind::ConflictLocalModified,
            (None, Some(_)) => SyncActionKind::Remove,
        };

        changes.push(PlannedFileChange {
            relative_path: path,
            action,
            previous_hash: locked,
            desired_hash: desired,
            current_disk_hash: disk,
        });
    }

    SyncPlan { changes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_local_edit_conflict_before_overwriting() {
        let h_v1 = sha256_hex(b"v1");
        let h_v2 = sha256_hex(b"v2");
        let h_user = sha256_hex(b"user edited");

        let locked = BTreeMap::from([("skills/a/SKILL.md".into(), h_v1.clone())]);
        let disk = BTreeMap::from([("skills/a/SKILL.md".into(), h_user)]);
        let desired = BTreeMap::from([("skills/a/SKILL.md".into(), h_v2)]);

        let plan = plan_file_sync(&locked, &disk, &desired);
        assert!(plan.has_conflicts());
        assert_eq!(
            plan.changes[0].action,
            SyncActionKind::ConflictLocalModified
        );
    }

    #[test]
    fn plans_clean_create_update_and_remove() {
        let h1 = sha256_hex(b"1");
        let h2 = sha256_hex(b"2");

        let locked = BTreeMap::from([("old.md".into(), h1.clone()), ("upd.md".into(), h1.clone())]);
        let disk = BTreeMap::from([("old.md".into(), h1.clone()), ("upd.md".into(), h1)]);
        let desired = BTreeMap::from([("upd.md".into(), h2.clone()), ("new.md".into(), h2)]);

        let plan = plan_file_sync(&locked, &disk, &desired);
        assert!(!plan.has_conflicts());
        let map: BTreeMap<_, _> = plan
            .changes
            .into_iter()
            .map(|c| (c.relative_path, c.action))
            .collect();
        assert_eq!(map["new.md"], SyncActionKind::Create);
        assert_eq!(map["upd.md"], SyncActionKind::Update);
        assert_eq!(map["old.md"], SyncActionKind::Remove);
    }
}
