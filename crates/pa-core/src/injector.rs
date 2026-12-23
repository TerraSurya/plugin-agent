use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::model::{InjectionMode, LockEntry, ProjectLockfile, ProjectManifest, RiskTier};
use crate::sync::{SyncActionKind, SyncPlan, plan_file_sync, sha256_hex};

pub const MANIFEST_REL_PATH: &str = ".plugin-agent/manifest.toml";
pub const LOCKFILE_REL_PATH: &str = ".plugin-agent/lock.json";
const EXCLUDE_BEGIN: &str = "# BEGIN plugin-agent local overlay (managed)";
const EXCLUDE_END: &str = "# END plugin-agent local overlay";

/// A single resolved file ready to be injected into a project's primary folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredInjection {
    pub component_id: String,
    pub source_id: String,
    pub source_url: String,
    pub commit_sha: Option<String>,
    pub risk_tier: RiskTier,
    pub mode: InjectionMode,
    /// Relative path inside `primary_folder` (POSIX-style, e.g. `.agents/skills/foo/SKILL.md`).
    pub target_rel_path: String,
    /// File bytes to emit (UTF-8 text for `SKILL.md`, rules, agents, etc.).
    pub content: Vec<u8>,
    /// Optional `paths:` glob scopes injected into `SKILL.md` frontmatter.
    #[serde(default)]
    pub scope_paths: Vec<String>,
}

impl DesiredInjection {
    /// Returns the final bytes that will be written to disk, injecting `paths:`
    /// into YAML frontmatter when `scope_paths` is non-empty and the target is markdown.
    pub fn rendered_bytes(&self) -> Vec<u8> {
        if self.scope_paths.is_empty() || !self.target_rel_path.ends_with(".md") {
            return self.content.clone();
        }
        match std::str::from_utf8(&self.content) {
            Ok(text) => inject_paths_frontmatter(text, &self.scope_paths).into_bytes(),
            Err(_) => self.content.clone(),
        }
    }
}

/// Result returned after planning or applying a project injection sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InjectionReport {
    pub dry_run: bool,
    pub plan: SyncPlan,
    pub written_files: Vec<String>,
    pub removed_files: Vec<String>,
    pub skipped_conflicts: Vec<String>,
    pub excluded_overlay_paths: Vec<String>,
    pub updated_lockfile: ProjectLockfile,
}

