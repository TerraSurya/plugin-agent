//! Embedded language profiles. Projects select a profile, never a review command.
use crate::builder::Result;
use pa_core::{atomic_write_bytes, validate_relative_path};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const REVIEW_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_REVIEW_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;

fn run_review_command(cmd: &mut Command, program: &str, timeout: Duration) -> Result<bool> {
    let out = tempfile::tempfile()?;
    let err = tempfile::tempfile()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()
        .map_err(|e| format!("{program} unavailable: {e}"))?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if out.metadata()?.len() > MAX_REVIEW_OUTPUT_BYTES
            || err.metadata()?.len() > MAX_REVIEW_OUTPUT_BYTES
        {
            let _ = child.kill();
            child.wait()?;
            return Err(format!("{program} exceeded output size limit").into());
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            child.wait()?;
            return Err(format!("{program} exceeded {}s timeout", timeout.as_secs()).into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    Ok(status.success())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    entry: String,
    packaging: String,
    build: Vec<String>,
    test: Vec<String>,
    run: Vec<String>,
    modes: Vec<String>,
    risk_tier: BTreeMap<String, u8>,
}

macro_rules! template {
    ($file:literal) => {
        include_str!(concat!("../../../spec/languages/templates/", $file))
    };
}

fn profile(name: &str) -> Result<(Profile, &'static str)> {
    macro_rules! language {
        ($name:literal,$entry:literal) => {
            (
                include_str!(concat!("../../../spec/languages/", $name, ".toml")),
                template!($entry),
            )
        };
    }
    let (spec, source) = match name {
        "sh" => language!("sh", "main.sh"),
        "python" => language!("python", "main.py"),
        "typescript" => language!("typescript", "main.mts"),
        "rust" => language!("rust", "main.rs"),
        "go" => language!("go", "main.go"),
        "java" => language!("java", "Starter.java"),
        _ => return Err("unsupported language".into()),
    };
    Ok((toml::from_str(spec)?, source))
}

pub(crate) fn scaffold(
    root: &Path,
    manifest: &mut Value,
    default: Option<String>,
    overrides: [Option<String>; 3],
) -> Result<()> {
    if let Some(lang) = &default {
        manifest["lang"] = json!(lang);
    }
    let mut seen = BTreeSet::new();
    let platforms = manifest["supported_platforms"].clone();
    for (kind, lang) in ["cli", "hook", "mcp-server"].into_iter().zip(overrides) {
        let Some(name) = lang.or_else(|| default.clone()) else {
            continue;
        };
        let (p, source) = profile(&name)?;
        let dir = format!("files/starters/{name}");
        let path = format!("{dir}/{}", p.entry);
        let plugin = manifest["name"].as_str().ok_or("missing plugin name")?;
        let mut id = format!("{plugin}-{kind}");
        if id.len() > 64 {
            id = format!(
                "starter-{}-{kind}",
                &pa_core::sha256_hex(plugin.as_bytes())[..16]
            );
        }
        manifest["components"]
            .as_array_mut()
            .ok_or("missing components")?
            .push(json!({
                "id":id,"kind":kind,"path":path,"platforms":platforms,"riskTier":p.risk_tier[kind]
            }));
        if !seen.insert(name.clone()) {
            continue;
        }
        let write = |file: &str, content: &str| {
            atomic_write_bytes(&root.join(&dir).join(file), content.as_bytes())
        };
        write(&p.entry, source)?;
        match name.as_str() {
            "java" | "sh" => write("protocol.jq", template!("protocol.jq"))?,
            "rust" => write("Cargo.toml", template!("Cargo.toml"))?,
            "typescript" => write("check.cjs", template!("check.cjs"))?,
            _ => {}
        }
        let note = match name.as_str() {
            "java" => {
                "Use JDK 17+ and jq. Prefer persistent MCP over stdio or loopback HTTP. Avoid JVM cold starts on PreToolUse and PostToolUse."
            }
            "sh" => "Requires a POSIX shell and jq.",
            "typescript" => "Requires Node 22.18+.",
            _ => "",
        };
        let note = if note.is_empty() {
            String::new()
        } else {
            format!("{note}\n\n")
        };
        let mut commands = vec![p.build.join(" ")];
        if p.test != p.build {
            commands.push(p.test.join(" "));
        }
        write(
            "README.md",
            &format!(
                "# {name} starter\n\n{note}Build in a disposable copy before packaging ({}). Run from that directory.\n\n```sh\n{}\n{}\n```\n\nHook input is one JSON object. Output is a JSON decision. MCP uses newline-delimited JSON-RPC on stdio.\n",
                p.packaging,
                commands.join("\n"),
                p.modes
                    .iter()
                    .map(|mode| format!("{} {mode}", p.run.join(" ")))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        )?;
    }
    Ok(())
}

pub(crate) fn review(source: &Path, manifest: &Value) -> Result<BTreeSet<String>> {
    let mut checked = BTreeSet::new();
    for c in manifest["components"]
        .as_array()
        .ok_or("missing components")?
    {
        let Some(path) = c["path"]
            .as_str()
            .and_then(|s| s.strip_prefix("files/starters/"))
        else {
            continue;
        };
        let (name, file) = path.split_once('/').ok_or("invalid starter path")?;
        let (p, _) = profile(name)?;
        if file != p.entry {
            return Err("unexpected starter entry".into());
        }
        if !checked.insert(name.to_owned()) {
            continue;
        }
        let scratch = tempfile::tempdir()?;
        let copy = |f: &str| -> Result<()> {
            let path = validate_relative_path(source, &format!("files/starters/{name}/{f}"))?;
            fs::copy(path, scratch.path().join(f))?;
            Ok(())
        };
        copy(file)?;
        // Never load a project Cargo manifest, build.rs, Go module or compiler plugin.
        if name == "typescript" {
            fs::write(scratch.path().join("check.cjs"), template!("check.cjs"))?;
        }
        if name == "rust" {
            fs::write(scratch.path().join("Cargo.toml"), template!("Cargo.toml"))?;
        }
        if matches!(name, "java" | "sh") {
            copy("protocol.jq")?;
            let mut jq_cmd = Command::new("jq");
            jq_cmd
                .current_dir(scratch.path())
                .args(["--arg", "mode", "mcp", "-f", "protocol.jq"]);
            if !run_review_command(&mut jq_cmd, "jq", REVIEW_TIMEOUT)? {
                return Err("invalid protocol.jq".into());
            }
        }
        let mut test_cmd = Command::new(&p.test[0]);
        test_cmd
            .args(&p.test[1..])
            .current_dir(scratch.path())
            .env("CGO_ENABLED", "0")
            .env("GOWORK", "off")
            .env("GO111MODULE", "off")
            .env("GOTOOLCHAIN", "local")
            .env_remove("CARGO_TARGET_DIR");
        if !run_review_command(&mut test_cmd, &p.test[0], REVIEW_TIMEOUT)? {
            return Err(format!("{name} check failed ({})", p.test.join(" ")).into());
        }
    }
    if let Some(lang) = manifest["lang"].as_str()
        && checked.is_empty()
    {
        return Err(format!("no reviewable starter for {lang}").into());
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn run_review_command_enforces_timeout() {
        let mut cmd = Command::new("sleep");
        cmd.arg("5");
        let err = run_review_command(&mut cmd, "sleep", Duration::from_millis(100))
            .expect_err("expected timeout");
        assert!(err.to_string().contains("timeout"), "unexpected: {err}");
    }
}
