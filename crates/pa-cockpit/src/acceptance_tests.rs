use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use iced::widget::text_editor;
use pa_core::{
    ComponentKind, InjectionMode, InjectionStrategy, PlatformTarget, ProviderKind, load_lockfile,
    sha256_hex,
};

use crate::config::{self, CockpitConfig, SourceConfig};
use crate::state::{
    Cockpit, ComponentSyncState, InspectedTarget, MainView, Message, OverlayModal,
    PendingInspectorNav, ProjectEntry, SettingsSection, make_selection_key,
};
use crate::views;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pa-cockpit-accept-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn boot_isolated(root: &Path) -> Cockpit {
    let cfg_path = root.join("config/cockpit.toml");
    let cache_root = root.join("cache/sources");
    fs::create_dir_all(&cache_root).unwrap();
    Cockpit::boot_with_paths(Some(cfg_path), Some(cache_root))
}

fn write_skill(dir: &Path, name: &str, body: &str) -> PathBuf {
    let skill_dir = dir.join(".agents/skills").join(name);
    fs::create_dir_all(&skill_dir).unwrap();
    let path = skill_dir.join("SKILL.md");
    let text =
        format!("---\nname: {name}\ndescription: Acceptance test skill {name}\n---\n{body}\n");
    fs::write(&path, text).unwrap();
    path
}

fn replace_editor_text(app: &mut Cockpit, new_text: &str) {
    let _ = app.update(Message::EditorAction(text_editor::Action::SelectAll));
    let _ = app.update(Message::EditorAction(text_editor::Action::Edit(
        text_editor::Edit::Paste(Arc::new(new_text.to_string())),
    )));
}

#[test]
fn three_pane_sidebar_toggles_multi_expand_and_cross_project_child_click() {
    let tmp = TempDir::new("sidebar");
    let p1 = tmp.path().join("proj-one");
    let p2 = tmp.path().join("proj-two");
    let s1 = write_skill(&p1, "alpha", "Alpha body");
    for i in 0..7 {
        write_skill(&p2, &format!("skill-{i:02}"), "Body");
    }
    let target_s2 = p2.join(".agents/skills/skill-00/SKILL.md");

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Project One",
        p1.to_string_lossy().into_owned(),
        true,
    ));
    app.projects.push(ProjectEntry::new(
        "Project Two",
        p2.to_string_lossy().into_owned(),
        true,
    ));
    app.active_project_idx = 0;
    app.refresh_project_inventory(0);
    app.refresh_project_inventory(1);

    // Right sidebar open & expand toggles
    assert!(app.right_sidebar_open);
    assert!(!app.right_sidebar_expanded);
    let _ = app.update(Message::ToggleRightSidebarExpanded);
    assert!(app.right_sidebar_expanded);
    let _ = app.update(Message::ToggleRightSidebar);
    assert!(!app.right_sidebar_open);
    let _ = app.update(Message::ToggleRightSidebar);
    assert!(app.right_sidebar_open);

    // Sidebar filter toggle & query
    assert!(!app.sidebar_filter_open);
    let _ = app.update(Message::ToggleSidebarFilter);
    assert!(app.sidebar_filter_open);
    let _ = app.update(Message::SidebarFilterChanged(String::from("Two")));
    assert_eq!(app.sidebar_filter_query, "Two");

    // Multi-project expansion & Show N More toggle
    let _ = app.update(Message::ToggleProjectExpand(0));
    let _ = app.update(Message::ToggleProjectExpand(1));
    assert!(app.expanded_sidebar_projects.contains(&0));
    assert!(app.expanded_sidebar_projects.contains(&1));

    assert!(!app.expanded_sidebar_more.contains(&1));
    let _ = app.update(Message::ToggleProjectShowMore(1));
    assert!(app.expanded_sidebar_more.contains(&1));
    let _ = app.update(Message::ToggleProjectShowMore(1));
    assert!(!app.expanded_sidebar_more.contains(&1));

    // Clicking a child item under non-active Project Two switches active_project_idx to 1
    let _ = app.update(Message::OpenProjectSidebarItem {
        project_idx: 1,
        target: InspectedTarget::FilePath(target_s2.clone()),
    });
    assert_eq!(app.active_project_idx, 1);
    assert_eq!(
        app.inspected_file.as_ref().map(|f| f.path.clone()),
        Some(target_s2)
    );
    assert!(s1.exists());
}

#[test]
fn right_sidebar_ru_atomic_save_validation_refreshes_inventory_and_sync_cache() {
    let tmp = TempDir::new("ru-save");
    let proj_dir = tmp.path().join("proj");
    let skill_path = write_skill(&proj_dir, "my-skill", "Initial short body");

    // Record a lockfile entry for this emitted file so saving refreshes cached_disk_conflicts.
    let initial_bytes = fs::read(&skill_path).unwrap();
    let initial_hash = sha256_hex(&initial_bytes);
    let mut lock = load_lockfile(&proj_dir).unwrap();
    lock.entries.insert(
        "my-skill".to_string(),
        pa_core::LockEntry {
            component_id: "my-skill".to_string(),
            source_id: "local".to_string(),
            source_url: String::new(),
            commit_sha: None,
            content_hash: initial_hash.clone(),
            risk_tier: pa_core::RiskTier::Tier0Declarative,
            emitted_files: [(
                String::from(".agents/skills/my-skill/SKILL.md"),
                initial_hash,
            )]
            .into_iter()
            .collect(),
            owned_config_keys: Default::default(),
            origin: None,
        },
    );
    pa_core::save_lockfile(&proj_dir, &lock).unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Demo",
        proj_dir.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;
    app.refresh_active_project_inventory();

    let initial_tokens = app.projects[0]
        .cached_inventory
        .components
        .iter()
        .find(|c| c.id == "my-skill")
        .expect("skill scanned in inventory")
        .token_estimate
        .total_tokens;
    assert!(app.projects[0].cached_disk_conflicts.is_empty());

    // Open in RU inspector
    let _ = app.update(Message::InspectFilePath(skill_path.clone()));
    let state = app.inspected_file.as_ref().expect("inspected file loaded");
    assert!(state.editable);
    assert!(!state.edit_mode);
    assert!(state.is_skill_md);

    // Enter edit mode and try invalid YAML frontmatter when validate_skill_on_save == true
    let _ = app.update(Message::ToggleEditMode);
    assert!(app.inspected_file.as_ref().unwrap().edit_mode);

    replace_editor_text(
        &mut app,
        "---\ndescription: Missing name field\n---\nBody\n",
    );
    assert!(app.inspected_file.as_ref().unwrap().dirty);
    assert!(
        app.inspected_file
            .as_ref()
            .unwrap()
            .validation_error
            .is_some()
    );
    let _ = app.update(Message::SaveInspectedFile);
    // Save must be blocked and disk file untouched
    assert_eq!(fs::read(&skill_path).unwrap(), initial_bytes);
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    // Replace with valid SKILL.md having a much longer body -> atomic save + cache/inventory refresh
    let long_body = "Expanded security checklist instructions.\n".repeat(40);
    let updated_md = format!("---\nname: my-skill\ndescription: Updated skill\n---\n{long_body}");
    replace_editor_text(&mut app, &updated_md);
    assert!(
        app.inspected_file
            .as_ref()
            .unwrap()
            .validation_error
            .is_none()
    );
    let _ = app.update(Message::SaveInspectedFile);

    let saved_state = app.inspected_file.as_ref().unwrap();
    assert!(!saved_state.dirty);
    assert!(!saved_state.external_conflict);
    assert_eq!(fs::read_to_string(&skill_path).unwrap(), updated_md);

    // No lingering .tmp file in skill directory
    let tmp_count = fs::read_dir(skill_path.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(tmp_count, 0);

    // Inventory token count and disk sync conflict cache refreshed
    let updated_tokens = app.projects[0]
        .cached_inventory
        .components
        .iter()
        .find(|c| c.id == "my-skill")
        .unwrap()
        .token_estimate
        .total_tokens;
    assert!(updated_tokens > initial_tokens);
    assert!(
        app.projects[0]
            .cached_disk_conflicts
            .contains(".agents/skills/my-skill/SKILL.md")
    );
}

#[test]
fn right_sidebar_safety_guards_refuse_symlinks_oversized_binary_cache_external_and_disabled_edits()
{
    let tmp = TempDir::new("ru-guards");
    let proj_dir = tmp.path().join("proj");
    fs::create_dir_all(proj_dir.join(".agents/skills/valid")).unwrap();
    let valid_file = write_skill(&proj_dir, "valid", "Valid content");

    let external_dir = tmp.path().join("outside");
    fs::create_dir_all(&external_dir).unwrap();
    let external_file = external_dir.join("external.md");
    fs::write(&external_file, "# External").unwrap();

    let oversized_file = proj_dir.join("huge.md");
    fs::write(&oversized_file, vec![b'a'; 524_289]).unwrap();

    let binary_file = proj_dir.join("blob.bin");
    fs::write(&binary_file, [0xff_u8, 0xfe, 0x00, 0x01]).unwrap();

    let mut app = boot_isolated(tmp.path());
    let cache_file = app.cache_root.as_ref().unwrap().join("cached.md");
    fs::write(&cache_file, "# Cached upstream").unwrap();

    app.projects.push(ProjectEntry::new(
        "Proj",
        proj_dir.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    // 1. Oversized (> 512 KiB)
    let _ = app.update(Message::InspectFilePath(oversized_file));
    assert!(!app.inspected_file.as_ref().unwrap().editable);
    assert!(
        app.inspected_file
            .as_ref()
            .unwrap()
            .read_only_reason
            .is_some()
    );

    // 2. Binary (non-UTF-8)
    let _ = app.update(Message::InspectFilePath(binary_file));
    assert!(!app.inspected_file.as_ref().unwrap().editable);
    assert!(
        app.inspected_file
            .as_ref()
            .unwrap()
            .read_only_reason
            .is_some()
    );

    // 3. Cache root read-only enforcement
    let _ = app.update(Message::InspectFilePath(cache_file));
    assert!(!app.inspected_file.as_ref().unwrap().editable);
    assert!(!app.save_inspected_file(false));

    // 4. External root refusal
    let _ = app.update(Message::InspectFilePath(external_file));
    assert!(!app.inspected_file.as_ref().unwrap().editable);
    assert!(!app.save_inspected_file(false));

    // 5. Symlink refusal inside project
    #[cfg(unix)]
    {
        let sym = proj_dir.join("sym-link.md");
        std::os::unix::fs::symlink(&valid_file, &sym).unwrap();
        let _ = app.update(Message::InspectFilePath(sym));
        assert!(!app.inspected_file.as_ref().unwrap().editable);
        assert!(
            app.inspected_file
                .as_ref()
                .unwrap()
                .read_only_reason
                .as_deref()
                .is_some_and(|r| r.contains("Symlink"))
        );
    }

    // 6. allow_sidebar_file_edits == false disables editing
    let _ = app.update(Message::ToggleAllowSidebarFileEdits);
    assert!(!app.allow_sidebar_file_edits);
    let _ = app.update(Message::InspectFilePath(valid_file));
    assert!(!app.inspected_file.as_ref().unwrap().editable);
    assert!(!app.save_inspected_file(false));
}

#[test]
fn right_sidebar_external_conflict_reload_and_overwrite() {
    let tmp = TempDir::new("ru-conflict");
    let proj_dir = tmp.path().join("proj");
    fs::create_dir_all(&proj_dir).unwrap();
    let cfg_file = proj_dir.join("AGENTS.md");
    fs::write(&cfg_file, "# v1\n").unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Proj",
        proj_dir.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    let _ = app.update(Message::InspectFilePath(cfg_file.clone()));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# in-editor-v2\n");
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    // Simulate external tool editing the file on disk
    fs::write(&cfg_file, "# external-v2\n").unwrap();

    // Normal save triggers external_conflict without clobbering external disk change
    let _ = app.update(Message::SaveInspectedFile);
    assert!(app.inspected_file.as_ref().unwrap().external_conflict);
    assert_eq!(fs::read_to_string(&cfg_file).unwrap(), "# external-v2\n");

    // Reload from disk clears conflict and loads external content
    let _ = app.update(Message::ReloadInspectedFileFromDisk);
    let reloaded = app.inspected_file.as_ref().unwrap();
    assert!(!reloaded.external_conflict);
    assert!(!reloaded.dirty);
    assert_eq!(reloaded.content.text(), "# external-v2\n");

    // Re-trigger conflict, then OverwriteExternalChange succeeds
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# cockpit-overwrite-v3\n");
    fs::write(&cfg_file, "# external-v3\n").unwrap();
    let _ = app.update(Message::SaveInspectedFile);
    assert!(app.inspected_file.as_ref().unwrap().external_conflict);

    let _ = app.update(Message::OverwriteExternalChange);
    let after_overwrite = app.inspected_file.as_ref().unwrap();
    assert!(!after_overwrite.external_conflict);
    assert!(!after_overwrite.dirty);
    assert_eq!(
        fs::read_to_string(&cfg_file).unwrap(),
        "# cockpit-overwrite-v3\n"
    );
}

#[test]
fn dirty_state_navigation_guard_blocks_all_destructive_paths_and_supports_cancel_discard_save() {
    let tmp = TempDir::new("dirty-guard");
    let p1 = tmp.path().join("p1");
    let p2 = tmp.path().join("p2");
    fs::create_dir_all(&p1).unwrap();
    fs::create_dir_all(&p2).unwrap();
    let f1 = p1.join("AGENTS.md");
    let f2 = p1.join("README.md");
    fs::write(&f1, "# f1 original\n").unwrap();
    fs::write(&f2, "# f2 original\n").unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "P1",
        p1.to_string_lossy().into_owned(),
        false,
    ));
    app.projects.push(ProjectEntry::new(
        "P2",
        p2.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    let _ = app.update(Message::InspectFilePath(f1.clone()));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# f1 dirty\n");
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    // Every guarded navigation path sets pending_inspector_nav without losing f1 edits:
    let guarded_actions = vec![
        (
            Message::InspectFilePath(f2.clone()),
            PendingInspectorNav::InspectTarget(InspectedTarget::FilePath(f2.clone())),
        ),
        (
            Message::BackToRightHome,
            PendingInspectorNav::BackToRightHome,
        ),
        (Message::CloseInspector, PendingInspectorNav::CloseInspector),
        (Message::DismissTop, PendingInspectorNav::CloseInspector),
        (
            Message::ToggleRightSidebar,
            PendingInspectorNav::CloseRightSidebar,
        ),
        (
            Message::SelectProject(1),
            PendingInspectorNav::SelectProject(1),
        ),
        (
            Message::SetActiveProject(1),
            PendingInspectorNav::SetActiveProject(1),
        ),
        (
            Message::ConfirmDeleteProject(0),
            PendingInspectorNav::ConfirmDeleteProject(0),
        ),
    ];

    for (msg, expected_pending) in guarded_actions {
        let _ = app.update(msg);
        assert_eq!(
            app.pending_inspector_nav.as_ref(),
            Some(&expected_pending),
            "expected dirty guard for {expected_pending:?}"
        );
        assert!(app.right_sidebar_open);
        assert_eq!(app.active_project_idx, 0);
        assert_eq!(app.projects.len(), 2);
        assert_eq!(
            app.inspected_file.as_ref().unwrap().content.text(),
            "# f1 dirty\n"
        );

        let _ = app.update(Message::CancelPendingNav);
        assert!(app.pending_inspector_nav.is_none());
    }

    // Discard Changes executes pending nav without writing dirty text to disk
    let _ = app.update(Message::InspectFilePath(f2.clone()));
    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    assert_eq!(fs::read_to_string(&f1).unwrap(), "# f1 original\n");
    assert_eq!(
        app.inspected_file.as_ref().map(|f| f.path.clone()),
        Some(f2.clone())
    );

    // Save & Continue atomically writes edits and then executes pending nav (e.g. BackToRightHome)
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# f2 saved via guard\n");
    let _ = app.update(Message::BackToRightHome);
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::BackToRightHome)
    );
    let _ = app.update(Message::ConfirmPendingSaveAndContinue);
    assert_eq!(fs::read_to_string(&f2).unwrap(), "# f2 saved via guard\n");
    assert!(app.inspected_id.is_none());
    assert!(app.inspected_file.is_none());
    assert!(app.pending_inspector_nav.is_none());
}

#[test]
fn settings_backward_compatible_deserialization_roundtrip_and_project_budget_isolation() {
    let tmp = TempDir::new("settings");
    let cfg_path = tmp.path().join("config/cockpit.toml");
    fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();

    // 1. Legacy TOML omitting Milestone 3 fields deserializes with spec defaults.
    let legacy_toml = r#"
schema_version = 1
active_project_idx = 0
sidebar_collapsed = false
default_mode = "team-committed"
prompt_tier1 = true
include_tier3 = false
conflict_ask = true
default_budget_limit = 25000
"#;
    fs::write(&cfg_path, legacy_toml).unwrap();
    let parsed: CockpitConfig = config::load_config(&cfg_path).expect("legacy config loads");
    assert!(parsed.right_sidebar_open);
    assert!(!parsed.right_sidebar_expanded);
    assert_eq!(parsed.default_platform, PlatformTarget::Antigravity);
    assert!(parsed.validate_skill_on_save);
    assert!(parsed.allow_sidebar_file_edits);

    // 2. Boot from legacy config, mutate settings + create project with default_platform = Cursor,
    //    pin & manage member folders, and verify roundtrip persistence.
    let cache_root = tmp.path().join("cache");
    fs::create_dir_all(&cache_root).unwrap();
    let mut app = Cockpit::boot_with_paths(Some(cfg_path.clone()), Some(cache_root.clone()));

    let _ = app.update(Message::SetDefaultPlatform(PlatformTarget::Cursor));
    let _ = app.update(Message::ToggleRightSidebarDefault);
    let _ = app.update(Message::ToggleRightSidebarExpandedDefault);
    let _ = app.update(Message::ToggleValidateSkillOnSave);
    let _ = app.update(Message::ToggleAllowSidebarFileEdits);

    let new_proj_dir = tmp.path().join("cursor-proj");
    let member_dir = new_proj_dir.join("crates/api");
    fs::create_dir_all(&member_dir).unwrap();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        new_proj_dir.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    assert_eq!(app.projects.len(), 1);
    assert_eq!(app.projects[0].target_platform, PlatformTarget::Cursor);

    let _ = app.update(Message::TogglePinProject(0));
    assert!(app.projects[0].pinned);

    let _ = app.update(Message::MemberInputChanged(
        member_dir.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddMemberFolder);
    assert_eq!(app.projects[0].member_folders.len(), 1);

    // Per-project budget change must NOT mutate global default_budget_limit.
    let _ = app.update(Message::ProjectBudgetLimitChanged(0, String::from("12000")));
    assert_eq!(app.projects[0].budget_limit, 12_000);
    assert_eq!(app.budget_limit_input, "25000");

    // Reboot from persisted config and verify every field survived roundtrip.
    let rebooted = Cockpit::boot_with_paths(Some(cfg_path), Some(cache_root));
    assert!(!rebooted.right_sidebar_open);
    assert!(rebooted.right_sidebar_expanded);
    assert_eq!(rebooted.default_platform, PlatformTarget::Cursor);
    assert!(!rebooted.validate_skill_on_save);
    assert!(!rebooted.allow_sidebar_file_edits);
    assert_eq!(rebooted.budget_limit_input, "25000");
    assert_eq!(rebooted.projects.len(), 1);
    assert!(rebooted.projects[0].pinned);
    assert_eq!(rebooted.projects[0].budget_limit, 12_000);
    assert_eq!(rebooted.projects[0].member_folders.len(), 1);
    assert_eq!(rebooted.projects[0].target_platform, PlatformTarget::Cursor);

    // Remove member folder
    let mut after_rm = rebooted;
    let _ = after_rm.update(Message::RemoveMemberFolder(0));
    assert!(after_rm.projects[0].member_folders.is_empty());
    assert_eq!(after_rm.default_mode, InjectionMode::TeamCommitted);
}

#[test]
fn view_smoke_check_renders_right_home_ru_read_edit_and_all_settings_sections() {
    let tmp = TempDir::new("view-smoke");
    let proj_dir = tmp.path().join("proj");
    let skill_path = write_skill(&proj_dir, "smoke-skill", "Smoke body");

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Smoke Project",
        proj_dir.to_string_lossy().into_owned(),
        true,
    ));
    app.active_project_idx = 0;
    app.refresh_active_project_inventory();

    // 1. Right Sidebar Home (`inspected_id = None`) across main views
    for view_kind in [
        MainView::PluginsCatalog,
        MainView::ProjectOverview,
        MainView::ProjectInjected,
        MainView::DiffAndSync,
    ] {
        app.view = view_kind;
        let _ = views::root_view(&app);
    }

    // 2. RU Inspector Read mode & Edit mode
    let _ = app.update(Message::InspectFilePath(skill_path));
    let _ = views::root_view(&app);
    let _ = app.update(Message::ToggleEditMode);
    let _ = views::root_view(&app);

    // 3. All populated Settings sections
    for section in [
        SettingsSection::General,
        SettingsSection::Defaults,
        SettingsSection::Permissions,
        SettingsSection::TokenLimits,
        SettingsSection::GitCache,
        SettingsSection::Project(0),
    ] {
        app.overlay = OverlayModal::Settings(section);
        let _ = views::root_view(&app);
    }

    // Sanity check ComponentKind imported cleanly
    assert_eq!(ComponentKind::Skill, ComponentKind::Skill);
}

