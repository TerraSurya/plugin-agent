use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::CoreResult;
use crate::reducer::{ReduceOptions, reduce_skill_markdown};
use crate::skill::parse_skill_markdown;
use crate::tokens::SKILL_BODY_LINE_WARN_THRESHOLD;

const SUMMARY_MAX_CHARS: usize = 120;
const HUB_DESC_MAX_CHARS: usize = 160;

/// Configuration for splitting oversized `SKILL.md` documents into a thin router
/// skill plus on-demand `references/<slug>.md` files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouterOptions {
    /// Body line threshold above which a `SKILL.md` is split on `## ` headings.
    pub max_body_lines: usize,
    /// Optional SkillReducer pass applied before measuring and splitting.
    pub reduce: Option<ReduceOptions>,
    /// Existing filenames in `references/` (e.g. `"setup.md"`) that generated slugs must avoid.
    #[serde(default)]
    pub reserved_names: BTreeSet<String>,
}

impl Default for RouterOptions {
    fn default() -> Self {
        Self {
            max_body_lines: SKILL_BODY_LINE_WARN_THRESHOLD,
            reduce: None,
            reserved_names: BTreeSet::new(),
        }
    }
}

/// Result of compiling an oversized `SKILL.md` into a router skill and reference files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitSkill {
    pub router_skill: String,
    /// Extracted reference files as `("references/<slug>.md", content)` pairs.
    pub references: Vec<(String, String)>,
    pub split: bool,
    pub original_body_lines: usize,
    pub router_body_lines: usize,
}

/// Member skill descriptor used when compiling a group hub Router Skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubEntry {
    pub id: String,
    pub description: String,
    pub rel_path: String,
}

struct Section {
    heading: String,
    lines: Vec<String>,
}

/// Splits a `SKILL.md` whose body exceeds `opts.max_body_lines` on level-2 (`## `)
/// headings outside fenced code blocks into `references/<slug>.md` files.
pub fn split_oversized_skill(raw: &str, opts: &RouterOptions) -> CoreResult<SplitSkill> {
    let working = match &opts.reduce {
        Some(reduce_opts) => reduce_skill_markdown(raw, reduce_opts)?.content,
        None => raw.to_string(),
    };

    // Always validate frontmatter with the canonical parser.
    parse_skill_markdown(&working)?;

    let (has_bom, without_bom) = match working.strip_prefix('\u{feff}') {
        Some(rest) => (true, rest),
        None => (false, working.as_str()),
    };

    let mut lines = without_bom.lines();
    let _opening = lines.next(); // guaranteed `---` by parse_skill_markdown

    let mut fm_lines = Vec::new();
    let mut body_lines = Vec::new();
    let mut in_body = false;

    for line in lines {
        if !in_body && line.trim() == "---" {
            in_body = true;
            continue;
        }
        if in_body {
            body_lines.push(line);
        } else {
            fm_lines.push(line);
        }
    }

    let trimmed_body = trim_blank_edges(&body_lines);
    let original_body_lines = trimmed_body.len();

    if original_body_lines <= opts.max_body_lines {
        return Ok(SplitSkill {
            router_skill: working,
            references: Vec::new(),
            split: false,
            original_body_lines,
            router_body_lines: original_body_lines,
        });
    }

    let mut preamble: Vec<String> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    let mut active_fence: Option<(char, usize)> = None;

    for line in trimmed_body {
        if let Some((fence_char, fence_len)) = active_fence {
            if is_closing_fence(line, fence_char, fence_len) {
                active_fence = None;
            }
            push_section_line(&mut preamble, &mut sections, (*line).to_string());
            continue;
        }

        if let Some((fence_char, fence_len)) = parse_opening_fence(line) {
            active_fence = Some((fence_char, fence_len));
            push_section_line(&mut preamble, &mut sections, (*line).to_string());
            continue;
        }

        if let Some(heading_text) = parse_h2_heading(line) {
            sections.push(Section {
                heading: heading_text.to_string(),
                lines: vec![(*line).to_string()],
            });
            continue;
        }

        push_section_line(&mut preamble, &mut sections, (*line).to_string());
    }

    if sections.is_empty() {
        return Ok(SplitSkill {
            router_skill: working,
            references: Vec::new(),
            split: false,
            original_body_lines,
            router_body_lines: original_body_lines,
        });
    }

    let mut used_names = opts.reserved_names.clone();
    let mut references = Vec::with_capacity(sections.len());
    let mut rows = Vec::with_capacity(sections.len());

    for section in &sections {
        let filename =
            allocate_unique_filename(&slugify_heading(&section.heading), &mut used_names);
        let ref_path = format!("references/{filename}");
        let content = format!("{}\n", section.lines.join("\n"));
        let summary = extract_section_summary(&section.lines);
        let heading_cell = escape_pipes(&section.heading);
        rows.push(format!(
            "| {heading_cell} | {summary} | [{ref_path}]({ref_path}) |"
        ));
        references.push((ref_path, content));
    }

    let mut router_body = Vec::new();
    let preamble_joined = preamble.join("\n");
    let preamble_trimmed = preamble_joined.trim();
    if !preamble_trimmed.is_empty() {
        router_body.push(preamble_trimmed.to_string());
        router_body.push(String::new());
    }

    router_body.push("## Reference Index".to_string());
    router_body.push(String::new());
    router_body.push("Load the referenced file only when its section is needed.".to_string());
    router_body.push(String::new());
    router_body.push("| Section | Summary | File |".to_string());
    router_body.push("| --- | --- | --- |".to_string());
    router_body.extend(rows);

    let router_body_text = router_body.join("\n");
    let router_body_lines = router_body_text.lines().count();

    let bom_prefix = if has_bom { "\u{feff}" } else { "" };
    let fm_block = fm_lines.join("\n");
    let router_skill = format!("{bom_prefix}---\n{fm_block}\n---\n\n{router_body_text}\n");

    Ok(SplitSkill {
        router_skill,
        references,
        split: true,
        original_body_lines,
        router_body_lines,
    })
}

