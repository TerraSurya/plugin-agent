use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::CoreResult;
use crate::frontmatter::split_frontmatter;
use crate::markdown::{
    FenceTracker, extract_first_sentence, parse_atx_heading, strip_html_comments,
};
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

    let split = split_frontmatter(raw)?;
    let has_bom = split.has_bom;
    let fm_lines = split.frontmatter_lines;
    let body_lines = split.body_lines;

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
    let mut fence = FenceTracker::new();
    let mut in_comment = false;
    let mut drop_level: Option<usize> = None;
    let mut prev_blank = false;

    for line in body_lines {
        if fence.step(line) {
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

fn strip_yaml_inline_comment(val: &str) -> &str {
    let bytes = val.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_double {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 1;
                } else {
                    in_single = false;
                }
            }
        } else if b == b'"' {
            in_double = true;
        } else if b == b'\'' {
            in_single = true;
        } else if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return val[..i].trim_end();
        }
        i += 1;
    }
    val.trim_end()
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
    let val_trimmed = strip_yaml_inline_comment(&val_raw[leading_ws_len..]);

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

    let mut reduced_inner = trim_description_value(inner, max_chars);
    if quote == Some('"') {
        let trailing_backslashes = reduced_inner
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count();
        if trailing_backslashes % 2 == 1 {
            reduced_inner.pop();
        }
    }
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

fn normalize_heading_key(heading: &str) -> String {
    heading.trim().trim_end_matches(':').trim().to_lowercase()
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
    fn trims_description_with_inline_comment_and_avoids_dangling_escape() {
        let md_comment = "---\nname: desc-comment\ndescription: \"First sentence. Second sentence.\" # note\n---\n\nBody.\n";
        let res_comment =
            reduce_skill_markdown(md_comment, &ReduceOptions::default()).expect("valid");
        assert!(res_comment.description_trimmed);
        assert!(
            res_comment
                .content
                .contains("description: \"First sentence.\"")
        );
        assert!(!res_comment.content.contains("# note"));

        let md_hash =
            "---\nname: desc-hash\ndescription: \"C# guide. More details.\"\n---\n\nBody.\n";
        let res_hash = reduce_skill_markdown(md_hash, &ReduceOptions::default()).expect("valid");
        assert!(res_hash.content.contains("description: \"C# guide.\""));

        let md_esc = "---\nname: desc-esc\ndescription: \"abc\\\\defghi\"\n---\n\nBody.\n";
        let opts = ReduceOptions {
            description_max_chars: 4,
            ..ReduceOptions::default()
        };
        let res_esc = reduce_skill_markdown(md_esc, &opts).expect("valid");
        assert!(res_esc.description_trimmed);
        assert!(res_esc.content.contains("description: \"abc\""));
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

    #[test]
    fn preserves_inline_html_comment_markers_and_abbreviated_descriptions() {
        let md = "\
---
name: doc-comments
description: \"Handles comments, e.g. HTML markers. Extra sentence.\"
---

Use `<!--` to open a comment block.

Keep this paragraph intact.
";
        let res = reduce_skill_markdown(md, &ReduceOptions::default()).expect("valid");
        assert!(res.content.contains("`<!--`"));
        assert!(res.content.contains("Keep this paragraph intact."));
        assert!(
            res.content
                .contains("description: \"Handles comments, e.g. HTML markers.\"")
        );
        assert!(!res.content.contains("Extra sentence."));
    }
}