#[test]
fn boundary_symlinked_parent_dir_left_sidebar_discard_and_malformed_legacy_toml() {
    let tmp = TempDir::new("cockpit-boundary");
    let p1 = tmp.path().join("p1");
    let p2 = tmp.path().join("p2");
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&p1).unwrap();
    fs::create_dir_all(&p2).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let f1 = p1.join("AGENTS.md");
    let f2 = write_skill(&p2, "p2-skill", "P2 body");
    fs::write(&f1, "# p1\n").unwrap();
    let outside_secret = outside.join("secret.md");
    fs::write(&outside_secret, "TOP SECRET\n").unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "P1",
        p1.to_string_lossy().into_owned(),
        true,
    ));
    app.projects.push(ProjectEntry::new(
        "P2",
        p2.to_string_lossy().into_owned(),
        true,
    ));
    app.active_project_idx = 0;

    // 1. Symlinked parent directory escaping project root cannot be edited.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, p1.join("linked_dir")).unwrap();
        let escaped = p1.join("linked_dir/secret.md");
        let _ = app.update(Message::InspectFilePath(escaped));
        assert!(!app.inspected_file.as_ref().unwrap().editable);
        assert!(!app.save_inspected_file(false));
    }

    // 2. Switching active_project_idx while dirty via left-sidebar child click + ConfirmDiscard.
    let _ = app.update(Message::InspectFilePath(f1.clone()));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# dirty p1\n");
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    let _ = app.update(Message::OpenProjectSidebarItem {
        project_idx: 1,
        target: InspectedTarget::FilePath(f2.clone()),
    });
    assert_eq!(app.active_project_idx, 0);
    assert!(matches!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::OpenProjectItem { project_idx: 1, .. })
    ));

    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    assert_eq!(app.active_project_idx, 1);
    assert_eq!(
        app.inspected_file.as_ref().map(|f| f.path.clone()),
        Some(f2)
    );
    assert_eq!(fs::read_to_string(&f1).unwrap(), "# p1\n");

    // 3. Malformed TOML and partial legacy cockpit.toml boot safely without panic.
    let bad_cfg = tmp.path().join("bad/cockpit.toml");
    fs::create_dir_all(bad_cfg.parent().unwrap()).unwrap();
    fs::write(&bad_cfg, "schema_version = [unclosed\n").unwrap();
    assert!(config::load_config(&bad_cfg).is_none());
    let booted_bad = Cockpit::boot_with_paths(Some(bad_cfg), Some(tmp.path().join("cache-bad")));
    assert!(booted_bad.projects.is_empty());
    assert!(booted_bad.right_sidebar_open);

    let partial_cfg = tmp.path().join("partial/cockpit.toml");
    fs::create_dir_all(partial_cfg.parent().unwrap()).unwrap();
    fs::write(&partial_cfg, "schema_version = 1\n").unwrap();
    let parsed_partial = config::load_config(&partial_cfg).expect("minimal v1 config loads");
    assert!(parsed_partial.right_sidebar_open);
    assert_eq!(parsed_partial.default_platform, PlatformTarget::Antigravity);
    assert!(parsed_partial.validate_skill_on_save);
    assert!(parsed_partial.allow_sidebar_file_edits);
}

#[test]
fn regression_right_search_rejects_relative_path_traversal_outside_project() {
    let tmp = TempDir::new("right-search-traversal");
    let proj_dir = tmp.path().join("proj");
    let outside_dir = tmp.path().join("outside");
    fs::create_dir_all(&proj_dir).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();
    let secret = outside_dir.join("secret.txt");
    fs::write(&secret, "SECRET_OUTSIDE_PROJECT\n").unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Proj",
        proj_dir.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    let _ = app.update(Message::RightSearchChanged(String::from(
        "../outside/secret.txt",
    )));
    let _ = app.update(Message::SubmitRightSearch);

    assert!(
        app.inspected_file.is_none(),
        "relative path traversal `../outside/secret.txt` in Right Sidebar search must not open files outside project root, opened: {:?}",
        app.inspected_file.as_ref().map(|f| &f.path)
    );
}

