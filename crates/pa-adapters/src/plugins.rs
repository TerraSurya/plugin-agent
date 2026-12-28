//! Native plugin discovery and installation. Project injection and package catalogs
//! are independent of what a host reports as installed.

pub mod plan;

use std::io::{Read, Seek};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use pa_core::PlatformTarget;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Support {
    Supported,
    /// The host advertises this command. Plugin Agent cannot apply it yet.
    NativeOnly,
    Unsupported,
}

#[derive(Debug, Serialize)]
pub struct Capabilities {
    pub target: &'static str,
    pub executable: Option<&'static str>,
    pub inventory: Support,
    pub available: Support,
    pub install: Support,
    pub enable: Support,
    pub disable: Support,
    pub update: Support,
    pub remove: Support,
    pub rollback: Support,
}

/// Static adapter support, independent of PATH or a user's profile.
pub fn capabilities(target: PlatformTarget) -> Capabilities {
    use PlatformTarget::{Antigravity, ClaudeCode, Codex, OpenCode};
    use Support::{NativeOnly, Supported, Unsupported};
    let executable = match target {
        Codex => Some("codex"),
        Antigravity => Some("agy"),
        ClaudeCode => Some("claude"),
        OpenCode => Some("opencode"),
        _ => None,
    }
    .filter(|_| cfg!(target_os = "linux"));
    let native = if executable.is_some() {
        Supported
    } else {
        Unsupported
    };
    let is_opencode = target == OpenCode;
    let toggle = if target == Codex || is_opencode {
        Unsupported
    } else {
        native
    };
    let install = if is_opencode && executable.is_some() {
        NativeOnly
    } else {
        native
    };
    let update = if target == ClaudeCode {
        native
    } else if is_opencode && executable.is_some() {
        NativeOnly
    } else {
        Unsupported
    };
    let remove = if is_opencode && executable.is_some() {
        NativeOnly
    } else {
        native
    };
    let rollback = if is_opencode { Unsupported } else { native };
    Capabilities {
        target: target.as_str(),
        executable,
        inventory: native,
        available: if target == Antigravity || is_opencode || executable.is_none() {
            Unsupported
        } else {
            Supported
        },
        install,
        enable: toggle,
        disable: toggle,
        update,
        remove,
        rollback,
    }
}

#[derive(Debug, Serialize)]
pub struct Inventory {
    pub target: &'static str,
    pub installed: Vec<Registration>,
    /// None means the user did not request marketplace discovery.
    pub available: Option<Vec<Offer>>,
}

#[derive(Debug, Serialize)]
pub struct Offer {
    #[serde(skip)]
    pub(super) installable: bool,
    pub id: String,
    pub source: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Registration {
    #[serde(flatten)]
    pub plugin: Offer,
    pub scope: Option<String>,
    pub enabled: Option<bool>,
    pub project_enabled: Option<bool>,
    pub managed: bool,
    pub duplicate: bool,
    #[serde(skip)]
    location: Option<std::path::PathBuf>,
}

// Only extract display metadata. Hosts may include full MCP environments,
// repository URLs, user paths and machine-specific settings alongside it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    #[serde(alias = "pluginId")]
    id: Option<String>,
    name: Option<String>,
    marketplace_name: Option<String>,
    source: Option<serde_json::Value>,
    version: Option<String>,
    scope: Option<String>,
    enabled: Option<bool>,
    project_enabled: Option<bool>,
    installed: Option<bool>,
    install_policy: Option<String>,
    path: Option<std::path::PathBuf>,
    read_from_folder: Option<std::path::PathBuf>,
}

#[derive(Deserialize)]
struct Listings {
    installed: Vec<Row>,
    available: Option<Vec<Row>>,
}

const INVALID: &str = "invalid native plugin list";

fn label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+@".contains(&b))
}

impl Row {
    fn offer(&self, host: PlatformTarget, installed: bool) -> Result<Offer, &'static str> {
        let agy = host == PlatformTarget::Antigravity;
        let id = if agy { &self.name } else { &self.id };
        let id = id.as_deref().filter(|s| label(s)).ok_or(INVALID)?;
        if self.installed.is_some_and(|v| v != installed) {
            return Err(INVALID);
        }
        let source = if agy {
            self.source.as_ref().and_then(|s| s.as_str())
        } else {
            self.marketplace_name
                .as_deref()
                .or_else(|| id.rsplit_once('@').map(|(_, m)| m))
        };
        Ok(Offer {
            installable: matches!(self.install_policy.as_deref(), None | Some("AVAILABLE")),
            id: id.to_owned(),
            source: source.filter(|s| label(s)).map(str::to_owned),
            version: self.version.clone().filter(|s| label(s)),
        })
    }
}

