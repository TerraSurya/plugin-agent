use super::*;
use pa_core::{frontmatter::split_frontmatter, markdown::FenceTracker};
use regex::Regex;
use std::collections::BTreeSet;
const CONTROL: [&str; 3] = ["SKILL.md", "append.md", "frontmatter.json"];

fn ignored(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | "dist"
            | "__pycache__"
            | ".venv"
            | ".git"
            | ".env"
            | "config.env"
            | "credentials.json"
            | "token.json"
    ) || (name.starts_with(".env.") && name != ".env.example")
        || [".pyc", ".local.json", ".local.toml", ".key", ".pem"]
            .iter()
            .any(|s| name.ends_with(s))
}
pub(super) fn copy_tree(source: &Path, dest: &Path, skill: bool) -> Result<()> {
    if source.is_symlink() {
        return Err("symlink in package source".into());
    }
    if !source.is_dir() {
        return Ok(());
    }
    for child in fs::read_dir(source)? {
        let child = child?;
        let filename = child.file_name();
        let name = filename.to_str().ok_or("invalid filename")?;
        if ignored(name) || skill && CONTROL.contains(&name) {
            continue;
        }
        let path = child.path();
        let out = dest.join(name);
        let kind = child.file_type()?;
        if kind.is_dir() {
            fs::create_dir_all(&out)?;
            copy_tree(&path, &out, false)?;
        } else if kind.is_file() {
            fs::create_dir_all(dest)?;
            fs::copy(path, out)?;
        } else {
            return Err(format!("unsafe file in source: {}", path.display()).into());
        }
    }
    Ok(())
}
fn field_allowed(key: &str, claude: bool) -> bool {
    matches!(
        key,
        "name" | "description" | "license" | "compatibility" | "metadata"
    ) || claude
        && matches!(
            key,
            "disable-model-invocation"
                | "user-invocable"
                | "allowed-tools"
                | "argument-hint"
                | "context"
                | "agent"
        )
}
fn overlay(dir: &Path, id: &str, claude: bool, content: &mut String) -> Result<()> {
    for file in CONTROL {
        safe(&dir.join(file))?;
    }
    let skill = dir.join("SKILL.md");
    if skill.is_file() {
        *content = fs::read_to_string(skill)?.replace("\r\n", "\n");
    }
    let parts = split_frontmatter(content)?;
    let mut fields: Vec<(String, String)> = vec![];
    for line in parts.frontmatter_lines {
        if line.starts_with(char::is_whitespace) || line.is_empty() {
            if let Some((_, value)) = fields.last_mut() {
                value.push('\n');
                value.push_str(line);
            }
        } else if let Some((k, v)) = line.split_once(':') {
            if !field_allowed(k, claude) || fields.iter().any(|(f, _)| f == k) {
                return Err(format!("unsupported or duplicate field {k} in {id}").into());
            }
            fields.push((k.into(), v.trim().into()));
        } else if !line.starts_with('#') {
            return Err("invalid skill frontmatter".into());
        }
    }
    let field = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.trim().trim_matches(['\'', '"']))
            .unwrap_or("")
    };
    if field("name") != id
        || field("description").is_empty()
        || parts.body_lines.iter().all(|l| l.trim().is_empty())
    {
        return Err(format!("invalid name, description or body in {id}").into());
    }
    let overrides = dir.join("frontmatter.json");
    if overrides.exists() {
        for (key, v) in object(&read(&overrides)?)? {
            if key == "name"
                || !field_allowed(key, claude)
                || key == "description" && text(v).is_err()
            {
                return Err(format!("invalid skill override {key}").into());
            }
            if let Some((_, old)) = fields.iter_mut().find(|(k, _)| k == key) {
                *old = v.to_string()
            } else {
                fields.push((key.clone(), v.to_string()))
            }
        }
        let header = fields
            .iter()
            .map(|(k, v)| format!("{k}: {}", v.trim_end()))
            .collect::<Vec<_>>()
            .join("\n");
        let end = if content.ends_with('\n') { "\n" } else { "" };
        *content = format!("---\n{header}\n---\n{}{end}", parts.body_lines.join("\n"));
    }
    let append = dir.join("append.md");
    if append.exists() {
        *content = format!(
            "{}\n\n{}\n",
            content.trim_end(),
            fs::read_to_string(append)?.trim()
        );
    }
    Ok(())
}
pub(super) fn render(layers: &[PathBuf], dir: &Path, id: &str, options: &Value) -> Result<()> {
    let mut ids = BTreeSet::new();
    for layer in layers {
        let folder = safe(&layer.join("skills"))?;
        if !folder.exists() {
            continue;
        }
        for item in fs::read_dir(folder)? {
            let entry = item?;
            if entry.file_type()?.is_symlink() {
                return Err("symlink in skills".into());
            }
            if entry.file_type()?.is_dir() {
                ids.insert(
                    slug(entry.file_name().to_str().ok_or("invalid skill name")?)?.to_owned(),
                );
            }
        }
    }
    if let Some(excluded) = options.get("excludeSkills") {
        for exclude in array(excluded)? {
            if !ids.remove(text(exclude)?) {
                return Err("unknown excluded skill".into());
            }
        }
    }
    let mut paths = vec![];
    for skill in ids {
        let out = dir
            .join(text(&spec(id)?["package"]["skills_dir"])?)
            .join(&skill);
        let mut content = String::new();
        for (index, layer) in layers.iter().enumerate() {
            let source = layer.join("skills").join(&skill);
            if !source.is_dir() {
                continue;
            }
            overlay(
                &source,
                &skill,
                index > 0 && id == "claude-code",
                &mut content,
            )?;
            copy_tree(&source, &out, true)?;
        }
        let path = out.join("SKILL.md");
        atomic_write_bytes(&path, content.as_bytes())?;
        paths.push((out, content));
    }
    let links = Regex::new(r"\]\(([^\s()]+)\)")?;
    for (out, body) in paths {
        let mut tracker = FenceTracker::new();
        for line in body.lines().filter(|line| !tracker.step(line)) {
            for caps in links.captures_iter(line) {
                let raw = caps[1].split(['#', '?']).next().unwrap_or("");
                if raw.is_empty() || raw.starts_with("//") || raw.contains(':') {
                    continue;
                }
                let rel = percent_encoding::percent_decode_str(raw).decode_utf8()?;
                let path = out.join(rel.as_ref());
                if !path.canonicalize().is_ok_and(|p| p.starts_with(dir)) {
                    return Err(format!("missing or external skill reference {raw}").into());
                }
            }
        }
    }
    Ok(())
}
