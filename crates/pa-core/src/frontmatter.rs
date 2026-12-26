//! Shared YAML-subset frontmatter splitting, parsing, escaping, and top-level
//! key manipulation helpers used across `skill`, `inventory`, `injector`,
//! `reducer`, and `router`.

use std::collections::BTreeMap;

use crate::error::{CoreError, CoreResult};

/// A Markdown document split into YAML frontmatter lines and body lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterSplit<'a> {
    pub has_bom: bool,
    pub frontmatter_lines: Vec<&'a str>,
    pub body_lines: Vec<&'a str>,
}

/// Recognize the operator's delivery marker without interpreting examples in the body.
pub fn is_native_only(input: &str) -> bool {
    let Ok(header) = split_frontmatter(input) else {
        return false;
    };
    let mut metadata = false;
    for line in header.frontmatter_lines {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            metadata = line.trim() == "metadata:";
        } else if metadata && line.trim() == "pa-delivery: native" {
            return true;
        }
    }
    false
}

/// Top-level scalars and lists parsed from YAML-subset frontmatter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedFrontmatter {
    pub scalars: BTreeMap<String, String>,
    pub lists: BTreeMap<String, Vec<String>>,
}

/// Splits a document that must begin and close with `---` frontmatter delimiters.
pub fn split_frontmatter(input: &str) -> CoreResult<FrontmatterSplit<'_>> {
    let (has_bom, without_bom) = match input.strip_prefix('\u{feff}') {
        Some(rest) => (true, rest),
        None => (false, input),
    };
    let mut lines = without_bom.lines();

    match lines.next() {
        Some(line) if line.trim() == "---" => {}
        _ => {
            return Err(CoreError::InvalidFrontmatter(
                "document must start with `---` delimiter".into(),
            ));
        }
    }

    let mut frontmatter_lines = Vec::new();
    let mut body_lines = Vec::new();
    let mut found_end = false;

    for line in lines {
        if !found_end && line.trim() == "---" {
            found_end = true;
            continue;
        }
        if found_end {
            body_lines.push(line);
        } else {
            frontmatter_lines.push(line);
        }
    }

    if !found_end {
        return Err(CoreError::InvalidFrontmatter(
            "unterminated frontmatter block (missing closing `---`)".into(),
        ));
    }

    Ok(FrontmatterSplit {
        has_bom,
        frontmatter_lines,
        body_lines,
    })
}

/// Splits a document if it contains a well-formed `---`-delimited frontmatter block.
pub fn split_frontmatter_optional(input: &str) -> Option<FrontmatterSplit<'_>> {
    split_frontmatter(input).ok()
}

fn is_indented(line: &str) -> bool {
    line.starts_with(' ') || line.starts_with('\t')
}

fn is_block_scalar_indicator(val: &str) -> bool {
    matches!(val, "|" | ">" | "|-" | ">-" | "|+" | ">+")
}

#[derive(Debug, Clone)]
enum ActiveBlock {
    None,
    ListOrMap { key: String, seen_nested_map: bool },
    BlockScalar,
}