#[test]
fn regression_open_settings_project_and_create_project_guard_dirty_editor() {
    let tmp = TempDir::new("dirty-settings-switch");
    let p1 = tmp.path().join("p1");
    let p2 = tmp.path().join("p2");
    let p3 = tmp.path().join("p3");
    fs::create_dir_all(&p1).unwrap();
    fs::create_dir_all(&p2).unwrap();
    fs::create_dir_all(&p3).unwrap();
    let f1 = p1.join("AGENTS.md");
    fs::write(&f1, "# original\n").unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "P1",
        p1.to_string_lossy().into_owned(),
        false,
    ));
    app.projects.push(ProjectEntry::new(
        "P2",
        p2.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    let _ = app.update(Message::InspectFilePath(f1.clone()));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# unsaved edit in p1\n");
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    // Switching active_project_idx via Settings -> Project(1) must NOT silently strand dirty p1 file.
    let _ = app.update(Message::OpenSettings(SettingsSection::Project(1)));
    assert_eq!(
        app.active_project_idx, 0,
        "switching active_project_idx via OpenSettings(Project(1)) while dirty must be guarded"
    );
    assert!(
        app.pending_inspector_nav.is_some(),
        "expected dirty guard prompt before switching active_project_idx"
    );

    // Creating a new project while dirty must also not strand dirty p1 file as unsaveable.
    let _ = app.update(Message::CancelPendingNav);
    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        p3.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);
    assert_eq!(
        app.active_project_idx, 0,
        "ConfirmCreateProject while dirty must not strand p1's unsaved file under another project"
    );
}

#[test]
fn regression_refresh_disk_sync_cache_detects_owned_config_key_drift() {
    use crate::state::ComponentSyncState;

    let tmp = TempDir::new("config-key-drift");
    let proj_dir = tmp.path().join("proj");
    fs::create_dir_all(&proj_dir).unwrap();

    let mcp_value = r#"{"command":"npx","args":["-y","demo"]}"#;
    let expected_hash =
        pa_core::canonical_value_hash(pa_core::ConfigFormat::Json, mcp_value).unwrap();
    fs::write(
        proj_dir.join(".mcp.json"),
        format!("{{\n  \"mcpServers\": {{\n    \"demo\": {mcp_value}\n  }}\n}}\n"),
    )
    .unwrap();

    let mut lock = load_lockfile(&proj_dir).unwrap();
    lock.entries.insert(
        "demo".to_string(),
        pa_core::LockEntry {
            component_id: "demo".to_string(),
            source_id: "local".to_string(),
            source_url: String::new(),
            commit_sha: None,
            content_hash: expected_hash.clone(),
            risk_tier: pa_core::RiskTier::Tier2Runtime,
            emitted_files: Default::default(),
            owned_config_keys: [(
                String::from(".mcp.json"),
                vec![pa_core::OwnedKeyEntry {
                    key_path: String::from("/mcpServers/demo"),
                    value_hash: expected_hash,
                }],
            )]
            .into_iter()
            .collect(),
            origin: None,
        },
    );
    pa_core::save_lockfile(&proj_dir, &lock).unwrap();

    let mut app = boot_isolated(tmp.path());
    let mut proj = ProjectEntry::new("Proj", proj_dir.to_string_lossy().into_owned(), false);
    proj.target_platform = PlatformTarget::ClaudeCode;
    proj.selected_ids.insert(String::from("local::demo"));
    proj.refresh_disk_sync_cache();
    app.projects.push(proj);
    app.active_project_idx = 0;

    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "demo",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Synced
    );

    // Externally edit `.mcp.json` on disk -> refresh_disk_sync_cache must detect drift.
    fs::write(
        proj_dir.join(".mcp.json"),
        r#"{"mcpServers":{"demo":{"command":"bunx","args":["-y","demo"]}}}"#,
    )
    .unwrap();
    app.projects[0].refresh_disk_sync_cache();

    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "demo",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Conflict,
        "refresh_disk_sync_cache must detect owned_config_keys drift in .mcp.json"
    );
}

#[test]
fn regression_confirm_pending_discard_reloads_close_right_sidebar_and_clears_cross_project() {
    let tmp = TempDir::new("discard-reload-clear");
    let p0 = tmp.path().join("proj-0");
    let p1 = tmp.path().join("proj-1");
    fs::create_dir_all(&p0).unwrap();
    fs::create_dir_all(&p1).unwrap();

    let f0 = p0.join("AGENTS.md");
    fs::write(&f0, "# original disk content\n").unwrap();
    write_skill(&p1, "p1-skill", "P1 body");

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Project 0",
        p0.to_string_lossy().into_owned(),
        false,
    ));
    app.projects.push(ProjectEntry::new(
        "Project 1",
        p1.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    // 1. Dirty edit -> ToggleRightSidebar (CloseRightSidebar) -> ConfirmPendingDiscardAndContinue
    //    -> re-open right sidebar and confirm original disk text was reloaded.
    let _ = app.update(Message::InspectFilePath(f0.clone()));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# unsaved discarded text\n");
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    let _ = app.update(Message::ToggleRightSidebar);
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::CloseRightSidebar)
    );
    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    assert!(!app.right_sidebar_open);
    assert!(app.pending_inspector_nav.is_none());

    let _ = app.update(Message::ToggleRightSidebar);
    assert!(app.right_sidebar_open);
    let reloaded = app
        .inspected_file
        .as_ref()
        .expect("inspected file remains open after reopening right sidebar");
    assert!(!reloaded.dirty);
    assert_eq!(reloaded.content.text(), "# original disk content\n");

    // 2. Dirty edit in Project 0 -> SelectProject(1) -> ConfirmPendingDiscardAndContinue
    //    -> active_project_idx == 1 and inspected_file/inspected_id are cleared.
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# unsaved cross-project text\n");
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    let _ = app.update(Message::SelectProject(1));
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::SelectProject(1))
    );
    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    assert_eq!(app.active_project_idx, 1);
    assert!(app.inspected_file.is_none());
    assert!(app.inspected_id.is_none());
}

#[test]
fn large_pack_grouping_budget_guard_and_dependency_recommendations() {
    let tmp = TempDir::new("large-pack-group-deps");
    let src_root = tmp.path().join("mega-src");
    let project_root = tmp.path().join("project");
    fs::create_dir_all(&project_root).unwrap();

    // Marketplace catalog with sub-plugin pack-alpha containing two skills (one referencing the other)
    // and one Tier 1 hook.
    fs::create_dir_all(src_root.join(".claude-plugin")).unwrap();
    fs::write(
        src_root.join(".claude-plugin/marketplace.json"),
        r#"{
  "name": "mega-pack",
  "plugins": [
    {"name": "pack-alpha", "source": "./plugins/alpha"}
  ]
}"#,
    )
    .unwrap();
    fs::create_dir_all(src_root.join("plugins/alpha/skills/base-skill")).unwrap();
    fs::write(
        src_root.join("plugins/alpha/skills/base-skill/SKILL.md"),
        format!(
            "---\nname: base-skill\ndescription: Base helper\n---\n{}\n",
            "word ".repeat(200)
        ),
    )
    .unwrap();
    fs::create_dir_all(src_root.join("plugins/alpha/skills/top-skill")).unwrap();
    fs::write(
        src_root.join("plugins/alpha/skills/top-skill/SKILL.md"),
        "---\nname: top-skill\ndescription: Top skill\ndepends_on:\n  - base-skill\n---\nCalls base-skill.\n",
    )
    .unwrap();
    fs::create_dir_all(src_root.join("plugins/alpha/hooks")).unwrap();
    fs::write(
        src_root.join("plugins/alpha/hooks/check.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo ok"}]}]}}"#,
    )
    .unwrap();

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![config::SourceConfig {
        id: "mega".into(),
        provider: pa_core::ProviderKind::Local,
        location: src_root.to_string_lossy().into_owned(),
        git_ref: None,
        pinned_sha: None,
        enabled: true,
    }];
    app.reload_source_index();
    let mut project = ProjectEntry::new(
        "Large Pack Proj",
        project_root.to_string_lossy().into_owned(),
        false,
    );
    project.target_platform = PlatformTarget::ClaudeCode;
    project.budget_limit = 50; // intentionally low to trigger over-budget warning
    app.projects.push(project);
    app.active_project_idx = 0;

    let groups = app.multi_component_plugins();
    assert!(
        groups
            .iter()
            .any(|(k, items)| k == "mega::pack-alpha" && items.len() == 3)
    );

    // Request staging the whole group opens GroupStageConfirm with over-budget & Tier 1 info
    let _ = app.update(Message::RequestStageGroup("mega::pack-alpha".into()));
    match &app.overlay {
        OverlayModal::GroupStageConfirm(preview) => {
            assert_eq!(preview.candidate_keys.len(), 3);
            assert!(preview.over_budget);
            assert!(preview.incremental_tokens > 50);
            assert!(
                preview
                    .tier1_or_higher_ids
                    .contains(&"hook:check".to_string())
            );
        }
        other => panic!("expected GroupStageConfirm, got {other:?}"),
    }
    let _ = views::root_view(&app);

    let _ = app.update(Message::ConfirmStageGroup("mega::pack-alpha".into()));
    assert_eq!(app.active_project().unwrap().selected_ids.len(), 3);

    // Clear and test single-skill staging -> dependency-closure recommendation banner
    app.active_project_mut().unwrap().selected_ids.clear();
    let _ = app.update(Message::RequestToggleComponent("mega::top-skill".into()));
    let rec = app
        .pending_dep_recommendations
        .as_ref()
        .expect("should recommend base-skill");
    assert_eq!(rec.root_id, "top-skill");
    assert!(rec.missing_deps.iter().any(|(_, id, _)| id == "base-skill"));
    assert!(rec.incremental_tokens > 0);
    assert!(rec.over_budget);
    let _ = views::root_view(&app);

    let _ = app.update(Message::StageRecommendedDependencies);
    assert!(app.pending_dep_recommendations.is_none());
    assert!(
        app.active_project()
            .unwrap()
            .selected_ids
            .contains("mega::base-skill")
    );
}

