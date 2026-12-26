"""Unit tests for OpenCode & Codex model catalog parsing, upsert, and retirement."""

from __future__ import annotations

import json
import subprocess
from datetime import UTC, datetime, timedelta
from pathlib import Path
from types import SimpleNamespace

import pytest

from orchestra_platform.catalog import (
    apply_rate_limit_cooldown,
    list_catalog_models,
    parse_codex_models_cache,
    parse_codex_models_cache_payload,
    parse_opencode_models_output,
    sync_codex_models,
    sync_model_catalog,
    sync_opencode_models,
)
from orchestra_platform.config import BinariesConfig, OrchestraConfig
from orchestra_platform.db import StateStore
from orchestra_platform.models import OrchestraError, WorkerName


def test_parse_opencode_models_output_marks_free_and_deduplicates() -> None:
    raw = """
    # comment line
    opencode/big-pickle
    opencode/deepseek-v4.1-flash-free
    anthropic/claude-sonnet-4-5
    custom/demo-free
    opencode/big-pickle
    some warning line with spaces
    """
    records = parse_opencode_models_output(raw, synced_at="2026-12-08T00:00:00+00:00")
    assert [r.model_id for r in records] == [
        "opencode/big-pickle",
        "opencode/deepseek-v4.1-flash-free",
        "anthropic/claude-sonnet-4-5",
        "custom/demo-free",
    ]
    by_id = {r.model_id: r for r in records}
    assert by_id["opencode/big-pickle"].is_free is True
    assert by_id["opencode/big-pickle"].provider == "opencode"
    assert by_id["opencode/deepseek-v4.1-flash-free"].is_free is True
    assert by_id["anthropic/claude-sonnet-4-5"].is_free is False
    assert by_id["anthropic/claude-sonnet-4-5"].provider == "anthropic"
    assert by_id["custom/demo-free"].is_free is True


def test_parse_codex_models_cache_extracts_slugs_and_reasoning_levels(tmp_path: Path) -> None:
    cache_file = tmp_path / "models_cache.json"
    payload = {
        "fetched_at": "2026-12-07T08:33:07Z",
        "client_version": "0.174.0",
        "models": [
            {
                "slug": "gpt-6-luna",
                "display_name": "GPT-6-Luna",
                "description": "Fast coding model",
                "default_reasoning_level": "medium",
                "supported_reasoning_levels": [
                    {"effort": "low", "description": "Fast"},
                    {"effort": "medium", "description": "Balanced"},
                    {"effort": "high", "description": "Deep"},
                    {"effort": "xhigh", "description": "Extra deep"},
                    {"effort": "max", "description": "Max"},
                ],
                "visibility": "list",
                "supported_in_api": True,
                "context_window": 272000,
                "model_messages": {"instructions_template": "HUGE TEMPLATE SHOULD BE OMITTED"},
            },
            {
                "slug": "gpt-5.6-terra",
                "supported_reasoning_levels": [
                    {"effort": "medium"},
                    {"effort": "ultra"},
                ],
                "supported_in_api": False,
            },
        ],
    }
    cache_file.write_text(json.dumps(payload), encoding="utf-8")

    records = parse_codex_models_cache(cache_file, synced_at="2026-12-08T00:00:00+00:00")
    assert [r.model_id for r in records] == ["gpt-6-luna", "gpt-5.6-terra"]

    luna = records[0]
    assert luna.worker == WorkerName.CODEX
    assert luna.provider == "openai"
    assert luna.is_free is False
    assert luna.is_available is True
    assert luna.reasoning_levels == ["low", "medium", "high", "xhigh", "max"]
    assert luna.raw_metadata_json is not None
    assert "HUGE TEMPLATE" not in luna.raw_metadata_json
    meta = json.loads(luna.raw_metadata_json)
    assert meta["display_name"] == "GPT-6-Luna"
    assert meta["context_window"] == 272000

    terra = records[1]
    assert terra.is_available is False
    assert terra.reasoning_levels == ["medium", "ultra"]


def test_parse_codex_models_cache_errors_on_missing_or_invalid(tmp_path: Path) -> None:
    with pytest.raises(OrchestraError) as missing_exc:
        parse_codex_models_cache(tmp_path / "does_not_exist.json")
    assert missing_exc.value.code == "CATALOG_SOURCE_NOT_FOUND"

    bad_file = tmp_path / "bad.json"
    bad_file.write_text("{not valid json", encoding="utf-8")
    with pytest.raises(OrchestraError) as parse_exc:
        parse_codex_models_cache(bad_file)
    assert parse_exc.value.code == "CATALOG_PARSE_ERROR"

    with pytest.raises(OrchestraError) as shape_exc:
        parse_codex_models_cache_payload({"models": "not-a-list"})
    assert shape_exc.value.code == "CATALOG_PARSE_ERROR"


