#!/usr/bin/env python3
"""Scaffold an OpenCode v2 plugin or .opencode project bundle into platforms/opencode/<name>/ (or an explicit target directory)."""

from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
from pathlib import Path
from typing import Any

BUILDER_DIR = Path(__file__).resolve().parent.parent  # .../opencode/.opencode/builder
PLATFORM_WORKSPACE = BUILDER_DIR.parent.parent  # .../plugin-agent/platforms/opencode
PLATFORMS_DIR = PLATFORM_WORKSPACE.parent
REPO_ROOT = PLATFORMS_DIR.parent if PLATFORMS_DIR.name == "platforms" else PLATFORMS_DIR
TEMPLATES_DIR = BUILDER_DIR / "knowledge" / "templates"
KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")

SIBLING_PLATFORMS = ("antigravity", "codex", "claude-code", "archive")
PROTECTED_DIRS = (
    PLATFORM_WORKSPACE / ".opencode",
    PLATFORM_WORKSPACE / "tests",
    REPO_ROOT / ".agents",
    REPO_ROOT / ".git",
    REPO_ROOT / ".codex",
    *(base / p for base in {REPO_ROOT, PLATFORMS_DIR} for p in SIBLING_PLATFORMS),
)

TEMPLATE_DESCRIPTIONS: dict[str, str] = {
    "server-plugin-ts": "OpenCode v2 npm/module plugin (@opencode/plugin Plugin.define + ctx.tool.transform).",
    "fullstack-tui-rpc-plugin": "Multi-part OpenCode v2 package (server ., ./tui, and ./rpc Rpc.define).",
    "local-opencode-bundle": "Project-local .opencode/ bundle with Plugin.define, skill, command, agent, and opencode.json.",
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
                    "description": TEMPLATE_DESCRIPTIONS.get(entry.name, "OpenCode v2 plugin template."),
                }
            )
    return items


def _render(text: str, name: str, tool_prefix: str) -> str:
    return text.replace("{{PLUGIN_NAME}}", name).replace("{{TOOL_PREFIX}}", tool_prefix)


def _is_within(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def _validate_target_path(dest: Path) -> None:
    resolved = dest.resolve()
    if _is_within(resolved, BUILDER_DIR) or resolved in BUILDER_DIR.parents:
        raise ValueError(f"Refusing to scaffold over builder installation '{BUILDER_DIR}'.")
    if resolved in (PLATFORM_WORKSPACE, PLATFORMS_DIR, REPO_ROOT) or resolved in REPO_ROOT.parents:
        raise ValueError(f"Refusing to overwrite workspace root '{resolved}'. Target '{PLATFORM_WORKSPACE}/<name>'.")
    for protected in PROTECTED_DIRS:
        if _is_within(resolved, protected):
            raise ValueError(
                f"Refusing to scaffold inside protected Builder or sibling platform path '{protected}'. "
                f"Write OpenCode plugins to '{PLATFORM_WORKSPACE}/<plugin-name>' instead."
            )


def scaffold_plugin(
    template: str,
    name: str,
    target_dir: str | Path | None = None,
    *,
    force: bool = False,
) -> dict[str, Any]:
    if not KEBAB_RE.match(name):
        raise ValueError(f"Invalid plugin name '{name}': must be lowercase kebab-case.")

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

    tool_prefix = name.replace("-", "_")
    created_files: list[str] = []
    rendered_paths: list[tuple[Path, Path]] = []
    for src in sorted(template_dir.rglob("*")):
        if src.is_symlink():
            raise ValueError(f"Refusing to copy symlinked template entry: '{src}'.")
        rel = _render(src.relative_to(template_dir).as_posix(), name, tool_prefix)
        out = dest / rel
        cur = dest
        for part in Path(rel).parts:
            cur = cur / part
            if cur.is_symlink():
                raise ValueError(f"Refusing to scaffold through a symbolic link: '{cur}'.")
        if out.is_symlink() or not out.resolve().is_relative_to(dest):
            raise ValueError(f"Refusing to scaffold through a symbolic link: '{out}'.")
        if out.exists() and out.is_dir() != src.is_dir():
            raise ValueError(f"Target path '{out}' conflicts with a template entry.")
        rendered_paths.append((src, out))

    dest.mkdir(parents=True, exist_ok=True)
    for src, out in rendered_paths:
        if src.is_dir():
            out.mkdir(parents=True, exist_ok=True)
            continue
        out.parent.mkdir(parents=True, exist_ok=True)
        if out.is_symlink():
            raise ValueError(f"Refusing to overwrite symbolic link: '{out}'.")
        out.write_text(_render(src.read_text(encoding="utf-8"), name, tool_prefix), encoding="utf-8")
        shutil.copymode(src, out)
        created_files.append(out.relative_to(dest).as_posix())

    return {
        "ok": True,
        "platform": "opencode",
        "template": template,
        "name": name,
        "targetDir": str(dest),
        "createdFiles": created_files,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Scaffold an OpenCode v2 plugin (defaults into platforms/opencode/<name>).")
    parser.add_argument("--list-templates", action="store_true", help="List available templates")
    parser.add_argument("--template", help="Template name")
    parser.add_argument("--name", help="Plugin name (lowercase kebab-case)")
    parser.add_argument("--target-dir", help="Optional target directory (defaults to plugin-agent/platforms/opencode/<name>)")
    parser.add_argument("--force", action="store_true", help="Overwrite non-empty target directory")
    parser.add_argument("--json", action="store_true", help="Output JSON")
    args = parser.parse_args()

    if args.list_templates:
        print(json.dumps({"templates": list_templates()}, indent=2))
        return 0

    if not (args.template and args.name):
        parser.error("--template and --name are required unless --list-templates is set.")

    try:
        res = scaffold_plugin(args.template, args.name, args.target_dir, force=args.force)
    except ValueError as exc:
        if args.json:
            print(json.dumps({"ok": False, "error": str(exc)}, indent=2))
        else:
            print(f"Error: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(res, indent=2))
    else:
        print(f"Scaffolded OpenCode plugin '{res['name']}' at {res['targetDir']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
