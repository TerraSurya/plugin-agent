use std::io::{self, BufRead, Write};

use serde_json::{Map, Value, json};

use super::tools::{call_tool, tool_definitions};
use super::{
    ERR_INVALID_PARAMS, ERR_INVALID_REQUEST, ERR_METHOD_NOT_FOUND, ERR_PARSE, GatewayState,
    MAX_FRAME_BYTES, MCP_PROTOCOL_VERSION,
};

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
pub(super) fn read_bounded_line<R: BufRead>(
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

fn write_frame<W: Write>(writer: &mut W, frame: &Value) -> Result<(), String> {
    let encoded = serde_json::to_string(frame).map_err(|e| e.to_string())?;
    writer
        .write_all(encoded.as_bytes())
        .and_then(|()| writer.write_all(b"\n"))
        .and_then(|()| writer.flush())
        .map_err(|e| format!("failed writing stdout: {e}"))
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
