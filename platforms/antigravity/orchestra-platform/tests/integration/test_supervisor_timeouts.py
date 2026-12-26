"""Integration tests for ProcessSupervisor, timeouts, 50MB bounding, and crash recovery."""

from __future__ import annotations

import asyncio
import json
import os
import stat
import sys
import time
from datetime import UTC, datetime, timedelta
from pathlib import Path

import pytest

from orchestra_platform.adapters import build_default_adapters
from orchestra_platform.config import BinariesConfig, OrchestraConfig, RuntimeConfig, SecurityConfig
from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import (
    ModelCatalogRecord,
    OrchestraError,
    TaskRecord,
    TaskStatus,
    WorkerName,
)
from orchestra_platform.supervisor import ProcessSupervisor, is_process_alive
from orchestra_platform.worktree import WorktreeManager

_FAKE_WORKER_SCRIPT = Path(__file__).resolve().parents[1] / "fixtures" / "fake_worker.py"


def _make_fake_binary(tmp_path: Path, name: str) -> Path:
    launcher = tmp_path / f"fake-{name}"
    launcher.write_text(
        f'#!/bin/sh\nexec "{sys.executable}" "{_FAKE_WORKER_SCRIPT}" "$@"\n',
        encoding="utf-8",
    )
    launcher.chmod(launcher.stat().st_mode | stat.S_IXUSR)
    return launcher


@pytest.fixture()
def supervisor_config(tmp_path: Path, temp_git_repo: Path) -> OrchestraConfig:
    fake_bin = _make_fake_binary(tmp_path, "worker")
    return OrchestraConfig(
        runtime=RuntimeConfig(
            data_dir=tmp_path / "data",
            max_concurrent_tasks=3,
            worktree_ttl_hours=24,
            run_log_ttl_hours=24,
        ),
        security=SecurityConfig(
            allowed_repo_roots=[temp_git_repo.parent],
            max_output_chars=2000,
        ),
        binaries=BinariesConfig(
            git="git",
            codex=str(fake_bin),
            opencode=str(fake_bin),
        ),
    )


@pytest.fixture()
def supervisor_store(supervisor_config: OrchestraConfig) -> StateStore:
    store = StateStore(supervisor_config.db_path)
    store.initialize()
    return store


@pytest.fixture()
def supervisor(
    supervisor_config: OrchestraConfig,
    supervisor_store: StateStore,
) -> ProcessSupervisor:
    wt_mgr = WorktreeManager(supervisor_config, supervisor_store)
    adapters = build_default_adapters(supervisor_config)
    return ProcessSupervisor(supervisor_config, supervisor_store, wt_mgr, adapters)


async def _wait_for_file(path: Path, timeout_sec: float = 5.0) -> str:
    deadline = time.monotonic() + timeout_sec
    while time.monotonic() < deadline:
        if path.exists():
            text = path.read_text(encoding="utf-8")
            if text.strip():
                return text
        await asyncio.sleep(0.02)
    raise AssertionError(f"Timed out waiting for file: {path}")


async def test_normal_edit_and_exit_for_codex_and_opencode(
    supervisor: ProcessSupervisor,
    supervisor_store: StateStore,
    temp_git_repo: Path,
) -> None:
    codex_task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.CODEX,
        "FAKE_MODE:normal_edit Edit file in worktree",
        worker_options={"sandbox": "workspace-write", "reasoning_effort": "low"},
    )
    assert codex_task.status == TaskStatus.RUNNING
    assert codex_task.pid is not None
    assert codex_task.proc_start_ticks is not None

    wait_res = await supervisor.wait_for_tasks([codex_task.task_id], wait_seconds=10)
    assert wait_res["all_terminal"] is True
    assert wait_res["tasks"][0]["status"] == "SUCCEEDED"

    wt = supervisor_store.get_worktree(codex_task.worktree_id)
    assert wt is not None
    assert wt.active_task_id is None
    assert (Path(wt.worktree_path) / "worker_output.txt").read_text(encoding="utf-8") == (
        "edited by fake worker\n"
    )

    inspected = supervisor.inspect_task(codex_task.task_id, stream="parsed")
    assert inspected["final_message"] == "Edited worker_output.txt successfully."
    assert (Path(codex_task.run_dir) / "prompt.md").exists()
    assert (Path(codex_task.run_dir) / "result.json").exists()

    oc_task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.OPENCODE,
        "FAKE_MODE:normal_edit Edit via opencode",
        model="opencode/deepseek-v4.1-flash-free",
        worker_options={"agent": "build"},
    )
    oc_wait = await supervisor.wait_for_tasks([oc_task.task_id], wait_seconds=10)
    assert oc_wait["tasks"][0]["status"] == "SUCCEEDED"
    assert (Path(oc_task.run_dir) / "opencode.json").exists()


