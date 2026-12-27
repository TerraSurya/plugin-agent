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

pub fn run(action: Track, json_mode: bool) -> Result<ExitCode> {
    let root = &std::env::current_dir()?;
    let result = match action {
        Track::Setup => tracks::setup(root),
        Track::New { slug, plugin } => tracks::new_track(root, &slug, plugin),
        Track::Approve { slug } => tracks::advance(root, &slug, false),
        Track::Start { slug } => tracks::advance(root, &slug, true),
        Track::Status => tracks::status(root),
        Track::Review { slug } => tracks::review(root, slug),
        Track::Revert {
            slug,
            phase,
            dry_run: _,
        } => tracks::revert(root, &slug, phase),
    }?;
    if json_mode {
        println!("{}", serde_json::to_string(&result)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    Ok(if result["ok"] == false {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Wrapper {
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        track: Track,
    }

    #[test]
    fn track_revert_parses_dry_run_and_global_json() {
        let parsed = Wrapper::parse_from(["pa", "--json", "revert", "demo", "--dry-run"]);
        assert!(parsed.json);
        match parsed.track {
            Track::Revert {
                slug,
                phase,
                dry_run,
            } => {
                assert_eq!(slug, "demo");
                assert!(phase.is_none());
                assert!(dry_run);
            }
            other => panic!("expected Revert, got {other:?}"),
        }
    }
}
