use super::*;
use std::time::Duration;

fn marketplace(parent: &Path) -> Result<()> {
    let mut plugins = vec![];
    for child in fs::read_dir(parent)? {
        let child = child?;
        let path = child.path();
        if !child.file_type()?.is_dir() || !path.join(".plugin-build.json").is_file() {
            continue;
        }
        let manifest = read(&path.join("plugin.json"))?;
        let name = slug(text(&manifest["name"])?)?;
        if child.file_name() != name {
            return Err("unexpected marketplace directory name".into());
        }
        plugins.push(json!({"name":name,"source":{"source":"local","path":format!("./{name}")},"policy":{"installation":"AVAILABLE","authentication":"ON_INSTALL"}}));
    }
    plugins.sort_by(|x, y| x["name"].as_str().cmp(&y["name"].as_str()));
    let path = safe(&parent.join(".agents/plugins/marketplace.json"))?;
    if path.exists() && read(&path)?["name"] != "plugin-agent" {
        return Err("unmanaged marketplace".into());
    }
    write(
        &path,
        &json!({"name":"plugin-agent","interface":{"displayName":"Plugin Agent"},"plugins":plugins}),
    )
}
fn stage(dir: &Path, source: &Path, m: &Value, id: &str) -> Result<()> {
    let options = &m["targets"][id];
    let mut layers = vec![source.to_owned()];
    if let Some(variant) = options.get("variant")
        && variant != id
    {
        layers.push(safe(&source.join("variants").join(slug(text(variant)?)?))?);
    }
    layers.push(safe(&source.join("variants").join(id))?);
    for layer in &layers {
        skills::copy_tree(&layer.join("files"), dir, false)?;
    }
    for profile in SPECS.iter() {
        for key in ["manifest", "mcp", "skills_dir"] {
            let path = text(&profile["package"][key])?;
            if dir.join(path).exists() {
                return Err(format!("reserved generated path {path}").into());
            }
        }
    }
    for reserved in [".antigravity-plugin/plugin.json", ".plugin-build.json"] {
        if dir.join(reserved).exists() {
            return Err(format!("reserved file {reserved}").into());
        }
    }
    skills::render(&layers, dir, id, options)?;
    render::manifests(dir, m, id)?;
    Ok(())
}
pub fn build(
    root: &Path,
    reference: &str,
    id: &str,
    output: &Path,
    replace: bool,
) -> Result<PathBuf> {
    let root = safe(root)?;
    let (source, m) = contract::load(&root, reference)?;
    let name = slug(text(&m["name"])?)?;
    spec(id)?;
    if m["targets"].get(id).is_none() {
        return Err(format!("{name} has no {id} profile").into());
    }
    let parent = safe(&root.join(output).join(id))?;
    let dest = safe(&parent.join(name))?;
    if dest.starts_with(root.join("plugins"))
        || source.starts_with(&dest)
        || (dest.starts_with(&source) && !dest.starts_with(source.join("dist")))
    {
        return Err("output overlaps source".into());
    }
    fs::create_dir_all(&parent)?;
    let _lock = Lock::acquire(&parent)?;
    let marker = json!({"plugin":name,"target":id});
    let existing = dest.try_exists()?;
    if existing && (!replace || read(&dest.join(".plugin-build.json"))? != marker) {
        return Err("use --replace only for a matching generated package".into());
    }
    let staging = tempfile::tempdir_in(&parent)?;
    let package = staging.path().join("next");
    fs::create_dir(&package)?;
    stage(&package, &source, &m, id)?;
    write(&package.join(".plugin-build.json"), &marker)?;
    let old = staging.path().join("previous");
    safe(&dest)?;
    if existing {
        fs::rename(&dest, &old)?;
    }
    let publish: Result<()> = fs::rename(&package, &dest)
        .map_err(Into::into)
        .and_then(|()| {
            if id == "codex-local" {
                marketplace(&parent)?;
            }
            Ok(())
        });
    if let Err(err) = publish {
        // Keep the backup available even if an external writer prevents rollback.
        let rollback = || -> std::io::Result<()> {
            if !package.exists() {
                fs::rename(&dest, &package)?;
            }
            if existing {
                fs::rename(&old, &dest)?;
            }
            Ok(())
        };
        if let Err(e) = rollback() {
            return Err(format!(
                "{err}, rollback failed ({e}), staging retained at {}",
                staging.keep().display()
            )
            .into());
        }
        return Err(err);
    }
    Ok(dest)
}
pub fn build_all(root: &Path, output: &Path, replace: bool) -> Result<Value> {
    let mut outputs = vec![];
    for name in contract::sources(root)? {
        let (_, m) = contract::load(root, &name)?;
        for id in object(&m["targets"])?.keys() {
            let path = build(root, &name, id, output, replace)?;
            outputs.push(json!({"plugin":m["name"],"target":id,"path":path}));
        }
    }
    if outputs.is_empty() {
        return Err("no packages found".into());
    }
    Ok(json!({"ok":true,"packages":outputs}))
}
pub fn check(root: &Path, name: &str, id: &str, native: bool, timeout: Duration) -> Result<Value> {
    check_with_policy(root, name, id, native, false, timeout)
}

