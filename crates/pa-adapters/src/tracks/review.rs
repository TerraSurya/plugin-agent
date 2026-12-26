//! Check the selected source and bind readiness to its reviewed contents.
use super::*;
use crate::{builder, languages, parse_risk_tier};
use pa_core::{RiskTier, sha256_hex};
use regex::bytes::Regex;
use std::{collections::BTreeMap, sync::LazyLock, time::Duration};

static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)(/(home|Users)/[^/\s]+/|[a-z]:\\Users\\|-----BEGIN [A-Z ]*PRIVATE KEY-----|gh[pousr]_[a-z0-9]{20,}|github_pat_[a-z0-9_]{20,}|AKIA[A-Z0-9]{16}|sk-[a-z0-9_-]{20,}|(password|api[_-]?key|secret|token)["']?\s*[:=]\s*["']?[a-z0-9_+/.-]{8,})"#
).expect("valid private data pattern")
});

fn scan(source: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, String>) -> Result<()> {
    for child in fs::read_dir(dir)? {
        let child = child?;
        let path = child.path();
        let kind = child.file_type()?;
        let name = child
            .file_name()
            .into_string()
            .map_err(|_| "invalid source path")?;
        if kind.is_symlink() {
            return Err("symlink in reviewed source".into());
        }
        if dir == source
            && matches!(
                name.as_str(),
                ".git" | ".plugin-agent" | "dist" | "target" | "node_modules" | ".venv"
            )
        {
            continue;
        }
        if matches!(
            name.as_str(),
            ".env" | "config.env" | "token.json" | "credentials.json" | "id_rsa" | "id_ed25519"
        ) || (name.starts_with(".env.") && name != ".env.example")
            || [".pem", ".key", ".local.json", ".local.toml"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
            || name.chars().any(char::is_control)
            || name.contains('\\')
        {
            return Err("unsafe or private file in reviewed source".into());
        }
        if kind.is_dir() {
            scan(source, &path, files)?;
        } else if kind.is_file() {
            let bytes = fs::read(&path)?;
            if PRIVATE.is_match(&bytes) {
                return Err("possible secret or machine-local path in reviewed source".into());
            }
            files.insert(path.strip_prefix(source)?.to_owned(), sha256_hex(&bytes));
        } else {
            return Err("unsupported source file".into());
        }
    }
    Ok(())
}

fn reference(root: &Path, plugin: Option<&str>) -> Result<String> {
    if let Some(id) = plugin {
        slug(id)?;
        return Ok(format!("plugins/{id}"));
    }
    if root.join("plugin-source.json").is_file() {
        return Ok(".".into());
    }
    let report = builder::validate_contract(root, None)?;
    let plugins = report["plugins"].as_array().ok_or("missing sources")?;
    if plugins.len() != 1 {
        return Err("use pa track new <slug> --plugin <id> in multi-plugin repositories".into());
    }
    Ok(format!(
        "plugins/{}",
        slug(plugins[0]["plugin"].as_str().ok_or("missing id")?)?
    ))
}

pub(super) fn fingerprint(root: &Path, plugin: Option<&str>) -> Result<String> {
    let descriptor = builder::descriptor(root, &reference(root, plugin)?)?;
    if !descriptor.is_file() {
        return Err("missing plugin descriptor".into());
    }
    let source = descriptor.parent().ok_or("missing source")?;
    let mut files = BTreeMap::new();
    scan(source, source, &mut files)?;
    Ok(sha256_hex(&serde_json::to_vec(&files)?))
}

fn audit(manifest: &Value) -> Result<&str> {
    let license = manifest["license"]
        .as_str()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !matches!(
                    s.to_ascii_uppercase().as_str(),
                    "TODO" | "UNKNOWN" | "NOASSERTION"
                )
        })
        .ok_or("declare the plugin license before review")?;
    let components = manifest["components"]
        .as_array()
        .ok_or("missing components")?;
    for c in components {
        let minimum = match c["kind"].as_str() {
            Some("mcp-server") => RiskTier::Tier2Runtime,
            Some("cli" | "command" | "hook") => RiskTier::Tier1Executable,
            _ => RiskTier::Tier0Declarative,
        };
        if parse_risk_tier(&c["riskTier"]).unwrap_or_default() < minimum {
            return Err("component riskTier missing or below the required minimum".into());
        }
    }
    for u in manifest
        .get("upstream")
        .into_iter()
        .chain(manifest["upstreams"].as_array().into_iter().flatten())
        .chain(
            components
                .iter()
                .filter_map(|c| c.get("upstream").filter(|v| v.is_object())),
        )
    {
        let tier =
            parse_risk_tier(&u["riskTier"]).ok_or("declare upstream riskTier before review")?;
        if matches!(u["provider"].as_str(), Some("go" | "java")) && tier < RiskTier::Tier2Runtime {
            return Err("Go and Java runtime dependencies require riskTier 2".into());
        }
    }
    Ok(license)
}

pub(super) fn run(root: &Path, plugin: Option<&str>) -> Result<(String, Value)> {
    let id = reference(root, plugin)?;
    let before = fingerprint(root, plugin)?;
    builder::validate_contract(root, Some(&id))?;
    let path = builder::descriptor(root, &id)?;
    let manifest: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let license = audit(&manifest)?;
    let mut targets = vec![];
    for target in manifest["targets"]
        .as_object()
        .ok_or("missing targets")?
        .keys()
    {
        let result = builder::check(root, &id, target, false, Duration::from_secs(30))?;
        if result["ok"] != true {
            return Err("target check failed".into());
        }
        targets.push(target);
    }
    let languages = languages::review(path.parent().ok_or("missing source")?, &manifest)?;
    if before != fingerprint(root, plugin)? {
        return Err("source changed during review".into());
    }
    Ok((
        before,
        json!({"plugin":manifest["name"],"validate_contract":true,"check":targets,"language_checks":languages,
        "secret_and_path_scan":true,"risk_tiers":true,"license":license}),
    ))
}
