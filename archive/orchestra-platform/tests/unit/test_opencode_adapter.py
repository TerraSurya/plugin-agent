"""Unit tests for the native OpenCode CLI worker adapter."""

from __future__ import annotations

import json
import stat
from pathlib import Path

import pytest

from orchestra_platform.adapters import (
    AdapterCommand,
    OpenCodeAdapter,
    ParsedWorkerOutput,
    WorkerAdapter,
)
from orchestra_platform.config import (
    BinariesConfig,
    OpenCodeDefaultsConfig,
    OrchestraConfig,
    RuntimeConfig,
    SecurityConfig,
    WorkersConfig,
)
from orchestra_platform.models import OrchestraError, WorkerName


def _make_config(tmp_path: Path, *, opencode_bin: str = "/usr/sbin/opencode") -> OrchestraConfig:
    return OrchestraConfig(
        runtime=RuntimeConfig(data_dir=tmp_path / "data"),
        security=SecurityConfig(
            allowed_repo_roots=[tmp_path],
            blocked_env_prefixes=["AWS_", "GITHUB_TOKEN"],
        ),
        binaries=BinariesConfig(opencode=opencode_bin),
        workers=WorkersConfig(
            opencode=OpenCodeDefaultsConfig(
                default_agent="build",
                standalone=True,
                archived=True,
                isolate_user_config=True,
            )
        ),
    )


def _contains_ask_rule(node: object) -> bool:
    if isinstance(node, str):
        return node == "ask"
    if isinstance(node, dict):
        return any(_contains_ask_rule(v) for v in node.values())
    if isinstance(node, list):
        return any(_contains_ask_rule(v) for v in node)
    return False


def test_opencode_adapter_protocol_and_capabilities(tmp_path: Path) -> None:
    adapter = OpenCodeAdapter(_make_config(tmp_path))
    assert isinstance(adapter, WorkerAdapter)
    assert adapter.worker == WorkerName.OPENCODE

    caps = adapter.capabilities()
    assert caps.worker == WorkerName.OPENCODE
    assert caps.execution_topology == "standalone-private-server"
    assert caps.native_options["agent"] == ["build", "plan", "explore", "general"]
    assert "sandbox" not in caps.native_options


def test_opencode_build_command_build_agent_and_isolated_config(tmp_path: Path) -> None:
    cfg = _make_config(tmp_path)
    adapter = OpenCodeAdapter(cfg)
    wt = tmp_path / "wt"
    run_dir = tmp_path / "run"
    wt.mkdir()

    cmd = adapter.build_command(
        "Implement pagination",
        wt,
        run_dir,
        model="opencode/deepseek-v4.1-flash-free",
        base_env={
            "PATH": "/usr/bin",
            "AWS_ACCESS_KEY_ID": "AKIA123456",
            "GITHUB_TOKEN": "ghp_12345678901234567890",
        },
    )

    assert isinstance(cmd, AdapterCommand)
    assert cmd.argv == [
        cfg.binaries.opencode,
        "run",
        "--standalone",
        "--archived",
        "--agent",
        "build",
        "--format",
        "json",
        "--auto",
        "--model",
        "opencode/deepseek-v4.1-flash-free",
        "Implement pagination",
    ]
    assert cmd.cwd == wt
    assert "AWS_ACCESS_KEY_ID" not in cmd.env
    assert "GITHUB_TOKEN" not in cmd.env

    isolated_path = run_dir / "opencode.json"
    assert isolated_path.is_file()
    assert cmd.env["OPENCODE_CONFIG"] == str(isolated_path)
    assert cmd.env["XDG_CONFIG_HOME"] == str(run_dir / "xdg_config")

    isolated_cfg = json.loads(isolated_path.read_text(encoding="utf-8"))
    assert isolated_cfg["mcp"] == {}
    perms = isolated_cfg["permission"]
    assert perms["skill"] == "allow"
    assert perms["read"]["*.env*"] == "deny"
    assert perms["bash"]["git push *"] == "deny"
    assert perms["bash"]["sudo *"] == "deny"
    assert perms["bash"]["rm -rf /*"] == "deny"
    assert perms["edit"]["*"] == "allow"
    assert _contains_ask_rule(perms) is False


