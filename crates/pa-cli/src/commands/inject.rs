//! Project injection command and local-overlay hash persistence helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pa_adapters::{
    adapter_for, collect_component_config_patch, collect_component_emitted_files,
    combine_hook_patches, index_upstream_tree, resolve_head_sha,
};
use pa_core::{
    ComponentKind, DesiredInjection, InjectionMode, PlatformTarget,
    apply_project_injection_with_patches, canonical_value_hash, decode_overlay_config_key,
    encode_overlay_config_key, load_lockfile, save_lockfile, sha256_hex, sync_git_info_exclude,
};

#[allow(clippy::too_many_arguments)]
pub fn inject(
    json: bool,
    project: PathBuf,
    source: PathBuf,
    source_id: String,
    target: String,
    skills: Vec<String>,
    scopes: Vec<String>,
    overlay: bool,
    include_scripts: bool,
    prune: bool,
    dry_run: bool,
) -> Result<ExitCode, String> {
    let platform: PlatformTarget = target.parse()?;
    let adapter = adapter_for(platform);
    let commit_sha = resolve_head_sha(&source).ok();
    let index = index_upstream_tree(&source_id, "local", "main", commit_sha, &source)
        .map_err(|e| e.to_string())?;
    let mode = if overlay {
        InjectionMode::LocalOverlay
    } else {
        InjectionMode::TeamCommitted
    };

    let mut desired = Vec::new();
    let mut desired_patches = Vec::new();
    let mut desired_hook_patches = Vec::new();
    for skill_id in &skills {
        let comp = index
            .components
            .iter()
            .find(|c| c.kind == ComponentKind::Skill && &c.id == skill_id)
            .or_else(|| index.components.iter().find(|c| &c.id == skill_id))
            .ok_or_else(|| format!("component `{skill_id}` not found in source index"))?;
        let src_file = source.join(&comp.relative_path);
        if adapter.config_target_for(&project, comp.kind).is_some() {
            if let Some(mut patch) =
                collect_component_config_patch(adapter.as_ref(), &project, comp, &src_file, mode)
                    .map_err(|e| e.to_string())?
            {
                patch.source_url = index.source_url.clone();
                patch.commit_sha = index.commit_sha.clone().unwrap_or_default();
                if comp.kind == ComponentKind::Hook {
                    desired_hook_patches.push(patch);
                } else {
                    desired_patches.push(patch);
                }
            }
        } else {
            let emitted = collect_component_emitted_files(
                adapter.as_ref(),
                comp.kind,
                &comp.id,
                &src_file,
                include_scripts,
            )
            .map_err(|e| e.to_string())?;
            for (target_rel, content) in emitted {
                desired.push(DesiredInjection {
                    component_id: comp.id.clone(),
                    source_id: index.source_id.clone(),
                    source_url: index.source_url.clone(),
                    commit_sha: index.commit_sha.clone(),
                    risk_tier: comp.risk_tier,
                    mode,
                    target_rel_path: target_rel,
                    content,
                    scope_paths: scopes.clone(),
                });
            }
        }
    }

    if !desired_hook_patches.is_empty() {
        let combined = combine_hook_patches(&desired_hook_patches).map_err(|e| e.to_string())?;
        desired_patches.extend(combined);
    }

    let prev_lock = load_lockfile(&project).map_err(|e| e.to_string())?;
    let prev_overlay = load_overlay_hashes(&project)?;

    let targeted_ids: BTreeSet<&str> = skills.iter().map(String::as_str).collect();
    let mut targeted_file_paths: BTreeSet<&str> = BTreeSet::new();
    for item in &desired {
        targeted_file_paths.insert(item.target_rel_path.as_str());
    }
    let mut targeted_config_keys: BTreeSet<(&str, &str)> = BTreeSet::new();
    for patch in &desired_patches {
        for kp in &patch.patches {
            targeted_config_keys.insert((patch.target_rel_path.as_str(), kp.key_path.as_str()));
        }
    }

    let (lock_for_apply, overlay_for_apply) = if prune {
        (prev_lock.clone(), prev_overlay.clone())
    } else {
        let mut scoped_lock = prev_lock.clone();
        scoped_lock.entries.retain(|_, entry| {
            if targeted_ids.contains(entry.component_id.as_str()) {
                return true;
            }
            entry
                .emitted_files
                .retain(|rel, _| targeted_file_paths.contains(rel.as_str()));
            entry.owned_config_keys.retain(|rel, keys| {
                keys.retain(|k| {
                    targeted_config_keys.contains(&(rel.as_str(), k.key_path.as_str()))
                });
                !keys.is_empty()
            });
            !entry.emitted_files.is_empty() || !entry.owned_config_keys.is_empty()
        });
        let scoped_overlay: BTreeMap<String, String> = prev_overlay
            .iter()
            .filter(|(k, _)| match decode_overlay_config_key(k) {
                Some((rel, kp)) => targeted_config_keys.contains(&(rel, kp)),
                None => targeted_file_paths.contains(k.as_str()),
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        (scoped_lock, scoped_overlay)
    };

    let mut report = apply_project_injection_with_patches(
        &project,
        &lock_for_apply,
        &overlay_for_apply,
        &desired,
        &desired_patches,
        dry_run,
    )
    .map_err(|e| e.to_string())?;

    let skipped_set: BTreeSet<&str> = report
        .skipped_conflicts
        .iter()
        .map(String::as_str)
        .collect();

    let mut next_overlay = if prune {
        BTreeMap::new()
    } else {
        let mut merged = prev_overlay.clone();
        for k in overlay_for_apply.keys() {
            merged.remove(k);
        }
        merged
    };
    for item in &desired {
        if item.mode != InjectionMode::LocalOverlay {
            continue;
        }
        if skipped_set.contains(item.target_rel_path.as_str()) {
            if let Some(prev_hash) = prev_overlay.get(&item.target_rel_path) {
                next_overlay.insert(item.target_rel_path.clone(), prev_hash.clone());
            }
            continue;
        }
        next_overlay.insert(
            item.target_rel_path.clone(),
            sha256_hex(&item.rendered_bytes()),
        );
    }
    for patch in &desired_patches {
        if patch.mode != InjectionMode::LocalOverlay {
            continue;
        }
        for kp in &patch.patches {
            let display_key = format!("{}#{}", patch.target_rel_path, kp.key_path);
            let encoded_key = encode_overlay_config_key(&patch.target_rel_path, &kp.key_path);
            if skipped_set.contains(display_key.as_str()) {
                if let Some(prev_hash) = prev_overlay
                    .get(&encoded_key)
                    .or_else(|| prev_overlay.get(&display_key))
                {
                    next_overlay.insert(encoded_key, prev_hash.clone());
                }
                continue;
            }
            if let Ok(hash) = canonical_value_hash(patch.format, &kp.serialized_value) {
                next_overlay.insert(encoded_key, hash);
            }
        }
    }

    if !prune {
        let mut merged_lock = prev_lock.clone();
        for (key, scoped_entry) in &lock_for_apply.entries {
            if let Some(existing) = merged_lock.entries.get_mut(key) {
                for rel in scoped_entry.emitted_files.keys() {
                    existing.emitted_files.remove(rel);
                }
                for (rel, keys) in &scoped_entry.owned_config_keys {
                    if let Some(existing_keys) = existing.owned_config_keys.get_mut(rel) {
                        let drop_paths: BTreeSet<&str> =
                            keys.iter().map(|k| k.key_path.as_str()).collect();
                        existing_keys.retain(|k| !drop_paths.contains(k.key_path.as_str()));
                        if existing_keys.is_empty() {
                            existing.owned_config_keys.remove(rel);
                        }
                    }
                }
                if existing.emitted_files.is_empty() && existing.owned_config_keys.is_empty() {
                    merged_lock.entries.remove(key);
                }
            }
        }
        for (key, entry) in report.updated_lockfile.entries {
            if let Some(existing) = merged_lock.entries.get_mut(&key) {
                existing.commit_sha = entry.commit_sha;
                existing.content_hash = entry.content_hash;
                existing.risk_tier = entry.risk_tier;
                existing.emitted_files.extend(entry.emitted_files);
                for (rel, keys) in entry.owned_config_keys {
                    let slot = existing.owned_config_keys.entry(rel).or_default();
                    for new_key in keys {
                        slot.retain(|k| k.key_path != new_key.key_path);
                        slot.push(new_key);
                    }
                }
            } else {
                merged_lock.entries.insert(key, entry);
            }
        }
        report.updated_lockfile = merged_lock;

        let mut merged_excludes: BTreeSet<String> =
            report.excluded_overlay_paths.iter().cloned().collect();
        for key in prev_overlay.keys() {
            if !overlay_for_apply.contains_key(key) && decode_overlay_config_key(key).is_none() {
                merged_excludes.insert(key.clone());
            }
        }
        let exclude_vec: Vec<String> = merged_excludes.into_iter().collect();
        report.excluded_overlay_paths = exclude_vec;
    }

    if !dry_run {
        if !overlay || prune || report.updated_lockfile != prev_lock {
            save_lockfile(&project, &report.updated_lockfile).map_err(|e| e.to_string())?;
        }
        if overlay || prune || !prev_overlay.is_empty() {
            save_overlay_hashes(&project, &next_overlay)?;
            if !prune && has_git_info_dir(&project) {
                sync_git_info_exclude(&project, &report.excluded_overlay_paths)
                    .map_err(|e| e.to_string())?;
            }
        }
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "dry_run={} mode={:?} written={} removed={} conflicts={} overlay_excluded={}",
            report.dry_run,
            mode,
            report.written_files.len(),
            report.removed_files.len(),
            report.skipped_conflicts.len(),
            report.excluded_overlay_paths.len()
        );
    }
    Ok(if report.skipped_conflicts.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn resolve_git_common_dir(project: &Path) -> Option<PathBuf> {
    let dot_git = project.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    if dot_git.is_file() {
        let raw = fs::read_to_string(&dot_git).ok()?;
        let gitdir_raw = raw.lines().find_map(|line| {
            line.trim()
                .strip_prefix("gitdir:")
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;
        let gitdir = {
            let p = PathBuf::from(gitdir_raw);
            if p.is_absolute() { p } else { project.join(p) }
        };
        let common_dir = {
            let commondir_file = gitdir.join("commondir");
            if commondir_file.is_file() {
                let common_raw = fs::read_to_string(&commondir_file).ok()?;
                let p = PathBuf::from(common_raw.trim());
                if p.is_absolute() { p } else { gitdir.join(p) }
            } else {
                gitdir
            }
        };
        if common_dir.is_dir() {
            return Some(common_dir);
        }
    }
    None
}

fn has_git_info_dir(project: &Path) -> bool {
    resolve_git_common_dir(project).is_some()
}

pub(crate) fn resolve_overlay_state_path(project: &Path) -> PathBuf {
    resolve_git_common_dir(project)
        .unwrap_or_else(|| project.join(".git"))
        .join("info")
        .join("plugin-agent-overlay.json")
}

fn load_overlay_hashes(project: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = resolve_overlay_state_path(project);
    let raw = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(err) => {
            return Err(format!(
                "failed reading overlay state {}: {err}",
                path.display()
            ));
        }
    };
    serde_json::from_str(&raw)
        .map_err(|err| format!("failed parsing overlay state {}: {err}", path.display()))
}

fn save_overlay_hashes(project: &Path, hashes: &BTreeMap<String, String>) -> Result<(), String> {
    let path = resolve_overlay_state_path(project);
    if hashes.is_empty() {
        match fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => {
                return Err(format!(
                    "failed removing overlay state {}: {err}",
                    path.display()
                ));
            }
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed creating overlay state dir {}: {err}",
                parent.display()
            )
        })?;
    }
    let body = serde_json::to_string_pretty(hashes)
        .map_err(|err| format!("failed serializing overlay state: {err}"))?;
    let tmp_name = format!(
        "{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("plugin-agent-overlay.json"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, body).map_err(|err| {
        format!(
            "failed writing temp overlay state {}: {err}",
            tmp_path.display()
        )
    })?;
    fs::rename(&tmp_path, &path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        format!("failed replacing overlay state {}: {err}", path.display())
    })
}
