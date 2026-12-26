from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

PROJECT = Path(__file__).resolve().parents[2]


@pytest.mark.parametrize("plugin_id", [None, "pg-orchestra-platform"])
def test_render_from_relocated_checkout_preserves_config_and_state(
    tmp_path, monkeypatch, plugin_id
):
    checkout = tmp_path / "Alternate checkout"
    (checkout / "scripts").mkdir(parents=True)
    script = checkout / "scripts" / "render_antigravity_plugin.py"
    shutil.copyfile(PROJECT / "scripts" / script.name, script)
    shutil.copytree(PROJECT / "plugin", checkout / "plugin")
    data_dir = tmp_path / "existing state"
    data_dir.mkdir()
    state = data_dir / "state.db"
    state.write_bytes(b"existing database")
    configuration = tmp_path / "custom configuration.toml"
    configuration.write_text(
        f'[runtime]\ndata_dir = "{data_dir}"\n'
        f'[security]\nallowed_repo_roots = ["{tmp_path / "projects"}"]\n',
        encoding="utf-8",
    )
    monkeypatch.setenv("ORCHESTRA_CONFIG", str(configuration))
    result_dir = tmp_path / "rendered" / "orchestra-platform"

    command = [sys.executable, str(script), str(result_dir)]
    if plugin_id is not None:
        command.extend(("--plugin-id", plugin_id))
    wrong_checkout = subprocess.run(command, cwd=tmp_path, capture_output=True, text=True)
    assert wrong_checkout.returncode != 0
    assert "this checkout's uv environment" in wrong_checkout.stderr

    shutil.copytree(PROJECT / "src", checkout / "src")
    monkeypatch.setenv("PYTHONPATH", str(checkout / "src"))
    if plugin_id is not None:
        invalid = subprocess.run(
            [*command, "--plugin-id", "invalid/id"], cwd=tmp_path, capture_output=True, text=True
        )
        assert invalid.returncode != 0
        assert "Invalid Antigravity plugin ID" in invalid.stderr
        assert not result_dir.exists()
    subprocess.run(command, cwd=tmp_path, check=True, capture_output=True, text=True)
    expected_id = plugin_id or "orchestra-platform"
    assert json.loads((result_dir / "plugin.json").read_text())["name"] == expected_id
    assert (
        f"sidecar://{expected_id}/orchestra_board/"
        in (result_dir / "rules/AGENTS.md").read_text()
    )
    mcp = json.loads((result_dir / "mcp_config.json").read_text())["mcpServers"]["mcp"]
    sidecar_path = result_dir / "sidecars" / "orchestra_board" / "sidecar.json"
    sidecar = json.loads(sidecar_path.read_text())
    assert mcp["command"] == sidecar["command"] == sys.executable
    assert mcp["args"] == ["-m", "orchestra_platform.server", "--config", str(configuration)]
    assert sidecar["args"] == [
        "-m", "orchestra_platform.ui_sidecar", "--config", str(configuration)
    ]
    assert {
        str(checkout),
        str(data_dir),
        str(configuration),
        str(tmp_path / "projects"),
    } <= set(sidecar["sandbox"]["read_only_paths"])
    assert sidecar["restart_policy"] == "always"
    assert (sidecar_path.parent / "index.html").is_file()
    assert state.read_bytes() == b"existing database"

    duplicate = subprocess.run(command, cwd=tmp_path, capture_output=True, text=True)
    assert duplicate.returncode != 0
    assert "Plugin output already exists" in duplicate.stderr
    assert json.loads(sidecar_path.read_text()) == sidecar

    nested = checkout / "plugin" / "generated" / "orchestra-platform"
    rejected = subprocess.run(
        [sys.executable, str(script), str(nested)], cwd=tmp_path, capture_output=True, text=True
    )
    assert rejected.returncode != 0
    assert "Plugin output must be outside the source plugin" in rejected.stderr
    assert not nested.parent.exists()
