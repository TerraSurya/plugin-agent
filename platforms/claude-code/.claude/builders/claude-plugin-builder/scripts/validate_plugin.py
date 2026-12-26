#!/usr/bin/env python3
"""Strict validator for Claude Code plugins (.claude-plugin/ layout, path safety, subagents, hooks, MCP/LSP)."""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
ALLOWED_HOOK_EVENTS = {
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Stop",
    "StopFailure",
}
ALLOWED_HANDLER_TYPES = {"command", "http", "mcp_tool", "prompt", "agent"}
FORBIDDEN_PLUGIN_SUBAGENT_FIELDS = {"hooks", "mcpServers", "permissionMode"}


def _add(findings: list[dict[str, str]], severity: str, file_rel: str, message: str) -> None:
    findings.append({"severity": severity, "file": file_rel, "message": message})


def _parse_frontmatter(text: str) -> dict[str, Any] | None:
    if not text.startswith("---\n") and not text.startswith("---\r\n"):
        return None
    lines = text.splitlines()
    end_idx = next((idx for idx in range(1, len(lines)) if lines[idx].strip() == "---"), None)
    if end_idx is None:
        return None
    data: dict[str, Any] = {}
    fm = lines[1:end_idx]
    i = 0
    while i < len(fm):
        line = fm[i]
        if not line.strip() or line.strip().startswith("#") or ":" not in line or line.startswith((" ", "\t", "-")):
            i += 1
            continue
        k, raw = line.split(":", 1)
        k = k.strip()
        v = raw.strip()
        if v == "":
            items: list[str] = []
            i += 1
            while i < len(fm) and fm[i].lstrip().startswith("- "):
                items.append(fm[i].lstrip()[2:].strip().strip("'\""))
                i += 1
            data[k] = items if items else ""
            continue
        data[k] = v.strip("'\"")
        i += 1
    return data


def _check_safe_rel(plugin_dir: Path, path_val: Any, field: str, findings: list[dict[str, str]], file_rel: str) -> None:
    if isinstance(path_val, list):
        for item in path_val:
            _check_safe_rel(plugin_dir, item, field, findings, file_rel)
        return
    if not isinstance(path_val, str):
        return
    if ".." in Path(path_val).parts:
        _add(findings, "error", file_rel, f"Path traversal '..' is forbidden in '{field}': {path_val}")
        return
    resolved = (plugin_dir / path_val).resolve()
    try:
        resolved.relative_to(plugin_dir.resolve())
    except ValueError:
        _add(findings, "error", file_rel, f"Path '{path_val}' in '{field}' escapes plugin root.")
        return
    if not resolved.exists():
        _add(findings, "error", file_rel, f"Referenced path '{path_val}' in '{field}' does not exist.")


def _validate_manifest_and_layout(plugin_dir: Path, findings: list[dict[str, str]]) -> dict[str, Any]:
    dot_dir = plugin_dir / ".claude-plugin"
    manifest_path = dot_dir / "plugin.json"

    if dot_dir.is_dir():
        for entry in sorted(dot_dir.iterdir()):
            if entry.name != "plugin.json":
                _add(
                    findings,
                    "error",
                    f".claude-plugin/{entry.name}",
                    f"Only plugin.json belongs inside .claude-plugin/; move '{entry.name}' to the plugin root.",
                )

    if not manifest_path.is_file():
        _add(findings, "warning", ".claude-plugin/plugin.json", "Missing .claude-plugin/plugin.json (auto-discovery only).")
        return {}

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add(findings, "error", ".claude-plugin/plugin.json", f"Invalid JSON: {exc}")
        return {}

    if not isinstance(manifest, dict):
        _add(findings, "error", ".claude-plugin/plugin.json", "Manifest root must be a JSON object.")
        return {}

    name = manifest.get("name")
    if not isinstance(name, str) or not KEBAB_RE.match(name):
        _add(findings, "error", ".claude-plugin/plugin.json", "Field 'name' is required and must be lowercase kebab-case.")

    for field in ("skills", "commands", "agents", "hooks", "mcpServers", "lspServers", "outputStyles"):
        val = manifest.get(field)
        if isinstance(val, (str, list)):
            _check_safe_rel(plugin_dir, val, field, findings, ".claude-plugin/plugin.json")

    return manifest


