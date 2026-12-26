#!/usr/bin/env python3
"""Strict validator for OpenCode v2 plugins (npm packages & .opencode project bundles)."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")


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
    for line in lines[1:end_idx]:
        if not line.strip() or line.strip().startswith("#") or ":" not in line or line.startswith((" ", "\t", "-")):
            continue
        k, v = line.split(":", 1)
        data[k.strip()] = v.strip().strip("'\"")
    return data


def _check_plugin_source(path: Path, rel: str, expected_kind: str, findings: list[dict[str, str]]) -> None:
    content = path.read_text(encoding="utf-8")
    if "@opencode-ai/plugin" in content:
        _add(findings, "error", rel, "Uses deprecated v1 '@opencode-ai/plugin'; migrate to '@opencode/plugin'.")
    if expected_kind == "rpc":
        if "@opencode/plugin/rpc" not in content or "Rpc.define" not in content:
            _add(findings, "error", rel, "RPC entrypoint must import '@opencode/plugin/rpc' and call Rpc.define(...).")
    elif expected_kind == "tui":
        if "@opencode/plugin/tui" not in content or "Plugin.define" not in content:
            _add(findings, "error", rel, "TUI entrypoint must import '@opencode/plugin/tui' and export Plugin.define(...).")
    else:
        if "@opencode/plugin" not in content or "Plugin.define" not in content:
            _add(findings, "error", rel, "Server plugin must import '@opencode/plugin' and export Plugin.define(...).")


def _validate_package_plugin(root: Path, pkg_path: Path, findings: list[dict[str, str]]) -> None:
    rel = pkg_path.relative_to(root).as_posix()
    try:
        pkg = json.loads(pkg_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add(findings, "error", rel, f"Invalid JSON in package.json: {exc}")
        return

    if not isinstance(pkg, dict):
        _add(findings, "error", rel, "package.json must be an object.")
        return

    if pkg.get("type") != "module":
        _add(findings, "warning", rel, "OpenCode v2 plugins should declare '\"type\": \"module\"'.")

    deps = pkg.get("dependencies") if isinstance(pkg.get("dependencies"), dict) else {}
    if "@opencode-ai/plugin" in deps:
        _add(findings, "error", rel, "Deprecated v1 dependency '@opencode-ai/plugin'; use '@opencode/plugin'.")
    if "@opencode/plugin" not in deps:
        _add(findings, "error", rel, "Missing required '@opencode/plugin' dependency.")

    exports = pkg.get("exports")
    if isinstance(exports, dict):
        for subpath, target in exports.items():
            if not isinstance(target, str):
                _add(findings, "error", rel, f"Export '{subpath}' must map to a string path.")
                continue
            resolved = (pkg_path.parent / target).resolve()
            try:
                resolved.relative_to(pkg_path.parent.resolve())
            except ValueError:
                _add(findings, "error", rel, f"Export '{subpath}' escapes package directory.")
                continue
            if not resolved.is_file():
                _add(findings, "error", rel, f"Export '{subpath}' target '{target}' does not exist.")
                continue
            if subpath in {".", "./server"}:
                _check_plugin_source(resolved, resolved.relative_to(root).as_posix(), "server", findings)
            elif subpath == "./tui":
                _check_plugin_source(resolved, resolved.relative_to(root).as_posix(), "tui", findings)
            elif subpath == "./rpc":
                _check_plugin_source(resolved, resolved.relative_to(root).as_posix(), "rpc", findings)


def _validate_opencode_config(root: Path, cfg_path: Path, findings: list[dict[str, str]]) -> None:
    rel = cfg_path.relative_to(root).as_posix()
    try:
        cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add(findings, "error", rel, f"Invalid JSON in opencode.json: {exc}")
        return
    if not isinstance(cfg, dict):
        _add(findings, "error", rel, "opencode.json root must be an object.")
        return
    if cfg.get("$schema") != "https://opencode.ai/config.json":
        _add(findings, "warning", rel, "Recommended '\"$schema\": \"https://opencode.ai/config.json\"'.")
    if "plugin" in cfg and "plugins" not in cfg:
        _add(findings, "warning", rel, "Singular 'plugin' key is legacy v1; OpenCode v2 uses plural 'plugins'.")

    if "permission" in cfg:
        _add(findings, "warning", rel, "Legacy 'permission' map. Migrate to ordered v2 'permissions' rules.")
    rules = cfg.get("permissions", [])
    if not isinstance(rules, list):
        _add(findings, "error", rel, "permissions must be an array.")
        rules = []
    has_env_deny = False
    for rule in rules:
        if (not isinstance(rule, dict) or not isinstance(rule.get("action"), str)
                or not isinstance(rule.get("resource"), str) or rule.get("effect") not in ("deny", "allow", "ask")):
            _add(findings, "error", rel, "Each permissions rule requires action, resource and a valid effect.")
        elif rule["action"] in ("read", "*") and rule["resource"] in ("*.env*", "*"):
            has_env_deny = rule["effect"] == "deny"
    if not has_env_deny:
        _add(findings, "warning", rel, "permissions does not explicitly deny reading '*.env*'.")

    mcp = cfg.get("mcp", {})
    if not isinstance(mcp, dict) or not isinstance(mcp.get("servers", {}), dict):
        _add(findings, "error", rel, "mcp and mcp.servers must be objects.")
        return
    for key in mcp.keys() - {"servers", "timeout"}:
        _add(findings, "warning", rel, f"Unexpected mcp.{key}. Put servers under mcp.servers.<id>.")
    for name, server in mcp.get("servers", {}).items():
        label = f"mcp.servers.{name}"
        if not isinstance(server, dict):
            _add(findings, "error", rel, f"{label} must be an object.")
            continue
        if "enabled" in server or not isinstance(server.get("disabled", False), bool):
            _add(findings, "error", rel, f"{label} must use boolean disabled instead of enabled.")
        if server.get("type") == "local":
            command = server.get("command")
            if (not isinstance(command, list) or not command or not all(isinstance(v, str) for v in command)
                    or not command[0].strip()):
                _add(findings, "error", rel, f"{label} requires a command array with an executable.")
        elif server.get("type") == "remote":
            if not isinstance(server.get("url"), str) or not server["url"].strip():
                _add(findings, "error", rel, f"{label} requires a URL.")
        else:
            _add(findings, "error", rel, f"{label} requires type local or remote.")


def _validate_dot_opencode(root: Path, dot_dir: Path, findings: list[dict[str, str]]) -> dict[str, int]:
    counts = {"plugins": 0, "skills": 0, "commands": 0, "agents": 0}

    pkg_json = dot_dir / "package.json"
    if pkg_json.is_file():
        _validate_package_plugin(root, pkg_json, findings)

    plugins_dir = dot_dir / "plugins"
    if plugins_dir.is_dir():
        for entry in sorted(plugins_dir.iterdir()):
            if entry.is_dir():
                idx = next((entry / cand for cand in ("index.ts", "index.js", "index.tsx") if (entry / cand).is_file()), None)
                if not idx:
                    _add(findings, "error", entry.relative_to(root).as_posix(), "Local plugin folder missing index.ts/index.js.")
                    continue
                counts["plugins"] += 1
                _check_plugin_source(idx, idx.relative_to(root).as_posix(), "server", findings)
            elif entry.suffix in {".ts", ".js"}:
                counts["plugins"] += 1
                _check_plugin_source(entry, entry.relative_to(root).as_posix(), "server", findings)

    skills_dir = dot_dir / "skills"
    if skills_dir.is_dir():
        for entry in sorted(skills_dir.iterdir()):
            if not entry.is_dir():
                continue
            skill_md = entry / "SKILL.md"
            rel = skill_md.relative_to(root).as_posix()
            if not skill_md.is_file():
                _add(findings, "error", rel, "Missing SKILL.md.")
                continue
            counts["skills"] += 1
            fm = _parse_frontmatter(skill_md.read_text(encoding="utf-8"))
            if not fm or not KEBAB_RE.match(str(fm.get("name", ""))) or fm.get("name") != entry.name:
                _add(findings, "error", rel, f"Skill frontmatter 'name' must match directory '{entry.name}'.")
            if not fm or not str(fm.get("description", "")).strip():
                _add(findings, "error", rel, "Skill frontmatter 'description' is required.")

    commands_dir = dot_dir / "commands"
    if commands_dir.is_dir():
        for cmd_md in sorted(commands_dir.rglob("*.md")):
            counts["commands"] += 1
            fm = _parse_frontmatter(cmd_md.read_text(encoding="utf-8"))
            if not fm or not str(fm.get("description", "")).strip():
                _add(findings, "warning", cmd_md.relative_to(root).as_posix(), "Command should define 'description' in frontmatter.")

    agents_dir = dot_dir / "agents"
    if agents_dir.is_dir():
        for ag_md in sorted(agents_dir.glob("*.md")):
            counts["agents"] += 1
            fm = _parse_frontmatter(ag_md.read_text(encoding="utf-8"))
            if not fm or not str(fm.get("description", "")).strip():
                _add(findings, "error", ag_md.relative_to(root).as_posix(), "Agent markdown requires 'description' in frontmatter.")

    return counts


def validate_plugin(target_dir: str | Path, *, strict: bool = True) -> dict[str, Any]:
    root = Path(target_dir).expanduser().resolve()
    findings: list[dict[str, str]] = []
    if not root.is_dir():
        _add(findings, "error", ".", f"Directory does not exist: {root}")
        return {"ok": False, "platform": "opencode", "targetDir": str(root), "findings": findings}

    pkg_path = root / "package.json"
    cfg_path = root / "opencode.json"
    dot_dir = root / ".opencode"

    if not pkg_path.is_file() and not cfg_path.is_file() and not dot_dir.is_dir():
        _add(findings, "error", ".", "No package.json, opencode.json, or .opencode/ directory found.")

    if pkg_path.is_file():
        _validate_package_plugin(root, pkg_path, findings)
    for config in (cfg_path, dot_dir / "opencode.json"):
        if config.is_file():
            _validate_opencode_config(root, config, findings)
    dot_counts = _validate_dot_opencode(root, dot_dir, findings) if dot_dir.is_dir() else {}

    has_errors = any(f["severity"] == "error" for f in findings)
    has_warnings = any(f["severity"] == "warning" for f in findings)
    ok = (not has_errors) and (not (strict and has_warnings))
    return {
        "ok": ok,
        "platform": "opencode",
        "targetDir": str(root),
        "components": dot_counts,
        "findings": findings,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate an OpenCode v2 plugin package or .opencode bundle.")
    parser.add_argument("target", help="Path to plugin package or workspace bundle")
    parser.add_argument("--strict", action="store_true", help="Fail on warnings as well as errors")
    parser.add_argument("--json", action="store_true", help="Output JSON report")
    args = parser.parse_args()

    report = validate_plugin(args.target, strict=args.strict)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        status = "PASS" if report["ok"] else "FAIL"
        print(f"[{status}] OpenCode plugin ({len(report['findings'])} findings)")
        for f in report["findings"]:
            print(f"  - {f['severity'].upper()} {f['file']}: {f['message']}")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