def test_opencode_build_command_read_only_plan_explore_and_thinking(tmp_path: Path) -> None:
    adapter = OpenCodeAdapter(_make_config(tmp_path))
    wt = tmp_path / "wt"
    run_dir = tmp_path / "run"
    wt.mkdir()

    ro_cmd = adapter.build_command(
        "Review diff",
        wt,
        run_dir,
        read_only=True,
        worker_options={"thinking": True},
    )
    assert "--agent" in ro_cmd.argv
    assert ro_cmd.argv[ro_cmd.argv.index("--agent") + 1] == "plan"
    assert "--auto" not in ro_cmd.argv
    assert "--thinking" in ro_cmd.argv

    isolated_cfg = json.loads((run_dir / "opencode.json").read_text(encoding="utf-8"))
    assert isolated_cfg["permission"]["edit"] == "deny"
    assert isolated_cfg["permission"]["*"] == "deny"
    assert isolated_cfg["permission"]["skill"] == "allow"

    explore_run = tmp_path / "run-explore"
    explore_cmd = adapter.build_command(
        "Find entrypoints",
        wt,
        explore_run,
        read_only=True,
        worker_options={"agent": "explore"},
    )
    assert explore_cmd.argv[explore_cmd.argv.index("--agent") + 1] == "explore"
    assert "--auto" not in explore_cmd.argv


@pytest.mark.parametrize(
    "bad_options",
    [
        {"sandbox": "workspace-write"},
        {"reasoning_effort": "high"},
        {"network_access": False},
        {"agent": "architect"},
        {"thinking": "invalid-type"},
        {"unknown_key": "value"},
    ],
)
def test_opencode_rejects_codex_and_invalid_options(
    tmp_path: Path,
    bad_options: dict[str, object],
) -> None:
    adapter = OpenCodeAdapter(_make_config(tmp_path))
    wt = tmp_path / "wt"
    run_dir = tmp_path / "run"
    wt.mkdir()

    with pytest.raises(OrchestraError) as exc_info:
        adapter.build_command("Test", wt, run_dir, worker_options=bad_options)
    assert exc_info.value.code == "INVALID_WORKER_OPTIONS"


def test_opencode_parse_output_json_text_and_errors(tmp_path: Path) -> None:
    adapter = OpenCodeAdapter(_make_config(tmp_path))
    stdout = "\n".join(
        [
            json.dumps({"type": "step_start", "sessionID": "ses_xyz"}),
            json.dumps(
                {
                    "type": "text",
                    "sessionID": "ses_xyz",
                    "part": {"type": "text", "text": "Updated handler with Bearer abcSecretToken1"},
                }
            ),
            json.dumps({"type": "step_finish", "sessionID": "ses_xyz"}),
        ]
    )
    ok_parsed = adapter.parse_output(stdout, "", exit_code=0)
    assert isinstance(ok_parsed, ParsedWorkerOutput)
    assert ok_parsed.error_code is None
    assert ok_parsed.raw_metadata["session_id"] == "ses_xyz"
    assert "Updated handler" in ok_parsed.final_message
    assert "abcSecretToken1" not in ok_parsed.final_message

    rate_json = json.dumps(
        {
            "type": "error",
            "error": {
                "name": "APIError",
                "data": {"statusCode": 429, "message": "Rate limit exceeded for free tier"},
            },
        }
    )
    rate_parsed = adapter.parse_output(rate_json, "", exit_code=1)
    assert rate_parsed.error_code == "WORKER_RATE_LIMITED"
    assert rate_parsed.is_rate_limited is True

    model_json = json.dumps(
        {
            "type": "error",
            "error": {
                "name": "ProviderModelNotFoundError",
                "data": {"modelID": "opencode/retired-free"},
            },
        }
    )
    model_parsed = adapter.parse_output(model_json, "", exit_code=1)
    assert model_parsed.error_code == "WORKER_MODEL_UNAVAILABLE"
    assert model_parsed.is_model_unavailable is True

    auth_parsed = adapter.parse_output("", "HTTP 401 Unauthorized: invalid API key", exit_code=1)
    assert auth_parsed.error_code == "WORKER_AUTH_EXPIRED"
    assert auth_parsed.is_auth_error is True


def test_opencode_healthcheck_with_fake_binary_and_missing_binary(tmp_path: Path) -> None:
    fake_opencode = tmp_path / "opencode"
    fake_opencode.write_text(
        "#!/usr/bin/env python3\n"
        "import sys\n"
        "if sys.argv[1:] == ['--version']:\n"
        "    print('2.4.5')\n"
        "elif sys.argv[1:] == ['auth', 'list']:\n"
        "    print('No authenticated integrations')\n"
        "else:\n"
        "    sys.exit(1)\n",
        encoding="utf-8",
    )
    fake_opencode.chmod(fake_opencode.stat().st_mode | stat.S_IXUSR)

    adapter = OpenCodeAdapter(_make_config(tmp_path, opencode_bin=str(fake_opencode)))
    health = adapter.healthcheck(check_auth=True)
    assert health.binary_exists is True
    assert health.version == "2.4.5"
    assert health.auth_checked is True
    assert health.auth_ok is True
    assert "free opencode/* gateway available" in (health.auth_detail or "")

    missing_adapter = OpenCodeAdapter(
        _make_config(tmp_path, opencode_bin=str(tmp_path / "missing-opencode"))
    )
    missing_health = missing_adapter.healthcheck(check_auth=True)
    assert missing_health.binary_exists is False
    assert missing_health.auth_ok is False