#[test]
fn cross_source_slug_collision_guard_and_tier1_hook_coexistence() {
    let tmp = TempDir::new("cross-source-hooks");
    let src_a = tmp.path().join("src-a");
    let src_b = tmp.path().join("src-b");
    let project_root = tmp.path().join("project");
    fs::create_dir_all(src_a.join("hooks")).unwrap();
    fs::create_dir_all(src_b.join("hooks")).unwrap();
    fs::create_dir_all(&project_root).unwrap();

    fs::write(
        src_a.join("hooks/pre-check.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo from-a"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        src_b.join("hooks/pre-check.json"),
        r#"{"hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"echo from-b"}]}]}}"#,
    )
    .unwrap();

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![
        config::SourceConfig {
            id: "alpha".into(),
            provider: pa_core::ProviderKind::Local,
            location: src_a.to_string_lossy().into_owned(),
            git_ref: None,
            pinned_sha: None,
            enabled: true,
        },
        config::SourceConfig {
            id: "beta".into(),
            provider: pa_core::ProviderKind::Local,
            location: src_b.to_string_lossy().into_owned(),
            git_ref: None,
            pinned_sha: None,
            enabled: true,
        },
    ];
    app.reload_source_index();
    let mut project = ProjectEntry::new(
        "Hook Proj",
        project_root.to_string_lossy().into_owned(),
        false,
    );
    project.target_platform = PlatformTarget::ClaudeCode;
    project.injection_mode = InjectionMode::TeamCommitted;
    app.projects.push(project);
    app.active_project_idx = 0;

    // Both Tier 1 hooks require explicit approval before staging
    let _ = app.update(Message::RequestToggleComponent(
        "alpha::hook:pre-check".into(),
    ));
    assert!(matches!(app.overlay, OverlayModal::Tier1Approval(_)));
    let _ = app.update(Message::ApproveTier1("alpha::hook:pre-check".into()));

    let _ = app.update(Message::RequestToggleComponent(
        "beta::hook:pre-check".into(),
    ));
    assert!(matches!(app.overlay, OverlayModal::Tier1Approval(_)));
    let _ = app.update(Message::ApproveTier1("beta::hook:pre-check".into()));

    let collisions = app.active_cross_source_collisions();
    assert_eq!(collisions.len(), 1);
    assert_eq!(collisions[0].kind, ComponentKind::Hook);
    assert_eq!(collisions[0].slug, "hook:pre-check");

    // Default FailOnCollision refuses sync without touching disk
    app.run_injection(false);
    assert!(app.status_is_error);
    assert!(!project_root.join(".claude/settings.json").exists());

    // Render diff view with collision banner
    app.view = MainView::DiffAndSync;
    let _ = views::root_view(&app);

    // Enable source-ID prefix namespacing and apply sync
    let _ = app.update(Message::ToggleNamespaceCollidingSlugs);
    assert!(app.namespace_colliding_slugs);
    app.run_injection(false);
    assert!(!app.status_is_error, "sync failed: {}", app.status_message);

    // Both hooks coexist safely inside .claude/settings.json with owned keys in lock.json
    let settings = fs::read_to_string(project_root.join(".claude/settings.json")).unwrap();
    assert!(settings.contains("from-a"));
    assert!(settings.contains("from-b"));
    let lock = load_lockfile(&project_root).unwrap();
    assert!(lock.entries.contains_key("alpha--hook:pre-check"));
    assert!(lock.entries.contains_key("beta--hook:pre-check"));
}

#[test]
fn mcp_gateway_strategy_emits_config_only_preserves_user_mcp_and_persists_settings() {
    let tmp = TempDir::new("mcp-gateway");
    let src_root = tmp.path().join("src-pack");
    let proj_claude = tmp.path().join("proj-claude");
    let proj_codex = tmp.path().join("proj-codex");
    fs::create_dir_all(src_root.join("skills/heavy-a")).unwrap();
    fs::create_dir_all(src_root.join("skills/heavy-b")).unwrap();
    fs::create_dir_all(&proj_claude).unwrap();
    fs::create_dir_all(proj_codex.join(".codex")).unwrap();

    let filler = "Detailed engineering instruction line for token savings preview.\n".repeat(40);
    fs::write(
        src_root.join("skills/heavy-a/SKILL.md"),
        format!("---\nname: heavy-a\ndescription: Heavy skill A.\n---\n\n{filler}"),
    )
    .unwrap();
    fs::write(
        src_root.join("skills/heavy-b/SKILL.md"),
        format!("---\nname: heavy-b\ndescription: Heavy skill B.\n---\n\n{filler}"),
    )
    .unwrap();

    // Pre-existing user MCP configs
    fs::write(
        proj_claude.join(".mcp.json"),
        r#"{"mcpServers":{"user-tool":{"command":"npx","args":["-y","user-mcp"]}}}"#,
    )
    .unwrap();
    fs::write(
        proj_codex.join(".codex/config.toml"),
        "[mcp_servers.user_tool]\ncommand = \"uvx\"\nargs = [\"user-tool\"]\n",
    )
    .unwrap();

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![crate::config::SourceConfig {
        id: "pack".into(),
        provider: ProviderKind::Local,
        location: src_root.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_source_index();

    let mut p_claude = ProjectEntry::new(
        "Claude Proj",
        proj_claude.to_string_lossy().into_owned(),
        false,
    );
    p_claude.target_platform = PlatformTarget::ClaudeCode;
    p_claude.injection_mode = InjectionMode::TeamCommitted;
    p_claude.selected_ids.insert("pack::heavy-a".into());
    p_claude.selected_ids.insert("pack::heavy-b".into());
    app.projects.push(p_claude);

    let mut p_codex = ProjectEntry::new(
        "Codex Proj",
        proj_codex.to_string_lossy().into_owned(),
        false,
    );
    p_codex.target_platform = PlatformTarget::Codex;
    p_codex.injection_mode = InjectionMode::TeamCommitted;
    p_codex.selected_ids.insert("pack::heavy-a".into());
    app.projects.push(p_codex);

    app.active_project_idx = 0;

    // Verify toggles persist across CockpitConfig save/load
    let _ = app.update(Message::ToggleDefaultMcpGateway);
    let _ = app.update(Message::ToggleProjectMcpGateway(0));
    let _ = app.update(Message::ToggleProjectMcpGateway(1));
    assert_eq!(app.default_strategy, InjectionStrategy::McpGateway);
    assert_eq!(
        app.projects[0].injection_strategy,
        InjectionStrategy::McpGateway
    );
    let cfg_path = app.config_path.clone().unwrap();
    let reloaded = config::load_config(&cfg_path).expect("reloaded config");
    assert_eq!(reloaded.default_strategy, InjectionStrategy::McpGateway);
    assert_eq!(
        reloaded.projects[0].injection_strategy,
        InjectionStrategy::McpGateway
    );

    // Verify Copy-vs-Gateway savings preview shows positive savings
    let savings = app.active_gateway_savings_preview();
    assert_eq!(savings.skill_count, 2);
    assert!(savings.saved_tokens > 0);
    assert!(savings.savings_percent > 0);

    // Verify Project Overview renders cleanly with preview banner
    app.view = MainView::ProjectOverview;
    let _ = views::root_view(&app);

    // Apply sync for Claude Code: config only, zero copied skill files, user MCP preserved
    app.run_injection(false);
    assert!(
        !app.status_is_error,
        "claude sync failed: {}",
        app.status_message
    );
    assert!(!proj_claude.join(".claude/skills").exists());
    let claude_mcp = fs::read_to_string(proj_claude.join(".mcp.json")).unwrap();
    assert!(claude_mcp.contains("user-tool"));
    assert!(claude_mcp.contains("plugin-agent-gateway"));
    assert!(claude_mcp.contains("mcp-gateway"));
    assert!(claude_mcp.contains("--root"));

    // Apply sync for Codex: config only, zero copied skill files, user MCP preserved
    app.active_project_idx = 1;
    app.run_injection(false);
    assert!(
        !app.status_is_error,
        "codex sync failed: {}",
        app.status_message
    );
    assert!(!proj_codex.join(".codex/skills").exists());
    let codex_cfg = fs::read_to_string(proj_codex.join(".codex/config.toml")).unwrap();
    assert!(codex_cfg.contains("user_tool"));
    assert!(codex_cfg.contains("plugin-agent-gateway"));
    assert!(codex_cfg.contains("mcp-gateway"));
}

#[test]
fn gateway_sync_rejects_native_only_skill_without_writing_configuration() {
    let tmp = TempDir::new("native-operator");
    let src = tmp.path().join("source");
    let target = tmp.path().join("project");
    fs::create_dir(&target).unwrap();
    let path = write_skill(&src, "plan-plugin", "placeholder");
    fs::write(
        path,
        include_str!("../../../plugins/plugin-agent/skills/plan-plugin/SKILL.md"),
    )
    .unwrap();
    let mut app = boot_isolated(tmp.path());
    app.sources = vec![SourceConfig {
        id: "local".into(),
        provider: ProviderKind::Local,
        location: src.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();
    let mut project = ProjectEntry::new("Native", target.to_string_lossy().into_owned(), false);
    project.target_platform = PlatformTarget::ClaudeCode;
    project.injection_strategy = InjectionStrategy::McpGateway;
    app.projects.push(project);
    app.active_project_idx = 0;
    app.toggle_component_unchecked(&make_selection_key("local", "plan-plugin"));
    app.run_injection(false);
    assert!(
        app.status_is_error && app.status_message.contains("native delivery"),
        "{}",
        app.status_message
    );
    assert!(!target.join(".mcp.json").exists());
    assert!(!target.join(".plugin-agent/lock.json").exists());
}

#[test]
fn issue_126_mcp_gateway_sync_badge_collision_and_invalidation() {
    let tmp = TempDir::new("126-gw-badge");
    let src_dir = tmp.path().join("src");
    let proj_dir = tmp.path().join("proj");
    write_skill(&src_dir, "alpha", "Alpha skill for gateway");
    // Native skill with same name on disk should NOT trigger CatalogOverridesNative in McpGateway mode.
    write_skill(&proj_dir, "alpha", "Native alpha skill");

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    let mut proj = ProjectEntry::new("GW", proj_dir.to_string_lossy().into_owned(), false);
    proj.target_platform = PlatformTarget::ClaudeCode;
    proj.injection_strategy = InjectionStrategy::McpGateway;
    app.projects.push(proj);
    app.active_project_idx = 0;

    let key = make_selection_key("local", "alpha");
    app.toggle_component_unchecked(&key);
    assert_eq!(
        app.cached_component_sync_state(&app.projects[0], "local", "alpha"),
        ComponentSyncState::Staged
    );

    // Zero-file gateway skill should not emit CatalogOverridesNative against native skill.
    assert!(
        !app.projects[0]
            .cached_inventory
            .collisions
            .iter()
            .any(|c| c.component_id == "alpha"),
        "unexpected collision in McpGateway mode: {:?}",
        app.projects[0].cached_inventory.collisions
    );

    app.run_injection(false);
    assert!(!app.status_is_error, "{}", app.status_message);
    assert_eq!(
        app.cached_component_sync_state(&app.projects[0], "local", "alpha"),
        ComponentSyncState::Synced
    );
    assert_eq!(
        app.cached_project_staged_and_conflict_counts(&app.projects[0]),
        (0, 0)
    );

    // Toggling strategy clears reports and refreshes derived caches.
    let _ = app.update(Message::ToggleProjectMcpGateway(0));
    assert!(app.projects[0].last_report.is_none());
    assert!(app.projects[0].last_multi_report.is_none());
    assert_eq!(
        app.projects[0].injection_strategy,
        InjectionStrategy::ManagedCopy
    );
}

#[test]
fn issue_126_pending_diff_clears_after_apply_and_open_diff_view_removal_to_zero() {
    let tmp = TempDir::new("126-pending-diff");
    let src_dir = tmp.path().join("src");
    let proj_dir = tmp.path().join("proj");
    write_skill(&src_dir, "beta", "Beta body");
    fs::create_dir_all(&proj_dir).unwrap();

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    let proj = ProjectEntry::new("Proj", proj_dir.to_string_lossy().into_owned(), false);
    app.projects.push(proj);
    app.active_project_idx = 0;

    let key = make_selection_key("local", "beta");
    app.toggle_component_unchecked(&key);
    app.run_injection(true);
    let dry_run_flag = app.projects[0].last_multi_report.as_ref().unwrap().targets[0]
        .report
        .dry_run;
    assert!(dry_run_flag);

    // After Apply Sync, dry_run is false so Pending Diff count clears.
    app.run_injection(false);
    assert!(!app.status_is_error, "{}", app.status_message);
    let post_apply_dry_run = app.projects[0].last_multi_report.as_ref().unwrap().targets[0]
        .report
        .dry_run;
    assert!(!post_apply_dry_run);
    app.view = MainView::ProjectOverview;
    let _ = views::root_view(&app);

    // Clear selection while lockfile still has entry; OpenDiffView previews removal-to-zero.
    app.projects[0].selected_ids.clear();
    app.projects[0].last_multi_report = None;
    let _ = app.update(Message::OpenDiffView);
    assert_eq!(app.view, MainView::DiffAndSync);
    let mr = app.projects[0]
        .last_multi_report
        .as_ref()
        .expect("OpenDiffView should run removal-to-zero dry-run preview");
    assert!(mr.targets[0].report.dry_run);
    assert!(!mr.targets[0].report.removed_files.is_empty());
}

#[test]
fn issue_126_delete_project_at_decrements_active_idx_and_clears_pending_deps() {
    let tmp = TempDir::new("126-del-idx");
    let p0 = tmp.path().join("p0");
    let p1 = tmp.path().join("p1");
    fs::create_dir_all(&p0).unwrap();
    fs::create_dir_all(&p1).unwrap();

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "First",
        p0.to_string_lossy().into_owned(),
        false,
    ));
    app.projects.push(ProjectEntry::new(
        "Second",
        p1.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 1;
    app.pending_dep_recommendations = Some(crate::state::DependencyRecommendation {
        root_key: String::from("local::a"),
        root_id: String::from("a"),
        missing_deps: vec![(String::from("local::b"), String::from("b"), 100)],
        incremental_tokens: 100,
        projected_total_tokens: 100,
        budget_limit: 20_000,
        over_budget: false,
    });

    let _ = app.update(Message::ConfirmDeleteProject(0));
    assert_eq!(app.projects.len(), 1);
    assert_eq!(app.active_project_idx, 0);
    assert_eq!(app.active_project().unwrap().name, "Second");
    assert!(app.pending_dep_recommendations.is_none());
}

#[test]
fn issue_126_recursive_detach_and_composite_standalone_skill_identity() {
    let tmp = TempDir::new("126-standalone");
    let src_a = tmp.path().join("src-a");
    let src_b = tmp.path().join("src-b");
    let skill_a = write_skill(&src_a, "shared-skill", "From A");
    let dir_a = skill_a.parent().unwrap();
    fs::create_dir_all(dir_a.join("references")).unwrap();
    fs::write(dir_a.join("references/guide.md"), "# Guide").unwrap();
    fs::create_dir_all(dir_a.join("scripts")).unwrap();
    fs::write(dir_a.join("scripts/run.sh"), "#!/bin/sh\necho ok\n").unwrap();
    fs::create_dir_all(dir_a.join(".git")).unwrap();
    fs::write(dir_a.join(".git/config"), "skip").unwrap();
    fs::create_dir_all(dir_a.join("__pycache__")).unwrap();
    fs::write(dir_a.join("__pycache__/x.pyc"), "skip").unwrap();
    fs::create_dir_all(dir_a.join("node_modules/pkg")).unwrap();
    fs::write(dir_a.join("node_modules/pkg/index.js"), "skip").unwrap();

    write_skill(&src_b, "shared-skill", "From B");

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![
        SourceConfig {
            id: String::from("src-a"),
            provider: ProviderKind::Local,
            location: src_a.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
        SourceConfig {
            id: String::from("src-b"),
            provider: ProviderKind::Local,
            location: src_b.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
    ];
    app.reload_all_sources();

    let _ = app.update(Message::SaveStandaloneSkill {
        key: make_selection_key("src-a", "shared-skill"),
        detach: false,
    });
    let _ = app.update(Message::SaveStandaloneSkill {
        key: make_selection_key("src-b", "shared-skill"),
        detach: false,
    });
    assert_eq!(app.standalone_skills.len(), 2);

    // Detach only src-a.
    let _ = app.update(Message::DetachStandaloneSkill {
        id: String::from("shared-skill"),
        source_id: String::from("src-a"),
    });
    let rec_a = app
        .standalone_skills
        .iter()
        .find(|r| r.source_id == "src-a")
        .unwrap();
    let rec_b = app
        .standalone_skills
        .iter()
        .find(|r| r.source_id == "src-b")
        .unwrap();
    assert!(rec_a.origin.is_detached());
    assert!(rec_b.origin.is_pinned());

    let detached_file = PathBuf::from(rec_a.local_path.as_ref().unwrap());
    assert!(detached_file.is_file());
    let detached_dir = detached_file.parent().unwrap();
    assert!(detached_dir.join("SKILL.md").is_file());
    assert!(detached_dir.join("references/guide.md").is_file());
    assert!(detached_dir.join("scripts/run.sh").is_file());
    assert!(!detached_dir.join(".git").exists());
    assert!(!detached_dir.join("__pycache__").exists());
    assert!(!detached_dir.join("node_modules").exists());

    // Remove only src-b.
    let _ = app.update(Message::RemoveStandaloneSkill {
        id: String::from("shared-skill"),
        source_id: String::from("src-b"),
    });
    assert_eq!(app.standalone_skills.len(), 1);
    assert_eq!(app.standalone_skills[0].source_id, "src-a");
}

#[test]
fn issue_126_dirty_editor_guards_sidebar_and_edit_toggle_and_preserves_exec_mode() {
    let tmp = TempDir::new("126-dirty-guard");
    let proj_dir = tmp.path().join("proj");
    let script_path = proj_dir.join("scripts/helper.sh");
    fs::create_dir_all(script_path.parent().unwrap()).unwrap();
    fs::write(&script_path, "#!/bin/sh\necho hi\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let mut app = boot_isolated(tmp.path());
    app.projects.push(ProjectEntry::new(
        "Demo",
        proj_dir.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;

    let _ = app.update(Message::InspectFilePath(script_path.clone()));
    assert!(app.inspected_file.as_ref().unwrap().markdown.is_none());
    let _ = app.update(Message::ToggleEditMode);
    // Non-edit action must not mark file dirty.
    let _ = app.update(Message::EditorAction(text_editor::Action::Move(
        text_editor::Motion::Right,
    )));
    assert!(!app.inspected_file.as_ref().unwrap().dirty);

    // Edit file so dirty == true.
    let _ = app.update(Message::EditorAction(text_editor::Action::Edit(
        text_editor::Edit::Insert('#'),
    )));
    assert!(app.inspected_file.as_ref().unwrap().dirty);

    // Guard ToggleRightSidebarDefault when closing right sidebar with dirty edits.
    let _ = app.update(Message::ToggleRightSidebarDefault);
    assert!(app.right_sidebar_open);
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::CloseRightSidebar)
    );
    app.pending_inspector_nav = None;

    // Guard ToggleAllowSidebarFileEdits when disabling edits with dirty buffer.
    let _ = app.update(Message::ToggleAllowSidebarFileEdits);
    assert!(app.allow_sidebar_file_edits);
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::DisableSidebarFileEdits)
    );

    // Saving preserves executable mode and clears reports.
    app.projects[0].last_report = Some(pa_core::InjectionReport {
        dry_run: true,
        plan: pa_core::SyncPlan {
            changes: Vec::new(),
        },
        written_files: Vec::new(),
        removed_files: Vec::new(),
        excluded_overlay_paths: Vec::new(),
        skipped_conflicts: Vec::new(),
        updated_lockfile: pa_core::ProjectLockfile::default(),
    });
    assert!(app.save_inspected_file(false));
    assert!(app.projects[0].last_report.is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&script_path).unwrap().permissions().mode();
        assert_ne!(mode & 0o111, 0, "expected +x mode preserved, got {mode:o}");
    }
}

#[test]
fn issue_126_generation_guarded_reloads_and_in_flight_git_fetches() {
    let tmp = TempDir::new("126-async-gen");
    let mut app = boot_isolated(tmp.path());
    app.reload_generation = 5;

    let stale = crate::state::SourceReloadOutcome {
        indices: Default::default(),
        roots: Default::default(),
        pinned_shas: Default::default(),
        total_items: 99,
        loaded_sources: 99,
    };
    app.status_message = String::from("keep-me");
    let _ = app.update(Message::SourcesReloaded {
        generation: 4,
        outcome: stale,
    });
    assert_eq!(app.status_message, "keep-me");

    // Duplicate concurrent Git fetch is blocked.
    app.in_flight_git_fetches.insert(String::from("ecc"));
    let _ = app.update(Message::FetchGitSource(String::from("ecc")));
    assert!(app.status_message.contains("Already fetching"));

    // Stale GitSourceFetched reply is discarded without touching busy state.
    app.git_fetch_generations.insert(String::from("ecc"), 2);
    let _ = app.update(Message::GitSourceFetched {
        source_id: String::from("ecc"),
        generation: 1,
        result: Err(String::from("stale error")),
    });
    assert!(app.in_flight_git_fetches.contains("ecc"));
    assert!(!app.status_message.contains("stale error"));
}

#[test]
fn issue_126_scoped_member_conflicts_overlay_prune_and_workspace_menu_close() {
    let tmp = TempDir::new("126-scoped-conflicts");
    let primary = tmp.path().join("primary");
    let external = tmp.path().join("external");
    write_skill(&primary, "same", "Primary copy");
    write_skill(&external, "same", "External copy");

    let mut proj = ProjectEntry::new("Multi", primary.to_string_lossy().into_owned(), false);
    let ext_str = external.to_string_lossy().into_owned();
    proj.member_folders.push(ext_str.clone());
    proj.overlay_hashes.insert(
        ext_str.clone(),
        [(
            String::from(".agents/skills/same/SKILL.md"),
            String::from("deadbeef"),
        )]
        .into_iter()
        .collect(),
    );
    proj.sync_state_cache.disk_conflicts.insert((
        primary.clone(),
        String::from(".agents/skills/same/SKILL.md"),
    ));
    proj.cached_disk_conflicts
        .insert(String::from(".agents/skills/same/SKILL.md"));

    let primary_entry = pa_core::NativeComponentEntry {
        id: String::from("same"),
        kind: ComponentKind::Skill,
        platform: Some(PlatformTarget::Antigravity),
        ownership: pa_core::ComponentOwnership::ManagedTeam,
        folder_role: pa_core::FolderRole::Primary,
        folder_root: primary.clone(),
        relative_path: String::from(".agents/skills/same/SKILL.md"),
        content_hash: String::from("deadbeef"),
        risk_tier: pa_core::RiskTier::Tier0Declarative,
        paths: Vec::new(),
        token_estimate: pa_core::TokenEstimate::default(),
    };
    let mut external_entry = primary_entry.clone();
    external_entry.folder_role = pa_core::FolderRole::ExternalTarget {
        root: external.clone(),
    };
    external_entry.folder_root = external.clone();

    assert!(crate::state::entry_has_conflict(&proj, &primary_entry));
    assert!(!crate::state::entry_has_conflict(&proj, &external_entry));

    let mut app = boot_isolated(tmp.path());
    app.projects.push(proj);
    app.active_project_idx = 0;

    // RemoveMemberFolder prunes removed folder's overlay_hashes.
    let _ = app.update(Message::RemoveMemberFolder(0));
    assert!(!app.projects[0].overlay_hashes.contains_key(&ext_str));

    // ToggleSidebar / ToggleRightSidebar close WorkspaceMenu.
    app.overlay = OverlayModal::WorkspaceMenu;
    let _ = app.update(Message::ToggleSidebar);
    assert_eq!(app.overlay, OverlayModal::None);
    app.overlay = OverlayModal::WorkspaceMenu;
    let _ = app.update(Message::ToggleRightSidebar);
    assert_eq!(app.overlay, OverlayModal::None);

    // Three+ sources render cleanly in PluginsInstalled.
    app.sources = vec![
        SourceConfig {
            id: String::from("s1"),
            provider: ProviderKind::Local,
            location: primary.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
        SourceConfig {
            id: String::from("s2"),
            provider: ProviderKind::Local,
            location: external.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
        SourceConfig {
            id: String::from("s3"),
            provider: ProviderKind::Git,
            location: String::from("https://github.com/example/third"),
            git_ref: Some(String::from("main")),
            enabled: true,
            pinned_sha: None,
        },
    ];
    app.view = MainView::PluginsInstalled;
    let _ = views::root_view(&app);
}

#[test]
fn issue_126_namespaced_slug_sync_state_and_stage_deps_remaining() {
    let tmp = TempDir::new("126-ns-deps");
    let src_a = tmp.path().join("src-a");
    let src_b = tmp.path().join("src-b");
    let proj_dir = tmp.path().join("proj");
    write_skill(&src_a, "dup", "Dup from A");
    write_skill(&src_b, "dup", "Dup from B");
    fs::create_dir_all(&proj_dir).unwrap();

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![
        SourceConfig {
            id: String::from("src-a"),
            provider: ProviderKind::Local,
            location: src_a.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
        SourceConfig {
            id: String::from("src-b"),
            provider: ProviderKind::Local,
            location: src_b.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
    ];
    app.reload_all_sources();
    app.projects.push(ProjectEntry::new(
        "NS",
        proj_dir.to_string_lossy().into_owned(),
        false,
    ));
    app.active_project_idx = 0;
    app.namespace_colliding_slugs = true;
    app.toggle_component_unchecked(&make_selection_key("src-a", "dup"));
    app.toggle_component_unchecked(&make_selection_key("src-b", "dup"));

    app.run_injection(false);
    assert!(!app.status_is_error, "{}", app.status_message);
    assert_eq!(
        app.cached_component_sync_state(&app.projects[0], "src-a", "dup"),
        ComponentSyncState::Synced
    );
    assert_eq!(
        app.cached_component_sync_state(&app.projects[0], "src-b", "dup"),
        ComponentSyncState::Synced
    );

    // StageRecommendedDependencies skips unsupported deps and preserves remaining deps on Tier 1 gate.
    write_skill(&src_a, "tier1-dep", "Tier 1 dep");
    fs::write(
        src_a.join(".agents/skills/tier1-dep/scripts.sh"),
        "#!/bin/sh\necho hi\n",
    )
    .unwrap();
    let idx_a = app.source_indices.get_mut("src-a").unwrap();
    idx_a.components.push(pa_adapters::DiscoveredComponent {
        id: String::from("tier1-dep"),
        source_id: String::from("src-a"),
        plugin_id: None,
        kind: ComponentKind::Skill,
        risk_tier: pa_core::RiskTier::Tier1Executable,
        relative_path: PathBuf::from(".agents/skills/tier1-dep"),
        description: String::from("Tier 1"),
        estimated_tokens: 50,
        content_hash: String::from("abc"),
        references: Vec::new(),
        license: None,
        upstream: None,
        supported_platforms: Vec::new(),
    });
    idx_a.components.push(pa_adapters::DiscoveredComponent {
        id: String::from("tail-dep"),
        source_id: String::from("src-a"),
        plugin_id: None,
        kind: ComponentKind::Skill,
        risk_tier: pa_core::RiskTier::Tier0Declarative,
        relative_path: PathBuf::from(".agents/skills/dup"),
        description: String::from("Tail"),
        estimated_tokens: 25,
        content_hash: String::from("def"),
        references: Vec::new(),
        license: None,
        upstream: None,
        supported_platforms: Vec::new(),
    });

    app.prompt_tier1 = true;
    app.pending_dep_recommendations = Some(crate::state::DependencyRecommendation {
        root_key: make_selection_key("src-a", "dup"),
        root_id: String::from("dup"),
        missing_deps: vec![
            (
                make_selection_key("src-a", "tier1-dep"),
                String::from("tier1-dep"),
                50,
            ),
            (
                make_selection_key("src-a", "tail-dep"),
                String::from("tail-dep"),
                25,
            ),
        ],
        incremental_tokens: 75,
        projected_total_tokens: 75,
        budget_limit: 20_000,
        over_budget: false,
    });

    let _ = app.update(Message::StageRecommendedDependencies);
    assert!(matches!(app.overlay, OverlayModal::Tier1Approval(_)));
    let remaining = app
        .pending_dep_recommendations
        .as_ref()
        .expect("tier1-dep and tail-dep should remain queued after pausing at Tier 1 gate");
    assert_eq!(remaining.missing_deps.len(), 2);
    assert_eq!(remaining.missing_deps[0].1, "tier1-dep");
    assert_eq!(remaining.missing_deps[1].1, "tail-dep");
}

#[test]
fn issue_144_mcp_config_attribution_is_scoped_per_server_key() {
    use crate::state::ComponentSyncState;

    let tmp = TempDir::new("144-mcp-attribution");
    let proj_dir = tmp.path().join("proj");
    fs::create_dir_all(&proj_dir).unwrap();
    let val_a = r#"{"command":"npx","args":["-y","mcp-a"]}"#;
    fs::write(
        proj_dir.join(".mcp.json"),
        format!("{{\n  \"mcpServers\": {{\n    \"mcp-a\": {val_a}\n  }}\n}}\n"),
    )
    .unwrap();

    let mut app = boot_isolated(tmp.path());
    let mut proj = ProjectEntry::new("Proj", proj_dir.to_string_lossy().into_owned(), false);
    proj.target_platform = PlatformTarget::ClaudeCode;
    proj.injection_mode = InjectionMode::LocalOverlay;
    proj.selected_ids.insert(String::from("local::mcp-a"));
    proj.selected_ids.insert(String::from("local::mcp-b"));

    let proj_key = proj_dir.to_string_lossy().into_owned();
    let hash_a = pa_core::canonical_value_hash(pa_core::ConfigFormat::Json, val_a).unwrap();
    proj.overlay_hashes.insert(
        proj_key,
        [(
            pa_core::encode_overlay_config_key(".mcp.json", "/mcpServers/mcp-a"),
            hash_a,
        )]
        .into_iter()
        .collect(),
    );
    proj.refresh_disk_sync_cache();
    app.projects.push(proj);
    app.active_project_idx = 0;

    // LocalOverlay: mcp-a is Synced, unsynced mcp-b sharing .mcp.json must stay Staged.
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-a",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Synced
    );
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-b",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Staged
    );

    // An unchanged report alone cannot prove that mcp-b exists or is managed.
    app.projects[0].last_multi_report = Some(pa_core::MultiTargetInjectionReport {
        dry_run: true,
        targets: vec![pa_core::TargetSyncResult {
            target_root: proj_dir.clone(),
            is_primary: true,
            effective_scopes: Vec::new(),
            report: pa_core::InjectionReport {
                dry_run: true,
                plan: pa_core::SyncPlan {
                    changes: vec![
                        pa_core::PlannedFileChange {
                            relative_path: String::from(".mcp.json#/mcpServers/mcp-a"),
                            action: pa_core::SyncActionKind::ConflictLocalModified,
                            previous_hash: Some(String::from("old")),
                            desired_hash: Some(String::from("new")),
                            current_disk_hash: Some(String::from("disk")),
                        },
                        pa_core::PlannedFileChange {
                            relative_path: String::from(".mcp.json#/mcpServers/mcp-b"),
                            action: pa_core::SyncActionKind::Unchanged,
                            previous_hash: Some(String::from("b")),
                            desired_hash: Some(String::from("b")),
                            current_disk_hash: Some(String::from("b")),
                        },
                    ],
                },
                written_files: Vec::new(),
                removed_files: Vec::new(),
                skipped_conflicts: vec![String::from(".mcp.json#/mcpServers/mcp-a")],
                excluded_overlay_paths: Vec::new(),
                updated_lockfile: pa_core::ProjectLockfile::default(),
            },
        }],
    });
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-a",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Conflict
    );
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-b",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Staged
    );
    // With a verified key, the conflict on mcp-a must not affect mcp-b.
    let val_b = r#"{"command":"echo"}"#;
    fs::write(
        proj_dir.join(".mcp.json"),
        format!(r#"{{"mcpServers":{{"mcp-a":{val_a},"mcp-b":{val_b}}}}}"#),
    )
    .unwrap();
    let key_b = pa_core::encode_overlay_config_key(".mcp.json", "/mcpServers/mcp-b");
    let hash_b = pa_core::canonical_value_hash(pa_core::ConfigFormat::Json, val_b).unwrap();
    let root = proj_dir.to_string_lossy();
    app.projects[0]
        .overlay_hashes
        .get_mut(root.as_ref())
        .unwrap()
        .insert(key_b.clone(), hash_b);
    app.projects[0].refresh_disk_sync_cache();
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-b",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Synced
    );

    // cached_disk_conflicts: conflict on mcp-a must NOT mark mcp-b (or gateway skill) as Conflict.
    app.projects[0]
        .overlay_hashes
        .get_mut(root.as_ref())
        .unwrap()
        .remove(&key_b);
    app.projects[0].refresh_disk_sync_cache();
    app.projects[0].last_multi_report = None;
    app.projects[0]
        .cached_disk_conflicts
        .insert(String::from(".mcp.json#/mcpServers/mcp-a"));
    app.projects[0].cached_disk_conflicts.insert(String::from(
        ".mcp.json#/mcpServers/my-plugin-agent-gateway-extra",
    ));
    app.projects[0].injection_strategy = pa_core::InjectionStrategy::McpGateway;
    app.projects[0]
        .selected_ids
        .insert(String::from("local::gw-skill"));
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-a",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Conflict
    );
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "mcp-b",
            Some(ComponentKind::McpServer)
        ),
        ComponentSyncState::Staged
    );
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "local",
            "gw-skill",
            Some(ComponentKind::Skill)
        ),
        ComponentSyncState::Staged
    );
}

