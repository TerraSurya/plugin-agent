//! Read-only Git comparison. Never restore paths, refresh the index or change overlay data.
use super::*;
use pa_core::resolve_git_common_dir;
use std::{collections::BTreeSet, process::Command};

#[derive(Serialize, Deserialize)]
pub(super) struct Baseline {
    commit: Option<String>,
    dirty: bool,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err("cannot read Git baseline".into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn changes(root: &Path, commit: &str) -> Result<BTreeSet<String>> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid Git baseline".into());
    }
    let diff = git(
        root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--relative",
            "--name-only",
            "-z",
            commit,
            "--",
            ".",
        ],
    )?;
    let others = git(
        root,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ],
    )?;
    Ok(diff
        .split_terminator('\0')
        .chain(others.split_terminator('\0'))
        .filter(|path| !path.starts_with(".plugin-agent/authoring/"))
        .map(str::to_owned)
        .collect())
}

pub(super) fn baseline(root: &Path) -> Baseline {
    let commit = git(root, &["rev-parse", "--verify", "HEAD"])
        .ok()
        .map(|s| s.trim().to_owned());
    let dirty = commit
        .as_deref()
        .is_none_or(|c| !changes(root, c).is_ok_and(|paths| paths.is_empty()));
    Baseline { commit, dirty }
}

pub(super) fn report(root: &Path, name: &str, phase: usize, baseline: &Baseline) -> Result<Value> {
    let commit = baseline
        .commit
        .as_deref()
        .ok_or("phase has no Git baseline commit")?;
    let paths = changes(root, commit)?;
    let mut warnings = vec![];
    if baseline.dirty {
        warnings.push("phase started with uncommitted changes")
    }
    for file in [".plugin-agent/lock.json", ".plugin-agent/manifest.toml"] {
        if validate_relative_path(root, file)?.try_exists()? || paths.contains(file) {
            warnings.push(file);
        }
    }
    let git_dir = resolve_git_common_dir(root).ok_or("cannot resolve Git metadata")?;
    let overlay = validate_relative_path(&git_dir, "info/plugin-agent-overlay.json")?;
    let exclude = validate_relative_path(&git_dir, "info/exclude")?;
    if overlay.try_exists()?
        || (exclude.try_exists()?
            && fs::read_to_string(exclude)?.contains("# BEGIN plugin-agent local overlay"))
    {
        warnings.push("local overlay present");
    }
    if paths.iter().any(|s| {
        s.starts_with(".plugin-agent/") || s.ends_with(".lock") || s.ends_with("lock.json")
    }) {
        warnings.push("changes include runtime metadata or lockfiles");
    }
    Ok(
        json!({"ok":true,"dry_run":true,"track":name,"phase":phase,"base":commit,
        "paths":paths,"safe":warnings.is_empty(),"warnings":warnings}),
    )
}
