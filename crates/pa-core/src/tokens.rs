use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::walk_files_no_symlinks;
use crate::markdown::FenceTracker;
use crate::skill::{SkillDocument, parse_skill_markdown};

/// Recommended maximum line count for a single `SKILL.md` body before suggesting
/// splitting content into `references/` (Tier 3) or a Router Skill (`v0.3.0`).
pub const SKILL_BODY_LINE_WARN_THRESHOLD: usize = 400;

/// Token breakdown across the 3 Progressive Disclosure tiers (`agentskills.io`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TokenEstimate {
    /// Always-loaded metadata tier (`name` + `description`).
    pub tier1_metadata_tokens: usize,
    /// On-trigger body tier (`SKILL.md` body).
    pub tier2_body_tokens: usize,
    /// On-demand deep reference tier (`references/` sibling files).
    #[serde(default)]
    pub tier3_references_tokens: usize,
    /// Line count of the `SKILL.md` body (used for >400-line split warnings).
    #[serde(default)]
    pub body_lines: usize,
    /// Active tokens when the skill itself is triggered (`tier1 + tier2`).
    pub total_tokens: usize,
}

/// Structured pre-sync warning emitted by the token budget & graph analyzer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum BudgetWarning {
    /// `SKILL.md` body exceeds `SKILL_BODY_LINE_WARN_THRESHOLD` lines (candidate for auto-split).
    OversizedSkillBody {
        skill_id: String,
        lines: usize,
        threshold: usize,
    },
    /// Two rules/skills share overlapping activation scopes (`paths:` glob or both global).
    OverlappingScopes {
        first_id: String,
        second_id: String,
        shared_scope: String,
    },
    /// Selecting a skill pulled in an additional transitive dependency.
    TransitiveDependency {
        pulled_id: String,
        required_by: Vec<String>,
    },
    /// Total active tokens exceed the configured project budget limit.
    OverBudget {
        total_active_tokens: usize,
        budget_limit: usize,
    },
    /// Foundation hint for `v0.3.0` Router Skill optimization when many skills are always-on.
    RouterSkillCandidate {
        skill_count: usize,
        tier1_always_on_tokens: usize,
    },
}

/// Per-skill breakdown including Tier 3 `references/` scan and warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillTokenReport {
    pub skill_id: String,
    pub estimate: TokenEstimate,
    pub reference_file_count: usize,
    pub paths: Vec<String>,
    pub warnings: Vec<BudgetWarning>,
}

/// Deterministic, zero-dependency token estimator (~4 chars/token for prose,
/// slightly denser ~3.2 chars/token inside fenced code blocks).
pub fn estimate_text_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }

    let mut fence = FenceTracker::new();
    let mut prose_chars = 0usize;
    let mut code_chars = 0usize;

    for line in text.lines() {
        if fence.step(line) {
            code_chars += line.chars().count() + 1;
        } else {
            prose_chars += line.chars().count() + 1;
        }
    }

    let prose_tokens = prose_chars.div_ceil(4);
    let code_tokens = (code_chars * 10).div_ceil(32);
    prose_tokens + code_tokens
}

/// Estimates Tier 1 (metadata) and Tier 2 (body) token footprints for a parsed `SKILL.md`.
pub fn estimate_skill_tokens(skill: &SkillDocument) -> TokenEstimate {
    let tier1 = estimate_text_tokens(&skill.name) + estimate_text_tokens(&skill.description);
    let tier2 = estimate_text_tokens(&skill.body);
    let body_lines = if skill.body.is_empty() {
        0
    } else {
        skill.body.lines().count()
    };
    TokenEstimate {
        tier1_metadata_tokens: tier1,
        tier2_body_tokens: tier2,
        tier3_references_tokens: 0,
        body_lines,
        total_tokens: tier1 + tier2,
    }
}

/// Estimates Tier 1, Tier 2, and Tier 3 (`references/`) token footprints from a `SKILL.md` on disk,
/// emitting an [`BudgetWarning::OversizedSkillBody`] warning if the body exceeds 400 lines.
pub fn estimate_skill_dir_tokens(skill_md_path: &Path) -> CoreResult<SkillTokenReport> {
    let raw = fs::read_to_string(skill_md_path).map_err(|source| CoreError::Io {
        path: skill_md_path.to_path_buf(),
        source,
    })?;
    let doc = parse_skill_markdown(&raw)?;
    let mut est = estimate_skill_tokens(&doc);

    let mut ref_tokens = 0usize;
    let mut ref_count = 0usize;
    if let Some(skill_dir) = skill_md_path.parent() {
        let refs_dir = skill_dir.join("references");
        if refs_dir.is_dir() {
            collect_reference_tokens(&refs_dir, &mut ref_tokens, &mut ref_count)?;
        }
    }
    est.tier3_references_tokens = ref_tokens;

    let mut warnings = Vec::new();
    if est.body_lines > SKILL_BODY_LINE_WARN_THRESHOLD {
        warnings.push(BudgetWarning::OversizedSkillBody {
            skill_id: doc.name.clone(),
            lines: est.body_lines,
            threshold: SKILL_BODY_LINE_WARN_THRESHOLD,
        });
    }

    Ok(SkillTokenReport {
        skill_id: doc.name,
        estimate: est,
        reference_file_count: ref_count,
        paths: doc.paths,
        warnings,
    })
}