#[test]
fn issue_144_member_folder_add_refreshes_disk_sync_and_non_active_caches() {
    use crate::state::ComponentSyncState;

    let tmp = TempDir::new("144-caches");
    let src_a = tmp.path().join("src-a");
    let src_b = tmp.path().join("src-b");
    let proj_0 = tmp.path().join("proj-0");
    let proj_1 = tmp.path().join("proj-1");
    let ext_1 = tmp.path().join("ext-1");
    let ext_2 = tmp.path().join("ext-2");
    write_skill(&src_a, "dup", "Dup A");
    write_skill(&src_b, "dup", "Dup B");
    fs::create_dir_all(&proj_0).unwrap();
    fs::create_dir_all(&proj_1).unwrap();

    // Pre-seed drifted managed files inside ext_1 and ext_2.
    for ext in [&ext_1, &ext_2] {
        let skill_path = ext.join(".agents/skills/dup/SKILL.md");
        fs::create_dir_all(skill_path.parent().unwrap()).unwrap();
        fs::write(&skill_path, "locally edited").unwrap();
        let mut lock = load_lockfile(ext).unwrap();
        lock.entries.insert(
            String::from("dup"),
            pa_core::LockEntry {
                component_id: String::from("dup"),
                source_id: String::from("src-a"),
                source_url: String::new(),
                commit_sha: None,
                content_hash: String::from("expected-hash"),
                risk_tier: pa_core::RiskTier::Tier0Declarative,
                emitted_files: [(
                    String::from(".agents/skills/dup/SKILL.md"),
                    String::from("expected-hash"),
                )]
                .into_iter()
                .collect(),
                owned_config_keys: Default::default(),
                origin: None,
            },
        );
        pa_core::save_lockfile(ext, &lock).unwrap();
    }

    let mut app = boot_isolated(tmp.path());
    app.sources = vec![
        SourceConfig {
            id: String::from("src-a"),
            provider: ProviderKind::Local,
            location: src_a.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
        SourceConfig {
            id: String::from("src-b"),
            provider: ProviderKind::Local,
            location: src_b.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
    ];
    app.projects.push(ProjectEntry::new(
        "Active",
        proj_0.to_string_lossy().into_owned(),
        false,
    ));
    let mut inactive = ProjectEntry::new("Inactive", proj_1.to_string_lossy().into_owned(), false);
    inactive
        .selected_ids
        .insert(make_selection_key("src-a", "dup"));
    inactive.sync_state_cache.component_sync_states.insert(
        make_selection_key("src-a", "dup"),
        ComponentSyncState::Synced,
    );
    app.projects.push(inactive);
    app.active_project_idx = 0;

    // 1. AddMemberFolder refreshes disk_sync_cache immediately.
    let _ = app.update(Message::MemberInputChanged(
        ext_1.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddMemberFolder);
    assert!(
        app.projects[0]
            .sync_state_cache
            .disk_conflicts
            .contains(&(ext_1.clone(), String::from(".agents/skills/dup/SKILL.md"))),
        "AddMemberFolder must refresh disk_sync_cache for the newly added external target"
    );

    // 2. MemberFolderPicked refreshes disk_sync_cache immediately.
    let _ = app.update(Message::MemberFolderPicked(Some(
        ext_2.to_string_lossy().into_owned(),
    )));
    assert!(
        app.projects[0]
            .sync_state_cache
            .disk_conflicts
            .contains(&(ext_2.clone(), String::from(".agents/skills/dup/SKILL.md"))),
        "MemberFolderPicked must refresh disk_sync_cache for the newly added external target"
    );

    // 3. Reloading sources refreshes non-active sidebar project's component_sync_states.
    app.reload_all_sources();
    assert_eq!(
        app.cached_component_sync_state(&app.projects[1], "src-a", "dup"),
        ComponentSyncState::Staged,
        "reload_all_sources must invalidate stale component_sync_states on non-active projects"
    );

    // 4. ToggleNamespaceCollidingSlugs updates compute_desired_collision_targets and inventory.
    app.projects[0]
        .selected_ids
        .insert(make_selection_key("src-a", "dup"));
    app.projects[0]
        .selected_ids
        .insert(make_selection_key("src-b", "dup"));
    let before_targets = app.compute_desired_collision_targets(&app.projects[0]);
    assert!(
        before_targets
            .iter()
            .any(|(_, id, rel)| id == "dup" && rel.contains("/dup/"))
    );

    let _ = app.update(Message::ToggleNamespaceCollidingSlugs);
    assert!(app.namespace_colliding_slugs);
    let after_targets = app.compute_desired_collision_targets(&app.projects[0]);
    assert!(
        after_targets
            .iter()
            .any(|(_, id, rel)| id == "src-a--dup" && rel.contains("/src-a--dup/")),
        "compute_desired_collision_targets must prefix colliding slugs when namespacing is enabled: {after_targets:?}"
    );
    assert!(
        after_targets
            .iter()
            .any(|(_, id, rel)| id == "src-b--dup" && rel.contains("/src-b--dup/")),
        "compute_desired_collision_targets must prefix colliding slugs when namespacing is enabled: {after_targets:?}"
    );
}

fn badge_fixture(tmp: &TempDir, mode: InjectionMode) -> Cockpit {
    let src = tmp.path().join("source");
    let skill = write_skill(&src, "alpha", "Badge test");
    let refs = skill.parent().unwrap().join("references");
    fs::create_dir_all(&refs).unwrap();
    fs::write(refs.join("deep.md"), "original").unwrap();
    for folder in ["primary", "external"] {
        fs::create_dir_all(tmp.path().join(folder).join(".git/info")).unwrap();
    }
    let mut app = boot_isolated(tmp.path());
    app.sources = vec![SourceConfig {
        id: "local".into(),
        provider: ProviderKind::Local,
        location: src.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    let mut project = ProjectEntry::new(
        "Badges",
        tmp.path().join("primary").to_string_lossy(),
        false,
    );
    project.injection_mode = mode;
    project.target_platform = PlatformTarget::ClaudeCode;
    project.selected_ids.insert("local::alpha".into());
    app.projects.push(project);
    app.active_project_idx = 0;
    app.reload_all_sources();
    app
}

fn assert_badge(app: &Cockpit, expected: ComponentSyncState) {
    let p = &app.projects[0];
    assert_eq!(
        app.cached_component_sync_state(p, "local", "alpha"),
        expected
    );
    assert_eq!(
        app.cached_project_staged_and_conflict_counts(p),
        (
            usize::from(expected == ComponentSyncState::Staged),
            usize::from(expected == ComponentSyncState::Conflict)
        )
    );
}

#[test]
fn issue_224_all_targets_require_ownership_and_complete_outputs() {
    use ComponentSyncState::{Staged, Synced};
    for mode in [InjectionMode::TeamCommitted, InjectionMode::LocalOverlay] {
        let tmp = TempDir::new("224-targets");
        let mut app = badge_fixture(&tmp, mode);
        app.run_injection(false);
        assert_badge(&app, Synced);
        let external = tmp.path().join("external");
        let _ = app.update(Message::MemberFolderPicked(Some(
            external.to_string_lossy().into_owned(),
        )));
        assert_badge(&app, Staged);
        app.run_injection(true);
        assert_badge(&app, Staged);
        app.run_injection(false);
        assert_badge(&app, Synced);
        fs::remove_file(external.join(".claude/skills/alpha/references/deep.md")).unwrap();
        let mut app = boot_isolated(tmp.path());
        assert_badge(&app, Staged);
        app.run_injection(false);
        assert_badge(&app, Synced);
        match mode {
            InjectionMode::TeamCommitted => {
                fs::remove_file(external.join(".plugin-agent/lock.json")).unwrap()
            }
            InjectionMode::LocalOverlay => {
                app.projects[0]
                    .overlay_hashes
                    .remove(external.to_str().unwrap());
            }
        }
        app.projects[0].refresh_disk_sync_cache();
        app.refresh_derived_caches();
        assert_badge(&app, Staged);
    }
}

#[test]
fn issue_224_external_reference_conflict_beats_clean_and_pending_files() {
    use ComponentSyncState::{Conflict, Synced};
    for mode in [InjectionMode::TeamCommitted, InjectionMode::LocalOverlay] {
        let tmp = TempDir::new("224-conflict");
        let mut app = badge_fixture(&tmp, mode);
        let ext = tmp.path().join("external");
        let _ = app.update(Message::MemberFolderPicked(Some(
            ext.to_string_lossy().into_owned(),
        )));
        app.run_injection(false);
        assert_badge(&app, Synced);
        let rel = ".claude/skills/alpha/references/deep.md";
        fs::write(ext.join(rel), "local edit").unwrap();
        let mut app = boot_isolated(tmp.path());
        assert_badge(&app, Conflict);
        fs::remove_file(tmp.path().join("primary").join(rel)).unwrap();
        app.run_injection(true);
        let report = app.projects[0].last_multi_report.as_ref().unwrap();
        assert!(
            report
                .targets
                .iter()
                .any(|t| !t.is_primary && t.report.skipped_conflicts.iter().any(|p| p == rel))
        );
        assert_badge(&app, Conflict);
        app.run_injection(false);
        assert_badge(&app, Conflict);
        assert_eq!(fs::read_to_string(ext.join(rel)).unwrap(), "local edit");
        fs::write(ext.join(rel), "original").unwrap();
        app.run_injection(false);
        assert_badge(&app, Synced);
    }
}

#[test]
fn issue_224_each_external_config_key_contributes_to_the_badge() {
    use ComponentSyncState::{Conflict, Staged, Synced};
    for mode in [InjectionMode::TeamCommitted, InjectionMode::LocalOverlay] {
        let tmp = TempDir::new("224-keys");
        let mut app = badge_fixture(&tmp, mode);
        let src = tmp.path().join("source");
        fs::write(src.join("plugin-source.json"), r#"{"name":"fixture","components":[{"id":"alpha","kind":"mcp-server","path":"servers.json"}]}"#).unwrap();
        fs::write(
            src.join("servers.json"),
            r#"{"mcpServers":{"first":{"command":"echo","args":[]},"second":{"command":"echo","args":[]}}}"#,
        )
        .unwrap();
        app.reload_all_sources();
        let ext = tmp.path().join("external");
        let _ = app.update(Message::MemberFolderPicked(Some(
            ext.to_string_lossy().into_owned(),
        )));
        app.run_injection(false);
        assert_badge(&app, Synced);
        let path = ext.join(".mcp.json");
        let first_only = r#"{"mcpServers":{"first":{"command":"echo","args":[]}}}"#;
        fs::write(&path, first_only).unwrap();
        let mut app = boot_isolated(tmp.path());
        assert_badge(&app, Staged);
        app.run_injection(true);
        assert_badge(&app, Staged);
        fs::write(&path, first_only.replace("echo", "modified")).unwrap();
        app.run_injection(true);
        assert_badge(&app, Conflict);
    }
}

#[test]
fn issue_224_gateway_requires_the_selected_source_in_each_target() {
    use ComponentSyncState::{Staged, Synced};
    let tmp = TempDir::new("224-gateway");
    let mut app = badge_fixture(&tmp, InjectionMode::TeamCommitted);
    let ext = tmp.path().join("external");
    let _ = app.update(Message::MemberFolderPicked(Some(
        ext.to_string_lossy().into_owned(),
    )));
    app.projects[0].injection_strategy = InjectionStrategy::McpGateway;
    app.run_injection(false);
    assert_badge(&app, Synced);
    // Simulate a verified external gateway that serves only another source.
    let cache = &mut app.projects[0].sync_state_cache;
    assert_eq!(cache.targets.len(), 2);
    cache.targets[1].synced_gateway_roots.clear();
    app.refresh_derived_caches();
    assert_badge(&app, Staged);
}

#[test]
fn issue_225_budget_warning_matches_the_final_single_skill_total() {
    use pa_core::{BudgetWarning, estimate_skill_dir_tokens};

    let tmp = TempDir::new("budget");
    let mut app = badge_fixture(&tmp, InjectionMode::TeamCommitted);
    let skill = write_skill(&tmp.path().join("source"), "alpha", &"word\n".repeat(410));
    let report = estimate_skill_dir_tokens(&skill).unwrap();
    assert!(matches!(
        report.warnings.as_slice(),
        [BudgetWarning::OversizedSkillBody { .. }]
    ));
    let base = report.estimate.total_tokens;
    let full = base + report.estimate.tier3_references_tokens;
    assert!(full > base + 1);

    for limit in [full + 1, full, base + 1, base, base - 1] {
        app.projects[0].budget_limit = limit;
        for include_tier3 in [false, true] {
            app.include_tier3 = include_tier3;
            let (_, budget, breakdown) = app.compute_preview();
            let total = if include_tier3 { full } else { base };
            assert_eq!(breakdown.other_total(), total);
            assert_eq!(budget.total_active_tokens, total);
            assert_eq!(budget.over_budget, total > limit);

            let mut expected = report.warnings.clone();
            if total > limit {
                expected.insert(
                    0,
                    BudgetWarning::OverBudget {
                        total_active_tokens: total,
                        budget_limit: limit,
                    },
                );
            }
            assert_eq!(
                budget.warnings, expected,
                "limit={limit}, Tier 3={include_tier3}"
            );
        }
    }
}

#[test]
fn resize_restores_editor_draft_and_save_shortcut_respects_modals() {
    use iced::keyboard::{
        self,
        key::{Code, Physical},
    };
    let tmp = TempDir::new("resize");
    let file = tmp.path().join("README.md");
    fs::write(&file, "original").unwrap();
    let mut app = Cockpit::boot_with_config_path(Some(tmp.path().join("config.toml")));
    app.projects.push(ProjectEntry::new(
        "long-project-name",
        tmp.path().to_string_lossy(),
        false,
    ));
    let _ = app.update(Message::QuickAction(crate::state::WorkspaceAction::Readme));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "draft");
    let _ = app.update(Message::ToggleFiles);
    assert!(app.rail_visible() && app.files_visible());
    assert_eq!(app.editor_width(), 556.);
    let _ = app.update(Message::WindowResized(960., 640.));
    assert!(!app.rail_visible() && app.editor_visible() && !app.files_visible());
    assert_eq!(app.editor_width(), 360.);
    let _ = app.update(Message::WindowResized(640., 460.));
    assert!(!app.rail_visible() && !app.editor_visible());
    assert!(app.pending_inspector_nav.is_none());
    assert!(app.right_sidebar_open && !app.sidebar_collapsed);
    let shortcut = || {
        crate::map_shortcut(
            &keyboard::Key::Character("s".into()),
            Physical::Code(Code::KeyS),
            keyboard::Modifiers::COMMAND,
            iced::event::Status::Captured,
        )
        .unwrap()
    };
    let _ = app.update(shortcut());
    let _ = app.update(Message::ToggleRightSidebar);
    assert!(app.editor_visible());
    let _ = app.update(Message::ToggleSettings);
    let _ = app.update(shortcut());
    let _ = app.update(Message::ToggleRightSidebar);
    assert!(app.editor_visible());
    assert_eq!(fs::read_to_string(&file).unwrap(), "original");
    let _ = app.update(Message::DismissTop);
    let _ = app.update(Message::ToggleRightSidebar);
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::CloseRightSidebar)
    );
    let _ = app.update(Message::WindowResized(1280., 800.));
    let _ = app.update(Message::DismissTop);
    assert!(app.inspected_file.as_ref().unwrap().dirty);
    let _ = app.update(shortcut());
    assert_eq!(fs::read_to_string(&file).unwrap(), "draft");
    assert!(app.rail_visible() && app.editor_visible());
    replace_editor_text(&mut app, "new draft");
    fs::write(&file, "external").unwrap();
    let _ = app.update(Message::ToggleRightSidebar);
    let _ = app.update(Message::ConfirmPendingSaveAndContinue);
    assert!(app.panes.save_failure.is_some() && app.pending_inspector_nav.is_some());
    assert_eq!(
        app.inspected_file.as_ref().unwrap().content.text(),
        "new draft"
    );
    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    assert!(!app.editor_visible());
    assert_eq!(fs::read_to_string(file).unwrap(), "external");
}

#[test]
fn quick_actions_stay_inside_the_project_even_for_symlinks() {
    use crate::state::WorkspaceAction::*;
    let tmp = TempDir::new("quick");
    let root = tmp.path().join("project ; with spaces");
    assert!(Terminal.resolve(&root).is_none());
    fs::create_dir(&root).unwrap();
    assert_eq!(Terminal.resolve(&root), Some(root.canonicalize().unwrap()));
    fs::create_dir(root.join("AGENTS.md")).unwrap();
    assert!(Agents.resolve(&root).is_none());
    assert!(Readme.resolve(&root).is_none());
    #[cfg(unix)]
    {
        let other = tmp.path().join("outside");
        fs::write(&other, "outside").unwrap();
        std::os::unix::fs::symlink(other, root.join("README.md")).unwrap();
        assert!(Readme.resolve(&root).is_none());
    }
}

#[test]
fn diff_without_project_and_pending_folder_validation() {
    let tmp = TempDir::new("empty-diff");
    let mut app = Cockpit::boot_with_config_path(Some(tmp.path().join("config.toml")));
    let _ = app.update(Message::OpenDiffView);
    assert_eq!(app.view, MainView::DiffAndSync);
    assert!(app.active_project().is_none());
    let _ = views::root_view(&app);
    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        tmp.path().join("missing").display().to_string(),
    ));
    let _ = app.update(Message::ConfirmCreateProject);
    assert!(app.projects.is_empty() && app.form_feedback.is_some());
    let _ = app.update(Message::DraftNameChanged("Custom".into()));
    let _ = app.update(Message::DraftFolderInputChanged(
        tmp.path().display().to_string(),
    ));
    let _ = app.update(Message::ConfirmCreateProject);
    assert_eq!(app.active_project().unwrap().name, "Custom");
    let _ = app.update(Message::OpenDiffView);
    let _ = app.update(Message::OpenProjectSub(0, MainView::ProjectInjected));
    assert_eq!(app.view, MainView::ProjectInjected);
}

#[test]
fn budget_floor_is_visible_and_active_toasts_resist_dismissal() {
    use crate::state::budget_hint;
    let tmp = TempDir::new("limit");
    let cfg = tmp.path().join("config.toml");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.clone()));
    app.projects.push(ProjectEntry::new(
        "demo",
        tmp.path().to_string_lossy(),
        false,
    ));
    let _ = app.update(Message::BudgetLimitChanged("12".into()));
    assert!(
        budget_hint(&app.budget_limit_input)
            .unwrap()
            .contains("500")
    );
    assert_eq!(config::load_config(&cfg).unwrap().default_budget_limit, 500);
    let _ = app.update(Message::ProjectBudgetLimitChanged(0, "0".into()));
    assert!(budget_hint(&app.project_budget_input).is_some());
    assert_eq!(app.projects[0].budget_limit, 500);
    assert_eq!(budget_hint("500"), None);
    app.busy_task = Some("Scanning".into());
    let _ = app.update(Message::DismissStatus);
    assert!(!app.status_dismissed);
}

