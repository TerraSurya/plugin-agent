use clap::Subcommand;
use pa_adapters::plugins::plan::{
    command_line,
    lifecycle::{self, Operation},
};
use pa_adapters::plugins::{Offer, Support, capabilities, discover};
use pa_core::PlatformTarget;
use std::process::ExitCode;

#[derive(Debug, Subcommand)]
pub enum Plugins {
    /// Show adapter support without running any host commands.
    Capabilities,
    /// Enable a managed user plugin.
    Enable(Global),
    /// Disable a managed user plugin.
    Disable(Global),
    /// Update from the recorded marketplace.
    Update(Global),
    /// Uninstall one managed user registration.
    Remove(Global),
    /// Reverse the last supported managed change.
    Rollback(Global),
    /// Safely abort or reconcile a stuck pending or unverified plugin receipt.
    Reconcile(Global),
    /// Unregister and delete a managed Claude Code local marketplace (pa-<id>) after removal.
    UnregisterMarketplace(Global),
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
        Plugins::Enable(args) => return manage(args, Operation::Enable, json),
        Plugins::Disable(args) => return manage(args, Operation::Disable, json),
        Plugins::Update(args) => return manage(args, Operation::Update, json),
        Plugins::Remove(args) => return manage(args, Operation::Remove, json),
        Plugins::Rollback(args) => return manage(args, Operation::Rollback, json),
        Plugins::Reconcile(args) => return reconcile(args, json),
        Plugins::UnregisterMarketplace(args) => return unregister_marketplace(args, json),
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

#[derive(Debug, clap::Args)]
pub struct Global {
    /// Stable package ID without the marketplace suffix.
    plugin: String,
    #[arg(long)]
    target: PlatformTarget,
    /// Explicit global scope is required. Project sync uses pa inject.
    #[arg(long,value_parser=["global"])]
    scope: String,
    /// Preview the operation and its confirmation ID.
    #[arg(long, required_unless_present = "apply", conflicts_with = "apply")]
    dry_run: bool,
    /// Apply the exact operation reviewed with --dry-run.
    #[arg(long, value_name = "PLAN_ID")]
    apply: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct Install {
    #[command(flatten)]
    global: Global,
    /// Record ownership of one matching user registration without enabling it.
    #[arg(long)]
    adopt: bool,
    /// Explicit registered marketplace name for Codex or Claude Code.
    #[arg(long, conflicts_with = "package", required_unless_present = "package")]
    marketplace: Option<String>,
    /// Antigravity package or Claude Code local marketplace setup preview.
    #[arg(long)]
    package: Option<std::path::PathBuf>,
}

pub fn install(args: Install, json: bool) -> Result<ExitCode, String> {
    use pa_adapters::plugins::plan::{self, Source, Status};
    let source = match (args.marketplace, args.package) {
        (Some(name), None) => Source::Marketplace(name),
        (None, Some(path)) => Source::Package(path),
        _ => return Err("select one source".into()),
    };
    if let Some(approval) = args.global.apply {
        let plan = plan::apply(
            args.global.target,
            &args.global.plugin,
            source,
            args.adopt,
            &approval,
        )?;
        if json {
            println!(
                "{}",
                serde_json::json!({"target":plan.target,"id":plan.id,"scope":plan.scope,"action":plan.action,"source":plan.source,"status":"verified","revision":plan.revision})
            );
        } else if plan.action == plan::Action::RegisterMarketplace {
            println!(
                "Verified marketplace {}. Preview installation separately with --marketplace {}.",
                plan.source, plan.source
            );
        } else {
            println!(
                "Verified {} in the {} user profile ({:?}).",
                plan.id, plan.target, plan.action
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    let plan = plan::review(args.global.target, &args.global.plugin, source, args.adopt)?;
    let approval = (plan.status != Status::Blocked)
        .then(|| plan.plan_id())
        .transpose()?;
    if json {
        let mut value = serde_json::json!(plan);
        value["plan_id"] = approval.into();
        println!("{value}");
    } else {
        println!("Global Platform • {} • {} • dry run", plan.target, plan.id);
        println!(
            "Profile: {}\nSource: {}",
            plan.profile.display(),
            plan.source
        );
        if let Some(path) = &plan.package {
            println!("Package: {}", path.display());
        }
        if let Some(version) = &plan.version {
            println!("Version: {version}");
        }
        if let Some(revision) = &plan.revision {
            println!("Revision: {revision}");
        }
        for notice in &plan.permissions {
            println!("  {notice}");
        }
        for reason in &plan.conflicts {
            println!("Blocked: {reason}");
        }
        for line in plan.command_lines() {
            println!("Proposed command: {line}");
        }
        if let Some(approval) = approval {
            println!("To confirm, replace --dry-run with --apply {approval}");
        }
        println!("No changes applied.");
    }
    Ok(if plan.status == Status::Blocked {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn manage(args: Global, op: Operation, json: bool) -> Result<ExitCode, String> {
    let plan = match &args.apply {
        Some(approval) => lifecycle::apply(args.target, &args.plugin, op, approval)?,
        None => lifecycle::preview(args.target, &args.plugin, op)?,
    };
    if json {
        let mut value = serde_json::json!(plan);
        if args.dry_run {
            value["status"] = "preview".into();
            value["plan_id"] = plan.plan_id()?.into();
        } else {
            value["status"] = "verified".into();
        }
        println!("{value}");
    } else if args.dry_run {
        println!("Global Platform • {} • {} • {op:?}", plan.target, plan.id);
        println!(
            "Profile: {}\nSource: {}\nPackage: {}",
            plan.profile.display(),
            plan.source,
            plan.package.display()
        );
        for (label, state) in [
            ("Before", &plan.change.before),
            ("After", &plan.change.after),
        ] {
            let status = match state.enabled {
                Some(true) => "enabled",
                Some(false) => "disabled",
                None => "absent",
            };
            println!("{label}: {status} • {} • {}", state.version, state.revision);
        }
        for notice in &plan.permissions {
            println!("  {notice}")
        }
        for args in &plan.commands {
            println!("Proposed command: {}", command_line(args))
        }
        println!(
            "To confirm, replace --dry-run with --apply {}",
            plan.plan_id()?
        );
        println!("No changes applied.");
    } else {
        println!(
            "Verified {op:?} for {} in the {} user profile.",
            plan.id, plan.target
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn reconcile(args: Global, json: bool) -> Result<ExitCode, String> {
    let plan = match &args.apply {
        Some(approval) => lifecycle::reconcile_apply(args.target, &args.plugin, approval)?,
        None => lifecycle::reconcile_preview(args.target, &args.plugin)?,
    };
    if json {
        let mut value = serde_json::json!(plan);
        if args.dry_run {
            value["status"] = "preview".into();
            value["plan_id"] = plan.plan_id()?.into();
        } else {
            value["status"] = "reconciled".into();
        }
        println!("{value}");
    } else if args.dry_run {
        println!(
            "Global Platform • {} • {} • Reconcile ({:?})",
            plan.target, plan.id, plan.resolution
        );
        println!(
            "Profile: {}\nSource: {}\nPackage: {}",
            plan.profile.display(),
            plan.source,
            plan.package.display()
        );
        for note in &plan.notes {
            println!("  {note}");
        }
        println!(
            "To confirm, replace --dry-run with --apply {}",
            plan.plan_id()?
        );
        println!("No changes applied.");
    } else {
        println!(
            "Reconciled {} ({:?}) in the {} user profile.",
            plan.id, plan.resolution, plan.target
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn unregister_marketplace(args: Global, json: bool) -> Result<ExitCode, String> {
    let plan = match &args.apply {
        Some(approval) => {
            lifecycle::unregister_marketplace_apply(args.target, &args.plugin, approval)?
        }
        None => lifecycle::unregister_marketplace_preview(args.target, &args.plugin)?,
    };
    if json {
        let mut value = serde_json::json!(plan);
        if args.dry_run {
            value["status"] = "preview".into();
            value["plan_id"] = plan.plan_id()?.into();
        } else {
            value["status"] = "unregistered".into();
        }
        println!("{value}");
    } else if args.dry_run {
        println!(
            "Global Platform • {} • {} • Unregister Marketplace ({})",
            plan.target, plan.id, plan.source
        );
        println!(
            "Profile: {}\nDestination: {}",
            plan.profile.display(),
            plan.destination.display()
        );
        for note in &plan.notes {
            println!("  {note}");
        }
        for args in &plan.commands {
            println!("Proposed command: {}", command_line(args));
        }
        println!(
            "To confirm, replace --dry-run with --apply {}",
            plan.plan_id()?
        );
        println!("No changes applied.");
    } else {
        println!(
            "Unregistered local marketplace {} for {} in the {} user profile.",
            plan.source, plan.id, plan.target
        );
    }
    Ok(ExitCode::SUCCESS)
}