async def test_stdin_hang_protection_receives_immediate_eof(
    supervisor: ProcessSupervisor,
    temp_git_repo: Path,
) -> None:
    t0 = time.monotonic()
    task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.CODEX,
        "FAKE_MODE:stdin_eof Read stdin until EOF",
        timeout_sec=10,
    )
    wait_res = await supervisor.wait_for_tasks([task.task_id], wait_seconds=10)
    elapsed = time.monotonic() - t0

    assert elapsed < 5.0
    assert wait_res["tasks"][0]["status"] == "SUCCEEDED"
    inspected = supervisor.inspect_task(task.task_id, stream="parsed")
    assert "stdin_eof_ok len=0" in inspected["final_message"]


async def test_grandchild_sleep_killed_on_cancel_with_sigterm_trap_under_6s(
    supervisor: ProcessSupervisor,
    temp_git_repo: Path,
    tmp_path: Path,
) -> None:
    pid_file = tmp_path / "cancel_pids.json"
    task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.CODEX,
        f"FAKE_MODE:grandchild_sleep FAKE_TRAP_SIGTERM FAKE_PID_FILE:{pid_file}",
        timeout_sec=30,
    )
    pid_info = json.loads(await _wait_for_file(pid_file))
    worker_pid = int(pid_info["pid"])
    grandchild_pid = int(pid_info["grandchild_pid"])
    assert is_process_alive(worker_pid)
    assert is_process_alive(grandchild_pid)

    t0 = time.monotonic()
    cancel_res = await supervisor.cancel_task(task.task_id, reason="User aborted")
    elapsed = time.monotonic() - t0

    assert elapsed < 6.0
    assert cancel_res["status"] == "CANCELLED"
    assert cancel_res["process_terminated"] is True

    # Allow kernel a moment to clean up grandchild in killed process group.
    deadline = time.monotonic() + 0.5
    while time.monotonic() < deadline and is_process_alive(grandchild_pid):
        await asyncio.sleep(0.02)

    assert not is_process_alive(worker_pid)
    assert not is_process_alive(grandchild_pid)


async def test_grandchild_sleep_killed_on_timeout(
    supervisor: ProcessSupervisor,
    supervisor_store: StateStore,
    temp_git_repo: Path,
    tmp_path: Path,
) -> None:
    pid_file = tmp_path / "timeout_pids.json"
    task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.CODEX,
        f"FAKE_MODE:grandchild_sleep FAKE_PID_FILE:{pid_file}",
        timeout_sec=1,
    )
    pid_info = json.loads(await _wait_for_file(pid_file))
    worker_pid = int(pid_info["pid"])
    grandchild_pid = int(pid_info["grandchild_pid"])
    assert is_process_alive(grandchild_pid)

    wait_res = await supervisor.wait_for_tasks([task.task_id], wait_seconds=10)
    assert wait_res["tasks"][0]["status"] == "TIMED_OUT"
    assert wait_res["tasks"][0]["error_code"] == "WORKER_TIMED_OUT"

    wt = supervisor_store.get_worktree(task.worktree_id)
    assert wt is not None
    assert wt.active_task_id is None

    deadline = time.monotonic() + 0.5
    while time.monotonic() < deadline and is_process_alive(grandchild_pid):
        await asyncio.sleep(0.02)

    assert not is_process_alive(worker_pid)
    assert not is_process_alive(grandchild_pid)


