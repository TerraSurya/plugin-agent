//! Read-only upstream inspector and plugin prerequisite/update doctor (Issue #102).
//!
//! Covers open Git catalogs and standard package registries (`git`, `local`, `npm`,
//! `pypi`, `homebrew`, `cargo`, `release-asset`, `remote-http`). Never stores or emits
//! environment variable values, and never mutates local plugin or project files.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use pa_core::{ProviderKind, RiskTier};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::manifest::ParsedPluginMeta;
use crate::sniffer::{PluginFormat, sniff_plugin_dir};
use crate::source::{AdapterError, AdapterResult, PluginUpstreamMeta};

const ALLOWED_RUNNERS: &[&str] = &["npx", "uvx", "brew", "cargo", "pipx"];
const KNOWN_LAUNCHERS: &[&str] = &["npx", "uvx", "brew", "cargo", "pipx", "python3", "node"];
const IGNORED_TEMPLATE_VARS: &[&str] = &["PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"];

/// Normalized read-only metadata returned by [`inspect_upstream_spec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamInspection {
    pub provider: ProviderKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    pub risk_tier: RiskTier,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_invocation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_mcp: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prerequisites: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_format: Option<PluginFormat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub catalog_plugins: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Availability result for a local CLI runner on `PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerCheck {
    pub runner: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<PathBuf>,
}

/// Presence check for a referenced environment variable (never stores its value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvVarCheck {
    pub name: String,
    pub present: bool,
}

/// Non-destructive update status for one declared upstream source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamUpdateStatus {
    pub id: String,
    pub provider: ProviderKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_ref: Option<String>,
    /// One of `"up-to-date"`, `"outdated"`, `"unpinned"`, `"offline-skipped"`, `"unavailable"`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Complete report produced by [`run_plugin_doctor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub plugin: String,
    pub runners: Vec<RunnerCheck>,
    pub env_vars: Vec<EnvVarCheck>,
    pub updates: Vec<UpstreamUpdateStatus>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Inspects an open/standard upstream specification strictly read-only.