pub fn check_with_policy(
    root: &Path,
    name: &str,
    id: &str,
    native: bool,
    strict: bool,
    timeout: Duration,
) -> Result<Value> {
    check_package(root, name, id, native.then_some(root), strict, timeout)
}

/// Stage packages from the catalog and run registered validators in a trusted checkout.
/// Missing scripts fail verification. Never fall back to scripts in the source catalog.
pub fn verify_catalog(root: &Path, builders: &Path) -> Result<Value> {
    let builders = safe(builders)?;
    if !builders.is_dir() {
        return Err("expected a trusted builder checkout directory".into());
    }
    let standalone = root.join("plugin-source.json").is_file();
    let mut catalog = catalog(root)?;
    let mut passed = true;
    for item in catalog["plugins"].as_array_mut().expect("catalog array") {
        let name = text(&item["name"])?.to_owned();
        let source = if standalone && item.get("nativePath").is_none() {
            "."
        } else {
            &name
        };
        for (target, profile) in item["targets"].as_object_mut().expect("catalog targets") {
            let mut report = check_package(
                root,
                source,
                target,
                Some(&builders),
                false,
                Duration::from_secs(60),
            )?;
            report["plugin"] = json!(name);
            passed &= report["ok"] == true;
            profile["validation"] = report;
        }
    }
    catalog["ok"] = json!(passed);
    Ok(catalog)
}

fn check_package(
    root: &Path,
    name: &str,
    id: &str,
    builders: Option<&Path>,
    strict: bool,
    timeout: Duration,
) -> Result<Value> {
    let profile = spec(id)?;
    let temp = tempfile::tempdir()?;
    let native_app = profile["native_plugins"].get(name);
    let package = if let Some(entry) = native_app {
        safe(&root.join(native_path(profile, entry)?))?
    } else {
        build(root, name, id, temp.path(), false)?
    };
    let layout = &profile["package"];
    let manifest = read(&package.join(text(&layout["manifest"])?))?;
    let mut checks = vec![];
    if manifest["name"] != name
        && (native_app.is_some()
            || manifest["name"] != package.file_name().and_then(|s| s.to_str()).unwrap_or(""))
    {
        return Err("unexpected manifest name".into());
    }
    if layout["format"] == "agent-plugins" {
        for (file, key) in [("manifest", "$schema"), ("mcp", "mcp_schema")] {
            let path = package.join(text(&layout[file])?);
            if path.exists() && read(&path)?["$schema"] != profile["agent_plugins"][key] {
                return Err(format!("invalid {file} schema").into());
            }
        }
    }
    checks.push(json!({"tool":"builtin","ok":true}));
    if strict {
        use std::collections::BTreeSet;
        let (_, source) = contract::load(root, name)?;
        let license = contract::audit_policy(&source)?;
        let mut declared = BTreeSet::new();
        for component in array(&source["components"])? {
            if component["kind"] == "skill"
                && array(&component["platforms"])?
                    .iter()
                    .any(|value| value == id || value == &profile["target"]["id"])
            {
                declared.insert(text(&component["id"])?.to_owned());
            }
        }
        let folder = package.join(text(&layout["skills_dir"])?);
        let mut emitted = BTreeSet::new();
        if folder.try_exists()? {
            for entry in fs::read_dir(folder)? {
                let entry = entry?;
                if entry.path().join("SKILL.md").is_file() {
                    emitted.insert(
                        entry
                            .file_name()
                            .into_string()
                            .map_err(|_| "non-UTF8 skill")?,
                    );
                }
            }
        }
        if emitted != declared {
            return Err(format!(
                "declared and emitted skills differ for {id}: {:?}",
                declared.symmetric_difference(&emitted).collect::<Vec<_>>()
            )
            .into());
        }
        checks.push(json!({"tool":"strict","license":license,"skills":emitted.len(),"ok":true}));
    }
    if let Some(builders) = builders.filter(|_| profile.get("native_validator").is_some()) {
        checks.extend(audit::validate(builders, id, &package, true, timeout)?);
    }
    Ok(json!({"ok":checks.iter().all(|x|x["ok"]==true),"plugin":name,"target":id,"checks":checks}))
}
