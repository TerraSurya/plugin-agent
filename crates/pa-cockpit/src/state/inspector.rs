//! Right-sidebar contextual inspector, unified path authorization, and atomic file save.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use iced::widget::text_editor;
use pa_adapters::xdg_sources_cache_dir;
use pa_core::{ProviderKind, estimate_text_tokens, parse_skill_markdown, sha256_hex};

use crate::config;

use super::Cockpit;
use super::catalog::make_selection_key;
use super::os::has_no_symlink_components;
use super::project::folder_attribution_label;
use super::types::{
    InspectedFileState, InspectedTarget, MAX_INSPECTED_FILE_BYTES, MainView, OverlayModal,
    PendingInspectorNav, RightSearchResult, SettingsSection,
};

pub(super) fn draft_size_error(text: &str) -> Option<String> {
    let bytes = text.len() as u64;
    (bytes > MAX_INSPECTED_FILE_BYTES).then(|| {
        let excess = bytes - MAX_INSPECTED_FILE_BYTES;
        let unit = if excess == 1 { "byte" } else { "bytes" };
        let limit = MAX_INSPECTED_FILE_BYTES / 1024;
        format!("Draft exceeds {limit} KiB. Remove at least {excess} {unit} before saving.")
    })
}

impl Cockpit {
    pub fn guard_dirty_editor(&mut self, next: PendingInspectorNav) -> bool {
        if self.inspected_file.as_ref().is_some_and(|f| f.dirty) {
            self.panes.save_failure = None;
            self.pending_inspector_nav = Some(next);
            self.right_sidebar_open = true;
            true
        } else {
            false
        }
    }

    pub(super) fn clear_inspector(&mut self) {
        self.inspected_id = None;
        self.inspected_file = None;
        self.pending_inspector_nav = None;
        self.preview_cache.inspected_component_deps = 0;
    }

    pub(super) fn open_inspected_target(&mut self, target: InspectedTarget) {
        self.panes.show_editor(self.viewport_size.0);
        self.panes.split_files = false;
        self.inspected_id = Some(target.clone());
        self.right_sidebar_open = true;
        self.pending_inspector_nav = None;
        self.load_inspected_file_for_target(&target);
        self.refresh_inspected_deps_cache();
        if self.panes.files {
            self.refresh_files();
        }
    }

