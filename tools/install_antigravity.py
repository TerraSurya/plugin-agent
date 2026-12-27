#!/usr/bin/env python3
"""Install, list, update, or uninstall plugins in the Antigravity profile."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

SLUG = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")


def identifier(value: str) -> str:
    if not isinstance(value, str) or len(value) > 64 or not SLUG.fullmatch(value):
        raise ValueError(f"Invalid plugin, variant or skill identifier: {value!r}")
    return value


def read_json(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected an object in {path}")
    return data


def write_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def _strip_jsonc(raw: str) -> str:
    """Strips // line comments, /* */ block comments, and trailing commas outside strings."""
    comment_pattern = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*[\s\S]*?\*/')
    without_comments = comment_pattern.sub(
        lambda m: m.group(0) if m.group(0).startswith('"') else "", raw
    )
    comma_pattern = re.compile(r'"(?:\\.|[^"\\])*"|,(\s*[}\]])')
    return comma_pattern.sub(
        lambda m: m.group(0) if m.group(0).startswith('"') else m.group(1),
        without_comments,
    )


def installed_plugins() -> dict:
    result = subprocess.check_output(["agy", "plugin", "list", "--json"], text=True, timeout=60)
    return {entry["name"]: entry for entry in json.loads(_strip_jsonc(result))}


def _read_jsonc_safe(path: Path) -> dict:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Expected regular non-symlink JSON file: {path}")
    return json.loads(_strip_jsonc(path.read_text(encoding="utf-8")))


def list_plugins(installed: dict) -> None:
    entries = []
    for entry in installed.values():
        manifest = Path(entry["path"]) / "plugin.json"
        if manifest.is_symlink():
            raise ValueError(f"Refusing to read symlinked manifest: {manifest}")
        display_name = _read_jsonc_safe(manifest).get("displayName") if manifest.is_file() else None
        entries.append({**entry, "displayName": display_name})
    print(json.dumps(entries, indent=2, ensure_ascii=False))


def uninstall(plugin_id: str, installed: dict, dry_run: bool) -> None:
    if plugin_id not in installed:
        print(f"{plugin_id} is already absent.")
        return
    if dry_run:
        print(f"Ready to uninstall {plugin_id}.")
        return
    subprocess.run(["agy", "plugin", "uninstall", plugin_id], check=True, timeout=60)
    if plugin_id in installed_plugins():
        raise ValueError(f"Antigravity still lists {plugin_id} after uninstalling")


def install_package(source_id: str, plugin_id: str, installed: dict, *,
                    catalog: Path, update: bool, dry_run: bool) -> None:
    previous = installed.get(plugin_id)
    if update:
        if previous is None:
            raise ValueError(f"{plugin_id} is not installed")
        marker = Path(previous["path"]) / ".plugin-build.json"
        if not marker.is_file() or read_json(marker) != {"plugin": source_id, "target": "antigravity"}:
            raise ValueError(f"{plugin_id} was not installed from the {source_id} Antigravity package")
    elif previous is not None:
        print(f"{plugin_id} is already installed at {previous['path']}.")
        return
    elif source_id in installed:
        raise ValueError(f"{source_id} is already installed under its canonical ID")

    with tempfile.TemporaryDirectory(prefix="plugin-agent-antigravity-") as stage:
        result = subprocess.check_output(
            ["pa", "--json", "build", source_id, "--target", "antigravity", "--output-root", stage],
            cwd=catalog, text=True, timeout=60,
        )
        package = Path(json.loads(result)["path"])
        manifest_file = package / "plugin.json"
        manifest = read_json(manifest_file)
        if manifest["name"] != plugin_id:
            manifest["name"] = plugin_id
            write_json(manifest_file, manifest)
        subprocess.run(["agy", "plugin", "validate", str(package), "--strict"], check=True, timeout=60)

        if dry_run:
            action = "update" if update else "install"
            print(f"Ready to {action} {plugin_id} ({manifest.get('displayName', plugin_id)}).")
            return
        subprocess.run(["agy", "plugin", "install", str(package)], check=True, timeout=120)
        current = installed_plugins().get(plugin_id)
        if current is None:
            raise ValueError(f"Antigravity did not list {plugin_id} after installing")
        installed_manifest = _read_jsonc_safe(Path(current["path"]) / "plugin.json")
        if installed_manifest != manifest:
            raise ValueError(f"Installed manifest for {plugin_id} differs from the generated package")
        if (
            previous is not None
            and "enabled" in previous
            and "enabled" in current
            and current["enabled"] != previous["enabled"]
        ):
            raise ValueError(f"Antigravity changed the enabled state of {plugin_id} during update")
        action = "Updated" if update else "Installed"
        print(f"{action} {plugin_id} at {current['path']}.")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plugin", nargs="?", help="Canonical source ID, or installed ID when uninstalling")
    parser.add_argument("--action", choices=("install", "list", "update", "uninstall"), default="install")
    parser.add_argument("--catalog", type=Path, help="Source catalog root for install or update")
    parser.add_argument("--plugin-id", help="Use this manifest ID when installing or updating")
    parser.add_argument("--dry-run", action="store_true", help="Preview without changing the profile")
    args = parser.parse_args()
    if args.catalog is not None and args.action not in ("install", "update"):
        parser.error("--catalog is only valid for install or update")
    if args.action == "list" and (args.plugin or args.plugin_id or args.dry_run):
        parser.error("list takes no plugin, plugin ID, or dry-run option")
    if args.action != "list" and args.plugin is None:
        parser.error(f"{args.action} requires a plugin ID")
    if args.action == "uninstall" and args.plugin_id is not None:
        parser.error("pass the installed ID as the plugin argument when uninstalling")

    try:
        installed = installed_plugins()
        if args.action == "list":
            list_plugins(installed)
        elif args.action == "uninstall":
            uninstall(identifier(args.plugin), installed, args.dry_run)
        else:
            source_id = identifier(args.plugin)
            plugin_id = identifier(args.plugin_id) if args.plugin_id is not None else source_id
            catalog = args.catalog or Path(__file__).resolve().parents[1]
            install_package(source_id, plugin_id, installed, catalog=catalog,
                            update=args.action == "update", dry_run=args.dry_run)
    except (OSError, ValueError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as exc:
        print(f"Antigravity {args.action} failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
