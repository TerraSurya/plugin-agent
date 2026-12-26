"""Real MCP stdio wire-protocol integration tests for Orchestra Platform."""

from __future__ import annotations

import json
import os
import shutil
import stat
import sys
from pathlib import Path
from typing import Any

import pytest
from mcp.client.session import ClientSession
from mcp.client.stdio import StdioServerParameters, stdio_client
from mcp_types import CallToolResult

from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import ModelCatalogRecord, WorkerName

_FAKE_WORKER_SCRIPT = Path(__file__).resolve().parents[1] / "fixtures" / "fake_worker.py"

EXPECTED_TOOLS = {
    "worker_health",
    "model_catalog_list",
    "model_catalog_refresh",
    "worktree_prepare",
    "task_dispatch",
    "task_wait",
    "task_inspect",
    "task_cancel",
    "worktree_diff",
    "worktree_cleanup",
}


def _make_fake_binary(tmp_path: Path, name: str) -> Path:
    launcher = tmp_path / f"fake-{name}"
    launcher.write_text(
        f'#!/bin/sh\nexec "{sys.executable}" "{_FAKE_WORKER_SCRIPT}" "$@"\n',
        encoding="utf-8",
    )
    launcher.chmod(launcher.stat().st_mode | stat.S_IXUSR)
    return launcher


def _extract_payload(result: CallToolResult) -> dict[str, Any]:
    assert not result.is_error, f"Unexpected MCP tool error: {result}"
    if result.structured_content is not None:
        return dict(result.structured_content)
    assert result.content, "Expected non-empty content from tool call"
    first = result.content[0]
    text = getattr(first, "text", None)
    assert isinstance(text, str)
    loaded = json.loads(text)
    assert isinstance(loaded, dict)
    return loaded


