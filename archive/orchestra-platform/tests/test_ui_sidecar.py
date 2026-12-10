"""Unit and HTTP integration tests for the Orchestra Aux Pane UI sidecar."""

from __future__ import annotations

import hashlib
import json
import subprocess
import threading
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

import pytest

from orchestra_platform.config import OrchestraConfig
from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import (
    ModelCatalogRecord,
    TaskRecord,
    TaskStatus,
    WorkerName,
    WorktreeRecord,
    WorktreeStatus,
)
from orchestra_platform.ui_sidecar import (
    OrchestraBoardProvider,
    create_sidecar_http_server,
    inject_sidecar_query_tokens,
)


def _git(repo: Path, *args: str) -> str:
    proc = subprocess.run(
        ["/usr/sbin/git", *args],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    )
    return proc.stdout.strip()


def _init_sample_repo(repo_path: Path) -> str:
    repo_path.mkdir(parents=True, exist_ok=True)
    _git(repo_path, "init")
    _git(repo_path, "config", "user.name", "Test User")
    _git(repo_path, "config", "user.email", "test@example.com")
    (repo_path / "README.md").write_text("# Demo Repo\n", encoding="utf-8")
    _git(repo_path, "add", "README.md")
    _git(repo_path, "commit", "-m", "initial")
    return _git(repo_path, "rev-parse", "HEAD")


_DIRECT_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def _http_get_json(url: str) -> tuple[int, dict[str, Any]]:
    try:
        with _DIRECT_OPENER.open(url, timeout=5.0) as resp:
            return resp.status, json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as err:
        return err.code, json.loads(err.read().decode("utf-8"))


def _http_get_text(url: str) -> tuple[int, str, str]:
    with _DIRECT_OPENER.open(url, timeout=5.0) as resp:
        return resp.status, resp.headers.get("Content-Type", ""), resp.read().decode("utf-8")


@pytest.fixture
def static_dir() -> Path:
    return (
        Path(__file__).resolve().parents[1]
        / "plugin"
        / "sidecars"
        / "orchestra_board"
    )


def test_inject_sidecar_query_tokens() -> None:
    html = '<script src="/preload.js"></script><link rel="stylesheet" href="/styles.css?v=1#top">'
    rendered = inject_sidecar_query_tokens(html, "tok-123", "conv-abc")
    assert 'src="/preload.js?token=tok-123&conversationId=conv-abc"' in rendered
    assert 'href="/styles.css?v=1&token=tok-123&conversationId=conv-abc#top"' in rendered
    assert inject_sidecar_query_tokens(html, None, None) == html


def test_ui_sidecar_missing_db_graceful_empty(tmp_path: Path, static_dir: Path) -> None:
    cfg = OrchestraConfig()
    cfg.runtime.data_dir = tmp_path / "empty-data"
    cfg.binaries.codex = "/nonexistent/codex"
    cfg.binaries.opencode = "/nonexistent/opencode"

    provider = OrchestraBoardProvider(cfg)
    server = create_sidecar_http_server(
        provider,
        static_dir=static_dir,
        host="127.0.0.1",
        port=0,
    )
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        code, ctype, html = _http_get_text(f"http://127.0.0.1:{port}/?token=abc&conversationId=cid1")
        assert code == 200
        assert "text/html" in ctype
        assert "/preload.js?token=abc&conversationId=cid1" in html
        assert "/app.js?token=abc&conversationId=cid1" in html

        code, ctype, js_body = _http_get_text(f"http://127.0.0.1:{port}/app.js")
        assert code == 200
        assert "javascript" in ctype
        assert "/api/orchestra" in js_body

        status, snap = _http_get_json(f"http://127.0.0.1:{port}/api/orchestra")
        assert status == 200
        assert snap["db_ready"] is False
        assert snap["tasks"] == []
        assert snap["worktrees"] == []
        assert snap["events"] == []
        assert snap["models"] == []
    finally:
        server.shutdown()
        server.server_close()