/// Compiles a thin hub Router Skill indexing a group of member skills sorted by ID.
pub fn compile_hub_router(name: &str, description: &str, entries: &[HubEntry]) -> String {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.rel_path.cmp(&b.rel_path)));

    let escaped_desc = description
        .replace(['\r', '\n'], " ")
        .trim()
        .replace('"', "\\\"");

    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("name: {name}\n"));
    out.push_str(&format!("description: \"{escaped_desc}\"\n"));
    out.push_str("---\n\n");
    out.push_str(&format!("# {name}\n\n"));
    out.push_str("Router skill: pick the matching skill below and load it by name.\n\n");
    out.push_str("| Skill | When to use | Source path |\n");
    out.push_str("| --- | --- | --- |\n");

    for entry in &sorted {
        let single_line = collapse_whitespace_lines(&entry.description);
        let first = extract_first_sentence(&single_line);
        let capped = cap_chars_with_ellipsis(first.trim(), HUB_DESC_MAX_CHARS);
        let when_to_use = if capped.is_empty() {
            "-".to_string()
        } else {
            escape_pipes(&capped)
        };
        let rel = escape_pipes(&entry.rel_path.replace('\\', "/"));
        out.push_str(&format!("| `{}` | {when_to_use} | `{rel}` |\n", entry.id));
    }

    out
}

fn trim_blank_edges<'a, 'b>(lines: &'b [&'a str]) -> &'b [&'a str] {
    let mut start = 0;
    while start < lines.len() && lines[start].trim().is_empty() {
        start += 1;
    }
    let mut end = lines.len();
    while end > start && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    &lines[start..end]
}

fn push_section_line(preamble: &mut Vec<String>, sections: &mut [Section], line: String) {
    if let Some(current) = sections.last_mut() {
        current.lines.push(line);
    } else {
        preamble.push(line);
    }
}

fn parse_h2_heading(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let rest = trimmed
        .strip_prefix("## ")
        .or_else(|| trimmed.strip_prefix("##\t"))?;
    Some(rest.trim())
}

fn is_any_atx_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if level == 0 || level > 6 {
        return false;
    }
    let rest = &trimmed[level..];
    rest.starts_with(' ') || rest.starts_with('\t')
}

fn parse_opening_fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}

fn is_closing_fence(line: &str, fence_char: char, min_len: usize) -> bool {
    let trimmed = line.trim_start();
    let count = trimmed.chars().take_while(|&c| c == fence_char).count();
    if count < min_len {
        return false;
    }
    trimmed[count * fence_char.len_utf8()..].trim().is_empty()
}

fn slugify_heading(heading: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in heading.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() {
        "section".to_string()
    } else {
        trimmed.to_string()
    }
}

fn allocate_unique_filename(slug: &str, used_names: &mut BTreeSet<String>) -> String {
    let candidate = format!("{slug}.md");
    if used_names.insert(candidate.clone()) {
        return candidate;
    }
    let mut suffix = 2_usize;
    loop {
        let next = format!("{slug}-{suffix}.md");
        if used_names.insert(next.clone()) {
            return next;
        }
        suffix += 1;
    }
}