pub fn inspect_upstream_spec(
    provider: ProviderKind,
    target: &str,
    runner_override: Option<&str>,
) -> AdapterResult<UpstreamInspection> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(AdapterError::Unavailable {
            id: target.to_string(),
            reason: "upstream target must be a non-empty string without control characters".into(),
        });
    }

    let override_runner = match runner_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) if ALLOWED_RUNNERS.contains(&r) => Some(r.to_string()),
        Some(r) => {
            return Err(AdapterError::Unavailable {
                id: trimmed.to_string(),
                reason: format!(
                    "invalid runner `{r}` (expected one of {})",
                    ALLOWED_RUNNERS.join(", ")
                ),
            });
        }
        None => None,
    };

    let mut warnings = Vec::new();
    match provider {
        ProviderKind::Local => {
            let sniffed = sniff_plugin_dir(Path::new(trimmed))?;
            let license = fs::symlink_metadata(Path::new(trimmed).join("plugin-source.json"))
                .ok()
                .filter(|m| !m.file_type().is_symlink() && m.is_file())
                .and_then(|_| {
                    ParsedPluginMeta::load(&Path::new(trimmed).join("plugin-source.json")).ok()
                })
                .and_then(|m| m.license);
            let risk_tier = if sniffed.has_mcp {
                RiskTier::Tier2Runtime
            } else if sniffed.has_hooks {
                RiskTier::Tier1Executable
            } else {
                RiskTier::Tier0Declarative
            };
            if sniffed.format == PluginFormat::Unknown {
                warnings.push("No recognized plugin manifest or SKILL.md layout found.".into());
            }
            Ok(UpstreamInspection {
                provider,
                target: trimmed.to_string(),
                runner: override_runner,
                risk_tier,
                version: None,
                license,
                recommended_invocation: None,
                recommended_mcp: None,
                prerequisites: Vec::new(),
                detected_format: Some(sniffed.format),
                catalog_plugins: sniffed.catalog_plugins,
                warnings,
            })
        }
        ProviderKind::Git => {
            validate_open_git_url(trimmed)?;
            Ok(UpstreamInspection {
                provider,
                target: trimmed.to_string(),
                runner: override_runner,
                risk_tier: RiskTier::Tier0Declarative,
                version: None,
                license: None,
                recommended_invocation: Some(format!("git clone --depth 1 {trimmed}")),
                recommended_mcp: None,
                prerequisites: vec![
                    "git available on PATH".into(),
                    "Pin an exact commit SHA and verify upstream license before redistribution"
                        .into(),
                ],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings: vec![
                    "Inspect repository contents with `pa sniff` after fetching to confirm Risk Tier and MCP/hook presence."
                        .into(),
                ],
            })
        }
        ProviderKind::RemoteHttp => {
            validate_https_no_creds(trimmed)?;
            Ok(UpstreamInspection {
                provider,
                target: trimmed.to_string(),
                runner: None,
                risk_tier: RiskTier::Tier2Runtime,
                version: None,
                license: None,
                recommended_invocation: None,
                recommended_mcp: Some(json!({
                    "type": "streamable-http",
                    "url": trimmed
                })),
                prerequisites: vec![
                    "Network access to the HTTPS endpoint".into(),
                    "Configure any required authentication headers via environment variables"
                        .into(),
                ],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings,
            })
        }
        ProviderKind::ReleaseAsset => {
            validate_https_no_creds(trimmed)?;
            Ok(UpstreamInspection {
                provider,
                target: trimmed.to_string(),
                runner: override_runner,
                risk_tier: RiskTier::Tier2Runtime,
                version: None,
                license: None,
                recommended_invocation: None,
                recommended_mcp: None,
                prerequisites: vec![
                    "Verify release archive SHA-256 checksum before execution".into(),
                ],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings,
            })
        }
        ProviderKind::Npm => {
            validate_package_spec(trimmed)?;
            let (pkg, version) = split_at_version(trimmed);
            let runner = override_runner.unwrap_or_else(|| "npx".into());
            let args = if runner == "npx" {
                vec!["-y".to_string(), trimmed.to_string()]
            } else {
                vec![trimmed.to_string()]
            };
            let inv = format!("{runner} {}", args.join(" "));
            Ok(UpstreamInspection {
                provider,
                target: pkg,
                runner: Some(runner.clone()),
                risk_tier: RiskTier::Tier2Runtime,
                version: version.clone(),
                license: None,
                recommended_invocation: Some(inv),
                recommended_mcp: Some(json!({
                    "type": "stdio",
                    "command": runner,
                    "args": args
                })),
                prerequisites: vec![
                    format!("{runner} installed on PATH"),
                    "Node.js runtime available".into(),
                ],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings: if version.is_none() {
                    vec!["Consider pinning an exact package version (e.g. pkg@x.y.z).".into()]
                } else {
                    warnings
                },
            })
        }
        ProviderKind::Pypi => {
            validate_package_spec(trimmed)?;
            let (pkg, version) = split_pypi_version(trimmed);
            let runner = override_runner.unwrap_or_else(|| "uvx".into());
            let args = vec![trimmed.to_string()];
            let inv = format!("{runner} {}", args.join(" "));
            Ok(UpstreamInspection {
                provider,
                target: pkg,
                runner: Some(runner.clone()),
                risk_tier: RiskTier::Tier2Runtime,
                version: version.clone(),
                license: None,
                recommended_invocation: Some(inv),
                recommended_mcp: Some(json!({
                    "type": "stdio",
                    "command": runner,
                    "args": args
                })),
                prerequisites: vec![format!("{runner} installed on PATH")],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings: if version.is_none() {
                    vec!["Consider pinning an exact package version (e.g. pkg==x.y.z).".into()]
                } else {
                    warnings
                },
            })
        }
        ProviderKind::Homebrew => {
            validate_package_spec(trimmed)?;
            let (formula, version) = split_at_version(trimmed);
            let bin_name = formula
                .rsplit('/')
                .next()
                .unwrap_or(formula.as_str())
                .to_string();
            let runner = override_runner.unwrap_or_else(|| "brew".into());
            Ok(UpstreamInspection {
                provider,
                target: formula.clone(),
                runner: Some(runner),
                risk_tier: RiskTier::Tier2Runtime,
                version,
                license: None,
                recommended_invocation: Some(format!("brew install {formula}")),
                recommended_mcp: Some(json!({
                    "type": "stdio",
                    "command": bin_name,
                    "args": []
                })),
                prerequisites: vec![
                    "Homebrew (`brew`) installed on PATH".into(),
                    format!("Installed formula binary `{bin_name}` on PATH"),
                ],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings,
            })
        }
        ProviderKind::Cargo => {
            validate_package_spec(trimmed)?;
            let (crate_name, version) = split_at_version(trimmed);
            let runner = override_runner.unwrap_or_else(|| "cargo".into());
            let inv = if let Some(ver) = &version {
                format!("cargo install --locked {crate_name} --version {ver}")
            } else {
                format!("cargo install --locked {crate_name}")
            };
            Ok(UpstreamInspection {
                provider,
                target: crate_name.clone(),
                runner: Some(runner),
                risk_tier: RiskTier::Tier2Runtime,
                version,
                license: None,
                recommended_invocation: Some(inv),
                recommended_mcp: Some(json!({
                    "type": "stdio",
                    "command": crate_name,
                    "args": []
                })),
                prerequisites: vec![
                    "Rust toolchain (`cargo`) installed on PATH".into(),
                    format!("Installed binary `{crate_name}` on PATH"),
                ],
                detected_format: None,
                catalog_plugins: Vec::new(),
                warnings,
            })
        }
    }
}

