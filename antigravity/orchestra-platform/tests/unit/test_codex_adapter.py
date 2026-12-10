"""Unit tests for the native Codex CLI worker adapter."""

from __future__ import annotations

import json
import stat
from pathlib import Path

import pytest

from orchestra_platform.adapters import (
    AdapterCommand,
    CodexAdapter,
    ParsedWorkerOutput,
    WorkerAdapter,
)
from orchestra_platform.config import (
    BinariesConfig,
    CodexDefaultsConfig,
    OrchestraConfig,
    RuntimeConfig,
    SecurityConfig,
    WorkersConfig,
)
from orchestra_platform.models import OrchestraError, WorkerName


def _make_config(
    tmp_path: Path,
    *,
    codex_bin: str = "/home/surya/.local/bin/codex",
) -> OrchestraConfig:
    return OrchestraConfig(
        runtime=RuntimeConfig(data_dir=tmp_path / "data"),
        security=SecurityConfig(
            allowed_repo_roots=[tmp_path],
            blocked_env_prefixes=["AWS_", "GITHUB_TOKEN"],
        ),
        binaries=BinariesConfig(codex=codex_bin),
        workers=WorkersConfig(
            codex=CodexDefaultsConfig(
                default_sandbox="workspace-write",
                network_access=False,
                ignore_user_config=True,
                default_reasoning_effort="medium",
            )
        ),
    )


def test_codex_adapter_protocol_and_capabilities(tmp_path: Path) -> None:
    adapter = CodexAdapter(_make_config(tmp_path))
    assert isinstance(adapter, WorkerAdapter)
    assert adapter.worker == WorkerName.CODEX

    caps = adapter.capabilities()
    assert caps.worker == WorkerName.CODEX
    assert caps.execution_topology == "one-shot"
    assert "sandbox" in caps.native_options
    assert "reasoning_effort" in caps.native_options
    assert "agent" not in caps.native_options


def test_codex_build_command_default_isolated_flags(tmp_path: Path) -> None:
    cfg = _make_config(tmp_path)
    adapter = CodexAdapter(cfg)
    wt = tmp_path / "wt"
    run_dir = tmp_path / "run"
    wt.mkdir()

    cmd = adapter.build_command(
        "Fix failing unit test",
        wt,
        run_dir,
        base_env={
            "PATH": "/usr/bin",
            "AWS_SECRET_ACCESS_KEY": "secret-aws",
            "GITHUB_TOKEN": "ghp_12345678901234567890",
            "OPENAI_API_KEY": "sk-keep-me",
        },
    )

    assert isinstance(cmd, AdapterCommand)
    assert cmd.argv == [
        cfg.binaries.codex,
        "exec",
        "--ignore-user-config",
        "--cd",
        str(wt),
        "--sandbox",
        "workspace-write",
        "-c",
        'approval_policy="never"',
        "--ephemeral",
        "--json",
        "--color",
        "never",
        "-c",
        "sandbox_workspace_write.network_access=false",
        "-c",
        'model_reasoning_effort="medium"',
        "Fix failing unit test",
    ]
    assert cmd.cwd == wt
    assert "AWS_SECRET_ACCESS_KEY" not in cmd.env
    assert "GITHUB_TOKEN" not in cmd.env
    assert cmd.env["OPENAI_API_KEY"] == "sk-keep-me"
    assert cmd.env["GIT_TERMINAL_PROMPT"] == "0"
    assert cmd.env["NO_COLOR"] == "1"


def test_codex_build_command_read_only_and_overrides(tmp_path: Path) -> None:
    adapter = CodexAdapter(_make_config(tmp_path))
    wt = tmp_path / "wt"
    run_dir = tmp_path / "run"
    wt.mkdir()

    ro_cmd = adapter.build_command(
        "Audit security",
        wt,
        run_dir,
        model="gpt-6-luna",
        read_only=True,
        worker_options={"reasoning_effort": "high"},
    )
    assert "--sandbox" in ro_cmd.argv
    idx = ro_cmd.argv.index("--sandbox")
    assert ro_cmd.argv[idx + 1] == "read-only"
    assert "-c" in ro_cmd.argv
    assert "sandbox_workspace_write.network_access=false" not in ro_cmd.argv
    assert 'model_reasoning_effort="high"' in ro_cmd.argv
    assert "--model" in ro_cmd.argv
    assert "gpt-6-luna" in ro_cmd.argv

    net_cmd = adapter.build_command(
        "Fetch schema",
        wt,
        run_dir,
        worker_options={"sandbox": "workspace-write", "network_access": True},
    )
    assert "sandbox_workspace_write.network_access=true" in net_cmd.argv


