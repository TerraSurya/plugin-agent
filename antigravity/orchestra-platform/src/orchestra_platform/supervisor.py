"""Async process supervisor, Linux /proc guard, crash recovery, and TTL GC."""

from __future__ import annotations

import asyncio
import hashlib
import json
import os
import shutil
import signal
import subprocess
import uuid
from collections.abc import Mapping, Sequence
from contextlib import suppress
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any, Literal

from orchestra_platform.adapters import WorkerAdapter, build_default_adapters
from orchestra_platform.adapters.base import ParsedWorkerOutput
from orchestra_platform.config import OrchestraConfig, ensure_data_dirs
from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import (
    TERMINAL_TASK_STATUSES,
    OrchestraError,
    TaskRecord,
    TaskStatus,
    WorkerName,
    WorktreeStatus,
)
from orchestra_platform.security import redact_secrets, truncate_output, validate_repo_path
from orchestra_platform.worktree import WorktreeManager

_MAX_PARSE_LOG_BYTES = 1_048_576
_PARSE_HEAD_BYTES = 65_536
_PARSE_TAIL_BYTES = 524_288
_DEFAULT_POLL_INTERVAL_SEC = 0.05
_MAX_WAIT_SECONDS = 25.0
_DEFAULT_KILL_GRACE_SECONDS = 5.0


def read_proc_stat(pid: int) -> tuple[str, int] | None:
    """Return `(state, starttime_ticks)` from Linux `/proc/<pid>/stat`, or `None`."""
    if pid <= 0:
        return None
    stat_path = Path(f"/proc/{pid}/stat")
    try:
        raw = stat_path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None

    rparen = raw.rfind(")")
    if rparen == -1:
        return None

    # Fields after `)` start at field 3 (`state`), so field 22 (`starttime`) is index 19.
    fields = raw[rparen + 1 :].split()
    if len(fields) <= 19:
        return None
    try:
        state = fields[0]
        start_ticks = int(fields[19])
    except ValueError:
        return None
    return state, start_ticks


def get_proc_start_ticks(pid: int) -> int | None:
    """Read Linux `/proc/<pid>/stat` field 22 (`starttime`) for PID reuse protection."""
    stat = read_proc_stat(pid)
    return stat[1] if stat is not None else None


def is_process_alive(pid: int | None, expected_start_ticks: int | None = None) -> bool:
    """Check whether `pid` is live (not zombie/dead) and matches `expected_start_ticks`."""
    if pid is None or pid <= 0:
        return False
    stat = read_proc_stat(pid)
    if stat is None:
        return False
    state, actual_ticks = stat
    if state in ("Z", "X"):
        return False
    return not (expected_start_ticks is not None and actual_ticks != expected_start_ticks)


async def kill_process_group(
    pid: int | None,
    pgid: int | None,
    expected_start_ticks: int | None,
    *,
    grace_seconds: float = _DEFAULT_KILL_GRACE_SECONDS,
) -> bool:
    """Send SIGTERM to a verified process group, wait up to `grace_seconds`, then SIGKILL."""
    if pid is None or not is_process_alive(pid, expected_start_ticks):
        return False

    target_pgid = pgid if (pgid is not None and pgid > 0) else pid
    try:
        os.killpg(target_pgid, signal.SIGTERM)
    except ProcessLookupError:
        return False
    except PermissionError:
        with suppress(ProcessLookupError, PermissionError):
            os.kill(pid, signal.SIGTERM)

    loop = asyncio.get_running_loop()
    deadline = loop.time() + max(0.0, grace_seconds)
    while loop.time() < deadline:
        if not is_process_alive(pid, expected_start_ticks):
            return True
        await asyncio.sleep(min(_DEFAULT_POLL_INTERVAL_SEC, max(0.0, deadline - loop.time())))

    if is_process_alive(pid, expected_start_ticks):
        with suppress(ProcessLookupError, PermissionError):
            os.killpg(target_pgid, signal.SIGKILL)
        kill_deadline = loop.time() + 0.5
        while loop.time() < kill_deadline and is_process_alive(pid, expected_start_ticks):
            await asyncio.sleep(0.02)

    return True


def _parse_iso_datetime(value: str | None) -> datetime | None:
    if not value:
        return None
    try:
        parsed = datetime.fromisoformat(value)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        return parsed.replace(tzinfo=UTC)
    return parsed.astimezone(UTC)


