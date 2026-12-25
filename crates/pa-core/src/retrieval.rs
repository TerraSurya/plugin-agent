use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::CoreResult;
use crate::graph::SkillGraph;

/// Minimal skill record used for deterministic graph-based retrieval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillCandidate {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub tokens: usize,
}

/// Configuration for context-budgeted dependency-graph retrieval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalRequest {
    pub query: String,
    pub budget_tokens: usize,
    pub max_seeds: usize,
    pub damping: f64,
    pub iterations: usize,
    pub reverse_weight: f64,
}

impl Default for RetrievalRequest {
    fn default() -> Self {
        Self {
            query: String::new(),
            budget_tokens: 0,
            max_seeds: 5,
            damping: 0.85,
            iterations: 20,
            reverse_weight: 0.5,
        }
    }
}

impl RetrievalRequest {
    /// Creates a request with default reverse-aware PPR parameters.
    pub fn new(query: impl Into<String>, budget_tokens: usize) -> Self {
        Self {
            query: query.into(),
            budget_tokens,
            ..Self::default()
        }
    }
}

/// Output of context-budgeted dependency-graph retrieval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalResult {
    /// Selected skill IDs in topological order (prerequisites before dependents).
    pub selected: Vec<String>,
    /// Positive-scored candidates ranked by score descending, then ID ascending.
    pub scores: Vec<(String, f64)>,
    /// Total tokens across all selected skills (including pulled-in prerequisites).
    pub total_tokens: usize,
    /// Ranked candidates whose full prerequisite closure did not fit the remaining budget.
    pub dropped: Vec<String>,
    /// Unknown dependency references encountered as `(skill_id, missing_dep_id)`.
    pub missing_dependencies: Vec<(String, String)>,
}

fn tokenize(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|tok| tok.chars().count() >= 2)
        .map(str::to_string)
        .collect()
}

fn dedup_candidates(candidates: &[SkillCandidate]) -> BTreeMap<&str, &SkillCandidate> {
    let mut by_id = BTreeMap::new();
    for candidate in candidates {
        by_id.insert(candidate.id.as_str(), candidate);
    }
    by_id
}

/// Computes deterministic lexical relevance scores for candidates against `query`.
///
/// Lowercases and splits on non-alphanumeric boundaries, ignoring tokens shorter
/// than 2 characters. A hit in `name` contributes `3.0` and a hit in `description`
/// contributes `1.0`.
pub fn lexical_scores(query: &str, candidates: &[SkillCandidate]) -> BTreeMap<String, f64> {
    let query_tokens = tokenize(query);
    let mut scores = BTreeMap::new();
    if query_tokens.is_empty() {
        return scores;
    }

    let by_id = dedup_candidates(candidates);
    for candidate in by_id.into_values() {
        let name_tokens = tokenize(&candidate.name);
        let desc_tokens = tokenize(&candidate.description);

        let mut score = 0.0_f64;
        for q in &query_tokens {
            if name_tokens.contains(q) {
                score += 3.0;
            }
            if desc_tokens.contains(q) {
                score += 1.0;
            }
        }

        if score > 0.0 {
            scores.insert(candidate.id.clone(), score);
        }
    }

    scores
}

