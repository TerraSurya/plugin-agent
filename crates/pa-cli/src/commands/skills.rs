//! Skill graph preview, retrieval, compression, and router compilation commands.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use pa_adapters::{index_upstream_tree, resolve_head_sha};
use pa_core::{
    BudgetWarning, ComponentKind, HubEntry, ReduceOptions, RetrievalRequest, RouterOptions,
    compile_hub_router, detect_overlapping_scopes, estimate_skill_dir_tokens,
    reduce_skill_markdown, retrieve_within_budget, split_oversized_skill, summarize_budget,
};

use crate::skill_loader::load_indexed_skills;

pub fn preview(
    json: bool,
    source: PathBuf,
    skills: Vec<String>,
    limit: Option<usize>,
    mermaid: bool,
) -> Result<ExitCode, String> {
    let commit_sha = resolve_head_sha(&source).ok();
    let index = index_upstream_tree("preview", "local", "main", commit_sha, &source)
        .map_err(|e| e.to_string())?;
    let graph = index.to_skill_graph();
    let graph_preview = graph
        .preview_selection(&skills)
        .map_err(|e| e.to_string())?;

    let mut reports = Vec::new();
    let mut estimates = Vec::new();
    let mut warnings = Vec::new();
    let mut scopes = Vec::new();

    for skill_id in &graph_preview.resolved_order {
        if let Some(comp) = index
            .components
            .iter()
            .find(|c| c.kind == ComponentKind::Skill && &c.id == skill_id)
        {
            let report = estimate_skill_dir_tokens(&source.join(&comp.relative_path))
                .map_err(|e| e.to_string())?;
            warnings.extend(report.warnings.clone());
            scopes.push((report.skill_id.clone(), report.paths.clone()));
            estimates.push(report.estimate);
            reports.push(report);
        }
    }

    for pulled in &graph_preview.transitive_additions {
        let required_by: Vec<String> = graph_preview
            .edges
            .iter()
            .filter(|(_, to)| to == pulled)
            .map(|(from, _)| from.clone())
            .collect();
        warnings.push(BudgetWarning::TransitiveDependency {
            pulled_id: pulled.clone(),
            required_by,
        });
    }
    warnings.extend(detect_overlapping_scopes(&scopes, false));

    let mut summary = summarize_budget(&estimates, limit);
    summary.warnings.extend(warnings);

    if json {
        let payload = serde_json::json!({
            "graph": graph_preview,
            "summary": summary,
            "skills": reports,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else if mermaid {
        print!("{}", graph_preview.to_mermaid());
    } else {
        println!(
            "resolved={} (transitive={}) tier1={} tier2={} tier3_refs={} active={} over_budget={}",
            graph_preview.resolved_order.len(),
            graph_preview.transitive_additions.len(),
            summary.tier1_always_on_tokens,
            summary.tier2_on_demand_tokens,
            summary.tier3_references_tokens,
            summary.total_active_tokens,
            summary.over_budget
        );
        for rep in &reports {
            println!(
                "  {:<32} t1={:>4} t2={:>5} t3={:>5} ({} ref files, {} lines)",
                rep.skill_id,
                rep.estimate.tier1_metadata_tokens,
                rep.estimate.tier2_body_tokens,
                rep.estimate.tier3_references_tokens,
                rep.reference_file_count,
                rep.estimate.body_lines
            );
        }
        if !summary.warnings.is_empty() {
            println!("warnings ({}):", summary.warnings.len());
            for w in &summary.warnings {
                println!("  - {w:?}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub fn retrieve(
    json: bool,
    path: PathBuf,
    query: String,
    budget: usize,
) -> Result<ExitCode, String> {
    let loaded = load_indexed_skills(&path, "retrieve", false)?;
    let mut candidates = Vec::with_capacity(loaded.len());
    let mut token_by_id = BTreeMap::new();
    for skill in &loaded {
        token_by_id.insert(skill.id.clone(), skill.tokens);
        candidates.push(skill.to_candidate());
    }

    let req = RetrievalRequest::new(query, budget);
    let result = retrieve_within_budget(&candidates, &req).map_err(|e| e.to_string())?;

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "selected={} total_tokens={}/{} dropped={} missing_deps={}",
            result.selected.len(),
            result.total_tokens,
            budget,
            result.dropped.len(),
            result.missing_dependencies.len()
        );
        if !result.selected.is_empty() {
            println!("order: {}", result.selected.join(" -> "));
        }
        let selected_set: BTreeSet<&str> = result.selected.iter().map(String::as_str).collect();
        let dropped_set: BTreeSet<&str> = result.dropped.iter().map(String::as_str).collect();
        if !result.scores.is_empty() {
            println!("{:<28} {:>8} {:>7}  status", "skill", "score", "tokens");
            for (id, score) in &result.scores {
                let status = if selected_set.contains(id.as_str()) {
                    "selected"
                } else if dropped_set.contains(id.as_str()) {
                    "dropped"
                } else {
                    "skipped"
                };
                let tok = token_by_id.get(id).copied().unwrap_or(0);
                println!("{id:<28} {score:>8.4} {tok:>7}  {status}");
            }
        }
        if !result.missing_dependencies.is_empty() {
            println!("missing dependencies:");
            for (skill, dep) in &result.missing_dependencies {
                println!("  - {skill} -> {dep}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub fn reduce(
    json: bool,
    path: PathBuf,
    out: Option<PathBuf>,
    aggressive: bool,
) -> Result<ExitCode, String> {
    let src_file = resolve_regular_skill_file(&path)?;
    let raw = fs::read_to_string(&src_file)
        .map_err(|e| format!("failed reading {}: {e}", src_file.display()))?;
    let opts = ReduceOptions {
        aggressive,
        ..ReduceOptions::default()
    };
    let reduced = reduce_skill_markdown(&raw, &opts).map_err(|e| e.to_string())?;

    let written_path: Option<PathBuf> = if let Some(out_dir) = out {
        let src_dir = src_file
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."));
        let out_canon = prepare_out_dir(src_dir, &out_dir)?;
        let dest_file = out_canon.join("SKILL.md");
        refuse_symlink_destination(&dest_file)?;
        fs::write(&dest_file, &reduced.content)
            .map_err(|e| format!("failed writing {}: {e}", dest_file.display()))?;
        Some(dest_file)
    } else {
        None
    };

    if json {
        let payload = serde_json::json!({
            "content": reduced.content,
            "before_tokens": reduced.before_tokens,
            "after_tokens": reduced.after_tokens,
            "saved_tokens": reduced.saved_tokens,
            "removed_sections": reduced.removed_sections,
            "description_trimmed": reduced.description_trimmed,
            "written": written_path.as_ref().map(|p| p.display().to_string()),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        let pct = if reduced.before_tokens > 0 {
            (reduced.saved_tokens as f64 / reduced.before_tokens as f64) * 100.0
        } else {
            0.0
        };
        println!(
            "before={} after={} saved={} ({pct:.1}%) removed_sections=[{}] description_trimmed={}",
            reduced.before_tokens,
            reduced.after_tokens,
            reduced.saved_tokens,
            reduced.removed_sections.join(", "),
            reduced.description_trimmed
        );
        if let Some(dest) = written_path {
            println!("written: {}", dest.display());
        } else {
            println!("dry-run: no files written");
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[allow(clippy::too_many_arguments)]
pub fn compile_router(
    json: bool,
    path: PathBuf,
    out: PathBuf,
    max_lines: usize,
    reduce: bool,
    aggressive: bool,
    hub: bool,
    name: Option<String>,
    description: Option<String>,
) -> Result<ExitCode, String> {
    if hub {
        let loaded = load_indexed_skills(&path, "hub", false)?;
        let entries: Vec<HubEntry> = loaded
            .into_iter()
            .map(|skill| HubEntry {
                id: skill.id,
                description: skill.description,
                rel_path: skill.rel_path,
            })
            .collect();

        let hub_name = name.unwrap_or_else(|| "skill-router".to_string());
        let hub_desc = description
            .unwrap_or_else(|| format!("Router skill indexing {} skills.", entries.len()));
        let content = compile_hub_router(&hub_name, &hub_desc, &entries);

        let out_canon = prepare_out_dir(&path, &out)?;
        let dest_file = out_canon.join("SKILL.md");
        refuse_symlink_destination(&dest_file)?;
        fs::write(&dest_file, &content)
            .map_err(|e| format!("failed writing {}: {e}", dest_file.display()))?;

        if json {
            let payload = serde_json::json!({
                "hub": true,
                "skills": entries.len(),
                "out": out_canon.display().to_string(),
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
            );
        } else {
            println!("hub skills={} out={}", entries.len(), out_canon.display());
        }
        return Ok(ExitCode::SUCCESS);
    }

    let src_file = resolve_regular_skill_file(&path)?;
    let src_dir = src_file
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let raw = fs::read_to_string(&src_file)
        .map_err(|e| format!("failed reading {}: {e}", src_file.display()))?;

    let src_refs_dir = src_dir.join("references");
    let mut reserved_names = BTreeSet::new();
    let mut existing_refs: Vec<(PathBuf, PathBuf)> = Vec::new();
    if let Ok(meta) = fs::symlink_metadata(&src_refs_dir)
        && meta.is_dir()
        && !meta.file_type().is_symlink()
    {
        collect_regular_files_recursive(&src_refs_dir, &src_refs_dir, &mut existing_refs);
        for (rel_path, _) in &existing_refs {
            if rel_path.components().count() == 1
                && let Some(file_name) = rel_path.file_name().and_then(|n| n.to_str())
            {
                reserved_names.insert(file_name.to_string());
            }
        }
    }

    let reduce_opt = if reduce || aggressive {
        Some(ReduceOptions {
            aggressive,
            ..ReduceOptions::default()
        })
    } else {
        None
    };
    let opts = RouterOptions {
        max_body_lines: max_lines,
        reduce: reduce_opt,
        reserved_names,
    };
    let result = split_oversized_skill(&raw, &opts).map_err(|e| e.to_string())?;

    let out_canon = prepare_out_dir(src_dir, &out)?;
    let dest_skill = out_canon.join("SKILL.md");
    refuse_symlink_destination(&dest_skill)?;
    fs::write(&dest_skill, &result.router_skill)
        .map_err(|e| format!("failed writing {}: {e}", dest_skill.display()))?;

    let mut written_refs = Vec::new();
    if result.split || !existing_refs.is_empty() {
        let out_refs = out_canon.join("references");
        refuse_symlink_destination(&out_refs)?;
        fs::create_dir_all(&out_refs)
            .map_err(|e| format!("failed creating references dir {}: {e}", out_refs.display()))?;

        for (rel_path, src_ref_path) in &existing_refs {
            let mut cur = out_refs.clone();
            if let Some(parent_rel) = rel_path.parent() {
                for comp in parent_rel.components() {
                    if let Component::Normal(seg) = comp {
                        cur.push(seg);
                        refuse_symlink_destination(&cur)?;
                        fs::create_dir_all(&cur).map_err(|e| {
                            format!("failed creating directory {}: {e}", cur.display())
                        })?;
                    }
                }
            }
            let dest_ref = out_refs.join(rel_path);
            refuse_symlink_destination(&dest_ref)?;
            fs::copy(src_ref_path, &dest_ref).map_err(|e| {
                format!(
                    "failed copying {} to {}: {e}",
                    src_ref_path.display(),
                    dest_ref.display()
                )
            })?;
        }

        if result.split {
            for (rel_path, content) in &result.references {
                let dest_ref = out_canon.join(rel_path);
                refuse_symlink_destination(&dest_ref)?;
                fs::write(&dest_ref, content)
                    .map_err(|e| format!("failed writing {}: {e}", dest_ref.display()))?;
                written_refs.push(rel_path.clone());
            }
        }
    }

    if json {
        let payload = serde_json::json!({
            "split": result.split,
            "original_body_lines": result.original_body_lines,
            "router_body_lines": result.router_body_lines,
            "references": written_refs,
            "out": out_canon.display().to_string(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "split={} body_lines={}->{} references={} out={}",
            result.split,
            result.original_body_lines,
            result.router_body_lines,
            written_refs.len(),
            out_canon.display()
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn resolve_regular_skill_file(path: &std::path::Path) -> Result<PathBuf, String> {
    let src_meta = fs::symlink_metadata(path)
        .map_err(|e| format!("failed inspecting {}: {e}", path.display()))?;
    let src_file = if src_meta.is_dir() {
        path.join("SKILL.md")
    } else {
        path.to_path_buf()
    };
    let file_meta = fs::symlink_metadata(&src_file)
        .map_err(|e| format!("missing SKILL.md at {}: {e}", src_file.display()))?;
    if file_meta.file_type().is_symlink() {
        return Err(format!(
            "refusing to read symlinked SKILL.md at {}",
            src_file.display()
        ));
    }
    if !file_meta.is_file() {
        return Err(format!("{} is not a regular file", src_file.display()));
    }
    Ok(src_file)
}

fn collect_regular_files_recursive(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read_dir
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();
    for entry_path in entries {
        let Ok(meta) = fs::symlink_metadata(&entry_path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_regular_files_recursive(base, &entry_path, out);
        } else if meta.is_file()
            && let Ok(rel) = entry_path.strip_prefix(base)
        {
            out.push((rel.to_path_buf(), entry_path));
        }
    }
}

fn lexical_normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !path.is_absolute() {
                    out.push(comp.as_os_str());
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

pub(crate) fn prepare_out_dir(
    src_dir: &std::path::Path,
    out_dir: &std::path::Path,
) -> Result<PathBuf, String> {
    let src_dir_canon = fs::canonicalize(src_dir)
        .map_err(|e| format!("failed resolving source dir {}: {e}", src_dir.display()))?;

    let check_out_target = |candidate: &std::path::Path| -> Result<(), String> {
        if candidate == src_dir_canon || candidate.starts_with(&src_dir_canon) {
            return Err(format!(
                "refusing to write output inside source directory {}",
                src_dir.display()
            ));
        }
        Ok(())
    };

    refuse_symlink_destination(out_dir)?;

    let abs_out = if out_dir.is_relative() {
        std::env::current_dir()
            .map_err(|e| format!("failed reading current directory: {e}"))?
            .join(out_dir)
    } else {
        out_dir.to_path_buf()
    };
    let norm_out = lexical_normalize_path(&abs_out);

    if let Some(ancestor) = norm_out.ancestors().find(|p| p.exists()) {
        let anc_canon = fs::canonicalize(ancestor).map_err(|e| {
            format!(
                "failed resolving output ancestor {}: {e}",
                ancestor.display()
            )
        })?;
        let predicted = match norm_out.strip_prefix(ancestor) {
            Ok(suffix) if !suffix.as_os_str().is_empty() => anc_canon.join(suffix),
            _ => anc_canon,
        };
        check_out_target(&predicted)?;
    }

    fs::create_dir_all(&norm_out)
        .map_err(|e| format!("failed creating output dir {}: {e}", norm_out.display()))?;
    let out_canon = fs::canonicalize(&norm_out)
        .map_err(|e| format!("failed resolving output dir {}: {e}", norm_out.display()))?;
    check_out_target(&out_canon)?;
    Ok(out_canon)
}

fn refuse_symlink_destination(dest: &std::path::Path) -> Result<(), String> {
    if let Ok(dest_meta) = fs::symlink_metadata(dest)
        && dest_meta.file_type().is_symlink()
    {
        return Err(format!(
            "refusing to overwrite symlinked file at {}",
            dest.display()
        ));
    }
    Ok(())
}
