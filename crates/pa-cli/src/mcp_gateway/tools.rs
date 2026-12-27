use std::fs;
use std::path::{Component, Path, PathBuf};

use pa_core::{
    ReduceOptions, RetrievalRequest, parse_skill_markdown, reduce_skill_markdown,
    retrieve_within_budget, validate_relative_path, walk_files_no_symlinks,
};
use serde_json::{Map, Value, json};

use crate::skill_loader::{MAX_SKILL_BYTES, read_regular_file_utf8_bounded};

use super::{
    DEFAULT_SEARCH_BUDGET_TOKENS, ERR_INTERNAL, ERR_INVALID_PARAMS, GatewayState,
    MAX_RESOURCE_BYTES,
};

fn tool_error_result(message: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": message.into() }],
        "isError": true,
    })
}

fn reject_unknown_args(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), (i64, String)> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err((
                ERR_INVALID_PARAMS,
                format!("unexpected argument `{key}` (additionalProperties: false)"),
            ));
        }
    }
    Ok(())
}

fn read_only_annotations() -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

pub(super) fn tool_definitions() -> Value {
    let annotations = read_only_annotations();
    json!([
        {
            "name": "search_skills",
            "description": "Rank skills with dependency-graph retrieval and return whole prerequisite closures within a token budget.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Keywords matched against skill names and descriptions."
                    },
                    "budget_tokens": {
                        "type": "integer",
                        "minimum": 0,
                        "default": DEFAULT_SEARCH_BUDGET_TOKENS,
                        "description": "Maximum total active tokens for selected skill closures."
                    }
                },
                "required": ["query"],
                "additionalProperties": false
            },
            "annotations": annotations,
        },
        {
            "name": "load_skill",
            "description": "Load a skill's Tier-2 SKILL.md body (optionally compressed with SkillReducer) and list safe Tier-3 resource paths.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "skill_id": {
                        "type": "string",
                        "description": "Logical skill ID returned by search_skills."
                    },
                    "reduced": {
                        "type": "boolean",
                        "default": false,
                        "description": "Apply deterministic SkillReducer compression before returning the body."
                    },
                    "aggressive": {
                        "type": "boolean",
                        "default": false,
                        "description": "Drop non-actionable narrative sections (implies reduced)."
                    }
                },
                "required": ["skill_id"],
                "additionalProperties": false
            },
            "annotations": annotations,
        },
        {
            "name": "read_skill_resource",
            "description": "Read a Tier-3 text resource file strictly inside a skill directory (traversal and symlink escapes are rejected).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "skill_id": {
                        "type": "string",
                        "description": "Logical skill ID owning the requested resource."
                    },
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the skill directory (e.g. references/setup.md)."
                    }
                },
                "required": ["skill_id", "path"],
                "additionalProperties": false
            },
            "annotations": annotations,
        }
    ])
}

pub(super) fn call_tool(
    state: &GatewayState,
    name: &str,
    args: &Map<String, Value>,
) -> Result<Value, (i64, String)> {
    match name {
        "search_skills" => tool_search_skills(state, args),
        "load_skill" => tool_load_skill(state, args),
        "read_skill_resource" => tool_read_skill_resource(state, args),
        other => Err((ERR_INVALID_PARAMS, format!("unknown tool `{other}`"))),
    }
}

fn tool_search_skills(
    state: &GatewayState,
    args: &Map<String, Value>,
) -> Result<Value, (i64, String)> {
    reject_unknown_args(args, &["query", "budget_tokens"])?;
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "`query` must be a non-empty string".into(),
            )
        })?;

    let budget_tokens = match args.get("budget_tokens") {
        None => DEFAULT_SEARCH_BUDGET_TOKENS,
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| {
                (
                    ERR_INVALID_PARAMS,
                    "`budget_tokens` must be a non-negative integer".into(),
                )
            })?,
    };

    let req = RetrievalRequest::new(query, budget_tokens);
    let result = match retrieve_within_budget(&state.candidates, &req) {
        Ok(r) => r,
        Err(e) => return Ok(tool_error_result(e.to_string())),
    };

    let matches: Vec<Value> = result
        .selected
        .iter()
        .filter_map(|id| state.skills.get(id))
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "description": s.description,
                "tokens": s.tokens,
            })
        })
        .collect();

    let payload = json!({
        "selected": result.selected,
        "scores": result.scores,
        "total_tokens": result.total_tokens,
        "budget_tokens": budget_tokens,
        "dropped": result.dropped,
        "missing_dependencies": result.missing_dependencies,
        "matches": matches,
    });
    let text = serde_json::to_string_pretty(&payload).map_err(|e| (ERR_INTERNAL, e.to_string()))?;

    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": payload,
        "isError": false,
    }))
}