/// Computes deterministic reverse-aware personalized PageRank over the skill graph.
///
/// Mass flows from dependent to dependency with weight `1.0`, and from dependency
/// back to dependent with weight `reverse_weight`. Teleports return to the normalized
/// seed distribution. Non-finite parameters (`NaN`/`Infinity`) are sanitized safely.
pub fn personalized_pagerank(
    candidates: &[SkillCandidate],
    seeds: &BTreeMap<String, f64>,
    damping: f64,
    iterations: usize,
    reverse_weight: f64,
) -> BTreeMap<String, f64> {
    let by_id = dedup_candidates(candidates);
    let known: BTreeSet<&str> = by_id.keys().copied().collect();
    if known.is_empty() {
        return BTreeMap::new();
    }

    let mut raw_seeds = BTreeMap::new();
    let mut max_seed = 0.0_f64;
    for (id, weight) in seeds {
        if known.contains(id.as_str()) && weight.is_finite() && *weight > 0.0 {
            raw_seeds.insert(id.clone(), *weight);
            if *weight > max_seed {
                max_seed = *weight;
            }
        }
    }
    if raw_seeds.is_empty() || max_seed <= 0.0 {
        return BTreeMap::new();
    }

    // Scale by max_seed first to prevent f64 overflow when summing very large finite weights.
    let mut seed_sum = 0.0_f64;
    for val in raw_seeds.values_mut() {
        *val /= max_seed;
        seed_sum += *val;
    }
    if !seed_sum.is_finite() || seed_sum <= 0.0 {
        return BTreeMap::new();
    }

    let mut teleport: BTreeMap<String, f64> = BTreeMap::new();
    for id in &known {
        let val = raw_seeds.get(*id).copied().unwrap_or(0.0) / seed_sum;
        teleport.insert((*id).to_string(), val);
    }

    // Weighted directed edges: node -> (neighbor -> weight).
    // Insert all forward edges before reverse edges so mutual 2-cycles are
    // independent of candidate slice order.
    let mut outgoing: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for id in &known {
        outgoing.insert((*id).to_string(), BTreeMap::new());
    }
    let rev_w = if reverse_weight.is_finite() {
        reverse_weight.max(0.0)
    } else {
        0.0
    };
    for candidate in by_id.values() {
        for dep in &candidate.depends_on {
            if dep == &candidate.id || !known.contains(dep.as_str()) {
                continue;
            }
            if let Some(adj) = outgoing.get_mut(&candidate.id) {
                adj.entry(dep.clone()).or_insert(1.0);
            }
        }
    }
    if rev_w > 0.0 {
        for candidate in by_id.values() {
            for dep in &candidate.depends_on {
                if dep == &candidate.id || !known.contains(dep.as_str()) {
                    continue;
                }
                if let Some(adj) = outgoing.get_mut(dep) {
                    adj.entry(candidate.id.clone()).or_insert(rev_w);
                }
            }
        }
    }

    let d = if damping.is_finite() {
        damping.clamp(0.0, 1.0)
    } else {
        0.85
    };
    let mut rank = teleport.clone();

    for _ in 0..iterations {
        let mut next: BTreeMap<String, f64> = BTreeMap::new();
        for (id, p_val) in &teleport {
            next.insert(id.clone(), (1.0 - d) * *p_val);
        }

        for (node, adj) in &outgoing {
            let r = rank.get(node).copied().unwrap_or(0.0);
            if r == 0.0 {
                continue;
            }
            let total_weight: f64 = adj.values().copied().sum();
            if total_weight <= 0.0 {
                // Dangling node: redistribute mass back to teleport vector.
                for (seed_id, p_val) in &teleport {
                    if *p_val > 0.0
                        && let Some(slot) = next.get_mut(seed_id)
                    {
                        *slot += d * r * *p_val;
                    }
                }
            } else {
                for (neighbor, weight) in adj {
                    if let Some(slot) = next.get_mut(neighbor) {
                        *slot += d * r * (*weight / total_weight);
                    }
                }
            }
        }

        rank = next;
    }

    rank
}

