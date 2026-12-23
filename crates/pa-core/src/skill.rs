use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

/// Parsed metadata and body of an Agent Skills `SKILL.md` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDocument {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub extra_frontmatter: BTreeMap<String, String>,
    pub body: String,
}

/// Parses a `SKILL.md` document with `---`-delimited YAML-subset frontmatter.
///
/// Supports standard scalar `key: value` lines and simple YAML list blocks
/// (`paths:` / `depends_on:` with `- item` or inline `[a, b]` syntax) without
/// pulling in heavy YAML parser dependencies in `pa-core`.
pub fn parse_skill_markdown(input: &str) -> CoreResult<SkillDocument> {
    let trimmed = input.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();

    match lines.next() {
        Some(line) if line.trim() == "---" => {}
        _ => {
            return Err(CoreError::InvalidFrontmatter(
                "document must start with `---` delimiter".into(),
            ));
        }
    }

    let mut fm_lines = Vec::new();
    let mut found_end = false;
    let mut body_lines = Vec::new();

    for line in lines {
        if !found_end && line.trim() == "---" {
            found_end = true;
            continue;
        }
        if found_end {
            body_lines.push(line);
        } else {
            fm_lines.push(line);
        }
    }

    if !found_end {
        return Err(CoreError::InvalidFrontmatter(
            "unterminated frontmatter block (missing closing `---`)".into(),
        ));
    }

    let mut scalars: BTreeMap<String, String> = BTreeMap::new();
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut active_list_key: Option<String> = None;

    for raw_line in fm_lines {
        let trimmed_line = raw_line.trim();
        if trimmed_line.is_empty() || trimmed_line.starts_with('#') {
            continue;
        }

        if let Some(item) = trimmed_line.strip_prefix("- ") {
            if let Some(key) = &active_list_key {
                lists
                    .entry(key.clone())
                    .or_default()
                    .push(unquote(item.trim()));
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
        let val = val_raw.trim();

        if val.is_empty() {
            active_list_key = Some(key.clone());
            lists.entry(key).or_default();
        } else if val.starts_with('[') && val.ends_with(']') {
            active_list_key = None;
            let inner = &val[1..val.len() - 1];
            let items = inner
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(unquote)
                .collect();
            lists.insert(key, items);
        } else {
            active_list_key = None;
            scalars.insert(key, unquote(val));
        }
    }

    let name = scalars
        .remove("name")
        .filter(|v| !v.is_empty())
        .ok_or(CoreError::MissingFrontmatterField("name"))?;
    let description = scalars
        .remove("description")
        .filter(|v| !v.is_empty())
        .ok_or(CoreError::MissingFrontmatterField("description"))?;

    let paths = lists.remove("paths").unwrap_or_default();
    let depends_on = lists
        .remove("depends_on")
        .or_else(|| lists.remove("depends-on"))
        .unwrap_or_default();

    Ok(SkillDocument {
        name,
        description,
        paths,
        depends_on,
        extra_frontmatter: scalars,
        body: body_lines.join("\n").trim().to_string(),
    })
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        value[1..value.len() - 1].to_string()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_skill_markdown() {
        let md = r#"---
name: rust-patterns
description: "Idiomatic Rust error handling and architecture"
paths:
  - "crates/**"
  - "Cargo.toml"
depends_on: [core-rules, testing-basics]
---

# Rust Patterns

Prefer typed errors with `thiserror`.
"#;

        let doc = parse_skill_markdown(md).expect("valid SKILL.md");
        assert_eq!(doc.name, "rust-patterns");
        assert_eq!(
            doc.description,
            "Idiomatic Rust error handling and architecture"
        );
        assert_eq!(doc.paths, vec!["crates/**", "Cargo.toml"]);
        assert_eq!(doc.depends_on, vec!["core-rules", "testing-basics"]);
        assert!(doc.body.contains("# Rust Patterns"));
    }

    #[test]
    fn rejects_missing_name() {
        let md = "---\ndescription: only desc\n---\nbody\n";
        let err = parse_skill_markdown(md).unwrap_err();
        assert!(matches!(err, CoreError::MissingFrontmatterField("name")));
    }
}