def test_ui_sidecar_snapshot_etag_task_detail_and_diff(tmp_path: Path, static_dir: Path) -> None:
    data_dir = tmp_path / "data"
    repo_a = tmp_path / "repo-alpha"
    repo_b = tmp_path / "repo-beta"
    base_sha = _init_sample_repo(repo_a)
    base_sha_b = _init_sample_repo(repo_b)

    wt_dir = data_dir / "worktrees" / "wt_alpha_1"
    _git(repo_a, "worktree", "add", "-b", "orchestra/demo-wt_alpha_1", str(wt_dir), "HEAD")
    (wt_dir / "README.md").write_text("# Demo Repo\nUpdated line\n", encoding="utf-8")

    cfg = OrchestraConfig()
    cfg.runtime.data_dir = data_dir
    cfg.security.allowed_repo_roots = [tmp_path]
    cfg.binaries.codex = "/nonexistent/codex"
    cfg.binaries.opencode = "/nonexistent/opencode"

    store = StateStore(cfg.db_path)
    store.initialize()

    now = utc_now_iso()
    store.register_worktree(
        WorktreeRecord(
            worktree_id="wt_alpha_1",
            repo_path=str(repo_a),
            worktree_path=str(wt_dir),
            branch_name="orchestra/demo-wt_alpha_1",
            base_ref="HEAD",
            base_commit_sha=base_sha,
            status=WorktreeStatus.IDLE,
            detected_stacks=["python"],
            created_at=now,
        )
    )
    store.register_worktree(
        WorktreeRecord(
            worktree_id="wt_beta_1",
            repo_path=str(repo_b),
            worktree_path=str(repo_b),
            branch_name="orchestra/other-wt_beta_1",
            base_ref="HEAD",
            base_commit_sha=base_sha_b,
            status=WorktreeStatus.IDLE,
            detected_stacks=[],
            created_at=now,
        )
    )

    run_dir = data_dir / "runs" / "tsk_demo_1"
    run_dir.mkdir(parents=True, exist_ok=True)
    (run_dir / "prompt.md").write_text(
        "Fix bug without leaking sk-secret1234567890abcdef",
        encoding="utf-8",
    )
    (run_dir / "stdout.log").write_text("stdout line 1\n", encoding="utf-8")
    (run_dir / "stderr.log").write_text("stderr clean\n", encoding="utf-8")
    (run_dir / "result.json").write_text(
        json.dumps(
            {
                "task_id": "tsk_demo_1",
                "final_message": "Done cleanly. Token ghp_abcdefghijklmnopqrstuvwxyz0123456789",
                "raw_metadata": {"session": "ok"},
            }
        ),
        encoding="utf-8",
    )

    task = TaskRecord(
        task_id="tsk_demo_1",
        worktree_id="wt_alpha_1",
        worker=WorkerName.CODEX,
        model="gpt-5.6-luna",
        worker_options={"sandbox": "workspace-write", "reasoning_effort": "medium"},
        read_only=False,
        prompt_sha256=hashlib.sha256(b"prompt").hexdigest(),
        status=TaskStatus.PREPARING,
        run_dir=str(run_dir),
        created_at=now,
    )
    store.create_task_and_acquire_slot(task, max_concurrent_tasks=3)
    store.transition_task("tsk_demo_1", TaskStatus.RUNNING, pid=999999, detail="Spawned codex")
    store.transition_task(
        "tsk_demo_1",
        TaskStatus.SUCCEEDED,
        exit_code=0,
        detail="Completed cleanly",
    )

    store.upsert_models(
        WorkerName.OPENCODE,
        [
            ModelCatalogRecord(
                worker=WorkerName.OPENCODE,
                model_id="opencode/big-pickle",
                provider="opencode",
                is_free=True,
                reasoning_levels=["medium"],
                is_available=True,
                last_synced_at=now,
            )
        ],
    )

    provider = OrchestraBoardProvider(cfg)
    server = create_sidecar_http_server(
        provider,
        static_dir=static_dir,
        host="127.0.0.1",
        port=0,
    )
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        status, snap = _http_get_json(f"http://127.0.0.1:{port}/api/orchestra?scope=all")
        assert status == 200
        assert snap["db_ready"] is True
        assert snap["counts"]["succeeded"] == 1
        assert len(snap["worktrees"]) == 2
        assert len(snap["events"]) == 3
        assert snap["models"][0]["model_id"] == "opencode/big-pickle"
        assert "ghp_" not in snap["tasks"][0]["summary"]
        assert "sk-secret" not in snap["tasks"][0]["prompt_preview"]

        # ETag unchanged check
        etag = snap["etag"]
        status, not_mod = _http_get_json(f"http://127.0.0.1:{port}/api/orchestra?etag={etag}")
        assert status == 200
        assert not_mod == {"unchanged": True, "etag": etag}

        # Workspace scope filter
        ws_uri = repo_a.as_uri()
        status, scoped = _http_get_json(
            f"http://127.0.0.1:{port}/api/orchestra?scope=workspace&workspaces={ws_uri}"
        )
        assert status == 200
        assert [w["worktree_id"] for w in scoped["worktrees"]] == ["wt_alpha_1"]

        # Task detail inspector
        status, detail = _http_get_json(
            f"http://127.0.0.1:{port}/api/orchestra/task?taskId=tsk_demo_1"
        )
        assert status == 200
        assert "sk-secret" not in detail["prompt"]
        assert "ghp_" not in detail["final_message"]
        assert "[REDACTED]" in detail["final_message"]
        assert "stdout line 1" in detail["stdout_tail"]
        assert len(detail["events"]) == 3

        # Worktree diff endpoints
        status, stat_diff = _http_get_json(
            f"http://127.0.0.1:{port}/api/orchestra/diff?worktreeId=wt_alpha_1&mode=stat"
        )
        assert status == 200
        assert any(f["path"] == "README.md" for f in stat_diff["files"])

        status, patch_diff = _http_get_json(
            f"http://127.0.0.1:{port}/api/orchestra/diff?worktreeId=wt_alpha_1&mode=patch"
        )
        assert status == 200
        assert "+Updated line" in (patch_diff["patch"] or "")

        status, conflict_diff = _http_get_json(
            f"http://127.0.0.1:{port}/api/orchestra/diff?worktreeId=wt_alpha_1&mode=conflict_check"
        )
        assert status == 200
        assert conflict_diff["has_conflicts"] is False

        # Unknown task returns 404 JSON
        status, missing = _http_get_json(
            f"http://127.0.0.1:{port}/api/orchestra/task?taskId=does-not-exist"
        )
        assert status == 404
        assert missing["error_code"] == "TASK_NOT_FOUND"
    finally:
        server.shutdown()
        server.server_close()
