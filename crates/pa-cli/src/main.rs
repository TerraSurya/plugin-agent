mod commands;
mod mcp_gateway;
mod skill_loader;

#[cfg(test)]
mod cli_tests;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "pa",
    version,
    about = "Plugin Agent CLI — plugin authoring, validation, skill inspection and sync"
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
    #[command(flatten)]
    Author(commands::author::AuthorCommand),
    /// Manage opt-in authoring tracks in the current project.
    Track {
        #[command(subcommand)]
        action: commands::track::Track,
    },
    /// Preview or apply a reviewed installation in a native user profile.
    Install(commands::plugins::Install),
    /// Inspect registrations and manage user plugins with reviewed plans.
    Plugins {
        #[command(subcommand)]
        action: commands::plugins::Plugins,
    },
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
        /// Remove omitted managed files and keys across all targets and sources.
        /// Review removals with --dry-run before applying.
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
        /// Provider (`git`, `local`, `npm`, `pypi`, `homebrew`, `cargo`, `go`, `java`, `release-asset`, `remote-http`).
        #[arg(long)]
        provider: String,
        /// Repository URL, local directory path, or package identifier.
        target: String,
        /// Optional package runner override (`npx`, `uvx`, `brew`, `cargo`, `go`, `java`, `pipx`).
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
    let json = cli.json;
    match cli.command {
        Commands::Track { action } => commands::track::run(action, json).map_err(|e| e.to_string()),
        Commands::Author(command) => {
            commands::author::run(command, json).map_err(|err| err.to_string())
        }
        Commands::Install(args) => commands::plugins::install(args, json),
        Commands::Plugins { action } => commands::plugins::run(action, json),
        Commands::Platforms => commands::inspect::platforms(json),
        Commands::Scan { root } => commands::inspect::scan(json, root),
        Commands::Budget { limit, files } => commands::inspect::budget(json, limit, files),
        Commands::Index {
            path,
            id,
            url,
            git_ref,
        } => commands::inspect::index(json, path, id, url, git_ref),
        Commands::Fetch { id, url, git_ref } => commands::inspect::fetch(json, id, url, git_ref),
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
        } => commands::inject::inject(
            json,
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
        ),
        Commands::Preview {
            source,
            skills,
            limit,
            mermaid,
        } => commands::skills::preview(json, source, skills, limit, mermaid),
        Commands::Sniff { path } => commands::inspect::sniff(json, path),
        Commands::Inspect {
            provider,
            target,
            runner,
        } => commands::inspect::inspect(json, provider, target, runner),
        Commands::Doctor {
            path,
            check_updates,
        } => commands::inspect::doctor(json, path, check_updates),
        Commands::Retrieve {
            path,
            query,
            budget,
        } => commands::skills::retrieve(json, path, query, budget),
        Commands::Reduce {
            path,
            out,
            aggressive,
        } => commands::skills::reduce(json, path, out, aggressive),
        Commands::CompileRouter {
            path,
            out,
            max_lines,
            reduce,
            aggressive,
            hub,
            name,
            description,
        } => commands::skills::compile_router(
            json,
            path,
            out,
            max_lines,
            reduce,
            aggressive,
            hub,
            name,
            description,
        ),
        Commands::McpGateway { roots } => {
            let state = mcp_gateway::GatewayState::from_roots(&roots)?;
            mcp_gateway::run_stdio(&state).map(|()| ExitCode::SUCCESS)
        }
    }
}
