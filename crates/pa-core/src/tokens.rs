use serde::{Deserialize, Serialize};

use crate::skill::SkillDocument;

/// Token breakdown across the 3 Progressive Disclosure tiers (`agentskills.io`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TokenEstimate {
    /// Always-loaded metadata tier (`name` + `description`).
    pub tier1_metadata_tokens: usize,
    /// On-trigger body tier (`SKILL.md` body).
    pub tier2_body_tokens: usize,
    /// Total tokens when the skill is actively loaded into context.
    pub total_tokens: usize,
}

/// Deterministic, zero-dependency token estimator (~4 chars/token for prose,
/// slightly denser ~3.2 chars/token inside fenced code blocks).
pub fn estimate_text_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }

    let mut in_code_fence = false;
    let mut prose_chars = 0usize;
    let mut code_chars = 0usize;

    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            code_chars += line.chars().count();
            continue;
        }
        if in_code_fence {
            code_chars += line.chars().count() + 1;
        } else {
            prose_chars += line.chars().count() + 1;
        }
    }

    let prose_tokens = prose_chars.div_ceil(4);
    let code_tokens = (code_chars * 10).div_ceil(32);
    prose_tokens + code_tokens
}

/// Estimates Tier 1 (metadata) and Tier 2 (body) token footprints for a skill.
pub fn estimate_skill_tokens(skill: &SkillDocument) -> TokenEstimate {
    let tier1 = estimate_text_tokens(&skill.name) + estimate_text_tokens(&skill.description);
    let tier2 = estimate_text_tokens(&skill.body);
    TokenEstimate {
        tier1_metadata_tokens: tier1,
        tier2_body_tokens: tier2,
        total_tokens: tier1 + tier2,
    }
}

/// Aggregated budget report for a set of selected skills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetSummary {
    pub skill_count: usize,
    pub tier1_always_on_tokens: usize,
    pub tier2_on_demand_tokens: usize,
    pub total_active_tokens: usize,
    pub budget_limit: Option<usize>,
    pub over_budget: bool,
}

pub fn summarize_budget(estimates: &[TokenEstimate], budget_limit: Option<usize>) -> BudgetSummary {
    let tier1: usize = estimates.iter().map(|e| e.tier1_metadata_tokens).sum();
    let tier2: usize = estimates.iter().map(|e| e.tier2_body_tokens).sum();
    let total = tier1 + tier2;
    BudgetSummary {
        skill_count: estimates.len(),
        tier1_always_on_tokens: tier1,
        tier2_on_demand_tokens: tier2,
        total_active_tokens: total,
        budget_limit,
        over_budget: budget_limit.is_some_and(|limit| total > limit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill::parse_skill_markdown;

    #[test]
    fn estimates_prose_and_code_tokens() {
        let md = "---\nname: demo\ndescription: Short summary for discovery\n---\n\n# Heading\n\n```rust\nfn main() { println!(\"hello\"); }\n```\n";
        let doc = parse_skill_markdown(md).expect("parse");
        let est = estimate_skill_tokens(&doc);
        assert!(est.tier1_metadata_tokens > 0);
        assert!(est.tier2_body_tokens > 0);
        assert_eq!(
            est.total_tokens,
            est.tier1_metadata_tokens + est.tier2_body_tokens
        );

        let summary = summarize_budget(&[est], Some(10));
        assert!(summary.over_budget);
    }
}