def _read_bounded_for_parse(path: Path) -> str:
    """Read a log file safely into memory without loading huge 50MB+ streams whole."""
    if not path.exists():
        return ""
    try:
        size = path.stat().st_size
    except OSError:
        return ""

    if size <= _MAX_PARSE_LOG_BYTES:
        return path.read_text(encoding="utf-8", errors="replace")

    with path.open("rb") as handle:
        head_bytes = handle.read(_PARSE_HEAD_BYTES)
        tail_offset = max(_PARSE_HEAD_BYTES, size - _PARSE_TAIL_BYTES)
        handle.seek(tail_offset)
        tail_bytes = handle.read(_PARSE_TAIL_BYTES)

    # Align tail to the next newline boundary so JSONL lines are not split mid-object.
    newline_idx = tail_bytes.find(b"\n")
    if newline_idx != -1 and newline_idx + 1 < len(tail_bytes):
        tail_bytes = tail_bytes[newline_idx + 1 :]

    head_text = head_bytes.decode("utf-8", errors="replace")
    tail_text = tail_bytes.decode("utf-8", errors="replace")
    omitted = max(0, size - len(head_bytes) - len(tail_bytes))
    return f"{head_text}\n... [TRUNCATED {omitted} bytes] ...\n{tail_text}"


def _truncate_tail_chars(text: str, max_chars: int) -> tuple[str, bool]:
    """Keep the trailing `max_chars` of a log tail so newest lines are preserved."""
    if len(text) <= max_chars:
        return text, False
    notice = f"... [TRUNCATED: {len(text) - max_chars} chars omitted] ...\n\n"
    keep = max(0, max_chars - len(notice))
    if keep == 0:
        return text[-max_chars:], True
    return notice + text[-keep:], True


def _read_tail_lines(path: Path, tail_lines: int, max_chars: int) -> tuple[str, bool]:
    """Read the last `tail_lines` lines from disk efficiently, bounded and redacted."""
    if not path.exists():
        return "", False
    try:
        size = path.stat().st_size
    except OSError:
        return "", False

    if size == 0:
        return "", False

    max_read_bytes = max(max_chars * 4, 262_144)
    chunk_size = 65_536
    collected = bytearray()
    offset = size
    read_bytes = 0
    truncated_by_tail = False

    with path.open("rb") as handle:
        while offset > 0 and read_bytes < max_read_bytes:
            step = min(chunk_size, offset, max_read_bytes - read_bytes)
            offset -= step
            handle.seek(offset)
            chunk = handle.read(step)
            collected[:0] = chunk
            read_bytes += len(chunk)
            if collected.count(b"\n") >= tail_lines + 1:
                break

    if offset > 0:
        truncated_by_tail = True

    decoded = bytes(collected).decode("utf-8", errors="replace")
    lines = decoded.splitlines()
    if len(lines) > tail_lines:
        lines = lines[-tail_lines:]
        truncated_by_tail = True

    joined = redact_secrets("\n".join(lines))
    bounded, truncated_by_chars = _truncate_tail_chars(joined, max_chars)
    return bounded, (truncated_by_tail or truncated_by_chars)


def _write_result_json(run_dir: Path, payload: dict[str, Any]) -> Path:
    """Atomically persist `result.json` inside `run_dir`."""
    run_dir.mkdir(parents=True, exist_ok=True)
    result_path = run_dir / "result.json"
    tmp_path = run_dir / f".result.{uuid.uuid4().hex[:8]}.tmp"
    tmp_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp_path, result_path)
    return result_path


