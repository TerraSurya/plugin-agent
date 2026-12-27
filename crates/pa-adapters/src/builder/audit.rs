//! Only explicitly trusted native workspaces may run Python validators and tests.
use super::*;
use std::{
    io::{Read, Seek},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn run(root: &Path, cmd: &mut Command, timeout: Duration) -> Result<Value> {
    const MAX_STREAM_BYTES: u64 = 16 * 1024 * 1024;
    // Files avoid pipe backpressure when the validator runs a verbose test suite.
    let mut out = tempfile::tempfile()?;
    let mut err = tempfile::tempfile()?;
    let mut child = cmd
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if out.metadata()?.len() > MAX_STREAM_BYTES || err.metadata()?.len() > MAX_STREAM_BYTES {
            let _ = child.kill();
            child.wait()?;
            return Err("native check exceeded output size limit".into());
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            child.wait()?;
            return Err(format!("native check exceeded {}s timeout", timeout.as_secs()).into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    fn capture(file: &mut fs::File) -> Result<String> {
        file.rewind()?;
        let mut bytes = vec![];
        file.take(1_048_576).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    let stdout = capture(&mut out)?;
    let stderr = capture(&mut err)?;
    let report: Value = serde_json::from_str(&stdout).unwrap_or(json!(stdout));
    Ok(
        json!({"ok":status.success()&&report["ok"]!=false,"exitCode":status.code(),"report":report,"stderr":stderr}),
    )
}
fn script(root: &Path, id: &str) -> Result<PathBuf> {
    Ok(validate_relative_path(
        root,
        text(&spec(id)?["native_validator"])?,
    )?)
}
pub(super) fn validate(
    root: &Path,
    id: &str,
    path: &Path,
    strict: bool,
    timeout: Duration,
) -> Result<Vec<Value>> {
    let mut cmd = Command::new("python3");
    cmd.arg("-B").arg(script(root, id)?).arg(path).arg("--json");
    if strict {
        cmd.arg("--strict");
    }
    if matches!(id, "codex-local" | "chatgpt-web") {
        cmd.args(["--surface", if id == "chatgpt-web" { "all" } else { id }]);
    }
    if id == "antigravity" {
        cmd.arg("--no-cli");
    }
    let mut reports = vec![run(root, &mut cmd, timeout)?];
    if id == "antigravity"
        && std::env::var_os("PATH").is_some_and(|p| {
            std::env::split_paths(&p).any(|dir| dir.is_absolute() && dir.join("agy").is_file())
        })
    {
        let mut agy = Command::new("agy");
        agy.args(["plugin", "validate"]).arg(path).arg("--json");
        if strict {
            agy.arg("--strict");
        }
        reports.push(run(root, &mut agy, timeout)?);
    }
    Ok(reports)
}
pub fn native_specs() -> impl Iterator<Item = &'static Value> {
    SPECS
        .iter()
        .filter(|p| p["target"].is_object() && p["native_validator"].is_string())
}
fn workspace(root: &Path, profile: &Value) -> Result<PathBuf> {
    let path = profile
        .get("native_workspace")
        .unwrap_or(&profile["target"]["id"]);
    Ok(validate_relative_path(root, text(path)?)?)
}

pub fn list(root: &Path) -> Result<Value> {
    let mut builders = vec![];
    let catalog = catalog(root)?;
    for p in native_specs() {
        let platform = text(&p["target"]["id"])?;
        let base = root.join(text(&p["native_validator"])?);
        let parent = base
            .ancestors()
            .nth(2)
            .ok_or("invalid validator location")?;
        let (dir, knowledge) = if platform == "opencode" {
            (
                parent
                    .with_file_name("plugins")
                    .join("opencode-plugin-builder"),
                parent.join("knowledge"),
            )
        } else {
            (parent.to_owned(), parent.to_owned())
        };
        let entries = |path: &Path, ext: &str| -> Result<Vec<String>> {
            safe(path)?;
            let mut files = vec![];
            if path.is_dir() {
                for f in fs::read_dir(path)? {
                    let f = f?;
                    if (ext.is_empty() && f.file_type()?.is_dir())
                        || (!ext.is_empty() && f.path().extension().is_some_and(|x| x == ext))
                    {
                        files.push(f.file_name().to_string_lossy().into_owned());
                    }
                }
            }
            files.sort();
            Ok(files)
        };
        let workspace = workspace(root, p)?;
        let apps = entries(&workspace, "")?
            .into_iter()
            .filter(|s| {
                !s.starts_with('.')
                    && s != "tests"
                    && [
                        "plugin.json",
                        ".antigravity-plugin/plugin.json",
                        ".claude-plugin/plugin.json",
                        ".agents/plugins/marketplace.json",
                        ".cursor-plugin/plugin.json",
                        "opencode.json",
                        "package.json",
                    ]
                    .iter()
                    .any(|file| workspace.join(s).join(file).is_file())
            })
            .collect::<Vec<_>>();
        let mut canonical = vec![];
        for plugin in array(&catalog["plugins"])? {
            let ids = object(&plugin["targets"])?
                .keys()
                .filter(|id| spec(id).is_ok_and(|s| s["native_validator"] == p["native_validator"]))
                .collect::<Vec<_>>();
            if !ids.is_empty() && plugin.get("nativePath").is_none() {
                canonical.push(json!({"name":plugin["name"],"targets":ids}));
            }
        }
        builders.push(json!({"platform":platform,"workspace":workspace,"builderDir":dir,"builderExists":dir.is_dir(),
    "templates":entries(&knowledge.join("templates"),"")?,"referencesCount":entries(&knowledge.join("references"),"md")?.len(),
    "schemasCount":entries(&knowledge.join("schemas"),"json")?.len(),"defaultOutputPattern":workspace.join("<plugin-name>"),
    "appPluginsInWorkspace":apps,"canonicalAppPlugins":canonical}));
    }
    Ok(json!({"builders":builders}))
}
pub fn audit(
    root: &Path,
    platform: &str,
    strict: bool,
    tests: bool,
    timeout: Duration,
) -> Result<Value> {
    let root = &safe(root)?;
    let meta = validate(
        root,
        "antigravity",
        &safe(&root.join(".agents/plugins/meta-builder"))?,
        strict,
        timeout,
    )?;
    let passed = |checks: &[Value]| checks.iter().all(|r| r["ok"] == true);
    let mut ok = passed(&meta);
    let mut results = json!({});
    for p in native_specs() {
        let ws = text(&p["target"]["id"])?;
        if platform != "all" && platform != ws {
            continue;
        }
        let id = text(&p["id"])?;
        let validator = script(root, id)?;
        let workspace = workspace(root, p)?;
        let target = if ws == "opencode" {
            workspace.clone()
        } else {
            validator
                .ancestors()
                .nth(2)
                .ok_or("invalid validator location")?
                .to_owned()
        };
        let checks = validate(root, id, &target, strict, timeout)?;
        let suite = if tests {
            let path = validate_relative_path(&workspace, "tests")?;
            run(
                root,
                Command::new("python3")
                    .args(["-B", "-m", "unittest", "discover", "-s"])
                    .arg(path)
                    .arg("-v"),
                timeout.saturating_mul(2),
            )?
        } else {
            Value::Null
        };
        let tests_ok = !tests || suite["ok"] == true;
        let success = passed(&checks) && tests_ok;
        ok &= success;
        results[ws] = json!({"platform":ws,"ok":success,"validatorOk":passed(&checks),"validatorReport":checks,"testsOk":tests_ok,"tests":suite});
    }
    if object(&results)?.is_empty() {
        return Err("unknown platform".into());
    }
    Ok(json!({"ok":ok,"metaBuilder":{"ok":passed(&meta),"checks":meta},"platforms":results}))
}
pub fn scaffold(
    root: &Path,
    id: &str,
    name: &str,
    template: &str,
    display: &str,
    output: Option<&Path>,
) -> Result<Value> {
    if display.starts_with('-') || display.chars().any(char::is_control) {
        return Err("invalid display name".into());
    }
    let script = safe(&script(root, id)?.with_file_name("scaffold_plugin.py"))?;
    let mut cmd = Command::new("python3");
    cmd.arg("-B").arg(script).args([
        "--json",
        "--template",
        slug(template)?,
        "--name",
        slug(name)?,
    ]);
    if id != "opencode" {
        cmd.args(["--display-name", display]);
    }
    if let Some(dir) = output {
        cmd.arg("--target-dir").arg(safe(&root.join(dir))?);
    }
    let result = run(root, &mut cmd, Duration::from_secs(60))?;
    if result["ok"] == true && result["report"].is_object() {
        Ok(result["report"].clone())
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffold_rejects_flag_like_or_control_display_name() {
        let dir = tempfile::tempdir().unwrap();
        assert!(scaffold(dir.path(), "codex-local", "demo", "t", "--force", None).is_err());
        assert!(scaffold(dir.path(), "codex-local", "demo", "t", "ok\nline", None).is_err());
    }
}
