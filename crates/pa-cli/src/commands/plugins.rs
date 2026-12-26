use clap::Subcommand;
use pa_adapters::plugins::{Offer, Support, capabilities, discover};
use pa_core::PlatformTarget;
use std::process::ExitCode;

#[derive(Debug, Subcommand)]
pub enum Plugins {
    /// Show adapter support without running any host commands.
    Capabilities,
    /// Query one native CLI in the current profile and directory.
    List {
        #[arg(long)]
        target: PlatformTarget,
        /// Also request available marketplace entries (Codex and Claude Code).
        #[arg(long)]
        available: bool,
    },
}

fn summary(p: &Offer) -> String {
    format!(
        "{}  source={}  version={}",
        p.id,
        p.source.as_deref().unwrap_or("unknown"),
        p.version.as_deref().unwrap_or("unknown")
    )
}

pub fn run(action: Plugins, json: bool) -> Result<ExitCode, String> {
    match action {
        Plugins::Capabilities => {
            let rows = PlatformTarget::ALL.map(capabilities);
            if json {
                println!("{}", serde_json::json!(rows));
            } else {
                println!(
                    "HOST          LIST  OFFERS  INSTALL  ENABLE  DISABLE  UPDATE  REMOVE  ROLLBACK"
                );
                for row in rows {
                    let display = |status| match status {
                        Support::Supported => "yes",
                        Support::NativeOnly => "native",
                        Support::Unsupported => "-",
                    };
                    println!(
                        "{:<13} {:<5} {:<7} {:<8} {:<7} {:<8} {:<7} {:<7} {}",
                        row.target,
                        display(row.inventory),
                        display(row.available),
                        display(row.install),
                        display(row.enable),
                        display(row.disable),
                        display(row.update),
                        display(row.remove),
                        display(row.rollback)
                    );
                }
                println!("yes = supported by pa, native = host CLI only, - = unsupported");
            }
        }
        Plugins::List { target, available } => {
            let inventory = discover(target, available)?;
            if json {
                println!("{}", serde_json::json!(inventory));
            } else {
                println!("{target} — installed ({})", inventory.installed.len());
                for entry in inventory.installed {
                    let enabled = match entry.enabled {
                        Some(true) => "enabled",
                        Some(false) => "disabled",
                        None => "enabled=unknown",
                    };
                    print!(
                        "  {}  scope={}  {enabled}  {}",
                        summary(&entry.plugin),
                        entry.scope.as_deref().unwrap_or("unknown"),
                        if entry.managed {
                            "managed"
                        } else {
                            "unmanaged"
                        }
                    );
                    if let Some(active) = entry.project_enabled {
                        print!("  project-enabled={active}");
                    }
                    if entry.duplicate {
                        print!("  DUPLICATE");
                    }
                    println!();
                }
                if let Some(offers) = inventory.available {
                    println!("Available ({})", offers.len());
                    for offer in offers {
                        println!("  {}", summary(&offer));
                    }
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