/// Runs read-only runner, environment variable presence, and optional update checks
/// for a plugin directory or `plugin-source.json` descriptor.
pub fn run_plugin_doctor(path: &Path, check_updates: bool) -> AdapterResult<DoctorReport> {
    run_plugin_doctor_with(
        path,
        check_updates,
        find_in_path,
        |name| env::var_os(name).is_some_and(|v| !v.is_empty()),
        probe_upstream_latest,
    )
}

/// Testable core for [`run_plugin_doctor`] accepting injectable probes.
pub fn run_plugin_doctor_with<F, E, U>(
    path: &Path,
    check_updates: bool,
    runner_finder: F,
    env_present: E,
    mut latest_probe: U,
) -> AdapterResult<DoctorReport>
where
    F: Fn(&str) -> Option<PathBuf>,
    E: Fn(&str) -> bool,
    U: FnMut(&PluginUpstreamMeta) -> Result<String, String>,
{
    let descriptor = resolve_descriptor_path(path)?;
    let meta = ParsedPluginMeta::load(&descriptor)?;
    let raw_manifest: Value = fs::read_to_string(&descriptor)
        .map_err(|source| AdapterError::Io {
            path: descriptor.clone(),
            source,
        })
        .and_then(|raw| {
            serde_json::from_str(&raw).map_err(|e| AdapterError::Unavailable {
                id: descriptor.display().to_string(),
                reason: format!("invalid plugin-source.json: {e}"),
            })
        })?;

    let mut runners_set = BTreeSet::new();
    let mut env_set = BTreeSet::new();
    let mut upstreams: Vec<PluginUpstreamMeta> = Vec::new();
    let mut seen_upstreams = BTreeSet::new();

    let mut push_upstream = |u: &PluginUpstreamMeta| {
        if let Some(r) = default_runner_for(u) {
            runners_set.insert(r);
        }
        let key = format!(
            "{}:{}:{}",
            u.id.as_deref().unwrap_or(""),
            u.provider as u8,
            u.url
        );
        if seen_upstreams.insert(key) {
            upstreams.push(u.clone());
        }
    };

    if let Some(u) = &meta.upstream {
        push_upstream(u);
    }
    for u in &meta.upstreams {
        push_upstream(u);
    }
    for spec in &meta.declared_components {
        if let Some(u) = &spec.upstream {
            push_upstream(u);
        }
    }

    collect_mcp_requirements(&raw_manifest, &mut runners_set, &mut env_set);

    let runners: Vec<RunnerCheck> = runners_set
        .into_iter()
        .map(|runner| {
            let resolved_path = runner_finder(&runner);
            RunnerCheck {
                runner,
                available: resolved_path.is_some(),
                resolved_path,
            }
        })
        .collect();

    let env_vars: Vec<EnvVarCheck> = env_set
        .into_iter()
        .map(|name| EnvVarCheck {
            present: env_present(&name),
            name,
        })
        .collect();

    let mut warnings = Vec::new();
    let mut updates = Vec::new();
    for (idx, u) in upstreams.iter().enumerate() {
        let id =
            u.id.clone()
                .unwrap_or_else(|| format!("upstream-{}", idx + 1));
        if !check_updates {
            updates.push(UpstreamUpdateStatus {
                id,
                provider: u.provider,
                target: u.url.clone(),
                pinned_ref: u.git_ref.clone(),
                latest_ref: None,
                status: "offline-skipped".into(),
                detail: Some("Run with --check-updates to query upstream refs.".into()),
            });
            continue;
        }
        match latest_probe(u) {
            Ok(latest) => {
                let (status, detail) = match u.git_ref.as_deref() {
                    None => (
                        "unpinned",
                        Some("No pinned ref/version declared in plugin-source.json.".into()),
                    ),
                    Some(pinned)
                        if u.provider == ProviderKind::Git
                            && !is_git_hex_sha(pinned)
                            && !refs_match(pinned, &latest) =>
                    {
                        (
                            "unpinned",
                            Some(format!(
                                "Ref `{pinned}` is symbolic (resolves to `{}`); pin an exact commit SHA to detect drift.",
                                pa_core::truncate_prefix(&latest, 12)
                            )),
                        )
                    }
                    Some(pinned) if refs_match(pinned, &latest) => ("up-to-date", None),
                    Some(pinned) => (
                        "outdated",
                        Some(format!(
                            "Pinned `{pinned}` differs from upstream `{latest}`."
                        )),
                    ),
                };
                if status == "outdated" {
                    warnings.push(format!("Upstream `{id}` has newer ref `{latest}`."));
                }
                updates.push(UpstreamUpdateStatus {
                    id,
                    provider: u.provider,
                    target: u.url.clone(),
                    pinned_ref: u.git_ref.clone(),
                    latest_ref: Some(latest),
                    status: status.into(),
                    detail,
                });
            }
            Err(reason) => {
                updates.push(UpstreamUpdateStatus {
                    id,
                    provider: u.provider,
                    target: u.url.clone(),
                    pinned_ref: u.git_ref.clone(),
                    latest_ref: None,
                    status: "unavailable".into(),
                    detail: Some(reason),
                });
            }
        }
    }

    let ok = runners.iter().all(|r| r.available)
        && env_vars.iter().all(|e| e.present)
        && updates.iter().all(|u| u.status != "outdated");

    Ok(DoctorReport {
        ok,
        plugin: meta.plugin_id,
        runners,
        env_vars,
        updates,
        warnings,
    })
}

