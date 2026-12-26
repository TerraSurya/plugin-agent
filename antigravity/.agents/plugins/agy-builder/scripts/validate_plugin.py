#!/usr/bin/env python3
"""Strict validator for Google Antigravity plugins (schemas + component contracts + agy CLI)."""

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
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+([+-].+)?$")
ENV_VAR_RE = re.compile(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}")

ALLOWED_MANIFEST_KEYS = {
    "$schema",
    "name",
    "displayName",
    "version",
    "description",
    "logo",
    "suggestedPrompts",
    "author",
    "homepage",
    "repository",
    "disabled",
}
FORBIDDEN_DISPLAY_PREFIXES = ("antigravity", "gemini", "claude", "cursor")
ALLOWED_LOGO_EXTS = {".png", ".svg", ".jpg", ".jpeg", ".webp"}
ALLOWED_AGENT_TOOLS = {"read_file", "edit_file", "write_file", "run_command", "manage_task", "search_web"}
RESERVED_AGENT_NAMES = {"self", "browser", "research", "deepagent", "review-agent"}
HOOK_FLAT_EVENTS = {"SessionStart", "PreInvocation", "PostInvocation", "Stop"}
HOOK_GROUPED_EVENTS = {"PreToolUse", "PostToolUse"}
ALLOWED_MCP_KEYS = {"command", "args", "env", "cwd", "url", "serverUrl", "headers", "disabled", "variables"}
BUILTIN_MCP_VARS = {"PLUGIN_ROOT", "PLUGIN_DATA"}
RULE_MAX_BYTES = 24_000