async def test_50mb_stdout_bounded_without_parent_leak_and_redacts_secrets(
    supervisor: ProcessSupervisor,
    supervisor_config: OrchestraConfig,
    temp_git_repo: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.CODEX,
        "FAKE_MODE:stdout_50mb Emit 50MB stdout",
        timeout_sec=30,
    )
    wait_res = await supervisor.wait_for_tasks([task.task_id], wait_seconds=25)
    assert wait_res["tasks"][0]["status"] == "SUCCEEDED"

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == ""

    stdout_file = Path(task.run_dir) / "stdout.log"
    assert stdout_file.stat().st_size > 50 * 1024 * 1024

    parsed = supervisor.inspect_task(task.task_id, stream="parsed")
    assert "50MB stream completed" in parsed["final_message"]
    assert "sk-testsecret1234567890abcdef" not in parsed["final_message"]
    assert "sk-[REDACTED]" in parsed["final_message"]
    assert len(parsed["final_message"]) <= supervisor_config.security.max_output_chars

    tail = supervisor.inspect_task(task.task_id, stream="stdout", tail_lines=10)
    assert tail["truncated"] is True
    assert len(tail["log_excerpt"]) <= supervisor_config.security.max_output_chars
    assert "sk-testsecret1234567890abcdef" not in tail["log_excerpt"]
    assert "sk-[REDACTED]" in tail["log_excerpt"]


