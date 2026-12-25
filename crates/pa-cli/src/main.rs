mod mcp_gateway;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use pa_adapters::{
    GitSource, LocalPluginsSource, SourceProvider, adapter_for, collect_component_config_patch,
    collect_component_emitted_files, index_upstream_tree, inspect_upstream_spec, resolve_head_sha,
    run_plugin_doctor, sniff_plugin_dir,
};
use pa_core::{
    BudgetWarning, ComponentKind, DesiredInjection, HubEntry, InjectionMode, PlatformTarget,
    ProviderKind, ReduceOptions, RetrievalRequest, RouterOptions, SkillCandidate,
    apply_project_injection_with_patches, canonical_value_hash, compile_hub_router,
    decode_overlay_config_key, detect_overlapping_scopes, encode_overlay_config_key,
    estimate_skill_dir_tokens, estimate_skill_tokens, load_lockfile, parse_skill_markdown,
    reduce_skill_markdown, retrieve_within_budget, save_lockfile, sha256_hex,
    split_oversized_skill, summarize_budget, sync_git_info_exclude,
};

#[derive(Debug, Parser)]
#[command(
    name = "pa",
    version,
    about = "Plugin Agent CLI — skill inspection, token budget preview, and sync automation"
)]
struct Cli {
    /// Emit machine-readable JSON output.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Print supported platform targets and their default project skill directories.
    Platforms,
    /// Scan a local directory (e.g. `plugins/`) for `SKILL.md` components.
    Scan {
        /// Directory to scan recursively.
        #[arg(default_value = "plugins")]
        root: PathBuf,
    },
    /// Parse one or more `SKILL.md` files and summarize their token budget.
    Budget {
        /// Optional maximum token limit to evaluate against.
        #[arg(long)]
        limit: Option<usize>,
        /// Paths to `SKILL.md` files.
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Index skills, rules, agents, commands, and hooks in a local upstream checkout.
    Index {
        /// Path to the upstream repository directory.
        path: PathBuf,
        /// Logical source identifier (e.g. `ecc`).
        #[arg(long, default_value = "ecc")]
        id: String,
        /// Source repository URL recorded in the generated index.
        #[arg(long, default_value = "local")]
        url: String,
        /// Git ref recorded in the generated index.
        #[arg(long, default_value = "main")]
        git_ref: String,
    },
    /// Shallow clone/fetch a Git upstream source into the XDG cache and build its index.
    Fetch {
        /// Logical source identifier (lowercase, digits, `-`, `_`).
        #[arg(long)]
        id: String,
        /// Git repository URL to shallow clone/fetch.
        url: String,
        /// Branch or tag to track.
        #[arg(long, default_value = "main")]
        git_ref: String,
    },
    /// Inject selected skill(s) from a source checkout into a project's primary folder.
    Inject {
        /// Primary folder of the target project workspace.
        #[arg(long)]
        project: PathBuf,
        /// Source checkout root containing indexed skills/rules/agents/hooks.
        #[arg(long)]
        source: PathBuf,
        /// Logical source ID recorded in lockfile.
        #[arg(long, default_value = "ecc")]
        source_id: String,
        /// Target platform (`antigravity`, `claude-code`, `codex`, `opencode`, `cursor`).
        #[arg(long, default_value = "antigravity")]
        target: String,
        /// Component ID(s) to inject (repeatable).
        #[arg(long = "skill", required = true)]
        skills: Vec<String>,
        /// Optional `paths:` glob scope(s) for multi-folder member targeting.
        #[arg(long = "scope")]
        scopes: Vec<String>,
        /// Keep injected files local-only in `.git/info/exclude` instead of `lock.json`.
        #[arg(long)]
        overlay: bool,
        /// Include executable files under `scripts/` for selected skills.
        #[arg(long)]
        include_scripts: bool,
        /// Remove previously managed files/entries not listed in this invocation.
        #[arg(long)]
        prune: bool,
        /// Preview diff without modifying files on disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Preview 3-tier token budget (Tier 1/2/3), dependency closure, and warnings before sync.
    Preview {
        /// Source checkout directory to analyze.
        source: PathBuf,
        /// Skill ID(s) requested for injection (repeatable).
        #[arg(long = "skill", required = true)]
        skills: Vec<String>,
        /// Optional active token budget limit.
        #[arg(long)]
        limit: Option<usize>,
        /// Print Mermaid flowchart for the resolved dependency subgraph.
        #[arg(long)]
        mermaid: bool,
    },
    /// Read-only format sniffer for an external plugin or marketplace directory.
    Sniff {
        /// Directory to inspect (never follows symlinks).
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Read-only upstream metadata inspector for open Git catalogs and package registries.
    Inspect {
        /// Provider (`git`, `local`, `npm`, `pypi`, `homebrew`, `cargo`, `release-asset`, `remote-http`).
        #[arg(long)]
        provider: String,
        /// Repository URL, local directory path, or package identifier.
        target: String,
        /// Optional package runner override (`npx`, `uvx`, `brew`, `cargo`, `pipx`).
        #[arg(long)]
        runner: Option<String>,
    },
    /// Check required local runners, env var presence, and optional upstream updates.
    Doctor {
        /// Plugin directory or `plugin-source.json` path.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Query upstream refs/versions read-only without mutating files.
        #[arg(long)]
        check_updates: bool,
    },
    /// Retrieve relevant skills and complete prerequisite closures within a token budget.
    Retrieve {
        /// Directory containing indexed skills (e.g. `plugins` or an upstream checkout).
        path: PathBuf,
        /// Search query scored against skill names and descriptions.
        #[arg(long)]
        query: String,
        /// Maximum active token budget for selected skill closures.
        #[arg(long)]
        budget: usize,
    },
    /// Deterministically compress a `SKILL.md` (dry-run by default; never overwrites source).
    Reduce {
        /// Skill directory containing `SKILL.md` or direct path to a `SKILL.md` file.
        path: PathBuf,
        /// Optional output directory where reduced `SKILL.md` will be written.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Drop recognized non-actionable prose sections (Background, Overview, History, etc.).
        #[arg(long)]
        aggressive: bool,
    },
    /// Split an oversized `SKILL.md` into a router skill + `references/`, or compile a group hub.
    CompileRouter {
        /// Skill directory / `SKILL.md` (split mode) or skills root directory (`--hub` mode).
        path: PathBuf,
        /// Output directory where compiled files will be written (never inside source).
        #[arg(long)]
        out: PathBuf,
        /// Body line threshold above which `SKILL.md` is split on `## ` headings.
        #[arg(long, default_value_t = 400)]
        max_lines: usize,
        /// Run SkillReducer before measuring/splitting.
        #[arg(long)]
        reduce: bool,
        /// Run SkillReducer in aggressive mode (implies `--reduce`).
        #[arg(long)]
        aggressive: bool,
        /// Compile a hub Router Skill indexing all skills under `path`.
        #[arg(long)]
        hub: bool,
        /// Skill name for `--hub` mode (default: `skill-router`).
        #[arg(long)]
        name: Option<String>,
        /// Skill description for `--hub` mode.
        #[arg(long)]
        description: Option<String>,
    },
    /// Run a read-only stdio JSON-RPC MCP gateway serving skills dynamically (zero-file mode).
    McpGateway {
        /// One or more root directories indexed for skills (repeatable).
        #[arg(long = "root", required = true)]
        roots: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json_mode = cli.json;
    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            if json_mode {
                let payload = serde_json::json!({
                    "ok": false,
                    "error": err,
                });
                eprintln!("{payload}");
            } else {
                eprintln!("error: {err}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Commands::Platforms => {
            let rows: Vec<_> = PlatformTarget::ALL
                .into_iter()
                .map(|target| {
                    let adapter = adapter_for(target);
                    serde_json::json!({
                        "target": target.as_str(),
                        "project_skills_dir": adapter.project_skills_rel_dir(),
                    })
                })
                .collect();

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?
                );
            } else {
                for target in PlatformTarget::ALL {
                    let adapter = adapter_for(target);
                    println!(
                        "{:<12} {}",
                        target.as_str(),
                        adapter.project_skills_rel_dir()
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Scan { root } => {
            let source = LocalPluginsSource::new("local", root);
            let components = source.discover().map_err(|e| e.to_string())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&components).map_err(|e| e.to_string())?
                );
            } else {
                for comp in &components {
                    println!(
                        "{:<28} ~{:>5} tok  {:?}  {}",
                        comp.id,
                        comp.estimated_tokens,
                        comp.risk_tier,
                        comp.relative_path.display()
                    );
                }
                println!("total: {} skill(s)", components.len());
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Budget { limit, files } => {
            let mut estimates = Vec::with_capacity(files.len());
            for path in &files {
                let raw = fs::read_to_string(path)
                    .map_err(|e| format!("failed reading {}: {e}", path.display()))?;
                let doc = parse_skill_markdown(&raw)
                    .map_err(|e| format!("failed parsing {}: {e}", path.display()))?;
                estimates.push(estimate_skill_tokens(&doc));
            }
            let summary = summarize_budget(&estimates, limit);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "skills={} tier1={} tier2={} total={} over_budget={}",
                    summary.skill_count,
                    summary.tier1_always_on_tokens,
                    summary.tier2_on_demand_tokens,
                    summary.total_active_tokens,
                    summary.over_budget
                );
            }
            Ok(if summary.over_budget {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }
        Commands::Index {
            path,
            id,
            url,
            git_ref,
        } => {
            let commit_sha = resolve_head_sha(&path).ok();
            let index = index_upstream_tree(&id, &url, &git_ref, commit_sha, &path)
                .map_err(|e| e.to_string())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "source={} sha={} components={}",
                    index.source_id,
                    index.commit_sha.as_deref().unwrap_or("unversioned"),
                    index.components.len()
                );
                for comp in &index.components {
                    let refs = if comp.references.is_empty() {
                        String::new()
                    } else {
                        format!("  refs=[{}]", comp.references.join(","))
                    };
                    println!(
                        "{:<28} {:?}  {:?}  ~{:>5} tok{}",
                        comp.id, comp.kind, comp.risk_tier, comp.estimated_tokens, refs
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Fetch { id, url, git_ref } => {
            let source = GitSource::from_xdg(id, url, git_ref).map_err(|e| e.to_string())?;
            let sha = source.fetch_shallow().map_err(|e| e.to_string())?;
            let index = source.build_and_save_index().map_err(|e| e.to_string())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "fetched {} @ {} ({} component(s)) -> {}",
                    index.source_id,
                    sha,
                    index.components.len(),
                    source.index_path().display()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Inject {
            project,
            source,
            source_id,
            target,
            skills,
            scopes,
            overlay,
            include_scripts,
            prune,
            dry_run,
        } => {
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
            for skill_id in &skills {
                let comp = index
                    .components
                    .iter()
                    .find(|c| c.kind == ComponentKind::Skill && &c.id == skill_id)
                    .or_else(|| index.components.iter().find(|c| &c.id == skill_id))
                    .ok_or_else(|| format!("component `{skill_id}` not found in source index"))?;
                let src_file = source.join(&comp.relative_path);
                if adapter.config_target_for(&project, comp.kind).is_some() {
                    if let Some(mut patch) = collect_component_config_patch(
                        adapter.as_ref(),
                        &project,
                        comp,
                        &src_file,
                        mode,
                    )
                    .map_err(|e| e.to_string())?
                    {
                        patch.source_url = index.source_url.clone();
                        patch.commit_sha = index.commit_sha.clone().unwrap_or_default();
                        desired_patches.push(patch);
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

            let prev_lock = load_lockfile(&project).map_err(|e| e.to_string())?;
            let prev_overlay = load_overlay_hashes(&project)?;

            let targeted_ids: BTreeSet<&str> = skills.iter().map(String::as_str).collect();
            let mut targeted_rel_paths: BTreeSet<&str> = BTreeSet::new();
            for item in &desired {
                targeted_rel_paths.insert(item.target_rel_path.as_str());
            }
            for patch in &desired_patches {
                targeted_rel_paths.insert(patch.target_rel_path.as_str());
            }

            let (lock_for_apply, overlay_for_apply) = if prune {
                (prev_lock.clone(), prev_overlay.clone())
            } else {
                let mut scoped_lock = prev_lock.clone();
                scoped_lock.entries.retain(|_, entry| {
                    targeted_ids.contains(entry.component_id.as_str())
                        || entry
                            .emitted_files
                            .keys()
                            .any(|rel| targeted_rel_paths.contains(rel.as_str()))
                        || entry
                            .owned_config_keys
                            .keys()
                            .any(|rel| targeted_rel_paths.contains(rel.as_str()))
                });
                let scoped_overlay: BTreeMap<String, String> = prev_overlay
                    .iter()
                    .filter(|(k, _)| {
                        let base = k.split('#').next().unwrap_or(k.as_str());
                        targeted_rel_paths.contains(k.as_str()) || targeted_rel_paths.contains(base)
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
                    let encoded_key =
                        encode_overlay_config_key(&patch.target_rel_path, &kp.key_path);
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
                for key in lock_for_apply.entries.keys() {
                    merged_lock.entries.remove(key);
                }
                for (key, entry) in report.updated_lockfile.entries {
                    merged_lock.entries.insert(key, entry);
                }
                report.updated_lockfile = merged_lock;

                let mut merged_excludes: BTreeSet<String> =
                    report.excluded_overlay_paths.iter().cloned().collect();
                for key in prev_overlay.keys() {
                    if !overlay_for_apply.contains_key(key)
                        && decode_overlay_config_key(key).is_none()
                    {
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

            if cli.json {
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
        Commands::Preview {
            source,
            skills,
            limit,
            mermaid,
        } => {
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

            if cli.json {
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
        Commands::Sniff { path } => {
            let sniffed = sniff_plugin_dir(&path).map_err(|e| e.to_string())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&sniffed).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "format={:?} name={} mcp={} hooks={} catalog_plugins={}",
                    sniffed.format,
                    sniffed.name.as_deref().unwrap_or("-"),
                    sniffed.has_mcp,
                    sniffed.has_hooks,
                    sniffed.catalog_plugins.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Inspect {
            provider,
            target,
            runner,
        } => {
            let kind = parse_provider_kind(&provider)?;
            let inspection = inspect_upstream_spec(kind, &target, runner.as_deref())
                .map_err(|e| e.to_string())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&inspection).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "provider={:?} target={} runner={} risk_tier={:?}",
                    inspection.provider,
                    inspection.target,
                    inspection.runner.as_deref().unwrap_or("-"),
                    inspection.risk_tier
                );
                if let Some(inv) = &inspection.recommended_invocation {
                    println!("invoke: {inv}");
                }
                if let Some(fmt) = inspection.detected_format {
                    println!("format: {fmt:?}");
                }
                for w in &inspection.warnings {
                    println!("warning: {w}");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Doctor {
            path,
            check_updates,
        } => {
            let report = run_plugin_doctor(&path, check_updates).map_err(|e| e.to_string())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!("plugin={} ok={}", report.plugin, report.ok);
                for r in &report.runners {
                    println!("  runner {:<10} available={}", r.runner, r.available);
                }
                for e in &report.env_vars {
                    println!("  env    {:<20} present={}", e.name, e.present);
                }
                for u in &report.updates {
                    println!(
                        "  source {:<20} status={} pinned={} latest={}",
                        u.id,
                        u.status,
                        u.pinned_ref.as_deref().unwrap_or("-"),
                        u.latest_ref.as_deref().unwrap_or("-")
                    );
                }
            }
            Ok(if report.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Commands::Retrieve {
            path,
            query,
            budget,
        } => {
            let commit_sha = resolve_head_sha(&path).ok();
            let index = index_upstream_tree("retrieve", "local", "main", commit_sha, &path)
                .map_err(|e| e.to_string())?;

            let mut candidates = Vec::new();
            let mut token_by_id = std::collections::BTreeMap::new();
            for comp in &index.components {
                if comp.kind != ComponentKind::Skill {
                    continue;
                }
                let src_file = path.join(&comp.relative_path);
                let parsed = fs::read_to_string(&src_file)
                    .ok()
                    .and_then(|raw| parse_skill_markdown(&raw).ok());
                let name = parsed
                    .as_ref()
                    .map(|doc| doc.name.clone())
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| comp.id.clone());
                let description = parsed
                    .as_ref()
                    .map(|doc| doc.description.clone())
                    .filter(|d| !d.trim().is_empty())
                    .unwrap_or_else(|| comp.description.clone());
                let depends_on: Vec<String> = comp
                    .references
                    .iter()
                    .filter(|r| r.as_str() != comp.id)
                    .cloned()
                    .collect();
                token_by_id.insert(comp.id.clone(), comp.estimated_tokens);
                candidates.push(SkillCandidate {
                    id: comp.id.clone(),
                    name,
                    description,
                    depends_on,
                    tokens: comp.estimated_tokens,
                });
            }

            let req = RetrievalRequest::new(query, budget);
            let result = retrieve_within_budget(&candidates, &req).map_err(|e| e.to_string())?;

            if cli.json {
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
                let selected_set: std::collections::BTreeSet<&str> =
                    result.selected.iter().map(String::as_str).collect();
                let dropped_set: std::collections::BTreeSet<&str> =
                    result.dropped.iter().map(String::as_str).collect();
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
        Commands::Reduce {
            path,
            out,
            aggressive,
        } => {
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

            if cli.json {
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
        Commands::CompileRouter {
            path,
            out,
            max_lines,
            reduce,
            aggressive,
            hub,
            name,
            description,
        } => {
            if hub {
                let commit_sha = resolve_head_sha(&path).ok();
                let index = index_upstream_tree("hub", "local", "main", commit_sha, &path)
                    .map_err(|e| e.to_string())?;
                let mut entries = Vec::new();
                for comp in &index.components {
                    if comp.kind != ComponentKind::Skill {
                        continue;
                    }
                    let src_file = path.join(&comp.relative_path);
                    let desc = fs::read_to_string(&src_file)
                        .ok()
                        .and_then(|raw| parse_skill_markdown(&raw).ok())
                        .map(|doc| doc.description)
                        .filter(|d| !d.trim().is_empty())
                        .unwrap_or_else(|| comp.description.clone());
                    let rel_path = comp.relative_path.to_string_lossy().replace('\\', "/");
                    entries.push(HubEntry {
                        id: comp.id.clone(),
                        description: desc,
                        rel_path,
                    });
                }

                let hub_name = name.unwrap_or_else(|| "skill-router".to_string());
                let hub_desc = description
                    .unwrap_or_else(|| format!("Router skill indexing {} skills.", entries.len()));
                let content = compile_hub_router(&hub_name, &hub_desc, &entries);

                let out_canon = prepare_out_dir(&path, &out)?;
                let dest_file = out_canon.join("SKILL.md");
                refuse_symlink_destination(&dest_file)?;
                fs::write(&dest_file, &content)
                    .map_err(|e| format!("failed writing {}: {e}", dest_file.display()))?;

                if cli.json {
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
                fs::create_dir_all(&out_refs).map_err(|e| {
                    format!("failed creating references dir {}: {e}", out_refs.display())
                })?;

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

            if cli.json {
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
        Commands::McpGateway { roots } => {
            let state = mcp_gateway::GatewayState::from_roots(&roots)?;
            mcp_gateway::run_stdio(&state).map(|()| ExitCode::SUCCESS)
        }
    }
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

fn resolve_overlay_state_path(project: &Path) -> PathBuf {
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

fn prepare_out_dir(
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

fn parse_provider_kind(raw: &str) -> Result<ProviderKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "git" => Ok(ProviderKind::Git),
        "local" => Ok(ProviderKind::Local),
        "npm" => Ok(ProviderKind::Npm),
        "pypi" => Ok(ProviderKind::Pypi),
        "cargo" => Ok(ProviderKind::Cargo),
        "homebrew" | "brew" => Ok(ProviderKind::Homebrew),
        "release-asset" => Ok(ProviderKind::ReleaseAsset),
        "remote-http" => Ok(ProviderKind::RemoteHttp),
        other => Err(format!("unknown provider `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_provider_kinds() {
        assert_eq!(parse_provider_kind("git").unwrap(), ProviderKind::Git);
        assert_eq!(parse_provider_kind("local").unwrap(), ProviderKind::Local);
        assert_eq!(parse_provider_kind("npm").unwrap(), ProviderKind::Npm);
        assert_eq!(parse_provider_kind("pypi").unwrap(), ProviderKind::Pypi);
        assert_eq!(parse_provider_kind("cargo").unwrap(), ProviderKind::Cargo);
        assert_eq!(
            parse_provider_kind("homebrew").unwrap(),
            ProviderKind::Homebrew
        );
        assert_eq!(parse_provider_kind("brew").unwrap(), ProviderKind::Homebrew);
        assert_eq!(
            parse_provider_kind("release-asset").unwrap(),
            ProviderKind::ReleaseAsset
        );
        assert_eq!(
            parse_provider_kind("remote-http").unwrap(),
            ProviderKind::RemoteHttp
        );
        assert!(parse_provider_kind("proprietary-store").is_err());
    }

    #[test]
    fn cli_runs_sniff_inspect_and_doctor_commands() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pa-cli-102-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("plugin-source.json"),
            r#"{"name":"cli-demo","version":"0.1.0","description":"CLI test","targets":{"antigravity":{}}}"#,
        )
        .unwrap();

        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "sniff",
                dir.to_str().unwrap(),
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "inspect",
                "--provider",
                "npm",
                "@example/mcp@1.0.0",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        let code = run(Cli::parse_from([
            "pa",
            "--json",
            "doctor",
            dir.to_str().unwrap(),
        ]))
        .unwrap();
        assert_eq!(code, ExitCode::SUCCESS);

        // Missing required env var must return ExitCode::FAILURE while still printing JSON report
        let fail_dir =
            std::env::temp_dir().join(format!("pa-cli-122-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&fail_dir).unwrap();
        fs::write(
            fail_dir.join("plugin-source.json"),
            r#"{"name":"cli-fail","version":"0.1.0","description":"CLI fail","targets":{"antigravity":{"mcp":{"api":{"type":"streamable-http","url":"https://api.example.invalid/mcp","headers":{"Authorization":"Bearer ${PA_MISSING_TEST_ENV_122}"}}}}}}"#,
        )
        .unwrap();
        let fail_code = run(Cli::parse_from([
            "pa",
            "--json",
            "doctor",
            fail_dir.to_str().unwrap(),
        ]))
        .unwrap();
        assert_eq!(fail_code, ExitCode::FAILURE);
        let _ = fs::remove_dir_all(&fail_dir);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_runs_retrieve_command_with_dependencies() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pa-cli-108-{}-{nanos}", std::process::id()));
        let base_dir = dir.join("skills").join("base-rules");
        let async_dir = dir.join("skills").join("rust-async");
        fs::create_dir_all(&base_dir).unwrap();
        fs::create_dir_all(&async_dir).unwrap();
        fs::write(
            base_dir.join("SKILL.md"),
            "---\nname: base-rules\ndescription: Core coding baseline\n---\nFollow core rules.\n",
        )
        .unwrap();
        fs::write(
            async_dir.join("SKILL.md"),
            "---\nname: rust-async\ndescription: Async tokio runtime guide\ndepends_on:\n  - base-rules\n---\nUse async safely.\n",
        )
        .unwrap();

        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "retrieve",
                dir.to_str().unwrap(),
                "--query",
                "tokio async",
                "--budget",
                "500",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_reduce_dry_run_out_dir_and_source_overwrite_guard() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("pa-cli-109-{}-{nanos}", std::process::id()));
        let src_dir = root.join("src-skill");
        let out_dir = root.join("out-skill");
        fs::create_dir_all(&src_dir).unwrap();
        let original = "\
---
name: sample-skill
description: \"First concise sentence. Second very verbose sentence with extra narrative.\"
---

## Background

A long historical explanation that should be dropped in aggressive mode.

<!-- remove this comment -->

## Steps

1. Run verification.
";
        let src_file = src_dir.join("SKILL.md");
        fs::write(&src_file, original).unwrap();

        // Dry run leaves source untouched.
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "reduce",
                src_dir.to_str().unwrap(),
                "--aggressive",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert_eq!(fs::read_to_string(&src_file).unwrap(), original);
        assert!(!out_dir.exists());

        // Writing to a separate output directory succeeds and produces smaller output.
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "reduce",
                src_dir.to_str().unwrap(),
                "--out",
                out_dir.to_str().unwrap(),
                "--aggressive",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        let written = fs::read_to_string(out_dir.join("SKILL.md")).unwrap();
        assert!(written.len() < original.len());
        assert!(!written.contains("historical explanation"));
        assert!(written.contains("1. Run verification."));

        // Refusing to overwrite the source directory in place.
        let err = run(Cli::parse_from([
            "pa",
            "reduce",
            src_dir.to_str().unwrap(),
            "--out",
            src_dir.to_str().unwrap(),
        ]))
        .unwrap_err();
        assert!(err.contains("refusing to write"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cli_compile_router_split_hub_and_source_guard() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("pa-cli-110-{}-{nanos}", std::process::id()));
        let src_dir = root.join("src-mega");
        let out_dir = root.join("out-mega");
        fs::create_dir_all(src_dir.join("references")).unwrap();
        fs::write(
            src_dir.join("references").join("setup.md"),
            "existing ref\n",
        )
        .unwrap();

        let mut mega = String::from(
            "---\nname: mega-cli\ndescription: Oversized CLI skill.\n---\n\n## Setup\n\nSetup intro.\n",
        );
        for i in 1..=150 {
            mega.push_str(&format!("Setup line {i}.\n"));
        }
        mega.push_str("\n## Run\n\nRun intro.\n");
        for i in 1..=150 {
            mega.push_str(&format!("Run line {i}.\n"));
        }
        mega.push_str("\n## Verify\n\nVerify intro.\n");
        for i in 1..=150 {
            mega.push_str(&format!("Verify line {i}.\n"));
        }
        fs::write(src_dir.join("SKILL.md"), &mega).unwrap();

        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "compile-router",
                src_dir.to_str().unwrap(),
                "--out",
                out_dir.to_str().unwrap(),
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );

        let router_md = fs::read_to_string(out_dir.join("SKILL.md")).unwrap();
        let parsed = parse_skill_markdown(&router_md).expect("router parses");
        assert_eq!(parsed.name, "mega-cli");
        assert!(out_dir.join("references").join("setup.md").exists());
        assert!(out_dir.join("references").join("setup-2.md").exists());
        assert!(out_dir.join("references").join("run.md").exists());
        assert!(out_dir.join("references").join("verify.md").exists());

        let err = run(Cli::parse_from([
            "pa",
            "compile-router",
            src_dir.to_str().unwrap(),
            "--out",
            src_dir.to_str().unwrap(),
        ]))
        .unwrap_err();
        assert!(err.contains("refusing to write"));

        // Hub mode
        let hub_root = root.join("hub-src");
        let hub_out = root.join("hub-out");
        fs::create_dir_all(hub_root.join("skills").join("alpha")).unwrap();
        fs::create_dir_all(hub_root.join("skills").join("beta")).unwrap();
        fs::write(
            hub_root.join("skills").join("alpha").join("SKILL.md"),
            "---\nname: alpha\ndescription: Alpha workflow.\n---\nBody.\n",
        )
        .unwrap();
        fs::write(
            hub_root.join("skills").join("beta").join("SKILL.md"),
            "---\nname: beta\ndescription: Beta workflow.\n---\nBody.\n",
        )
        .unwrap();

        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "--json",
                "compile-router",
                hub_root.to_str().unwrap(),
                "--hub",
                "--out",
                hub_out.to_str().unwrap(),
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );

        let hub_md = fs::read_to_string(hub_out.join("SKILL.md")).unwrap();
        let hub_doc = parse_skill_markdown(&hub_md).expect("hub parses");
        assert_eq!(hub_doc.name, "skill-router");
        assert!(hub_md.contains("`alpha`"));
        assert!(hub_md.contains("`beta`"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cli_parses_mcp_gateway_multiple_roots() {
        let parsed = Cli::parse_from(["pa", "mcp-gateway", "--root", "dir1", "--root", "dir2"]);
        match parsed.command {
            Commands::McpGateway { roots } => {
                assert_eq!(roots, vec![PathBuf::from("dir1"), PathBuf::from("dir2")]);
            }
            other => panic!("expected McpGateway command, got {other:?}"),
        }
    }

    #[test]
    fn cli_inject_preserves_existing_locked_skills_and_persists_overlay_hashes() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("pa-cli-123-inj-{}-{nanos}", std::process::id()));
        let src = root.join("src");
        let project = root.join("project");
        fs::create_dir_all(project.join(".git/info")).unwrap();
        for (name, body) in [
            ("skill-a", "Alpha v1.\n"),
            ("skill-b", "Beta v1.\n"),
            ("skill-c", "Gamma v1.\n"),
        ] {
            let dir = src.join("skills").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: Desc {name}.\n---\n{body}"),
            )
            .unwrap();
        }

        // 1. Inject skill-a, then skill-b (additive default preserves skill-a)
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "inject",
                "--project",
                project.to_str().unwrap(),
                "--source",
                src.to_str().unwrap(),
                "--skill",
                "skill-a",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "inject",
                "--project",
                project.to_str().unwrap(),
                "--source",
                src.to_str().unwrap(),
                "--skill",
                "skill-b",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert!(project.join(".agents/skills/skill-a/SKILL.md").is_file());
        assert!(project.join(".agents/skills/skill-b/SKILL.md").is_file());
        let lock = load_lockfile(&project).unwrap();
        assert!(lock.entries.values().any(|e| e.component_id == "skill-a"));
        assert!(lock.entries.values().any(|e| e.component_id == "skill-b"));

        // 2. Inject skill-c as LocalOverlay: keeps skill-a/b and writes overlay hashes + exclude
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "inject",
                "--project",
                project.to_str().unwrap(),
                "--source",
                src.to_str().unwrap(),
                "--skill",
                "skill-c",
                "--overlay",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert!(project.join(".agents/skills/skill-a/SKILL.md").is_file());
        assert!(project.join(".agents/skills/skill-b/SKILL.md").is_file());
        assert!(project.join(".agents/skills/skill-c/SKILL.md").is_file());
        let exclude = fs::read_to_string(project.join(".git/info/exclude")).unwrap();
        assert!(exclude.contains(".agents/skills/skill-c/SKILL.md"));
        assert!(resolve_overlay_state_path(&project).is_file());

        // 3. Update skill-c upstream and re-run --overlay (must update cleanly, no false conflict)
        fs::write(
            src.join("skills/skill-c/SKILL.md"),
            "---\nname: skill-c\ndescription: Desc skill-c.\n---\nGamma v2.\n",
        )
        .unwrap();
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "inject",
                "--project",
                project.to_str().unwrap(),
                "--source",
                src.to_str().unwrap(),
                "--skill",
                "skill-c",
                "--overlay",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert!(
            fs::read_to_string(project.join(".agents/skills/skill-c/SKILL.md"))
                .unwrap()
                .contains("Gamma v2.")
        );

        // 4. Local edit conflict on skill-a returns ExitCode::FAILURE
        fs::write(
            project.join(".agents/skills/skill-a/SKILL.md"),
            "user local edit\n",
        )
        .unwrap();
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "inject",
                "--project",
                project.to_str().unwrap(),
                "--source",
                src.to_str().unwrap(),
                "--skill",
                "skill-a",
            ]))
            .unwrap(),
            ExitCode::FAILURE
        );

        // 5. Explicit --prune removes untouched locked & overlay entries cleanly
        // Restore skill-a first so prune removes it without conflict
        let _ = fs::remove_file(project.join(".agents/skills/skill-a/SKILL.md"));
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "inject",
                "--project",
                project.to_str().unwrap(),
                "--source",
                src.to_str().unwrap(),
                "--skill",
                "skill-b",
                "--prune",
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert!(!project.join(".agents/skills/skill-c/SKILL.md").exists());
        assert!(project.join(".agents/skills/skill-b/SKILL.md").is_file());
        let lock_after = load_lockfile(&project).unwrap();
        assert_eq!(lock_after.entries.len(), 1);
        assert!(
            lock_after
                .entries
                .values()
                .any(|e| e.component_id == "skill-b")
        );
        assert!(!resolve_overlay_state_path(&project).exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cli_budget_returns_failure_exit_code_when_over_budget() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("pa-cli-123-bgt-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let skill = root.join("SKILL.md");
        fs::write(
            &skill,
            "---\nname: budget-demo\ndescription: Token budget test skill.\n---\nBody text with several tokens.\n",
        )
        .unwrap();

        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "budget",
                "--limit",
                "1",
                skill.to_str().unwrap(),
            ]))
            .unwrap(),
            ExitCode::FAILURE
        );
        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "budget",
                "--limit",
                "10000",
                skill.to_str().unwrap(),
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cli_prepare_out_dir_blocks_nested_inside_source_and_allows_parent_escape() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("pa-cli-123-out-{}-{nanos}", std::process::id()));
        let src = root.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();

        // Non-existent nested subdir inside src must be rejected WITHOUT creating it
        let inside = src.join("new-dir").join("nested");
        let err = prepare_out_dir(&src, &inside).unwrap_err();
        assert!(err.contains("refusing to write"));
        assert!(!src.join("new-dir").exists());

        // Path traversing out of src via `..` must succeed instead of false-rejecting ancestor
        let outside = src.join("sub").join("..").join("..").join("escaped-out");
        let resolved = prepare_out_dir(&src, &outside).expect("outside path allowed");
        assert_eq!(
            resolved,
            fs::canonicalize(root.join("escaped-out")).unwrap()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cli_compile_router_refuses_symlinked_references_and_copies_nested_refs() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("pa-cli-123-ref-{}-{nanos}", std::process::id()));
        let src = root.join("src-skill");
        let out_ok = root.join("out-ok");
        let out_bad = root.join("out-bad");
        let external = root.join("external");
        fs::create_dir_all(src.join("references/nested")).unwrap();
        fs::create_dir_all(&out_bad).unwrap();
        fs::create_dir_all(&external).unwrap();
        fs::write(
            src.join("SKILL.md"),
            "---\nname: nested-ref-skill\ndescription: Nested ref test.\n---\nBody.\n",
        )
        .unwrap();
        fs::write(src.join("references/nested/guide.md"), "nested guide\n").unwrap();

        assert_eq!(
            run(Cli::parse_from([
                "pa",
                "compile-router",
                src.to_str().unwrap(),
                "--out",
                out_ok.to_str().unwrap(),
            ]))
            .unwrap(),
            ExitCode::SUCCESS
        );
        assert_eq!(
            fs::read_to_string(out_ok.join("references/nested/guide.md")).unwrap(),
            "nested guide\n"
        );

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&external, out_bad.join("references")).unwrap();
            let err = run(Cli::parse_from([
                "pa",
                "compile-router",
                src.to_str().unwrap(),
                "--out",
                out_bad.to_str().unwrap(),
            ]))
            .unwrap_err();
            assert!(err.contains("symlink"));
            assert!(!external.join("nested").exists());
        }

        let _ = fs::remove_dir_all(&root);
    }
}
