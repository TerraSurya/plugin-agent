//! Opt-in authoring context. Only this directory owns track state.
mod preview;
mod review;

use crate::builder::{Lock, Result, slug};
use pa_core::{atomic_write_bytes, validate_relative_path};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const BASE: &str = ".plugin-agent/authoring";
const CONTEXT: [(&str, &str); 4] = [
    (
        "product.md",
        "# Product\n\nDescribe the user, problem and success criteria.\n",
    ),
    (
        "tech-stack.md",
        "# Tech stack\n\nRecord languages, targets, dependencies and licenses.\n",
    ),
    (
        "workflow.md",
        "# Workflow\n\nDraft → Approved → Implementing → Verified\n\nUse pa track approve, start and review. Review checks the plugin without installing it.\n",
    ),
    (
        "tracks.md",
        "# Tracks\n\nEach tracks/<slug>/ directory contains a spec, plan and state. Run pa track status for the current index.\n",
    ),
];

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq)]
enum Stage {
    Draft,
    Approved,
    Implementing,
    Verified,
}

#[derive(Serialize, Deserialize)]
struct Track {
    stage: Stage,
    plugin: Option<String>,
    phases: Vec<preview::Baseline>,
    #[serde(default)]
    reviewed: Option<String>,
}

fn base(root: &Path) -> Result<PathBuf> {
    Ok(validate_relative_path(root, BASE)?)
}

pub fn setup(root: &Path) -> Result<Value> {
    let dir = base(root)?;
    fs::create_dir_all(&dir)?;
    let _lock = Lock::acquire(&dir)?;
    let tracks = validate_relative_path(&dir, "tracks")?;
    fs::create_dir_all(tracks)?;
    for (name, body) in CONTEXT {
        let path = validate_relative_path(&dir, name)?;
        if !path.try_exists()? {
            atomic_write_bytes(&path, body.as_bytes())?;
        } else if !path.is_file() {
            return Err("invalid authoring context".into());
        }
    }
    Ok(json!({"ok":true,"authoring":BASE}))
}

fn directory(root: &Path) -> Result<PathBuf> {
    let dir = validate_relative_path(root, &format!("{BASE}/tracks"))?;
    if !dir.is_dir() {
        return Err("run pa track setup first".into());
    }
    Ok(dir)
}

fn state(dir: &Path, name: &str) -> Result<PathBuf> {
    Ok(validate_relative_path(
        dir,
        &format!("{}/state.json", slug(name)?),
    )?)
}

fn load(dir: &Path, name: &str) -> Result<Track> {
    let path = state(dir, name)?;
    if !path.is_file() {
        return Err("track not found".into());
    }
    let track: Track = serde_json::from_slice(&fs::read(path)?)?;
    if let Some(plugin) = &track.plugin {
        slug(plugin)?;
    }
    for doc in ["spec.md", "plan.md"] {
        if !validate_relative_path(dir, &format!("{name}/{doc}"))?.is_file() {
            return Err("missing track document".into());
        }
    }
    Ok(track)
}

fn save(dir: &Path, name: &str, track: &Track) -> Result<Value> {
    atomic_write_bytes(&state(dir, name)?, &serde_json::to_vec_pretty(track)?)?;
    Ok(json!({"ok":true,"track":name,"stage":track.stage,"plugin":track.plugin}))
}

pub fn new_track(root: &Path, name: &str, plugin: Option<String>) -> Result<Value> {
    let dir = directory(root)?;
    let _lock = Lock::acquire(&base(root)?)?;
    let dest = validate_relative_path(&dir, slug(name)?)?;
    if dest.try_exists()? {
        return Err("track already exists".into());
    }
    if let Some(id) = &plugin {
        slug(id)?;
    }
    let track = Track {
        stage: Stage::Draft,
        plugin,
        phases: vec![preview::baseline(root)],
        reviewed: None,
    };
    let temp = tempfile::tempdir_in(base(root)?)?;
    let staging = temp.path().join(name);
    fs::create_dir(&staging)?;
    fs::write(
        staging.join("spec.md"),
        format!("# {name}\n\n## Scope\n\n## Acceptance criteria\n"),
    )?;
    fs::write(
        staging.join("plan.md"),
        "# Plan\n\n1. Draft the spec\n2. Approve the plan\n3. Implement and review\n",
    )?;
    let value = save(temp.path(), name, &track)?;
    fs::rename(staging, dest)?;
    Ok(value)
}

pub fn advance(root: &Path, name: &str, start: bool) -> Result<Value> {
    let dir = directory(root)?;
    let _lock = Lock::acquire(&base(root)?)?;
    let mut track = load(&dir, name)?;
    track.stage = match (track.stage, start) {
        (Stage::Draft, false) => Stage::Approved,
        (Stage::Approved, true) => Stage::Implementing,
        _ => return Err("expected Draft -> Approved -> Implementing -> Verified".into()),
    };
    track.phases.push(preview::baseline(root));
    save(&dir, name, &track)
}

fn list(dir: &Path) -> Result<Vec<(String, Track)>> {
    let mut tracks = vec![];
    for entry in fs::read_dir(dir)? {
        let name = entry?
            .file_name()
            .into_string()
            .map_err(|_| "invalid track name")?;
        let track = load(dir, &name)?;
        tracks.push((name, track));
    }
    tracks.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(tracks)
}

pub fn status(root: &Path) -> Result<Value> {
    let mut active = vec![];
    let mut completed = vec![];
    for (name, track) in list(&directory(root)?)? {
        let ready = track.stage == Stage::Verified
            && track.reviewed.is_some_and(|digest| {
                review::fingerprint(root, track.plugin.as_deref())
                    .is_ok_and(|current| current == digest)
            });
        let row =
            json!({"track":name,"stage":track.stage,"plugin":track.plugin,"build_ready":ready});
        if track.stage == Stage::Verified {
            completed.push(row)
        } else {
            active.push(row)
        }
    }
    Ok(json!({"ok":true,"active":active,"completed":completed}))
}

pub fn review(root: &Path, name: Option<String>) -> Result<Value> {
    let dir = directory(root)?;
    let _lock = Lock::acquire(&base(root)?)?;
    let name = if let Some(name) = name {
        name
    } else {
        let mut pending = list(&dir)?
            .into_iter()
            .filter(|(_, t)| t.stage == Stage::Implementing);
        let (name, _) = pending
            .next()
            .ok_or("specify a track or start implementation first")?;
        if pending.next().is_some() {
            return Err("specify which track to review".into());
        }
        name
    };
    let mut track = load(&dir, &name)?;
    if !matches!(track.stage, Stage::Implementing | Stage::Verified) {
        return Err("start implementation before review".into());
    }
    // A failed or interrupted recheck invalidates even an unchanged snapshot.
    if track.stage == Stage::Verified {
        track.stage = Stage::Implementing;
        track.reviewed = None;
        save(&dir, &name, &track)?;
    }
    let (digest, report) = review::run(root, track.plugin.as_deref())?;
    track.reviewed = Some(digest);
    track.stage = Stage::Verified;
    let mut result = save(&dir, &name, &track)?;
    result["review"] = report;
    Ok(result)
}

pub fn revert(root: &Path, name: &str, phase: Option<usize>) -> Result<Value> {
    let track = load(&directory(root)?, name)?;
    let n = phase.unwrap_or(1);
    let baseline = n
        .checked_sub(1)
        .and_then(|i| track.phases.get(i))
        .ok_or("phase has not started")?;
    preview::report(root, name, n, baseline)
}
