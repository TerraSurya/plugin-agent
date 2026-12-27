use super::tools::{list_safe_resources, resolve_safe_resource_path};
use super::*;
use crate::skill_loader::MAX_SKILL_BYTES;
use serde_json::{Value, json};
use std::fs;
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