def test_sync_opencode_models_upserts_and_retires_vanished(
    monkeypatch: pytest.MonkeyPatch,
    test_config: OrchestraConfig,
    state_store: StateStore,
) -> None:
    fake_bin = test_config.runtime.data_dir / "fake-opencode"
    fake_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    fake_bin.chmod(0o755)
    config = test_config.model_copy(
        update={
            "binaries": BinariesConfig(
                git=test_config.binaries.git,
                codex=test_config.binaries.codex,
                opencode=str(fake_bin),
            )
        }
    )

    calls: list[list[str]] = []
    outputs = [
        "opencode/big-pickle\nopencode/deepseek-v4.1-flash-free\nopencode/old-model-free\n",
        "opencode/big-pickle\nopencode/deepseek-v4.1-flash-free\nopencode/new-model-free\n",
    ]

    def fake_run(argv: list[str], **kwargs: object) -> SimpleNamespace:
        calls.append(argv)
        assert kwargs.get("shell") is False
        assert kwargs.get("stdin") is subprocess.DEVNULL
        return SimpleNamespace(returncode=0, stdout=outputs.pop(0), stderr="")

    monkeypatch.setattr("orchestra_platform.catalog.subprocess.run", fake_run)

    first = sync_opencode_models(config, state_store)
    assert first["added"] == 3
    assert first["retired"] == 0
    assert calls[0] == [str(fake_bin), "models", "--standalone"]

    second = sync_opencode_models(config, state_store)
    assert second["added"] == 1
    assert second["updated"] == 2
    assert second["retired"] == 1

    healthy = state_store.list_models(worker=WorkerName.OPENCODE, free_only=True, healthy_only=True)
    assert [m.model_id for m in healthy] == [
        "opencode/big-pickle",
        "opencode/deepseek-v4.1-flash-free",
        "opencode/new-model-free",
    ]
    all_models = state_store.list_models(
        worker=WorkerName.OPENCODE, free_only=False, healthy_only=False
    )
    retired_row = next(m for m in all_models if m.model_id == "opencode/old-model-free")
    assert retired_row.is_available is False


def test_sync_codex_and_cooldown_filtering(
    tmp_path: Path,
    test_config: OrchestraConfig,
    state_store: StateStore,
) -> None:
    cache_file = tmp_path / "models_cache.json"
    cache_file.write_text(
        json.dumps(
            {
                "models": [
                    {
                        "slug": "gpt-6-luna",
                        "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}],
                    },
                    {
                        "slug": "gpt-reserve",
                        "supported_reasoning_levels": [{"effort": "medium"}],
                    },
                ]
            }
        ),
        encoding="utf-8",
    )

    summary = sync_codex_models(test_config, state_store, cache_path=cache_file)
    assert summary["added"] == 2

    listing = list_catalog_models(
        state_store,
        worker=WorkerName.CODEX,
        free_only=False,
        healthy_only=True,
    )
    assert listing["count"] == 2
    assert listing["models"][0]["model_id"] == "gpt-6-luna"

    # Cooldown hides the model from healthy_only queries until expired.
    cooldown_until = apply_rate_limit_cooldown(
        test_config, state_store, WorkerName.CODEX, "gpt-6-luna"
    )
    assert cooldown_until is not None
    healthy_after = list_catalog_models(
        state_store,
        worker=WorkerName.CODEX,
        free_only=False,
        healthy_only=True,
    )
    assert [m["model_id"] for m in healthy_after["models"]] == ["gpt-reserve"]

    # Expired cooldown becomes healthy again.
    expired = (datetime.now(UTC) - timedelta(minutes=1)).isoformat()
    state_store.set_model_cooldown(WorkerName.CODEX, "gpt-6-luna", expired)
    healthy_restored = list_catalog_models(
        state_store,
        worker=WorkerName.CODEX,
        free_only=False,
        healthy_only=True,
    )
    assert [m["model_id"] for m in healthy_restored["models"]] == ["gpt-6-luna", "gpt-reserve"]


def test_sync_model_catalog_all_tolerates_single_worker_failure(
    tmp_path: Path,
    test_config: OrchestraConfig,
    state_store: StateStore,
) -> None:
    cache_file = tmp_path / "models_cache.json"
    cache_file.write_text(
        json.dumps({"models": [{"slug": "gpt-6-luna", "supported_reasoning_levels": []}]}),
        encoding="utf-8",
    )
    config = test_config.model_copy(
        update={
            "binaries": BinariesConfig(
                git=test_config.binaries.git,
                codex=test_config.binaries.codex,
                opencode=str(tmp_path / "missing-opencode"),
            )
        }
    )

    result = sync_model_catalog(config, state_store, worker="all", codex_cache_path=cache_file)
    assert "codex" in result["workers"]
    assert "opencode" in result["errors"]
    assert result["errors"]["opencode"]["error_code"] == "CATALOG_SYNC_FAILED"


def test_sync_free_models_cli_codex_json(
    tmp_path: Path,
    temp_git_repo: Path,
) -> None:
    import sys

    script_path = Path(__file__).resolve().parents[2] / "scripts" / "sync_free_models.py"
    data_dir = tmp_path / "cli_data"
    cfg_file = tmp_path / "config.toml"
    cfg_file.write_text(
        f'[runtime]\ndata_dir = "{data_dir}"\n'
        f'[security]\nallowed_repo_roots = ["{temp_git_repo.parent}"]\n',
        encoding="utf-8",
    )
    cache_file = tmp_path / "codex_cache.json"
    cache_file.write_text(
        json.dumps(
            {
                "models": [
                    {
                        "slug": "gpt-6-luna",
                        "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}],
                    }
                ]
            }
        ),
        encoding="utf-8",
    )

    proc = subprocess.run(
        [
            sys.executable,
            str(script_path),
            "--config",
            str(cfg_file),
            "--worker",
            "codex",
            "--codex-cache",
            str(cache_file),
            "--json",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr
    captured = json.loads(proc.stdout)
    assert captured["workers"]["codex"]["added"] == 1
    assert captured["workers"]["codex"]["model_ids"] == ["gpt-6-luna"]
