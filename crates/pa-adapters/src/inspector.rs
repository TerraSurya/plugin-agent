//! Read-only upstream inspector (Issue #102).
//!
//! Covers open Git catalogs and standard package registries (`git`, `local`, `npm`,
//! `pypi`, `homebrew`, `cargo`, `go`, `java`, `release-asset`, `remote-http`). Never stores or emits
//! environment variable values, and never mutates local plugin or project files.

use std::fs;
use std::path::Path;

use pa_core::{ProviderKind, RiskTier};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::manifest::ParsedPluginMeta;
use crate::sniffer::{PluginFormat, sniff_plugin_dir};
use crate::source::{AdapterError, AdapterResult};

pub use crate::doctor::{
    DoctorReport, EnvVarCheck, RunnerCheck, UpstreamUpdateStatus, run_plugin_doctor,
    run_plugin_doctor_with,
};

pub(crate) const ALLOWED_RUNNERS: &[&str] = &["npx", "uvx", "brew", "cargo", "go", "java", "pipx"];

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
        ProviderKind::Go | ProviderKind::Java => {
            registry::inspect(provider, trimmed, override_runner, registry::fetch)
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

pub(crate) fn validate_package_spec(spec: &str) -> AdapterResult<()> {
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

pub(crate) fn validate_open_git_url(url: &str) -> AdapterResult<()> {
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

pub(crate) fn validate_https_no_creds(url: &str) -> AdapterResult<()> {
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
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::doctor::probe_upstream_latest;
    use crate::source::PluginUpstreamMeta;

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
        assert!(
            report
                .runners
                .iter()
                .find(|r| r.runner == "git")
                .unwrap()
                .available
        );
        assert!(
            !report
                .runners
                .iter()
                .find(|r| r.runner == "npx")
                .unwrap()
                .available
        );
        assert_eq!(report.env_vars.len(), 2);
        assert_eq!(
            report
                .updates
                .iter()
                .find(|u| u.id == "repo")
                .unwrap()
                .status,
            "up-to-date"
        );
        assert_eq!(
            report
                .updates
                .iter()
                .find(|u| u.id == "pkg")
                .unwrap()
                .status,
            "outdated"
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
        assert_eq!(
            report
                .updates
                .iter()
                .find(|u| u.id == "branch-src")
                .unwrap()
                .status,
            "unpinned"
        );
        assert_eq!(
            report
                .updates
                .iter()
                .find(|u| u.id == "sha-src")
                .unwrap()
                .status,
            "up-to-date"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
mod registry;