fn open_note(root: &Path) -> (Cockpit, PathBuf) {
    let path = root.join("README.md");
    fs::write(&path, "# Before").unwrap();
    let mut app = boot_isolated(root);
    app.projects
        .push(ProjectEntry::new("Notes", root.to_string_lossy(), false));
    let _ = app.update(Message::InspectFilePath(path.clone()));
    (app, path)
}

#[test]
fn files_filter_owns_focus_without_editing_the_document() {
    for (width, height) in [(640., 460.), (960., 640.), (1280., 800.)] {
        let tmp = TempDir::new("files-filter");
        let (mut app, path) = open_note(tmp.path());
        let _ = app.update(Message::WindowResized(width, height));
        if !app.editor_visible() {
            let _ = app.update(Message::ToggleRightSidebar);
        }
        let _ = app.update(Message::ToggleEditMode);

        for dirty in [false, true] {
            if dirty {
                replace_editor_text(&mut app, "draft");
            }
            // A second focus task would override the filter after dispatch.
            let open = app.update(Message::ToggleFiles);
            assert!(app.files_visible());
            assert_eq!(open.units(), 1, "Files focus at {width}px");
            assert!(app.panes.filter.is_empty());
            let _ = app.update(Message::FileFilter("readme".into()));
            assert_eq!(app.panes.filter, "readme");
            if !dirty {
                let _ = app.update(Message::SaveShortcut);
            }
            let close = app.update(if dirty {
                Message::ToggleFiles
            } else {
                Message::DismissTop
            });
            assert!(!app.files_visible());
            assert_eq!(close.units(), 1, "Files trigger at {width}px");
            let file = app.inspected_file.as_ref().unwrap();
            assert!(file.edit_mode);
            assert_eq!(file.dirty, dirty);
            assert_eq!(
                file.content.text(),
                if dirty { "draft" } else { "# Before" }
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), "# Before");
        }
    }
}