fn extract_section_summary(lines: &[String]) -> String {
    let mut active_fence: Option<(char, usize)> = None;
    for line in lines.iter().skip(1) {
        if let Some((fence_char, fence_len)) = active_fence {
            if is_closing_fence(line, fence_char, fence_len) {
                active_fence = None;
            }
            continue;
        }
        if let Some((fence_char, fence_len)) = parse_opening_fence(line) {
            active_fence = Some((fence_char, fence_len));
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || is_any_atx_heading(trimmed) {
            continue;
        }
        let stripped = strip_list_prefix(trimmed).trim();
        if stripped.is_empty() {
            continue;
        }
        let capped = cap_chars_with_ellipsis(stripped, SUMMARY_MAX_CHARS);
        return escape_pipes(&capped);
    }
    "-".to_string()
}

fn strip_list_prefix(text: &str) -> &str {
    if let Some(rest) = text
        .strip_prefix("- ")
        .or_else(|| text.strip_prefix("* "))
        .or_else(|| text.strip_prefix("> "))
    {
        return rest;
    }
    let digit_len = text.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let after_digits = &text[digit_len..];
        if let Some(rest) = after_digits
            .strip_prefix(". ")
            .or_else(|| after_digits.strip_prefix(") "))
        {
            return rest;
        }
    }
    text
}

fn collapse_whitespace_lines(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_first_sentence(text: &str) -> &str {
    let mut chars = text.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if matches!(ch, '.' | '!' | '?')
            && let Some(&(_, next_ch)) = chars.peek()
            && next_ch.is_whitespace()
        {
            return &text[..=idx];
        }
    }
    text
}

