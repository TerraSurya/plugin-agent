//! Read-only native project component scanner across `Primary`, `MonorepoSubfolder`,
//! and `ExternalTarget` roots (Discussion #71 Phase 1 / Issue #72).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use pa_core::{
    ComponentKind, FolderRole, MemberFolderKind, NativeComponentEntry, PlatformTarget,
    ProjectInventory, ProjectLockfile, RiskTier, TokenEstimate, classify_member_folders,
    classify_ownership, detect_native_collisions, estimate_skill_dir_tokens, estimate_text_tokens,
    extract_frontmatter_paths, load_lockfile, sha256_hex,
};

use crate::source::{AdapterError, AdapterResult};

/// Scans `primary_folder` and every registered `member_folder` strictly read-only,
/// inspecting only known platform convention paths (no unrestricted full-tree walk).
///
/// Symlinks are skipped safely and no files or directories are ever mutated on disk.
pub fn scan_project_inventory(
    primary_folder: &Path,
    member_folders: &[PathBuf],
    overlay_hashes_by_target: &BTreeMap<String, BTreeMap<String, String>>,
    desired_targets: &[(PathBuf, String, String)],
) -> AdapterResult<ProjectInventory> {
    let mut components = Vec::new();

    if is_non_symlink_dir(primary_folder) {
        let primary_lock = load_lockfile(primary_folder).ok();
        let primary_overlay = overlay_hashes_for(overlay_hashes_by_target, primary_folder);
        scan_folder_root(
            primary_folder,
            FolderRole::Primary,
            primary_lock.as_ref(),
            primary_overlay,
            &mut components,
        )?;
    }

    let classified = classify_member_folders(primary_folder, member_folders);
    let primary_lock_for_sub = load_lockfile(primary_folder).ok();
    let primary_overlay_for_sub = overlay_hashes_for(overlay_hashes_by_target, primary_folder);

    for (member_path, kind) in classified {
        if !is_non_symlink_dir(&member_path) {
            continue;
        }
        match kind {
            MemberFolderKind::MonorepoSubfolder { rel_glob } => {
                // Subfolder lock/overlay entries live under the subfolder itself OR the primary lockfile.
                let sub_lock = load_lockfile(&member_path).ok();
                let sub_overlay = overlay_hashes_for(overlay_hashes_by_target, &member_path)
                    .or(primary_overlay_for_sub);
                scan_folder_root(
                    &member_path,
                    FolderRole::MonorepoSubfolder { rel_glob },
                    sub_lock.as_ref().or(primary_lock_for_sub.as_ref()),
                    sub_overlay,
                    &mut components,
                )?;
            }
            MemberFolderKind::ExternalTarget { root, .. } => {
                let ext_lock = load_lockfile(&root).ok();
                let ext_overlay = overlay_hashes_for(overlay_hashes_by_target, &root);
                scan_folder_root(
                    &root,
                    FolderRole::ExternalTarget { root: root.clone() },
                    ext_lock.as_ref(),
                    ext_overlay,
                    &mut components,
                )?;
            }
        }
    }

    components.sort_by(|a, b| {
        a.folder_root
            .cmp(&b.folder_root)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });

    let collisions = detect_native_collisions(&components, desired_targets);
    Ok(ProjectInventory {
        components,
        collisions,
    })
}

fn overlay_hashes_for<'a>(
    map: &'a BTreeMap<String, BTreeMap<String, String>>,
    root: &Path,
) -> Option<&'a BTreeMap<String, String>> {
    let key = root.to_string_lossy();
    map.get(key.as_ref())
}