#[test]
fn reading_mode_saves_changes_only_and_rebuilds_markdown() {
    let tmp = TempDir::new("reading-mode");
    let (mut app, path) = open_note(tmp.path());
    assert!(!app.inspected_file.as_ref().unwrap().edit_mode);
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "# Revised\n\n- Check");
    assert_eq!(fs::read_to_string(&path).unwrap(), "# Before");
    let _ = app.update(Message::ToggleEditMode);
    let file = app.inspected_file.as_ref().unwrap();
    assert!(!file.edit_mode && !file.dirty);
    assert_eq!(fs::read_to_string(&path).unwrap(), "# Revised\n\n- Check");
    assert_eq!(file.markdown.as_ref().unwrap().len(), 2);

    replace_editor_text(&mut app, "ignored while reading");
    assert_eq!(
        app.inspected_file.as_ref().unwrap().content.text(),
        "# Revised\n\n- Check"
    );
    // A clean transition must not attempt a save or touch an external revision.
    let _ = app.update(Message::ToggleEditMode);
    fs::write(&path, "external").unwrap();
    let _ = app.update(Message::ToggleEditMode);
    let file = app.inspected_file.as_ref().unwrap();
    assert!(!file.edit_mode && !file.external_conflict);
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
}

#[test]
fn reading_mode_keeps_edits_on_conflict_or_missing_file() {
    let tmp = TempDir::new("reading-failure");
    let (mut app, path) = open_note(tmp.path());
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "draft");
    fs::write(&path, "external").unwrap();
    let _ = app.update(Message::ToggleEditMode);
    let file = app.inspected_file.as_ref().unwrap();
    assert!(file.dirty && file.edit_mode && file.external_conflict);
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
    fs::remove_file(&path).unwrap();
    let _ = app.update(Message::ToggleEditMode);
    let file = app.inspected_file.as_ref().unwrap();
    assert!(file.dirty && file.editable && file.edit_mode);
    assert_eq!(file.content.text(), "draft");
    assert!(!path.exists());
}

