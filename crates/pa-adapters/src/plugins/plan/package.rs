//! Resolve only inspectable, relative packages in registered marketplaces.
//! Never fetch sources or execute code from a package during review.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{Antigravity, ClaudeCode, Codex, PlatformTarget, checked};
use pa_core::{sha256_hex, validate_relative_path};
use serde_json::Value;

fn manifest(root: &Path, relative: &str) -> Result<Value, String> {
    let file = validate_relative_path(root, relative).map_err(|_| "invalid manifest location")?;
    if !file.is_file() {
        return Err(format!("missing {relative}"));
    }
    let mut bytes = Vec::new();
    fs::File::open(file)
        .and_then(|f| f.take(1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|_| "unreadable manifest")?;
    if bytes.len() > 1024 * 1024 {
        return Err("manifest exceeds 1 MiB".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| format!("invalid {relative}"))
}

fn named<'a>(rows: &'a [Value], name: &str) -> Result<&'a Value, String> {
    let mut matches = rows.iter().filter(|m| m["name"] == name);
    let row = matches
        .next()
        .ok_or("no matching marketplace registration or package")?;
    if matches.next().is_some() {
        return Err("duplicate marketplace registration or package".into());
    }
    Ok(row)
}

pub(super) fn registered(
    host: PlatformTarget,
    markets: &[Value],
    name: &str,
    id: &str,
) -> Result<PathBuf, String> {
    let market = named(markets, name)?;
    let (key, index) = match host {
        Codex => ("root", ".agents/plugins/marketplace.json"),
        ClaudeCode => ("installLocation", ".claude-plugin/marketplace.json"),
        _ => return Err("unsupported marketplace".into()),
    };
    let root = Path::new(
        market[key]
            .as_str()
            .ok_or("marketplace is unavailable locally")?,
    );
    if !root.is_absolute() {
        return Err("marketplace root must be absolute".into());
    }
    let root = checked(root)?;
    let catalog = manifest(&root, index)?;
    if catalog["name"] != name {
        return Err("marketplace identity mismatch".into());
    }
    let item = named(
        catalog["plugins"]
            .as_array()
            .ok_or("missing marketplace plugins")?,
        id,
    )?;
    let source = &item["source"];
    let relative = if host == Codex {
        if source["source"] != "local"
            || !matches!(
                item["policy"]["installation"].as_str(),
                None | Some("AVAILABLE")
            )
        {
            return Err("unsupported source or installation policy".into());
        }
        source["path"].as_str()
    } else {
        source.as_str()
    }
    .ok_or("only local marketplace packages can be inspected")?;
    let dir = validate_relative_path(&root, relative)
        .map_err(|_| "package escapes the marketplace or uses symlinks")?;
    checked(&dir)
}

pub(super) struct Info {
    pub version: String,
    pub revision: String,
    pub permissions: Vec<String>,
}

// A skipped link, special file or subdirectory would give a misleading revision.
// Bound the walk and hash relative filenames as well as their contents.
fn fingerprint(root: &Path, claude_cache: bool) -> Result<String, String> {
    let mut queue = vec![root.to_path_buf()];
    let mut hashes = std::collections::BTreeMap::new();
    let mut remaining = 64 * 1024 * 1024u64;
    let mut count = 0;
    while let Some(dir) = queue.pop() {
        for item in fs::read_dir(dir).map_err(|_| "cannot inspect package")? {
            count += 1;
            if count > 4096 {
                return Err("too many package entries".into());
            }
            let item = item.map_err(|_| "unreadable package entry")?;
            let kind = item.file_type().map_err(|_| "unreadable package entry")?;
            let path = item.path();
            if kind.is_dir() {
                queue.push(path);
                continue;
            }
            if !kind.is_file() {
                return Err("package contains a symlink or special file".into());
            }
            let mut contents = Vec::new();
            fs::File::open(&path)
                .and_then(|f| f.take(remaining + 1).read_to_end(&mut contents))
                .map_err(|_| "unreadable package file")?;
            remaining = remaining
                .checked_sub(contents.len() as u64)
                .ok_or("package exceeds 64 MiB")?;
            let key = path
                .strip_prefix(root)
                .map_err(|_| "unexpected package path")?
                .to_str()
                .ok_or("invalid filename")?;
            #[cfg(unix)]
            let executable = {
                use std::os::unix::fs::PermissionsExt;
                item.metadata()
                    .map_err(|_| "unreadable permissions")?
                    .permissions()
                    .mode()
                    & 0o111
                    != 0
            };
            #[cfg(not(unix))]
            let executable = false;
            // Claude marks old cache entries after an update or uninstall.
            // Only ignore its non-executable root timestamp in a native cache.
            if claude_cache
                && key == ".orphaned_at"
                && !executable
                && contents.len() == 13
                && contents.iter().all(u8::is_ascii_digit)
            {
                continue;
            }
            hashes.insert(key.to_owned(), (sha256_hex(&contents), executable));
        }
    }
    let bytes = serde_json::to_vec(&hashes).map_err(|_| "cannot fingerprint package")?;
    Ok(format!("sha256:{}", sha256_hex(&bytes)))
}

pub(super) fn cache_revision(host: PlatformTarget, root: &Path) -> Result<String, String> {
    fingerprint(root, host == ClaudeCode)
}

pub(super) fn inspect(host: PlatformTarget, root: &Path, id: &str) -> Result<Info, String> {
    let file = if host == ClaudeCode {
        ".claude-plugin/plugin.json"
    } else {
        "plugin.json"
    };
    let meta = manifest(root, file)?;
    if meta["name"] != id {
        return Err("plugin ID does not match package".into());
    }
    let version = meta["version"]
        .as_str()
        .filter(|s| super::super::label(s))
        .ok_or("missing or invalid plugin version")?;
    if root
        .join(".plugin-build.json")
        .try_exists()
        .map_err(|_| "unreadable build metadata")?
    {
        let build = manifest(root, ".plugin-build.json")?;
        let target = if host == Codex {
            "codex-local"
        } else {
            host.as_str()
        };
        if build["target"] != target || build["plugin"] != id {
            return Err("package built for another plugin or platform".into());
        }
    } else if host == Antigravity
        && meta["$schema"]
            .as_str()
            .is_some_and(|s| s.contains("agent-plugins.org"))
    {
        return Err("expected an Antigravity package".into());
    }
    let revision = fingerprint(root, false)?;
    let mut permissions =
        vec!["Review plugin code and access before enabling. Host permissions may vary.".into()];
    for (key, paths, notice) in [
        (
            "mcpServers",
            &["mcp.json", "mcp_config.json", ".mcp.json"][..],
            "MCP servers may run commands or use network services.",
        ),
        (
            "hooks",
            &["hooks", "hooks.json"][..],
            "Hooks may run automatically on host events.",
        ),
        (
            "skills",
            &["skills", "commands", "agents"][..],
            "Skills, commands or agents can supply instructions to the host.",
        ),
        (
            "scripts",
            &["scripts", "bin"][..],
            "Package contains local scripts or binaries.",
        ),
    ] {
        if meta.get(key).is_some() || paths.iter().any(|p| root.join(p).exists()) {
            permissions.push(notice.into());
        }
    }
    Ok(Info {
        version: version.into(),
        revision,
        permissions,
    })
}