/// Parses top-level YAML-subset frontmatter entries while ignoring nested
/// mapping keys (e.g. `metadata.name` never clobbers top-level `name`) and
/// block scalar continuations.
pub fn parse_frontmatter(fm_lines: &[&str]) -> CoreResult<ParsedFrontmatter> {
    let mut scalars: BTreeMap<String, String> = BTreeMap::new();
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut active = ActiveBlock::None;

    for raw_line in fm_lines {
        let trimmed_line = raw_line.trim();
        if trimmed_line.is_empty() || trimmed_line.starts_with('#') {
            continue;
        }

        if is_indented(raw_line) {
            match &mut active {
                ActiveBlock::BlockScalar => {
                    continue;
                }
                ActiveBlock::ListOrMap {
                    key,
                    seen_nested_map,
                } => {
                    if !*seen_nested_map && let Some(item_raw) = trimmed_line.strip_prefix("- ") {
                        let cleaned = strip_yaml_inline_comment(item_raw).trim();
                        lists
                            .entry(key.clone())
                            .or_default()
                            .push(unquote_yaml_scalar(cleaned));
                        continue;
                    }
                    // Nested YAML mapping under a top-level key: skip without clobbering top-level keys.
                    *seen_nested_map = true;
                    continue;
                }
                ActiveBlock::None => {
                    return Err(CoreError::InvalidFrontmatter(format!(
                        "unexpected indented line `{raw_line}` with no parent key"
                    )));
                }
            }
        }

        // Unindented (top-level) line.
        if let Some(item_raw) = trimmed_line.strip_prefix("- ") {
            if let ActiveBlock::ListOrMap {
                key,
                seen_nested_map: false,
            } = &active
            {
                let cleaned = strip_yaml_inline_comment(item_raw).trim();
                lists
                    .entry(key.clone())
                    .or_default()
                    .push(unquote_yaml_scalar(cleaned));
                continue;
            }
            return Err(CoreError::InvalidFrontmatter(format!(
                "list item `{trimmed_line}` has no parent key"
            )));
        }

        let Some((key_raw, val_raw)) = raw_line.split_once(':') else {
            return Err(CoreError::InvalidFrontmatter(format!(
                "expected `key: value` line, got `{raw_line}`"
            )));
        };

        let key = key_raw.trim().to_string();
        let val = strip_yaml_inline_comment(val_raw).trim();

        if val.is_empty() {
            active = ActiveBlock::ListOrMap {
                key: key.clone(),
                seen_nested_map: false,
            };
            lists.entry(key).or_default();
        } else if is_block_scalar_indicator(val) {
            active = ActiveBlock::BlockScalar;
        } else if val.starts_with('[') && val.ends_with(']') {
            active = ActiveBlock::None;
            lists.insert(key, parse_inline_list(val));
        } else {
            active = ActiveBlock::None;
            scalars.insert(key, unquote_yaml_scalar(val));
        }
    }

    Ok(ParsedFrontmatter { scalars, lists })
}

/// Strips a trailing YAML `# ...` comment outside single/double quotes when `#`
/// is at the start of the value or preceded by ASCII whitespace.
pub fn strip_yaml_inline_comment(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut i = 0usize;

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
            i += 1;
            continue;
        }
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b'#' if i == 0 || matches!(bytes[i - 1], b' ' | b'\t') => {
                return &raw[..i];
            }
            _ => {}
        }
        i += 1;
    }
    raw
}