/// Ranks candidates with lexical seeding + reverse-aware PPR, then greedily packs
/// complete prerequisite closures within `request.budget_tokens`.
pub fn retrieve_within_budget(
    candidates: &[SkillCandidate],
    request: &RetrievalRequest,
) -> CoreResult<RetrievalResult> {
    let by_id = dedup_candidates(candidates);

    let mut graph = SkillGraph::new();
    let mut missing_dependencies = Vec::new();
    for (id, candidate) in &by_id {
        let mut valid_deps = Vec::new();
        let mut seen_deps = BTreeSet::new();
        for dep in &candidate.depends_on {
            if !seen_deps.insert(dep.as_str()) {
                continue;
            }
            if by_id.contains_key(dep.as_str()) {
                valid_deps.push(dep.clone());
            } else {
                missing_dependencies.push(((*id).to_string(), dep.clone()));
            }
        }
        graph.add_skill(*id, valid_deps);
    }

    let lexical = lexical_scores(&request.query, candidates);
    let mut ranked_seeds: Vec<(String, f64)> = lexical.into_iter().collect();
    ranked_seeds.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked_seeds.truncate(request.max_seeds);

    if ranked_seeds.is_empty() {
        return Ok(RetrievalResult {
            selected: Vec::new(),
            scores: Vec::new(),
            total_tokens: 0,
            dropped: Vec::new(),
            missing_dependencies,
        });
    }

    let seed_map: BTreeMap<String, f64> = ranked_seeds.into_iter().collect();
    let ppr = personalized_pagerank(
        candidates,
        &seed_map,
        request.damping,
        request.iterations,
        request.reverse_weight,
    );

    let mut scores: Vec<(String, f64)> = ppr.into_iter().filter(|(_, s)| *s > 0.0).collect();
    scores.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut selected_set = BTreeSet::new();
    let mut total_tokens = 0_usize;
    let mut dropped = Vec::new();

    for (id, _) in &scores {
        if selected_set.contains(id) {
            continue;
        }
        let closure = graph.resolve_closure(std::slice::from_ref(id))?;
        let mut additional_tokens = 0_usize;
        for node in &closure {
            if !selected_set.contains(node) {
                let tok = by_id.get(node.as_str()).map_or(0, |c| c.tokens);
                additional_tokens = additional_tokens.saturating_add(tok);
            }
        }

        match total_tokens.checked_add(additional_tokens) {
            Some(next_total) if next_total <= request.budget_tokens => {
                total_tokens = next_total;
                for node in closure {
                    selected_set.insert(node);
                }
            }
            _ => {
                dropped.push(id.clone());
            }
        }
    }

    let selected = if selected_set.is_empty() {
        Vec::new()
    } else {
        let roots: Vec<String> = selected_set.into_iter().collect();
        graph.resolve_closure(&roots)?
    };

    Ok(RetrievalResult {
        selected,
        scores,
        total_tokens,
        dropped,
        missing_dependencies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;

    fn cand(
        id: &str,
        name: &str,
        description: &str,
        depends_on: &[&str],
        tokens: usize,
    ) -> SkillCandidate {
        SkillCandidate {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            depends_on: depends_on.iter().map(|s| (*s).to_string()).collect(),
            tokens,
        }
    }

    #[test]
    fn dependent_match_pulls_in_prerequisite_closure_in_topo_order() {
        let candidates = vec![
            cand("core", "Core Base", "Foundation setup", &[], 100),
            cand(
                "testing",
                "Testing Utils",
                "Assertions helper",
                &["core"],
                120,
            ),
            cand(
                "rust-async",
                "Rust Async",
                "Tokio and futures workflows",
                &["testing"],
                150,
            ),
        ];

        let req = RetrievalRequest::new("tokio async", 500);
        let res = retrieve_within_budget(&candidates, &req).expect("valid retrieval");

        assert_eq!(res.selected, vec!["core", "testing", "rust-async"]);
        assert_eq!(res.total_tokens, 370);
        assert!(res.dropped.is_empty());
        assert!(res.missing_dependencies.is_empty());
    }

    #[test]
    fn closure_exceeding_budget_is_dropped_whole() {
        let candidates = vec![
            cand("base", "Base", "Shared prerequisite", &[], 200),
            cand(
                "heavy",
                "Heavy Workflow",
                "Deploy kubernetes clusters",
                &["base"],
                250,
            ),
            cand("small", "Small Helper", "Deploy quick notes", &[], 80),
        ];

        // Budget fits `small` (80) but cannot fit `heavy` + `base` (450).
        let req = RetrievalRequest::new("deploy", 150);
        let res = retrieve_within_budget(&candidates, &req).expect("valid retrieval");

        assert_eq!(res.selected, vec!["small"]);
        assert_eq!(res.total_tokens, 80);
        assert!(res.dropped.contains(&"heavy".to_string()));
        assert!(!res.selected.contains(&"heavy".to_string()));
        assert!(!res.selected.contains(&"base".to_string()));
    }

    #[test]
    fn ties_are_ordered_deterministically_by_id() {
        let candidates = vec![
            cand("zeta", "Alpha Tool", "Same text description", &[], 50),
            cand("beta", "Alpha Tool", "Same text description", &[], 50),
            cand("alpha", "Alpha Tool", "Same text description", &[], 50),
        ];

        let req = RetrievalRequest::new("alpha tool", 100);
        let res = retrieve_within_budget(&candidates, &req).expect("valid retrieval");

        let score_ids: Vec<&str> = res.scores.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(score_ids, vec!["alpha", "beta", "zeta"]);
        assert_eq!(res.selected, vec!["alpha", "beta"]);
        assert_eq!(res.dropped, vec!["zeta"]);
        assert_eq!(res.total_tokens, 100);
    }

    #[test]
    fn no_match_query_returns_empty_result() {
        let candidates = vec![cand("git", "Git Flow", "Branching helper", &[], 60)];
        let req = RetrievalRequest::new("x quantum zebra", 500);
        let res = retrieve_within_budget(&candidates, &req).expect("empty result");

        assert!(res.selected.is_empty());
        assert!(res.scores.is_empty());
        assert_eq!(res.total_tokens, 0);
        assert!(res.dropped.is_empty());
    }

    #[test]
    fn cycle_returns_dependency_cycle_error() {
        let candidates = vec![
            cand("a", "Skill A", "Cycle participant", &["b"], 50),
            cand("b", "Skill B", "Cycle participant", &["a"], 50),
        ];
        let req = RetrievalRequest::new("cycle", 500);
        let err = retrieve_within_budget(&candidates, &req).unwrap_err();
        assert!(matches!(err, CoreError::DependencyCycle(_)));
    }

    #[test]
    fn missing_dependencies_are_reported_without_failing() {
        let candidates = vec![cand(
            "deploy",
            "Deploy Tool",
            "Release automation",
            &["ghost-dep"],
            90,
        )];
        let req = RetrievalRequest::new("deploy", 200);
        let res = retrieve_within_budget(&candidates, &req).expect("should succeed");

        assert_eq!(res.selected, vec!["deploy"]);
        assert_eq!(res.total_tokens, 90);
        assert_eq!(
            res.missing_dependencies,
            vec![("deploy".to_string(), "ghost-dep".to_string())]
        );
    }

    #[test]
    fn reverse_pagerank_boosts_dependents_of_matched_prerequisite() {
        let candidates = vec![
            cand("base", "Base Rules", "Shared foundation", &[], 50),
            cand("child", "Child Skill", "Unrelated summary", &["base"], 50),
            cand("island", "Island", "Unrelated summary", &[], 50),
        ];

        let mut seeds = BTreeMap::new();
        seeds.insert("base".to_string(), 1.0);
        let ranks = personalized_pagerank(&candidates, &seeds, 0.85, 20, 0.5);

        assert!(ranks["base"] > ranks["child"]);
        assert!(ranks["child"] > 0.0);
        assert_eq!(ranks["island"], 0.0);
    }

    #[test]
    fn sanitizes_non_finite_parameters_duplicates_and_order_independent_cycles() {
        let c_a = cand("a", "Alpha Skill", "Graph test", &["b", "a"], 10);
        let c_b = cand("b", "Beta Skill", "Graph test", &["a"], 10);

        let mut seeds = BTreeMap::new();
        seeds.insert("a".to_string(), 1e308);
        seeds.insert("b".to_string(), f64::NAN);

        let r_ab = personalized_pagerank(
            &[c_a.clone(), c_b.clone()],
            &seeds,
            f64::NAN,
            10,
            f64::INFINITY,
        );
        let r_ba = personalized_pagerank(
            &[c_b.clone(), c_a.clone()],
            &seeds,
            f64::NAN,
            10,
            f64::INFINITY,
        );
        assert!(r_ab["a"].is_finite() && r_ab["a"] > 0.0);
        assert!(r_ab["b"].is_finite());
        assert!((r_ab["a"] - r_ba["a"]).abs() < 1e-12);
        assert!((r_ab["b"] - r_ba["b"]).abs() < 1e-12);

        // Duplicate candidate IDs are deduplicated consistently (last wins).
        let old_a = cand("a", "Obsolete", "unrelated", &[], 5);
        let dup_lex = lexical_scores("alpha", &[old_a.clone(), c_a.clone()]);
        assert_eq!(dup_lex.get("a").copied(), Some(3.0));
        let dup_lex_rev = lexical_scores("alpha", &[c_a, old_a]);
        assert!(!dup_lex_rev.contains_key("a"));

        // Self-loop returns DependencyCycle consistently with 2-cycles.
        let self_loop = vec![cand("self", "Self Loop", "loop test", &["self"], 10)];
        let err =
            retrieve_within_budget(&self_loop, &RetrievalRequest::new("loop", 100)).unwrap_err();
        assert!(matches!(err, CoreError::DependencyCycle(_)));
    }
}