@pytest.mark.asyncio
async def test_mcp_stdio_wire_protocol_end_to_end(
    tmp_path: Path,
    temp_git_repo: Path,
) -> None:
    fake_bin = _make_fake_binary(tmp_path, "worker")
    data_dir = tmp_path / "orchestra_data"
    git_bin = shutil.which("git") or "/usr/sbin/git"

    cfg_path = tmp_path / "orchestra.toml"
    cfg_path.write_text(
        "\n".join(
            [
                "[runtime]",
                f'data_dir = "{data_dir}"',
                "max_concurrent_tasks = 3",
                "default_timeout_sec = 60",
                "max_timeout_sec = 300",
                "",
                "[security]",
                f'allowed_repo_roots = ["{temp_git_repo.parent}"]',
                "max_output_chars = 8000",
                "",
                "[binaries]",
                f'git = "{git_bin}"',
                f'codex = "{fake_bin}"',
                f'opencode = "{fake_bin}"',
                "",
            ]
        ),
        encoding="utf-8",
    )

    store = StateStore(data_dir / "state.db")
    store.initialize()
    now = utc_now_iso()
    store.upsert_models(
        WorkerName.OPENCODE,
        [
            ModelCatalogRecord(
                worker=WorkerName.OPENCODE,
                model_id="opencode/big-pickle",
                provider="opencode",
                is_free=True,
                reasoning_levels=[],
                is_available=True,
                last_synced_at=now,
            )
        ],
        mark_missing_unavailable=True,
    )
    store.upsert_models(
        WorkerName.CODEX,
        [
            ModelCatalogRecord(
                worker=WorkerName.CODEX,
                model_id="gpt-6-luna",
                provider="openai",
                is_free=False,
                reasoning_levels=["low", "medium", "high"],
                is_available=True,
                last_synced_at=now,
            )
        ],
        mark_missing_unavailable=True,
    )

    codex_home = tmp_path / "codex_home"
    codex_home.mkdir(parents=True, exist_ok=True)
    (codex_home / "models_cache.json").write_text(
        json.dumps(
            {
                "models": [
                    {
                        "slug": "gpt-reserve",
                        "supported_reasoning_levels": [{"effort": "medium"}, {"effort": "high"}],
                    }
                ]
            }
        ),
        encoding="utf-8",
    )

    server_params = StdioServerParameters(
        command=sys.executable,
        args=[
            "-m",
            "orchestra_platform.server",
            "--transport",
            "stdio",
            "--config",
            str(cfg_path),
        ],
        env={
            "PATH": os.environ.get("PATH", ""),
            "ORCHESTRA_CONFIG": str(cfg_path),
            "CODEX_HOME": str(codex_home),
        },
    )

    async with (
        stdio_client(server_params) as (read_stream, write_stream),
        ClientSession(read_stream, write_stream) as session,
    ):
        init_res = await session.initialize()
        assert init_res.server_info.name == "orchestra-platform"

        # 1. list_tools
        tools_result = await session.list_tools()
        tool_map = {t.name: t for t in tools_result.tools}
        assert set(tool_map.keys()) == EXPECTED_TOOLS

        dispatch_props = tool_map["task_dispatch"].input_schema["properties"]
        assert set(dispatch_props.keys()) == {
            "repo_path",
            "worker",
            "prompt",
            "model",
            "read_only",
            "agent",
            "sandbox",
            "reasoning_effort",
            "worktree_id",
            "base_ref",
            "timeout_sec",
            "idempotency_key",
        }

        # 2. worker_health
        health = _extract_payload(
            await session.call_tool("worker_health", {"check_auth": True})
        )
        assert health["git"]["binary_exists"] is True
        assert health["workers"]["codex"]["auth_ok"] is True
        assert health["workers"]["opencode"]["auth_ok"] is True
        assert health["capacity"]["max_concurrent_tasks"] == 3

        # 3. model_catalog_list
        oc_models = _extract_payload(
            await session.call_tool(
                "model_catalog_list",
                {"worker": "opencode", "free_only": True, "healthy_only": True},
            )
        )
        assert oc_models["count"] == 1
        assert oc_models["models"][0]["model_id"] == "opencode/big-pickle"

        codex_models = _extract_payload(
            await session.call_tool(
                "model_catalog_list",
                {"worker": "codex", "free_only": False, "healthy_only": True},
            )
        )
        assert codex_models["count"] == 1
        assert codex_models["models"][0]["model_id"] == "gpt-6-luna"

        # 3b. model_catalog_refresh (Codex via CODEX_HOME models_cache.json)
        refreshed = _extract_payload(
            await session.call_tool("model_catalog_refresh", {"worker": "codex"})
        )
        assert refreshed["workers"]["codex"]["added"] == 1
        assert refreshed["workers"]["codex"]["retired"] == 1
        codex_after_refresh = _extract_payload(
            await session.call_tool(
                "model_catalog_list",
                {"worker": "codex", "free_only": False, "healthy_only": True},
            )
        )
        assert [m["model_id"] for m in codex_after_refresh["models"]] == ["gpt-reserve"]

        # 4. OrchestraError serialization on disallowed repo_path
        bad_wt = _extract_payload(
            await session.call_tool(
                "worktree_prepare",
                {"repo_path": "/etc", "task_slug": "blocked"},
            )
        )
        assert bad_wt["error_code"] == "REPO_NOT_ALLOWED"

        # 5. worktree_prepare
        wt = _extract_payload(
            await session.call_tool(
                "worktree_prepare",
                {
                    "repo_path": str(temp_git_repo),
                    "base_ref": "HEAD",
                    "task_slug": "stdio-check",
                },
            )
        )
        wt_id = wt["worktree_id"]
        assert wt["branch_name"].startswith("orchestra/stdio-check-")
        assert "python" in wt["detected_stacks"]

        # 6. Native option validation rejection (OpenCode option sent to Codex)
        rejected = _extract_payload(
            await session.call_tool(
                "task_dispatch",
                {
                    "repo_path": str(temp_git_repo),
                    "worker": "codex",
                    "prompt": "FAKE_MODE:normal_edit",
                    "agent": "build",
                    "worktree_id": wt_id,
                },
            )
        )
        assert rejected["error_code"] == "INVALID_WORKER_OPTIONS"

        # 7. task_dispatch (Codex native sandbox + reasoning_effort)
        dispatched = _extract_payload(
            await session.call_tool(
                "task_dispatch",
                {
                    "repo_path": str(temp_git_repo),
                    "worker": "codex",
                    "prompt": "FAKE_MODE:normal_edit",
                    "sandbox": "workspace-write",
                    "reasoning_effort": "high",
                    "worktree_id": wt_id,
                    "timeout_sec": 30,
                    "idempotency_key": "stdio-test-1",
                },
            )
        )
        task_id = dispatched["task_id"]
        assert dispatched["status"] == "RUNNING"
        assert dispatched["pid"] > 0

        # 8. task_wait
        waited = _extract_payload(
            await session.call_tool(
                "task_wait",
                {"task_ids": [task_id], "wait_seconds": 10},
            )
        )
        assert waited["all_terminal"] is True
        assert waited["tasks"][0]["status"] == "SUCCEEDED"

        # 9. task_inspect
        inspected = _extract_payload(
            await session.call_tool(
                "task_inspect",
                {"task_id": task_id, "stream": "parsed", "tail_lines": 50},
            )
        )
        assert inspected["exit_code"] == 0
        assert inspected["final_message"] == "Edited worker_output.txt successfully."

        # 10. worktree_diff (stat, patch, conflict_check)
        diff_stat = _extract_payload(
            await session.call_tool(
                "worktree_diff",
                {"worktree_id": wt_id, "mode": "stat"},
            )
        )
        assert any(f["path"] == "worker_output.txt" for f in diff_stat["files"])

        diff_patch = _extract_payload(
            await session.call_tool(
                "worktree_diff",
                {"worktree_id": wt_id, "mode": "patch"},
            )
        )
        assert diff_patch["mode"] == "patch"

        diff_conflict = _extract_payload(
            await session.call_tool(
                "worktree_diff",
                {"worktree_id": wt_id, "mode": "conflict_check"},
            )
        )
        assert diff_conflict["has_conflicts"] is False

        # 11. task_cancel on a sleeping OpenCode fake worker
        sleeper = _extract_payload(
            await session.call_tool(
                "task_dispatch",
                {
                    "repo_path": str(temp_git_repo),
                    "worker": "opencode",
                    "prompt": "FAKE_MODE:grandchild_sleep",
                    "agent": "build",
                    "model": "opencode/big-pickle",
                    "timeout_sec": 30,
                },
            )
        )
        cancelled = _extract_payload(
            await session.call_tool(
                "task_cancel",
                {"task_id": sleeper["task_id"], "reason": "stdio cancel test"},
            )
        )
        assert cancelled["status"] == "CANCELLED"
        assert cancelled["process_alive"] is False

        # 12. worktree_cleanup (both worktrees)
        cleaned_1 = _extract_payload(
            await session.call_tool(
                "worktree_cleanup",
                {"worktree_id": wt_id, "force": True, "delete_branch": True},
            )
        )
        assert cleaned_1["status"] == "CLEANED"
        assert cleaned_1["branch_deleted"] is True

        cleaned_2 = _extract_payload(
            await session.call_tool(
                "worktree_cleanup",
                {"worktree_id": sleeper["worktree_id"], "force": True, "delete_branch": True},
            )
        )
        assert cleaned_2["status"] == "CLEANED"