def _read_result_json(run_dir: Path) -> dict[str, Any] | None:
    """Load `result.json` from `run_dir` if it exists and is valid JSON."""
    result_path = run_dir / "result.json"
    if not result_path.exists():
        return None
    try:
        loaded = json.loads(result_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    return loaded if isinstance(loaded, dict) else None


def _compute_duration_sec(task: TaskRecord) -> float | None:
    start = _parse_iso_datetime(task.started_at or task.created_at)
    if start is None:
        return None
    end = _parse_iso_datetime(task.finished_at) or datetime.now(UTC)
    return round(max(0.0, (end - start).total_seconds()), 3)


class ProcessSupervisor:
    """Dispatches, monitors, cancels, recovers, and garbage-collects worker processes."""

    def __init__(
        self,
        config: OrchestraConfig,
        store: StateStore,
        worktree_manager: WorktreeManager,
        adapters: Mapping[WorkerName, WorkerAdapter] | None = None,
    ) -> None:
        self.config = config
        self.store = store
        self.worktree_manager = worktree_manager
        self.adapters: dict[WorkerName, WorkerAdapter] = (
            dict(adapters) if adapters is not None else build_default_adapters(config)
        )
        self._watchers: dict[str, asyncio.Task[None]] = {}
        self._procs: dict[str, subprocess.Popen[bytes]] = {}
        self._cancelling: set[str] = set()
        ensure_data_dirs(config)

    async def aclose(self) -> None:
        """Cancel active in-process watcher tasks cleanly on supervisor shutdown."""
        watchers = list(self._watchers.values())
        for watcher in watchers:
            watcher.cancel()
        for watcher in watchers:
            with suppress(asyncio.CancelledError):
                await watcher

    def _get_adapter(self, worker: WorkerName | str) -> tuple[WorkerName, WorkerAdapter]:
        try:
            worker_enum = worker if isinstance(worker, WorkerName) else WorkerName(worker)
        except ValueError as exc:
            raise OrchestraError(
                "INVALID_WORKER",
                f"Unsupported worker '{worker}'. Expected 'codex' or 'opencode'.",
            ) from exc

        adapter = self.adapters.get(worker_enum)
        if adapter is None:
            raise OrchestraError(
                "INVALID_WORKER",
                f"No adapter configured for worker '{worker_enum.value}'.",
            )
        return worker_enum, adapter

    def _find_by_idempotency_key(self, idempotency_key: str) -> TaskRecord | None:
        with self.store.connect() as conn:
            row = conn.execute(
                "SELECT task_id FROM tasks WHERE idempotency_key = ?",
                (idempotency_key,),
            ).fetchone()
        if row is None:
            return None
        return self.store.get_task(str(row["task_id"]))

    def _apply_rate_limit_cooldown(
        self,
        worker: WorkerName,
        model: str | None,
        parsed: ParsedWorkerOutput,
    ) -> None:
        if not model:
            return
        if not (parsed.is_rate_limited or parsed.error_code == "WORKER_RATE_LIMITED"):
            return
        minutes = self.config.workers.opencode.rate_limit_cooldown_minutes
        cooldown_until = (datetime.now(UTC) + timedelta(minutes=minutes)).isoformat()
        self.store.set_model_cooldown(worker, model, cooldown_until)

    def _build_result_payload(
        self,
        *,
        task_id: str,
        status: TaskStatus,
        worker: WorkerName,
        model: str | None,
        exit_code: int | None,
        parsed: ParsedWorkerOutput,
        error_code: str | None,
        error_summary: str | None,
    ) -> dict[str, Any]:
        bounded_message, msg_truncated = truncate_output(
            redact_secrets(parsed.final_message),
            self.config.security.max_output_chars,
        )
        bounded_summary = redact_secrets(error_summary) if error_summary else None
        return {
            "task_id": task_id,
            "status": status.value,
            "worker": worker.value,
            "model": model,
            "exit_code": exit_code,
            "final_message": bounded_message,
            "final_message_truncated": msg_truncated,
            "error_code": error_code,
            "error_summary": bounded_summary,
            "is_rate_limited": parsed.is_rate_limited,
            "is_auth_error": parsed.is_auth_error,
            "is_model_unavailable": parsed.is_model_unavailable,
            "events_count": parsed.events_count,
            "raw_metadata": parsed.raw_metadata,
            "finished_at": utc_now_iso(),
        }

    def _finalize_from_logs(
        self,
        task: TaskRecord,
        *,
        exit_code: int | None,
        override_status: TaskStatus | None = None,
        override_error_code: str | None = None,
        override_error_summary: str | None = None,
        detail: str | None = None,
    ) -> TaskRecord:
        latest = self.store.get_task(task.task_id)
        if latest is None or latest.status in TERMINAL_TASK_STATUSES:
            return latest or task

        run_dir = Path(task.run_dir)
        stdout_text = _read_bounded_for_parse(run_dir / "stdout.log")
        stderr_text = _read_bounded_for_parse(run_dir / "stderr.log")
        _, adapter = self._get_adapter(task.worker)
        parsed = adapter.parse_output(stdout_text, stderr_text, exit_code=exit_code)
        self._apply_rate_limit_cooldown(task.worker, task.model, parsed)

        if override_status is not None:
            target_status = override_status
        elif exit_code == 0 and parsed.error_code is None:
            target_status = TaskStatus.SUCCEEDED
        else:
            target_status = TaskStatus.FAILED

        error_code = override_error_code or parsed.error_code
        error_summary = override_error_summary or parsed.error_summary

        payload = self._build_result_payload(
            task_id=task.task_id,
            status=target_status,
            worker=task.worker,
            model=task.model,
            exit_code=exit_code,
            parsed=parsed,
            error_code=error_code,
            error_summary=error_summary,
        )
        _write_result_json(run_dir, payload)

        try:
            return self.store.transition_task(
                task.task_id,
                target_status,
                exit_code=exit_code,
                error_code=error_code,
                error_summary=redact_secrets(error_summary) if error_summary else None,
                detail=detail or f"Finalized as {target_status.value}",
            )
        except OrchestraError:
            current = self.store.get_task(task.task_id)
            return current or task

    async def _watch_process(
        self,
        task_id: str,
        proc: subprocess.Popen[bytes],
        timeout_sec: int,
    ) -> None:
        loop = asyncio.get_running_loop()
        deadline = loop.time() + timeout_sec
        try:
            while True:
                if task_id in self._cancelling:
                    return

                exit_code = proc.poll()
                if exit_code is not None:
                    with suppress(OSError):
                        proc.wait(timeout=0.5)
                    task = self.store.get_task(task_id)
                    if task is not None and task.status not in TERMINAL_TASK_STATUSES:
                        self._finalize_from_logs(
                            task,
                            exit_code=exit_code,
                            detail=f"Process exited with code {exit_code}",
                        )
                    return

                if loop.time() >= deadline:
                    task = self.store.get_task(task_id)
                    if task is None or task.status in TERMINAL_TASK_STATUSES:
                        return
                    await kill_process_group(
                        task.pid,
                        task.pgid,
                        task.proc_start_ticks,
                        grace_seconds=_DEFAULT_KILL_GRACE_SECONDS,
                    )
                    with suppress(OSError, subprocess.SubprocessError):
                        proc.wait(timeout=0.5)
                    self._finalize_from_logs(
                        task,
                        exit_code=proc.returncode,
                        override_status=TaskStatus.TIMED_OUT,
                        override_error_code="WORKER_TIMED_OUT",
                        override_error_summary=f"Worker exceeded timeout of {timeout_sec}s.",
                        detail=f"Timed out after {timeout_sec}s; process group terminated",
                    )
                    return

                sleep_for = min(_DEFAULT_POLL_INTERVAL_SEC, max(0.01, deadline - loop.time()))
                await asyncio.sleep(sleep_for)
        finally:
            self._procs.pop(task_id, None)

    async def dispatch_task(
        self,
        repo_path: str | Path,
        worker: WorkerName | str,
        prompt: str,
        *,
        model: str | None = None,
        read_only: bool = False,
        worker_options: Mapping[str, Any] | None = None,
        worktree_id: str | None = None,
        base_ref: str = "HEAD",
        timeout_sec: int | None = None,
        idempotency_key: str | None = None,
        task_slug: str = "task",
        base_env: Mapping[str, str] | None = None,
    ) -> TaskRecord:
        """Reconcile stale state, prepare worktree/slot, and launch worker asynchronously."""
        await self.reconcile_running_tasks()

        worker_enum, adapter = self._get_adapter(worker)
        if not prompt or not prompt.strip():
            raise OrchestraError("INVALID_PROMPT", "Worker prompt must be a non-empty string.")

        effective_timeout = (
            self.config.runtime.default_timeout_sec if timeout_sec is None else int(timeout_sec)
        )
        if effective_timeout < 1 or effective_timeout > self.config.runtime.max_timeout_sec:
            raise OrchestraError(
                "INVALID_TIMEOUT",
                (
                    f"timeout_sec ({effective_timeout}) must be between 1 and "
                    f"{self.config.runtime.max_timeout_sec}."
                ),
            )

        validate_fn = getattr(adapter, "validate_options", None)
        if callable(validate_fn):
            validate_fn(worker_options, read_only=read_only)

        resolved_repo = validate_repo_path(repo_path, self.config.security.allowed_repo_roots)

        if idempotency_key is not None:
            existing = self._find_by_idempotency_key(idempotency_key)
            if existing is not None:
                return existing

        created_worktree = False
        if worktree_id is None:
            worktree = await self.worktree_manager.prepare_worktree(
                resolved_repo,
                base_ref=base_ref,
                task_slug=task_slug,
            )
            created_worktree = True
        else:
            worktree = self.store.get_worktree(worktree_id)
            if worktree is None:
                raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {worktree_id}")
            if Path(worktree.repo_path).resolve() != resolved_repo:
                raise OrchestraError(
                    "WORKTREE_REPO_MISMATCH",
                    f"Worktree {worktree_id} belongs to {worktree.repo_path}, not {resolved_repo}.",
                )
            if not Path(worktree.worktree_path).exists():
                raise OrchestraError(
                    "WORKTREE_MISSING",
                    f"Worktree directory missing on disk: {worktree.worktree_path}",
                )

        prompt_sha256 = hashlib.sha256(prompt.encode("utf-8")).hexdigest()
        stamp = datetime.now(UTC).strftime("%Y%m%d_%H%M%S")
        task_id = f"tsk_{stamp}_{uuid.uuid4().hex[:8]}"
        run_dir = self.config.runs_dir / task_id

        initial_record = TaskRecord(
            task_id=task_id,
            idempotency_key=idempotency_key,
            worktree_id=worktree.worktree_id,
            worker=worker_enum,
            model=model,
            worker_options=dict(worker_options or {}),
            read_only=read_only,
            prompt_sha256=prompt_sha256,
            status=TaskStatus.PREPARING,
            timeout_sec=effective_timeout,
            run_dir=str(run_dir),
            created_at=utc_now_iso(),
        )

        try:
            task, was_dedup = self.store.create_task_and_acquire_slot(
                initial_record,
                max_concurrent_tasks=self.config.runtime.max_concurrent_tasks,
            )
        except Exception:
            if created_worktree:
                with suppress(Exception):
                    await self.worktree_manager.cleanup_worktree(
                        worktree.worktree_id,
                        force=True,
                        delete_branch=True,
                    )
            raise

        if was_dedup:
            if created_worktree:
                with suppress(Exception):
                    await self.worktree_manager.cleanup_worktree(
                        worktree.worktree_id,
                        force=True,
                        delete_branch=True,
                    )
            return task

        try:
            run_dir.mkdir(parents=True, exist_ok=True)
            (run_dir / "prompt.md").write_text(prompt, encoding="utf-8")

            cmd = adapter.build_command(
                prompt,
                Path(worktree.worktree_path),
                run_dir,
                model=model,
                read_only=read_only,
                worker_options=worker_options,
                base_env=base_env,
            )

            stdout_log = run_dir / "stdout.log"
            stderr_log = run_dir / "stderr.log"
            with stdout_log.open("wb") as out_f, stderr_log.open("wb") as err_f:
                proc = subprocess.Popen(
                    cmd.argv,
                    cwd=str(cmd.cwd or worktree.worktree_path),
                    env=cmd.env,
                    stdin=subprocess.DEVNULL,
                    stdout=out_f,
                    stderr=err_f,
                    shell=False,
                    start_new_session=True,
                    close_fds=True,
                )

            pid = proc.pid
            try:
                pgid = os.getpgid(pid)
            except ProcessLookupError:
                pgid = pid
            proc_start_ticks = get_proc_start_ticks(pid)

            running_task = self.store.transition_task(
                task.task_id,
                TaskStatus.RUNNING,
                pid=pid,
                pgid=pgid,
                proc_start_ticks=proc_start_ticks,
                detail=f"Spawned worker pid={pid} pgid={pgid}",
            )
        except Exception as exc:
            error_code = exc.code if isinstance(exc, OrchestraError) else "SPAWN_FAILED"
            with suppress(OrchestraError):
                self.store.transition_task(
                    task.task_id,
                    TaskStatus.FAILED,
                    error_code=error_code,
                    error_summary=redact_secrets(str(exc)),
                    detail="Worker failed before entering RUNNING state",
                )
            raise

        self._procs[running_task.task_id] = proc
        watcher = asyncio.create_task(
            self._watch_process(running_task.task_id, proc, effective_timeout),
            name=f"watch-{running_task.task_id}",
        )
        self._watchers[running_task.task_id] = watcher
        watcher.add_done_callback(
            lambda _t, tid=running_task.task_id: self._watchers.pop(tid, None)
        )
        return running_task

    async def reconcile_running_tasks(self) -> list[TaskRecord]:
        """Reconcile PREPARING/RUNNING tasks in SQLite against `/proc/<pid>/stat` and disk."""
        active_tasks = self.store.list_tasks(
            statuses=[TaskStatus.PREPARING, TaskStatus.RUNNING],
            limit=1000,
        )
        reconciled: list[TaskRecord] = []

        for task in active_tasks:
            active_watcher = self._watchers.get(task.task_id)
            if (
                active_watcher is not None
                and not active_watcher.done()
                and task.task_id not in self._cancelling
            ):
                continue

            if task.status == TaskStatus.PREPARING:
                if task.pid is None:
                    updated = self.store.transition_task(
                        task.task_id,
                        TaskStatus.FAILED,
                        error_code="SUPERVISOR_CRASHED_BEFORE_SPAWN",
                        error_summary="Task remained in PREPARING without a spawned process.",
                        detail="Recovered abandoned PREPARING task",
                    )
                    reconciled.append(updated)
                    continue
                task = self.store.transition_task(
                    task.task_id,
                    TaskStatus.RUNNING,
                    detail="Promoted abandoned PREPARING task with PID to RUNNING",
                )

            if is_process_alive(task.pid, task.proc_start_ticks):
                started_dt = _parse_iso_datetime(task.started_at or task.created_at)
                elapsed = (
                    (datetime.now(UTC) - started_dt).total_seconds()
                    if started_dt is not None
                    else 0.0
                )
                if elapsed >= task.timeout_sec:
                    await kill_process_group(
                        task.pid,
                        task.pgid,
                        task.proc_start_ticks,
                        grace_seconds=_DEFAULT_KILL_GRACE_SECONDS,
                    )
                    updated = self._finalize_from_logs(
                        task,
                        exit_code=None,
                        override_status=TaskStatus.TIMED_OUT,
                        override_error_code="WORKER_TIMED_OUT",
                        override_error_summary=(
                            f"Worker exceeded timeout of {task.timeout_sec}s during reconciliation."
                        ),
                        detail="Reconciler terminated timed-out process group",
                    )
                    reconciled.append(updated)
                continue

            # Process is dead or PID was reused -> inspect result.json or recover from logs.
            run_dir = Path(task.run_dir)
            result_data = _read_result_json(run_dir)
            if result_data is not None:
                raw_status = str(result_data.get("status") or TaskStatus.LOST.value)
                try:
                    target_status = TaskStatus(raw_status)
                except ValueError:
                    target_status = TaskStatus.LOST
                if target_status not in TERMINAL_TASK_STATUSES:
                    target_status = TaskStatus.LOST

                raw_exit = result_data.get("exit_code")
                exit_code = int(raw_exit) if isinstance(raw_exit, int) else None
                error_code = (
                    str(result_data["error_code"])
                    if result_data.get("error_code") is not None
                    else None
                )
                error_summary = (
                    str(result_data["error_summary"])
                    if result_data.get("error_summary") is not None
                    else None
                )
                if result_data.get("is_rate_limited") and task.model:
                    minutes = self.config.workers.opencode.rate_limit_cooldown_minutes
                    cooldown_until = (datetime.now(UTC) + timedelta(minutes=minutes)).isoformat()
                    self.store.set_model_cooldown(task.worker, task.model, cooldown_until)

                updated = self.store.transition_task(
                    task.task_id,
                    target_status,
                    exit_code=exit_code,
                    error_code=error_code,
                    error_summary=redact_secrets(error_summary) if error_summary else None,
                    detail="Recovered terminal outcome from result.json",
                )
                reconciled.append(updated)
                continue

            updated = self._finalize_from_logs(
                task,
                exit_code=None,
                override_status=TaskStatus.LOST,
                override_error_code="WORKER_PROCESS_LOST",
                override_error_summary=(
                    "Worker process exited or disappeared while supervisor was offline; "
                    "exit code unobserved."
                ),
                detail="Worker process missing or PID reused; marked LOST after log recovery",
            )
            reconciled.append(updated)

        return reconciled

    async def wait_for_tasks(
        self,
        task_ids: Sequence[str],
        wait_seconds: float = 20.0,
        *,
        wait_for_all: bool = True,
    ) -> dict[str, Any]:
        """Short-poll `task_ids` up to 25 seconds until any/all reach terminal status."""
        if not task_ids:
            return {
                "tasks": [],
                "all_terminal": True,
                "any_terminal": False,
                "elapsed_sec": 0.0,
            }

        bounded_wait = min(max(float(wait_seconds), 0.0), _MAX_WAIT_SECONDS)
        loop = asyncio.get_running_loop()
        start = loop.time()
        deadline = start + bounded_wait

        while True:
            await self.reconcile_running_tasks()
            tasks: list[TaskRecord] = []
            for tid in task_ids:
                record = self.store.get_task(tid)
                if record is None:
                    raise OrchestraError("TASK_NOT_FOUND", f"Unknown task: {tid}")
                tasks.append(record)

            all_terminal = all(t.status in TERMINAL_TASK_STATUSES for t in tasks)
            any_terminal = any(t.status in TERMINAL_TASK_STATUSES for t in tasks)

            if (wait_for_all and all_terminal) or (not wait_for_all and any_terminal):
                break
            if loop.time() >= deadline:
                break
            await asyncio.sleep(min(0.1, max(0.01, deadline - loop.time())))

        items: list[dict[str, Any]] = []
        for task in tasks:
            summary = self._short_task_summary(task)
            items.append(
                {
                    "task_id": task.task_id,
                    "status": task.status.value,
                    "is_terminal": task.status in TERMINAL_TASK_STATUSES,
                    "worker": task.worker.value,
                    "model": task.model,
                    "worktree_id": task.worktree_id,
                    "exit_code": task.exit_code,
                    "error_code": task.error_code,
                    "error_summary": redact_secrets(task.error_summary)
                    if task.error_summary
                    else None,
                    "duration_sec": _compute_duration_sec(task),
                    "summary": summary,
                }
            )

        return {
            "tasks": items,
            "all_terminal": all(item["is_terminal"] for item in items),
            "any_terminal": any(item["is_terminal"] for item in items),
            "elapsed_sec": round(loop.time() - start, 3),
        }

    def _short_task_summary(self, task: TaskRecord) -> str:
        result_data = _read_result_json(Path(task.run_dir))
        if result_data is not None:
            msg = str(result_data.get("final_message") or "").strip()
            if msg:
                snippet, _ = truncate_output(redact_secrets(msg), 300)
                return snippet
        if task.error_summary:
            snippet, _ = truncate_output(redact_secrets(task.error_summary), 300)
            return snippet
        return f"Task {task.task_id} is {task.status.value}."

    def inspect_task(
        self,
        task_id: str,
        stream: Literal["parsed", "stdout", "stderr"] = "parsed",
        tail_lines: int = 80,
    ) -> dict[str, Any]:
        """Return bounded, secret-redacted parsed output or log tail for `task_id`."""
        if stream not in ("parsed", "stdout", "stderr"):
            raise OrchestraError(
                "INVALID_STREAM",
                f"Invalid stream '{stream}'. Expected 'parsed', 'stdout', or 'stderr'.",
            )

        task = self.store.get_task(task_id)
        if task is None:
            raise OrchestraError("TASK_NOT_FOUND", f"Unknown task: {task_id}")

        bounded_lines = max(1, min(int(tail_lines), 2000))
        max_chars = self.config.security.max_output_chars
        run_dir = Path(task.run_dir)
        stdout_path = run_dir / "stdout.log"
        stderr_path = run_dir / "stderr.log"
        result_path = run_dir / "result.json"

        final_message = ""
        log_excerpt = ""
        truncated = False
        error_code = task.error_code
        error_summary = redact_secrets(task.error_summary) if task.error_summary else None
        raw_metadata: dict[str, Any] = {}

        if stream == "parsed":
            result_data = _read_result_json(run_dir)
            if result_data is not None:
                raw_msg = str(result_data.get("final_message") or "")
                final_message, msg_trunc = truncate_output(redact_secrets(raw_msg), max_chars)
                truncated = bool(result_data.get("final_message_truncated")) or msg_trunc
                if result_data.get("error_code") is not None:
                    error_code = str(result_data["error_code"])
                if result_data.get("error_summary") is not None:
                    error_summary = redact_secrets(str(result_data["error_summary"]))
                if isinstance(result_data.get("raw_metadata"), dict):
                    raw_metadata = result_data["raw_metadata"]
            else:
                _, adapter = self._get_adapter(task.worker)
                parsed = adapter.parse_output(
                    _read_bounded_for_parse(stdout_path),
                    _read_bounded_for_parse(stderr_path),
                    exit_code=task.exit_code,
                )
                final_message, truncated = truncate_output(
                    redact_secrets(parsed.final_message),
                    max_chars,
                )
                error_code = error_code or parsed.error_code
                error_summary = error_summary or (
                    redact_secrets(parsed.error_summary) if parsed.error_summary else None
                )
                raw_metadata = parsed.raw_metadata

            tail_source = (
                stderr_path
                if (task.status == TaskStatus.FAILED and stderr_path.exists())
                else stdout_path
            )
            log_excerpt, excerpt_trunc = _read_tail_lines(tail_source, bounded_lines, max_chars)
            truncated = truncated or excerpt_trunc
        elif stream == "stdout":
            log_excerpt, truncated = _read_tail_lines(stdout_path, bounded_lines, max_chars)
        else:
            log_excerpt, truncated = _read_tail_lines(stderr_path, bounded_lines, max_chars)

        return {
            "task_id": task.task_id,
            "status": task.status.value,
            "is_terminal": task.status in TERMINAL_TASK_STATUSES,
            "worker": task.worker.value,
            "model": task.model,
            "worktree_id": task.worktree_id,
            "stream": stream,
            "exit_code": task.exit_code,
            "error_code": error_code,
            "error_summary": error_summary,
            "final_message": final_message,
            "log_excerpt": log_excerpt,
            "truncated": truncated,
            "stdout_log_path": str(stdout_path),
            "stderr_log_path": str(stderr_path),
            "result_path": str(result_path) if result_path.exists() else None,
            "raw_metadata": raw_metadata,
        }

    async def cancel_task(
        self,
        task_id: str,
        reason: str = "Cancelled by orchestrator",
    ) -> dict[str, Any]:
        """Verify PID/start_ticks, signal process group (SIGTERM -> 5s -> SIGKILL), cancel task."""
        task = self.store.get_task(task_id)
        if task is None:
            raise OrchestraError("TASK_NOT_FOUND", f"Unknown task: {task_id}")

        if task.status in TERMINAL_TASK_STATUSES:
            return {
                "task_id": task.task_id,
                "status": task.status.value,
                "already_terminal": True,
                "process_terminated": False,
                "process_alive": False,
            }

        self._cancelling.add(task_id)
        try:
            watcher = self._watchers.get(task_id)
            if watcher is not None and not watcher.done():
                watcher.cancel()
                with suppress(asyncio.CancelledError):
                    await watcher

            terminated = await kill_process_group(
                task.pid,
                task.pgid,
                task.proc_start_ticks,
                grace_seconds=_DEFAULT_KILL_GRACE_SECONDS,
            )

            proc = self._procs.pop(task_id, None)
            if proc is not None:
                with suppress(OSError, subprocess.SubprocessError):
                    proc.wait(timeout=0.5)

            updated = self._finalize_from_logs(
                task,
                exit_code=proc.returncode if proc is not None else task.exit_code,
                override_status=TaskStatus.CANCELLED,
                override_error_code="TASK_CANCELLED",
                override_error_summary=reason,
                detail=f"Cancelled: {reason}",
            )
            return {
                "task_id": updated.task_id,
                "status": updated.status.value,
                "reason": reason,
                "already_terminal": False,
                "process_terminated": terminated,
                "process_alive": is_process_alive(task.pid, task.proc_start_ticks),
            }
        finally:
            self._cancelling.discard(task_id)

    async def gc_stale_artifacts(self, dry_run: bool = True) -> dict[str, Any]:
        """Collect expired run directories and expired IDLE clean worktrees per configured TTLs."""
        now = datetime.now(UTC)
        run_cutoff = now - timedelta(hours=self.config.runtime.run_log_ttl_hours)
        wt_cutoff = now - timedelta(hours=self.config.runtime.worktree_ttl_hours)

        expired_runs: list[str] = []
        deleted_runs_count = 0
        if self.config.runs_dir.exists():
            for run_dir in sorted(self.config.runs_dir.iterdir()):
                if not run_dir.is_dir():
                    continue
                task = self.store.get_task(run_dir.name)
                if task is not None and task.status not in TERMINAL_TASK_STATUSES:
                    continue

                dir_mtime = datetime.fromtimestamp(run_dir.stat().st_mtime, tz=UTC)
                db_time = (
                    _parse_iso_datetime(task.finished_at or task.created_at)
                    if task is not None
                    else None
                )
                effective_time = min(db_time, dir_mtime) if db_time is not None else dir_mtime
                if effective_time <= run_cutoff:
                    expired_runs.append(str(run_dir))
                    if not dry_run:
                        shutil.rmtree(run_dir, ignore_errors=True)
                        deleted_runs_count += 1

        expired_worktrees: list[str] = []
        cleaned_worktrees_count = 0
        for wt in self.store.list_worktrees(include_cleaned=False):
            if wt.status != WorktreeStatus.IDLE or wt.active_task_id is not None:
                continue
            created_dt = _parse_iso_datetime(wt.created_at)
            if created_dt is None:
                continue
            wt_path = Path(wt.worktree_path)
            if wt_path.exists():
                wt_mtime = datetime.fromtimestamp(wt_path.stat().st_mtime, tz=UTC)
                effective_wt_time = min(created_dt, wt_mtime)
            else:
                effective_wt_time = created_dt

            if effective_wt_time > wt_cutoff:
                continue

            if wt_path.exists():
                diff_proc = await asyncio.to_thread(
                    subprocess.run,
                    [self.config.binaries.git, "status", "--porcelain=v1"],
                    cwd=wt_path,
                    stdin=subprocess.DEVNULL,
                    capture_output=True,
                    text=True,
                    shell=False,
                    check=False,
                )
                if diff_proc.returncode != 0 or diff_proc.stdout.strip():
                    continue

            expired_worktrees.append(wt.worktree_id)
            if not dry_run:
                with suppress(OrchestraError):
                    await self.worktree_manager.cleanup_worktree(
                        wt.worktree_id,
                        force=False,
                        delete_branch=False,
                    )
                    cleaned_worktrees_count += 1

        return {
            "dry_run": dry_run,
            "expired_runs": expired_runs,
            "expired_worktrees": expired_worktrees,
            "deleted_runs_count": deleted_runs_count,
            "cleaned_worktrees_count": cleaned_worktrees_count,
        }