fn resolve_descriptor_path(path: &Path) -> AdapterResult<PathBuf> {
    let meta = fs::symlink_metadata(path).map_err(|source| AdapterError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Err(AdapterError::Unavailable {
            id: path.display().to_string(),
            reason: "doctor path must not be a symlink".into(),
        });
    }
    if meta.is_dir() {
        Ok(path.join("plugin-source.json"))
    } else {
        Ok(path.to_path_buf())
    }
}

fn default_runner_for(u: &PluginUpstreamMeta) -> Option<String> {
    if let Some(r) = &u.runner {
        return Some(r.clone());
    }
    match u.provider {
        ProviderKind::Git => Some("git".into()),
        ProviderKind::Npm => Some("npx".into()),
        ProviderKind::Pypi => Some("uvx".into()),
        ProviderKind::Homebrew => Some("brew".into()),
        ProviderKind::Cargo => Some("cargo".into()),
        ProviderKind::Local | ProviderKind::ReleaseAsset | ProviderKind::RemoteHttp => None,
    }
}

fn collect_mcp_requirements(
    manifest: &Value,
    runners: &mut BTreeSet<String>,
    env_vars: &mut BTreeSet<String>,
) {
    let Some(targets) = manifest.get("targets").and_then(Value::as_object) else {
        return;
    };
    for target in targets.values() {
        let Some(servers) = target.get("mcp").and_then(Value::as_object) else {
            continue;
        };
        for server in servers.values() {
            if let Some(cmd) = server.get("command").and_then(Value::as_str)
                && KNOWN_LAUNCHERS.contains(&cmd)
            {
                runners.insert(cmd.to_string());
            }
            if let Some(headers) = server.get("headers").and_then(Value::as_object) {
                for v in headers.values().filter_map(Value::as_str) {
                    extract_template_vars(v, env_vars);
                }
            }
            if let Some(env_map) = server.get("env").and_then(Value::as_object) {
                for v in env_map.values().filter_map(Value::as_str) {
                    extract_template_vars(v, env_vars);
                }
            }
            if let Some(vars) = server.get("variables").and_then(Value::as_array) {
                for item in vars {
                    if let Some(name) = item.get("name").and_then(Value::as_str) {
                        let trimmed = name.trim();
                        if !trimmed.is_empty() && !IGNORED_TEMPLATE_VARS.contains(&trimmed) {
                            env_vars.insert(trimmed.to_string());
                        }
                    }
                }
            }
        }
    }
}

