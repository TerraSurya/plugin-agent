use std::fs;
use std::path::Path;

use pa_core::{ComponentKind, walk_files_no_symlinks};

use crate::source::{AdapterError, AdapterResult};

use super::{PlatformAdapter, to_posix_path};

/// Collects all relative POSIX output paths and file bytes to emit for a component.
///
/// Rejects component kinds that require key-level config merging (see
/// [`PlatformAdapter::config_target_for`]) so whole-file emission can never overwrite
/// shared configuration files.
///
/// For [`ComponentKind::Skill`], this always includes files under `references/` and
/// includes files under `scripts/` only when `include_scripts` is `true`. Uses
/// [`pa_core::walk_files_no_symlinks`] and filters `.git`, `__pycache__`, and `node_modules`.
pub fn collect_component_emitted_files(
    adapter: &dyn PlatformAdapter,
    kind: ComponentKind,
    component_id: &str,
    src_component_file: &Path,
    include_scripts: bool,
) -> AdapterResult<Vec<(String, Vec<u8>)>> {
    if let Some(reason) = adapter.unsupported_reason(kind) {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: reason.to_string(),
        });
    }

    if let Some((config_rel, _)) = adapter.config_target_for(Path::new(""), kind) {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: format!(
                "component kind `{kind:?}` uses key-level config merging into `{}` and cannot be emitted as a whole file",
                to_posix_path(&config_rel)
            ),
        });
    }

    let Some(rel_primary) = adapter.target_path_for(Path::new(""), kind, component_id) else {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: format!("invalid component slug `{component_id}`"),
        });
    };

    let src_meta = fs::symlink_metadata(src_component_file).map_err(|source| AdapterError::Io {
        path: src_component_file.to_path_buf(),
        source,
    })?;
    if src_meta.file_type().is_symlink() || !src_meta.file_type().is_file() {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: format!(
                "component source `{}` is a symlink or non-regular file",
                src_component_file.display()
            ),
        });
    }

    let primary_bytes = fs::read(src_component_file).map_err(|source| AdapterError::Io {
        path: src_component_file.to_path_buf(),
        source,
    })?;

    let mut emitted = vec![(to_posix_path(&rel_primary), primary_bytes)];

    if kind == ComponentKind::Skill
        && let (Some(skill_dir), Some(dest_skill_dir)) =
            (src_component_file.parent(), rel_primary.parent())
    {
        let mut extras = Vec::new();
        collect_skill_subdir(skill_dir, dest_skill_dir, "references", &mut extras)?;
        if include_scripts {
            collect_skill_subdir(skill_dir, dest_skill_dir, "scripts", &mut extras)?;
        }
        extras.sort_by(|a, b| a.0.cmp(&b.0));
        emitted.extend(extras);
    }

    Ok(emitted)
}

fn collect_skill_subdir(
    skill_dir: &Path,
    dest_skill_dir: &Path,
    subdir_name: &str,
    out: &mut Vec<(String, Vec<u8>)>,
) -> AdapterResult<()> {
    let sub_root = skill_dir.join(subdir_name);
    let files = walk_files_no_symlinks(&sub_root).map_err(|err| AdapterError::Unavailable {
        id: sub_root.display().to_string(),
        reason: err.to_string(),
    })?;
    for path in files {
        let Ok(rel_from_skill) = path.strip_prefix(skill_dir) else {
            continue;
        };
        let skip = rel_from_skill.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|name| matches!(name, ".git" | "__pycache__" | "node_modules"))
        });
        if skip {
            continue;
        }
        let bytes = fs::read(&path).map_err(|source| AdapterError::Io {
            path: path.clone(),
            source,
        })?;
        out.push((to_posix_path(&dest_skill_dir.join(rel_from_skill)), bytes));
    }
    Ok(())
}