    pub(super) fn execute_pending_nav(
        &mut self,
        nav: PendingInspectorNav,
    ) -> iced::Task<super::Message> {
        match nav {
            PendingInspectorNav::Exit => return iced::exit(),
            PendingInspectorNav::Revert => {
                if let Some(target) = self.inspected_id.clone() {
                    self.load_inspected_file_for_target(&target);
                    self.invalidate_active_reports();
                    self.refresh_active_project_inventory();
                }
            }
            PendingInspectorNav::InspectTarget(target) => {
                self.open_inspected_target(target);
            }
            PendingInspectorNav::OpenProjectItem {
                project_idx,
                target,
            } => {
                self.switch_active_project_state(project_idx);
                self.expanded_sidebar_projects.insert(project_idx);
                self.open_inspected_target(target);
                self.persist();
            }
            PendingInspectorNav::BackToRightHome => {
                self.clear_inspector();
                self.right_sidebar_open = true;
            }
            PendingInspectorNav::CloseInspector => {
                self.clear_inspector();
            }
            PendingInspectorNav::CloseRightSidebar => {
                self.pending_inspector_nav = None;
                self.right_sidebar_open = false;
                self.persist();
            }
            PendingInspectorNav::SelectProject(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.expanded_sidebar_projects.insert(idx);
                    self.navigate_to(MainView::ProjectOverview);
                    self.persist();
                }
            }
            PendingInspectorNav::SetActiveProject(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.persist();
                }
            }
            PendingInspectorNav::QuickAddToProject(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.navigate_to(MainView::PluginsCatalog);
                    self.persist();
                }
            }
            PendingInspectorNav::OpenProjectSub(idx, sub) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.navigate_to(sub);
                    if sub == MainView::DiffAndSync {
                        self.run_injection(true);
                    }
                    self.persist();
                }
            }
            PendingInspectorNav::OpenProjectSettings(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.overlay = OverlayModal::Settings(SettingsSection::Project(idx));
                    self.persist();
                }
            }
            PendingInspectorNav::ConfirmCreateProject => {
                self.create_project_from_draft();
            }
            PendingInspectorNav::ConfirmDeleteProject(idx) => {
                self.delete_project_at(idx);
            }
            PendingInspectorNav::DisableSidebarFileEdits => {
                self.pending_inspector_nav = None;
                self.allow_sidebar_file_edits = false;
                if let Some(path) = self.inspected_file.as_ref().map(|f| f.path.clone()) {
                    let (editable, reason) = self.authorize_file_edit(&path);
                    if let Some(f) = self.inspected_file.as_mut() {
                        f.editable = editable;
                        f.read_only_reason = reason;
                        if !editable {
                            f.edit_mode = false;
                        }
                    }
                }
                self.persist();
            }
        }
        iced::Task::none()
    }

    fn is_inside_git_cache(&self, canon_path: &Path) -> bool {
        if let Some(cache_root) = &self.cache_root
            && let Ok(canon_cache) = fs::canonicalize(cache_root)
            && canon_path.starts_with(&canon_cache)
        {
            return true;
        }
        if let Ok(xdg_cache) = xdg_sources_cache_dir()
            && let Ok(canon_xdg) = fs::canonicalize(&xdg_cache)
            && canon_path.starts_with(&canon_xdg)
        {
            return true;
        }
        for src in &self.sources {
            if src.provider == ProviderKind::Git
                && let Some(root) = self.source_roots.get(&src.id)
                && let Ok(canon_root) = fs::canonicalize(root)
                && canon_path.starts_with(&canon_root)
            {
                return true;
            }
        }
        false
    }

    fn authorize_file_path(
        &self,
        path: &Path,
        allow_skill_dir: bool,
        check_edit_permission: bool,
    ) -> (bool, Option<String>) {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(err) => {
                return (
                    false,
                    Some(format!("Unable to inspect file metadata: {err}")),
                );
            }
        };
        if meta.file_type().is_symlink() {
            return (
                false,
                Some(String::from(
                    "Symlinked or non-regular files cannot be edited in Cockpit",
                )),
            );
        }
        let target_path = if allow_skill_dir && meta.is_dir() {
            let skill_md = path.join("SKILL.md");
            let Ok(skill_meta) = fs::symlink_metadata(&skill_md) else {
                return (
                    false,
                    Some(String::from("Skill directory missing SKILL.md")),
                );
            };
            if skill_meta.file_type().is_symlink() || !skill_meta.is_file() {
                return (
                    false,
                    Some(String::from(
                        "Symlinked or non-regular files cannot be edited in Cockpit",
                    )),
                );
            }
            skill_md
        } else if meta.is_file() {
            path.to_path_buf()
        } else {
            return (
                false,
                Some(String::from(
                    "Symlinked or non-regular files cannot be edited in Cockpit",
                )),
            );
        };
        let canon_path = match fs::canonicalize(&target_path) {
            Ok(p) => p,
            Err(err) => {
                return (
                    false,
                    Some(format!("Unable to resolve canonical file path: {err}")),
                );
            }
        };

        if self.is_inside_git_cache(&canon_path) {
            return (
                false,
                Some(String::from(
                    "Upstream Git cache is read-only — Stage to Project or Detach/Fork to edit",
                )),
            );
        }

        if check_edit_permission && !self.allow_sidebar_file_edits {
            return (
                false,
                Some(String::from("Editing disabled in Settings → Permissions")),
            );
        }

        if let Some(project) = self.active_project() {
            let primary = project.primary_path();
            if let Ok(canon_primary) = fs::canonicalize(&primary)
                && canon_path.starts_with(&canon_primary)
            {
                return (true, None);
            }
            for member in project.member_paths() {
                if let Ok(canon_member) = fs::canonicalize(&member)
                    && canon_path.starts_with(&canon_member)
                {
                    return (true, None);
                }
            }
        }

        if let Some(standalone_dir) = self.standalone_skills_dir()
            && let Ok(canon_standalone) = fs::canonicalize(&standalone_dir)
            && canon_path.starts_with(&canon_standalone)
        {
            return (true, None);
        }

        (
            false,
            Some(String::from(
                "Catalog source preview is read-only — Stage or Detach to edit locally",
            )),
        )
    }

    pub fn authorize_file_edit(&self, path: &Path) -> (bool, Option<String>) {
        self.authorize_file_path(path, false, true)
    }

    fn is_authorized_right_search_path(&self, path: &Path) -> bool {
        self.authorize_file_path(path, true, false).0
    }

    pub fn load_inspected_file_for_target(&mut self, target: &InspectedTarget) {
        let resolved: Option<(PathBuf, String, String)> = match target {
            InspectedTarget::Catalog(key) => {
                if let Some((src, root, _, comp)) = self.resolve_component(key) {
                    let raw = root.join(&comp.relative_path);
                    let file_path = if raw.is_dir() && raw.join("SKILL.md").exists() {
                        raw.join("SKILL.md")
                    } else {
                        raw
                    };
                    Some((
                        file_path,
                        comp.relative_path.to_string_lossy().into_owned(),
                        format!("Catalog · {}", src.id),
                    ))
                } else {
                    None
                }
            }
            InspectedTarget::Inventory {
                folder_root,
                relative_path,
            } => {
                let raw = folder_root.join(relative_path);
                let file_path = if raw.is_dir() && raw.join("SKILL.md").exists() {
                    raw.join("SKILL.md")
                } else {
                    raw
                };
                let source_label = self
                    .active_project()
                    .and_then(|p| {
                        p.cached_inventory
                            .components
                            .iter()
                            .find(|c| {
                                &c.folder_root == folder_root && &c.relative_path == relative_path
                            })
                            .map(|c| folder_attribution_label(&c.folder_role))
                    })
                    .unwrap_or_else(|| String::from("Project Disk"));
                Some((file_path, relative_path.clone(), source_label))
            }
            InspectedTarget::FilePath(path) => {
                let file_path = if path.is_dir() && path.join("SKILL.md").exists() {
                    path.join("SKILL.md")
                } else {
                    path.clone()
                };
                let display = self
                    .active_project()
                    .and_then(|p| {
                        let primary = config::expand_tilde(p.primary_folder.trim());
                        file_path
                            .strip_prefix(&primary)
                            .ok()
                            .map(|rel| rel.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| file_path.display().to_string());
                let source_label = if self
                    .standalone_skills_dir()
                    .is_some_and(|dir| file_path.starts_with(&dir))
                {
                    String::from("Detached Standalone")
                } else {
                    String::from("Workspace File")
                };
                Some((file_path, display, source_label))
            }
        };

        let Some((path, display_path, source_label)) = resolved else {
            self.inspected_file = None;
            return;
        };

        self.inspected_file =
            Some(self.read_inspected_file_state(path, display_path, source_label));
    }

    fn read_inspected_file_state(
        &self,
        path: PathBuf,
        display_path: String,
        source_label: String,
    ) -> InspectedFileState {
        let make_unavailable = |reason: String| InspectedFileState {
            path: path.clone(),
            display_path: display_path.clone(),
            source_label: source_label.clone(),
            editable: false,
            read_only_reason: Some(reason),
            content: text_editor::Content::new(),
            markdown: None,
            size_error: None,
            save_error: None,
            original_hash: String::new(),
            dirty: false,
            external_conflict: false,
            edit_mode: false,
            validation_error: None,
            is_skill_md: false,
            line_count: 0,
            token_count: 0,
        };

        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) => {
                return make_unavailable(format!("File preview unavailable: {err}"));
            }
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            return make_unavailable(String::from(
                "Symlinked or non-regular files cannot be edited in Cockpit",
            ));
        }
        let bytes = match pa_core::read_regular_bytes_bounded(&path, MAX_INSPECTED_FILE_BYTES) {
            Ok(b) => b,
            Err(err) if err.contains("byte limit") => {
                return make_unavailable(String::from(
                    "File exceeds 512 KiB preview limit or is binary",
                ));
            }
            Err(err) => {
                return make_unavailable(format!("Failed reading file: {err}"));
            }
        };
        let Ok(text) = String::from_utf8(bytes.clone()) else {
            return make_unavailable(String::from(
                "File exceeds 512 KiB preview limit or is binary",
            ));
        };

        let (editable, read_only_reason) = self.authorize_file_edit(&path);
        let original_hash = sha256_hex(&bytes);
        let is_skill_md = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"));
        let line_count = text.lines().count();
        let token_count = compute_inspected_tokens(&text, is_skill_md);
        let validation_error = if is_skill_md && self.validate_skill_on_save {
            parse_skill_markdown(&text).err().map(|e| e.to_string())
        } else {
            None
        };

        let markdown = path
            .extension()
            .and_then(|ext| ext.to_str())
            .filter(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
            .map(|_| iced::widget::markdown::parse(&text).collect());
        InspectedFileState {
            markdown,
            size_error: None,
            save_error: None,
            path,
            display_path,
            source_label,
            editable,
            read_only_reason,
            content: text_editor::Content::with_text(&text),
            original_hash,
            dirty: false,
            external_conflict: false,
            edit_mode: false,
            validation_error,
            is_skill_md,
            line_count,
            token_count,
        }
    }

    pub fn save_inspected_file(&mut self, force_overwrite: bool) -> bool {
        let saved = self.try_save_inspected_file(force_overwrite);
        if let Some(file) = &mut self.inspected_file {
            file.save_error = (!saved).then(|| self.status_message.clone());
        }
        saved
    }

    fn try_save_inspected_file(&mut self, force_overwrite: bool) -> bool {
        let Some((path, text, original_hash, is_skill_md, display_path)) =
            self.inspected_file.as_ref().map(|f| {
                (
                    f.path.clone(),
                    f.content.text(),
                    f.original_hash.clone(),
                    f.is_skill_md,
                    f.display_path.clone(),
                )
            })
        else {
            return false;
        };

        let (editable, reason) = self.authorize_file_edit(&path);
        if !editable {
            let msg = reason.unwrap_or_else(|| String::from("File is read-only"));
            // Recheck every write, but retain the in-memory editor for recovery.
            self.set_status(msg, true);
            return false;
        }

        // Validate the exact text being written, independent of the live editor warning.
        if let Some(error) = draft_size_error(&text) {
            self.set_status(error, true);
            return false;
        }

        if is_skill_md
            && self.validate_skill_on_save
            && let Err(err) = parse_skill_markdown(&text)
        {
            let err_str = err.to_string();
            if let Some(f) = self.inspected_file.as_mut() {
                f.validation_error = Some(err_str.clone());
            }
            self.set_status(format!("Frontmatter validation failed: {err_str}"), true);
            return false;
        }

        match pa_core::read_regular_bytes_bounded(&path, MAX_INSPECTED_FILE_BYTES) {
            Ok(disk_bytes) => {
                let disk_hash = sha256_hex(&disk_bytes);
                if disk_hash != original_hash && !force_overwrite {
                    if let Some(f) = self.inspected_file.as_mut() {
                        f.external_conflict = true;
                    }
                    self.set_status(
                        "File changed on disk since opened — reload or overwrite external change.",
                        true,
                    );
                    return false;
                }
            }
            Err(err) => {
                self.set_status(format!("Unable to verify file on disk: {err}"), true);
                return false;
            }
        }

        if let Err(err) = pa_core::atomic_write_bytes(&path, text.as_bytes()) {
            self.set_status(format!("Failed saving file atomically: {err}"), true);
            return false;
        }

        let new_hash = sha256_hex(text.as_bytes());
        if let Some(f) = self.inspected_file.as_mut() {
            if let Some(items) = &mut f.markdown {
                *items = iced::widget::markdown::parse(&text).collect();
            }
            f.original_hash = new_hash;
            f.dirty = false;
            f.external_conflict = false;
            f.validation_error = None;
            f.line_count = text.lines().count();
            f.token_count = compute_inspected_tokens(&text, is_skill_md);
        }

        self.invalidate_active_reports();
        if let Some(p) = self.active_project_mut() {
            p.refresh_disk_sync_cache();
        }
        self.refresh_active_project_inventory();
        self.set_status(format!("Saved {display_path}"), false);
        true
    }

    pub fn right_search_results(&self) -> Vec<RightSearchResult> {
        let q = self.right_search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut seen = BTreeSet::new();

        if let Some(project) = self.active_project() {
            for entry in &project.cached_inventory.components {
                if entry.id.to_ascii_lowercase().contains(&q)
                    || entry.relative_path.to_ascii_lowercase().contains(&q)
                {
                    let dedup = format!(
                        "inv::{}::{}",
                        entry.folder_root.display(),
                        entry.relative_path
                    );
                    if seen.insert(dedup) {
                        results.push(RightSearchResult {
                            label: entry.id.clone(),
                            subtitle: entry.relative_path.clone(),
                            badge: String::from("Project"),
                            target: InspectedTarget::Inventory {
                                folder_root: entry.folder_root.clone(),
                                relative_path: entry.relative_path.clone(),
                            },
                        });
                    }
                }
            }
        }

        for rec in &self.standalone_skills {
            if let Some(local) = &rec.local_path
                && (rec.id.to_ascii_lowercase().contains(&q)
                    || local.to_ascii_lowercase().contains(&q))
            {
                let p = PathBuf::from(local);
                let dedup = format!("file::{}", p.display());
                if seen.insert(dedup) {
                    results.push(RightSearchResult {
                        label: rec.id.clone(),
                        subtitle: local.clone(),
                        badge: String::from("Detached"),
                        target: InspectedTarget::FilePath(p),
                    });
                }
            }
        }

        for (src_id, idx) in &self.source_indices {
            for comp in &idx.components {
                if comp.id.to_ascii_lowercase().contains(&q)
                    || comp
                        .relative_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || comp.description.to_ascii_lowercase().contains(&q)
                {
                    let key = make_selection_key(src_id, &comp.id);
                    let dedup = format!("cat::{key}");
                    if seen.insert(dedup) {
                        results.push(RightSearchResult {
                            label: comp.id.clone(),
                            subtitle: format!(
                                "{src_id} · {}",
                                comp.relative_path.to_string_lossy()
                            ),
                            badge: String::from("Catalog"),
                            target: InspectedTarget::Catalog(key),
                        });
                    }
                }
                if results.len() >= 12 {
                    break;
                }
            }
            if results.len() >= 12 {
                break;
            }
        }

        results.truncate(12);
        results
    }

    pub(super) fn resolve_right_search_target(&self) -> Option<InspectedTarget> {
        let raw = self.right_search_query.trim();
        if raw.is_empty() {
            return None;
        }
        let raw_path = Path::new(raw);
        if raw_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
        {
            return None;
        }
        let expanded = config::expand_tilde(raw);
        if expanded.is_absolute() {
            if !expanded
                .components()
                .any(|c| matches!(c, Component::ParentDir))
                && self.is_authorized_right_search_path(&expanded)
            {
                return Some(InspectedTarget::FilePath(expanded));
            }
            return None;
        }
        if let Some(project) = self.active_project() {
            let primary = config::expand_tilde(project.primary_folder.trim());
            let candidate = primary.join(raw_path);
            if has_no_symlink_components(&primary, raw_path)
                && self.is_authorized_right_search_path(&candidate)
            {
                return Some(InspectedTarget::FilePath(candidate));
            }
            for m in &project.member_folders {
                let member_root = config::expand_tilde(m.trim());
                let member = member_root.join(raw_path);
                if has_no_symlink_components(&member_root, raw_path)
                    && self.is_authorized_right_search_path(&member)
                {
                    return Some(InspectedTarget::FilePath(member));
                }
            }
        }
        if let Some(standalone) = self.standalone_skills_dir() {
            let candidate = standalone.join(raw_path);
            if has_no_symlink_components(&standalone, raw_path)
                && self.is_authorized_right_search_path(&candidate)
            {
                return Some(InspectedTarget::FilePath(candidate));
            }
        }
        self.right_search_results()
            .into_iter()
            .next()
            .map(|r| r.target)
    }
}

pub(super) fn compute_inspected_tokens(text: &str, is_skill_md: bool) -> usize {
    if is_skill_md && let Ok(doc) = parse_skill_markdown(text) {
        return pa_core::estimate_skill_tokens(&doc).total_tokens;
    }
    estimate_text_tokens(text)
}
