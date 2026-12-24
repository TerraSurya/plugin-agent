#!/usr/bin/env python3
"""Build a native Antigravity plugin for this Orchestra checkout."""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
import tempfile
from pathlib import Path

import orchestra_platform
from orchestra_platform.config import DEFAULT_CONFIG_FILENAME, DEFAULT_DATA_DIR, load_config

PROJECT = Path(__file__).resolve().parents[1]


def render_plugin(
    destination: Path, config_path: Path | None, *, plugin_id: str | None = None
) -> Path:
    if Path(orchestra_platform.__file__).resolve().parent != PROJECT / "src/orchestra_platform":
        raise OSError("Run the renderer with this checkout's uv environment.")
    if plugin_id is not None and (
        len(plugin_id) > 64 or not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", plugin_id)
    ):
        raise ValueError(f"Invalid Antigravity plugin ID: {plugin_id!r}")
    destination = destination.expanduser().absolute()
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(f"Plugin output already exists: {destination}")
    template = PROJECT / "plugin"
    if destination.resolve().is_relative_to(template.resolve()):
        raise OSError(f"Plugin output must be outside the source plugin: {destination}")

    env_config = os.environ.get("ORCHESTRA_CONFIG")
    if config_path is None and env_config:
        config_path = Path(env_config)
    if config_path is not None and not config_path.expanduser().is_file():
        raise FileNotFoundError(f"Orchestra configuration does not exist: {config_path}")
    if config_path is None:
        config_path = Path(DEFAULT_DATA_DIR) / DEFAULT_CONFIG_FILENAME
    config_path = config_path.expanduser().resolve()
    config = load_config(config_path)
    config_args = ["--config", str(config_path)]

    # Preserve the virtualenv executable path. Resolving the Python symlink
    # would launch its base interpreter without the project's dependencies.
    python = str(Path(sys.executable).absolute())
    read_only_paths = [
        PROJECT,
        Path(python).parent.parent,
        Path(sys.base_prefix),
        config.runtime.data_dir,
        Path("~/.codex").expanduser(),
        *config.security.allowed_repo_roots,
    ]
    if config_path.is_file():
        read_only_paths.append(config_path)

    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".orchestra-", dir=destination.parent) as temp:
        staged = Path(temp) / "plugin"
        shutil.copytree(template, staged)
        if plugin_id is not None:
            manifest_path = staged / "plugin.json"
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            source_id = manifest["name"]
            manifest["name"] = plugin_id
            manifest_path.write_text(
                json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
            )
            rules_path = staged / "rules" / "AGENTS.md"
            rules = rules_path.read_text(encoding="utf-8")
            rules_path.write_text(
                rules.replace(f"sidecar://{source_id}/", f"sidecar://{plugin_id}/"),
                encoding="utf-8",
            )
        mcp_path = staged / "mcp_config.json"
        mcp = json.loads(mcp_path.read_text(encoding="utf-8"))
        mcp["mcpServers"]["mcp"].update(
            command=python,
            args=["-m", "orchestra_platform.server", *config_args],
        )
        mcp_path.write_text(json.dumps(mcp, indent=2) + "\n", encoding="utf-8")

        sidecar_path = staged / "sidecars" / "orchestra_board" / "sidecar.json"
        sidecar = json.loads(sidecar_path.read_text(encoding="utf-8"))
        sidecar.update(
            command=python,
            args=["-m", "orchestra_platform.ui_sidecar", *config_args],
        )
        sidecar["sandbox"]["read_only_paths"] = list(
            dict.fromkeys(str(path.resolve()) for path in read_only_paths)
        )
        sidecar_path.write_text(json.dumps(sidecar, indent=2) + "\n", encoding="utf-8")
        staged.rename(destination)
    return destination


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="New directory for the rendered plugin.")
    parser.add_argument("--config", type=Path, help="Existing Orchestra TOML configuration.")
    parser.add_argument("--plugin-id", help="Manifest ID to use for this Antigravity installation.")
    args = parser.parse_args()
    try:
        print(render_plugin(args.output, args.config, plugin_id=args.plugin_id))
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not render Orchestra plugin: {error}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