fn tool_load_skill(
    state: &GatewayState,
    args: &Map<String, Value>,
) -> Result<Value, (i64, String)> {
    reject_unknown_args(args, &["skill_id", "reduced", "aggressive"])?;
    let skill_id = args
        .get("skill_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "`skill_id` must be a non-empty string".into(),
            )
        })?;

    let reduced_flag = match args.get("reduced") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return Err((ERR_INVALID_PARAMS, "`reduced` must be a boolean".into()));
        }
    };
    let aggressive = match args.get("aggressive") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return Err((ERR_INVALID_PARAMS, "`aggressive` must be a boolean".into()));
        }
    };
    let use_reducer = reduced_flag || aggressive;

    let Some(skill) = state.skills.get(skill_id) else {
        return Ok(tool_error_result(format!("unknown skill `{skill_id}`")));
    };

    let raw = match read_regular_file_utf8_bounded(&skill.skill_md_path, MAX_SKILL_BYTES) {
        Ok(content) => content,
        Err(err) => {
            return Ok(tool_error_result(format!(
                "failed reading skill `{skill_id}`: {err}"
            )));
        }
    };

    let resources = list_safe_resources(&skill.skill_dir);

    let structured = if use_reducer {
        let reduced = match reduce_skill_markdown(
            &raw,
            &ReduceOptions {
                aggressive,
                ..ReduceOptions::default()
            },
        ) {
            Ok(r) => r,
            Err(e) => return Ok(tool_error_result(e.to_string())),
        };
        let doc = match parse_skill_markdown(&reduced.content) {
            Ok(d) => d,
            Err(e) => return Ok(tool_error_result(e.to_string())),
        };
        json!({
            "skill_id": skill.id,
            "name": doc.name,
            "description": doc.description,
            "paths": doc.paths,
            "depends_on": doc.depends_on,
            "reduced": true,
            "aggressive": aggressive,
            "before_tokens": reduced.before_tokens,
            "after_tokens": reduced.after_tokens,
            "saved_tokens": reduced.saved_tokens,
            "removed_sections": reduced.removed_sections,
            "description_trimmed": reduced.description_trimmed,
            "resources": resources,
            "body": doc.body,
        })
    } else {
        let doc = match parse_skill_markdown(&raw) {
            Ok(d) => d,
            Err(e) => return Ok(tool_error_result(e.to_string())),
        };
        json!({
            "skill_id": skill.id,
            "name": doc.name,
            "description": doc.description,
            "paths": doc.paths,
            "depends_on": doc.depends_on,
            "reduced": false,
            "aggressive": false,
            "resources": resources,
            "body": doc.body,
        })
    };

    let body_text = structured["body"].as_str().unwrap_or_default().to_string();
    Ok(json!({
        "content": [{ "type": "text", "text": body_text }],
        "structuredContent": structured,
        "isError": false,
    }))
}

fn tool_read_skill_resource(
    state: &GatewayState,
    args: &Map<String, Value>,
) -> Result<Value, (i64, String)> {
    reject_unknown_args(args, &["skill_id", "path"])?;
    let skill_id = args
        .get("skill_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "`skill_id` must be a non-empty string".into(),
            )
        })?;

    let rel_raw = args
        .get("path")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "`path` must be a non-empty relative string".into(),
            )
        })?;

    let Some(skill) = state.skills.get(skill_id) else {
        return Ok(tool_error_result(format!("unknown skill `{skill_id}`")));
    };

    let target_path = match resolve_safe_resource_path(&skill.skill_dir, rel_raw) {
        Ok(p) => p,
        Err(msg) => return Ok(tool_error_result(msg)),
    };

    let content = match read_regular_file_utf8_bounded(&target_path, MAX_RESOURCE_BYTES) {
        Ok(c) => c,
        Err(msg) => {
            return Ok(tool_error_result(format!(
                "resource `{rel_raw}` unavailable: {msg}"
            )));
        }
    };
    let bytes = content.len();

    let payload = json!({
        "skill_id": skill.id,
        "path": rel_raw,
        "bytes": bytes,
        "content": content,
    });
    Ok(json!({
        "content": [{ "type": "text", "text": content }],
        "structuredContent": payload,
        "isError": false,
    }))
}

pub(super) fn resolve_safe_resource_path(
    skill_dir: &Path,
    rel_raw: &str,
) -> Result<PathBuf, String> {
    if rel_raw.starts_with('/') || rel_raw.starts_with('\\') {
        return Err("invalid path: absolute paths are rejected".into());
    }
    let candidate =
        validate_relative_path(skill_dir, rel_raw).map_err(|err| format!("invalid path: {err}"))?;
    let canon_target =
        fs::canonicalize(&candidate).map_err(|_| format!("resource `{rel_raw}` not found"))?;
    if !canon_target.starts_with(skill_dir) {
        return Err("invalid path: resolved path escapes skill directory".into());
    }
    Ok(canon_target)
}

pub(super) fn list_safe_resources(skill_dir: &Path) -> Vec<String> {
    let Ok(paths) = walk_files_no_symlinks(skill_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for path in paths {
        let Ok(rel) = path.strip_prefix(skill_dir) else {
            continue;
        };
        if rel.components().any(|c| {
            matches!(
                c,
                Component::Normal(name)
                    if matches!(
                        name.to_str(),
                        Some(".git" | "__pycache__" | "node_modules")
                    )
            )
        }) {
            continue;
        }
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str != "SKILL.md" {
            out.push(rel_str);
        }
    }
    out.sort();
    out
}
