//! Right-sidebar quick access, RU markdown/config editor, and contextual inspectors.

use std::path::Path;

use iced::widget::{
    Space, button, column, container, row, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, Color, Element, Length};
use pa_adapters::{DiscoveredComponent, adapter_for};
use pa_core::{ComponentKind, ComponentOwnership, FolderRole, NativeComponentEntry, RiskTier};

use crate::controls::{pill, segmented_switcher, source_tile};
use crate::icons;
use crate::state::{
    Cockpit, ComponentSyncState, InspectedFileState, InspectedTarget, Message, RIGHT_SEARCH_ID,
    entry_collisions, folder_attribution_label, make_selection_key,
};
use crate::theme;

use super::badges::{
    component_tile_spec, ownership_pill, platform_label, risk_tier_pill, sync_state_pill,
    unsupported_pill,
};
use super::shell::{icon_btn, thin_divider, truncate};

fn inspector_header<'a>(
    code: &'static str,
    tile_bg: Color,
    tile_fg: Color,
    title: &'a str,
) -> Element<'a, Message> {
    row![
        source_tile(code, tile_bg, tile_fg, 28.0),
        text(title)
            .size(14)
            .color(theme::palette().fg)
            .width(Length::Fill),
        icon_btn(
            icons::CLOSE,
            14.0,
            theme::palette().fg_subtle,
            Message::CloseInspector,
            "Close inspector (Esc)",
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn open_containing_folder_button<'a>(dir: std::path::PathBuf) -> Element<'a, Message> {
    button(
        row![
            icons::icon(icons::FOLDER, 13.0, theme::palette().fg),
            text("Open Containing Folder")
                .size(12)
                .color(theme::palette().fg),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([9, 14])
    .width(Length::Fill)
    .style(theme::secondary_button)
    .on_press(Message::OpenContainingFolder(dir))
    .into()
}

pub(super) fn right_sidebar_pane<'a>(app: &'a Cockpit) -> Element<'a, Message> {
    let pane_w = if app.right_sidebar_expanded {
        (app.viewport_size.0 * 0.40).clamp(360.0, 540.0)
    } else {
        (app.viewport_size.0 * 0.28).clamp(260.0, 360.0)
    };

    let mut top_controls = row![].spacing(6).align_y(Alignment::Center);
    if app.inspected_id.is_some() {
        top_controls = top_controls.push(
            button(
                row![
                    icons::icon(icons::ARROW_LEFT, 12.0, theme::palette().fg_muted),
                    text("Back").size(11).color(theme::palette().fg_muted),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .style(theme::ghost_button)
            .on_press(Message::BackToRightHome),
        );
    }
    top_controls = top_controls
        .push(Space::new().width(Length::Fill))
        .push(icon_btn(
            icons::DIFF_SPLIT,
            13.0,
            if app.right_sidebar_expanded {
                theme::palette().link_blue
            } else {
                theme::palette().fg_muted
            },
            Message::ToggleRightSidebarExpanded,
            if app.right_sidebar_expanded {
                "Restore right sidebar width"
            } else {
                "Expand right sidebar width"
            },
        ))
        .push(icon_btn(
            icons::SIDEBAR_TOGGLE,
            13.0,
            theme::palette().fg_muted,
            Message::ToggleRightSidebar,
            "Hide right sidebar (Ctrl+Shift+B)",
        ));

    let body: Element<'_, Message> = match &app.inspected_id {
        None => right_sidebar_home(app),
        Some(InspectedTarget::Catalog(id)) => {
            if let Some((_, _, idx, comp)) = app.resolve_component(id) {
                catalog_inspector_panel(app, comp, idx.commit_sha.as_deref())
            } else {
                right_sidebar_missing("Component not found in active catalog sources.")
            }
        }
        Some(InspectedTarget::Inventory { .. }) => {
            if let Some(entry) = app.resolve_inspected_inventory() {
                inventory_inspector_panel(app, entry)
            } else {
                right_sidebar_missing("Project component is no longer on disk.")
            }
        }
        Some(InspectedTarget::FilePath(path)) => file_path_inspector_panel(app, path),
    };

    let pane_content = column![top_controls, body].spacing(12).height(Length::Fill);

    container(pane_content)
        .padding([12, 16])
        .width(Length::Fixed(pane_w))
        .height(Length::Fill)
        .style(if app.inspected_id.is_some() {
            theme::drawer_style
        } else {
            theme::inset_canvas_style
        })
        .into()
}

pub(super) fn right_sidebar_missing<'a>(msg: &'a str) -> Element<'a, Message> {
    column![
        text(msg).size(12).color(theme::palette().fg_muted),
        button(text("Back to Quick Access").size(11))
            .padding([6, 12])
            .style(theme::secondary_button)
            .on_press(Message::BackToRightHome),
    ]
    .spacing(10)
    .into()
}

pub(super) fn right_sidebar_home(app: &Cockpit) -> Element<'_, Message> {
    let search_input = text_input(
        "Search or enter a file path or skill...",
        &app.right_search_query,
    )
    .id(iced::widget::Id::new(RIGHT_SEARCH_ID))
    .on_input(Message::RightSearchChanged)
    .on_submit(Message::SubmitRightSearch)
    .padding([9, 14])
    .size(12)
    .width(Length::Fill)
    .style(theme::search_input);

    let mut content = column![Space::new().height(Length::Fixed(18.0)), search_input,].spacing(12);

    if let Some(banner) = dirty_nav_banner(app) {
        content = content.push(banner);
    }

    if !app.right_search_query.trim().is_empty() {
        let results = app.right_search_results();
        if results.is_empty() {
            content = content.push(
                text("No matches yet — press Enter to open an exact file path.")
                    .size(11)
                    .color(theme::palette().fg_subtle),
            );
        } else {
            let mut list = column![].spacing(4);
            for item in results {
                let target_msg = match item.target {
                    InspectedTarget::Catalog(id) => Message::InspectComponent(id),
                    InspectedTarget::Inventory {
                        folder_root,
                        relative_path,
                    } => Message::InspectInventory {
                        folder_root,
                        relative_path,
                    },
                    InspectedTarget::FilePath(p) => Message::InspectFilePath(p),
                };
                list = list.push(
                    button(
                        row![
                            column![
                                text(item.label).size(12).color(theme::palette().fg),
                                text(truncate(&item.subtitle, 36))
                                    .size(10)
                                    .color(theme::palette().fg_subtle),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            pill(
                                item.badge,
                                theme::palette().track_bg,
                                theme::palette().fg_muted,
                                None
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([7, 10])
                    .width(Length::Fill)
                    .style(theme::borderless_row_button(false))
                    .on_press(target_msg),
                );
            }
            content = content.push(scrollable(list).height(Length::Fixed(220.0)));
        }
    }

    let quick_row = |ic, label: &'static str, trailing: Option<&'static str>, msg: Message| {
        let mut r = row![
            icons::icon(ic, 14.0, theme::palette().fg_muted),
            text(label)
                .size(12)
                .color(theme::palette().fg_soft)
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(t) = trailing {
            r = r.push(text(t).size(12).color(theme::palette().fg_subtle));
        }
        button(r)
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::borderless_row_button(false))
            .on_press(msg)
    };

    let quick_access = column![
        quick_row(
            icons::SKILL_DOC,
            "Open File",
            None,
            Message::PickOpenFileNative
        ),
        quick_row(
            icons::DIFF_SPLIT,
            "Terminal · Dry-Run Diff",
            None,
            Message::OpenDiffView,
        ),
        quick_row(
            icons::PLUGINS_GRID,
            "Browser · Catalog",
            None,
            Message::OpenPluginsCatalog,
        ),
        quick_row(
            icons::MCP_PLUG,
            "Plugins",
            Some(">"),
            Message::OpenPluginsInstalled,
        ),
    ]
    .spacing(2);

    content = content
        .push(quick_access)
        .push(Space::new().height(Length::Fill));

    if !app.allow_sidebar_file_edits {
        content = content.push(
            text("Right-sidebar editing is disabled in Settings → Permissions.")
                .size(10)
                .color(theme::palette().fg_subtle),
        );
    } else {
        content = content.push(
            text("Select any skill, rule, or project file to inspect or edit in place.")
                .size(10)
                .color(theme::palette().fg_subtle),
        );
    }

    content.height(Length::Fill).into()
}

pub(super) fn dirty_nav_banner<'a>(app: &'a Cockpit) -> Option<Element<'a, Message>> {
    app.pending_inspector_nav.as_ref()?;
    Some(
        container(
            column![
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 13.0, theme::palette().tier1_amber),
                    text("Unsaved changes in editor")
                        .size(12)
                        .color(theme::palette().tier1_amber),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text("Save or discard your edits before navigating away.")
                    .size(11)
                    .color(theme::palette().fg_soft),
                row![
                    button(text("Save & Continue").size(11))
                        .padding([5, 9])
                        .style(theme::primary_button)
                        .on_press(Message::ConfirmPendingSaveAndContinue),
                    button(text("Discard Changes").size(11))
                        .padding([5, 9])
                        .style(theme::danger_button)
                        .on_press(Message::ConfirmPendingDiscardAndContinue),
                    button(text("Cancel").size(11))
                        .padding([5, 8])
                        .style(theme::ghost_button)
                        .on_press(Message::CancelPendingNav),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8),
        )
        .padding(10)
        .width(Length::Fill)
        .style(theme::warn_banner_style(8.0))
        .into(),
    )
}

pub(super) fn file_ru_section<'a>(
    app: &'a Cockpit,
    file: &'a InspectedFileState,
) -> Element<'a, Message> {
    let mut section = column![].spacing(8).height(Length::Fill);

    if let Some(banner) = dirty_nav_banner(app) {
        section = section.push(banner);
    }

    if file.external_conflict {
        section = section.push(
            container(
                column![
                    row![
                        icons::icon(icons::WARNING_TRIANGLE, 13.0, theme::palette().tier2_red),
                        text("External file change detected")
                            .size(12)
                            .color(theme::palette().danger_fg),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text("Disk contents changed after this file was opened.")
                        .size(11)
                        .color(theme::palette().fg_soft),
                    row![
                        button(text("Reload from Disk").size(11))
                            .padding([5, 9])
                            .style(theme::secondary_button)
                            .on_press(Message::ReloadInspectedFileFromDisk),
                        button(text("Overwrite External Change").size(11))
                            .padding([5, 9])
                            .style(theme::danger_button)
                            .on_press(Message::OverwriteExternalChange),
                    ]
                    .spacing(6),
                ]
                .spacing(8),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::modal_style(theme::palette().tier2_red)),
        );
    }

    let mut status_row = row![
        pill(
            if file.editable {
                "Editable"
            } else {
                "Read-Only"
            },
            if file.editable {
                theme::palette().pill_team.0
            } else {
                theme::palette().track_bg
            },
            if file.editable {
                theme::palette().pill_team.1
            } else {
                theme::palette().fg_muted
            },
            None,
        ),
        pill(
            &file.source_label,
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
            None
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if file.dirty {
        status_row = status_row.push(pill(
            "Unsaved",
            theme::palette().pill_warn.0,
            theme::palette().pill_warn.1,
            None,
        ));
    }
    status_row = status_row.push(Space::new().width(Length::Fill)).push(
        text(format!(
            "{} lines · ~{} tok",
            file.line_count, file.token_count
        ))
        .size(10)
        .color(theme::palette().fg_subtle),
    );
    section = section.push(status_row);

    if file.editable {
        let can_save = file.dirty && file.validation_error.is_none();
        let mut toolbar = row![
            segmented_switcher(vec![
                (
                    "Preview".into(),
                    !file.edit_mode,
                    if file.edit_mode {
                        Message::ToggleEditMode
                    } else {
                        Message::Noop
                    },
                ),
                (
                    "Edit".into(),
                    file.edit_mode,
                    if file.edit_mode {
                        Message::Noop
                    } else {
                        Message::ToggleEditMode
                    },
                ),
            ]),
            Space::new().width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if file.dirty {
            toolbar = toolbar.push(
                button(
                    row![
                        icons::icon(icons::ROLLBACK, 11.0, theme::palette().fg_muted),
                        text("Revert").size(11),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .style(theme::secondary_button)
                .on_press(Message::RevertInspectedFile),
            );
        }

        let mut save_btn = button(text("Save").size(11))
            .padding([5, 12])
            .style(if can_save {
                theme::primary_button
            } else {
                theme::secondary_button
            });
        if can_save {
            save_btn = save_btn.on_press(Message::SaveInspectedFile);
        }
        toolbar = toolbar.push(save_btn);
        section = section.push(toolbar);
    } else if let Some(reason) = &file.read_only_reason {
        section = section.push(
            container(text(reason).size(11).color(theme::palette().fg_muted))
                .padding([7, 10])
                .width(Length::Fill)
                .style(theme::code_box_style),
        );
    }

    if let Some(err) = &file.validation_error {
        section = section.push(
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 12.0, theme::palette().tier1_amber),
                    text(format!("SKILL.md frontmatter: {err}"))
                        .size(11)
                        .color(theme::palette().tier1_amber),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 10])
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    let body_box: Element<'_, Message> = if file.editable && file.edit_mode {
        text_editor(&file.content)
            .on_action(Message::EditorAction)
            .height(Length::Fill)
            .padding(10)
            .size(12)
            .style(theme::text_editor_style)
            .into()
    } else {
        scrollable(
            container(
                text(file.content.text())
                    .size(12)
                    .color(theme::palette().fg_soft),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::code_box_style),
        )
        .height(Length::Fill)
        .into()
    };

    section = section.push(body_box);
    section.into()
}

pub(super) fn catalog_inspector_panel<'a>(
    app: &'a Cockpit,
    comp: &'a DiscoveredComponent,
    source_sha: Option<&'a str>,
) -> Element<'a, Message> {
    let comp_key = make_selection_key(&comp.source_id, &comp.id);
    let active_project = app.active_project();
    let sync_state = active_project
        .map(|p| app.cached_component_sync_state(p, &comp.source_id, &comp.id))
        .unwrap_or(ComponentSyncState::NotSelected);
    let selected = sync_state != ComponentSyncState::NotSelected;
    let unsupported_reason =
        active_project.and_then(|p| adapter_for(p.target_platform).unsupported_reason(comp.kind));
    let (code, t_bg, t_fg) = component_tile_spec(comp.kind);
    let (risk_lbl, (r_bg, r_fg)) = match comp.risk_tier {
        RiskTier::Tier0Declarative => ("Tier 0 · Text", theme::palette().pill_local),
        RiskTier::Tier1Executable => ("Tier 1 · Script", theme::palette().pill_warn),
        RiskTier::Tier2Runtime => ("Tier 2 · Runtime", theme::palette().pill_danger),
    };
    let deps_count = app.preview_cache.inspected_component_deps;
    let sha_short = source_sha
        .map(|s| pa_core::truncate_prefix(s, 7))
        .unwrap_or("unversioned");

    let mut badges = row![
        pill(risk_lbl, r_bg, r_fg, None),
        pill(
            &comp.source_id,
            theme::palette().pill_plugin.0,
            theme::palette().pill_plugin.1,
            None
        ),
        pill(
            format!("@ {sha_short}"),
            theme::palette().track_bg,
            theme::palette().fg_muted,
            None
        ),
    ]
    .spacing(6);
    if let Some(status_badge) = sync_state_pill(sync_state) {
        badges = badges.push(status_badge);
    }
    if unsupported_reason.is_some() {
        badges = badges.push(unsupported_pill());
    }

    let mut body_col = column![
        inspector_header(code, t_bg, t_fg, &comp.id),
        badges,
        text(truncate(&comp.description, 140))
            .size(12)
            .color(theme::palette().fg_muted),
        text(format!(
            "Path: {} · Transitive deps: {deps_count}",
            comp.relative_path.to_string_lossy()
        ))
        .size(10)
        .color(theme::palette().fg_subtle),
    ]
    .spacing(8);

    if let Some(reason) = unsupported_reason {
        body_col = body_col.push(
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 13.0, theme::palette().tier1_amber),
                    text(reason).size(11).color(theme::palette().tier1_amber),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    if let Some(file) = &app.inspected_file {
        body_col = body_col.push(file_ru_section(app, file));
    } else {
        body_col = body_col.push(Space::new().height(Length::Fill));
    }

    let no_project = active_project.is_none();
    let blocked = (unsupported_reason.is_some() || no_project) && !selected;
    let cta_lbl = if selected {
        "Remove from Project"
    } else if no_project {
        "Create a Project First"
    } else if unsupported_reason.is_some() {
        "Unsupported on Platform"
    } else {
        "Stage for Project"
    };

    let mut cta_btn = button(text(cta_lbl).size(12))
        .padding([9, 14])
        .width(Length::Fill)
        .style(if selected || blocked {
            theme::secondary_button
        } else {
            theme::primary_button
        });
    if !blocked {
        cta_btn = cta_btn.on_press(Message::RequestToggleComponent(comp_key.clone()));
    }

    let standalone_actions = row![
        button(text("Save Pinned").size(11))
            .padding([6, 10])
            .width(Length::FillPortion(1))
            .style(theme::secondary_button)
            .on_press(Message::SaveStandaloneSkill {
                key: comp_key.clone(),
                detach: false,
            }),
        button(text("Detach / Fork").size(11))
            .padding([6, 10])
            .width(Length::FillPortion(1))
            .style(theme::secondary_button)
            .on_press(Message::SaveStandaloneSkill {
                key: comp_key,
                detach: true,
            }),
    ]
    .spacing(8);

    body_col
        .push(thin_divider())
        .push(standalone_actions)
        .push(cta_btn)
        .height(Length::Fill)
        .into()
}

pub(super) fn inventory_inspector_panel<'a>(
    app: &'a Cockpit,
    entry: &'a NativeComponentEntry,
) -> Element<'a, Message> {
    let project = app.active_project();
    let (code, t_bg, t_fg) = component_tile_spec(entry.kind);
    let folder_lbl = folder_attribution_label(&entry.folder_role);
    let (folder_bg, folder_fg) = if matches!(entry.folder_role, FolderRole::Primary) {
        theme::palette().pill_global
    } else {
        (theme::palette().track_bg, theme::palette().fg_muted)
    };
    let collisions = project
        .map(|p| entry_collisions(p, entry))
        .unwrap_or_default();
    let short_hash = pa_core::truncate_prefix(&entry.content_hash, 12);
    let full_path = entry.folder_root.join(&entry.relative_path);
    let containing_dir = full_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| entry.folder_root.clone());

    let mut body_col = column![
        inspector_header(code, t_bg, t_fg, &entry.id),
        row![
            ownership_pill(entry.ownership, true),
            pill(folder_lbl, folder_bg, folder_fg, None),
            pill(
                platform_label(entry.platform),
                theme::palette().track_bg,
                theme::palette().fg_muted,
                None,
            ),
            risk_tier_pill(entry.risk_tier),
        ]
        .spacing(5),
        text(format!(
            "{} · sha256: {short_hash} · ~{} tok",
            entry.relative_path, entry.token_estimate.total_tokens
        ))
        .size(10)
        .color(theme::palette().fg_subtle),
    ]
    .spacing(8);

    if entry.ownership == ComponentOwnership::NativeUnmanaged
        && (entry.risk_tier != RiskTier::Tier0Declarative
            || matches!(
                entry.kind,
                ComponentKind::Hook | ComponentKind::Command | ComponentKind::McpServer
            ))
    {
        let accent = if entry.risk_tier == RiskTier::Tier2Runtime {
            theme::palette().tier2_red
        } else {
            theme::palette().tier1_amber
        };
        let notice = if entry.risk_tier == RiskTier::Tier2Runtime {
            "Unmanaged Tier 2 external server/runtime config — review carefully."
        } else {
            "Unmanaged Tier 1 executable script/hook — runs outside approval gates."
        };
        body_col = body_col.push(
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 12.0, accent),
                    text(notice).size(11).color(accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    if !collisions.is_empty() {
        let mut warn_col = column![
            text(format!("COLLISION WARNINGS ({})", collisions.len()))
                .size(10)
                .color(theme::palette().tier1_amber),
        ]
        .spacing(3);
        for w in collisions.iter().take(2) {
            warn_col = warn_col.push(text(&w.message).size(10).color(theme::palette().fg_soft));
        }
        body_col = body_col.push(
            container(warn_col)
                .padding(8)
                .width(Length::Fill)
                .style(theme::code_box_style),
        );
    }

    if let Some(file) = &app.inspected_file {
        body_col = body_col.push(file_ru_section(app, file));
    } else {
        body_col = body_col.push(Space::new().height(Length::Fill));
    }

    let open_btn = open_containing_folder_button(containing_dir);

    body_col
        .push(thin_divider())
        .push(open_btn)
        .height(Length::Fill)
        .into()
}

pub(super) fn file_path_inspector_panel<'a>(
    app: &'a Cockpit,
    path: &'a Path,
) -> Element<'a, Message> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let containing_dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.to_path_buf());

    let mut body_col = column![
        inspector_header(
            "FIL",
            theme::palette().pill_local.0,
            theme::palette().pill_local.1,
            file_name
        ),
        text(path.display().to_string())
            .size(10)
            .color(theme::palette().fg_subtle),
    ]
    .spacing(8);

    if let Some(file) = &app.inspected_file {
        body_col = body_col.push(file_ru_section(app, file));
    } else {
        body_col = body_col.push(Space::new().height(Length::Fill));
    }

    let open_btn = open_containing_folder_button(containing_dir);

    body_col
        .push(thin_divider())
        .push(open_btn)
        .height(Length::Fill)
        .into()
}
