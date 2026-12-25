use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::frontmatter::{parse_frontmatter, split_frontmatter};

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
    let split = split_frontmatter(input)?;
    let mut parsed = parse_frontmatter(&split.frontmatter_lines)?;

    let name = parsed
        .scalars
        .remove("name")
        .filter(|v| !v.is_empty())
        .ok_or(CoreError::MissingFrontmatterField("name"))?;
    let description = parsed
        .scalars
        .remove("description")
        .filter(|v| !v.is_empty())
        .ok_or(CoreError::MissingFrontmatterField("description"))?;

    let paths = parsed.lists.remove("paths").unwrap_or_default();
    let depends_on = parsed
        .lists
        .remove("depends_on")
        .or_else(|| parsed.lists.remove("depends-on"))
        .unwrap_or_default();

    Ok(SkillDocument {
        name,
        description,
        paths,
        depends_on,
        extra_frontmatter: parsed.scalars,
        body: split.body_lines.join("\n").trim().to_string(),
    })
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

    #[test]
    fn preserves_brace_globs_nested_metadata_and_inline_comments() {
        let md = r#"---
name: real-name
description: "Top description" # trailing comment
metadata:
  name: nested-should-not-override
  author: someone
paths: ["src/{ts,tsx}/**", "crates/**"]
notes: |
  Multiline block content
  stays ignored safely.
---

Body content.
"#;
        let doc = parse_skill_markdown(md).expect("valid SKILL.md");
        assert_eq!(doc.name, "real-name");
        assert_eq!(doc.description, "Top description");
        assert_eq!(doc.paths, vec!["src/{ts,tsx}/**", "crates/**"]);
    }
}
