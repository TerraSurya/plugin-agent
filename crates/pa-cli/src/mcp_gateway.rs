use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Component, Path, PathBuf};

use pa_core::{
    ReduceOptions, RetrievalRequest, SkillCandidate, parse_skill_markdown, reduce_skill_markdown,
    retrieve_within_budget, validate_relative_path, walk_files_no_symlinks,
};
use serde_json::{Map, Value, json};

use crate::skill_loader::{MAX_SKILL_BYTES, load_indexed_skills, read_regular_file_utf8_bounded};

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const DEFAULT_SEARCH_BUDGET_TOKENS: usize = 2000;
const MAX_FRAME_BYTES: usize = 1_048_576; // 1 MiB per JSON-RPC frame
const MAX_RESOURCE_BYTES: u64 = 1_048_576; // 1 MiB per Tier-3 resource

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_INTERNAL: i64 = -32603;

/// Indexed metadata for a single skill served by the read-only MCP gateway.
#[derive(Debug, Clone)]
pub struct GatewaySkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub depends_on: Vec<String>,
    pub tokens: usize,
    pub skill_dir: PathBuf,
    pub skill_md_path: PathBuf,
}

/// In-memory skill index backing `pa mcp-gateway`.
#[derive(Debug, Clone)]
pub struct GatewayState {
    skills: BTreeMap<String, GatewaySkill>,
    candidates: Vec<SkillCandidate>,
}

impl GatewayState {
    /// Builds a deterministic, read-only skill index from one or more root directories.
    ///
    /// First root wins on duplicate skill IDs; symlinked `SKILL.md` files, paths escaping
    /// their root, oversized files (>1 MiB), invalid UTF-8, and unparseable frontmatter are
    /// skipped so indexed skills stay aligned with `load_skill`. Diagnostics go to `stderr` only.
    pub fn from_roots(roots: &[PathBuf]) -> Result<Self, String> {
        if roots.is_empty() {
            return Err("at least one --root directory is required".to_string());
        }

        let mut skills: BTreeMap<String, GatewaySkill> = BTreeMap::new();

        for root in roots {
            let loaded = load_indexed_skills(root, "mcp-gateway", true)?;
            for skill in loaded {
                if skill.native_only {
                    continue;
                }
                if skills.contains_key(&skill.id) {
                    eprintln!(
                        "mcp-gateway: skipping duplicate skill `{}` from {}",
                        skill.id,
                        root.display()
                    );
                    continue;
                }
                skills.insert(
                    skill.id.clone(),
                    GatewaySkill {
                        id: skill.id,
                        name: skill.name,
                        description: skill.description,
                        depends_on: skill.depends_on,
                        tokens: skill.tokens,
                        skill_dir: skill.skill_dir,
                        skill_md_path: skill.skill_md_path,
                    },
                );
            }
        }

        let candidates = skills
            .values()
            .map(|s| SkillCandidate {
                id: s.id.clone(),
                name: s.name.clone(),
                description: s.description.clone(),
                depends_on: s.depends_on.clone(),
                tokens: s.tokens,
            })
            .collect();

        Ok(Self { skills, candidates })
    }
}

/// Runs the stdio JSON-RPC 2.0 MCP gateway using process stdin/stdout.
pub fn run_stdio(state: &GatewayState) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_stdio_loop(state, stdin.lock(), stdout.lock())
}

/// Reads a single newline-delimited frame bounded by `max_bytes`.
///
/// Returns `Ok(None)` on EOF, `Ok(Some(Ok(bytes)))` for a normal frame, and
/// `Ok(Some(Err(())))` when a frame exceeds `max_bytes` (draining through `\n` or EOF
/// without buffering the oversized remainder in memory).
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> io::Result<Option<Result<Vec<u8>, ()>>> {
    let mut buf = Vec::new();
    let mut overflow = false;

    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            if buf.is_empty() && !overflow {
                return Ok(None);
            }
            return Ok(Some(if overflow { Err(()) } else { Ok(buf) }));
        }

        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            if !overflow {
                let take = pos + 1;
                if buf.len().saturating_add(take) > max_bytes {
                    overflow = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(&avail[..take]);
                }
            }
            reader.consume(pos + 1);
            return Ok(Some(if overflow { Err(()) } else { Ok(buf) }));
        }

        let len = avail.len();
        if !overflow {
            if buf.len().saturating_add(len) > max_bytes {
                overflow = true;
                buf.clear();
            } else {
                buf.extend_from_slice(avail);
            }
        }
        reader.consume(len);
    }
}