fn cap_chars_with_ellipsis(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars == 0 {
        return String::new();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

fn escape_pipes(text: &str) -> String {
    text.replace('|', "\\|")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_oversized_skill() -> String {
        let mut s = String::from(
            "---\n\
name: mega-skill\n\
description: \"Oversized skill for split tests.\"\n\
paths:\n\
  - \"crates/**\"\n\
depends_on: [core-rules]\n\
owner: platform\n\
---\n\n\
Intro preamble.\n\n\
## Setup\n\n\
Install required toolchain first.\n\n",
        );
        for i in 1..=150 {
            s.push_str(&format!("Setup step {i}.\n"));
        }
        s.push_str(
            "\n### Sub-detail\n\nStay inside Setup.\n\n\
```md\n## Not A Section\nKeep inside fence.\n```\n\n\
## Execution\n\n\
- Run main workflow carefully.\n\n",
        );
        for i in 1..=150 {
            s.push_str(&format!("Exec line {i}.\n"));
        }
        s.push_str("\n## Troubleshooting\n\nCheck logs | verify config.\n\n");
        for i in 1..=150 {
            s.push_str(&format!("Debug line {i}.\n"));
        }
        s
    }

    #[test]
    fn splits_oversized_skill_into_expected_references_and_router() {
        let raw = build_oversized_skill();
        let orig = parse_skill_markdown(&raw).expect("orig valid");
        let opts = RouterOptions::default();

        let res = split_oversized_skill(&raw, &opts).expect("split ok");
        assert!(res.split);
        assert!(res.original_body_lines > 400);
        assert!(res.router_body_lines < opts.max_body_lines);
        assert_eq!(res.references.len(), 3);
        assert_eq!(res.references[0].0, "references/setup.md");
        assert_eq!(res.references[1].0, "references/execution.md");
        assert_eq!(res.references[2].0, "references/troubleshooting.md");

        // `###` and fenced `## Not A Section` stay inside Setup.
        assert!(res.references[0].1.contains("### Sub-detail"));
        assert!(res.references[0].1.contains("## Not A Section"));
        assert!(res.references[0].1.starts_with("## Setup\n"));
        assert!(res.references[0].1.ends_with('\n'));

        // Router preserves frontmatter keys and parses cleanly.
        let router_doc = parse_skill_markdown(&res.router_skill).expect("router valid");
        assert_eq!(router_doc.name, orig.name);
        assert_eq!(router_doc.description, orig.description);
        assert_eq!(router_doc.paths, orig.paths);
        assert_eq!(router_doc.depends_on, orig.depends_on);
        assert_eq!(router_doc.extra_frontmatter, orig.extra_frontmatter);
        assert!(res.router_skill.contains("Intro preamble."));
        assert!(
            res.router_skill
                .contains("[references/setup.md](references/setup.md)")
        );
        assert!(res.router_skill.contains("Check logs \\| verify config."));

        // Deterministic across repeated runs.
        let second = split_oversized_skill(&raw, &opts).expect("second split");
        assert_eq!(res, second);
    }

    #[test]
    fn reference_content_is_byte_identical_to_original_section() {
        let mut raw = String::from(
            "---\nname: exact\ndescription: Exact copy test.\n---\n\n## Alpha\n\nKeep   spaces   \n",
        );
        for i in 1..=220 {
            raw.push_str(&format!("Line {i}  \n"));
        }
        raw.push_str("## Beta\n\n");
        let expected_beta_body = "Line A\n```sh\necho hi   \n```\nLine B\n";
        let mut beta_section = format!("## Beta\n\n{expected_beta_body}");
        for i in 1..=200 {
            beta_section.push_str(&format!("Tail {i}\n"));
        }
        raw = format!(
            "---\nname: exact\ndescription: Exact copy test.\n---\n\n## Alpha\n\n{}\n{beta_section}",
            (1..=220)
                .map(|i| format!("Line {i}  \n"))
                .collect::<String>()
        );

        let res = split_oversized_skill(&raw, &RouterOptions::default()).expect("split ok");
        assert!(res.split);
        assert_eq!(res.references[1].1, beta_section);
    }

    #[test]
    fn deduplicates_slugs_including_against_reserved_names() {
        let mut raw = String::from("---\nname: dup\ndescription: Dup slugs.\n---\n\n");
        raw.push_str("## Setup\n\nFirst setup.\n\n## Setup\n\nSecond setup.\n\n## !@#\n\nSym.\n");
        let opts = RouterOptions {
            max_body_lines: 2,
            reserved_names: BTreeSet::from(["setup.md".to_string()]),
            reduce: None,
        };
        let res = split_oversized_skill(&raw, &opts).expect("split ok");
        let paths: Vec<&str> = res.references.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "references/setup-2.md",
                "references/setup-3.md",
                "references/section.md"
            ]
        );
    }

    #[test]
    fn non_oversized_skill_returns_unchanged_without_splitting() {
        let raw = "---\nname: small\ndescription: Small skill.\n---\n\n## Step\n\nDo it.\n";
        let res = split_oversized_skill(raw, &RouterOptions::default()).expect("ok");
        assert!(!res.split);
        assert!(res.references.is_empty());
        assert_eq!(res.router_skill, raw);
    }

    #[test]
    fn reduce_option_drops_background_before_splitting() {
        let mut raw = String::from(
            "---\nname: red-split\ndescription: Reduce before split.\n---\n\n## Background\n\n",
        );
        for i in 1..=20 {
            raw.push_str(&format!("Fluff {i}.\n"));
        }
        raw.push_str("\n## Run\n\n1. Execute.\n\n## Verify\n\n1. Check.\n");

        let opts = RouterOptions {
            max_body_lines: 3,
            reduce: Some(ReduceOptions {
                aggressive: true,
                ..ReduceOptions::default()
            }),
            reserved_names: BTreeSet::new(),
        };
        let res = split_oversized_skill(&raw, &opts).expect("split ok");
        assert!(res.split);
        let paths: Vec<&str> = res.references.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, vec!["references/run.md", "references/verify.md"]);
    }

    #[test]
    fn hub_router_sorts_entries_escapes_pipes_and_parses() {
        let entries = vec![
            HubEntry {
                id: "zeta".into(),
                description: "Manage a | b flows. Extra sentence ignored.".into(),
                rel_path: "skills/zeta/SKILL.md".into(),
            },
            HubEntry {
                id: "alpha".into(),
                description: "Primary setup helper.".into(),
                rel_path: "skills\\alpha\\SKILL.md".into(),
            },
        ];

        let hub = compile_hub_router("team-router", "Index \"team\" skills.", &entries);
        let doc = parse_skill_markdown(&hub).expect("hub must parse");
        assert_eq!(doc.name, "team-router");

        let alpha_pos = hub.find("`alpha`").expect("alpha present");
        let zeta_pos = hub.find("`zeta`").expect("zeta present");
        assert!(alpha_pos < zeta_pos);
        assert!(hub.contains("Manage a \\| b flows."));
        assert!(!hub.contains("Extra sentence ignored."));
        assert!(hub.contains("`skills/alpha/SKILL.md`"));
    }
}