def _validate_skills(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    skills_dir = plugin_dir / "skills"
    if not skills_dir.is_dir():
        return 0
    count = 0
    for entry in sorted(skills_dir.iterdir()):
        if not entry.is_dir():
            continue
        skill_md = entry / "SKILL.md"
        rel = f"skills/{entry.name}/SKILL.md"
        if not skill_md.is_file():
            _add(findings, "error", rel, "Skill directory missing SKILL.md.")
            continue
        count += 1
        fm = _parse_frontmatter(skill_md.read_text(encoding="utf-8"))
        if fm is None:
            _add(findings, "error", rel, "SKILL.md missing YAML frontmatter.")
            continue
        s_name = fm.get("name")
        if not isinstance(s_name, str) or not KEBAB_RE.match(s_name) or len(s_name) > 64:
            _add(findings, "error", rel, "Skill 'name' must be kebab-case <= 64 chars.")
        elif s_name != entry.name:
            _add(findings, "error", rel, f"Skill 'name' ('{s_name}') must match folder '{entry.name}'.")
        s_desc = fm.get("description")
        if not isinstance(s_desc, str) or not s_desc.strip() or len(s_desc) > 1024:
            _add(findings, "error", rel, "Skill 'description' must be 1..1024 chars.")
    return count


def _validate_agents(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    agents_dir = plugin_dir / "agents"
    if not agents_dir.is_dir():
        return 0
    count = 0
    for agent_md in sorted(agents_dir.glob("*.md")):
        count += 1
        rel = f"agents/{agent_md.name}"
        fm = _parse_frontmatter(agent_md.read_text(encoding="utf-8"))
        if fm is None:
            _add(findings, "error", rel, "Subagent markdown missing YAML frontmatter.")
            continue
        if not isinstance(fm.get("name"), str) or not KEBAB_RE.match(str(fm.get("name"))):
            _add(findings, "error", rel, "Subagent 'name' must be lowercase kebab-case.")
        if not isinstance(fm.get("description"), str) or not str(fm.get("description")).strip():
            _add(findings, "error", rel, "Subagent 'description' is required.")
        for forbidden in FORBIDDEN_PLUGIN_SUBAGENT_FIELDS:
            if forbidden in fm:
                _add(
                    findings,
                    "warning",
                    rel,
                    f"Plugin subagent frontmatter '{forbidden}' is ignored by Claude Code for security reasons.",
                )
    return count


def _validate_hooks(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    hooks_path = plugin_dir / "hooks" / "hooks.json"
    if not hooks_path.is_file():
        return 0
    rel = "hooks/hooks.json"
    try:
        data = json.loads(hooks_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add(findings, "error", rel, f"Invalid JSON in hooks.json: {exc}")
        return 0

    hooks_map = data.get("hooks") if isinstance(data, dict) else None
    if not isinstance(hooks_map, dict):
        _add(findings, "error", rel, "hooks/hooks.json must contain a top-level 'hooks' object.")
        return 0

    for event_name, groups in hooks_map.items():
        if event_name not in ALLOWED_HOOK_EVENTS:
            _add(findings, "error", rel, f"Unsupported Claude Code hook event '{event_name}'.")
            continue
        if not isinstance(groups, list):
            _add(findings, "error", rel, f"Hook event '{event_name}' must be an array.")
            continue
        for idx, grp in enumerate(groups):
            handlers = grp.get("hooks") if isinstance(grp, dict) else None
            if not isinstance(handlers, list):
                _add(findings, "error", rel, f"{event_name}[{idx}] must contain a 'hooks' array.")
                continue
            for h_idx, h in enumerate(handlers):
                if not isinstance(h, dict):
                    _add(findings, "error", rel, f"{event_name}[{idx}].hooks[{h_idx}] must be an object.")
                    continue
                h_type = h.get("type")
                if h_type not in ALLOWED_HANDLER_TYPES:
                    _add(findings, "error", rel, f"Invalid hook handler type '{h_type}'.")
                if h_type == "command" and (not isinstance(h.get("command"), str) or not h["command"].strip()):
                    _add(findings, "error", rel, f"{event_name}[{idx}].hooks[{h_idx}] requires 'command'.")
    return len(hooks_map)


def _validate_mcp_and_lsp(plugin_dir: Path, findings: list[dict[str, str]]) -> tuple[int, int]:
    mcp_count = 0
    lsp_count = 0
    mcp_path = plugin_dir / ".mcp.json"
    if mcp_path.is_file():
        try:
            data = json.loads(mcp_path.read_text(encoding="utf-8"))
            servers = data.get("mcpServers") if isinstance(data, dict) else None
            if not isinstance(servers, dict):
                _add(findings, "error", ".mcp.json", "'.mcp.json' requires 'mcpServers' object.")
            else:
                mcp_count = len(servers)
        except (OSError, json.JSONDecodeError) as exc:
            _add(findings, "error", ".mcp.json", f"Invalid JSON: {exc}")

    lsp_path = plugin_dir / ".lsp.json"
    if lsp_path.is_file():
        try:
            data = json.loads(lsp_path.read_text(encoding="utf-8"))
            if not isinstance(data, dict):
                _add(findings, "error", ".lsp.json", "'.lsp.json' must be a JSON object.")
            else:
                lsp_count = len(data)
        except (OSError, json.JSONDecodeError) as exc:
            _add(findings, "error", ".lsp.json", f"Invalid JSON: {exc}")
    return mcp_count, lsp_count


CLI_VALIDATE_TIMEOUT_SECONDS = 60


def _run_claude_cli_validate(plugin_dir: Path) -> dict[str, Any] | None:
    claude_bin = shutil.which("claude")
    if not claude_bin:
        return None
    try:
        proc = subprocess.run(
            [claude_bin, "plugin", "validate", str(plugin_dir)],
            capture_output=True,
            text=True,
            check=False,
            timeout=CLI_VALIDATE_TIMEOUT_SECONDS,
        )
    except subprocess.TimeoutExpired:
        return {
            "exitCode": 124,
            "stdout": "",
            "stderr": f"claude plugin validate timed out after {CLI_VALIDATE_TIMEOUT_SECONDS}s.",
        }
    return {"exitCode": proc.returncode, "stdout": proc.stdout.strip(), "stderr": proc.stderr.strip()}


def validate_plugin(target_dir: str | Path, *, strict: bool = True, run_cli: bool = True) -> dict[str, Any]:
    plugin_dir = Path(target_dir).expanduser().resolve()
    findings: list[dict[str, str]] = []
    if not plugin_dir.is_dir():
        _add(findings, "error", ".", f"Directory does not exist: {plugin_dir}")
        return {"ok": False, "platform": "claude-code", "targetDir": str(plugin_dir), "findings": findings}

    manifest = _validate_manifest_and_layout(plugin_dir, findings)
    skills_count = _validate_skills(plugin_dir, findings)
    agents_count = _validate_agents(plugin_dir, findings)
    hooks_count = _validate_hooks(plugin_dir, findings)
    mcp_count, lsp_count = _validate_mcp_and_lsp(plugin_dir, findings)

    cli_report = _run_claude_cli_validate(plugin_dir) if run_cli else None
    cli_ok = True if cli_report is None else cli_report["exitCode"] == 0

    has_errors = any(f["severity"] == "error" for f in findings)
    has_warnings = any(f["severity"] == "warning" for f in findings)
    ok = (not has_errors) and (not (strict and has_warnings)) and cli_ok

    return {
        "ok": ok,
        "platform": "claude-code",
        "targetDir": str(plugin_dir),
        "name": manifest.get("name", plugin_dir.name),
        "components": {
            "skills": skills_count,
            "agents": agents_count,
            "hooks": hooks_count,
            "mcpServers": mcp_count,
            "lspServers": lsp_count,
        },
        "findings": findings,
        "claudeCli": cli_report,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate a Claude Code plugin directory.")
    parser.add_argument("target", help="Path to Claude Code plugin root")
    parser.add_argument("--strict", action="store_true", help="Fail on warnings as well as errors")
    parser.add_argument("--no-cli", action="store_true", help="Skip invoking `claude plugin validate`")
    parser.add_argument("--json", action="store_true", help="Output JSON report")
    args = parser.parse_args()

    report = validate_plugin(args.target, strict=args.strict, run_cli=not args.no_cli)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        status = "PASS" if report["ok"] else "FAIL"
        print(f"[{status}] Claude Code plugin '{report.get('name', '?')}' ({len(report['findings'])} findings)")
        for f in report["findings"]:
            print(f"  - {f['severity'].upper()} {f['file']}: {f['message']}")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
