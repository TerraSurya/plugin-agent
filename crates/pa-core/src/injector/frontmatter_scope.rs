use std::collections::BTreeSet;

use crate::frontmatter::{
    format_yaml_double_quoted, format_yaml_scalar, split_frontmatter_optional, strip_top_level_key,
};

pub(super) fn dedup_trimmed_scopes(scopes: &[String], extra: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in scopes.iter().chain(extra.iter()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Inserts or updates a `paths:` block inside YAML frontmatter so member-folder
/// skills stay scoped to the intended subfolder glob(s).
pub fn inject_paths_frontmatter(markdown: &str, scope_paths: &[String]) -> String {
    if scope_paths.is_empty() {
        return markdown.to_string();
    }
    let Some(split) = split_frontmatter_optional(markdown) else {
        return markdown.to_string();
    };

    let mut kept = strip_top_level_key(&split.frontmatter_lines, "paths");
    kept.push("paths:".to_string());
    for glob in scope_paths {
        kept.push(format!("  - {}", format_yaml_double_quoted(glob)));
    }

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !split.body_lines.is_empty() {
        out.push_str(&split.body_lines.join("\n"));
        out.push('\n');
    }
    out
}

/// Inserts or updates a `globs:` frontmatter field for Cursor `.mdc` rules while preserving
/// existing frontmatter keys such as `description` and `alwaysApply`.
pub fn inject_cursor_mdc_globs(markdown: &str, scope_paths: &[String]) -> String {
    if scope_paths.is_empty() {
        return markdown.to_string();
    }
    let globs_line = format!("globs: {}", format_yaml_scalar(&scope_paths.join(", ")));

    let Some(split) = split_frontmatter_optional(markdown) else {
        let trimmed = markdown.trim_start_matches('\u{feff}');
        if trimmed.lines().next().map(str::trim) == Some("---") {
            return markdown.to_string();
        }
        let mut out = String::new();
        out.push_str("---\n");
        out.push_str(&globs_line);
        out.push_str("\n---\n");
        out.push_str(trimmed);
        if !trimmed.is_empty() && !trimmed.ends_with('\n') {
            out.push('\n');
        }
        return out;
    };

    let mut kept = strip_top_level_key(&split.frontmatter_lines, "globs");
    kept.push(globs_line);

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !split.body_lines.is_empty() {
        out.push_str(&split.body_lines.join("\n"));
        out.push('\n');
    }
    out
}