/// Inserts or updates a `paths:` block inside YAML frontmatter so member-folder
/// skills stay scoped to the intended subfolder glob(s).
pub fn inject_paths_frontmatter(markdown: &str, scope_paths: &[String]) -> String {
    if scope_paths.is_empty() {
        return markdown.to_string();
    }
    let trimmed = markdown.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();
    if lines.next().map(str::trim) != Some("---") {
        return markdown.to_string();
    }

    let mut fm_lines = Vec::new();
    let mut body_lines = Vec::new();
    let mut found_end = false;
    for line in lines {
        if !found_end && line.trim() == "---" {
            found_end = true;
            continue;
        }
        if found_end {
            body_lines.push(line);
        } else {
            fm_lines.push(line);
        }
    }
    if !found_end {
        return markdown.to_string();
    }

    // Strip any existing `paths:` scalar/inline/block section before inserting the new one.
    let mut kept = Vec::new();
    let mut skipping_list = false;
    for line in fm_lines {
        let t = line.trim();
        if skipping_list {
            if t.starts_with("- ") || t.is_empty() {
                continue;
            }
            skipping_list = false;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim() == "paths"
        {
            skipping_list = v.trim().is_empty();
            continue;
        }
        kept.push(line.to_string());
    }

    kept.push("paths:".to_string());
    for glob in scope_paths {
        kept.push(format!("  - \"{glob}\""));
    }

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !body_lines.is_empty() {
        out.push_str(&body_lines.join("\n"));
        out.push('\n');
    }
    out
}

/// Computes a conflict-aware [`SyncPlan`] against files currently on disk in `primary_folder`.
pub fn plan_project_injection(
    primary_folder: &Path,
    locked_hashes: &BTreeMap<String, String>,
    desired: &[DesiredInjection],
) -> CoreResult<SyncPlan> {
    let mut desired_hashes = BTreeMap::new();
    let mut candidate_paths = BTreeSet::new();

    for item in desired {
        let bytes = item.rendered_bytes();
        desired_hashes.insert(item.target_rel_path.clone(), sha256_hex(&bytes));
        candidate_paths.insert(item.target_rel_path.clone());
    }
    candidate_paths.extend(locked_hashes.keys().cloned());

    let mut disk_hashes = BTreeMap::new();
    for rel in candidate_paths {
        let full = primary_folder.join(&rel);
        if full.is_file() {
            let bytes = fs::read(&full).map_err(|source| CoreError::Io { path: full, source })?;
            disk_hashes.insert(rel, sha256_hex(&bytes));
        }
    }

    Ok(plan_file_sync(locked_hashes, &disk_hashes, &desired_hashes))
}

/// Applies (or previews when `dry_run = true`) an idempotent multi-folder skill injection.
///
/// - Protects locally edited files (`ConflictLocalModified` is skipped, never clobbered).
/// - Registers `LocalOverlay` entries inside `.git/info/exclude` without touching `.gitignore`.
/// - Updates `ProjectLockfile` with `TeamCommitted` entries only.
pub fn apply_project_injection(
    primary_folder: &Path,
    previous_lock: &ProjectLockfile,
    previous_overlay_hashes: &BTreeMap<String, String>,
    desired: &[DesiredInjection],
    dry_run: bool,
) -> CoreResult<InjectionReport> {
    let mut combined_locked = BTreeMap::new();
    for entry in previous_lock.entries.values() {
        for (rel, hash) in &entry.emitted_files {
            combined_locked.insert(rel.clone(), hash.clone());
        }
    }
    for (rel, hash) in previous_overlay_hashes {
        combined_locked.insert(rel.clone(), hash.clone());
    }

    let plan = plan_project_injection(primary_folder, &combined_locked, desired)?;

    let desired_by_path: BTreeMap<&str, &DesiredInjection> = desired
        .iter()
        .map(|d| (d.target_rel_path.as_str(), d))
        .collect();

    let mut written_files = Vec::new();
    let mut removed_files = Vec::new();
    let mut skipped_conflicts = Vec::new();

    for change in &plan.changes {
        let full = primary_folder.join(&change.relative_path);
        match change.action {
            SyncActionKind::Create | SyncActionKind::Update => {
                if let Some(item) = desired_by_path.get(change.relative_path.as_str()) {
                    if !dry_run {
                        if let Some(parent) = full.parent() {
                            fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                                path: parent.to_path_buf(),
                                source,
                            })?;
                        }
                        fs::write(&full, item.rendered_bytes())
                            .map_err(|source| CoreError::Io { path: full, source })?;
                    }
                    written_files.push(change.relative_path.clone());
                }
            }
            SyncActionKind::Remove => {
                if !dry_run && full.is_file() {
                    fs::remove_file(&full)
                        .map_err(|source| CoreError::Io { path: full, source })?;
                }
                removed_files.push(change.relative_path.clone());
            }
            SyncActionKind::ConflictLocalModified => {
                skipped_conflicts.push(change.relative_path.clone());
            }
            SyncActionKind::Unchanged => {}
        }
    }

    // Collect LocalOverlay paths to keep in `.git/info/exclude`.
    let overlay_paths: Vec<String> = desired
        .iter()
        .filter(|d| d.mode == InjectionMode::LocalOverlay)
        .map(|d| d.target_rel_path.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    if !dry_run && primary_folder.join(".git").is_dir() {
        sync_git_info_exclude(primary_folder, &overlay_paths)?;
    }

    // Build updated team lockfile (TeamCommitted entries only).
    let mut next_entries: BTreeMap<String, LockEntry> = BTreeMap::new();
    for item in desired {
        if item.mode != InjectionMode::TeamCommitted {
            continue;
        }
        let hash = sha256_hex(&item.rendered_bytes());
        let entry = next_entries
            .entry(item.component_id.clone())
            .or_insert_with(|| LockEntry {
                component_id: item.component_id.clone(),
                source_id: item.source_id.clone(),
                source_url: item.source_url.clone(),
                commit_sha: item.commit_sha.clone(),
                content_hash: hash.clone(),
                risk_tier: item.risk_tier,
                emitted_files: BTreeMap::new(),
            });
        entry
            .emitted_files
            .insert(item.target_rel_path.clone(), hash);
    }

    let updated_lockfile = ProjectLockfile {
        schema_version: 1,
        entries: next_entries,
    };

    Ok(InjectionReport {
        dry_run,
        plan,
        written_files,
        removed_files,
        skipped_conflicts,
        excluded_overlay_paths: overlay_paths,
        updated_lockfile,
    })
}

