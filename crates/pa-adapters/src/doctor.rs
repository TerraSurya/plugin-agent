//! Read-only plugin prerequisite and update doctor (Issue #102).

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const SUBPROCESS_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_SUBPROCESS_OUTPUT: u64 = 16 * 1024 * 1024;

pub(crate) fn run_command_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> Result<Output, String> {
    let mut out = tempfile::tempfile().map_err(|e| format!("tempfile failed: {e}"))?;
    let mut err = tempfile::tempfile().map_err(|e| format!("tempfile failed: {e}"))?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out.try_clone().map_err(|e| e.to_string())?)
        .stderr(err.try_clone().map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if out.metadata().map_err(|e| e.to_string())?.len() > MAX_SUBPROCESS_OUTPUT
            || err.metadata().map_err(|e| e.to_string())?.len() > MAX_SUBPROCESS_OUTPUT
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err("command exceeded output size limit".into());
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("command exceeded {}s timeout", timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let read_all = |f: &mut fs::File| -> Result<Vec<u8>, String> {
        use std::io::Seek;
        f.rewind().map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        f.take(MAX_SUBPROCESS_OUTPUT)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        Ok(buf)
    };
    Ok(Output {
        status,
        stdout: read_all(&mut out)?,
        stderr: read_all(&mut err)?,
    })
}

use pa_core::ProviderKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::git::is_commit_sha;
use crate::inspector::{validate_open_git_url, validate_package_spec};
use crate::manifest::ParsedPluginMeta;
use crate::source::{AdapterError, AdapterResult, PluginUpstreamMeta};

const KNOWN_LAUNCHERS: &[&str] = &[
    "npx", "uvx", "brew", "cargo", "go", "java", "pipx", "python3", "node",
];
const IGNORED_TEMPLATE_VARS: &[&str] = &["PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"];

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
            "{}:{}:{}:{}",
            u.id.as_deref().unwrap_or(""),
            u.provider as u8,
            u.url,
            u.git_ref.as_deref().unwrap_or("")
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
                            && !is_commit_sha(pinned)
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
        ProviderKind::Go => Some("go".into()),
        ProviderKind::Java => Some("java".into()),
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
            } else if let Some(cmd_arr) = server.get("command").and_then(Value::as_array)
                && let Some(first) = cmd_arr.first().and_then(Value::as_str)
                && KNOWN_LAUNCHERS.contains(&first)
            {
                runners.insert(first.to_string());
            }
            if let Some(headers) = server.get("headers").and_then(Value::as_object) {
                for v in headers.values().filter_map(Value::as_str) {
                    extract_template_vars(v, env_vars);
                }
            }
            for map_key in ["env", "environment"] {
                if let Some(env_map) = server.get(map_key).and_then(Value::as_object) {
                    for v in env_map.values().filter_map(Value::as_str) {
                        extract_template_vars(v, env_vars);
                    }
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

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub(crate) fn find_in_path_env(binary: &str, path_var: &std::ffi::OsStr) -> Option<PathBuf> {
    if binary.is_empty() || binary.contains('/') || binary.contains('\\') {
        return None;
    }
    for dir in env::split_paths(path_var) {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let pathext = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
            for ext in pathext.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                let with_ext = dir.join(format!("{binary}{ext}"));
                if is_executable_file(&with_ext) {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    find_in_path_env(binary, &path_var)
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

fn unpin_npm_package_name(spec: &str) -> &str {
    if let Some(rest) = spec.strip_prefix('@') {
        if let Some(idx) = rest.find('@') {
            &spec[..idx + 1]
        } else {
            spec
        }
    } else if let Some(idx) = spec.find('@') {
        &spec[..idx]
    } else {
        spec
    }
}

pub(crate) fn probe_upstream_latest(u: &PluginUpstreamMeta) -> Result<String, String> {
    match u.provider {
        ProviderKind::Git => {
            validate_open_git_url(&u.url).map_err(|e| e.to_string())?;
            let query_ref = match u.git_ref.as_deref() {
                None => "HEAD",
                Some(r) if is_commit_sha(r) => "HEAD",
                Some(r) => {
                    validate_git_ref_arg(r)?;
                    r
                }
            };
            let mut cmd = Command::new("git");
            cmd.env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_ALLOW_PROTOCOL", "http:https:ssh:git:file")
                .args(["ls-remote", "--", &u.url, query_ref]);
            let out = run_command_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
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
            let pkg = unpin_npm_package_name(&u.url);
            let mut cmd = Command::new("npm");
            cmd.args(["view", "--", pkg, "version"]);
            let out = run_command_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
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

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn find_in_path_checks_unix_executable_bit() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pa-doctor-path-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let non_exec = dir.join("my-tool");
        fs::write(&non_exec, "#!/bin/sh\n").unwrap();
        let mut perms = fs::metadata(&non_exec).unwrap().permissions();
        perms.set_mode(0o644);
        fs::set_permissions(&non_exec, perms).unwrap();
        assert_eq!(find_in_path_env("my-tool", dir.as_os_str()), None);

        let mut exec_perms = fs::metadata(&non_exec).unwrap().permissions();
        exec_perms.set_mode(0o755);
        fs::set_permissions(&non_exec, exec_perms).unwrap();
        assert_eq!(find_in_path_env("my-tool", dir.as_os_str()), Some(non_exec));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_deduplicates_upstreams_including_ref() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pa-doctor-ref-dedup-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("plugin-source.json");
        fs::write(
            &manifest,
            r#"{
  "name": "ref-dedup-demo",
  "upstreams": [
    {"id": "a", "provider": "git", "url": "https://example.invalid/repo.git", "ref": "aaaaaaa", "riskTier": 0},
    {"id": "b", "provider": "git", "url": "https://example.invalid/repo.git", "ref": "bbbbbbb", "riskTier": 0}
  ],
  "components": [
    {"id": "c1", "kind": "rule", "path": "r1.md", "upstream": {"provider": "git", "url": "https://example.invalid/shared.git", "ref": "1111111", "riskTier": 0}},
    {"id": "c2", "kind": "rule", "path": "r2.md", "upstream": {"provider": "git", "url": "https://example.invalid/shared.git", "ref": "2222222", "riskTier": 0}}
  ]
}"#,
        )
        .unwrap();

        let report = run_plugin_doctor_with(
            &manifest,
            true,
            |_| None,
            |_| false,
            |u| Ok(u.git_ref.clone().unwrap_or_default()),
        )
        .expect("doctor");
        assert_eq!(report.updates.len(), 4);
        let refs: Vec<&str> = report
            .updates
            .iter()
            .filter_map(|u| u.pinned_ref.as_deref())
            .collect();
        assert_eq!(refs, vec!["aaaaaaa", "bbbbbbb", "1111111", "2222222"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recognizes_opencode_v2_command_arrays_and_environment_maps_and_unpins_npm() {
        let manifest: Value = serde_json::json!({
            "targets": {
                "opencode": {
                    "mcp": {
                        "demo": {
                            "type": "local",
                            "command": ["npx", "-y", "demo-mcp"],
                            "environment": {
                                "API_KEY": "${DEMO_API_KEY}",
                                "TOKEN": "{env:DEMO_TOKEN}"
                            }
                        }
                    }
                }
            }
        });
        let mut runners = BTreeSet::new();
        let mut env_vars = BTreeSet::new();
        collect_mcp_requirements(&manifest, &mut runners, &mut env_vars);
        assert!(runners.contains("npx"));
        assert!(env_vars.contains("DEMO_API_KEY"));
        assert!(env_vars.contains("DEMO_TOKEN"));

        assert_eq!(unpin_npm_package_name("prettier@3.2.5"), "prettier");
        assert_eq!(unpin_npm_package_name("@scope/pkg@1.0.0"), "@scope/pkg");
        assert_eq!(unpin_npm_package_name("@scope/pkg"), "@scope/pkg");
        assert_eq!(unpin_npm_package_name("prettier"), "prettier");
    }
}
