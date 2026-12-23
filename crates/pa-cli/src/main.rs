use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use pa_adapters::{
    GitSource, LocalPluginsSource, SourceProvider, adapter_for, index_upstream_tree,
    resolve_head_sha,
};
use pa_core::{PlatformTarget, estimate_skill_tokens, parse_skill_markdown, summarize_budget};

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
    }
}