/// Idempotently updates the managed Local Overlay block in `<repo>/.git/info/exclude`,
/// preserving all unrelated user entries.
pub fn sync_git_info_exclude(repo_root: &Path, overlay_paths: &[String]) -> CoreResult<PathBuf> {
    let exclude_path = repo_root.join(".git").join("info").join("exclude");
    let existing = if exclude_path.is_file() {
        fs::read_to_string(&exclude_path).map_err(|source| CoreError::Io {
            path: exclude_path.clone(),
            source,
        })?
    } else {
        String::new()
    };

    let mut kept = Vec::new();
    let mut in_managed = false;
    for line in existing.lines() {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            in_managed = true;
            continue;
        }
        if t == EXCLUDE_END {
            in_managed = false;
            continue;
        }
        if !in_managed {
            kept.push(line.to_string());
        }
    }

    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }

    if !overlay_paths.is_empty() {
        if !kept.is_empty() {
            kept.push(String::new());
        }
        kept.push(EXCLUDE_BEGIN.to_string());
        let sorted: BTreeSet<&str> = overlay_paths.iter().map(String::as_str).collect();
        for p in sorted {
            kept.push(p.to_string());
        }
        kept.push(EXCLUDE_END.to_string());
    }

    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }

    if let Some(parent) = exclude_path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(&exclude_path, out).map_err(|source| CoreError::Io {
        path: exclude_path.clone(),
        source,
    })?;
    Ok(exclude_path)
}

pub fn load_manifest(primary_folder: &Path) -> CoreResult<ProjectManifest> {
    let path = primary_folder.join(MANIFEST_REL_PATH);
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(toml::from_str(&raw)?)
}

