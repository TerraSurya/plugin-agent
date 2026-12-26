"""Unit tests for SQLite WAL StateStore, concurrency gates, and model catalog."""

from __future__ import annotations

import asyncio
from datetime import UTC, datetime, timedelta
from pathlib import Path

import pytest

from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import (
    ModelCatalogRecord,
    OrchestraError,
    TaskRecord,
    TaskStatus,
    WorkerName,
    WorktreeRecord,
    WorktreeStatus,
)


def _make_worktree(wt_id: str, path: Path) -> WorktreeRecord:
    return WorktreeRecord(
        worktree_id=wt_id,
        repo_path=str(path.parent),
        worktree_path=str(path),
        branch_name=f"orchestra/{wt_id}",
        base_ref="HEAD",
        base_commit_sha="deadbeef",
        status=WorktreeStatus.IDLE,
        created_at=utc_now_iso(),
    )


def _make_task(
    task_id: str,
    wt_id: str,
    *,
    worker: WorkerName = WorkerName.CODEX,
    idempotency_key: str | None = None,
) -> TaskRecord:
    return TaskRecord(
        task_id=task_id,
        idempotency_key=idempotency_key,
        worktree_id=wt_id,
        worker=worker,
        worker_options={"sandbox": "workspace-write"},
        prompt_sha256="abc123",
        status=TaskStatus.PREPARING,
        run_dir=f"/tmp/runs/{task_id}",
        created_at=utc_now_iso(),
    )


def test_sqlite_wal_mode_enabled(state_store: StateStore) -> None:
    with state_store.connect() as conn:
        mode = conn.execute("PRAGMA journal_mode;").fetchone()[0]
    assert mode.lower() == "wal"


def test_worktree_mutex_and_sequential_reuse(state_store: StateStore, tmp_path: Path) -> None:
    wt = state_store.register_worktree(_make_worktree("wt_1", tmp_path / "wt1"))
    t1, dedup = state_store.create_task_and_acquire_slot(
        _make_task("tsk_1", wt.worktree_id),
        max_concurrent_tasks=3,
    )
    assert dedup is False
    assert t1.status == TaskStatus.PREPARING

    # Second concurrent task on the same worktree must be rejected.
    with pytest.raises(OrchestraError) as exc_info:
        state_store.create_task_and_acquire_slot(
            _make_task("tsk_2", wt.worktree_id),
            max_concurrent_tasks=3,
        )
    assert exc_info.value.code == "WORKTREE_BUSY"

    # Once tsk_1 finishes, worktree lock is released and reusable sequentially.
    state_store.transition_task("tsk_1", TaskStatus.RUNNING, pid=1001, pgid=1001)
    state_store.transition_task("tsk_1", TaskStatus.SUCCEEDED, exit_code=0)

    t2, _ = state_store.create_task_and_acquire_slot(
        _make_task("tsk_2", wt.worktree_id, worker=WorkerName.OPENCODE),
        max_concurrent_tasks=3,
    )
    assert t2.task_id == "tsk_2"
    events = state_store.get_task_events("tsk_1")
    assert [e.to_status for e in events] == [
        TaskStatus.PREPARING,
        TaskStatus.RUNNING,
        TaskStatus.SUCCEEDED,
    ]


def test_concurrency_limit_and_idempotency(state_store: StateStore, tmp_path: Path) -> None:
    for i in range(1, 4):
        state_store.register_worktree(_make_worktree(f"wt_{i}", tmp_path / f"wt{i}"))

    t1, _ = state_store.create_task_and_acquire_slot(
        _make_task("tsk_1", "wt_1", idempotency_key="idem-1"),
        max_concurrent_tasks=2,
    )
    # Same idempotency key returns existing task cleanly even at limit.
    dup, was_dedup = state_store.create_task_and_acquire_slot(
        _make_task("tsk_dup", "wt_1", idempotency_key="idem-1"),
        max_concurrent_tasks=2,
    )
    assert was_dedup is True
    assert dup.task_id == t1.task_id

    state_store.create_task_and_acquire_slot(_make_task("tsk_2", "wt_2"), max_concurrent_tasks=2)
    with pytest.raises(OrchestraError) as exc_info:
        state_store.create_task_and_acquire_slot(
            _make_task("tsk_3", "wt_3"),
            max_concurrent_tasks=2,
        )
    assert exc_info.value.code == "CONCURRENCY_LIMIT_REACHED"


async def test_concurrent_wal_stress_no_database_locked(
    state_store: StateStore,
    tmp_path: Path,
) -> None:
    for i in range(20):
        state_store.register_worktree(_make_worktree(f"wt_{i}", tmp_path / f"wt_{i}"))

    async def _worker_cycle(idx: int) -> str:
        task, _ = await asyncio.to_thread(
            state_store.create_task_and_acquire_slot,
            _make_task(f"tsk_{idx}", f"wt_{idx}"),
            max_concurrent_tasks=20,
        )
        await asyncio.to_thread(
            state_store.transition_task,
            task.task_id,
            TaskStatus.RUNNING,
            pid=2000 + idx,
        )
        await asyncio.to_thread(
            state_store.transition_task,
            task.task_id,
            TaskStatus.SUCCEEDED,
            exit_code=0,
        )
        return task.task_id

    results = await asyncio.gather(*(_worker_cycle(i) for i in range(20)))
    assert len(results) == 20
    assert len(state_store.list_tasks(statuses=[TaskStatus.SUCCEEDED])) == 20


def test_model_catalog_upsert_cooldown_and_retire(state_store: StateStore) -> None:
    now = utc_now_iso()
    stats = state_store.upsert_models(
        WorkerName.OPENCODE,
        [
            ModelCatalogRecord(
                worker=WorkerName.OPENCODE,
                model_id="opencode/deepseek-v4.1-flash-free",
                provider="opencode",
                is_free=True,
                last_synced_at=now,
            ),
            ModelCatalogRecord(
                worker=WorkerName.OPENCODE,
                model_id="opencode/big-pickle",
                provider="opencode",
                is_free=True,
                last_synced_at=now,
            ),
        ],
    )
    assert stats == {"added": 2, "updated": 0, "retired": 0, "total": 2}

    future_cd = (datetime.now(UTC) + timedelta(minutes=30)).isoformat()
    state_store.set_model_cooldown(WorkerName.OPENCODE, "opencode/big-pickle", future_cd)
    healthy = state_store.list_models(worker=WorkerName.OPENCODE, free_only=True, healthy_only=True)
    assert [m.model_id for m in healthy] == ["opencode/deepseek-v4.1-flash-free"]

    # Subsequent sync removes big-pickle -> marked unavailable automatically.
    stats2 = state_store.upsert_models(
        WorkerName.OPENCODE,
        [
            ModelCatalogRecord(
                worker=WorkerName.OPENCODE,
                model_id="opencode/deepseek-v4.1-flash-free",
                provider="opencode",
                is_free=True,
                last_synced_at=utc_now_iso(),
            )
        ],
    )
    assert stats2["retired"] == 1
