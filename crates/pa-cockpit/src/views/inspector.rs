//! Right-sidebar quick access, RU markdown/config editor, and contextual inspectors.

use std::path::Path;

use crate::focus::button;
use iced::widget::{Space, column, container, row, scrollable, text, text_editor, text_input};
use iced::{Alignment, Color, Element, Length};
use pa_adapters::{DiscoveredComponent, adapter_for};
use pa_core::{ComponentKind, ComponentOwnership, FolderRole, NativeComponentEntry, RiskTier};

use crate::controls::{pill, source_tile, with_tooltip};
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
    let pane_w = app.editor_width();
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
        .push(
            (app.viewport_size.0 >= crate::state::DESKTOP && !app.files_visible()).then(|| {
                icon_btn(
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
                )
            }),
        )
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

    let mut pane_content = column![top_controls, body].spacing(8).height(Length::Fill);
    if app.files_visible() {
        let files = super::files::browser(app);
        if pane_w >= 556. {
            pane_content = column![row![pane_content, files].spacing(12).height(Length::Fill)];
        } else {
            pane_content = column![files];
        }
    }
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

    let mut quick_access = column![
        quick_row(
            icons::SKILL_DOC,
            "Open File",
            None,
            Message::PickOpenFileNative
        ),
        quick_row(
            icons::DIFF_SPLIT,
            "Diff & Sync",
            None,
            Message::OpenDiffView,
        ),
        quick_row(
            icons::PLUGINS_GRID,
            "Catalog",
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

    if app.active_project().is_some() {
        use crate::state::WorkspaceAction::*;
        for (label, action) in [
            ("Open README", Readme),
            ("Open AGENTS.md", Agents),
            ("Open in Terminal", Terminal),
        ] {
            quick_access = quick_access.push(quick_row(
                icons::FOLDER,
                label,
                None,
                Message::QuickAction(action),
            ));
        }
    }
    content = content.push(quick_access);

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

    scrollable(content)
        .id("quick-scroll")
        .height(Length::Fill)
        .into()
}

pub(super) fn dirty_dialog(app: &Cockpit) -> Element<'_, Message> {
    let exiting = matches!(
        app.pending_inspector_nav,
        Some(crate::state::PendingInspectorNav::Exit)
    );
    let mut prompt = column![
        text(if exiting {
            "Save changes before exiting?"
        } else {
            "Unsaved changes"
        })
        .size(18),
        text(if exiting {
            "Discard Changes exits Cockpit without saving this draft."
        } else {
            "Save this draft before continuing? Discard Changes reloads the disk version."
        })
        .size(13),
    ]
    .spacing(12);
    if let Some(err) = &app.panes.save_failure {
        prompt = prompt.push(
            button(
                text(format!(
                    "{} Select to return to the draft.",
                    truncate(err, 180)
                ))
                .size(12),
            )
            .id("save-error")
            .style(theme::secondary_button)
            .on_press(Message::CancelPendingNav),
        );
    }
    prompt = prompt.push(
        row![
            button("Cancel")
                .id("cancel")
                .style(theme::secondary_button)
                .on_press(Message::CancelPendingNav),
            button("Discard Changes")
                .id("discard")
                .style(theme::danger_button)
                .on_press(Message::ConfirmPendingDiscardAndContinue),
            button(if exiting {
                "Save & Exit"
            } else {
                "Save & Continue"
            })
            .id("continue")
            .style(theme::primary_button)
            .on_press(Message::ConfirmPendingSaveAndContinue)
        ]
        .spacing(8)
        .wrap(),
    );
    container(
        container(prompt)
            .padding(20)
            .max_width(540)
            .style(theme::modal_style(theme::palette().border_strong)),
    )
    .center(Length::Fill)
    .style(|_| container::Style {
        background: Some(iced::Background::Color(theme::palette().backdrop)),
        ..Default::default()
    })
    .into()
}