fn collect_reference_tokens(
    dir: &Path,
    total_tokens: &mut usize,
    file_count: &mut usize,
) -> CoreResult<()> {
    for path in walk_files_no_symlinks(dir)? {
        if let Ok(text) = fs::read_to_string(&path) {
            *total_tokens += estimate_text_tokens(&text);
            *file_count += 1;
        }
    }
    Ok(())
}

/// Detects overlapping `paths:` scopes across rules or skills (including multiple
/// unscoped global items when `flag_global_overlap` is true).
pub fn detect_overlapping_scopes(
    items: &[(String, Vec<String>)],
    flag_global_overlap: bool,
) -> Vec<BudgetWarning> {
    let mut scope_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, scopes) in items {
        if scopes.is_empty() {
            if flag_global_overlap {
                scope_owners
                    .entry("<global>".to_string())
                    .or_default()
                    .push(id.clone());
            }
        } else {
            let unique: BTreeSet<&str> = scopes.iter().map(String::as_str).collect();
            for s in unique {
                scope_owners
                    .entry(s.to_string())
                    .or_default()
                    .push(id.clone());
            }
        }
    }

    let mut warnings = Vec::new();
    for (scope, mut owners) in scope_owners {
        owners.sort();
        owners.dedup();
        if owners.len() > 1 {
            for pair in owners.windows(2) {
                warnings.push(BudgetWarning::OverlappingScopes {
                    first_id: pair[0].clone(),
                    second_id: pair[1].clone(),
                    shared_scope: scope.clone(),
                });
            }
        }
    }
    warnings
}

/// Aggregated 3-tier budget report for a set of selected skills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetSummary {
    pub skill_count: usize,
    pub tier1_always_on_tokens: usize,
    pub tier2_on_demand_tokens: usize,
    #[serde(default)]
    pub tier3_references_tokens: usize,
    pub total_active_tokens: usize,
    pub budget_limit: Option<usize>,
    pub over_budget: bool,
    #[serde(default)]
    pub warnings: Vec<BudgetWarning>,
}

pub fn summarize_budget(estimates: &[TokenEstimate], budget_limit: Option<usize>) -> BudgetSummary {
    summarize_budget_with_extras(estimates, budget_limit, 0, 0)
}

