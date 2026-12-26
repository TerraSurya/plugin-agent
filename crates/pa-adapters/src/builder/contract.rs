use super::*;
use crate::parse_risk_tier;
use pa_core::RiskTier;
use std::collections::BTreeSet;

fn platforms(v: &Value) -> Result<()> {
    let mut seen = BTreeSet::new();
    for p in array(v)? {
        let id = text(p)?;
        if !seen.insert(id)
            || !SPECS
                .iter()
                .any(|s| s["id"] == id || s["target"]["id"] == id)
        {
            return Err(format!("unknown or duplicate platform {id}").into());
        }
    }
    if seen.is_empty() {
        return Err("empty platform list".into());
    }
    Ok(())
}
fn upstream(u: &Value) -> Result<()> {
    if object(u)?.keys().any(|k| {
        !matches!(
            k.as_str(),
            "id" | "url" | "provider" | "ref" | "runner" | "mode" | "riskTier"
        )
    }) {
        return Err("unknown upstream field".into());
    }
    if let Some(id) = u.get("id") {
        slug(text(id)?)?;
    }
    if let Some(r) = u.get("ref") {
        text(r)?;
    }
    if let Some(mode) = u.get("mode")
        && !matches!(
            text(mode)?,
            "vendored" | "local-fetch-only" | "pinned-ref" | "detached" | "remote-mcp" | "package"
        )
    {
        return Err("invalid upstream mode".into());
    }
    Ok(())
}
pub(super) fn validate(source: &Path, m: &Value) -> Result<()> {
    let name = slug(text(&m["name"])?)?;
    text(&m["version"])?;
    text(&m["description"])?;
    let targets = object(&m["targets"])?;
    if targets.is_empty() {
        return Err("no target profiles".into());
    }
    for (id, p) in targets {
        spec(id)?;
        object(p)?;
        if let Some(variant) = p.get("variant") {
            slug(text(variant)?)?;
        }
    }
    // Share provider, tier, dependency and upstream reference checks with discovery.
    crate::ParsedPluginMeta::parse_json(&m.to_string(), name)?;
    if let Some(v) = m.get("license") {
        text(v)?;
    }
    if let Some(u) = m.get("upstream") {
        upstream(u)?;
    }
    if let Some(us) = m.get("upstreams") {
        if array(us)?.is_empty() {
            return Err("empty upstreams".into());
        }
        for u in array(us)? {
            upstream(u)?;
        }
    }
    platforms(&m["supported_platforms"])?;
    for target in targets.keys() {
        let alias = &spec(target)?["target"]["id"];
        if !array(&m["supported_platforms"])?
            .iter()
            .any(|id| id == target || id == alias)
        {
            return Err(format!("missing supported platform {target}").into());
        }
    }
    let mut seen = BTreeSet::new();
    for c in array(&m["components"])? {
        if object(c)?.keys().any(|k| {
            !matches!(
                k.as_str(),
                "id" | "kind"
                    | "path"
                    | "platforms"
                    | "description"
                    | "riskTier"
                    | "dependsOn"
                    | "upstream"
            )
        }) {
            return Err("unknown component field".into());
        }
        let id = slug(text(&c["id"])?)?;
        if !seen.insert((id, text(&c["kind"])?)) {
            return Err(format!("duplicate component {id}").into());
        }
        if let Some(desc) = c.get("description") {
            text(desc)?;
        }
        if let Some(deps) = c.get("dependsOn") {
            for d in array(deps)? {
                slug(text(d)?)?;
            }
        }
        if c["upstream"].is_object() {
            upstream(&c["upstream"])?;
        }
        platforms(&c["platforms"])?;
        let path = validate_relative_path(source, text(&c["path"])?)?;
        if !path.exists() {
            return Err(format!("missing component {id}").into());
        }
    }
    if seen.is_empty() {
        return Err("no components".into());
    }
    Ok(())
}
pub(super) fn load(root: &Path, reference: &str) -> Result<(PathBuf, Value)> {
    let path = descriptor(root, reference)?;
    let source = path.parent().ok_or("missing source")?.to_owned();
    let m = read(&path)?;
    if source.parent() == Some(root.join("plugins").as_path())
        && source.file_name().and_then(|n| n.to_str()) != m["name"].as_str()
    {
        return Err("plugin name must match source directory".into());
    }
    validate(&source, &m)?;
    Ok((source, m))
}
pub(super) fn sources(root: &Path) -> Result<Vec<String>> {
    let mut items = vec![];
    if root.join("plugin-source.json").is_file() {
        return Ok(vec![".".into()]);
    }
    let plugins = safe(&root.join("plugins"))?;
    if plugins.exists() {
        for entry in fs::read_dir(plugins)? {
            let entry = entry?;
            if entry.path().join("plugin-source.json").is_file() {
                items.push(
                    slug(entry.file_name().to_str().ok_or("non-UTF8 plugin name")?)?.to_owned(),
                );
            }
        }
    }
    items.sort();
    Ok(items)
}
pub fn validate_contract(root: &Path, id: Option<&str>) -> Result<Value> {
    let ids = match id {
        Some(s) => vec![s.to_owned()],
        None => sources(root)?,
    };
    if ids.is_empty() {
        return Err("no plugin sources found".into());
    }
    let mut reports = vec![];
    for id in ids {
        let (dir, m) = load(root, &id)?;
        reports.push(json!({"plugin":m["name"],"source":dir,"targets":object(&m["targets"])?.keys().collect::<Vec<_>>() }));
    }
    Ok(json!({"ok":true,"plugins":reports}))
}
pub fn catalog(root: &Path) -> Result<Value> {
    let mut plugins = Vec::new();
    for id in sources(root)? {
        let (_, m) = load(root, &id)?;
        let mut profiles = json!({});
        for (target, opt) in object(&m["targets"])? {
            let package = &spec(target)?["package"];
            let installation = if target == "chatgpt-web"
                && opt["mcp"].as_object().is_some_and(|v| !v.is_empty())
            {
                json!("Connect the remote MCP in ChatGPT and follow the package README.")
            } else {
                package["installation"].clone()
            };
            profiles[target] = json!({"platform":package["label"],"installation":installation,"capabilities":opt.get("capabilities").cloned().unwrap_or(json!([])),"prerequisites":opt.get("prerequisites").cloned().unwrap_or(json!([]))});
        }
        plugins.push(json!({"name":m["name"],"displayName":m["displayName"],"description":m["description"],"version":m["version"],"targets":profiles}));
    }
    for (profile, name, entry) in native_plugins() {
        let dir = native_path(profile, entry)?;
        let package = &profile["package"];
        let path = safe(&root.join(&dir).join(text(&package["manifest"])?))?;
        if !path.try_exists()? {
            continue;
        }
        let m = read(&path)?;
        if m["name"] != name || plugins.iter().any(|plugin| plugin["name"] == name) {
            return Err(format!("unexpected or duplicate native plugin identity: {name}").into());
        }
        let location = dir.trim_end_matches("/plugin");
        let id = text(&profile["id"])?;
        plugins.push(json!({
            "name":name,"displayName":m["displayName"],"description":m["description"],
            "version":m["version"],"nativePath":dir,"targets":{(id):{
                "platform":package["label"],"capabilities":entry["capabilities"],
                "installation":format!("Follow the native setup instructions under {location}.")
            }}
        }));
    }
    plugins.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    let mut platforms = vec![];
    for p in SPECS.iter() {
        let label = &p["package"]["label"];
        if !platforms.contains(&label) {
            platforms.push(label);
        }
    }
    Ok(json!({"plugins":plugins,"platforms":platforms}))
}

pub(crate) fn audit_policy(manifest: &Value) -> Result<&str> {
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
