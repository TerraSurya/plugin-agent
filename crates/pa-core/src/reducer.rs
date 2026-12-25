use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::CoreResult;
use crate::skill::parse_skill_markdown;
use crate::tokens::estimate_text_tokens;

const DEFAULT_DESCRIPTION_MAX_CHARS: usize = 200;
const DEFAULT_DROP_HEADINGS: &[&str] = &[
    "background",
    "overview",
    "history",
    "motivation",
    "introduction",
];

/// Configuration for deterministic `SKILL.md` compression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReduceOptions {
    /// When `true`, drops sections whose heading matches `drop_headings`.
    pub aggressive: bool,
    /// Maximum character length kept for a single-line `description:` scalar.
    pub description_max_chars: usize,
    /// Lowercase heading names removed when `aggressive` is enabled.
    pub drop_headings: Vec<String>,
}

impl Default for ReduceOptions {
    fn default() -> Self {
        Self {
            aggressive: false,
            description_max_chars: DEFAULT_DESCRIPTION_MAX_CHARS,
            drop_headings: DEFAULT_DROP_HEADINGS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

/// Result of compressing a `SKILL.md` document deterministically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReducedSkill {
    pub content: String,
    pub before_tokens: usize,
    pub after_tokens: usize,
    pub saved_tokens: usize,
    pub removed_sections: Vec<String>,
    pub description_trimmed: bool,
}

/// Deterministically compresses a raw `SKILL.md` document while keeping all
/// fenced code blocks byte-identical and preserving all frontmatter keys.
pub fn reduce_skill_markdown(raw: &str, opts: &ReduceOptions) -> CoreResult<ReducedSkill> {
    // Validate frontmatter using the canonical parser so errors stay consistent.
    parse_skill_markdown(raw)?;

    let (has_bom, without_bom) = match raw.strip_prefix('\u{feff}') {
        Some(rest) => (true, rest),
        None => (false, raw),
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

    let mut out_fm = Vec::with_capacity(fm_lines.len());
    let mut description_trimmed = false;
    for line in fm_lines {
        if let Some((updated, changed)) =
            maybe_trim_description_line(line, opts.description_max_chars)
        {
            if changed {
                description_trimmed = true;
            }
            out_fm.push(updated);
        } else {
            out_fm.push(line.to_string());
        }
    }

    let drop_set: BTreeSet<String> = opts
        .drop_headings
        .iter()
        .map(|h| normalize_heading_key(h))
        .collect();

    let mut out_body: Vec<String> = Vec::new();
    let mut removed_sections: Vec<String> = Vec::new();
    let mut active_fence: Option<(char, usize)> = None;
    let mut in_comment = false;
    let mut drop_level: Option<usize> = None;
    let mut prev_blank = false;

    for line in body_lines {
        if let Some((fence_char, fence_len)) = active_fence {
            if is_closing_fence(line, fence_char, fence_len) {
                active_fence = None;
            }
            if drop_level.is_none() {
                out_body.push(line.to_string());
                prev_blank = false;
            }
            continue;
        }

        if let Some((fence_char, fence_len)) = parse_opening_fence(line) {
            active_fence = Some((fence_char, fence_len));
            if drop_level.is_none() {
                out_body.push(line.to_string());
                prev_blank = false;
            }
            continue;
        }

        if !in_comment
            && opts.aggressive
            && let Some((level, heading_text)) = parse_atx_heading(line)
        {
            if let Some(cur_level) = drop_level {
                if level <= cur_level {
                    let key = normalize_heading_key(heading_text);
                    if drop_set.contains(&key) {
                        drop_level = Some(level);
                        removed_sections.push(heading_text.to_string());
                        continue;
                    }
                    drop_level = None;
                } else {
                    continue;
                }
            } else {
                let key = normalize_heading_key(heading_text);
                if drop_set.contains(&key) {
                    drop_level = Some(level);
                    removed_sections.push(heading_text.to_string());
                    continue;
                }
            }
        }

        if drop_level.is_some() {
            // Track multi-line HTML comments outside fences so headings inside comments
            // do not accidentally terminate a dropped section.
            let (_, next_in_comment) = strip_html_comments(line, in_comment);
            in_comment = next_in_comment;
            continue;
        }

        let (stripped, next_in_comment) = strip_html_comments(line, in_comment);
        let had_comment = stripped.len() != line.len() || in_comment || next_in_comment;
        in_comment = next_in_comment;

        let cleaned = stripped.trim_end();
        if cleaned.is_empty() {
            if had_comment {
                // Skip lines emptied solely by comment stripping to avoid phantom blank lines.
                continue;
            }
            if !out_body.is_empty() && !prev_blank {
                out_body.push(String::new());
                prev_blank = true;
            }
        } else {
            out_body.push(cleaned.to_string());
            prev_blank = false;
        }
    }

    while out_body.last().is_some_and(|l| l.is_empty()) {
        out_body.pop();
    }

    let bom_prefix = if has_bom { "\u{feff}" } else { "" };
    let fm_block = out_fm.join("\n");
    let content = if out_body.is_empty() {
        format!("{bom_prefix}---\n{fm_block}\n---\n")
    } else {
        format!(
            "{bom_prefix}---\n{fm_block}\n---\n\n{}\n",
            out_body.join("\n")
        )
    };

    let before_tokens = estimate_text_tokens(raw);
    let after_tokens = estimate_text_tokens(&content);
    let saved_tokens = before_tokens.saturating_sub(after_tokens);

    Ok(ReducedSkill {
        content,
        before_tokens,
        after_tokens,
        saved_tokens,
        removed_sections,
        description_trimmed,
    })
}

fn maybe_trim_description_line(line: &str, max_chars: usize) -> Option<(String, bool)> {
    // Only touch top-level `description:` scalar lines.
    if line.starts_with(' ') || line.starts_with('\t') {
        return None;
    }
    let (key_part, val_raw) = line.split_once(':')?;
    if key_part.trim() != "description" {
        return None;
    }

    let leading_ws_len = val_raw.len() - val_raw.trim_start().len();
    let leading_ws = &val_raw[..leading_ws_len];
    let val_trimmed = val_raw[leading_ws_len..].trim_end();

    if val_trimmed.is_empty() || matches!(val_trimmed, "|" | ">" | "|-" | ">-" | "|+" | ">+") {
        return None;
    }

    let (quote, inner) = match val_trimmed.as_bytes() {
        [b'"', .., b'"'] if val_trimmed.len() >= 2 => {
            (Some('"'), &val_trimmed[1..val_trimmed.len() - 1])
        }
        [b'\'', .., b'\''] if val_trimmed.len() >= 2 => {
            (Some('\''), &val_trimmed[1..val_trimmed.len() - 1])
        }
        _ => (None, val_trimmed),
    };

    let reduced_inner = trim_description_value(inner, max_chars);
    if reduced_inner.is_empty() || reduced_inner == inner {
        return Some((line.to_string(), false));
    }

    let formatted = match quote {
        Some(q) => format!("{key_part}:{leading_ws}{q}{reduced_inner}{q}"),
        None => format!("{key_part}:{leading_ws}{reduced_inner}"),
    };
    Some((formatted, true))
}

fn trim_description_value(inner: &str, max_chars: usize) -> String {
    let first_sentence = extract_first_sentence(inner);
    if first_sentence.chars().count() > max_chars {
        first_sentence
            .chars()
            .take(max_chars)
            .collect::<String>()
            .trim_end()
            .to_string()
    } else {
        first_sentence.trim_end().to_string()
    }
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

fn parse_atx_heading(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_start();
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    Some((level, rest.trim()))
}

fn normalize_heading_key(heading: &str) -> String {
    heading.trim().trim_end_matches(':').trim().to_lowercase()
}

fn strip_html_comments(line: &str, mut in_comment: bool) -> (String, bool) {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;

    while !rest.is_empty() {
        if in_comment {
            if let Some(end_idx) = rest.find("-->") {
                rest = &rest[end_idx + 3..];
                in_comment = false;
            } else {
                rest = "";
            }
        } else if let Some(start_idx) = rest.find("<!--") {
            out.push_str(&rest[..start_idx]);
            rest = &rest[start_idx + 4..];
            in_comment = true;
        } else {
            out.push_str(rest);
            rest = "";
        }
    }

    (out, in_comment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;

    #[test]
    fn preserves_code_fences_byte_identically_in_both_modes() {
        let fence_block = "```bash\n# keep trailing spaces   \n<!-- keep comment -->\n## Background\necho ok   \n```";
        let md = format!(
            "---\nname: fence-test\ndescription: \"Keep fences exact.\"\n---\n\n## Steps\n\n{fence_block}\n"
        );

        for aggressive in [false, true] {
            let opts = ReduceOptions {
                aggressive,
                ..ReduceOptions::default()
            };
            let res = reduce_skill_markdown(&md, &opts).expect("valid");
            assert!(
                res.content.contains(fence_block),
                "fence mutated for aggressive={aggressive}: {}",
                res.content
            );
            assert!(res.removed_sections.is_empty());
        }
    }

    #[test]
    fn strips_single_and_multiline_html_comments_outside_fences() {
        let md = "\
---
name: comments
description: Clean comments.
---

Intro <!-- inline comment --> text.
<!--
multiline
comment
-->
<!-- standalone -->
Keep this line.
";
        let res = reduce_skill_markdown(md, &ReduceOptions::default()).expect("valid");
        assert!(!res.content.contains("<!--"));
        assert!(!res.content.contains("inline comment"));
        assert!(!res.content.contains("multiline"));
        assert!(res.content.contains("Intro  text."));
        assert!(res.content.contains("Keep this line."));
    }

    #[test]
    fn collapses_blank_lines_and_strips_trailing_whitespace() {
        let md = "---\nname: blanks\ndescription: Collapse blanks.\n---\n\n\nLine one.   \n\n\n\nLine two.\t\n\n\n";
        let res = reduce_skill_markdown(md, &ReduceOptions::default()).expect("valid");
        assert!(res.content.ends_with("\n\nLine one.\n\nLine two.\n"));
        assert!(!res.content.contains("\n\n\n"));
    }

    #[test]
    fn trims_description_to_first_sentence_and_preserves_quotes() {
        let md = "---\nname: desc\ndescription: \"First sentence. Second sentence with extra details.\"\n---\n\nBody.\n";
        let res = reduce_skill_markdown(md, &ReduceOptions::default()).expect("valid");
        assert!(res.description_trimmed);
        assert!(res.content.contains("description: \"First sentence.\""));
        assert!(!res.content.contains("Second sentence"));
    }

    #[test]
    fn caps_long_single_sentence_description_on_char_boundary() {
        let long = "α".repeat(40);
        let md = format!("---\nname: cap\ndescription: '{long}'\n---\n\nBody.\n");
        let opts = ReduceOptions {
            description_max_chars: 10,
            ..ReduceOptions::default()
        };
        let res = reduce_skill_markdown(&md, &opts).expect("valid");
        assert!(res.description_trimmed);
        let expected = format!("description: '{}'", "α".repeat(10));
        assert!(res.content.contains(&expected));
    }

    #[test]
    fn aggressive_mode_drops_only_non_actionable_sections() {
        let md = "\
---
name: agg
description: Run build steps.
---

## Background

Long story here.

### Nested note

Also removed.

```md
## Steps
not a real boundary
```

## Overview:

More fluff.

## Steps

1. Run cargo test.
";
        let non_agg = reduce_skill_markdown(md, &ReduceOptions::default()).expect("valid");
        assert!(non_agg.removed_sections.is_empty());
        assert!(non_agg.content.contains("## Background"));
        assert!(non_agg.content.contains("## Overview:"));

        let opts = ReduceOptions {
            aggressive: true,
            ..ReduceOptions::default()
        };
        let agg = reduce_skill_markdown(md, &opts).expect("valid");
        assert_eq!(agg.removed_sections, vec!["Background", "Overview:"]);
        assert!(!agg.content.contains("Long story here."));
        assert!(!agg.content.contains("Nested note"));
        assert!(!agg.content.contains("More fluff."));
        assert!(agg.content.contains("## Steps\n\n1. Run cargo test."));
        assert!(agg.after_tokens < agg.before_tokens);
        assert_eq!(agg.saved_tokens, agg.before_tokens - agg.after_tokens);
    }

    #[test]
    fn output_reparses_preserving_all_frontmatter_keys_and_is_idempotent() {
        let md = "\
---
name: keep-keys
description: \"First sentence. Verbose second sentence.\"
paths:
  - \"crates/**\"
depends_on: [core-rules]
owner: team-platform
---

## Background

Fluff to drop.

## Action

<!-- note -->
Run checks.   
";
        let opts = ReduceOptions {
            aggressive: true,
            ..ReduceOptions::default()
        };
        let orig = parse_skill_markdown(md).expect("orig valid");
        let first = reduce_skill_markdown(md, &opts).expect("first reduce");
        let reparsed = parse_skill_markdown(&first.content).expect("reparsed valid");

        assert_eq!(reparsed.name, orig.name);
        assert_eq!(reparsed.paths, orig.paths);
        assert_eq!(reparsed.depends_on, orig.depends_on);
        assert_eq!(reparsed.extra_frontmatter, orig.extra_frontmatter);

        let second = reduce_skill_markdown(&first.content, &opts).expect("second reduce");
        assert_eq!(second.content, first.content);
        assert!(!second.description_trimmed);
        assert!(second.removed_sections.is_empty());
        assert_eq!(second.saved_tokens, 0);
    }

    #[test]
    fn invalid_frontmatter_returns_existing_error() {
        let err = reduce_skill_markdown("no frontmatter here", &ReduceOptions::default())
            .expect_err("should fail");
        assert!(matches!(err, CoreError::InvalidFrontmatter(_)));
    }
}
