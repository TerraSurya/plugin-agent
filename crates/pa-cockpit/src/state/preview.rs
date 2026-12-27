//! Dependency graph resolution, token budget estimation, and MCP Gateway savings preview.

use std::collections::{BTreeMap, BTreeSet};

use pa_adapters::{
    GatewaySavingsPreview, MCP_GATEWAY_FIXED_OVERHEAD_TOKENS, estimate_gateway_savings,
};
use pa_core::{
    BudgetSummary, BudgetWarning, ComponentKind, ComponentOwnership, GraphPreview,
    InjectionStrategy, detect_overlapping_scopes, estimate_skill_dir_tokens, estimate_text_tokens,
    parse_skill_markdown, summarize_budget,
};

use super::Cockpit;
use super::catalog::make_selection_key;
use super::project::{ProjectEntry, folder_attribution_label};
use super::types::{CategoryBreakdown, DEFAULT_CONTEXT_LIMIT};

impl Cockpit {
    pub fn resolve_selected_with_deps(
        &self,
        project: &ProjectEntry,
    ) -> (Option<GraphPreview>, Vec<String>) {
        let mut skills_by_source: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut non_skill_keys: Vec<String> = Vec::new();

        for raw_key in &project.selected_ids {
            if let Some((src, _, _, comp)) = self.resolve_component(raw_key) {
                if comp.kind == ComponentKind::Skill {
                    skills_by_source
                        .entry(src.id.clone())
                        .or_default()
                        .push(comp.id.clone());
                } else {
                    non_skill_keys.push(make_selection_key(&src.id, &comp.id));
                }
            }
        }

        let mut merged_requested = Vec::new();
        let mut merged_resolved = Vec::new();
        let mut merged_transitive = Vec::new();
        let mut merged_edges = Vec::new();
        let mut ordered_keys = Vec::new();
        let mut seen = BTreeSet::new();

        for (source_id, requested_skills) in &skills_by_source {
            let Some(idx) = self.source_indices.get(source_id) else {
                continue;
            };
            let graph = idx.to_skill_graph();
            if let Ok(gp) = graph.preview_selection(requested_skills) {
                for id in &gp.requested {
                    merged_requested.push(make_selection_key(source_id, id));
                }
                for id in &gp.resolved_order {
                    let key = make_selection_key(source_id, id);
                    if seen.insert(key.clone()) {
                        ordered_keys.push(key.clone());
                    }
                    merged_resolved.push(key);
                }
                for pulled in &gp.transitive_additions {
                    merged_transitive.push(make_selection_key(source_id, pulled));
                }
                for (from, to) in &gp.edges {
                    merged_edges.push((
                        make_selection_key(source_id, from),
                        make_selection_key(source_id, to),
                    ));
                }
            } else {
                for id in requested_skills {
                    let key = make_selection_key(source_id, id);
                    if seen.insert(key.clone()) {
                        ordered_keys.push(key);
                    }
                }
            }
        }

        for key in non_skill_keys {
            if seen.insert(key.clone()) {
                ordered_keys.push(key);
            }
        }

        let preview = if merged_resolved.is_empty() {
            None
        } else {
            Some(GraphPreview {
                requested: merged_requested,
                resolved_order: merged_resolved,
                transitive_additions: merged_transitive,
                edges: merged_edges,
            })
        };

        (preview, ordered_keys)
    }