fn is_valid_request_id(id: &Value) -> bool {
    matches!(id, Value::String(_) | Value::Number(_))
}

/// Runs the newline-delimited JSON-RPC 2.0 MCP loop over arbitrary `BufRead` / `Write`.
///
/// Conforms to MCP `2025-03-26` single-message stdio framing:
/// - Enforces a 1 MiB maximum frame size.
/// - Requires `"jsonrpc": "2.0"` and rejects invalid `id` types (`null`, bool, object, array).
/// - Intentionally rejects JSON-RPC batch arrays with `-32600` to keep stdio memory bounded.
/// - Returns tool-execution failures as `{ content: [...], isError: true }`.
/// - Emits zero diagnostics on the protocol stream.
pub fn run_stdio_loop<R: BufRead, W: Write>(
    state: &GatewayState,
    reader: R,
    writer: W,
) -> Result<(), String> {
    serve(reader, writer, |method, params| {
        handle_request(state, method, params)
    })
}

pub(crate) fn serve<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    dispatch: impl Fn(&str, Option<&Value>) -> Result<Value, (i64, String)>,
) -> Result<(), String> {
    loop {
        let frame = match read_bounded_line(&mut reader, MAX_FRAME_BYTES) {
            Ok(Some(res)) => res,
            Ok(None) => break,
            Err(e) => return Err(format!("failed reading stdin: {e}")),
        };

        let bytes = match frame {
            Ok(b) => b,
            Err(()) => {
                send_error(
                    &mut writer,
                    Value::Null,
                    ERR_INVALID_REQUEST,
                    format!("invalid request: frame exceeds {MAX_FRAME_BYTES} byte limit"),
                )?;
                continue;
            }
        };

        let line = match std::str::from_utf8(&bytes) {
            Ok(s) => s,
            Err(err) => {
                send_error(
                    &mut writer,
                    Value::Null,
                    ERR_PARSE,
                    format!("parse error: invalid UTF-8 ({err})"),
                )?;
                continue;
            }
        };

        if line.trim().is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(err) => {
                send_error(
                    &mut writer,
                    Value::Null,
                    ERR_PARSE,
                    format!("parse error: {err}"),
                )?;
                continue;
            }
        };

        let Some(obj) = req.as_object() else {
            let msg = if req.is_array() {
                "invalid request: JSON-RPC batching is not supported by this stdio gateway"
            } else {
                "invalid request: expected JSON object"
            };
            send_error(
                &mut writer,
                Value::Null,
                ERR_INVALID_REQUEST,
                msg.to_string(),
            )?;
            continue;
        };

        // Extract `id` before validation so protocol errors reflect valid IDs only.
        let id_field = obj.get("id");
        if let Some(id_val) = id_field
            && !is_valid_request_id(id_val)
        {
            send_error(
                &mut writer,
                Value::Null,
                ERR_INVALID_REQUEST,
                "invalid request: `id` must be a string or number".to_string(),
            )?;
            continue;
        }
        let err_id = id_field.cloned().unwrap_or(Value::Null);

        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            send_error(
                &mut writer,
                err_id,
                ERR_INVALID_REQUEST,
                "invalid request: `jsonrpc` must be \"2.0\"".to_string(),
            )?;
            continue;
        }

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            send_error(
                &mut writer,
                err_id,
                ERR_INVALID_REQUEST,
                "invalid request: missing string `method`".to_string(),
            )?;
            continue;
        };

        // Notifications omit `id` and must not receive a response.
        let Some(req_id) = id_field.cloned() else {
            continue;
        };

        let params = obj.get("params");
        if let Some(p) = params
            && !p.is_object()
            && !p.is_array()
        {
            send_error(
                &mut writer,
                req_id,
                ERR_INVALID_PARAMS,
                "invalid params: must be an object or array".to_string(),
            )?;
            continue;
        }

        match dispatch(method, params) {
            Ok(result) => send_result(&mut writer, req_id, result)?,
            Err((code, message)) => send_error(&mut writer, req_id, code, message)?,
        }
    }
    Ok(())
}