/// Parses a YAML inline sequence (`[a, "b, c", 'd']`) respecting quotes and escapes.
pub fn parse_inline_list(val: &str) -> Vec<String> {
    let inner = val
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(val);

    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    let chars: Vec<char> = inner.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if in_double {
            current.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            current.push(ch);
            if ch == '\'' {
                if chars.get(i + 1) == Some(&'\'') {
                    current.push('\'');
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        match ch {
            '"' => {
                in_double = true;
                current.push(ch);
            }
            '\'' => {
                in_single = true;
                current.push(ch);
            }
            ',' => {
                let item = current.trim();
                if !item.is_empty() {
                    items.push(unquote_yaml_scalar(item));
                }
                current.clear();
            }
            _ => current.push(ch),
        }
        i += 1;
    }

    let tail = current.trim();
    if !tail.is_empty() {
        items.push(unquote_yaml_scalar(tail));
    }

    items
}

/// Unquotes and unescapes a single- or double-quoted YAML scalar value.
pub fn unquote_yaml_scalar(value: &str) -> String {
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        let inner = &value[1..value.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        let inner = &value[1..value.len() - 1];
        return inner.replace("''", "'");
    }
    value.to_string()
}

/// Escapes `value` as a safe double-quoted YAML scalar.
pub fn format_yaml_double_quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Formats a YAML scalar safely, leaving simple plain scalars unquoted and
/// double-quoting anything containing YAML-special syntax.
pub fn format_yaml_scalar(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_string();
    }
    let starts_special = matches!(
        value.chars().next(),
        Some('-' | '?' | '*' | '&' | '!' | '%' | '@' | '`' | '|' | '>' | '[' | ']' | '{' | '}')
    );
    let has_unsafe_char = value.contains('\n')
        || value.contains('\r')
        || value.contains('\t')
        || value.contains('"')
        || value.contains('\'')
        || value.contains('\\')
        || value.contains('#')
        || value.contains(": ")
        || value.ends_with(':')
        || value.starts_with(' ')
        || value.ends_with(' ');

    if starts_special || has_unsafe_char {
        format_yaml_double_quoted(value)
    } else {
        value.to_string()
    }
}

/// Removes a top-level YAML key and its indented continuation/list lines,
/// leaving any nested keys with the same name untouched.
pub fn strip_top_level_key(fm_lines: &[&str], target_key: &str) -> Vec<String> {
    let mut kept = Vec::new();
    let mut skipping = false;

    for &line in fm_lines {
        if skipping {
            let trimmed = line.trim();
            if trimmed.is_empty() || is_indented(line) || trimmed.starts_with("- ") {
                continue;
            }
            skipping = false;
        }
        if !is_indented(line)
            && let Some((key, val)) = line.split_once(':')
            && key.trim() == target_key
        {
            let v = strip_yaml_inline_comment(val).trim();
            skipping = v.is_empty() || is_block_scalar_indicator(v);
            continue;
        }
        kept.push(line.to_string());
    }

    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_list_with_braces_commas_and_comments() {
        let items = parse_inline_list(r#"["src/{ts,tsx}/**", 'a,b', crates/**]"#);
        assert_eq!(items, vec!["src/{ts,tsx}/**", "a,b", "crates/**"]);
    }

    #[test]
    fn nested_mapping_keys_do_not_clobber_top_level_keys() {
        let input = "\
---
name: real-skill
description: \"Top desc # not comment\" # trailing comment
metadata:
  name: nested-name
  description: nested-desc
paths:
  - \"src/{ts,tsx}/**\" # glob comment
---
Body
";
        let split = split_frontmatter(input).unwrap();
        let parsed = parse_frontmatter(&split.frontmatter_lines).unwrap();
        assert_eq!(parsed.scalars["name"], "real-skill");
        assert_eq!(parsed.scalars["description"], "Top desc # not comment");
        assert_eq!(parsed.lists["paths"], vec!["src/{ts,tsx}/**"]);
    }

    #[test]
    fn strip_top_level_key_preserves_nested_same_name() {
        let lines = vec![
            "name: demo",
            "metadata:",
            "  paths: nested",
            "paths:",
            "  - \"old/**\"",
            "owner: team",
        ];
        let kept = strip_top_level_key(&lines, "paths");
        assert_eq!(
            kept,
            vec!["name: demo", "metadata:", "  paths: nested", "owner: team"]
        );
    }

    #[test]
    fn yaml_escaping_handles_quotes_newlines_and_special_scalars() {
        assert_eq!(
            format_yaml_double_quoted("a\"b\\c\nd"),
            "\"a\\\"b\\\\c\\nd\""
        );
        assert_eq!(format_yaml_scalar("team-router"), "team-router");
        assert_eq!(format_yaml_scalar("crates/**, src/**"), "crates/**, src/**");
        assert_eq!(format_yaml_scalar("a: b"), "\"a: b\"");
        assert_eq!(format_yaml_scalar("line1\nline2"), "\"line1\\nline2\"");
    }

    #[test]
    fn single_quoted_escape_and_inline_comment() {
        let cleaned = strip_yaml_inline_comment("'it''s ok' # comment");
        assert_eq!(cleaned.trim(), "'it''s ok'");
        assert_eq!(unquote_yaml_scalar(cleaned.trim()), "it's ok");
        assert_eq!(strip_yaml_inline_comment("foo#bar # end").trim(), "foo#bar");
    }
}