fn extract_template_vars(input: &str, out: &mut BTreeSet<String>) {
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = after[..end].trim();
        if !name.is_empty()
            && !IGNORED_TEMPLATE_VARS.contains(&name)
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            out.insert(name.to_string());
        }
        rest = &after[end + 1..];
    }
    rest = input;
    while let Some(start) = rest.find("{env:") {
        let after = &rest[start + 5..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = after[..end].trim();
        if !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            out.insert(name.to_string());
        }
        rest = &after[end + 1..];
    }
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    if binary.is_empty() || binary.contains('/') || binary.contains('\\') {
        return None;
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn is_git_hex_sha(s: &str) -> bool {
    (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn validate_git_ref_arg(s: &str) -> Result<(), String> {
    if s.is_empty()
        || s.starts_with('-')
        || s.bytes()
            .any(|b| b == 0 || b == b'\r' || b == b'\n' || b.is_ascii_whitespace())
    {
        return Err(format!("invalid git ref `{s}`"));
    }
    Ok(())
}

fn probe_upstream_latest(u: &PluginUpstreamMeta) -> Result<String, String> {
    match u.provider {
        ProviderKind::Git => {
            validate_open_git_url(&u.url).map_err(|e| e.to_string())?;
            let query_ref = match u.git_ref.as_deref() {
                None => "HEAD",
                Some(r) if is_git_hex_sha(r) => "HEAD",
                Some(r) => {
                    validate_git_ref_arg(r)?;
                    r
                }
            };
            let out = Command::new("git")
                .env("GIT_TERMINAL_PROMPT", "0")
                .stdin(std::process::Stdio::null())
                .args(["ls-remote", "--", &u.url, query_ref])
                .output()
                .map_err(|e| format!("failed to run git ls-remote: {e}"))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            stdout
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().next())
                .map(String::from)
                .ok_or_else(|| format!("no remote ref found for `{query_ref}`"))
        }
        ProviderKind::Npm => {
            validate_package_spec(&u.url).map_err(|e| e.to_string())?;
            let out = Command::new("npm")
                .stdin(std::process::Stdio::null())
                .args(["view", "--", &u.url, "version"])
                .output()
                .map_err(|e| format!("npm unavailable: {e}"))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        }
        _ => Err("automatic remote update probing not supported for this provider offline".into()),
    }
}

fn refs_match(pinned: &str, latest: &str) -> bool {
    pinned == latest
        || (pinned.len() >= 7 && latest.starts_with(pinned))
        || (latest.len() >= 7 && pinned.starts_with(latest))
}

fn validate_package_spec(spec: &str) -> AdapterResult<()> {
    let ok = !spec.starts_with('-')
        && spec.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'_' | b'.' | b'/' | b'@' | b'=' | b':' | b'+')
        });
    if ok {
        Ok(())
    } else {
        Err(AdapterError::Unavailable {
            id: spec.to_string(),
            reason: "invalid package identifier characters".into(),
        })
    }
}