fn opencode_config_root() -> Option<std::path::PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(std::path::PathBuf::from(xdg).join("opencode"));
    }
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config/opencode"))
}

// Only display package identifiers. Config entries may also be private paths,
// URLs or tuples with arbitrary options, none of which belong in the inventory.
fn opencode_offer(raw: &str) -> Result<Option<Offer>, &'static str> {
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let (source, spec) = match raw.split_once(':') {
        Some((prefix @ ("github" | "git" | "npm"), spec)) => (prefix, spec),
        Some(_) => return Ok(None),
        None => ("npm", raw),
    };
    let (name, version) = match spec.rsplit_once('@') {
        Some((name, version)) if !name.is_empty() => (name, Some(version)),
        _ => (spec, None),
    };
    let component = |s: &str| label(s) && !s.starts_with('.') && !s.contains('@');
    let valid_name = match name.split_once('/') {
        Some((owner, package)) if source == "npm" => {
            owner.strip_prefix('@').is_some_and(component) && component(package)
        }
        Some((owner, package)) => component(owner) && component(package),
        None => component(name),
    };
    if !valid_name || version.is_some_and(|v| v.contains(['/', '\\', ':', '@'])) {
        return Ok(None);
    }
    if raw.len() > 256
        || raw.contains("..")
        || version.is_some_and(|v| {
            v.is_empty()
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-+^~*<>=| ".contains(&b))
        })
    {
        return Err(INVALID);
    }
    Ok(Some(Offer {
        installable: false,
        id: raw.to_owned(),
        source: Some(source.to_owned()),
        version: version.map(str::to_owned),
    }))
}

fn parse_opencode(
    input: &[u8],
    user_config_root: Option<&std::path::Path>,
) -> Result<Inventory, &'static str> {
    let docs: Vec<serde_json::Value> = serde_json::from_slice(input).map_err(|_| INVALID)?;
    let mut installed: Vec<Registration> = Vec::new();
    let mut seen = std::collections::BTreeMap::new();
    for doc in docs {
        if doc
            .get("type")
            .and_then(serde_json::Value::as_str)
            .ok_or(INVALID)?
            != "document"
        {
            continue;
        }
        let info = doc
            .get("info")
            .and_then(serde_json::Value::as_object)
            .ok_or(INVALID)?;
        let Some(entries) = info.get("plugins").or_else(|| info.get("plugin")) else {
            continue;
        };
        let entries = entries.as_array().ok_or(INVALID)?;
        let scope = doc
            .get("path")
            .and_then(serde_json::Value::as_str)
            .map(|p| {
                let path = std::path::Path::new(p);
                if user_config_root.is_some_and(|root| path.starts_with(root)) {
                    "user"
                } else {
                    "project"
                }
            })
            .unwrap_or("unknown");
        for item in entries {
            let raw = match item {
                serde_json::Value::String(s) => Some(s.as_str()),
                serde_json::Value::Array(arr) => arr.first().and_then(serde_json::Value::as_str),
                _ => return Err(INVALID),
            }
            .ok_or(INVALID)?;
            let Some(plugin) = opencode_offer(raw)? else {
                continue;
            };
            let duplicate = seen.insert(plugin.id.clone(), installed.len());
            if let Some(index) = duplicate {
                installed[index].duplicate = true;
            }
            installed.push(Registration {
                plugin,
                scope: Some(scope.to_owned()),
                enabled: None,
                project_enabled: None,
                managed: false,
                duplicate: duplicate.is_some(),
                location: None,
            });
        }
    }
    Ok(Inventory {
        target: PlatformTarget::OpenCode.as_str(),
        installed,
        available: None,
    })
}

