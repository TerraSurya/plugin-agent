#!/usr/bin/env python3
"""Scaffold a custom Google Antigravity plugin into platforms/antigravity/<name>/ (or an explicit target directory)."""

from __future__ import annotations

import argparse
import html
import json
import re
import shutil
import sys
from pathlib import Path
from typing import Any

PLUGIN_ROOT = Path(__file__).resolve().parent.parent  # .../antigravity/.agents/plugins/agy-builder
PLATFORM_WORKSPACE = PLUGIN_ROOT.parent.parent.parent  # .../plugin-agent/platforms/antigravity
PLATFORMS_DIR = PLATFORM_WORKSPACE.parent
REPO_ROOT = PLATFORMS_DIR.parent if PLATFORMS_DIR.name == "platforms" else PLATFORMS_DIR
TEMPLATES_DIR = PLUGIN_ROOT / "templates"
KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")

SIBLING_PLATFORMS = ("codex", "opencode", "claude-code", "archive")
PROTECTED_DIRS = (
    PLATFORM_WORKSPACE / ".agents",
    PLATFORM_WORKSPACE / "tests",
    REPO_ROOT / ".agents",
    REPO_ROOT / ".git",
    REPO_ROOT / ".codex",
    *(base / p for base in {REPO_ROOT, PLATFORMS_DIR} for p in SIBLING_PLATFORMS),
)

TEMPLATE_DESCRIPTIONS: dict[str, str] = {
    "minimal-skill": "Lightweight Antigravity plugin with plugin.json, README.md, and one SKILL.md.",
    "full-bundle": "Complete bundle with skills, subagent, rules/AGENTS.md, root hooks.json, and Stdio MCP server.",
    "mcp-app-plugin": "Interactive MCP App (SEP-1865 ui://) plugin with single-file HTML view and aux_pane entrypoint.",
    "ui-sidecar-plugin": "Managed Aux Pane UI sidecar plugin (sidecars/<id>/sidecar.json) with toolbar view.",
}


def list_templates() -> list[dict[str, str]]:
    """Return available Antigravity plugin templates."""
    items: list[dict[str, str]] = []
    if not TEMPLATES_DIR.is_dir():
        return items
    for entry in sorted(TEMPLATES_DIR.iterdir()):
        if entry.is_dir():
            items.append(
                {
                    "name": entry.name,
                    "description": TEMPLATE_DESCRIPTIONS.get(entry.name, "Antigravity plugin template."),
                }
            )
    return items


def to_display_name(plugin_name: str) -> str:
    """Convert kebab-case plugin name to a compliant human-readable displayName."""
    words = [part.capitalize() for part in plugin_name.split("-") if part]
    title = " ".join(words) or "Custom Extension"
    for forbidden in ("Antigravity ", "Gemini ", "Claude ", "Cursor "):
        if title.startswith(forbidden):
            title = title[len(forbidden) :]
    for suffix in (" Plugin", " MCP"):
        if title.endswith(suffix) and len(title) > len(suffix):
            title = title[: -len(suffix)]
    return title


def _render_text(text: str, plugin_name: str, display_name: str) -> str:
    return text.replace("{{PLUGIN_NAME}}", plugin_name).replace("{{DISPLAY_NAME}}", display_name)