fn validate_open_git_url(url: &str) -> AdapterResult<()> {
    if url.starts_with('-')
        || url
            .bytes()
            .any(|b| b == 0 || b == b'\r' || b == b'\n' || b.is_ascii_whitespace())
    {
        return Err(AdapterError::Unavailable {
            id: url.to_string(),
            reason: "git upstream URL contains disallowed characters".into(),
        });
    }
    if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ssh://"))
    {
        let authority = rest.split('/').next().unwrap_or("");
        if !authority.is_empty() {
            return Ok(());
        }
    } else if url.starts_with("git@") && url.len() > 4 {
        return Ok(());
    }
    Err(AdapterError::Unavailable {
        id: url.to_string(),
        reason: "git upstream must use https://, http://, ssh://, or git@ URL".into(),
    })
}

fn validate_https_no_creds(url: &str) -> AdapterResult<()> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(AdapterError::Unavailable {
            id: url.to_string(),
            reason: "remote URL must use https://".into(),
        });
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(AdapterError::Unavailable {
            id: url.to_string(),
            reason: "remote URL must have a hostname and no embedded credentials".into(),
        });
    }
    Ok(())
}

fn split_at_version(spec: &str) -> (String, Option<String>) {
    if let Some(stripped) = spec.strip_prefix('@') {
        if let Some(pos) = stripped.find('@') {
            return (
                spec[..pos + 1].to_string(),
                Some(stripped[pos + 1..].to_string()).filter(|s| !s.is_empty()),
            );
        }
        return (spec.to_string(), None);
    }
    if let Some((name, ver)) = spec.rsplit_once('@') {
        return (
            name.to_string(),
            Some(ver.to_string()).filter(|s| !s.is_empty()),
        );
    }
    (spec.to_string(), None)
}

