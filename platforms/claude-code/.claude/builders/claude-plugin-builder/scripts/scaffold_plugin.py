#!/usr/bin/env python3
"""Scaffold a custom Claude Code plugin into platforms/claude-code/<name>/ (or an explicit target directory)."""

from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
from pathlib import Path
from typing import Any

PLUGIN_ROOT = Path(__file__).resolve().parent.parent  # .../claude-code/.claude/builders/claude-plugin-builder
PLATFORM_WORKSPACE = PLUGIN_ROOT.parent.parent.parent  # .../plugin-agent/platforms/claude-code
PLATFORMS_DIR = PLATFORM_WORKSPACE.parent
REPO_ROOT = PLATFORMS_DIR.parent if PLATFORMS_DIR.name == "platforms" else PLATFORMS_DIR
TEMPLATES_DIR = PLUGIN_ROOT / "templates"
KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")

SIBLING_PLATFORMS = ("antigravity", "codex", "opencode", "archive")
PROTECTED_DIRS = (
    PLATFORM_WORKSPACE / ".claude",
    PLATFORM_WORKSPACE / ".claude-plugin",
    PLATFORM_WORKSPACE / "tests",
    REPO_ROOT / ".agents",
    REPO_ROOT / ".git",
    REPO_ROOT / ".codex",
    *(base / p for base in {REPO_ROOT, PLATFORMS_DIR} for p in SIBLING_PLATFORMS),
)

TEMPLATE_DESCRIPTIONS: dict[str, str] = {
    "standard-plugin": "Standard Claude Code plugin (.claude-plugin/plugin.json, README.md, skills/*/SKILL.md).",
    "hooks-and-subagent-plugin": "Claude Code bundle with hooks/hooks.json, worktree subagent, and skills.",
    "mcp-lsp-plugin": "Claude Code plugin with .mcp.json (CLAUDE_PLUGIN_ROOT/DATA), .lsp.json, and userConfig.",
}


def list_templates() -> list[dict[str, str]]:
    items: list[dict[str, str]] = []
    if not TEMPLATES_DIR.is_dir():
        return items
    for entry in sorted(TEMPLATES_DIR.iterdir()):
        if entry.is_dir():
            items.append(
                {
                    "name": entry.name,
                    "description": TEMPLATE_DESCRIPTIONS.get(entry.name, "Claude Code plugin template."),
                }
            )
    return items


def to_display_name(plugin_name: str) -> str:
    return " ".join(part.capitalize() for part in plugin_name.split("-") if part) or "Custom Plugin"


def _render_text(text: str, plugin_name: str, display_name: str, mcp_key: str) -> str:
    return (
        text.replace("{{PLUGIN_NAME}}", plugin_name)
        .replace("{{DISPLAY_NAME}}", display_name)
        .replace("{{MCP_KEY}}", mcp_key)
    )


def _is_within(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def _validate_target_path(dest: Path) -> None:
    resolved = dest.resolve()
    if resolved in (PLATFORM_WORKSPACE, PLATFORMS_DIR, REPO_ROOT):
        raise ValueError(f"Refusing to overwrite workspace root '{resolved}'. Target '{PLATFORM_WORKSPACE}/<name>'.")
    for protected in PROTECTED_DIRS:
        if _is_within(resolved, protected):
            raise ValueError(
                f"Refusing to scaffold inside protected Builder or sibling platform path '{protected}'. "
                f"Write Claude Code plugins to '{PLATFORM_WORKSPACE}/<plugin-name>' instead."
            )


def scaffold_plugin(
    template: str,
    name: str,
    target_dir: str | Path | None = None,
    *,
    display_name: str | None = None,
    force: bool = False,
) -> dict[str, Any]:
    if not KEBAB_RE.match(name) or len(name) > 64:
        raise ValueError(f"Invalid plugin name '{name}': must be lowercase kebab-case <= 64 chars.")

    template_dir = TEMPLATES_DIR / template
    if not template_dir.is_dir():
        available = ", ".join(item["name"] for item in list_templates())
        raise ValueError(f"Unknown template '{template}'. Available templates: {available}")

    raw_target = Path(target_dir).expanduser() if target_dir else (PLATFORM_WORKSPACE / name)
    dest = raw_target.resolve()
    _validate_target_path(dest)

    if dest.exists() and any(dest.iterdir()) and not force:
        raise ValueError(f"Target directory '{dest}' already exists and is not empty. Pass force=True to overwrite.")

    resolved_display = display_name.strip() if display_name and display_name.strip() else to_display_name(name)
    mcp_key = name.replace("-", "_")[:32]
    created_files: list[str] = []

    dest.mkdir(parents=True, exist_ok=True)
    for src in sorted(template_dir.rglob("*")):
        rel = _render_text(src.relative_to(template_dir).as_posix(), name, resolved_display, mcp_key)
        out = dest / rel
        if src.is_dir():
            out.mkdir(parents=True, exist_ok=True)
            continue
        out.parent.mkdir(parents=True, exist_ok=True)
        display = resolved_display
        if src.suffix in {".json", ".py"}:
            display = json.dumps(display, ensure_ascii=False)[1:-1]
        out.write_text(_render_text(src.read_text(encoding="utf-8"), name, display, mcp_key), encoding="utf-8")
        shutil.copymode(src, out)
        if out.suffix in {".py", ".sh"}:
            out.chmod(out.stat().st_mode | 0o111)
        created_files.append(rel)

    return {
        "ok": True,
        "platform": "claude-code",
        "template": template,
        "name": name,
        "displayName": resolved_display,
        "targetDir": str(dest),
        "createdFiles": created_files,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Scaffold a Claude Code plugin (defaults into platforms/claude-code/<name>).")
    parser.add_argument("--list-templates", action="store_true", help="List available templates")
    parser.add_argument("--template", help="Template name")
    parser.add_argument("--name", help="Plugin name (lowercase kebab-case)")
    parser.add_argument("--target-dir", help="Optional target directory (defaults to plugin-agent/platforms/claude-code/<name>)")
    parser.add_argument("--display-name", help="Optional display name")
    parser.add_argument("--force", action="store_true", help="Overwrite non-empty target directory")
    parser.add_argument("--json", action="store_true", help="Output JSON")
    args = parser.parse_args()

    if args.list_templates:
        print(json.dumps({"templates": list_templates()}, indent=2))
        return 0

    if not (args.template and args.name):
        parser.error("--template and --name are required unless --list-templates is set.")

    try:
        res = scaffold_plugin(
            args.template,
            args.name,
            args.target_dir,
            display_name=args.display_name,
            force=args.force,
        )
    except ValueError as exc:
        if args.json:
            print(json.dumps({"ok": False, "error": str(exc)}, indent=2))
        else:
            print(f"Error: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(res, indent=2))
    else:
        print(f"Scaffolded Claude Code plugin '{res['name']}' at {res['targetDir']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
