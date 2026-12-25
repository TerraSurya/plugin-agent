//! Shared skill indexing and bounded file-reading helpers for `pa-cli` commands and `mcp-gateway`.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use pa_adapters::{index_upstream_tree, resolve_head_sha};
use pa_core::{ComponentKind, SkillCandidate, parse_skill_markdown};

/// Maximum size for `SKILL.md` files loaded into memory by CLI/gateway commands (1 MiB).
pub const MAX_SKILL_BYTES: u64 = 1_048_576;

/// Indexed skill record normalized from `pa_adapters::index_upstream_tree`.
#[derive(Debug, Clone)]
pub struct LoadedSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub depends_on: Vec<String>,
    pub tokens: usize,
    pub rel_path: String,
    pub skill_dir: PathBuf,
    pub skill_md_path: PathBuf,
}

impl LoadedSkill {
    pub fn to_candidate(&self) -> SkillCandidate {
        SkillCandidate {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            depends_on: self.depends_on.clone(),
            tokens: self.tokens,
        }
    }
}

/// Reads up to `max_bytes` UTF-8 text from an already-opened regular file handle using
/// `Read::take(max_bytes + 1)` to avoid check-then-read TOCTOU races and unbounded allocations.
pub fn read_regular_file_utf8_bounded(path: &Path, max_bytes: u64) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("stat failed: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("path must be a regular non-symlink file".to_string());
    }
    let file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
    if !file
        .metadata()
        .map_err(|e| format!("metadata failed: {e}"))?
        .is_file()
    {
        return Err("path is not a regular file".to_string());
    }
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read failed: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err(format!("file exceeds {max_bytes} byte limit"));
    }
    String::from_utf8(buf).map_err(|_| "file is not valid UTF-8 text".to_string())
}

/// Indexes skills under `root` safely (rejecting symlinks and root escapes).
///
/// When `strict_parse` is `true`, skips any skill whose `SKILL.md` exceeds `MAX_SKILL_BYTES`,
/// is non-UTF-8, or fails `parse_skill_markdown()`, logging diagnostics to `stderr`.
pub fn load_indexed_skills(
    root: &Path,
    source_id: &str,
    strict_parse: bool,
) -> Result<Vec<LoadedSkill>, String> {
    let canon_root = fs::canonicalize(root)
        .map_err(|e| format!("failed resolving root {}: {e}", root.display()))?;
    if !canon_root.is_dir() {
        return Err(format!("root {} is not a directory", root.display()));
    }

    let commit_sha = resolve_head_sha(&canon_root).ok();
    let index = index_upstream_tree(source_id, "local", "main", commit_sha, &canon_root)
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for comp in &index.components {
        if comp.kind != ComponentKind::Skill {
            continue;
        }
        let mut src_file = canon_root.join(&comp.relative_path);
        let Ok(meta) = fs::symlink_metadata(&src_file) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            src_file = src_file.join("SKILL.md");
            let Ok(skill_meta) = fs::symlink_metadata(&src_file) else {
                continue;
            };
            if skill_meta.file_type().is_symlink() || !skill_meta.is_file() {
                continue;
            }
        } else if !meta.is_file() {
            continue;
        }
        let Ok(canon_skill_md) = fs::canonicalize(&src_file) else {
            continue;
        };
        if !canon_skill_md.starts_with(&canon_root) {
            continue;
        }
        let Some(parent_dir) = canon_skill_md.parent() else {
            continue;
        };
        let Ok(canon_skill_dir) = fs::canonicalize(parent_dir) else {
            continue;
        };
        if !canon_skill_dir.starts_with(&canon_root) {
            continue;
        }

        let parsed = match read_regular_file_utf8_bounded(&canon_skill_md, MAX_SKILL_BYTES) {
            Ok(raw) => match parse_skill_markdown(&raw) {
                Ok(doc) => Some(doc),
                Err(err) if strict_parse => {
                    eprintln!(
                        "{source_id}: skipping skill `{}` (invalid SKILL.md: {err})",
                        comp.id
                    );
                    continue;
                }
                Err(_) => None,
            },
            Err(err) if strict_parse => {
                eprintln!("{source_id}: skipping skill `{}` ({err})", comp.id);
                continue;
            }
            Err(_) => None,
        };

        let name = parsed
            .as_ref()
            .map(|doc| doc.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| comp.id.clone());
        let description = parsed
            .as_ref()
            .map(|doc| doc.description.clone())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| comp.description.clone());
        let depends_on: Vec<String> = comp
            .references
            .iter()
            .filter(|r| r.as_str() != comp.id)
            .cloned()
            .collect();
        let rel_path = canon_skill_md
            .strip_prefix(&canon_root)
            .unwrap_or(&comp.relative_path)
            .to_string_lossy()
            .replace('\\', "/");

        out.push(LoadedSkill {
            id: comp.id.clone(),
            name,
            description,
            depends_on,
            tokens: comp.estimated_tokens,
            rel_path,
            skill_dir: canon_skill_dir,
            skill_md_path: canon_skill_md,
        });
    }

    Ok(out)
}