fn split_pypi_version(spec: &str) -> (String, Option<String>) {
    if let Some((name, ver)) = spec.split_once("==") {
        return (
            name.to_string(),
            Some(ver.to_string()).filter(|s| !s.is_empty()),
        );
    }
    split_at_version(spec)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pa-inspector-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn inspects_open_providers_and_rejects_unsafe_inputs() {
        let npm = inspect_upstream_spec(ProviderKind::Npm, "@scope/server@1.2.3", None).unwrap();
        assert_eq!(npm.target, "@scope/server");
        assert_eq!(npm.version.as_deref(), Some("1.2.3"));
        assert_eq!(npm.runner.as_deref(), Some("npx"));
        assert_eq!(npm.risk_tier, RiskTier::Tier2Runtime);
        assert!(npm.recommended_mcp.is_some());

        let pypi = inspect_upstream_spec(ProviderKind::Pypi, "mcp-server==0.5.0", None).unwrap();
        assert_eq!(pypi.target, "mcp-server");
        assert_eq!(pypi.version.as_deref(), Some("0.5.0"));
        assert_eq!(pypi.runner.as_deref(), Some("uvx"));

        let brew =
            inspect_upstream_spec(ProviderKind::Homebrew, "homebrew/core/jq@1.7.1", None).unwrap();
        assert_eq!(brew.target, "homebrew/core/jq");
        assert_eq!(brew.runner.as_deref(), Some("brew"));
        assert_eq!(brew.recommended_mcp.unwrap()["command"], "jq");

        let cargo = inspect_upstream_spec(ProviderKind::Cargo, "ripgrep@14.1.1", None).unwrap();
        assert_eq!(cargo.target, "ripgrep");
        assert_eq!(cargo.runner.as_deref(), Some("cargo"));

        let http = inspect_upstream_spec(
            ProviderKind::RemoteHttp,
            "https://api.example.invalid/mcp",
            None,
        )
        .unwrap();
        assert_eq!(http.recommended_mcp.unwrap()["type"], "streamable-http");

        let git = inspect_upstream_spec(
            ProviderKind::Git,
            "https://github.com/example/plugin.git",
            None,
        )
        .unwrap();
        assert_eq!(git.risk_tier, RiskTier::Tier0Declarative);

        assert!(inspect_upstream_spec(ProviderKind::Npm, "bad;rm -rf /", None).is_err());
        assert!(
            inspect_upstream_spec(
                ProviderKind::RemoteHttp,
                "http://insecure.invalid/mcp",
                None
            )
            .is_err()
        );
        assert!(
            inspect_upstream_spec(
                ProviderKind::RemoteHttp,
                "https://user:pass@api.example.invalid/mcp",
                None
            )
            .is_err()
        );
        assert!(inspect_upstream_spec(ProviderKind::Npm, "pkg", Some("curl")).is_err());

        // Local inspection reuses sniff_plugin_dir for marketplace.json
        let dir = temp_dir("local");
        fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
        fs::write(
            dir.join(".claude-plugin/marketplace.json"),
            r#"{"name":"cat","plugins":[{"name":"p1"}]}"#,
        )
        .unwrap();
        let local =
            inspect_upstream_spec(ProviderKind::Local, dir.to_str().unwrap(), None).unwrap();
        assert_eq!(local.detected_format, Some(PluginFormat::ClaudeMarketplace));
        assert_eq!(local.catalog_plugins, vec!["p1"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_reports_runners_env_presence_without_secret_values_and_updates() {
        let dir = temp_dir("doctor");
        fs::write(
            dir.join("plugin-source.json"),
            r#"{
  "name": "combo",
  "version": "0.1.0",
  "description": "Doctor test",
  "upstreams": [
    {"id": "repo", "provider": "git", "url": "https://example.invalid/repo.git", "ref": "abc1234", "riskTier": 0},
    {"id": "pkg", "provider": "npm", "url": "@example/srv", "ref": "1.0.0", "runner": "npx", "riskTier": 2}
  ],
  "targets": {
    "antigravity": {
      "mcp": {
        "api": {
          "type": "streamable-http",
          "url": "https://api.example.invalid/mcp",
          "headers": {"Authorization": "Bearer ${API_TOKEN}"}
        },
        "local": {
          "type": "stdio",
          "command": "npx",
          "args": ["-y", "@example/srv"],
          "env": {"ROOT": "${PLUGIN_ROOT}", "SECRET_KEY": "${MY_SECRET}"}
        }
      }
    }
  }
}"#,
        )
        .unwrap();

        let report = run_plugin_doctor_with(
            &dir,
            true,
            |bin| (bin == "git").then(|| PathBuf::from("/usr/bin/git")),
            |name| name == "API_TOKEN",
            |u| match u.provider {
                ProviderKind::Git => Ok("abc1234deadbeef".into()),
                ProviderKind::Npm => Ok("1.1.0".into()),
                _ => Err("unused".into()),
            },
        )
        .unwrap();

        assert!(!report.ok);
        let serialized = serde_json::to_string(&report).unwrap();
        assert!(!serialized.contains("TOP_SECRET_VALUE"));

        let git_chk = report.runners.iter().find(|r| r.runner == "git").unwrap();
        assert!(git_chk.available);
        let npx_chk = report.runners.iter().find(|r| r.runner == "npx").unwrap();
        assert!(!npx_chk.available);

        // PLUGIN_ROOT is ignored; API_TOKEN is present; MY_SECRET is missing
        assert_eq!(report.env_vars.len(), 2);
        assert!(
            report
                .env_vars
                .iter()
                .any(|e| e.name == "API_TOKEN" && e.present)
        );
        assert!(
            report
                .env_vars
                .iter()
                .any(|e| e.name == "MY_SECRET" && !e.present)
        );

        let repo_up = report.updates.iter().find(|u| u.id == "repo").unwrap();
        assert_eq!(repo_up.status, "up-to-date");
        let pkg_up = report.updates.iter().find(|u| u.id == "pkg").unwrap();
        assert_eq!(pkg_up.status, "outdated");

        // Offline mode skips remote probes
        let offline = run_plugin_doctor_with(
            &dir,
            false,
            |_| Some(PathBuf::from("/usr/bin/x")),
            |_| true,
            |_| panic!("must not probe when check_updates=false"),
        )
        .unwrap();
        assert!(offline.ok);
        assert!(
            offline
                .updates
                .iter()
                .all(|u| u.status == "offline-skipped")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_upstream_rejects_option_injection_and_handles_symbolic_git_refs() {
        let bad_git = PluginUpstreamMeta {
            id: Some("bad-git".into()),
            provider: ProviderKind::Git,
            url: "--upload-pack=sh -c id".into(),
            git_ref: Some("main".into()),
            mode: None,
            runner: None,
            risk_tier: RiskTier::Tier0Declarative,
        };
        assert!(probe_upstream_latest(&bad_git).is_err());

        let bad_ref = PluginUpstreamMeta {
            id: Some("bad-ref".into()),
            provider: ProviderKind::Git,
            url: "https://example.invalid/repo.git".into(),
            git_ref: Some("--upload-pack=id".into()),
            mode: None,
            runner: None,
            risk_tier: RiskTier::Tier0Declarative,
        };
        assert!(probe_upstream_latest(&bad_ref).is_err());

        let bad_npm = PluginUpstreamMeta {
            id: Some("bad-npm".into()),
            provider: ProviderKind::Npm,
            url: "--registry=https://evil.invalid".into(),
            git_ref: None,
            mode: None,
            runner: Some("npx".into()),
            risk_tier: RiskTier::Tier2Runtime,
        };
        assert!(probe_upstream_latest(&bad_npm).is_err());

        // Symbolic Git branch ref reports "unpinned" (not false "outdated") and keeps ok=true
        let dir = temp_dir("doctor_symref");
        fs::write(
            dir.join("plugin-source.json"),
            r#"{
  "name": "symref-demo",
  "version": "0.1.0",
  "description": "Symbolic ref test",
  "upstreams": [
    {"id": "branch-src", "provider": "git", "url": "https://example.invalid/repo.git", "ref": "main", "riskTier": 0},
    {"id": "sha-src", "provider": "git", "url": "https://example.invalid/repo.git", "ref": "abc1234", "riskTier": 0}
  ],
  "targets": { "antigravity": {} }
}"#,
        )
        .unwrap();

        let report = run_plugin_doctor_with(
            &dir,
            true,
            |_| Some(PathBuf::from("/usr/bin/git")),
            |_| true,
            |_| Ok("abc1234deadbeef0000000000000000000000000".into()),
        )
        .unwrap();

        assert!(report.ok);
        let branch = report
            .updates
            .iter()
            .find(|u| u.id == "branch-src")
            .unwrap();
        assert_eq!(branch.status, "unpinned");
        assert!(
            branch
                .detail
                .as_deref()
                .is_some_and(|d| d.contains("symbolic"))
        );
        let sha = report.updates.iter().find(|u| u.id == "sha-src").unwrap();
        assert_eq!(sha.status, "up-to-date");

        let _ = fs::remove_dir_all(&dir);
    }
}