#[test]
fn exit_protects_folded_draft_and_preserves_pending_choice() {
    let tmp = TempDir::new("exit-folded");
    let (mut app, path) = open_note(tmp.path());
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "draft");
    let _ = app.update(Message::WindowResized(640., 460.));
    assert!(!app.editor_visible());
    let _ = app.update(Message::RequestExit);
    assert_eq!(app.pending_inspector_nav, Some(PendingInspectorNav::Exit));
    let _ = app.update(Message::RequestExit);
    let _ = app.update(Message::SaveShortcut);
    let _ = app.update(Message::ToggleEditMode);
    assert_eq!(app.pending_inspector_nav, Some(PendingInspectorNav::Exit));
    let _ = app.update(Message::DismissTop);
    assert!(app.pending_inspector_nav.is_none() && app.editor_visible());
    assert!(app.inspected_file.as_ref().unwrap().dirty);
    let _ = app.update(Message::CloseInspector);
    let _ = app.update(Message::RequestExit);
    assert_eq!(
        app.pending_inspector_nav,
        Some(PendingInspectorNav::CloseInspector)
    );
    let _ = app.update(Message::CancelPendingNav);
    let _ = app.update(Message::RequestExit);
    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    assert_eq!(fs::read_to_string(path).unwrap(), "# Before");
    assert!(app.pending_inspector_nav.is_none());
}

#[test]
fn exit_save_fails_closed_then_allows_retry() {
    let tmp = TempDir::new("exit-save");
    let (mut app, path) = open_note(tmp.path());
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "draft");
    fs::write(&path, "someone else").unwrap();
    let _ = app.update(Message::RequestExit);
    let _ = app.update(Message::ConfirmPendingSaveAndContinue);
    assert_eq!(app.pending_inspector_nav, Some(PendingInspectorNav::Exit));
    assert!(app.panes.save_failure.is_some());
    assert!(app.inspected_file.as_ref().unwrap().dirty);
    assert_eq!(fs::read_to_string(&path).unwrap(), "someone else");
    fs::write(&path, "# Before").unwrap();
    let _ = app.update(Message::ConfirmPendingSaveAndContinue);
    assert!(app.pending_inspector_nav.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), "draft");
}

#[test]
fn reading_mode_rejects_invalid_skill_and_read_only_changes() {
    let tmp = TempDir::new("read-validate");
    let (mut app, path) = open_note(tmp.path());
    let skill = write_skill(tmp.path(), "example", "Original");
    let before = fs::read(&skill).unwrap();
    let _ = app.update(Message::InspectFilePath(skill.clone()));
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "missing metadata");
    let _ = app.update(Message::ToggleEditMode);
    let file = app.inspected_file.as_ref().unwrap();
    assert!(file.dirty && file.edit_mode && file.validation_error.is_some());
    assert_eq!(fs::read(skill).unwrap(), before);
    let _ = app.update(Message::InspectFilePath(path.clone()));
    let _ = app.update(Message::ConfirmPendingDiscardAndContinue);
    let _ = app.update(Message::ToggleAllowSidebarFileEdits);
    let _ = app.update(Message::ToggleEditMode);
    replace_editor_text(&mut app, "ignored");
    let file = app.inspected_file.as_ref().unwrap();
    assert!(!file.editable && !file.edit_mode && !file.dirty);
    assert_eq!(file.content.text(), "# Before");
    assert_eq!(fs::read_to_string(path).unwrap(), "# Before");
}

#[test]
fn reading_mode_preserves_oversized_draft_until_corrected() {
    let tmp = TempDir::new("reading-size");
    let (mut app, path) = open_note(tmp.path());
    let _ = app.update(Message::ToggleEditMode);
    let full = "é".repeat(crate::state::MAX_INSPECTED_FILE_BYTES as usize / 2);
    replace_editor_text(&mut app, &format!("{full}é"));
    let _ = app.update(Message::ToggleEditMode);
    let file = app.inspected_file.as_ref().unwrap();
    assert!(file.edit_mode && file.dirty && file.save_error.is_some());
    assert!(file.size_error.as_deref().unwrap().contains("2 bytes"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "# Before");
    replace_editor_text(&mut app, &full);
    let _ = app.update(Message::ToggleEditMode);
    assert!(!app.inspected_file.as_ref().unwrap().edit_mode);
    assert_eq!(fs::read_to_string(path).unwrap(), full);
}

#[test]
fn editor_save_paths_preserve_oversized_utf8_and_retry_at_the_limit() {
    use crate::state::MAX_INSPECTED_FILE_BYTES;
    let full = format!("{}a\n", "é".repeat(63)).repeat(MAX_INSPECTED_FILE_BYTES as usize / 128);
    assert_eq!(full.len() as u64, MAX_INSPECTED_FILE_BYTES);
    let oversized = format!("{full}x");
    for action in [
        Message::SaveInspectedFile,
        Message::SaveShortcut,
        Message::OverwriteExternalChange,
        Message::RequestExit,
        Message::CloseInspector,
    ] {
        let tmp = TempDir::new("save-size");
        let (mut app, path) = open_note(tmp.path());
        let _ = app.update(Message::ToggleEditMode);
        let overwrite = matches!(action, Message::OverwriteExternalChange);
        let prompt = matches!(action, Message::RequestExit | Message::CloseInspector);
        if overwrite {
            replace_editor_text(&mut app, "local");
            fs::write(&path, "external").unwrap();
            let _ = app.update(Message::SaveInspectedFile);
            assert!(app.inspected_file.as_ref().unwrap().external_conflict);
        }
        replace_editor_text(&mut app, &oversized);
        assert!(app.inspected_file.as_ref().unwrap().size_error.is_some());
        let _ = app.update(action.clone());
        if prompt {
            let _ = app.update(Message::ConfirmPendingSaveAndContinue);
            assert!(app.pending_inspector_nav.is_some());
            assert_eq!(app.panes.save_failure.as_ref(), Some(&app.status_message));
            let _ = app.update(Message::CancelPendingNav);
        }
        let file = app.inspected_file.as_ref().unwrap();
        assert!(file.dirty && file.edit_mode);
        assert_eq!(file.external_conflict, overwrite);
        assert_eq!(file.content.text(), oversized);
        assert_eq!(file.save_error.as_ref(), Some(&app.status_message));
        assert_eq!(file.size_error, file.save_error);
        assert!(app.status_message.contains("512 KiB"));
        assert!(app.status_message.contains("1 byte"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            if overwrite { "external" } else { "# Before" }
        );

        replace_editor_text(&mut app, &full);
        let file = app.inspected_file.as_ref().unwrap();
        assert!(file.size_error.is_none() && file.save_error.is_none());
        assert!(app.status_dismissed);
        let _ = app.update(action);
        if prompt {
            let _ = app.update(Message::ConfirmPendingSaveAndContinue);
            assert!(app.pending_inspector_nav.is_none());
            assert!(app.panes.save_failure.is_none());
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), full);
        if let Some(file) = &app.inspected_file {
            assert!(!file.dirty && !file.external_conflict && file.save_error.is_none());
        }
    }
}

fn member_tabs_fixture(root: &Path) -> (Cockpit, PathBuf, PathBuf) {
    let primary = root.join("main/project");
    let member = root.join("extra/project");
    fs::create_dir_all(&primary).unwrap();
    fs::create_dir_all(member.join("docs")).unwrap();
    let mut app = boot_isolated(root);
    let mut project = ProjectEntry::new("P", primary.to_string_lossy().into_owned(), false);
    project
        .member_folders
        .push(member.to_string_lossy().into_owned());
    app.projects.push(project);
    let a = primary.join("README.md");
    let b = member.join("docs/README.md");
    fs::write(&a, "primary").unwrap();
    fs::write(&b, "member").unwrap();
    (app, a, b)
}

#[test]
fn member_tabs_restore_matching_names_and_bound_files_to_the_member() {
    let tmp = TempDir::new("member-tabs");
    let (mut app, primary, member) = member_tabs_fixture(tmp.path());
    app.allow_sidebar_file_edits = false;
    for query in ["docs/README.md", "README.md"] {
        let _ = app.update(Message::RightSearchChanged(query.into()));
        let _ = app.update(Message::SubmitRightSearch);
    }
    assert_eq!(app.inspected_file.as_ref().unwrap().path, primary);
    assert_eq!(app.panes.previous.as_ref(), Some(&member));
    let _ = app.update(Message::ToggleFiles);
    let _ = app.update(Message::OpenWorkspaceFile(
        app.panes.previous.clone().unwrap(),
    ));
    let file = app.inspected_file.as_ref().unwrap();
    assert_eq!(file.path, member);
    assert!(!file.editable);
    assert!(file.display_path.contains("Member 1"));
    let docs = member.parent().unwrap();
    let root = docs.parent().unwrap();
    assert_eq!(app.panes.directory, docs);
    assert!(app.panes.entries.contains(&(root.to_owned(), true)));
    let _ = app.update(Message::BrowseFolder(root.to_owned()));
    assert_eq!(app.panes.entries, vec![(docs.to_owned(), true)]);
    let _ = app.update(Message::BrowseFolder(root.parent().unwrap().to_owned()));
    assert!(app.panes.entries.is_empty());
    let _ = app.update(Message::OpenWorkspaceFile(
        app.panes.previous.clone().unwrap(),
    ));
    assert_eq!(app.panes.directory, primary.parent().unwrap());
    assert_eq!(app.inspected_file.as_ref().unwrap().path, primary);
    let _ = app.update(Message::RemoveMemberFolder(0));
    assert!(app.panes.previous.is_none());
    let _ = app.update(Message::OpenWorkspaceFile(member));
    assert_eq!(app.inspected_file.as_ref().unwrap().path, primary);
}

#[test]
fn member_tabs_recheck_access_before_discard_or_save() {
    for confirm in [
        Message::ConfirmPendingDiscardAndContinue,
        Message::ConfirmPendingSaveAndContinue,
    ] {
        let tmp = TempDir::new("member-revoked");
        let (mut app, primary, member) = member_tabs_fixture(tmp.path());
        let _ = app.update(Message::InspectFilePath(primary.clone()));
        let _ = app.update(Message::ToggleEditMode);
        replace_editor_text(&mut app, "draft");
        let _ = app.update(Message::OpenWorkspaceFile(member.clone()));
        assert!(app.pending_inspector_nav.is_some());
        let _ = app.update(Message::CancelPendingNav);
        assert!(app.inspected_file.as_ref().unwrap().dirty);
        let _ = app.update(Message::OpenWorkspaceFile(member));
        let _ = app.update(Message::RemoveMemberFolder(0));
        let _ = app.update(confirm);
        let file = app.inspected_file.as_ref().unwrap();
        assert_eq!(file.path, primary);
        assert!(file.dirty && file.edit_mode);
        assert_eq!(file.content.text(), "draft");
        assert_eq!(fs::read_to_string(primary).unwrap(), "primary");
    }
}

#[cfg(unix)]
#[test]
fn member_tabs_reject_outside_paths_and_replaced_symlinks() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new("member-links");
    let (mut app, primary, member) = member_tabs_fixture(tmp.path());
    let _ = app.update(Message::InspectFilePath(member.clone()));
    let _ = app.update(Message::OpenWorkspaceFile(primary.clone()));
    let outside = tmp.path().join("outside.md");
    fs::write(&outside, "other").unwrap();
    let docs = member.parent().unwrap();
    let link = docs.join("link.md");
    symlink(&member, &link).unwrap();
    for path in [outside, link, docs.join("../docs/README.md")] {
        let _ = app.update(Message::OpenWorkspaceFile(path));
        assert_eq!(app.inspected_file.as_ref().unwrap().path, primary);
    }
    fs::rename(docs, docs.with_file_name("moved")).unwrap();
    symlink("moved", docs).unwrap();
    let _ = app.update(Message::OpenWorkspaceFile(member.clone()));
    assert_eq!(app.inspected_file.as_ref().unwrap().path, primary);
    assert!(!app.authorize_file_edit(&member).0);
}
