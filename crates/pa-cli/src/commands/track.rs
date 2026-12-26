//! Authoring workflow, independent of runtime injection and sync.
use clap::Subcommand;
use pa_adapters::{builder::Result, tracks};
use std::process::ExitCode;

#[derive(Debug, Subcommand)]
pub enum Track {
    /// Create missing authoring context without replacing existing notes.
    Setup,
    /// Draft a spec and plan. Select an ID under plugins/ in a multi-plugin repository.
    New {
        slug: String,
        #[arg(long)]
        plugin: Option<String>,
    },
    /// Record approval for a draft.
    Approve { slug: String },
    /// Begin implementing an approved track.
    Start { slug: String },
    /// List active and completed tracks with source readiness.
    Status,
    /// Check the selected implementation or the only pending implementation.
    Review { slug: Option<String> },
    /// Preview Git changes since draft (1), approval (2) or implementation (3).
    Revert {
        slug: String,
        #[arg(long)]
        phase: Option<usize>,
        /// Explicit preview. This command never applies a rollback.
        #[arg(long)]
        dry_run: bool,
    },
}

pub fn run(action: Track) -> Result<ExitCode> {
    let root = &std::env::current_dir()?;
    let result = match action {
        Track::Setup => tracks::setup(root),
        Track::New { slug, plugin } => tracks::new_track(root, &slug, plugin),
        Track::Approve { slug } => tracks::advance(root, &slug, false),
        Track::Start { slug } => tracks::advance(root, &slug, true),
        Track::Status => tracks::status(root),
        Track::Review { slug } => tracks::review(root, slug),
        Track::Revert { slug, phase, .. } => tracks::revert(root, &slug, phase),
    }?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(ExitCode::SUCCESS)
}