/// Include additional active costs (such as enabled references and non-skill
/// components) before checking the limit. Router hints still describe skills only.
pub fn summarize_budget_with_extras(
    estimates: &[TokenEstimate],
    budget_limit: Option<usize>,
    extra_tier1_tokens: usize,
    extra_tier2_tokens: usize,
) -> BudgetSummary {
    let skill_metadata: usize = estimates.iter().map(|e| e.tier1_metadata_tokens).sum();
    let tier1 = skill_metadata + extra_tier1_tokens;
    let tier2 = estimates.iter().map(|e| e.tier2_body_tokens).sum::<usize>() + extra_tier2_tokens;
    let tier3: usize = estimates.iter().map(|e| e.tier3_references_tokens).sum();
    let total = tier1 + tier2;
    let over_budget = budget_limit.is_some_and(|limit| total > limit);

    let mut warnings = Vec::new();
    if let Some(limit) = budget_limit
        && over_budget
    {
        warnings.push(BudgetWarning::OverBudget {
            total_active_tokens: total,
            budget_limit: limit,
        });
    }
    if estimates.len() >= 8 {
        warnings.push(BudgetWarning::RouterSkillCandidate {
            skill_count: estimates.len(),
            tier1_always_on_tokens: skill_metadata,
        });
    }

    BudgetSummary {
        skill_count: estimates.len(),
        tier1_always_on_tokens: tier1,
        tier2_on_demand_tokens: tier2,
        tier3_references_tokens: tier3,
        total_active_tokens: total,
        budget_limit,
        over_budget,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_prose_and_code_tokens() {
        let md = "---\nname: demo\ndescription: Short summary for discovery\n---\n\n# Heading\n\n```rust\nfn main() { println!(\"hello\"); }\n```\n";
        let doc = parse_skill_markdown(md).expect("parse");
        let est = estimate_skill_tokens(&doc);
        assert!(est.tier1_metadata_tokens > 0);
        assert!(est.tier2_body_tokens > 0);
        assert_eq!(est.tier3_references_tokens, 0);
        assert_eq!(
            est.total_tokens,
            est.tier1_metadata_tokens + est.tier2_body_tokens
        );

        let summary = summarize_budget(&[est], Some(10));
        assert!(summary.over_budget);
        assert!(
            summary
                .warnings
                .iter()
                .any(|w| matches!(w, BudgetWarning::OverBudget { .. }))
        );
    }

    #[test]
    fn additional_costs_count_toward_the_limit_but_not_router_metadata() {
        let skills = [TokenEstimate {
            tier1_metadata_tokens: 2,
            tier2_body_tokens: 3,
            total_tokens: 5,
            ..TokenEstimate::default()
        }; 8];
        let summary = summarize_budget_with_extras(&skills, Some(50), 7, 5);
        assert_eq!(summary.tier1_always_on_tokens, 23);
        assert_eq!(summary.tier2_on_demand_tokens, 29);
        assert_eq!(
            summary.warnings,
            [
                BudgetWarning::OverBudget {
                    total_active_tokens: 52,
                    budget_limit: 50,
                },
                BudgetWarning::RouterSkillCandidate {
                    skill_count: 8,
                    tier1_always_on_tokens: 16,
                },
            ]
        );
    }

    #[test]
    fn scans_tier3_references_and_warns_over_400_lines() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pa_tokens_tier3_{nanos}"));
        fs::create_dir_all(dir.join("references")).expect("mkdir");

        let long_body = "Rule line explaining something important.\n".repeat(410);
        let skill_md = format!("---\nname: huge-skill\ndescription: Big skill\n---\n{long_body}");
        fs::write(dir.join("SKILL.md"), skill_md).expect("write skill");
        fs::write(
            dir.join("references/deep-guide.md"),
            "# Deep Guide\nDetailed reference content for tier 3.\n",
        )
        .expect("write ref");

        let report = estimate_skill_dir_tokens(&dir.join("SKILL.md")).expect("report");
        assert_eq!(report.reference_file_count, 1);
        assert!(report.estimate.tier3_references_tokens > 0);
        assert!(report.estimate.body_lines > SKILL_BODY_LINE_WARN_THRESHOLD);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| matches!(w, BudgetWarning::OversizedSkillBody { .. }))
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_overlapping_rule_scopes() {
        let items = vec![
            ("rule-a".into(), vec!["crates/**".into()]),
            ("rule-b".into(), vec!["crates/**".into(), "docs/**".into()]),
            ("rule-c".into(), vec!["tests/**".into()]),
        ];
        let warnings = detect_overlapping_scopes(&items, false);
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0],
            BudgetWarning::OverlappingScopes {
                first_id: "rule-a".into(),
                second_id: "rule-b".into(),
                shared_scope: "crates/**".into(),
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn reference_scan_skips_symlinks_and_cycles() {
        use std::os::unix::fs::symlink;

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!("pa_tokens_symlink_{nanos}"));
        let skill_dir = base.join("skill");
        let refs_dir = skill_dir.join("references");
        let outside = base.join("outside");
        fs::create_dir_all(&refs_dir).expect("mkdir refs");
        fs::create_dir_all(&outside).expect("mkdir outside");

        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: safe-skill\ndescription: Symlink safety\n---\nBody\n",
        )
        .expect("write skill");
        fs::write(refs_dir.join("ok.md"), "Valid reference content.\n").expect("write ok");
        fs::write(outside.join("secret.md"), "secret ".repeat(100)).expect("write secret");
        symlink(outside.join("secret.md"), refs_dir.join("leak.md")).expect("link file");
        symlink(&refs_dir, refs_dir.join("cycle")).expect("link cycle");

        let report = estimate_skill_dir_tokens(&skill_dir.join("SKILL.md")).expect("report");
        assert_eq!(report.reference_file_count, 1);
        assert!(report.estimate.tier3_references_tokens < 50);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn estimates_tokens_with_commonmark_fences() {
        let tilde_text = "~~~rust\nlet x = 1;\n~~~\nProse line.\n";
        let four_tick = "````md\n```inner\ncode\n```\n````\nProse line.\n";
        let inline_ticks = "Use ```foo``` inline without opening a fence.\n";
        assert!(estimate_text_tokens(tilde_text) > 0);
        assert!(estimate_text_tokens(four_tick) > 0);
        assert_eq!(
            estimate_text_tokens(inline_ticks),
            inline_ticks.chars().count().div_ceil(4)
        );
    }
}
