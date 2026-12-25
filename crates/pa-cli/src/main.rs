use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use pa_adapters::{
    GitSource, LocalPluginsSource, SourceProvider, adapter_for, collect_component_config_patch,
    collect_component_emitted_files, index_upstream_tree, inspect_upstream_spec, resolve_head_sha,
    run_plugin_doctor, sniff_plugin_dir,
};
use pa_core::{
    BudgetWarning, ComponentKind, DesiredInjection, InjectionMode, PlatformTarget, ProviderKind,
    RetrievalRequest, SkillCandidate, apply_project_injection_with_patches,
    detect_overlapping_scopes, estimate_skill_dir_tokens, estimate_skill_tokens, load_lockfile,
    parse_skill_markdown, retrieve_within_budget, save_lockfile, summarize_budget,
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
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
            Ok(())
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
            Ok(())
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
            Ok(())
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
            Ok(())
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
            Ok(())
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
                    .find(|c| &c.id == skill_id)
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
            let report = apply_project_injection_with_patches(
                &project,
                &prev_lock,
                &std::collections::BTreeMap::new(),
                &desired,
                &desired_patches,
                dry_run,
            )
            .map_err(|e| e.to_string())?;

            if !dry_run && !overlay {
                save_lockfile(&project, &report.updated_lockfile).map_err(|e| e.to_string())?;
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
            Ok(())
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
                if let Some(comp) = index.components.iter().find(|c| &c.id == skill_id) {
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
            Ok(())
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
            Ok(())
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
            Ok(())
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
            Ok(())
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
            Ok(())
        }
    }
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

        run(Cli::parse_from([
            "pa",
            "--json",
            "sniff",
            dir.to_str().unwrap(),
        ]))
        .unwrap();
        run(Cli::parse_from([
            "pa",
            "--json",
            "inspect",
            "--provider",
            "npm",
            "@example/mcp@1.0.0",
        ]))
        .unwrap();
        run(Cli::parse_from([
            "pa",
            "--json",
            "doctor",
            dir.to_str().unwrap(),
        ]))
        .unwrap();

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
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }
}
