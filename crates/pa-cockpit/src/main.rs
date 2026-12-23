mod theme;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, row, rule, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Theme};
use pa_adapters::{
    DEFAULT_ECC_REPO_URL, DiscoveredComponent, UpstreamIndex, adapter_for, index_upstream_tree,
    resolve_head_sha,
};
use pa_core::{
    BudgetSummary, BudgetWarning, ComponentKind, DesiredInjection, GraphPreview, InjectionMode,
    InjectionReport, PlatformTarget, RiskTier, SyncActionKind, apply_project_injection,
    estimate_skill_dir_tokens, load_lockfile, save_lockfile, summarize_budget,
};

pub fn main() -> iced::Result {
    iced::application(Cockpit::boot, Cockpit::update, Cockpit::view)
        .title(Cockpit::title)
        .theme(Cockpit::theme)
        .window_size((1280.0, 800.0))
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum NavTab {
    #[default]
    Sources,
    ProjectInjector,
    DiffAndSync,
}

#[derive(Debug, Clone)]
enum Message {
    SelectTab(NavTab),
    SourcePathChanged(String),
    ReloadSource,
    SearchChanged(String),
    InspectComponent(String),
    ToggleComponent(String),
    PrimaryFolderChanged(String),
    MemberInputChanged(String),
    AddMemberFolder,
    RemoveMemberFolder(usize),
    ScopeGlobChanged(String),
    SelectPlatform(PlatformTarget),
    SelectMode(InjectionMode),
    BudgetLimitChanged(String),
    ComputeDryRun,
    ApplySync,
}

#[derive(Debug)]
struct Cockpit {
    active_tab: NavTab,
    source_path: String,
    search_query: String,
    index: Option<UpstreamIndex>,
    selected_ids: BTreeSet<String>,
    inspected_id: Option<String>,
    primary_folder: String,
    member_input: String,
    member_folders: Vec<String>,
    scope_glob: String,
    target_platform: PlatformTarget,
    injection_mode: InjectionMode,
    budget_limit_input: String,
    last_report: Option<InjectionReport>,
    status_message: String,
}

impl Cockpit {
    fn boot() -> Self {
        let mut app = Self {
            active_tab: NavTab::Sources,
            source_path: String::from("plugins"),
            search_query: String::new(),
            index: None,
            selected_ids: BTreeSet::new(),
            inspected_id: None,
            primary_folder: String::from("/tmp/pa-cockpit-demo"),
            member_input: String::new(),
            member_folders: Vec::new(),
            scope_glob: String::new(),
            target_platform: PlatformTarget::Antigravity,
            injection_mode: InjectionMode::LocalOverlay,
            budget_limit_input: String::from("4000"),
            last_report: None,
            status_message: format!("Ready · ECC upstream: {DEFAULT_ECC_REPO_URL}"),
        };
        app.reload_source_index();
        app
    }

    fn title(&self) -> String {
        String::from("Plugin Agent Cockpit")
    }

    fn theme(&self) -> Theme {
        Theme::Dark
    }

    fn budget_limit(&self) -> Option<usize> {
        self.budget_limit_input.trim().parse::<usize>().ok()
    }

    fn reload_source_index(&mut self) {
        let root = PathBuf::from(self.source_path.trim());
        let sha = resolve_head_sha(&root).ok();
        match index_upstream_tree("local", &self.source_path, "main", sha, &root) {
            Ok(idx) => {
                let count = idx.components.len();
                if self.inspected_id.is_none() {
                    self.inspected_id = idx.components.first().map(|c| c.id.clone());
                }
                self.status_message = format!(
                    "Indexed {count} component(s) @ {}",
                    idx.commit_sha
                        .as_deref()
                        .map(|s| &s[..s.len().min(7)])
                        .unwrap_or("unversioned")
                );
                self.index = Some(idx);
            }
            Err(err) => {
                self.status_message = format!("Source unavailable: {err}");
                self.index = None;
            }
        }
    }

    fn filtered_components(&self) -> Vec<&DiscoveredComponent> {
        let Some(index) = &self.index else {
            return Vec::new();
        };
        let q = self.search_query.trim().to_ascii_lowercase();
        index
            .components
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.id.to_ascii_lowercase().contains(&q)
                    || c.description.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    fn compute_preview(&self) -> (Option<GraphPreview>, BudgetSummary) {
        let Some(index) = &self.index else {
            return (None, summarize_budget(&[], self.budget_limit()));
        };
        let requested: Vec<String> = self
            .selected_ids
            .iter()
            .filter(|id| {
                index
                    .components
                    .iter()
                    .any(|c| &c.id == *id && c.kind == ComponentKind::Skill)
            })
            .cloned()
            .collect();

        if requested.is_empty() {
            return (None, summarize_budget(&[], self.budget_limit()));
        }

        let graph = index.to_skill_graph();
        let preview = graph.preview_selection(&requested).ok();
        let resolved = preview
            .as_ref()
            .map(|p| p.resolved_order.clone())
            .unwrap_or(requested);

        let src_root = Path::new(self.source_path.trim());
        let mut estimates = Vec::new();
        let mut extra_warnings = Vec::new();

        for id in &resolved {
            if let Some(comp) = index.components.iter().find(|c| &c.id == id)
                && let Ok(rep) = estimate_skill_dir_tokens(&src_root.join(&comp.relative_path))
            {
                extra_warnings.extend(rep.warnings);
                estimates.push(rep.estimate);
            }
        }
        if let Some(gp) = &preview {
            for pulled in &gp.transitive_additions {
                let required_by: Vec<String> = gp
                    .edges
                    .iter()
                    .filter(|(_, to)| to == pulled)
                    .map(|(from, _)| from.clone())
                    .collect();
                extra_warnings.push(BudgetWarning::TransitiveDependency {
                    pulled_id: pulled.clone(),
                    required_by,
                });
            }
        }

        let mut summary = summarize_budget(&estimates, self.budget_limit());
        summary.warnings.extend(extra_warnings);
        (preview, summary)
    }

    fn run_injection(&mut self, dry_run: bool) {
        let Some(index) = &self.index else {
            self.status_message = String::from("Load a valid source directory before syncing.");
            return;
        };
        if self.selected_ids.is_empty() {
            self.status_message = String::from("Select at least one component in Sources first.");
            return;
        }

        let project = PathBuf::from(self.primary_folder.trim());
        let src_root = PathBuf::from(self.source_path.trim());
        let adapter = adapter_for(self.target_platform);
        let scope_paths: Vec<String> = self
            .scope_glob
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();

        let (preview, _) = self.compute_preview();
        let target_ids: Vec<String> = preview
            .map(|p| p.resolved_order)
            .unwrap_or_else(|| self.selected_ids.iter().cloned().collect());

        let mut desired = Vec::new();
        for id in &target_ids {
            if let Some(comp) = index.components.iter().find(|c| &c.id == id) {
                let full_src = src_root.join(&comp.relative_path);
                let Ok(content) = fs::read(&full_src) else {
                    self.status_message = format!("Failed reading {}", full_src.display());
                    return;
                };
                let target_rel = adapter
                    .skill_target_path(Path::new(""), &comp.id)
                    .to_string_lossy()
                    .replace('\\', "/");
                desired.push(DesiredInjection {
                    component_id: comp.id.clone(),
                    source_id: index.source_id.clone(),
                    source_url: index.source_url.clone(),
                    commit_sha: index.commit_sha.clone(),
                    risk_tier: comp.risk_tier,
                    mode: self.injection_mode,
                    target_rel_path: target_rel,
                    content,
                    scope_paths: scope_paths.clone(),
                });
            }
        }

        let prev_lock = match load_lockfile(&project) {
            Ok(lock) => lock,
            Err(err) => {
                self.status_message = format!("Failed reading lockfile: {err}");
                return;
            }
        };

        match apply_project_injection(&project, &prev_lock, &BTreeMap::new(), &desired, dry_run) {
            Ok(report) => {
                if !dry_run && self.injection_mode == InjectionMode::TeamCommitted {
                    let _ = save_lockfile(&project, &report.updated_lockfile);
                }
                self.status_message = if dry_run {
                    format!(
                        "Dry-run: {} write(s), {} removal(s), {} conflict(s)",
                        report.written_files.len(),
                        report.removed_files.len(),
                        report.skipped_conflicts.len()
                    )
                } else {
                    format!(
                        "Synced: {} written, {} excluded in .git/info/exclude, {} conflict(s)",
                        report.written_files.len(),
                        report.excluded_overlay_paths.len(),
                        report.skipped_conflicts.len()
                    )
                };
                self.last_report = Some(report);
            }
            Err(err) => {
                self.status_message = format!("Sync failed: {err}");
            }
        }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::SelectTab(tab) => {
                self.active_tab = tab;
                if tab == NavTab::DiffAndSync && !self.selected_ids.is_empty() {
                    self.run_injection(true);
                }
            }
            Message::SourcePathChanged(v) => self.source_path = v,
            Message::ReloadSource => self.reload_source_index(),
            Message::SearchChanged(v) => self.search_query = v,
            Message::InspectComponent(id) => self.inspected_id = Some(id),
            Message::ToggleComponent(id) => {
                if !self.selected_ids.remove(&id) {
                    self.selected_ids.insert(id.clone());
                }
                self.inspected_id = Some(id);
            }
            Message::PrimaryFolderChanged(v) => self.primary_folder = v,
            Message::MemberInputChanged(v) => self.member_input = v,
            Message::AddMemberFolder => {
                let trimmed = self.member_input.trim();
                if !trimmed.is_empty() && !self.member_folders.iter().any(|m| m == trimmed) {
                    self.member_folders.push(trimmed.to_string());
                    self.member_input.clear();
                }
            }
            Message::RemoveMemberFolder(idx) => {
                if idx < self.member_folders.len() {
                    self.member_folders.remove(idx);
                }
            }
            Message::ScopeGlobChanged(v) => self.scope_glob = v,
            Message::SelectPlatform(p) => self.target_platform = p,
            Message::SelectMode(m) => self.injection_mode = m,
            Message::BudgetLimitChanged(v) => self.budget_limit_input = v,
            Message::ComputeDryRun => self.run_injection(true),
            Message::ApplySync => self.run_injection(false),
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let (preview, budget) = self.compute_preview();

        let sidebar = self.view_sidebar(&budget);
        let main_view = match self.active_tab {
            NavTab::Sources => self.view_sources(preview.as_ref()),
            NavTab::ProjectInjector => self.view_injector(&budget),
            NavTab::DiffAndSync => self.view_diff_and_sync(&budget),
        };

        let body = container(main_view)
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::app_bg);

        row![sidebar, body]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn view_sidebar(&self, budget: &BudgetSummary) -> Element<'_, Message> {
        let top = column![
            text("Plugin Agent").size(16).color(theme::FG),
            text("Cockpit v0.1.0 · dwlux monochrome")
                .size(11)
                .color(theme::FG_SUBTLE),
            rule::horizontal(1),
            nav_item("Sources (ECC)", NavTab::Sources, self.active_tab),
            nav_item("Project Injector", NavTab::ProjectInjector, self.active_tab),
            nav_item("Diff & Sync", NavTab::DiffAndSync, self.active_tab),
        ]
        .spacing(8);

        let meter_color = if budget.over_budget {
            theme::TIER1_AMBER
        } else {
            theme::FG
        };
        let limit_str = budget
            .budget_limit
            .map(|l| l.to_string())
            .unwrap_or_else(|| "∞".into());
        let budget_card = container(
            column![
                row![
                    text("TOKEN BUDGET").size(10).color(theme::FG_SUBTLE),
                    text(format!("{} / {limit_str}", budget.total_active_tokens))
                        .size(11)
                        .color(meter_color),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(format!(
                    "T1 {} · T2 {} · T3 {}",
                    budget.tier1_always_on_tokens,
                    budget.tier2_on_demand_tokens,
                    budget.tier3_references_tokens
                ))
                .size(10)
                .color(theme::FG_MUTED),
                text(if budget.over_budget {
                    "Over budget — review selection"
                } else {
                    "Read-only budget meter (v0.1.0)"
                })
                .size(10)
                .color(if budget.over_budget {
                    theme::TIER1_AMBER
                } else {
                    theme::FG_SUBTLE
                }),
            ]
            .spacing(6),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::elevated_card_style);

        let sync_btn = button(
            text(format!("Preview Sync ({})", self.selected_ids.len()))
                .size(12)
                .align_x(iced::alignment::Horizontal::Center)
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding([10, 14])
        .style(theme::primary_button)
        .on_press(Message::SelectTab(NavTab::DiffAndSync));

        let footer = column![budget_card, sync_btn].spacing(10);

        container(
            column![top, container(text("")).height(Length::Fill), footer].height(Length::Fill),
        )
        .padding(16)
        .width(Length::Fixed(244.0))
        .height(Length::Fill)
        .style(theme::sidebar_style)
        .into()
    }

    fn view_sources(&self, preview: Option<&GraphPreview>) -> Element<'_, Message> {
        let header = row![
            column![
                text("Sources (ECC & Local)").size(22).color(theme::FG),
                text(&self.status_message).size(11).color(theme::FG_SUBTLE),
            ]
            .spacing(4)
            .width(Length::Fill),
            button(text("Reload SHA").size(12))
                .padding([8, 14])
                .style(theme::secondary_button)
                .on_press(Message::ReloadSource),
        ]
        .align_y(Alignment::Center)
        .spacing(12);

        let controls = row![
            text_input("Source directory (e.g. plugins)", &self.source_path)
                .on_input(Message::SourcePathChanged)
                .padding(8)
                .style(theme::monochrome_input)
                .width(Length::Fixed(280.0)),
            text_input("Search skills, rules, agents...", &self.search_query)
                .on_input(Message::SearchChanged)
                .padding(8)
                .style(theme::monochrome_input)
                .width(Length::Fill),
        ]
        .spacing(10);

        let rows: Vec<Element<'_, Message>> = self
            .filtered_components()
            .into_iter()
            .map(|comp| {
                let is_selected = self.selected_ids.contains(&comp.id);
                let is_inspected = self.inspected_id.as_deref() == Some(comp.id.as_str());
                let (tier_label, tier_color) = risk_badge_spec(comp.risk_tier);

                let row_content = row![
                    button(text(if is_selected { "[x]" } else { "[ ]" }).size(12))
                        .padding([4, 8])
                        .style(if is_selected {
                            theme::primary_button
                        } else {
                            theme::secondary_button
                        })
                        .on_press(Message::ToggleComponent(comp.id.clone())),
                    column![
                        text(&comp.id).size(13).color(theme::FG),
                        text(&comp.description).size(11).color(theme::FG_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    text(format!("~{} tok", comp.estimated_tokens))
                        .size(11)
                        .color(theme::FG_SUBTLE),
                    container(text(tier_label).size(10).color(tier_color))
                        .padding([3, 8])
                        .style(theme::badge_style(tier_color)),
                    button(text("Inspect").size(11))
                        .padding([4, 10])
                        .style(theme::secondary_button)
                        .on_press(Message::InspectComponent(comp.id.clone())),
                ]
                .spacing(10)
                .align_y(Alignment::Center);

                container(row_content)
                    .padding([10, 14])
                    .width(Length::Fill)
                    .style(if is_inspected {
                        theme::elevated_card_style
                    } else {
                        theme::card_style
                    })
                    .into()
            })
            .collect();

        let list_panel = scrollable(column(rows).spacing(8)).height(Length::Fill);

        let inspector = self.view_inspector(preview);

        column![
            header,
            controls,
            row![
                container(list_panel)
                    .width(Length::Fill)
                    .height(Length::Fill),
                inspector,
            ]
            .spacing(16)
            .height(Length::Fill),
        ]
        .spacing(16)
        .height(Length::Fill)
        .into()
    }

    fn view_inspector(&self, preview: Option<&GraphPreview>) -> Element<'_, Message> {
        let mut col = column![text("Inspector").size(15).color(theme::FG)].spacing(10);

        if let (Some(idx), Some(id)) = (&self.index, &self.inspected_id)
            && let Some(comp) = idx.components.iter().find(|c| &c.id == id)
        {
            col = col
                .push(text(&comp.id).size(14).color(theme::FG))
                .push(
                    text(format!(
                        "Kind: {:?}\nRisk: {:?}\nHash: {}\nPath: {}",
                        comp.kind,
                        comp.risk_tier,
                        &comp.content_hash[..comp.content_hash.len().min(12)],
                        comp.relative_path.display()
                    ))
                    .size(11)
                    .color(theme::FG_MUTED),
                )
                .push(rule::horizontal(1))
                .push(
                    text(if comp.references.is_empty() {
                        String::from("Dependencies: none")
                    } else {
                        format!("Dependencies: {}", comp.references.join(", "))
                    })
                    .size(11)
                    .color(theme::FG_SUBTLE),
                );
        } else {
            col = col.push(
                text("Select a component to inspect SHA, risk tier, and dependencies.")
                    .size(11)
                    .color(theme::FG_SUBTLE),
            );
        }

        if let Some(gp) = preview {
            col = col
                .push(rule::horizontal(1))
                .push(text("Dependency Closure").size(12).color(theme::FG))
                .push(
                    text(format!(
                        "Resolved: {}\nTransitive: {}",
                        gp.resolved_order.join(" → "),
                        if gp.transitive_additions.is_empty() {
                            String::from("none")
                        } else {
                            gp.transitive_additions.join(", ")
                        }
                    ))
                    .size(11)
                    .color(theme::FG_MUTED),
                );
        }

        container(col)
            .padding(16)
            .width(Length::Fixed(300.0))
            .height(Length::Fill)
            .style(theme::card_style)
            .into()
    }

    fn view_injector(&self, budget: &BudgetSummary) -> Element<'_, Message> {
        let platform_row = row(PlatformTarget::ALL.into_iter().map(|target| {
            let active = self.target_platform == target;
            button(text(target.as_str()).size(12))
                .padding([6, 12])
                .style(if active {
                    theme::primary_button
                } else {
                    theme::secondary_button
                })
                .on_press(Message::SelectPlatform(target))
                .into()
        }))
        .spacing(8);

        let mode_row = row![
            button(text("Local Overlay (.git/info/exclude)").size(12))
                .padding([6, 12])
                .style(if self.injection_mode == InjectionMode::LocalOverlay {
                    theme::primary_button
                } else {
                    theme::secondary_button
                })
                .on_press(Message::SelectMode(InjectionMode::LocalOverlay)),
            button(text("Team-Committed (lock.json)").size(12))
                .padding([6, 12])
                .style(if self.injection_mode == InjectionMode::TeamCommitted {
                    theme::primary_button
                } else {
                    theme::secondary_button
                })
                .on_press(Message::SelectMode(InjectionMode::TeamCommitted)),
        ]
        .spacing(8);

        let member_rows: Vec<Element<'_, Message>> = self
            .member_folders
            .iter()
            .enumerate()
            .map(|(i, folder)| {
                row![
                    text(folder)
                        .size(12)
                        .color(theme::FG_MUTED)
                        .width(Length::Fill),
                    button(text("Remove").size(11))
                        .padding([4, 10])
                        .style(theme::secondary_button)
                        .on_press(Message::RemoveMemberFolder(i)),
                ]
                .align_y(Alignment::Center)
                .spacing(8)
                .into()
            })
            .collect();

        let folders_card = container(
            column![
                text("Workspace Folders (Injected into Primary Folder only)")
                    .size(14)
                    .color(theme::FG),
                text("Primary Folder").size(11).color(theme::FG_SUBTLE),
                text_input("/path/to/primary-project", &self.primary_folder)
                    .on_input(Message::PrimaryFolderChanged)
                    .padding(8)
                    .style(theme::monochrome_input),
                text("Member Folders").size(11).color(theme::FG_SUBTLE),
                row![
                    text_input("/path/to/member-folder", &self.member_input)
                        .on_input(Message::MemberInputChanged)
                        .padding(8)
                        .style(theme::monochrome_input)
                        .width(Length::Fill),
                    button(text("Add Member").size(12))
                        .padding([8, 14])
                        .style(theme::secondary_button)
                        .on_press(Message::AddMemberFolder),
                ]
                .spacing(8),
                column(member_rows).spacing(6),
                text("Optional paths: globs (comma-separated, e.g. crates/**, apps/web/**)")
                    .size(11)
                    .color(theme::FG_SUBTLE),
                text_input("crates/**", &self.scope_glob)
                    .on_input(Message::ScopeGlobChanged)
                    .padding(8)
                    .style(theme::monochrome_input),
            ]
            .spacing(10),
        )
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_style);

        let target_card = container(
            column![
                text("Target Platform, Git Mode & Token Budget")
                    .size(14)
                    .color(theme::FG),
                platform_row,
                mode_row,
                row![
                    text("Token Budget Limit:").size(12).color(theme::FG_MUTED),
                    text_input("4000", &self.budget_limit_input)
                        .on_input(Message::BudgetLimitChanged)
                        .padding(6)
                        .style(theme::monochrome_input)
                        .width(Length::Fixed(120.0)),
                    text(format!(
                        "Active: {} tok ({} warnings)",
                        budget.total_active_tokens,
                        budget.warnings.len()
                    ))
                    .size(12)
                    .color(if budget.over_budget {
                        theme::TIER1_AMBER
                    } else {
                        theme::FG_SUBTLE
                    }),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_style);

        scrollable(
            column![
                text("Project Injector (Multi-Folder)")
                    .size(22)
                    .color(theme::FG),
                text("1 Primary Folder + Member Folders · State separated into manifest.toml / lock.json / Local Overlay.")
                    .size(11)
                    .color(theme::FG_SUBTLE),
                folders_card,
                target_card,
            ]
            .spacing(16),
        )
        .height(Length::Fill)
        .into()
    }

    fn view_diff_and_sync(&self, budget: &BudgetSummary) -> Element<'_, Message> {
        let actions = row![
            column![
                text("Diff & Sync Preview").size(22).color(theme::FG),
                text(&self.status_message).size(11).color(theme::FG_SUBTLE),
            ]
            .spacing(4)
            .width(Length::Fill),
            button(text("Refresh Dry-Run").size(12))
                .padding([8, 14])
                .style(theme::secondary_button)
                .on_press(Message::ComputeDryRun),
            button(text("Apply Atomic Sync").size(12))
                .padding([8, 16])
                .style(theme::primary_button)
                .on_press(Message::ApplySync),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let mut changes_col =
            column![text("Planned File Changes").size(14).color(theme::FG)].spacing(8);
        if let Some(report) = &self.last_report {
            if report.plan.changes.is_empty() {
                changes_col = changes_col.push(
                    text("No changes planned (workspace is up to date).")
                        .size(12)
                        .color(theme::FG_MUTED),
                );
            } else {
                for ch in &report.plan.changes {
                    let (lbl, color) = match ch.action {
                        SyncActionKind::Create => ("CREATE", theme::FG),
                        SyncActionKind::Update => ("UPDATE", theme::FG),
                        SyncActionKind::Unchanged => ("UNCHANGED", theme::FG_SUBTLE),
                        SyncActionKind::Remove => ("REMOVE", theme::TIER1_AMBER),
                        SyncActionKind::ConflictLocalModified => ("CONFLICT", theme::TIER2_RED),
                    };
                    changes_col = changes_col.push(
                        container(
                            row![
                                text(&ch.relative_path)
                                    .size(12)
                                    .color(theme::FG)
                                    .width(Length::Fill),
                                container(text(lbl).size(10).color(color))
                                    .padding([3, 8])
                                    .style(theme::badge_style(color)),
                            ]
                            .align_y(Alignment::Center),
                        )
                        .padding([10, 14])
                        .width(Length::Fill)
                        .style(theme::card_style),
                    );
                }
            }
        } else {
            changes_col = changes_col.push(
                text("Select skills in Sources, then click Refresh Dry-Run to inspect exact file changes.")
                    .size(12)
                    .color(theme::FG_MUTED),
            );
        }

        let mut warn_col =
            column![text("Pre-Sync Diagnostics").size(14).color(theme::FG)].spacing(6);
        if budget.warnings.is_empty() {
            warn_col = warn_col.push(
                text("0 warnings · within budget")
                    .size(12)
                    .color(theme::FG_SUBTLE),
            );
        } else {
            for w in &budget.warnings {
                warn_col =
                    warn_col.push(text(format!("• {w:?}")).size(11).color(theme::TIER1_AMBER));
            }
        }

        scrollable(
            column![
                actions,
                container(changes_col)
                    .padding(16)
                    .width(Length::Fill)
                    .style(theme::elevated_card_style),
                container(warn_col)
                    .padding(16)
                    .width(Length::Fill)
                    .style(theme::card_style),
            ]
            .spacing(16),
        )
        .height(Length::Fill)
        .into()
    }
}

fn nav_item(label: &str, tab: NavTab, active: NavTab) -> Element<'_, Message> {
    let is_active = tab == active;
    let text_label = if is_active {
        format!("•  {label}")
    } else {
        label.to_string()
    };
    button(text(text_label).size(13))
        .width(Length::Fill)
        .padding([9, 12])
        .style(theme::nav_button(is_active))
        .on_press(Message::SelectTab(tab))
        .into()
}

fn risk_badge_spec(tier: RiskTier) -> (&'static str, iced::Color) {
    match tier {
        RiskTier::Tier0Declarative => ("TIER 0", theme::FG_MUTED),
        RiskTier::Tier1Executable => ("TIER 1", theme::TIER1_AMBER),
        RiskTier::Tier2Runtime => ("TIER 2", theme::TIER2_RED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_navigation_tabs_and_manages_member_folders() {
        let mut app = Cockpit::boot();
        assert_eq!(app.active_tab, NavTab::Sources);

        app.update(Message::SelectTab(NavTab::ProjectInjector));
        assert_eq!(app.active_tab, NavTab::ProjectInjector);

        app.update(Message::MemberInputChanged("/tmp/member-a".into()));
        app.update(Message::AddMemberFolder);
        assert_eq!(app.member_folders, vec!["/tmp/member-a"]);

        app.update(Message::RemoveMemberFolder(0));
        assert!(app.member_folders.is_empty());

        app.update(Message::SelectTab(NavTab::DiffAndSync));
        assert_eq!(app.active_tab, NavTab::DiffAndSync);
    }

    #[test]
    fn toggles_selection_and_computes_dry_run_plan() {
        let mut app = Cockpit::boot();
        let plugins_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .join("plugins");
        app.update(Message::SourcePathChanged(
            plugins_dir.to_string_lossy().into_owned(),
        ));
        app.update(Message::ReloadSource);
        assert!(app.index.as_ref().is_some_and(|i| !i.components.is_empty()));

        app.update(Message::ToggleComponent("artcraft-gridcraft".into()));
        let (preview, budget) = app.compute_preview();
        assert!(preview.is_some());
        assert!(budget.total_active_tokens > 0);

        app.update(Message::ComputeDryRun);
        assert!(
            app.last_report
                .as_ref()
                .is_some_and(|r| r.dry_run && !r.written_files.is_empty())
        );
    }
}