@pytest.mark.parametrize(
    "bad_options",
    [
        {"agent": "build"},
        {"thinking": True},
        {"agent": "plan", "thinking": False},
        {"sandbox": "danger-full-access"},
        {"reasoning_effort": "extreme"},
        {"unknown_flag": 123},
    ],
)
def test_codex_rejects_opencode_and_invalid_options(
    tmp_path: Path,
    bad_options: dict[str, object],
) -> None:
    adapter = CodexAdapter(_make_config(tmp_path))
    wt = tmp_path / "wt"
    run_dir = tmp_path / "run"
    wt.mkdir()

    with pytest.raises(OrchestraError) as exc_info:
        adapter.build_command("Test", wt, run_dir, worker_options=bad_options)
    assert exc_info.value.code == "INVALID_WORKER_OPTIONS"


def test_codex_parse_output_jsonl_success_and_secret_redaction(tmp_path: Path) -> None:
    adapter = CodexAdapter(_make_config(tmp_path))
    stdout = "\n".join(
        [
            json.dumps({"type": "thread.started", "thread_id": "thr_abc123"}),
            json.dumps(
                {
                    "type": "item.completed",
                    "item": {"id": "it_1", "type": "reasoning", "text": "Thinking..."},
                }
            ),
            json.dumps(
                {
                    "type": "item.completed",
                    "item": {
                        "id": "it_2",
                        "type": "agent_message",
                        "text": "Working on fix...",
                    },
                }
            ),
            json.dumps(
                {
                    "type": "item.completed",
                    "item": {
                        "id": "it_3",
                        "type": "agent_message",
                        "text": (
                            "Handled 401/429 retries cleanly. "
                            "Ignored leaked sk-abcdefghijklmnop123456."
                        ),
                    },
                }
            ),
            json.dumps({"type": "turn.completed", "usage": {"output_tokens": 42}}),
        ]
    )

    parsed = adapter.parse_output(stdout, "", exit_code=0)
    assert isinstance(parsed, ParsedWorkerOutput)
    assert parsed.error_code is None
    assert parsed.is_auth_error is False
    assert parsed.is_rate_limited is False
    assert parsed.events_count == 5
    assert parsed.raw_metadata["thread_id"] == "thr_abc123"
    assert "Handled 401/429 retries cleanly." in parsed.final_message
    assert "sk-abcdefghijklmnop123456" not in parsed.final_message
    assert "sk-[REDACTED]" in parsed.final_message


def test_codex_parse_output_auth_401_and_rate_limit_429(tmp_path: Path) -> None:
    adapter = CodexAdapter(_make_config(tmp_path))

    auth_stdout = json.dumps(
        {
            "type": "turn.failed",
            "error": {"code": 401, "message": "HTTP 401 Unauthorized: token expired"},
        }
    )
    auth_parsed = adapter.parse_output(auth_stdout, "", exit_code=1)
    assert auth_parsed.error_code == "WORKER_AUTH_EXPIRED"
    assert auth_parsed.is_auth_error is True
    assert auth_parsed.is_rate_limited is False
    assert auth_parsed.error_summary is not None

    rate_parsed = adapter.parse_output(
        "",
        "ERROR: unexpected status 429 Too Many Requests: rate limit reached",
        exit_code=1,
    )
    assert rate_parsed.error_code == "WORKER_RATE_LIMITED"
    assert rate_parsed.is_rate_limited is True
    assert rate_parsed.is_auth_error is False


def test_codex_healthcheck_with_fake_binary_and_missing_binary(tmp_path: Path) -> None:
    fake_codex = tmp_path / "codex"
    fake_codex.write_text(
        "#!/usr/bin/env python3\n"
        "import sys\n"
        "if sys.argv[1:] == ['--version']:\n"
        "    print('codex-cli 0.174.0-alpha.17')\n"
        "elif sys.argv[1:] == ['login', 'status']:\n"
        "    print('Logged in using ChatGPT')\n"
        "else:\n"
        "    sys.exit(1)\n",
        encoding="utf-8",
    )
    fake_codex.chmod(fake_codex.stat().st_mode | stat.S_IXUSR)

    adapter = CodexAdapter(_make_config(tmp_path, codex_bin=str(fake_codex)))
    health = adapter.healthcheck(check_auth=True)
    assert health.binary_exists is True
    assert health.version == "codex-cli 0.174.0-alpha.17"
    assert health.auth_checked is True
    assert health.auth_ok is True
    assert "Logged in using ChatGPT" in (health.auth_detail or "")

    missing_adapter = CodexAdapter(
        _make_config(tmp_path, codex_bin=str(tmp_path / "missing-codex"))
    )
    missing_health = missing_adapter.healthcheck(check_auth=True)
    assert missing_health.binary_exists is False
    assert missing_health.auth_ok is False
