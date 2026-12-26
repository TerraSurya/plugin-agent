#!/usr/bin/env python3
"""Scaffold a custom ChatGPT / OpenAI Codex Agent Plugin into platforms/codex/<name>/ (or an explicit target directory)."""

from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
from pathlib import Path
from typing import Any

PLUGIN_ROOT = Path(__file__).resolve().parent.parent  # .../codex/.agents/plugins/codex-plugin-builder
PLATFORM_WORKSPACE = PLUGIN_ROOT.parent.parent.parent  # .../plugin-agent/platforms/codex
PLATFORMS_DIR = PLATFORM_WORKSPACE.parent
TEMPLATES_DIR = PLUGIN_ROOT / "templates"
KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")

SIBLING_PLATFORMS = ("antigravity", "opencode", "claude-code", "archive")
IN_SOURCE_CHECKOUT = (
    PLUGIN_ROOT.parent.parent.name == ".agents" and PLATFORM_WORKSPACE.name == "codex"
)

TEMPLATE_DESCRIPTIONS: dict[str, str] = {
    "portable-chatgpt-codex-plugin": "Portable Agent Plugin with skills and optional remote MCP configured after scaffold.",
    "local-codex-stdio-plugin": "Local Codex CLI/Desktop plugin with Stdio MCP server stub and skills.",
    "repo-marketplace-bundle": "Repository marketplace (.agents/plugins/marketplace.json) + starter plugin.",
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
                    "description": TEMPLATE_DESCRIPTIONS.get(entry.name, "Codex plugin template."),
                }
            )
    return items


def to_display_name(plugin_name: str) -> str:
    return " ".join(part.capitalize() for part in plugin_name.split("-") if part) or "Custom Plugin"


def to_short_description(display_name: str) -> str:
    candidate = f"{display_name} tools"
    if len(candidate) <= 30:
        return candidate
    if len(display_name) <= 30:
        return display_name
    return display_name[:27].rstrip() + "..."


def _render_text(text: str, plugin_name: str, display_name: str, short_desc: str, mcp_key: str) -> str:
    return (
        text.replace("{{PLUGIN_NAME}}", plugin_name)
        .replace("{{DISPLAY_NAME}}", display_name)
        .replace("{{SHORT_DESC}}", short_desc)
        .replace("{{MCP_KEY}}", mcp_key)
    )


def _is_within(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def _validate_target_path(dest: Path) -> None:
    platform_dirs = {PLATFORMS_DIR} if IN_SOURCE_CHECKOUT else set()
    marker = Path("codex/.agents/plugins/codex-plugin-builder/plugin.json")
    for parent in (dest, *dest.parents):
        if (parent / "platforms" / marker).is_file():
            platform_dirs.add(parent / "platforms")
            break
        if (parent / marker).is_file():
            platform_dirs.add(parent)
            break

    if _is_within(dest, PLUGIN_ROOT) or dest in PLUGIN_ROOT.parents:
        raise ValueError(f"Refusing to scaffold over builder installation '{PLUGIN_ROOT}'.")

    for platforms in platform_dirs:
        repo_root = platforms.parent if platforms.name == "platforms" else platforms
        workspace = platforms / "codex"
        if dest in (repo_root, platforms, workspace) or dest in repo_root.parents:
            raise ValueError(f"Refusing to overwrite workspace root '{dest}'. Target '{workspace}/<name>'.")
        protected_dirs = (
            repo_root / ".agents", repo_root / ".codex", repo_root / ".git",
            workspace / ".agents", workspace / ".codex", workspace / "tests",
            *(base / name for base in {repo_root, platforms} for name in SIBLING_PLATFORMS),
        )
        for protected in protected_dirs:
            if not _is_within(dest, protected):
                continue
            raise ValueError(
                f"Refusing to scaffold inside protected Builder or sibling platform path '{protected}'. "
                f"Write Codex plugins to '{workspace}/<plugin-name>' instead."
            )


def scaffold_plugin(
    template: str,
    name: str,
    target_dir: str | Path | None = None,
    *,
    display_name: str | None = None,
    force: bool = False,
) -> dict[str, Any]:
    """Copy and render a Codex template into target_dir (defaults to platforms/codex/<name>)."""
    if not KEBAB_RE.match(name) or len(name) > 64:
        raise ValueError(f"Invalid plugin name '{name}': must match lowercase kebab-case and be <= 64 chars.")

    available_templates = [item["name"] for item in list_templates()]
    if template not in available_templates:
        available = ", ".join(available_templates)
        raise ValueError(f"Unknown template '{template}'. Available templates: {available}")
    template_dir = TEMPLATES_DIR / template

    raw_target = Path(target_dir).expanduser() if target_dir else (PLATFORM_WORKSPACE / name)
    if not IN_SOURCE_CHECKOUT and (not target_dir or not raw_target.is_absolute()):
        raise ValueError("Use an absolute target_dir in your checkout when running the installed builder.")
    if raw_target.is_symlink():
        raise ValueError(f"Refusing to scaffold into a symbolic link: '{raw_target}'.")
    dest = raw_target.resolve()
    _validate_target_path(dest)

    if dest.exists() and not dest.is_dir():
        raise ValueError(f"Target path '{dest}' is not a directory.")
    if dest.exists() and any(dest.iterdir()) and not force:
        raise ValueError(f"Target directory '{dest}' already exists and is not empty. Pass force=True to overwrite.")

    resolved_display = display_name.strip() if display_name and display_name.strip() else to_display_name(name)
    short_desc = to_short_description(resolved_display)
    mcp_key = name.replace("-", "_")[:32]
    created_files: list[str] = []

    rendered_paths: list[tuple[Path, Path]] = []
    for src_path in sorted(template_dir.rglob("*")):
        rel_str = _render_text(
            src_path.relative_to(template_dir).as_posix(), name, resolved_display, short_desc, mcp_key
        )
        out_path = dest / rel_str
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
        try:
            display, description = resolved_display, short_desc
            if src_path.suffix in {".json", ".py"}:
                display = json.dumps(display, ensure_ascii=False)[1:-1]
                description = json.dumps(description, ensure_ascii=False)[1:-1]
            rendered = _render_text(src_path.read_text(encoding="utf-8"), name, display, description, mcp_key)
            out_path.write_text(rendered, encoding="utf-8")
            shutil.copymode(src_path, out_path)
            if out_path.suffix in {".py", ".sh"}:
                out_path.chmod(out_path.stat().st_mode | 0o111)
        except UnicodeDecodeError:
            shutil.copy2(src_path, out_path)
        created_files.append(out_path.relative_to(dest).as_posix())

    return {
        "ok": True,
        "platform": "codex",
        "template": template,
        "name": name,
        "displayName": resolved_display,
        "targetDir": str(dest),
        "createdFiles": created_files,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Scaffold a ChatGPT / OpenAI Codex plugin (defaults into platforms/codex/<name>).")
    parser.add_argument("--list-templates", action="store_true", help="List available templates as JSON")
    parser.add_argument("--template", help="Template name")
    parser.add_argument("--name", help="Plugin name (lowercase kebab-case, <= 64 chars)")
    parser.add_argument("--target-dir", help="Optional destination directory (defaults to plugin-agent/platforms/codex/<name>)")
    parser.add_argument("--display-name", help="Optional display name")
    parser.add_argument("--force", action="store_true", help="Overwrite non-empty target directory")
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
        print(f"Scaffolded Codex plugin '{result['name']}' at {result['targetDir']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
