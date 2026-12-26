//! Read-only discovery, budget, indexing, sniffing, inspection, and doctor commands.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use pa_adapters::{
    GitSource, LocalPluginsSource, SourceProvider, adapter_for, index_upstream_tree,
    inspect_upstream_spec, resolve_head_sha, run_plugin_doctor, sniff_plugin_dir,
};
use pa_core::{
    PlatformTarget, ProviderKind, estimate_skill_tokens, parse_skill_markdown, summarize_budget,
};

pub fn platforms(json: bool) -> Result<ExitCode, String> {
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

    if json {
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

pub fn scan(json: bool, root: PathBuf) -> Result<ExitCode, String> {
    let source = LocalPluginsSource::new("local", root);
    let components = source.discover().map_err(|e| e.to_string())?;
    if json {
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

pub fn budget(json: bool, limit: Option<usize>, files: Vec<PathBuf>) -> Result<ExitCode, String> {
    let mut estimates = Vec::with_capacity(files.len());
    for path in &files {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed reading {}: {e}", path.display()))?;
        let doc = parse_skill_markdown(&raw)
            .map_err(|e| format!("failed parsing {}: {e}", path.display()))?;
        estimates.push(estimate_skill_tokens(&doc));
    }
    let summary = summarize_budget(&estimates, limit);
    if json {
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

pub fn index(
    json: bool,
    path: PathBuf,
    id: String,
    url: String,
    git_ref: String,
) -> Result<ExitCode, String> {
    let commit_sha = resolve_head_sha(&path).ok();
    let index =
        index_upstream_tree(&id, &url, &git_ref, commit_sha, &path).map_err(|e| e.to_string())?;
    if json {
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

pub fn fetch(json: bool, id: String, url: String, git_ref: String) -> Result<ExitCode, String> {
    let source = GitSource::from_xdg(id, url, git_ref).map_err(|e| e.to_string())?;
    let sha = source.fetch_shallow().map_err(|e| e.to_string())?;
    let index = source.build_and_save_index().map_err(|e| e.to_string())?;
    if json {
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

pub fn sniff(json: bool, path: PathBuf) -> Result<ExitCode, String> {
    let sniffed = sniff_plugin_dir(&path).map_err(|e| e.to_string())?;
    if json {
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

pub fn inspect(
    json: bool,
    provider: String,
    target: String,
    runner: Option<String>,
) -> Result<ExitCode, String> {
    let kind = parse_provider_kind(&provider)?;
    let inspection =
        inspect_upstream_spec(kind, &target, runner.as_deref()).map_err(|e| e.to_string())?;
    if json {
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
        if let Some(version) = &inspection.version {
            println!("version={version}");
        }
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

pub fn doctor(json: bool, path: PathBuf, check_updates: bool) -> Result<ExitCode, String> {
    let report = run_plugin_doctor(&path, check_updates).map_err(|e| e.to_string())?;
    if json {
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

pub(crate) fn parse_provider_kind(raw: &str) -> Result<ProviderKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "git" => Ok(ProviderKind::Git),
        "local" => Ok(ProviderKind::Local),
        "npm" => Ok(ProviderKind::Npm),
        "pypi" => Ok(ProviderKind::Pypi),
        "cargo" => Ok(ProviderKind::Cargo),
        "go" => Ok(ProviderKind::Go),
        "java" => Ok(ProviderKind::Java),
        "homebrew" | "brew" => Ok(ProviderKind::Homebrew),
        "release-asset" => Ok(ProviderKind::ReleaseAsset),
        "remote-http" => Ok(ProviderKind::RemoteHttp),
        other => Err(format!("unknown provider `{other}`")),
    }
}