fn parse(
    host: PlatformTarget,
    input: &[u8],
    include_available: bool,
) -> Result<Inventory, &'static str> {
    if host == PlatformTarget::OpenCode {
        if include_available {
            return Err(INVALID);
        }
        return parse_opencode(input, opencode_config_root().as_deref());
    }
    let rows = if host == PlatformTarget::Antigravity
        || (host == PlatformTarget::ClaudeCode && !include_available)
    {
        Listings {
            installed: serde_json::from_slice(input).map_err(|_| INVALID)?,
            available: None,
        }
    } else {
        serde_json::from_slice(input).map_err(|_| INVALID)?
    };

    let mut installed: Vec<Registration> = Vec::new();
    let mut seen = std::collections::BTreeMap::new();
    for row in rows.installed {
        let plugin = row.offer(host, true)?;
        let duplicate = seen.insert(plugin.id.clone(), installed.len());
        if let Some(index) = duplicate {
            installed[index].duplicate = true;
        }
        if row.scope.as_ref().is_some_and(|scope| !label(scope)) {
            return Err(INVALID);
        }
        installed.push(Registration {
            plugin,
            scope: row.scope,
            enabled: row.enabled,
            project_enabled: row.project_enabled,
            managed: false,
            duplicate: duplicate.is_some(),
            location: match host {
                PlatformTarget::Codex => row
                    .source
                    .as_ref()
                    .and_then(|s| s["path"].as_str())
                    .map(Into::into),
                PlatformTarget::ClaudeCode => row.read_from_folder,
                _ => row.path,
            },
        });
    }
    let available = if include_available {
        let offers = rows.available.ok_or(INVALID)?;
        Some(
            offers
                .iter()
                .map(|r| r.offer(host, false))
                .collect::<Result<_, _>>()?,
        )
    } else {
        None
    };
    Ok(Inventory {
        target: host.as_str(),
        installed,
        available,
    })
}

/// Run only the selected host's list command, with no interactive input.
/// Never forward native stderr or parse errors containing raw output.
pub fn discover(target: PlatformTarget, available: bool) -> Result<Inventory, String> {
    let caps = capabilities(target);
    let program = caps.executable.ok_or_else(|| {
        format!("native plugin inventory unsupported for {target} on this system")
    })?;
    if available && caps.available != Support::Supported {
        return Err(format!("marketplace listing unsupported for {target}"));
    }
    let mut command = Command::new(program);
    if target == PlatformTarget::OpenCode {
        command.args(["debug", "config", "--standalone"]);
    } else {
        command.args(["plugin", "list", "--json"]);
        if available {
            command.arg("--available");
        }
    }
    let data = capture(&mut command, Duration::from_secs(30)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("{program} not found. Check the host installation and PATH")
        } else {
            let operation = if target == PlatformTarget::OpenCode {
                "debug config --standalone"
            } else {
                "plugin list"
            };
            format!("{program} {operation}: {error}")
        }
    })?;
    let mut inventory = parse(target, &data, available).map_err(|e| format!("{program}: {e}"))?;
    plan::mark_managed(target, &mut inventory);
    Ok(inventory)
}