fn send_result<W: Write>(writer: &mut W, id: Value, result: Value) -> Result<(), String> {
    let frame = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    });
    write_frame(writer, &frame)
}

fn send_error<W: Write>(
    writer: &mut W,
    id: Value,
    code: i64,
    message: String,
) -> Result<(), String> {
    let frame = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        },
    });
    write_frame(writer, &frame)
}

fn tool_error_result(message: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": message.into() }],
        "isError": true,
    })
}

fn write_frame<W: Write>(writer: &mut W, frame: &Value) -> Result<(), String> {
    let encoded = serde_json::to_string(frame).map_err(|e| e.to_string())?;
    writer
        .write_all(encoded.as_bytes())
        .and_then(|()| writer.write_all(b"\n"))
        .and_then(|()| writer.flush())
        .map_err(|e| format!("failed writing stdout: {e}"))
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

fn handle_request(
    state: &GatewayState,
    method: &str,
    params: Option<&Value>,
) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "tools": { "listChanged": false },
            },
            "serverInfo": {
                "name": "plugin-agent-gateway",
                "version": env!("CARGO_PKG_VERSION"),
            },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let params_obj = params.and_then(Value::as_object).ok_or_else(|| {
                (
                    ERR_INVALID_PARAMS,
                    "tools/call requires params object".into(),
                )
            })?;
            let tool_name = params_obj
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    (
                        ERR_INVALID_PARAMS,
                        "tools/call requires string `name`".into(),
                    )
                })?;
            let empty_args = Map::new();
            let args = match params_obj.get("arguments") {
                None => &empty_args,
                Some(Value::Object(map)) => map,
                Some(_) => {
                    return Err((
                        ERR_INVALID_PARAMS,
                        "tools/call `arguments` must be an object".into(),
                    ));
                }
            };
            call_tool(state, tool_name, args)
        }
        other => Err((ERR_METHOD_NOT_FOUND, format!("method not found: {other}"))),
    }
}

fn read_only_annotations() -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