    pub fn compute_preview(&self) -> (Option<GraphPreview>, BudgetSummary, CategoryBreakdown) {
        let mut breakdown = CategoryBreakdown::default();
        let Some(project) = self.active_project() else {
            return (
                None,
                summarize_budget(&[], Some(DEFAULT_CONTEXT_LIMIT)),
                breakdown,
            );
        };
        if self.source_indices.is_empty()
            && project
                .cached_inventory
                .components
                .iter()
                .all(|c| c.ownership != ComponentOwnership::NativeUnmanaged)
        {
            return (
                None,
                summarize_budget(&[], Some(project.budget_limit)),
                breakdown,
            );
        }

        let (preview, resolved_keys) = if self.source_indices.is_empty() {
            (None, Vec::new())
        } else {
            self.resolve_selected_with_deps(project)
        };

        let mut estimates = Vec::new();
        let mut extra_tier1_tokens = 0usize;
        let mut extra_tier2_tokens = 0usize;
        let mut extra_warnings = Vec::new();
        let mut scope_items: Vec<(String, Vec<String>)> = Vec::new();
        let mut seen = BTreeSet::new();
        let use_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let mut gateway_skill_count = 0usize;

        for key in &resolved_keys {
            if !seen.insert(key.clone()) {
                continue;
            }
            let Some((_, src_root, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            let full_path = src_root.join(&comp.relative_path);
            let tok = match comp.kind {
                ComponentKind::Skill => match estimate_skill_dir_tokens(&full_path) {
                    Ok(rep) => {
                        let t3_extra = if self.include_tier3 {
                            rep.estimate.tier3_references_tokens
                        } else {
                            0
                        };
                        let active = rep.estimate.total_tokens + t3_extra;
                        if !rep.paths.is_empty() {
                            scope_items.push((key.clone(), rep.paths));
                        }
                        extra_warnings.extend(rep.warnings);
                        if use_gateway {
                            gateway_skill_count += 1;
                            continue;
                        }
                        extra_tier2_tokens += t3_extra;
                        estimates.push(rep.estimate);
                        active
                    }
                    Err(_) => {
                        if use_gateway {
                            gateway_skill_count += 1;
                            continue;
                        }
                        let fallback = estimate_text_tokens(&comp.description);
                        extra_tier2_tokens += fallback;
                        fallback
                    }
                },
                ComponentKind::Rule => {
                    let content = pa_core::read_regular_file_utf8_bounded(
                        &full_path,
                        pa_core::fs_guard::MAX_SKILL_BYTES,
                    )
                    .unwrap_or_default();
                    if let Ok(doc) = parse_skill_markdown(&content)
                        && !doc.paths.is_empty()
                    {
                        scope_items.push((key.clone(), doc.paths));
                    }
                    let t =
                        estimate_text_tokens(&content).max(estimate_text_tokens(&comp.description));
                    extra_tier1_tokens += t;
                    t
                }
                _ => {
                    let content = pa_core::read_regular_file_utf8_bounded(
                        &full_path,
                        pa_core::fs_guard::MAX_SKILL_BYTES,
                    )
                    .unwrap_or_default();
                    let t =
                        estimate_text_tokens(&content).max(estimate_text_tokens(&comp.description));
                    extra_tier2_tokens += t;
                    t
                }
            };

            match comp.kind {
                ComponentKind::Rule => {
                    breakdown.rules_tokens += tok;
                    breakdown.rules_items.push((comp.id.clone(), tok));
                }
                ComponentKind::Skill => {
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((comp.id.clone(), tok));
                }
                ComponentKind::McpServer => {
                    breakdown.mcp_tokens += tok;
                    breakdown.mcp_items.push((comp.id.clone(), tok));
                }
                ComponentKind::Hook | ComponentKind::Command => {
                    breakdown.hooks_tokens += tok;
                    breakdown.hooks_items.push((comp.id.clone(), tok));
                }
                ComponentKind::Agent => {
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((comp.id.clone(), tok));
                }
            }
        }

        if use_gateway && gateway_skill_count > 0 {
            extra_tier2_tokens += MCP_GATEWAY_FIXED_OVERHEAD_TOKENS;
            breakdown.mcp_tokens += MCP_GATEWAY_FIXED_OVERHEAD_TOKENS;
            breakdown.mcp_items.push((
                String::from("plugin-agent-gateway (MCP Gateway)"),
                MCP_GATEWAY_FIXED_OVERHEAD_TOKENS,
            ));
        }

        // Include pre-existing NativeUnmanaged disk components so Estimated Context Cost
        // reflects the real workspace footprint without double-counting managed items.
        for entry in &project.cached_inventory.components {
            if entry.ownership != ComponentOwnership::NativeUnmanaged {
                continue;
            }
            let folder_tag = folder_attribution_label(&entry.folder_role);
            let label = format!("{} (native · {})", entry.id, folder_tag);
            let t3_extra = if self.include_tier3 && entry.kind == ComponentKind::Skill {
                entry.token_estimate.tier3_references_tokens
            } else {
                0
            };
            let tok = entry.token_estimate.total_tokens + t3_extra;
            match entry.kind {
                ComponentKind::Rule => {
                    extra_tier1_tokens += entry.token_estimate.total_tokens;
                    breakdown.rules_tokens += tok;
                    breakdown.rules_items.push((label.clone(), tok));
                }
                ComponentKind::Skill => {
                    extra_tier1_tokens += entry.token_estimate.tier1_metadata_tokens;
                    extra_tier2_tokens += entry.token_estimate.tier2_body_tokens + t3_extra;
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((label.clone(), tok));
                }
                ComponentKind::Agent => {
                    extra_tier2_tokens += entry.token_estimate.total_tokens;
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((label.clone(), tok));
                }
                ComponentKind::McpServer => {
                    extra_tier2_tokens += entry.token_estimate.total_tokens;
                    breakdown.mcp_tokens += tok;
                    breakdown.mcp_items.push((label.clone(), tok));
                }
                ComponentKind::Hook | ComponentKind::Command => {
                    extra_tier2_tokens += entry.token_estimate.total_tokens;
                    breakdown.hooks_tokens += tok;
                    breakdown.hooks_items.push((label.clone(), tok));
                }
            }
            if !entry.paths.is_empty() {
                scope_items.push((label, entry.paths.clone()));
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

        let mut summary = summarize_budget(&estimates, Some(project.budget_limit));
        summary.tier1_always_on_tokens += extra_tier1_tokens;
        summary.tier2_on_demand_tokens += extra_tier2_tokens;
        summary.total_active_tokens =
            summary.tier1_always_on_tokens + summary.tier2_on_demand_tokens;
        summary.over_budget = summary
            .budget_limit
            .is_some_and(|limit| summary.total_active_tokens > limit);
        if summary.over_budget
            && let Some(limit) = summary.budget_limit
            && !summary
                .warnings
                .iter()
                .any(|w| matches!(w, BudgetWarning::OverBudget { .. }))
        {
            summary.warnings.push(BudgetWarning::OverBudget {
                total_active_tokens: summary.total_active_tokens,
                budget_limit: limit,
            });
        }
        summary.warnings.extend(extra_warnings);
        summary
            .warnings
            .extend(detect_overlapping_scopes(&scope_items, false));
        (preview, summary, breakdown)
    }

    /// Estimates Copy-vs-MCP-Gateway token footprint across the active project's
    /// resolved selected skills (including Tier 3 references when enabled).
    pub fn active_gateway_savings_preview(&self) -> GatewaySavingsPreview {
        let Some(project) = self.active_project() else {
            return GatewaySavingsPreview::default();
        };
        if project.selected_ids.is_empty() || self.source_indices.is_empty() {
            return GatewaySavingsPreview::default();
        }
        let (_, resolved_keys) = self.resolve_selected_with_deps(project);
        let mut seen = BTreeSet::new();
        let mut skill_tokens = 0usize;
        let mut skill_count = 0usize;

        for key in &resolved_keys {
            if !seen.insert(key.clone()) {
                continue;
            }
            let Some((_, src_root, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            if comp.kind != ComponentKind::Skill {
                continue;
            }
            skill_count += 1;
            let full_path = src_root.join(&comp.relative_path);
            let tok = match estimate_skill_dir_tokens(&full_path) {
                Ok(rep) => {
                    rep.estimate.total_tokens
                        + if self.include_tier3 {
                            rep.estimate.tier3_references_tokens
                        } else {
                            0
                        }
                }
                Err(_) => estimate_text_tokens(&comp.description),
            };
            skill_tokens += tok;
        }

        estimate_gateway_savings(skill_tokens, skill_count)
    }
}