fn capture(command: &mut Command, limit: Duration) -> std::io::Result<Vec<u8>> {
    // Anonymous output avoids pipe backpressure while waiting with a deadline.
    let mut out = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(out.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    const MAX: u64 = 8 * 1024 * 1024;
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(std::io::Error::other(status.to_string()));
            }
            break;
        }
        if start.elapsed() >= limit || out.metadata()?.len() > MAX {
            let _ = child.kill();
            child.wait()?;
            return Err(std::io::Error::other(
                "inventory exceeded the time or size limit",
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    out.rewind()?;
    let mut data = Vec::new();
    out.take(MAX + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX {
        return Err(std::io::Error::other("inventory exceeds 8 MiB"));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PlatformTarget::{Antigravity, ClaudeCode, Codex, Cursor, OpenCode};

    #[test]
    fn codex_separates_offers_and_discards_private_metadata() {
        let text = br#"{
          "installed":[{"pluginId":"sample@team","installed":true,"enabled":false,
            "source":{"path":"/private"},"mcpServers":{"secret":"private"}}],
          "available":[{"pluginId":"other@team","installed":false,"version":"1.0.0"}]
        }"#;
        let data = parse(Codex, text, true).unwrap();
        assert_eq!(data.installed.len(), 1);
        let entry = &data.installed[0];
        assert_eq!(entry.enabled, Some(false));
        assert_eq!(entry.plugin.source.as_deref(), Some("team"));
        assert_eq!(entry.scope, None);
        assert!(!entry.managed);
        assert_eq!(data.available.as_ref().unwrap()[0].id, "other@team");
        assert!(!serde_json::to_string(&data).unwrap().contains("private"));
        assert!(parse(Codex, text, false).unwrap().available.is_none());
    }

    #[test]
    fn claude_keeps_distinct_scopes_and_current_project_state() {
        let rows = br#"[
            {"id":"demo@team","scope":"user","enabled":true,"projectEnabled":false},
            {"id":"demo@team","scope":"project","enabled":true,"projectEnabled":false},
            {"id":"demo@other","scope":"user","enabled":true}
        ]"#;
        let entries = parse(ClaudeCode, rows, false).unwrap().installed;
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].scope.as_deref(), Some("user"));
        assert_eq!(entries[1].scope.as_deref(), Some("project"));
        assert_eq!(entries[1].project_enabled, Some(false));
        assert!(entries[0].duplicate && entries[1].duplicate && !entries[2].duplicate);
        let listings =
            br#"{"installed":[],"available":[{"pluginId":"demo@team","source":"./private"}]}"#;
        let offers = parse(ClaudeCode, listings, true)
            .unwrap()
            .available
            .unwrap();
        assert_eq!(offers[0].source.as_deref(), Some("team"));
        assert_eq!(offers[0].version, None);
    }

    #[test]
    fn antigravity_uses_native_names_without_guessing_scope_or_enablement() {
        let rows =
            br#"[{"name":"example","version":"0.3.0","source":"antigravity","path":"/private"}]"#;
        let entries = parse(Antigravity, rows, false).unwrap().installed;
        assert_eq!(entries[0].plugin.id, "example");
        assert_eq!(entries[0].plugin.source.as_deref(), Some("antigravity"));
        assert_eq!(entries[0].enabled, None);
        assert_eq!(entries[0].scope, None);
    }

    #[test]
    fn rejects_partial_inventories_and_malformed_host_output() {
        for invalid in [
            "private",
            "{}",
            r#"{"installed":[{}]}"#,
            r#"{"installed":[{"pluginId":"ok"},{"pluginId":"\u001b[31m"}]}"#,
            r#"{"installed":[{"pluginId":"plugin","installed":false}]}"#,
            r#"{"installed":[],"available":[{"pluginId":"plugin","installed":true}]}"#,
        ] {
            assert_eq!(parse(Codex, invalid.as_bytes(), true).unwrap_err(), INVALID);
        }
        assert!(parse(Codex, br#"{"installed":[]}"#, true).is_err());
        assert!(parse(ClaudeCode, b"{}", false).is_err());
        assert!(parse(Antigravity, br#"[{"name":"a","enabled":1}]"#, false).is_err());
    }

    #[test]
    fn opencode_reads_config_documents_and_discards_private_paths() {
        let user_root = std::path::Path::new("/tmp/oc-user/opencode");
        let docs = br#"[
          {"type":"document","path":"/tmp/oc-user/opencode/opencode.json","info":{"plugins":["@scope/demo@1.2.3","file:///home/alice/secret/plugin.js"]}},
          {"type":"document","path":"/tmp/repo/opencode.json","info":{"plugin":["@scope/demo@1.2.3","github:org/tool"]}},
          {"type":"directory","path":"/tmp/oc-user/opencode"}
        ]"#;
        let data = parse_opencode(docs, Some(user_root)).unwrap();
        assert_eq!(data.target, "opencode");
        assert_eq!(data.installed.len(), 3);
        assert_eq!(data.installed[0].plugin.id, "@scope/demo@1.2.3");
        assert_eq!(data.installed[0].plugin.source.as_deref(), Some("npm"));
        assert_eq!(data.installed[0].plugin.version.as_deref(), Some("1.2.3"));
        assert_eq!(data.installed[0].scope.as_deref(), Some("user"));
        assert!(data.installed[0].duplicate);
        assert_eq!(data.installed[1].scope.as_deref(), Some("project"));
        assert!(data.installed[1].duplicate);
        assert_eq!(data.installed[2].plugin.id, "github:org/tool");
        assert_eq!(data.installed[2].plugin.source.as_deref(), Some("github"));
        assert_eq!(data.installed[2].plugin.version, None);
        assert!(!data.installed[2].duplicate);
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("alice"));
        assert!(!json.contains("/tmp/"));
        assert_eq!(parse_opencode(b"{}", Some(user_root)).unwrap_err(), INVALID);
        assert!(opencode_offer("../escape").unwrap().is_none());
    }

    #[test]
    fn opencode_mixed_declarations_keep_packages_and_hide_local_references() {
        let docs = br#"[{"type":"document","info":{"plugins":[
            "./private/a.js", "file:./private/b", "/private/c", "local/private/d.js",
            "https://private@example.test/path", "git+ssh://private@example.test/pkg",
            ["@scope/demo@^1.2.3", {"token":"private"}], "demo@~2", "github:org/tool"
        ]}}]"#;
        let data = parse_opencode(docs, None).unwrap();
        assert_eq!(data.installed.len(), 3);
        assert_eq!(data.installed[0].plugin.id, "@scope/demo@^1.2.3");
        assert_eq!(data.installed[0].plugin.version.as_deref(), Some("^1.2.3"));
        assert_eq!(data.installed[1].plugin.version.as_deref(), Some("~2"));
        assert_eq!(data.installed[2].plugin.source.as_deref(), Some("github"));
        assert!(!serde_json::to_string(&data).unwrap().contains("private"));
    }

    #[test]
    fn opencode_invalid_config_must_not_look_like_an_empty_profile() {
        for input in [
            r#"[null]"#,
            r#"[{}]"#,
            r#"[{"type":"document"}]"#,
            r#"[{"type":"document","info":{"plugins":"demo"}}]"#,
            r#"[{"type":"document","info":{"plugin":{}}}]"#,
            r#"[{"type":"document","info":{"plugins":[[]]}}]"#,
        ] {
            assert_eq!(parse_opencode(input.as_bytes(), None).unwrap_err(), INVALID);
        }
    }

    #[test]
    fn unsupported_operations_never_fall_back_to_another_host() {
        assert_eq!(capabilities(Cursor).inventory, Support::Unsupported);
        assert!(discover(Cursor, false).unwrap_err().contains("unsupported"));
        if cfg!(target_os = "linux") {
            let oc = capabilities(OpenCode);
            assert_eq!(oc.inventory, Support::Supported);
            assert_eq!(oc.available, Support::Unsupported);
            assert_eq!(oc.install, Support::NativeOnly);
            assert_eq!(oc.update, Support::NativeOnly);
            assert_eq!(oc.remove, Support::NativeOnly);
            assert_eq!(oc.enable, Support::Unsupported);
            assert_eq!(oc.disable, Support::Unsupported);
            assert_eq!(oc.rollback, Support::Unsupported);
            assert!(
                discover(OpenCode, true)
                    .unwrap_err()
                    .contains("unsupported")
            );
        } else {
            assert_eq!(capabilities(OpenCode).inventory, Support::Unsupported);
            assert!(
                discover(OpenCode, false)
                    .unwrap_err()
                    .contains("unsupported")
            );
        }
        assert!(
            discover(Antigravity, true)
                .unwrap_err()
                .contains("unsupported")
        );
        for row in PlatformTarget::ALL.map(capabilities) {
            assert_eq!(row.enable, row.disable);
            if row.target == OpenCode.as_str() {
                assert_eq!(row.remove, row.install);
                assert_eq!(row.rollback, Support::Unsupported);
            } else {
                assert_eq!(row.remove, row.install);
                assert_eq!(row.rollback, row.install);
            }
            if row.target == Codex.as_str() || row.target == OpenCode.as_str() {
                assert_eq!(row.enable, Support::Unsupported);
            }
            if row.target != ClaudeCode.as_str() && row.target != OpenCode.as_str() {
                assert_eq!(row.update, Support::Unsupported);
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_failures_and_timeouts_do_not_expose_output() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo private; echo private >&2; exit 9"]);
        let err = capture(&mut command, Duration::from_secs(5)).unwrap_err();
        assert!(!err.to_string().contains("private"));
        let err = capture(Command::new("sleep").arg("10"), Duration::ZERO).unwrap_err();
        assert!(err.to_string().contains("time"));
    }
}