fn scan_folder_root(
    root: &Path,
    role: FolderRole,
    lockfile: Option<&ProjectLockfile>,
    overlay: Option<&BTreeMap<String, String>>,
    out: &mut Vec<NativeComponentEntry>,
) -> AdapterResult<()> {
    if !is_non_symlink_dir(root) {
        return Ok(());
    }
    let Ok(canon_root) = fs::canonicalize(root) else {
        return Ok(());
    };

    // 1. Folder-root well-known instruction & MCP/hook config files.
    let root_files: &[(&str, ComponentKind, Option<PlatformTarget>, RiskTier)] = &[
        (
            "AGENTS.md",
            ComponentKind::Rule,
            None,
            RiskTier::Tier0Declarative,
        ),
        (
            "CLAUDE.md",
            ComponentKind::Rule,
            Some(PlatformTarget::ClaudeCode),
            RiskTier::Tier0Declarative,
        ),
        (
            ".mcp.json",
            ComponentKind::McpServer,
            Some(PlatformTarget::ClaudeCode),
            RiskTier::Tier2Runtime,
        ),
        (
            ".claude/settings.json",
            ComponentKind::Hook,
            Some(PlatformTarget::ClaudeCode),
            RiskTier::Tier1Executable,
        ),
        (
            ".claude/settings.local.json",
            ComponentKind::Hook,
            Some(PlatformTarget::ClaudeCode),
            RiskTier::Tier1Executable,
        ),
        (
            ".claude/.mcp.json",
            ComponentKind::McpServer,
            Some(PlatformTarget::ClaudeCode),
            RiskTier::Tier2Runtime,
        ),
        (
            ".codex/config.toml",
            ComponentKind::McpServer,
            Some(PlatformTarget::Codex),
            RiskTier::Tier2Runtime,
        ),
        (
            ".opencode/opencode.json",
            ComponentKind::McpServer,
            Some(PlatformTarget::OpenCode),
            RiskTier::Tier2Runtime,
        ),
        (
            "opencode.json",
            ComponentKind::McpServer,
            Some(PlatformTarget::OpenCode),
            RiskTier::Tier2Runtime,
        ),
        (
            ".agents/mcp_config.json",
            ComponentKind::McpServer,
            Some(PlatformTarget::Antigravity),
            RiskTier::Tier2Runtime,
        ),
        (
            ".cursor/mcp.json",
            ComponentKind::McpServer,
            Some(PlatformTarget::Cursor),
            RiskTier::Tier2Runtime,
        ),
    ];

    for &(rel_path, kind, platform, risk_tier) in root_files {
        if let Some(full) = safe_regular_file(root, &canon_root, rel_path) {
            let id = Path::new(rel_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(rel_path)
                .to_string();
            push_file_entry(
                root, &role, rel_path, id, kind, platform, risk_tier, lockfile, overlay, &full, out,
            )?;
        }
    }

    // 2. Targeted platform component directories.
    let skill_dirs: &[(&str, PlatformTarget)] = &[
        (".agents/skills", PlatformTarget::Antigravity),
        (".claude/skills", PlatformTarget::ClaudeCode),
        (".codex/skills", PlatformTarget::Codex),
        (".opencode/skills", PlatformTarget::OpenCode),
        (".cursor/skills", PlatformTarget::Cursor),
    ];
    for &(rel_dir, platform) in skill_dirs {
        scan_skills_dir(
            root,
            &canon_root,
            &role,
            rel_dir,
            platform,
            lockfile,
            overlay,
            out,
        )?;
    }

    let flat_dirs: &[(&str, ComponentKind, PlatformTarget, RiskTier)] = &[
        (
            ".agents/rules",
            ComponentKind::Rule,
            PlatformTarget::Antigravity,
            RiskTier::Tier0Declarative,
        ),
        (
            ".agents/agents",
            ComponentKind::Agent,
            PlatformTarget::Antigravity,
            RiskTier::Tier0Declarative,
        ),
        (
            ".claude/rules",
            ComponentKind::Rule,
            PlatformTarget::ClaudeCode,
            RiskTier::Tier0Declarative,
        ),
        (
            ".claude/agents",
            ComponentKind::Agent,
            PlatformTarget::ClaudeCode,
            RiskTier::Tier0Declarative,
        ),
        (
            ".claude/commands",
            ComponentKind::Command,
            PlatformTarget::ClaudeCode,
            RiskTier::Tier1Executable,
        ),
        (
            ".claude/hooks",
            ComponentKind::Hook,
            PlatformTarget::ClaudeCode,
            RiskTier::Tier1Executable,
        ),
        (
            ".codex/rules",
            ComponentKind::Rule,
            PlatformTarget::Codex,
            RiskTier::Tier0Declarative,
        ),
        (
            ".opencode/rules",
            ComponentKind::Rule,
            PlatformTarget::OpenCode,
            RiskTier::Tier0Declarative,
        ),
        (
            ".opencode/agents",
            ComponentKind::Agent,
            PlatformTarget::OpenCode,
            RiskTier::Tier0Declarative,
        ),
        (
            ".opencode/commands",
            ComponentKind::Command,
            PlatformTarget::OpenCode,
            RiskTier::Tier1Executable,
        ),
        (
            ".opencode/plugins",
            ComponentKind::Hook,
            PlatformTarget::OpenCode,
            RiskTier::Tier1Executable,
        ),
        (
            ".cursor/rules",
            ComponentKind::Rule,
            PlatformTarget::Cursor,
            RiskTier::Tier0Declarative,
        ),
    ];
    for &(rel_dir, kind, platform, risk_tier) in flat_dirs {
        scan_component_dir(
            root,
            &canon_root,
            &role,
            rel_dir,
            kind,
            platform,
            risk_tier,
            lockfile,
            overlay,
            out,
        )?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn scan_skills_dir(
    root: &Path,
    canon_root: &Path,
    role: &FolderRole,
    rel_dir: &str,
    platform: PlatformTarget,
    lockfile: Option<&ProjectLockfile>,
    overlay: Option<&BTreeMap<String, String>>,
    out: &mut Vec<NativeComponentEntry>,
) -> AdapterResult<()> {
    let Some(dir) = safe_dir(root, canon_root, rel_dir) else {
        return Ok(());
    };

    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|source| AdapterError::Io {
            path: dir.clone(),
            source,
        })?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();

    for entry in entries {
        if !is_non_symlink_dir(&entry)
            || !fs::canonicalize(&entry).is_ok_and(|c| c.starts_with(canon_root))
        {
            continue;
        }
        let skill_md = entry.join("SKILL.md");
        if !is_regular_non_symlink_file(&skill_md)
            || !fs::canonicalize(&skill_md).is_ok_and(|c| c.starts_with(canon_root))
        {
            continue;
        }
        let Some(slug) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let rel_path = format!("{rel_dir}/{slug}/SKILL.md");
        let bytes = fs::read(&skill_md).map_err(|source| AdapterError::Io {
            path: skill_md.clone(),
            source,
        })?;
        let text = String::from_utf8_lossy(&bytes);
        let scripts_dir = entry.join("scripts");
        let has_scripts = is_non_symlink_dir(&scripts_dir)
            && fs::canonicalize(&scripts_dir).is_ok_and(|c| c.starts_with(canon_root));
        let risk_tier = if has_scripts {
            RiskTier::Tier1Executable
        } else {
            RiskTier::Tier0Declarative
        };
        let (token_estimate, paths) = match estimate_skill_dir_tokens(&skill_md) {
            Ok(report) => (report.estimate, report.paths),
            Err(_) => {
                let total = estimate_text_tokens(&text);
                (
                    TokenEstimate {
                        tier1_metadata_tokens: 0,
                        tier2_body_tokens: total,
                        tier3_references_tokens: 0,
                        body_lines: text.lines().count(),
                        total_tokens: total,
                    },
                    extract_frontmatter_paths(&text),
                )
            }
        };
        let ownership = classify_ownership(&rel_path, lockfile, overlay);
        out.push(NativeComponentEntry {
            id: slug.to_string(),
            kind: ComponentKind::Skill,
            platform: Some(platform),
            folder_role: role.clone(),
            folder_root: root.to_path_buf(),
            relative_path: rel_path,
            ownership,
            risk_tier,
            token_estimate,
            paths,
            content_hash: sha256_hex(&bytes),
        });
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn scan_component_dir(
    root: &Path,
    canon_root: &Path,
    role: &FolderRole,
    rel_dir: &str,
    kind: ComponentKind,
    platform: PlatformTarget,
    risk_tier: RiskTier,
    lockfile: Option<&ProjectLockfile>,
    overlay: Option<&BTreeMap<String, String>>,
    out: &mut Vec<NativeComponentEntry>,
) -> AdapterResult<()> {
    let Some(dir) = safe_dir(root, canon_root, rel_dir) else {
        return Ok(());
    };

    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|source| AdapterError::Io {
            path: dir.clone(),
            source,
        })?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();

    for entry in entries {
        if !is_regular_non_symlink_file(&entry)
            || !fs::canonicalize(&entry).is_ok_and(|c| c.starts_with(canon_root))
        {
            continue;
        }
        let Some(fname) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let id = entry
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or(fname)
            .to_string();
        let rel_path = format!("{rel_dir}/{fname}");
        push_file_entry(
            root,
            role,
            &rel_path,
            id,
            kind,
            Some(platform),
            risk_tier,
            lockfile,
            overlay,
            &entry,
            out,
        )?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn push_file_entry(
    root: &Path,
    role: &FolderRole,
    rel_path: &str,
    id: String,
    kind: ComponentKind,
    platform: Option<PlatformTarget>,
    risk_tier: RiskTier,
    lockfile: Option<&ProjectLockfile>,
    overlay: Option<&BTreeMap<String, String>>,
    full_path: &Path,
    out: &mut Vec<NativeComponentEntry>,
) -> AdapterResult<()> {
    let bytes = fs::read(full_path).map_err(|source| AdapterError::Io {
        path: full_path.to_path_buf(),
        source,
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let total = estimate_text_tokens(&text);
    let paths = if rel_path.ends_with(".md") {
        extract_frontmatter_paths(&text)
    } else {
        Vec::new()
    };
    let ownership = classify_ownership(rel_path, lockfile, overlay);
    out.push(NativeComponentEntry {
        id,
        kind,
        platform,
        folder_role: role.clone(),
        folder_root: root.to_path_buf(),
        relative_path: rel_path.to_string(),
        ownership,
        risk_tier,
        token_estimate: TokenEstimate {
            tier1_metadata_tokens: if matches!(kind, ComponentKind::Rule) {
                total
            } else {
                0
            },
            tier2_body_tokens: if matches!(kind, ComponentKind::Rule) {
                0
            } else {
                total
            },
            tier3_references_tokens: 0,
            body_lines: text.lines().count(),
            total_tokens: total,
        },
        paths,
        content_hash: sha256_hex(&bytes),
    });
    Ok(())
}

fn safe_join_rel(root: &Path, canon_root: &Path, rel: &str) -> Option<PathBuf> {
    let mut cur = root.to_path_buf();
    let components: Vec<Component<'_>> = Path::new(rel).components().collect();
    if components.is_empty() {
        return None;
    }
    for (idx, comp) in components.iter().enumerate() {
        let Component::Normal(seg) = comp else {
            return None;
        };
        cur.push(seg);
        let meta = fs::symlink_metadata(&cur).ok()?;
        if meta.file_type().is_symlink() {
            return None;
        }
        let is_last = idx + 1 == components.len();
        if !is_last && !meta.is_dir() {
            return None;
        }
    }
    let canon_cur = fs::canonicalize(&cur).ok()?;
    if !canon_cur.starts_with(canon_root) {
        return None;
    }
    Some(cur)
}

fn safe_regular_file(root: &Path, canon_root: &Path, rel: &str) -> Option<PathBuf> {
    let path = safe_join_rel(root, canon_root, rel)?;
    is_regular_non_symlink_file(&path).then_some(path)
}

fn safe_dir(root: &Path, canon_root: &Path, rel: &str) -> Option<PathBuf> {
    let path = safe_join_rel(root, canon_root, rel)?;
    is_non_symlink_dir(&path).then_some(path)
}

fn is_non_symlink_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_dir())
}

fn is_regular_non_symlink_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    use pa_core::{LockEntry, NativeCollisionKind, save_lockfile};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pa-scanner-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir temp");
        dir
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(path, content).expect("write file");
    }

    #[test]
    fn scans_primary_subfolder_external_and_all_platforms() {
        let root = make_temp_dir("full-matrix");
        let primary = root.join("primary");
        let sub = primary.join("services/api");
        let external = root.join("sibling-repo");
        fs::create_dir_all(&sub).expect("mkdir sub");
        fs::create_dir_all(&external).expect("mkdir external");

        // Root instruction and config files
        write_file(&primary.join("AGENTS.md"), "# Workspace rules\n");
        write_file(&primary.join("CLAUDE.md"), "# Claude rules\n");
        write_file(&primary.join(".mcp.json"), r#"{"mcpServers":{}}"#);
        write_file(&primary.join(".claude/settings.json"), r#"{"hooks":{}}"#);
        write_file(&primary.join(".claude/.mcp.json"), r#"{"mcpServers":{}}"#);
        write_file(&primary.join(".codex/config.toml"), "[mcp_servers]\n");
        write_file(&primary.join(".opencode/opencode.json"), r#"{"mcp":{}}"#);

        // Antigravity managed team + native skill with scripts + local overlay rule
        write_file(
            &primary.join(".agents/skills/team-skill/SKILL.md"),
            "---\nname: team-skill\ndescription: Managed team skill\n---\nBody text\n",
        );
        write_file(
            &primary.join(".agents/skills/scripted/SKILL.md"),
            "---\nname: scripted\ndescription: Native skill with scripts\n---\nBody\n",
        );
        write_file(
            &primary.join(".agents/skills/scripted/scripts/run.sh"),
            "#!/bin/sh\n",
        );
        write_file(
            &primary.join(".agents/rules/local-rule.md"),
            "---\npaths:\n  - \"src/**\"\n---\nKeep functions small.\n",
        );

        // Claude Code / Codex / OpenCode dirs
        write_file(&primary.join(".claude/commands/check.md"), "Run checks\n");
        write_file(
            &primary.join(".claude/hooks/guard.sh"),
            "#!/bin/sh\necho ok\n",
        );
        write_file(&primary.join(".codex/rules/style.md"), "Use rustfmt.\n");
        write_file(
            &primary.join(".opencode/agents/reviewer.md"),
            "Review PRs.\n",
        );
        write_file(
            &primary.join(".opencode/plugins/ext.js"),
            "export default {}\n",
        );

        // Monorepo subfolder overlapping AGENTS.md
        write_file(&sub.join("AGENTS.md"), "# API rules\n");
        // External sibling repo
        write_file(
            &external.join(".agents/skills/ext-skill/SKILL.md"),
            "---\nname: ext-skill\ndescription: External skill\n---\nBody\n",
        );

        // Lockfile tracks team-skill in primary
        let mut lock = ProjectLockfile {
            schema_version: 1,
            entries: BTreeMap::new(),
        };
        let mut emitted = BTreeMap::new();
        emitted.insert(".agents/skills/team-skill/SKILL.md".into(), "hash".into());
        lock.entries.insert(
            "team-skill".into(),
            LockEntry {
                component_id: "team-skill".into(),
                source_id: "local".into(),
                source_url: "plugins".into(),
                commit_sha: None,
                content_hash: "hash".into(),
                risk_tier: RiskTier::Tier0Declarative,
                emitted_files: emitted,
                owned_config_keys: Default::default(),
                origin: None,
            },
        );
        save_lockfile(&primary, &lock).expect("save lockfile");

        // Overlay tracks local-rule.md in primary
        let mut overlay_map = BTreeMap::new();
        let mut prim_overlay = BTreeMap::new();
        prim_overlay.insert(".agents/rules/local-rule.md".into(), "ovhash".into());
        overlay_map.insert(primary.to_string_lossy().into_owned(), prim_overlay);

        // Desired catalog injection collides with unmanaged scripted skill
        let desired = vec![(
            primary.clone(),
            "scripted".to_string(),
            ".agents/skills/scripted/SKILL.md".to_string(),
        )];

        let inv = scan_project_inventory(
            &primary,
            &[sub.clone(), external.clone()],
            &overlay_map,
            &desired,
        )
        .expect("scan succeeds");

        let find = |root_dir: &Path, rel: &str| {
            inv.components
                .iter()
                .find(|c| c.folder_root == root_dir && c.relative_path == rel)
                .unwrap_or_else(|| panic!("missing {rel} in {}", root_dir.display()))
        };

        assert_eq!(
            find(&primary, ".agents/skills/team-skill/SKILL.md").ownership,
            pa_core::ComponentOwnership::ManagedTeam
        );
        assert_eq!(
            find(&primary, ".agents/rules/local-rule.md").ownership,
            pa_core::ComponentOwnership::ManagedLocalOverlay
        );
        assert_eq!(
            find(&primary, ".agents/rules/local-rule.md").paths,
            vec!["src/**".to_string()]
        );
        assert_eq!(
            find(&primary, ".agents/skills/scripted/SKILL.md").risk_tier,
            RiskTier::Tier1Executable
        );
        assert_eq!(
            find(&primary, ".claude/hooks/guard.sh").risk_tier,
            RiskTier::Tier1Executable
        );
        assert_eq!(
            find(&primary, ".claude/settings.json").risk_tier,
            RiskTier::Tier1Executable
        );
        assert_eq!(
            find(&primary, ".mcp.json").risk_tier,
            RiskTier::Tier2Runtime
        );
        assert_eq!(
            find(&primary, ".codex/config.toml").risk_tier,
            RiskTier::Tier2Runtime
        );
        assert_eq!(
            find(&primary, ".opencode/opencode.json").risk_tier,
            RiskTier::Tier2Runtime
        );
        assert_eq!(
            find(&external, ".agents/skills/ext-skill/SKILL.md").folder_role,
            FolderRole::ExternalTarget {
                root: external.clone()
            }
        );
        assert!(inv.total_tokens() > 0);
        assert!(inv.native_unmanaged_count() > 0);
        assert!(
            inv.collisions
                .iter()
                .any(|w| w.kind == NativeCollisionKind::CatalogOverridesNative)
        );
        assert!(
            inv.collisions
                .iter()
                .any(|w| w.kind == NativeCollisionKind::MonorepoFolderOverlap)
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinked_files_and_dirs() {
        let root = make_temp_dir("symlinks");
        let primary = root.join("primary");
        let secret = root.join("secret.md");
        write_file(&secret, "do not read");
        fs::create_dir_all(primary.join(".agents/rules")).expect("mkdir rules");
        std::os::unix::fs::symlink(&secret, primary.join(".agents/rules/linked.md"))
            .expect("symlink rule");

        let inv =
            scan_project_inventory(&primary, &[], &BTreeMap::new(), &[]).expect("scan succeeds");
        assert!(inv.components.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