def strip_jsonc(raw: str) -> str:
    """Strip // comments, /* */ comments, and trailing commas from JSONC text."""
    out: list[str] = []
    i = 0
    n = len(raw)
    in_str = False
    escaped = False
    while i < n:
        ch = raw[i]
        if in_str:
            out.append(ch)
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            out.append(ch)
            i += 1
            continue
        if ch == "/" and i + 1 < n and raw[i + 1] == "/":
            i += 2
            while i < n and raw[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and raw[i + 1] == "*":
            i += 2
            while i + 1 < n and not (raw[i] == "*" and raw[i + 1] == "/"):
                i += 1
            i += 2
            continue
        out.append(ch)
        i += 1
    no_comments = "".join(out)
    # Remove trailing commas outside strings safely via simple token pass
    cleaned: list[str] = []
    in_str = False
    escaped = False
    idx = 0
    length = len(no_comments)
    while idx < length:
        ch = no_comments[idx]
        if in_str:
            cleaned.append(ch)
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
            idx += 1
            continue
        if ch == '"':
            in_str = True
            cleaned.append(ch)
            idx += 1
            continue
        if ch == ",":
            j = idx + 1
            while j < length and no_comments[j] in " \t\r\n":
                j += 1
            if j < length and no_comments[j] in "}]":
                idx += 1
                continue
        cleaned.append(ch)
        idx += 1
    return "".join(cleaned)


def parse_frontmatter(text: str) -> tuple[dict[str, Any] | None, str]:
    """Parse simple YAML frontmatter (scalars, folded/literal blocks, lists) without external deps."""
    if not text.startswith("---\n") and not text.startswith("---\r\n"):
        return None, text
    lines = text.splitlines()
    end_idx = None
    for idx in range(1, len(lines)):
        if lines[idx].strip() == "---":
            end_idx = idx
            break
    if end_idx is None:
        return None, text

    data: dict[str, Any] = {}
    fm_lines = lines[1:end_idx]
    i = 0
    while i < len(fm_lines):
        line = fm_lines[i]
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            i += 1
            continue
        if ":" not in line or line.startswith((" ", "\t", "-")):
            i += 1
            continue
        key, raw_val = line.split(":", 1)
        key = key.strip()
        val = raw_val.strip()

        if val in (">", ">-", "|", "|-"):
            block: list[str] = []
            i += 1
            while i < len(fm_lines) and (fm_lines[i].startswith((" ", "\t")) or fm_lines[i].strip() == ""):
                block.append(fm_lines[i].strip())
                i += 1
            data[key] = " ".join(part for part in block if part) if val.startswith(">") else "\n".join(block)
            continue
        if val == "":
            items: list[str] = []
            i += 1
            while i < len(fm_lines) and fm_lines[i].lstrip().startswith("- "):
                items.append(fm_lines[i].lstrip()[2:].strip().strip("'\""))
                i += 1
            data[key] = items if items else ""
            continue
        if val.startswith("[") and val.endswith("]"):
            inner = val[1:-1].strip()
            data[key] = [x.strip().strip("'\"") for x in inner.split(",") if x.strip()] if inner else []
        elif val in ("true", "True"):
            data[key] = True
        elif val in ("false", "False"):
            data[key] = False
        else:
            data[key] = val.strip("'\"")
        i += 1

    body = "\n".join(lines[end_idx + 1 :])
    return data, body


def _add_finding(findings: list[dict[str, str]], severity: str, file_rel: str, message: str) -> None:
    findings.append({"severity": severity, "file": file_rel, "message": message})


def _validate_manifest(plugin_dir: Path, findings: list[dict[str, str]]) -> dict[str, Any]:
    manifest_path = plugin_dir / "plugin.json"
    rel_name = "plugin.json"
    if not manifest_path.is_file():
        alt = plugin_dir / ".antigravity-plugin" / "plugin.json"
        if alt.is_file():
            manifest_path = alt
            rel_name = ".antigravity-plugin/plugin.json"
        else:
            _add_finding(findings, "error", "plugin.json", "Missing required plugin.json manifest at plugin root.")
            return {}

    try:
        manifest = json.loads(strip_jsonc(manifest_path.read_text(encoding="utf-8")))
    except (OSError, json.JSONDecodeError) as exc:
        _add_finding(findings, "error", rel_name, f"Invalid JSON/JSONC in manifest: {exc}")
        return {}

    if not isinstance(manifest, dict):
        _add_finding(findings, "error", rel_name, "Manifest root must be a JSON object.")
        return {}

    for key in manifest:
        if key not in ALLOWED_MANIFEST_KEYS:
            _add_finding(
                findings,
                "warning",
                rel_name,
                f"Unknown top-level field '{key}' will be silently ignored (additionalProperties: false).",
            )

    name = manifest.get("name")
    if name is not None:
        if not isinstance(name, str) or not KEBAB_RE.match(name):
            _add_finding(findings, "error", rel_name, "Field 'name' must be lowercase kebab-case.")
    else:
        _add_finding(findings, "warning", rel_name, "Missing 'name' field; defaults to directory name.")

    display_name = manifest.get("displayName")
    if display_name is not None:
        if not isinstance(display_name, str) or not display_name.strip():
            _add_finding(findings, "error", rel_name, "'displayName' must be a non-empty string.")
        else:
            lower_dn = display_name.strip().lower()
            for prefix in FORBIDDEN_DISPLAY_PREFIXES:
                if lower_dn.startswith(prefix):
                    _add_finding(
                        findings,
                        "warning",
                        rel_name,
                        f"'displayName' should not start with '{prefix}' for Marketplace strict compliance.",
                    )

    desc = manifest.get("description")
    if not isinstance(desc, str) or not desc.strip():
        _add_finding(findings, "warning", rel_name, "Missing or empty 'description' field.")

    version = manifest.get("version")
    if version is not None and (not isinstance(version, str) or not SEMVER_RE.match(version)):
        _add_finding(findings, "warning", rel_name, "'version' should follow semantic versioning (e.g. 1.0.0).")

    logo = manifest.get("logo")
    if logo is not None:
        if not isinstance(logo, str) or logo.startswith("/") or logo.startswith(("http://", "https://")):
            _add_finding(findings, "warning", rel_name, "'logo' must be a relative path inside the plugin directory.")
        else:
            logo_path = (plugin_dir / logo).resolve()
            try:
                logo_path.relative_to(plugin_dir.resolve())
            except ValueError:
                _add_finding(findings, "error", rel_name, "'logo' escapes the plugin directory.")
            if Path(logo).suffix.lower() not in ALLOWED_LOGO_EXTS:
                _add_finding(findings, "warning", rel_name, f"'logo' extension must be one of {sorted(ALLOWED_LOGO_EXTS)}.")
            if not logo_path.is_file():
                _add_finding(findings, "warning", rel_name, f"Referenced logo '{logo}' does not exist.")

    prompts = manifest.get("suggestedPrompts")
    if prompts is not None:
        if not isinstance(prompts, list):
            _add_finding(findings, "error", rel_name, "'suggestedPrompts' must be an array of strings.")
        elif len(prompts) > 3:
            _add_finding(findings, "warning", rel_name, "'suggestedPrompts' has more than 3 entries; extras are ignored.")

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
            _add_finding(findings, "error", rel, "Skill directory is missing SKILL.md.")
            continue
        count += 1
        fm, _body = parse_frontmatter(skill_md.read_text(encoding="utf-8"))
        if fm is None:
            _add_finding(findings, "error", rel, "SKILL.md is missing required YAML frontmatter.")
            continue
        s_name = fm.get("name")
        if not isinstance(s_name, str) or not KEBAB_RE.match(s_name):
            _add_finding(findings, "error", rel, "Skill frontmatter 'name' must be lowercase kebab-case.")
        elif s_name != entry.name:
            _add_finding(findings, "error", rel, f"Skill frontmatter 'name' ('{s_name}') must match folder '{entry.name}'.")
        s_desc = fm.get("description")
        if not isinstance(s_desc, str) or not s_desc.strip():
            _add_finding(findings, "error", rel, "Skill frontmatter 'description' must be non-empty.")
    return count


def _validate_agents(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    agents_dir = plugin_dir / "agents"
    if not agents_dir.is_dir():
        return 0
    count = 0
    for agent_md in sorted(agents_dir.glob("*.md")):
        count += 1
        rel = f"agents/{agent_md.name}"
        fm, _body = parse_frontmatter(agent_md.read_text(encoding="utf-8"))
        if fm is None:
            _add_finding(findings, "error", rel, "Agent markdown is missing YAML frontmatter.")
            continue
        a_name = fm.get("name")
        if not isinstance(a_name, str) or not KEBAB_RE.match(a_name):
            _add_finding(findings, "error", rel, "Agent 'name' must be lowercase kebab-case.")
        elif a_name in RESERVED_AGENT_NAMES:
            _add_finding(findings, "warning", rel, f"Agent 'name' ('{a_name}') collides with built-in agent name.")
        if not isinstance(fm.get("description"), str) or not str(fm.get("description")).strip():
            _add_finding(findings, "error", rel, "Agent 'description' is required.")
        if fm.get("subagent") is not True or fm.get("mainAgent") is not False:
            _add_finding(findings, "warning", rel, "Subagent should explicitly declare 'subagent: true' and 'mainAgent: false'.")
        tools = fm.get("tools")
        if not isinstance(tools, list) or not tools:
            _add_finding(findings, "warning", rel, "Explicitly declare 'tools' list so subagent does not fall back to minimal defaults.")
        else:
            for tool in tools:
                if tool not in ALLOWED_AGENT_TOOLS:
                    _add_finding(findings, "warning", rel, f"Tool '{tool}' is not in standard Antigravity native toolset.")
    return count


def _validate_rules(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    rules_dir = plugin_dir / "rules"
    if not rules_dir.is_dir():
        return 0
    count = 0
    for rule_file in sorted(rules_dir.glob("*.md")):
        count += 1
        rel = f"rules/{rule_file.name}"
        size = rule_file.stat().st_size
        if size > RULE_MAX_BYTES:
            _add_finding(findings, "warning", rel, f"Rule file is {size} bytes (> {RULE_MAX_BYTES} byte cap; will be truncated).")
    return count


def _validate_hooks(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    if (plugin_dir / "hooks" / "hooks.json").is_file() and not (plugin_dir / "hooks.json").is_file():
        _add_finding(
            findings,
            "error",
            "hooks/hooks.json",
            "Native Antigravity plugins must place hooks.json at plugin root, not hooks/hooks.json.",
        )
        return 0

    hooks_path = plugin_dir / "hooks.json"
    if not hooks_path.is_file():
        return 0

    try:
        data = json.loads(hooks_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add_finding(findings, "error", "hooks.json", f"Invalid JSON in hooks.json: {exc}")
        return 0

    if not isinstance(data, dict):
        _add_finding(findings, "error", "hooks.json", "hooks.json root must be an object keyed by hook name.")
        return 0

    for hook_name, spec in data.items():
        if not isinstance(spec, dict):
            _add_finding(findings, "error", "hooks.json", f"Hook '{hook_name}' must map to an object.")
            continue
        for key, val in spec.items():
            if key == "enabled":
                if not isinstance(val, bool):
                    _add_finding(findings, "error", "hooks.json", f"'{hook_name}.enabled' must be boolean.")
                continue
            if key in HOOK_FLAT_EVENTS:
                if not isinstance(val, list):
                    _add_finding(findings, "error", "hooks.json", f"'{hook_name}.{key}' must be a flat array of handlers.")
                    continue
                _validate_handler_list(val, f"{hook_name}.{key}", findings)
            elif key in HOOK_GROUPED_EVENTS:
                if not isinstance(val, list):
                    _add_finding(findings, "error", "hooks.json", f"'{hook_name}.{key}' must be an array of {{matcher, hooks}} groups.")
                    continue
                for idx, grp in enumerate(val):
                    if not isinstance(grp, dict) or "matcher" not in grp or "hooks" not in grp:
                        _add_finding(findings, "error", "hooks.json", f"'{hook_name}.{key}[{idx}]' requires 'matcher' and 'hooks'.")
                        continue
                    if not isinstance(grp["hooks"], list):
                        _add_finding(findings, "error", "hooks.json", f"'{hook_name}.{key}[{idx}].hooks' must be an array.")
                        continue
                    _validate_handler_list(grp["hooks"], f"{hook_name}.{key}[{idx}].hooks", findings)
            else:
                _add_finding(findings, "error", "hooks.json", f"Unsupported hook event '{key}' in '{hook_name}'.")
    return len(data)


def _validate_handler_list(handlers: list[Any], path_label: str, findings: list[dict[str, str]]) -> None:
    for idx, handler in enumerate(handlers):
        if not isinstance(handler, dict):
            _add_finding(findings, "error", "hooks.json", f"{path_label}[{idx}] must be an object.")
            continue
        h_type = handler.get("type", "command")
        if h_type != "command":
            _add_finding(findings, "error", "hooks.json", f"{path_label}[{idx}].type '{h_type}' is unsupported (only 'command').")
        cmd = handler.get("command")
        if not isinstance(cmd, str) or not cmd.strip():
            _add_finding(findings, "error", "hooks.json", f"{path_label}[{idx}].command must be a non-empty string.")


def _validate_mcp(plugin_dir: Path, plugin_name: str, findings: list[dict[str, str]]) -> int:
    mcp_path = plugin_dir / "mcp_config.json"
    if not mcp_path.is_file():
        return 0
    try:
        data = json.loads(mcp_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add_finding(findings, "error", "mcp_config.json", f"Invalid JSON: {exc}")
        return 0
    servers = data.get("mcpServers") if isinstance(data, dict) else None
    if not isinstance(servers, dict):
        _add_finding(findings, "error", "mcp_config.json", "Top-level 'mcpServers' object is required.")
        return 0

    for srv_name, cfg in servers.items():
        if not isinstance(cfg, dict):
            _add_finding(findings, "error", "mcp_config.json", f"Server '{srv_name}' must be an object.")
            continue
        for k in cfg:
            if k not in ALLOWED_MCP_KEYS:
                _add_finding(findings, "warning", "mcp_config.json", f"Server '{srv_name}' has unsupported key '{k}'.")
        has_cmd = isinstance(cfg.get("command"), str)
        url = cfg.get("url") or cfg.get("serverUrl")
        if not has_cmd and not url:
            _add_finding(findings, "error", "mcp_config.json", f"Server '{srv_name}' needs 'command' (stdio) or 'url' (Streamable HTTP).")
        if isinstance(url, str) and url.rstrip("/").endswith("/sse"):
            _add_finding(findings, "warning", "mcp_config.json", f"Server '{srv_name}' points to '/sse'; legacy HTTP+SSE is unsupported in Antigravity.")
        if len(f"mcp_{plugin_name}_{srv_name}_") >= 35:
            _add_finding(findings, "warning", "mcp_config.json", f"Server prefix 'mcp_{plugin_name}_{srv_name}_' leaves <= 29 chars under 64-char tool limit.")

        declared_vars = {v.get("name") for v in cfg.get("variables", []) if isinstance(v, dict) and v.get("name")}
        raw_blob = json.dumps({k: v for k, v in cfg.items() if k != "cwd"})
        for var_match in ENV_VAR_RE.findall(raw_blob):
            if var_match not in BUILTIN_MCP_VARS and var_match not in declared_vars:
                _add_finding(
                    findings,
                    "warning",
                    "mcp_config.json",
                    f"Placeholder '${{{var_match}}}' in server '{srv_name}' is not declared in 'variables' (will pass literally).",
                )
    return len(servers)


def _validate_sidecars(plugin_dir: Path, findings: list[dict[str, str]]) -> int:
    sidecars_dir = plugin_dir / "sidecars"
    if not sidecars_dir.is_dir():
        return 0
    count = 0
    for entry in sorted(sidecars_dir.iterdir()):
        if not entry.is_dir():
            continue
        sc_path = entry / "sidecar.json"
        rel = f"sidecars/{entry.name}/sidecar.json"
        if not sc_path.is_file():
            _add_finding(findings, "error", rel, "Sidecar folder missing sidecar.json.")
            continue
        count += 1
        try:
            sc = json.loads(sc_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            _add_finding(findings, "error", rel, f"Invalid JSON: {exc}")
            continue
        if not isinstance(sc, dict) or not isinstance(sc.get("command"), str) or not sc["command"].strip():
            _add_finding(findings, "error", rel, "'command' string is required.")
        rp = sc.get("restart_policy") if isinstance(sc, dict) else None
        if rp is not None and rp not in {"always", "on-failure", "never"}:
            _add_finding(findings, "warning", rel, f"Unverified restart_policy '{rp}'.")
    return count


CLI_VALIDATE_TIMEOUT_SECONDS = 60


def run_agy_cli_validate(plugin_dir: Path, strict: bool) -> dict[str, Any] | None:
    """Invoke official `agy plugin validate` CLI if available on PATH."""
    agy_bin = shutil.which("agy")
    if not agy_bin:
        return None
    cmd = [agy_bin, "plugin", "validate", str(plugin_dir), "--json"]
    if strict:
        cmd.append("--strict")
    try:
        proc = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            check=False,
            timeout=CLI_VALIDATE_TIMEOUT_SECONDS,
        )
    except subprocess.TimeoutExpired:
        return {
            "exitCode": 124,
            "result": None,
            "stderr": f"agy plugin validate timed out after {CLI_VALIDATE_TIMEOUT_SECONDS}s.",
        }
    parsed: dict[str, Any] | None = None
    try:
        parsed = json.loads(proc.stdout) if proc.stdout.strip() else None
    except json.JSONDecodeError:
        parsed = None
    return {
        "exitCode": proc.returncode,
        "result": parsed,
        "stderr": proc.stderr.strip(),
    }


def validate_plugin(target_dir: str | Path, *, strict: bool = True, run_cli: bool = True) -> dict[str, Any]:
    """Validate an Antigravity plugin directory and optionally invoke `agy plugin validate`."""
    plugin_dir = Path(target_dir).expanduser().resolve()
    findings: list[dict[str, str]] = []
    if not plugin_dir.is_dir():
        _add_finding(findings, "error", ".", f"Plugin directory does not exist: {plugin_dir}")
        return {"ok": False, "platform": "antigravity", "targetDir": str(plugin_dir), "findings": findings}

    manifest = _validate_manifest(plugin_dir, findings)
    plugin_name = str(manifest.get("name") or plugin_dir.name)
    components = {
        "skills": _validate_skills(plugin_dir, findings),
        "agents": _validate_agents(plugin_dir, findings),
        "rules": _validate_rules(plugin_dir, findings),
        "hooks": _validate_hooks(plugin_dir, findings),
        "mcpServers": _validate_mcp(plugin_dir, plugin_name, findings),
        "sidecars": _validate_sidecars(plugin_dir, findings),
    }

    cli_report = run_agy_cli_validate(plugin_dir, strict=strict) if run_cli else None
    if cli_report and cli_report.get("result") and isinstance(cli_report["result"].get("findings"), list):
        for item in cli_report["result"]["findings"]:
            if isinstance(item, dict):
                _add_finding(
                    findings,
                    str(item.get("severity", "warning")).lower(),
                    str(item.get("file", ".")),
                    f"[agy cli] {item.get('message', '')}",
                )

    has_errors = any(f["severity"] == "error" for f in findings)
    has_warnings = any(f["severity"] == "warning" for f in findings)
    cli_ok = True if cli_report is None else cli_report["exitCode"] == 0
    ok = (not has_errors) and (not (strict and has_warnings)) and cli_ok

    return {
        "ok": ok,
        "platform": "antigravity",
        "targetDir": str(plugin_dir),
        "name": plugin_name,
        "components": components,
        "findings": findings,
        "agyCli": cli_report,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate a Google Antigravity plugin directory.")
    parser.add_argument("target", help="Path to the Antigravity plugin directory")
    parser.add_argument("--strict", action="store_true", help="Fail on warnings as well as errors")
    parser.add_argument("--no-cli", action="store_true", help="Skip invoking `agy plugin validate`")
    parser.add_argument("--json", action="store_true", help="Output JSON report")
    args = parser.parse_args()

    report = validate_plugin(args.target, strict=args.strict, run_cli=not args.no_cli)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        status = "PASS" if report["ok"] else "FAIL"
        print(f"[{status}] Antigravity plugin '{report.get('name', '?')}' ({len(report['findings'])} findings)")
        for f in report["findings"]:
            print(f"  - {f['severity'].upper()} {f['file']}: {f['message']}")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