async def test_rate_limit_429_applies_model_cooldown(
    supervisor: ProcessSupervisor,
    supervisor_store: StateStore,
    temp_git_repo: Path,
) -> None:
    now = utc_now_iso()
    supervisor_store.upsert_models(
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

    task = await supervisor.dispatch_task(
        temp_git_repo,
        WorkerName.OPENCODE,
        "FAKE_MODE:rate_limit_429 Trigger 429",
        model="opencode/deepseek-v4.1-flash-free",
    )
    wait_res = await supervisor.wait_for_tasks([task.task_id], wait_seconds=10)
    assert wait_res["tasks"][0]["status"] == "FAILED"
    assert wait_res["tasks"][0]["error_code"] == "WORKER_RATE_LIMITED"

    healthy_models = supervisor_store.list_models(
        worker=WorkerName.OPENCODE,
        free_only=True,
        healthy_only=True,
    )
    assert [m.model_id for m in healthy_models] == ["opencode/big-pickle"]


async def test_crash_recovery_and_pid_reuse_guard(
    supervisor_config: OrchestraConfig,
    supervisor_store: StateStore,
    temp_git_repo: Path,
    tmp_path: Path,
) -> None:
    wt_mgr1 = WorktreeManager(supervisor_config, supervisor_store)
    adapters = build_default_adapters(supervisor_config)
    supervisor1 = ProcessSupervisor(supervisor_config, supervisor_store, wt_mgr1, adapters)

    pid_file = tmp_path / "crash_pid.json"
    release_file = tmp_path / "crash_release.flag"
    task = await supervisor1.dispatch_task(
        temp_git_repo,
        WorkerName.CODEX,
        f"FAKE_MODE:crash_recovery_hold FAKE_PID_FILE:{pid_file} FAKE_RELEASE_FILE:{release_file}",
        timeout_sec=30,
    )
    pid_info = json.loads(await _wait_for_file(pid_file))
    worker_pid = int(pid_info["pid"])
    assert is_process_alive(worker_pid, task.proc_start_ticks)

    # Simulate abrupt death of supervisor1 (watchers cancelled, DB & worker process remain).
    proc_ref = supervisor1._procs.get(task.task_id)
    await supervisor1.aclose()

    # Instance #2 boots against the same SQLite DB and reconciles while worker is still alive.
    wt_mgr2 = WorktreeManager(supervisor_config, supervisor_store)
    supervisor2 = ProcessSupervisor(supervisor_config, supervisor_store, wt_mgr2, adapters)
    reconciled_live = await supervisor2.reconcile_running_tasks()
    assert reconciled_live == []
    still_running = supervisor_store.get_task(task.task_id)
    assert still_running is not None
    assert still_running.status == TaskStatus.RUNNING

    # Allow worker to finish while supervisor1 is dead (no result.json written by supervisor1).
    release_file.write_text("go\n", encoding="utf-8")
    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline and is_process_alive(worker_pid, task.proc_start_ticks):
        await asyncio.sleep(0.02)
    assert not is_process_alive(worker_pid, task.proc_start_ticks)

    reconciled_dead = await supervisor2.reconcile_running_tasks()
    assert len(reconciled_dead) == 1
    assert reconciled_dead[0].task_id == task.task_id
    assert reconciled_dead[0].status == TaskStatus.LOST

    wt = supervisor_store.get_worktree(task.worktree_id)
    assert wt is not None
    assert wt.active_task_id is None

    inspected = supervisor2.inspect_task(task.task_id, stream="parsed")
    assert "crash recovery worker finished cleanly" in inspected["final_message"]

    if proc_ref is not None:
        proc_ref.wait(timeout=1.0)

    # Verify PID reuse guard: live current PID with mismatched proc_start_ticks is NOT killed.
    wt2 = await wt_mgr2.prepare_worktree(temp_git_repo, task_slug="pid-reuse")
    fake_run_dir = supervisor_config.runs_dir / "tsk_pid_reuse"
    fake_run_dir.mkdir(parents=True, exist_ok=True)
    reused_task = TaskRecord(
        task_id="tsk_pid_reuse",
        worktree_id=wt2.worktree_id,
        worker=WorkerName.CODEX,
        prompt_sha256="deadbeef",
        status=TaskStatus.PREPARING,
        timeout_sec=1,
        run_dir=str(fake_run_dir),
        created_at=utc_now_iso(),
    )
    supervisor_store.create_task_and_acquire_slot(reused_task, max_concurrent_tasks=3)
    supervisor_store.transition_task(
        reused_task.task_id,
        TaskStatus.RUNNING,
        pid=os.getpid(),
        pgid=os.getpgrp(),
        proc_start_ticks=999_999_999_999,
    )

    reconciled_reuse = await supervisor2.reconcile_running_tasks()
    assert any(
        t.task_id == "tsk_pid_reuse" and t.status == TaskStatus.LOST
        for t in reconciled_reuse
    )


async def test_gc_stale_artifacts_dry_run_and_apply(
    supervisor: ProcessSupervisor,
    supervisor_config: OrchestraConfig,
    supervisor_store: StateStore,
    temp_git_repo: Path,
) -> None:
    stale_run = supervisor_config.runs_dir / "tsk_stale_999"
    stale_run.mkdir(parents=True, exist_ok=True)
    (stale_run / "stdout.log").write_text("old log\n", encoding="utf-8")
    old_ts = (datetime.now(UTC) - timedelta(hours=72)).timestamp()
    os.utime(stale_run, (old_ts, old_ts))

    wt = await supervisor.worktree_manager.prepare_worktree(temp_git_repo, task_slug="stale-wt")
    os.utime(wt.worktree_path, (old_ts, old_ts))
    with supervisor_store.connect() as conn:
        old_iso = (datetime.now(UTC) - timedelta(hours=72)).isoformat()
        conn.execute(
            "UPDATE worktrees SET created_at = ? WHERE worktree_id = ?",
            (old_iso, wt.worktree_id),
        )

    dry_res = await supervisor.gc_stale_artifacts(dry_run=True)
    assert str(stale_run) in dry_res["expired_runs"]
    assert wt.worktree_id in dry_res["expired_worktrees"]
    assert stale_run.exists()
    assert Path(wt.worktree_path).exists()

    apply_res = await supervisor.gc_stale_artifacts(dry_run=False)
    assert apply_res["deleted_runs_count"] == 1
    assert apply_res["cleaned_worktrees_count"] == 1
    assert not stale_run.exists()
    assert not Path(wt.worktree_path).exists()


async def test_invalid_worker_options_rejected_cleanly(
    supervisor: ProcessSupervisor,
    temp_git_repo: Path,
) -> None:
    with pytest.raises(OrchestraError) as exc_info:
        await supervisor.dispatch_task(
            temp_git_repo,
            WorkerName.CODEX,
            "Invalid option test",
            worker_options={"agent": "plan"},
        )
    assert exc_info.value.code == "INVALID_WORKER_OPTIONS"