pub(super) fn file_ru_section<'a>(
    app: &'a Cockpit,
    file: &'a InspectedFileState,
) -> Element<'a, Message> {
    let mut section = column![].spacing(8).height(Length::Fill);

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

    let mut controls = row![
        text(if !file.editable {
            "Read-only"
        } else if file.edit_mode {
            "Editing"
        } else {
            "Reading"
        })
        .size(12)
        .color(theme::palette().fg_muted),
        Space::new().width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if app.active_project().is_some() {
        controls = controls.push(
            button(text("Files").size(12))
                .id("files-toggle")
                .style(theme::segmented_item_button(app.files_visible()))
                .on_press(Message::ToggleFiles),
        );
    }
    if file.editable {
        let (icon, label, hint) = if file.edit_mode {
            (
                icons::BOOK_OPEN,
                "Read",
                "Save changes and switch to reading mode",
            )
        } else {
            (icons::EDIT_PENCIL, "Edit", "Edit this document")
        };
        controls = controls.push(with_tooltip(
            button(
                row![
                    icons::icon(icon, 15., theme::palette().fg),
                    text(label).size(12)
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .id("document-mode")
            .style(theme::secondary_button)
            .on_press(Message::ToggleEditMode),
            hint,
            iced::widget::tooltip::Position::Bottom,
        ));
    }
    section = section.push(controls);
    // Keep the editor at a stable child index when warnings appear or clear.
    let mut details = column![
        text(format!(
            "{} · {} lines · ~{} tok",
            file.source_label, file.line_count, file.token_count
        ))
        .size(10)
        .color(theme::palette().fg_muted),
    ]
    .spacing(8);
    if let Some(err) = &file.validation_error {
        details = details.push(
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

    let save_error = file
        .save_error
        .as_ref()
        .filter(|_| !file.external_conflict && file.validation_error.is_none());
    if let Some(error) = file.size_error.as_ref().or(save_error) {
        details = details.push(
            text(truncate(error, 140))
                .size(12)
                .color(theme::palette().danger_fg),
        );
    }
    section = section.push(details);

    let body_box: Element<'_, Message> = if file.editable && file.edit_mode {
        text_editor(&file.content)
            .id(iced::widget::Id::new("document"))
            .font(iced::Font::MONOSPACE)
            .wrapping(text::Wrapping::WordOrGlyph)
            .on_action(Message::EditorAction)
            .height(Length::Fill)
            .padding(10)
            .size(12)
            .style(theme::text_editor_style)
            .into()
    } else if let Some(items) = &file.markdown {
        let settings = iced::widget::markdown::Settings::with_text_size(14, crate::app_theme(app));
        let content = iced::widget::markdown::view(items, settings).map(|_| Message::Noop);
        scrollable(container(content).padding(10).width(Length::Fill))
            .height(Length::Fill)
            .into()
    } else {
        scrollable(
            container(
                text(file.content.text())
                    .font(iced::Font::MONOSPACE)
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
    if file.edit_mode && file.editable {
        section = section.push(
            row![
                text(if file.dirty { "Unsaved" } else { "Saved" })
                    .size(12)
                    .color(theme::palette().fg_muted),
                Space::new().width(Length::Fill),
                button(
                    row![
                        icons::icon(icons::ROLLBACK, 12., theme::palette().fg_muted),
                        text("Revert").size(12)
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                )
                .style(theme::secondary_button)
                .on_press_maybe(file.dirty.then_some(Message::RevertInspectedFile)),
                button(text("Save · Ctrl+S").size(12))
                    .style(theme::primary_button)
                    .on_press_maybe(
                        (file.dirty && file.validation_error.is_none() && !file.external_conflict)
                            .then_some(Message::SaveInspectedFile)
                    ),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    } else if let Some(reason) = &file.read_only_reason {
        section = section.push(text(reason).size(11).color(theme::palette().fg_muted));
    }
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
        badges.wrap(),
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
    let previous = app.panes.previous.as_deref().filter(|prev| *prev != path);
    let matching_names = previous.is_some_and(|prev| prev.file_name() == path.file_name());
    let tab_label = |file: &Path, other: Option<&Path>| {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        if matching_names
            && let Some(other) = other
            && let Some(project) = app.active_project()
            && let Some((index, root)) = project.workspace_root(file)
        {
            if project
                .workspace_root(other)
                .is_some_and(|(_, other_root)| other_root == root)
            {
                // Start at the first different folder, even for deep sibling paths.
                let common = file
                    .ancestors()
                    .find(|dir| other.starts_with(dir))
                    .unwrap_or(&root);
                return file
                    .strip_prefix(common)
                    .unwrap_or(file)
                    .display()
                    .to_string();
            }
            return if index == 0 {
                format!("Primary · {name}")
            } else {
                format!("Member {index} · {name}")
            };
        }
        name.to_owned()
    };
    let active = tab_label(path, previous);
    let containing_dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.to_path_buf());

    let mut tabs = row![
        button(text(truncate(&active, 24)).size(12))
            .tab(Message::CycleFocus)
            .id("file-tab")
            .style(theme::segmented_item_button(true))
            .on_press(Message::Noop),
        icon_btn(
            icons::CLOSE,
            14.,
            theme::palette().fg_muted,
            Message::CloseInspector,
            "Close file"
        )
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if let Some(prev) = previous {
        let label = tab_label(prev, Some(path));
        tabs = tabs.push(with_tooltip(
            button(text(truncate(&label, if matching_names { 24 } else { 16 })).size(11))
                .tab(Message::CycleFocus)
                .style(theme::ghost_button)
                .on_press(Message::OpenWorkspaceFile(prev.to_owned())),
            label,
            iced::widget::tooltip::Position::Bottom,
        ));
    }
    let display_path = app
        .inspected_file
        .as_ref()
        .map(|f| f.display_path.as_str())
        .unwrap_or(&active);
    let mut body_col = column![
        tabs.wrap(),
        text(truncate(display_path, 85))
            .font(iced::Font::MONOSPACE)
            .size(11)
            .color(theme::palette().fg_subtle)
    ]
    .spacing(6);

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