pub fn save_manifest(primary_folder: &Path, manifest: &ProjectManifest) -> CoreResult<PathBuf> {
    let path = primary_folder.join(MANIFEST_REL_PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let body = toml::to_string_pretty(manifest)
        .map_err(|e| CoreError::InvalidFrontmatter(format!("failed serializing manifest: {e}")))?;
    fs::write(&path, body).map_err(|source| CoreError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

pub fn load_lockfile(primary_folder: &Path) -> CoreResult<ProjectLockfile> {
    let path = primary_folder.join(LOCKFILE_REL_PATH);
    if !path.exists() {
        return Ok(ProjectLockfile {
            schema_version: 1,
            entries: BTreeMap::new(),
        });
    }
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn save_lockfile(primary_folder: &Path, lockfile: &ProjectLockfile) -> CoreResult<PathBuf> {
    let path = primary_folder.join(LOCKFILE_REL_PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let body = serde_json::to_string_pretty(lockfile)?;
    fs::write(&path, body).map_err(|source| CoreError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let d = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(d.join(".git/info")).expect("mkdir .git/info");
        d
    }

    #[test]
    fn injects_and_replaces_paths_frontmatter() {
        let md = "---\nname: web-skill\ndescription: Web rules\n---\n# Body\n";
        let out = inject_paths_frontmatter(md, &["apps/web/**".into()]);
        assert!(out.contains("paths:\n  - \"apps/web/**\""));
        assert!(out.contains("# Body"));

        let replaced = inject_paths_frontmatter(&out, &["packages/ui/**".into()]);
        assert!(replaced.contains("  - \"packages/ui/**\""));
        assert!(!replaced.contains("apps/web/**"));
    }

    #[test]
    fn syncs_local_overlay_and_team_lockfile_idempotently() {
        let root = temp_dir("pa_inject_test");
        fs::write(root.join(".git/info/exclude"), "*.log\n").expect("seed exclude");

        let desired = vec![
            DesiredInjection {
                component_id: "team-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("aaa111".into()),
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::TeamCommitted,
                target_rel_path: ".agents/skills/team-skill/SKILL.md".into(),
                content: b"---\nname: team-skill\ndescription: Team\n---\nHello\n".to_vec(),
                scope_paths: vec![],
            },
            DesiredInjection {
                component_id: "local-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("aaa111".into()),
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::LocalOverlay,
                target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
                content: b"---\nname: local-skill\ndescription: Local\n---\nBody\n".to_vec(),
                scope_paths: vec!["services/api/**".into()],
            },
        ];

        // Dry run writes nothing.
        let dry = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &desired,
            true,
        )
        .expect("dry run");
        assert_eq!(dry.written_files.len(), 2);
        assert!(!root.join(".agents/skills/team-skill/SKILL.md").exists());

        // Real run writes both, puts only TeamCommitted in lockfile, and updates .git/info/exclude.
        let r1 = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &desired,
            false,
        )
        .expect("apply 1");
        assert_eq!(r1.written_files.len(), 2);
        assert!(r1.updated_lockfile.entries.contains_key("team-skill"));
        assert!(!r1.updated_lockfile.entries.contains_key("local-skill"));

        let exclude = fs::read_to_string(root.join(".git/info/exclude")).expect("exclude");
        assert!(exclude.contains("*.log"));
        assert!(exclude.contains(".agents/skills/local-skill/SKILL.md"));
        assert!(!exclude.contains("team-skill"));

        let local_emitted =
            fs::read_to_string(root.join(".agents/skills/local-skill/SKILL.md")).expect("read");
        assert!(local_emitted.contains("services/api/**"));

        // Second run is a clean no-op (idempotent).
        let overlay_hashes = BTreeMap::from([(
            ".agents/skills/local-skill/SKILL.md".into(),
            sha256_hex(&desired[1].rendered_bytes()),
        )]);
        let r2 = apply_project_injection(
            &root,
            &r1.updated_lockfile,
            &overlay_hashes,
            &desired,
            false,
        )
        .expect("apply 2");
        assert_eq!(r2.plan.pending_mutation_count(), 0);
        assert!(r2.written_files.is_empty());

        // Local user edit triggers conflict protection without clobbering.
        fs::write(
            root.join(".agents/skills/team-skill/SKILL.md"),
            "user custom edit\n",
        )
        .expect("edit");
        let mut desired_v2 = desired.clone();
        desired_v2[0].content =
            b"---\nname: team-skill\ndescription: Team v2\n---\nUpdated\n".to_vec();
        let r3 = apply_project_injection(
            &root,
            &r1.updated_lockfile,
            &overlay_hashes,
            &desired_v2,
            false,
        )
        .expect("apply conflict");
        assert!(
            r3.skipped_conflicts
                .contains(&".agents/skills/team-skill/SKILL.md".to_string())
        );
        let kept =
            fs::read_to_string(root.join(".agents/skills/team-skill/SKILL.md")).expect("kept");
        assert_eq!(kept, "user custom edit\n");

        let _ = fs::remove_dir_all(&root);
    }
}