def _is_within(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def _validate_target_path(dest: Path) -> None:
    resolved = dest.resolve()
    if _is_within(resolved, PLUGIN_ROOT) or resolved in PLUGIN_ROOT.parents:
        raise ValueError(f"Refusing to scaffold over builder installation '{PLUGIN_ROOT}'.")
    if resolved in (PLATFORM_WORKSPACE, PLATFORMS_DIR, REPO_ROOT) or resolved in REPO_ROOT.parents:
        raise ValueError(f"Refusing to overwrite workspace root '{resolved}'. Target a plugin subfolder such as '{PLATFORM_WORKSPACE}/<name>'.")
    for protected in PROTECTED_DIRS:
        if _is_within(resolved, protected):
            raise ValueError(
                f"Refusing to scaffold inside protected Builder or sibling platform path '{protected}'. "
                f"Write Antigravity plugins to '{PLATFORM_WORKSPACE}/<plugin-name>' instead."
            )


def scaffold_plugin(
    template: str,
    name: str,
    target_dir: str | Path | None = None,
    *,
    display_name: str | None = None,
    force: bool = False,
) -> dict[str, Any]:
    """Copy and render an Antigravity template into target_dir (defaults to platforms/antigravity/<name>)."""
    if not KEBAB_RE.match(name):
        raise ValueError(f"Invalid plugin name '{name}': must match lowercase kebab-case ^[a-z0-9]+(-[a-z0-9]+)*$.")

    available_templates = [item["name"] for item in list_templates()]
    if template not in available_templates:
        available = ", ".join(available_templates)
        raise ValueError(f"Unknown template '{template}'. Available templates: {available}")
    template_dir = (TEMPLATES_DIR / template).resolve()
    if not template_dir.is_relative_to(TEMPLATES_DIR.resolve()) or not template_dir.is_dir():
        raise ValueError(f"Invalid template path for '{template}'.")

    raw_target = Path(target_dir).expanduser() if target_dir else (PLATFORM_WORKSPACE / name)
    if raw_target.is_symlink():
        raise ValueError(f"Refusing to scaffold into a symbolic link: '{raw_target}'.")
    dest = raw_target.resolve()
    _validate_target_path(dest)

    if dest.exists() and not dest.is_dir():
        raise ValueError(f"Target path '{dest}' is not a directory.")
    if dest.exists() and any(dest.iterdir()) and not force:
        raise ValueError(f"Target directory '{dest}' already exists and is not empty. Pass force=True to overwrite.")

    resolved_display = display_name.strip() if display_name and display_name.strip() else to_display_name(name)
    created_files: list[str] = []

    rendered_paths: list[tuple[Path, Path]] = []
    for src_path in sorted(template_dir.rglob("*")):
        if src_path.is_symlink():
            raise ValueError(f"Refusing to copy symlinked template entry: '{src_path}'.")
        rel_str = _render_text(src_path.relative_to(template_dir).as_posix(), name, resolved_display)
        out_path = dest / rel_str
        cur = dest
        for part in Path(rel_str).parts:
            cur = cur / part
            if cur.is_symlink():
                raise ValueError(f"Refusing to scaffold through a symbolic link: '{cur}'.")
        if out_path.is_symlink() or not out_path.resolve().is_relative_to(dest):
            raise ValueError(f"Refusing to scaffold through a symbolic link: '{out_path}'.")
        if out_path.exists() and out_path.is_dir() != src_path.is_dir():
            raise ValueError(f"Target path '{out_path}' conflicts with a template entry.")
        rendered_paths.append((src_path, out_path))

    dest.mkdir(parents=True, exist_ok=True)
    for src_path, out_path in rendered_paths:
        if src_path.is_dir():
            out_path.mkdir(parents=True, exist_ok=True)
            continue
        out_path.parent.mkdir(parents=True, exist_ok=True)
        if out_path.is_symlink():
            raise ValueError(f"Refusing to overwrite symbolic link: '{out_path}'.")
        try:
            display = resolved_display
            if src_path.suffix in {".json", ".py"}:
                display = json.dumps(display, ensure_ascii=False)[1:-1]
            elif src_path.suffix == ".html":
                display = html.escape(display)
            rendered = _render_text(src_path.read_text(encoding="utf-8"), name, display)
            out_path.write_text(rendered, encoding="utf-8")
            shutil.copymode(src_path, out_path)
            if out_path.suffix in {".py", ".sh"}:
                out_path.chmod(out_path.stat().st_mode | 0o111)
        except UnicodeDecodeError:
            shutil.copy2(src_path, out_path)
        created_files.append(out_path.relative_to(dest).as_posix())

    return {
        "ok": True,
        "platform": "antigravity",
        "template": template,
        "name": name,
        "displayName": resolved_display,
        "targetDir": str(dest),
        "createdFiles": created_files,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Scaffold a Google Antigravity plugin (defaults into platforms/antigravity/<name>).")
    parser.add_argument("--list-templates", action="store_true", help="List available templates as JSON")
    parser.add_argument("--template", help="Template name")
    parser.add_argument("--name", help="Plugin name (lowercase kebab-case)")
    parser.add_argument("--target-dir", help="Optional destination directory (defaults to plugin-agent/platforms/antigravity/<name>)")
    parser.add_argument("--display-name", help="Optional human-readable displayName")
    parser.add_argument("--force", action="store_true", help="Allow writing into a non-empty target directory")
    parser.add_argument("--json", action="store_true", help="Print JSON output")
    args = parser.parse_args()

    if args.list_templates:
        print(json.dumps({"templates": list_templates()}, indent=2))
        return 0

    if not (args.template and args.name):
        parser.error("--template and --name are required unless --list-templates is set.")

    try:
        result = scaffold_plugin(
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
        print(json.dumps(result, indent=2))
    else:
        print(f"Scaffolded Antigravity plugin '{result['name']}' at {result['targetDir']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
