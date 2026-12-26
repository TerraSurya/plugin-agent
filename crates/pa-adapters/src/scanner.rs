//! Read-only native project component scanner across `Primary`, `MonorepoSubfolder`,
//! and `ExternalTarget` roots (Discussion #71 Phase 1 / Issue #72).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use pa_core::frontmatter::{parse_frontmatter, split_frontmatter_optional};
use pa_core::{
    ComponentKind, ComponentOwnership, ConfigFormat, FolderRole, MemberFolderKind,
    NativeComponentEntry, PlatformTarget, ProjectInventory, ProjectLockfile, RiskTier,
    TokenEstimate, classify_member_folders, classify_ownership, decode_overlay_config_key,
    detect_native_collisions, estimate_skill_dir_tokens, estimate_text_tokens,
    extract_frontmatter_paths, load_lockfile, normalize_lexical, sha256_hex,
    validate_relative_path, walk_files_no_symlinks,
};

use crate::platform::targets::ALL_PLATFORM_SPECS;
use crate::sniffer::{
    codex_toml_has_mcp, file_has_non_empty_hooks_json, file_has_non_empty_mcp_json,
};
use crate::source::{AdapterError, AdapterResult};

/// Scans `primary_folder` and every registered `member_folder` strictly read-only,
/// inspecting known platform convention paths derived from [`ALL_PLATFORM_SPECS`].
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

    for (member_path, kind) in classified {
        if !is_non_symlink_dir(&member_path) {
            continue;
        }
        match kind {
            MemberFolderKind::MonorepoSubfolder { rel_glob } => {
                // Only inspect the subfolder's own lockfile/overlay; never apply primary
                // lockfile entries against unprefixed subfolder-relative paths.
                let sub_lock = load_lockfile(&member_path).ok();
                let sub_overlay = overlay_hashes_for(overlay_hashes_by_target, &member_path);
                scan_folder_root(
                    &member_path,
                    FolderRole::MonorepoSubfolder { rel_glob },
                    sub_lock.as_ref(),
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
    let raw_key = root.to_string_lossy();
    if let Some(found) = map.get(raw_key.as_ref()) {
        return Some(found);
    }
    let norm = normalize_lexical(root);
    let norm_key = norm.to_string_lossy();
    if let Some(found) = map.get(norm_key.as_ref()) {
        return Some(found);
    }
    let canon = fs::canonicalize(root).ok();
    if let Some(ref c) = canon
        && let Some(found) = map.get(c.to_string_lossy().as_ref())
    {
        return Some(found);
    }
    // Also match unnormalized keys stored in `map` (e.g. `/repo/.` or `/repo/a/../`).
    for (k, v) in map {
        let kp = Path::new(k);
        if normalize_lexical(kp) == norm {
            return Some(v);
        }
        if let Some(ref c) = canon
            && fs::canonicalize(kp).ok().as_ref() == Some(c)
        {
            return Some(v);
        }
    }
    None
}

fn classify_entry_ownership(
    rel_path: &str,
    lockfile: Option<&ProjectLockfile>,
    overlay: Option<&BTreeMap<String, String>>,
) -> ComponentOwnership {
    let direct = classify_ownership(rel_path, lockfile, overlay);
    if direct != ComponentOwnership::NativeUnmanaged {
        return direct;
    }
    if let Some(lock) = lockfile
        && lock
            .entries
            .values()
            .any(|entry| entry.owned_config_keys.contains_key(rel_path))
    {
        return ComponentOwnership::ManagedTeam;
    }
    if let Some(ov) = overlay
        && ov
            .keys()
            .any(|k| decode_overlay_config_key(k).is_some_and(|(r, _)| r == rel_path))
    {
        return ComponentOwnership::ManagedLocalOverlay;
    }
    ComponentOwnership::NativeUnmanaged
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

    // 1. Folder-root well-known instruction files.
    let instruction_files: &[(&str, ComponentKind, Option<PlatformTarget>, RiskTier)] = &[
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
    ];
    for &(rel_path, kind, platform, risk_tier) in instruction_files {
        if let Some(full) = safe_regular_file(root, rel_path) {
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

    // 2. MCP and hook config files from PlatformSpec (only tagged when non-empty keys exist).
    let mut seen_config = BTreeSet::new();
    for spec in &ALL_PLATFORM_SPECS {
        for &rel_path in spec.mcp_config_paths {
            if !seen_config.insert(("mcp", rel_path)) {
                continue;
            }
            if let Some(full) = safe_regular_file(root, rel_path) {
                let has_mcp = match spec.mcp_config_format {
                    ConfigFormat::Json => file_has_non_empty_mcp_json(&full),
                    ConfigFormat::Toml => codex_toml_has_mcp(&full),
                };
                if !has_mcp {
                    continue;
                }
                let id = Path::new(rel_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel_path)
                    .to_string();
                push_file_entry(
                    root,
                    &role,
                    rel_path,
                    id,
                    ComponentKind::McpServer,
                    Some(spec.target),
                    RiskTier::Tier2Runtime,
                    lockfile,
                    overlay,
                    &full,
                    out,
                )?;
            }
        }
        for &rel_path in spec.hook_config_paths {
            if !seen_config.insert(("hook", rel_path)) {
                continue;
            }
            if let Some(full) = safe_regular_file(root, rel_path)
                && file_has_non_empty_hooks_json(&full)
            {
                let id = Path::new(rel_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel_path)
                    .to_string();
                push_file_entry(
                    root,
                    &role,
                    rel_path,
                    id,
                    ComponentKind::Hook,
                    Some(spec.target),
                    RiskTier::Tier1Executable,
                    lockfile,
                    overlay,
                    &full,
                    out,
                )?;
            }
        }
    }

    // 3. Skill directories from PlatformSpec (deduplicating shared `.agents/skills` + legacy dirs).
    let mut seen_skill_dirs = BTreeSet::new();
    for spec in &ALL_PLATFORM_SPECS {
        for &rel_dir in std::iter::once(&spec.skills_dir).chain(spec.extra_scan_skill_dirs.iter()) {
            if seen_skill_dirs.insert(rel_dir) {
                scan_skills_dir(
                    root,
                    &canon_root,
                    &role,
                    rel_dir,
                    spec.target,
                    lockfile,
                    overlay,
                    out,
                )?;
            }
        }
    }

    // 4. Component directories (rules, agents, commands, hooks) from PlatformSpec, scanned recursively.
    let mut seen_comp_dirs = BTreeSet::new();
    for spec in &ALL_PLATFORM_SPECS {
        let mut dir_specs: Vec<(&str, ComponentKind, RiskTier)> = Vec::new();
        if let Some(dir) = spec.rules_dir {
            dir_specs.push((dir, ComponentKind::Rule, RiskTier::Tier0Declarative));
        }
        for &dir in spec.extra_scan_rule_dirs {
            dir_specs.push((dir, ComponentKind::Rule, RiskTier::Tier0Declarative));
        }
        if let Some(dir) = spec.agents_dir {
            dir_specs.push((dir, ComponentKind::Agent, RiskTier::Tier0Declarative));
        }
        if let Some(dir) = spec.commands_dir {
            dir_specs.push((dir, ComponentKind::Command, RiskTier::Tier1Executable));
        }
        for &dir in spec.hooks_scan_dirs {
            dir_specs.push((dir, ComponentKind::Hook, RiskTier::Tier1Executable));
        }
        for (rel_dir, kind, risk_tier) in dir_specs {
            if seen_comp_dirs.insert(rel_dir) {
                scan_component_dir(
                    root,
                    &role,
                    rel_dir,
                    kind,
                    spec.target,
                    risk_tier,
                    lockfile,
                    overlay,
                    out,
                )?;
            }
        }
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
    let Some(dir) = safe_dir(root, rel_dir) else {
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
        let ownership = classify_entry_ownership(&rel_path, lockfile, overlay);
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
    role: &FolderRole,
    rel_dir: &str,
    kind: ComponentKind,
    platform: PlatformTarget,
    risk_tier: RiskTier,
    lockfile: Option<&ProjectLockfile>,
    overlay: Option<&BTreeMap<String, String>>,
    out: &mut Vec<NativeComponentEntry>,
) -> AdapterResult<()> {
    let Some(dir) = safe_dir(root, rel_dir) else {
        return Ok(());
    };

    let files = walk_files_no_symlinks(&dir).map_err(|err| AdapterError::Unavailable {
        id: dir.display().to_string(),
        reason: err.to_string(),
    })?;
    for entry in files {
        let Ok(inner_rel) = entry.strip_prefix(&dir) else {
            continue;
        };
        let inner_posix = inner_rel.to_string_lossy().replace('\\', "/");
        let Some(fname) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let stem = entry.file_stem().and_then(|n| n.to_str()).unwrap_or(fname);
        let dir_parts: Vec<&str> = inner_rel
            .parent()
            .into_iter()
            .flat_map(|p| p.components())
            .filter_map(|c| c.as_os_str().to_str())
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        let id = if dir_parts.is_empty() {
            stem.to_string()
        } else {
            format!("{}-{stem}", dir_parts.join("-"))
        };
        let rel_path = format!("{rel_dir}/{inner_posix}");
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

fn extract_mdc_globs(input: &str) -> Vec<String> {
    let Some(split) = split_frontmatter_optional(input) else {
        return Vec::new();
    };
    let Ok(mut parsed) = parse_frontmatter(&split.frontmatter_lines) else {
        return Vec::new();
    };
    if let Some(list) = parsed.lists.remove("globs") {
        return list
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(scalar) = parsed.scalars.remove("globs") {
        return scalar
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    Vec::new()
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
    let paths = if rel_path.ends_with(".mdc") {
        extract_mdc_globs(&text)
    } else if rel_path.ends_with(".md") {
        extract_frontmatter_paths(&text)
    } else {
        Vec::new()
    };
    let ownership = classify_entry_ownership(rel_path, lockfile, overlay);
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

fn safe_regular_file(root: &Path, rel: &str) -> Option<PathBuf> {
    let path = validate_relative_path(root, rel).ok()?;
    is_regular_non_symlink_file(&path).then_some(path)
}

fn safe_dir(root: &Path, rel: &str) -> Option<PathBuf> {
    let path = validate_relative_path(root, rel).ok()?;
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

    use pa_core::{
        LockEntry, NativeCollisionKind, OwnedKeyEntry, encode_overlay_config_key, save_lockfile,
    };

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

        // Root instruction and non-empty config files
        write_file(&primary.join("AGENTS.md"), "# Workspace rules\n");
        write_file(&primary.join("CLAUDE.md"), "# Claude rules\n");
        write_file(
            &primary.join(".mcp.json"),
            r#"{"mcpServers":{"s":{"command":"npx"}}}"#,
        );
        write_file(
            &primary.join(".claude/settings.json"),
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash"}]}}"#,
        );
        write_file(
            &primary.join(".claude/.mcp.json"),
            r#"{"mcpServers":{"c":{"command":"uvx"}}}"#,
        );
        write_file(
            &primary.join(".codex/config.toml"),
            "[mcp_servers.cx]\ncommand = \"npx\"\n",
        );
        write_file(
            &primary.join(".opencode/opencode.json"),
            r#"{"mcp":{"servers":{"oc":{"type":"local","command":["npx"],"disabled":false}}}}"#,
        );

        // Antigravity managed team + native skill with scripts + local overlay rule + nested rule + cursor mdc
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
        write_file(
            &primary.join(".agents/rules/nested/sec.md"),
            "---\npaths: [\"crates/**\"]\n---\nNested security rule.\n",
        );
        write_file(
            &primary.join(".cursor/rules/ui.mdc"),
            "---\ndescription: UI rule\nglobs: apps/web/**, packages/ui/**\n---\nKeep UI clean.\n",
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

        // Monorepo subfolder overlapping AGENTS.md and defining its own unmanaged skill
        write_file(&sub.join("AGENTS.md"), "# API rules\n");
        write_file(
            &sub.join(".agents/skills/team-skill/SKILL.md"),
            "---\nname: team-skill\ndescription: Subfolder unmanaged copy\n---\nBody\n",
        );
        // External sibling repo
        write_file(
            &external.join(".agents/skills/ext-skill/SKILL.md"),
            "---\nname: ext-skill\ndescription: External skill\n---\nBody\n",
        );

        // Lockfile tracks team-skill AND owns a key in .mcp.json in primary only
        let mut lock = ProjectLockfile {
            schema_version: 1,
            entries: BTreeMap::new(),
        };
        let mut emitted = BTreeMap::new();
        emitted.insert(".agents/skills/team-skill/SKILL.md".into(), "hash".into());
        let mut owned_keys = BTreeMap::new();
        owned_keys.insert(
            ".mcp.json".into(),
            vec![OwnedKeyEntry {
                key_path: "/mcpServers/s".into(),
                value_hash: "kh".into(),
            }],
        );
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
                owned_config_keys: owned_keys,
                origin: None,
            },
        );
        save_lockfile(&primary, &lock).expect("save lockfile");

        // Overlay tracks local-rule.md and a key in .opencode/opencode.json via unnormalized path
        let mut overlay_map = BTreeMap::new();
        let mut prim_overlay = BTreeMap::new();
        prim_overlay.insert(".agents/rules/local-rule.md".into(), "ovhash".into());
        prim_overlay.insert(
            encode_overlay_config_key(".opencode/opencode.json", "/mcp/servers/oc"),
            "ochash".into(),
        );
        overlay_map.insert(
            primary.join(".").to_string_lossy().into_owned(),
            prim_overlay,
        );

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
            ComponentOwnership::ManagedTeam
        );
        assert_eq!(
            find(&primary, ".mcp.json").ownership,
            ComponentOwnership::ManagedTeam
        );
        assert_eq!(
            find(&primary, ".opencode/opencode.json").ownership,
            ComponentOwnership::ManagedLocalOverlay
        );
        // Subfolder MUST NOT inherit primary lockfile ownership.
        assert_eq!(
            find(&sub, ".agents/skills/team-skill/SKILL.md").ownership,
            ComponentOwnership::NativeUnmanaged
        );
        assert_eq!(
            find(&primary, ".agents/rules/local-rule.md").ownership,
            ComponentOwnership::ManagedLocalOverlay
        );
        assert_eq!(
            find(&primary, ".agents/rules/nested/sec.md").id,
            "nested-sec"
        );
        assert_eq!(
            find(&primary, ".cursor/rules/ui.mdc").paths,
            vec!["apps/web/**".to_string(), "packages/ui/**".to_string()]
        );
        assert_eq!(
            find(&external, ".agents/skills/ext-skill/SKILL.md").folder_role,
            FolderRole::ExternalTarget {
                root: external.clone()
            }
        );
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

    #[test]
    fn skips_config_files_without_mcp_or_hook_keys() {
        let root = make_temp_dir("empty-configs");
        write_file(&root.join(".codex/config.toml"), "model = \"gpt-5\"\n");
        write_file(&root.join(".claude/settings.json"), r#"{"theme":"dark"}"#);
        write_file(&root.join(".mcp.json"), r#"{"mcpServers":{}}"#);
        write_file(&root.join("opencode.json"), r#"{"model":"claude"}"#);

        let inv = scan_project_inventory(&root, &[], &BTreeMap::new(), &[]).expect("scan");
        assert!(inv.components.is_empty());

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