fn tool_definitions() -> Value {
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

fn call_tool(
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

fn resolve_safe_resource_path(skill_dir: &Path, rel_raw: &str) -> Result<PathBuf, String> {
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

fn list_safe_resources(skill_dir: &Path) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pa-gateway-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn run_rpc_lines(state: &GatewayState, requests: &[Value]) -> Vec<Value> {
        let mut input = String::new();
        for req in requests {
            input.push_str(&serde_json::to_string(req).unwrap());
            input.push('\n');
        }
        let mut output = Vec::new();
        run_stdio_loop(state, input.as_bytes(), &mut output).unwrap();
        let text = String::from_utf8(output).expect("valid utf-8 stdout");
        text.lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("strict single-line JSON-RPC"))
            .collect()
    }

    #[test]
    fn stdio_session_handles_initialize_notifications_tools_list_and_errors() {
        let root = make_temp_dir("session");
        let skill_dir = root.join("skills").join("alpha");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: alpha\ndescription: Alpha skill.\n---\nAlpha body.\n",
        )
        .unwrap();

        let state = GatewayState::from_roots(std::slice::from_ref(&root)).unwrap();
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n",
            "{not valid json}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"unknown/method\"}\n",
        );

        let mut output = Vec::new();
        run_stdio_loop(&state, input.as_bytes(), &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        let frames: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("valid json frame"))
            .collect();

        // Notification emitted no response: 5 responses total.
        assert_eq!(frames.len(), 5);
        assert_eq!(frames[0]["id"], 1);
        assert_eq!(frames[0]["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert_eq!(
            frames[0]["result"]["serverInfo"]["name"],
            "plugin-agent-gateway"
        );

        assert_eq!(frames[1]["id"], 2);
        assert_eq!(frames[1]["result"], json!({}));

        assert_eq!(frames[2]["id"], 3);
        let tools = frames[2]["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec!["search_skills", "load_skill", "read_skill_resource"]
        );
        assert!(!names.contains(&"exec_skill_script"));
        for tool in tools {
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert_eq!(tool["annotations"]["destructiveHint"], false);
        }

        assert_eq!(frames[3]["error"]["code"], ERR_PARSE);
        assert_eq!(frames[4]["id"], 4);
        assert_eq!(frames[4]["error"]["code"], ERR_METHOD_NOT_FOUND);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn search_skills_pulls_prerequisite_closure_across_multiple_roots() {
        let root_a = make_temp_dir("multi-a");
        let root_b = make_temp_dir("multi-b");
        let base_dir = root_a.join("skills").join("core-base");
        let async_dir = root_b.join("skills").join("rust-async");
        fs::create_dir_all(&base_dir).unwrap();
        fs::create_dir_all(&async_dir).unwrap();
        fs::write(
            base_dir.join("SKILL.md"),
            "---\nname: core-base\ndescription: Foundational rules.\n---\nFollow core rules.\n",
        )
        .unwrap();
        fs::write(
            async_dir.join("SKILL.md"),
            "---\nname: rust-async\ndescription: Async tokio patterns.\ndepends_on:\n  - core-base\n---\nUse async cleanly.\n",
        )
        .unwrap();

        let state = GatewayState::from_roots(&[root_a.clone(), root_b.clone()]).unwrap();
        let responses = run_rpc_lines(
            &state,
            &[json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "search_skills",
                    "arguments": { "query": "tokio async", "budget_tokens": 500 }
                }
            })],
        );
        let selected = responses[0]["result"]["structuredContent"]["selected"]
            .as_array()
            .unwrap();
        assert_eq!(selected, &vec![json!("core-base"), json!("rust-async")]);

        let _ = fs::remove_dir_all(&root_a);
        let _ = fs::remove_dir_all(&root_b);
    }

    #[test]
    fn load_skill_returns_exact_reduced_and_is_error_for_unknown() {
        let root = make_temp_dir("load");
        let skill_dir = root.join("skills").join("builder");
        fs::create_dir_all(skill_dir.join("references")).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: builder\ndescription: \"Build app. Extra detail.\"\n---\n\n## Background\n\nLong intro.\n\n## Steps\n\n1. Run cargo build.\n",
        )
        .unwrap();
        fs::write(
            skill_dir.join("references").join("guide.md"),
            "Guide text.\n",
        )
        .unwrap();

        let state = GatewayState::from_roots(std::slice::from_ref(&root)).unwrap();
        let responses = run_rpc_lines(
            &state,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "load_skill",
                        "arguments": { "skill_id": "builder" }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "load_skill",
                        "arguments": { "skill_id": "builder", "aggressive": true }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "load_skill",
                        "arguments": { "skill_id": "missing" }
                    }
                }),
            ],
        );

        let full_body = responses[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(full_body.contains("## Background"));
        assert!(full_body.contains("1. Run cargo build."));
        assert_eq!(
            responses[0]["result"]["structuredContent"]["resources"],
            json!(["references/guide.md"])
        );

        let reduced_body = responses[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(!reduced_body.contains("Long intro."));
        assert!(reduced_body.contains("1. Run cargo build."));
        assert_eq!(responses[1]["result"]["structuredContent"]["reduced"], true);
        assert!(
            responses[1]["result"]["structuredContent"]["after_tokens"]
                .as_u64()
                .unwrap()
                < responses[1]["result"]["structuredContent"]["before_tokens"]
                    .as_u64()
                    .unwrap()
        );

        assert_eq!(responses[2]["result"]["isError"], true);
        assert!(
            responses[2]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("unknown skill")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_skill_resource_serves_valid_files_and_returns_is_error_for_traversal_and_symlinks() {
        let root = make_temp_dir("resource");
        let outside = make_temp_dir("outside");
        let secret_file = outside.join("secret.txt");
        fs::write(&secret_file, "top secret").unwrap();

        let skill_dir = root.join("skills").join("docs");
        fs::create_dir_all(skill_dir.join("references")).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: docs\ndescription: Docs helper.\n---\nSee references/guide.md.\n",
        )
        .unwrap();
        fs::write(
            skill_dir.join("references").join("guide.md"),
            "Safe reference content.\n",
        )
        .unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret_file, skill_dir.join("references").join("escape.md"))
            .unwrap();

        let state = GatewayState::from_roots(std::slice::from_ref(&root)).unwrap();
        let mut reqs = vec![
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "read_skill_resource",
                    "arguments": { "skill_id": "docs", "path": "references/guide.md" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "read_skill_resource",
                    "arguments": { "skill_id": "docs", "path": "../outside.txt" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "read_skill_resource",
                    "arguments": { "skill_id": "docs", "path": "/etc/passwd" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "read_skill_resource",
                    "arguments": { "skill_id": "docs", "path": "references/../../outside.txt" }
                }
            }),
        ];
        #[cfg(unix)]
        reqs.push(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "read_skill_resource",
                "arguments": { "skill_id": "docs", "path": "references/escape.md" }
            }
        }));

        let responses = run_rpc_lines(&state, &reqs);
        assert_eq!(
            responses[0]["result"]["content"][0]["text"],
            "Safe reference content.\n"
        );
        for resp in &responses[1..] {
            assert_eq!(resp["result"]["isError"], true);
        }

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn mcp_conformance_rejects_bad_jsonrpc_id_batch_and_extra_args() {
        let root = make_temp_dir("conformance");
        let skill_dir = root.join("skills").join("alpha");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: alpha\ndescription: Alpha skill.\n---\nAlpha body.\n",
        )
        .unwrap();

        let state = GatewayState::from_roots(std::slice::from_ref(&root)).unwrap();
        let responses = run_rpc_lines(
            &state,
            &[
                json!({ "id": 1, "method": "ping" }),
                json!({ "jsonrpc": "1.0", "id": 2, "method": "ping" }),
                json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
                json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }),
                json!({ "jsonrpc": "2.0", "id": {}, "method": "ping" }),
                json!({ "jsonrpc": "2.0", "id": [], "method": "ping" }),
                json!([{ "jsonrpc": "2.0", "id": 7, "method": "ping" }]),
                json!({
                    "jsonrpc": "2.0",
                    "id": 8,
                    "method": "tools/call",
                    "params": {
                        "name": "search_skills",
                        "arguments": { "query": "alpha", "extra": 123 }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 9,
                    "method": "tools/call",
                    "params": {
                        "name": "load_skill",
                        "arguments": { "skill_id": "alpha", "unknown": true }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 10,
                    "method": "tools/call",
                    "params": {
                        "name": "read_skill_resource",
                        "arguments": { "skill_id": "alpha", "path": "SKILL.md", "foo": "bar" }
                    }
                }),
            ],
        );

        assert_eq!(responses.len(), 10);
        for resp in &responses[..7] {
            assert_eq!(resp["error"]["code"], ERR_INVALID_REQUEST, "{resp}");
        }
        for resp in &responses[7..] {
            assert_eq!(resp["error"]["code"], ERR_INVALID_PARAMS, "{resp}");
            assert!(
                resp["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("additionalProperties"),
                "{resp}"
            );
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_oversized_frame_oversized_skill_and_oversized_resource() {
        let root = make_temp_dir("caps");
        let good_dir = root.join("skills").join("good");
        let big_dir = root.join("skills").join("oversized");
        let bad_dir = root.join("skills").join("invalid-fm");
        fs::create_dir_all(good_dir.join("references")).unwrap();
        fs::create_dir_all(&big_dir).unwrap();
        fs::create_dir_all(&bad_dir).unwrap();

        fs::write(
            good_dir.join("SKILL.md"),
            "---\nname: good\ndescription: Good skill.\n---\nBody.\n",
        )
        .unwrap();
        fs::write(
            good_dir.join("references").join("huge.txt"),
            "x".repeat((MAX_RESOURCE_BYTES as usize) + 16),
        )
        .unwrap();
        fs::write(
            big_dir.join("SKILL.md"),
            format!(
                "---\nname: oversized\ndescription: Too big.\n---\n{}",
                "a".repeat((MAX_SKILL_BYTES as usize) + 64)
            ),
        )
        .unwrap();
        fs::write(bad_dir.join("SKILL.md"), "not valid frontmatter\n").unwrap();

        // Indexing skips oversized and invalid frontmatter skills cleanly.
        let state = GatewayState::from_roots(std::slice::from_ref(&root)).unwrap();
        assert!(state.skills.contains_key("good"));
        assert!(!state.skills.contains_key("oversized"));
        assert!(!state.skills.contains_key("invalid-fm"));

        // Oversized frame returns -32600 without terminating the loop.
        let mut input = "x".repeat(MAX_FRAME_BYTES + 128);
        input.push('\n');
        input.push_str("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n");
        input.push_str(
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"read_skill_resource\",\"arguments\":{\"skill_id\":\"good\",\"path\":\"references/huge.txt\"}}}\n",
        );

        let mut output = Vec::new();
        run_stdio_loop(&state, input.as_bytes(), &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        let frames: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("valid json frame"))
            .collect();

        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0]["error"]["code"], ERR_INVALID_REQUEST);
        assert_eq!(frames[1]["id"], 1);
        assert_eq!(frames[1]["result"], json!({}));
        assert_eq!(frames[2]["id"], 2);
        assert_eq!(frames[2]["result"]["isError"], true);
        assert!(
            frames[2]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("byte limit")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn list_safe_resources_filters_noise_dirs_and_rejects_backslash_abs_path() {
        let root = make_temp_dir("resource-filter");
        let skill_dir = root.join("skills").join("filter");
        fs::create_dir_all(skill_dir.join("references")).unwrap();
        fs::create_dir_all(skill_dir.join(".git")).unwrap();
        fs::create_dir_all(skill_dir.join("__pycache__")).unwrap();
        fs::create_dir_all(skill_dir.join("node_modules/pkg")).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: filter\ndescription: Filter test.\n---\nBody.\n",
        )
        .unwrap();
        fs::write(skill_dir.join("references/guide.md"), "Guide.\n").unwrap();
        fs::write(skill_dir.join(".git/config"), "git").unwrap();
        fs::write(skill_dir.join("__pycache__/mod.pyc"), "pyc").unwrap();
        fs::write(skill_dir.join("node_modules/pkg/index.js"), "js").unwrap();

        let listed = list_safe_resources(&skill_dir);
        assert_eq!(listed, vec!["references/guide.md"]);
        assert!(resolve_safe_resource_path(&skill_dir, r"\etc\passwd").is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_non_structured_jsonrpc_params_scalars() {
        let root = make_temp_dir("scalar-params");
        let state = GatewayState::from_roots(std::slice::from_ref(&root)).unwrap();
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":"bad"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping","params":42}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","params":true}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"ping","params":null}"#,
        ]
        .join("\n");
        let mut output = Vec::new();
        run_stdio_loop(&state, input.as_bytes(), &mut output).unwrap();
        let frames: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(frames.len(), 4);
        for f in frames {
            assert_eq!(f["error"]["code"], ERR_INVALID_PARAMS);
        }
        let _ = fs::remove_dir_all(&root);
    }
}
