use super::*;

#[derive(Debug, Default)]
pub struct Init {
    pub name: String,
    pub targets: Vec<String>,
    pub app: Option<String>,
    pub display: Option<String>,
    pub output: Option<PathBuf>,
    pub license: Option<String>,
    pub upstream: Option<Value>,
    pub upstreams: Vec<Value>,
    pub risk: Option<u8>,
    pub lang: Option<String>,
}
pub fn title(name: &str, app: Option<&str>, display: Option<&str>) -> Result<String> {
    slug(name)?;
    let default = name
        .split('-')
        .map(|s| format!("{}{}", s[..1].to_uppercase(), &s[1..]))
        .collect::<Vec<_>>()
        .join(" ");
    let label = display.unwrap_or(&default).trim();
    let (app, label) = if let Some(full) = label.strip_prefix("PA - ") {
        let (family, title) = full
            .split_once(" - ")
            .ok_or("expected PA - App Name - Plugin Name")?;
        if app.is_some_and(|a| a.trim() != family.trim()) {
            return Err("app name mismatch".into());
        }
        (family.trim(), title.trim())
    } else {
        (app.unwrap_or("Plugin Agent").trim(), label)
    };
    if app.contains(" - ")
        || [app, label]
            .iter()
            .any(|s| s.is_empty() || s.chars().any(char::is_control))
    {
        return Err("invalid display name".into());
    }
    Ok(format!("PA - {app} - {label}"))
}
pub fn init(root: &Path, args: Init) -> Result<Value> {
    let id = slug(&args.name)?;
    if args.output.is_none() && matches!(id, "zotero-cite" | "orchestra-platform") {
        return Err("reserved native name".into());
    }
    let title = title(id, args.app.as_deref(), args.display.as_deref())?;
    let parent = safe(&root.join(args.output.as_deref().unwrap_or(Path::new("plugins"))))?;
    let dest = safe(&parent.join(id))?;
    let description = format!("Starter skill for {id}.");
    let mut profiles = json!({});
    for target in &args.targets {
        spec(target)?;
        profiles[target] = json!({"capabilities":["skills"]});
    }
    let skill = format!("skills/{id}/SKILL.md");
    let mut m = json!({
        "name": id, "displayName": title, "version": "0.1.0", "description": description,
        "supported_platforms": args.targets, "targets": profiles,
        "components": [{"id": id, "kind": "skill", "path": skill, "platforms": args.targets}]
    });
    if let Some(license) = args.license {
        m["license"] = json!(license.trim());
    }
    if let Some(up) = args.upstream {
        m["upstream"] = up;
    }
    if !args.upstreams.is_empty() {
        m["upstreams"] = json!(args.upstreams);
    }
    if let Some(risk) = args.risk {
        m["components"][0]["riskTier"] = json!(risk);
    }
    if let Some(lang) = args.lang {
        if !matches!(
            lang.as_str(),
            "sh" | "python" | "typescript" | "rust" | "go" | "java"
        ) {
            return Err("unsupported language".into());
        }
        m["lang"] = json!(lang);
    }
    fs::create_dir_all(&parent)?;
    let _lock = Lock::acquire(&parent)?;
    if fs::symlink_metadata(&dest).is_ok() {
        return Err("source already exists".into());
    }
    let temp = tempfile::tempdir_in(&parent)?;
    let content = format!(
        "---\nname: {id}\ndescription: {description}\n---\n\n# {title}\n\nDescribe when to use this skill, its steps, and how to verify the result.\n"
    );
    atomic_write_bytes(&temp.path().join(skill), content.as_bytes())?;
    contract::validate(temp.path(), &m)?;
    write(&temp.path().join("plugin-source.json"), &m)?;
    fs::rename(temp.path(), &dest)?;
    Ok(json!({"ok":true,"plugin":id,"source":dest,"path":dest,"targets":args.targets}))
}
pub fn add_target(
    root: &Path,
    reference: &str,
    target: &str,
    capabilities: &[String],
    variant: Option<&str>,
) -> Result<Value> {
    spec(target)?;
    let path = descriptor(root, reference)?;
    let _lock = Lock::acquire(path.parent().ok_or("missing source")?)?;
    let (source, mut m) = contract::load(root, reference)?;
    if m["targets"].get(target).is_some() {
        return Err("duplicate target".into());
    }
    let mut profile = json!({"capabilities":capabilities});
    if capabilities.is_empty() {
        profile["capabilities"] = json!(["skills"])
    }
    if let Some(variant) = variant {
        profile["variant"] = json!(slug(variant)?);
    }
    m["targets"][target] = profile;
    fn append(values: &mut Value, target: &str) {
        if let Some(list) = values.as_array_mut()
            && !list.iter().any(|x| x == target)
        {
            list.push(json!(target));
        }
    }
    if let Some(s) = m.get_mut("supported_platforms") {
        append(s, target);
    }
    if let Some(cs) = m.get_mut("components").and_then(Value::as_array_mut) {
        for c in cs {
            append(&mut c["platforms"], target);
        }
    }
    contract::validate(&source, &m)?;
    write(&path, &m)?;
    Ok(
        json!({"ok":true,"plugin":m["name"],"target":target,"descriptor":path,"targets":object(&m["targets"])?.keys().collect::<Vec<_>>()}),
    )
}
