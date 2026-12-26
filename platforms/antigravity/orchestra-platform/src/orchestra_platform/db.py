"""SQLite WAL state store for worktrees, tasks, events, and model catalog."""

from __future__ import annotations

import json
import sqlite3
from collections.abc import Iterator, Sequence
from contextlib import contextmanager, suppress
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from orchestra_platform.models import (
    TERMINAL_TASK_STATUSES,
    ModelCatalogRecord,
    OrchestraError,
    TaskEventRecord,
    TaskRecord,
    TaskStatus,
    WorkerName,
    WorktreeRecord,
    WorktreeStatus,
)

_SCHEMA_SQL = """
CREATE TABLE IF NOT EXISTS worktrees (
    worktree_id      TEXT PRIMARY KEY,
    repo_path        TEXT NOT NULL,
    worktree_path    TEXT NOT NULL UNIQUE,
    branch_name      TEXT NOT NULL,
    base_ref         TEXT NOT NULL,
    base_commit_sha  TEXT NOT NULL,
    status           TEXT NOT NULL CHECK (status IN ('ACTIVE', 'IDLE', 'CLEANED', 'BROKEN')),
    active_task_id   TEXT,
    detected_stacks  TEXT NOT NULL DEFAULT '[]',
    created_at       TEXT NOT NULL,
    cleaned_at       TEXT
);

CREATE INDEX IF NOT EXISTS idx_worktrees_repo ON worktrees(repo_path);
CREATE INDEX IF NOT EXISTS idx_worktrees_status ON worktrees(status);

CREATE TABLE IF NOT EXISTS tasks (
    task_id          TEXT PRIMARY KEY,
    idempotency_key  TEXT UNIQUE,
    worktree_id      TEXT NOT NULL REFERENCES worktrees(worktree_id),
    worker           TEXT NOT NULL CHECK (worker IN ('codex', 'opencode')),
    model            TEXT,
    worker_options   TEXT NOT NULL DEFAULT '{}',
    read_only        INTEGER NOT NULL DEFAULT 0,
    prompt_sha256    TEXT NOT NULL,
    status           TEXT NOT NULL CHECK (
                         status IN ('QUEUED','PREPARING','RUNNING','SUCCEEDED',
                                    'FAILED','TIMED_OUT','CANCELLED','LOST','REJECTED')
                     ),
    pid              INTEGER,
    pgid             INTEGER,
    proc_start_ticks INTEGER,
    exit_code        INTEGER,
    timeout_sec      INTEGER NOT NULL DEFAULT 600,
    run_dir          TEXT NOT NULL,
    error_code       TEXT,
    error_summary    TEXT,
    created_at       TEXT NOT NULL,
    started_at       TEXT,
    finished_at      TEXT
);

CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
CREATE INDEX IF NOT EXISTS idx_tasks_worktree ON tasks(worktree_id);

CREATE TABLE IF NOT EXISTS task_events (
    event_id         INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id          TEXT NOT NULL REFERENCES tasks(task_id),
    from_status      TEXT,
    to_status        TEXT NOT NULL,
    detail           TEXT,
    created_at       TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_task_events_task ON task_events(task_id);

CREATE TABLE IF NOT EXISTS model_catalog (
    worker              TEXT NOT NULL CHECK (worker IN ('codex', 'opencode')),
    model_id            TEXT NOT NULL,
    provider            TEXT NOT NULL,
    is_free             INTEGER NOT NULL DEFAULT 0,
    reasoning_levels    TEXT NOT NULL DEFAULT '[]',
    is_available        INTEGER NOT NULL DEFAULT 1,
    cooldown_until      TEXT,
    raw_metadata_json   TEXT,
    last_synced_at      TEXT NOT NULL,
    PRIMARY KEY (worker, model_id)
);
"""

_ALLOWED_TRANSITIONS: dict[TaskStatus, frozenset[TaskStatus]] = {
    TaskStatus.QUEUED: frozenset(
        {TaskStatus.PREPARING, TaskStatus.RUNNING, TaskStatus.FAILED, TaskStatus.REJECTED}
    ),
    TaskStatus.PREPARING: frozenset(
        {TaskStatus.RUNNING, TaskStatus.FAILED, TaskStatus.CANCELLED}
    ),
    TaskStatus.RUNNING: frozenset(
        {
            TaskStatus.SUCCEEDED,
            TaskStatus.FAILED,
            TaskStatus.TIMED_OUT,
            TaskStatus.CANCELLED,
            TaskStatus.LOST,
        }
    ),
}


def utc_now_iso() -> str:
    """Return current UTC timestamp in ISO-8601 format."""
    return datetime.now(UTC).isoformat()


class StateStore:
    """Thread/process-safe SQLite WAL state manager with microsecond write transactions."""

    def __init__(self, db_path: Path) -> None:
        self.db_path = db_path

    def connect(self) -> sqlite3.Connection:
        """Open a configured SQLite WAL connection using explicit transactions."""
        self.db_path.parent.mkdir(parents=True, exist_ok=True)
        conn = sqlite3.connect(
            self.db_path,
            timeout=10.0,
            isolation_level=None,
            check_same_thread=False,
        )
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA journal_mode = WAL;")
        conn.execute("PRAGMA synchronous = NORMAL;")
        conn.execute("PRAGMA busy_timeout = 5000;")
        conn.execute("PRAGMA temp_store = MEMORY;")
        conn.execute("PRAGMA cache_size = -16000;")
        conn.execute("PRAGMA foreign_keys = ON;")
        return conn

    @contextmanager
    def _read_conn(self) -> Iterator[sqlite3.Connection]:
        conn = self.connect()
        try:
            yield conn
        finally:
            conn.close()

    @contextmanager
    def _write_tx(self) -> Iterator[sqlite3.Connection]:
        conn = self.connect()
        try:
            conn.execute("BEGIN IMMEDIATE;")
            yield conn
            conn.execute("COMMIT;")
        except Exception:
            with suppress(sqlite3.Error):
                conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def initialize(self) -> None:
        """Create schema tables and indexes if they do not exist."""
        with self._read_conn() as conn:
            conn.executescript(_SCHEMA_SQL)

    # ------------------------------------------------------------------
    # Worktrees
    # ------------------------------------------------------------------

    @staticmethod
    def _row_to_worktree(row: sqlite3.Row) -> WorktreeRecord:
        return WorktreeRecord(
            worktree_id=row["worktree_id"],
            repo_path=row["repo_path"],
            worktree_path=row["worktree_path"],
            branch_name=row["branch_name"],
            base_ref=row["base_ref"],
            base_commit_sha=row["base_commit_sha"],
            status=WorktreeStatus(row["status"]),
            active_task_id=row["active_task_id"],
            detected_stacks=json.loads(row["detected_stacks"]),
            created_at=row["created_at"],
            cleaned_at=row["cleaned_at"],
        )

    def register_worktree(self, record: WorktreeRecord) -> WorktreeRecord:
        """Persist a newly created worktree record."""
        with self._write_tx() as conn:
            conn.execute(
                """
                INSERT INTO worktrees (
                    worktree_id, repo_path, worktree_path, branch_name,
                    base_ref, base_commit_sha, status, active_task_id,
                    detected_stacks, created_at, cleaned_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    record.worktree_id,
                    record.repo_path,
                    record.worktree_path,
                    record.branch_name,
                    record.base_ref,
                    record.base_commit_sha,
                    record.status.value,
                    record.active_task_id,
                    json.dumps(record.detected_stacks),
                    record.created_at,
                    record.cleaned_at,
                ),
            )
        return record

    def get_worktree(self, worktree_id: str) -> WorktreeRecord | None:
        """Fetch a single worktree by ID."""
        with self._read_conn() as conn:
            row = conn.execute(
                "SELECT * FROM worktrees WHERE worktree_id = ?",
                (worktree_id,),
            ).fetchone()
        return self._row_to_worktree(row) if row is not None else None

    def list_worktrees(
        self,
        *,
        repo_path: str | None = None,
        include_cleaned: bool = False,
    ) -> list[WorktreeRecord]:
        """List registered worktrees with optional repo and status filtering."""
        clauses: list[str] = []
        params: list[Any] = []
        if repo_path is not None:
            clauses.append("repo_path = ?")
            params.append(repo_path)
        if not include_cleaned:
            clauses.append("status != 'CLEANED'")

        where_sql = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        with self._read_conn() as conn:
            rows = conn.execute(
                f"SELECT * FROM worktrees {where_sql} ORDER BY created_at DESC",
                params,
            ).fetchall()
        return [self._row_to_worktree(r) for r in rows]

    def mark_worktree_cleaned(self, worktree_id: str) -> WorktreeRecord:
        """Mark a worktree as CLEANED after removal from disk."""
        now = utc_now_iso()
        with self._write_tx() as conn:
            row = conn.execute(
                "SELECT * FROM worktrees WHERE worktree_id = ?",
                (worktree_id,),
            ).fetchone()
            if row is None:
                raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {worktree_id}")
            if row["active_task_id"] is not None:
                active_id = row["active_task_id"]
                raise OrchestraError(
                    "WORKTREE_BUSY",
                    f"Cannot clean worktree {worktree_id} while task {active_id} is active.",
                )
            conn.execute(
                """
                UPDATE worktrees
                SET status = ?, cleaned_at = ?, active_task_id = NULL
                WHERE worktree_id = ?
                """,
                (WorktreeStatus.CLEANED.value, now, worktree_id),
            )
            updated = conn.execute(
                "SELECT * FROM worktrees WHERE worktree_id = ?",
                (worktree_id,),
            ).fetchone()
        return self._row_to_worktree(updated)

    # ------------------------------------------------------------------
    # Tasks & Concurrency Control
    # ------------------------------------------------------------------

    @staticmethod
    def _row_to_task(row: sqlite3.Row) -> TaskRecord:
        return TaskRecord(
            task_id=row["task_id"],
            idempotency_key=row["idempotency_key"],
            worktree_id=row["worktree_id"],
            worker=WorkerName(row["worker"]),
            model=row["model"],
            worker_options=json.loads(row["worker_options"]),
            read_only=bool(row["read_only"]),
            prompt_sha256=row["prompt_sha256"],
            status=TaskStatus(row["status"]),
            pid=row["pid"],
            pgid=row["pgid"],
            proc_start_ticks=row["proc_start_ticks"],
            exit_code=row["exit_code"],
            timeout_sec=row["timeout_sec"],
            run_dir=row["run_dir"],
            error_code=row["error_code"],
            error_summary=row["error_summary"],
            created_at=row["created_at"],
            started_at=row["started_at"],
            finished_at=row["finished_at"],
        )

    def create_task_and_acquire_slot(
        self,
        task: TaskRecord,
        *,
        max_concurrent_tasks: int,
    ) -> tuple[TaskRecord, bool]:
        """Atomically acquire a concurrency slot and worktree mutex for a new task.

        Returns `(task_record, was_deduplicated)`.
        """
        with self._write_tx() as conn:
            if task.idempotency_key is not None:
                existing = conn.execute(
                    "SELECT * FROM tasks WHERE idempotency_key = ?",
                    (task.idempotency_key,),
                ).fetchone()
                if existing is not None:
                    return self._row_to_task(existing), True

            wt = conn.execute(
                "SELECT * FROM worktrees WHERE worktree_id = ?",
                (task.worktree_id,),
            ).fetchone()
            if wt is None:
                raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {task.worktree_id}")
            if wt["status"] in (WorktreeStatus.CLEANED.value, WorktreeStatus.BROKEN.value):
                raise OrchestraError(
                    "WORKTREE_UNAVAILABLE",
                    f"Worktree {task.worktree_id} has status {wt['status']}.",
                )
            if wt["active_task_id"] is not None:
                active_id = wt["active_task_id"]
                raise OrchestraError(
                    "WORKTREE_BUSY",
                    f"Worktree {task.worktree_id} is currently locked by task {active_id}.",
                    {"active_task_id": active_id},
                )

            active_count_row = conn.execute(
                "SELECT COUNT(*) AS cnt FROM tasks WHERE status IN ('PREPARING', 'RUNNING')"
            ).fetchone()
            active_count = int(active_count_row["cnt"])
            if active_count >= max_concurrent_tasks:
                raise OrchestraError(
                    "CONCURRENCY_LIMIT_REACHED",
                    (
                        f"Active worker limit reached ({active_count}/{max_concurrent_tasks}). "
                        "Wait for an active task before dispatching another."
                    ),
                    {"active_tasks": active_count, "max_concurrent_tasks": max_concurrent_tasks},
                )

            conn.execute(
                """
                INSERT INTO tasks (
                    task_id, idempotency_key, worktree_id, worker, model,
                    worker_options, read_only, prompt_sha256, status,
                    pid, pgid, proc_start_ticks, exit_code, timeout_sec,
                    run_dir, error_code, error_summary, created_at,
                    started_at, finished_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    task.task_id,
                    task.idempotency_key,
                    task.worktree_id,
                    task.worker.value,
                    task.model,
                    json.dumps(task.worker_options),
                    int(task.read_only),
                    task.prompt_sha256,
                    task.status.value,
                    task.pid,
                    task.pgid,
                    task.proc_start_ticks,
                    task.exit_code,
                    task.timeout_sec,
                    task.run_dir,
                    task.error_code,
                    task.error_summary,
                    task.created_at,
                    task.started_at,
                    task.finished_at,
                ),
            )
            conn.execute(
                """
                UPDATE worktrees
                SET active_task_id = ?, status = ?
                WHERE worktree_id = ?
                """,
                (task.task_id, WorktreeStatus.ACTIVE.value, task.worktree_id),
            )
            conn.execute(
                """
                INSERT INTO task_events (task_id, from_status, to_status, detail, created_at)
                VALUES (?, ?, ?, ?, ?)
                """,
                (
                    task.task_id,
                    None,
                    task.status.value,
                    "Slot and worktree acquired",
                    task.created_at,
                ),
            )
        return task, False

    def transition_task(
        self,
        task_id: str,
        to_status: TaskStatus,
        *,
        pid: int | None = None,
        pgid: int | None = None,
        proc_start_ticks: int | None = None,
        exit_code: int | None = None,
        error_code: str | None = None,
        error_summary: str | None = None,
        detail: str | None = None,
    ) -> TaskRecord:
        """Transition a task to a new state and release its worktree lock if terminal."""
        now = utc_now_iso()
        with self._write_tx() as conn:
            row = conn.execute("SELECT * FROM tasks WHERE task_id = ?", (task_id,)).fetchone()
            if row is None:
                raise OrchestraError("TASK_NOT_FOUND", f"Unknown task: {task_id}")

            current_status = TaskStatus(row["status"])
            if current_status == to_status:
                return self._row_to_task(row)

            allowed = _ALLOWED_TRANSITIONS.get(current_status, frozenset())
            if to_status not in allowed:
                raise OrchestraError(
                    "INVALID_STATE_TRANSITION",
                    f"Cannot transition task {task_id} from {current_status} to {to_status}.",
                )

            started_at = row["started_at"] or (now if to_status == TaskStatus.RUNNING else None)
            finished_at = now if to_status in TERMINAL_TASK_STATUSES else row["finished_at"]

            conn.execute(
                """
                UPDATE tasks
                SET status = ?,
                    pid = COALESCE(?, pid),
                    pgid = COALESCE(?, pgid),
                    proc_start_ticks = COALESCE(?, proc_start_ticks),
                    exit_code = COALESCE(?, exit_code),
                    error_code = COALESCE(?, error_code),
                    error_summary = COALESCE(?, error_summary),
                    started_at = ?,
                    finished_at = ?
                WHERE task_id = ?
                """,
                (
                    to_status.value,
                    pid,
                    pgid,
                    proc_start_ticks,
                    exit_code,
                    error_code,
                    error_summary,
                    started_at,
                    finished_at,
                    task_id,
                ),
            )
            conn.execute(
                """
                INSERT INTO task_events (task_id, from_status, to_status, detail, created_at)
                VALUES (?, ?, ?, ?, ?)
                """,
                (task_id, current_status.value, to_status.value, detail, now),
            )

            if to_status in TERMINAL_TASK_STATUSES:
                conn.execute(
                    """
                    UPDATE worktrees
                    SET active_task_id = NULL,
                        status = CASE WHEN status = 'ACTIVE' THEN 'IDLE' ELSE status END
                    WHERE worktree_id = ? AND active_task_id = ?
                    """,
                    (row["worktree_id"], task_id),
                )

            updated = conn.execute("SELECT * FROM tasks WHERE task_id = ?", (task_id,)).fetchone()
        return self._row_to_task(updated)

    def get_task(self, task_id: str) -> TaskRecord | None:
        """Fetch a single task by ID."""
        with self._read_conn() as conn:
            row = conn.execute("SELECT * FROM tasks WHERE task_id = ?", (task_id,)).fetchone()
        return self._row_to_task(row) if row is not None else None

    def list_tasks(
        self,
        *,
        statuses: Sequence[TaskStatus] | None = None,
        limit: int = 50,
    ) -> list[TaskRecord]:
        """List tasks ordered newest-first, optionally filtered by status."""
        params: list[Any] = []
        where_sql = ""
        if statuses:
            placeholders = ", ".join("?" for _ in statuses)
            where_sql = f"WHERE status IN ({placeholders})"
            params.extend(s.value for s in statuses)
        params.append(limit)

        with self._read_conn() as conn:
            rows = conn.execute(
                f"SELECT * FROM tasks {where_sql} ORDER BY created_at DESC LIMIT ?",
                params,
            ).fetchall()
        return [self._row_to_task(r) for r in rows]

    def get_task_events(self, task_id: str) -> list[TaskEventRecord]:
        """Return chronological lifecycle audit events for a task."""
        with self._read_conn() as conn:
            rows = conn.execute(
                "SELECT * FROM task_events WHERE task_id = ? ORDER BY event_id ASC",
                (task_id,),
            ).fetchall()
        return [
            TaskEventRecord(
                event_id=r["event_id"],
                task_id=r["task_id"],
                from_status=TaskStatus(r["from_status"]) if r["from_status"] else None,
                to_status=TaskStatus(r["to_status"]),
                detail=r["detail"],
                created_at=r["created_at"],
            )
            for r in rows
        ]

    # ------------------------------------------------------------------
    # Model Catalog
    # ------------------------------------------------------------------

    @staticmethod
    def _row_to_model(row: sqlite3.Row) -> ModelCatalogRecord:
        return ModelCatalogRecord(
            worker=WorkerName(row["worker"]),
            model_id=row["model_id"],
            provider=row["provider"],
            is_free=bool(row["is_free"]),
            reasoning_levels=json.loads(row["reasoning_levels"]),
            is_available=bool(row["is_available"]),
            cooldown_until=row["cooldown_until"],
            raw_metadata_json=row["raw_metadata_json"],
            last_synced_at=row["last_synced_at"],
        )

    def upsert_models(
        self,
        worker: WorkerName,
        models: Sequence[ModelCatalogRecord],
        *,
        mark_missing_unavailable: bool = True,
    ) -> dict[str, int]:
        """Insert or update cached models for a worker and optionally retire missing entries."""
        seen_ids = [m.model_id for m in models]
        with self._write_tx() as conn:
            existing_rows = conn.execute(
                "SELECT model_id, is_available FROM model_catalog WHERE worker = ?",
                (worker.value,),
            ).fetchall()
            existing_ids = {r["model_id"] for r in existing_rows}

            added = 0
            updated = 0
            for model in models:
                if model.model_id in existing_ids:
                    updated += 1
                else:
                    added += 1
                conn.execute(
                    """
                    INSERT INTO model_catalog (
                        worker, model_id, provider, is_free, reasoning_levels,
                        is_available, cooldown_until, raw_metadata_json, last_synced_at
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                    ON CONFLICT(worker, model_id) DO UPDATE SET
                        provider = excluded.provider,
                        is_free = excluded.is_free,
                        reasoning_levels = excluded.reasoning_levels,
                        is_available = excluded.is_available,
                        raw_metadata_json = COALESCE(
                            excluded.raw_metadata_json, model_catalog.raw_metadata_json
                        ),
                        last_synced_at = excluded.last_synced_at
                    """,
                    (
                        worker.value,
                        model.model_id,
                        model.provider,
                        int(model.is_free),
                        json.dumps(model.reasoning_levels),
                        int(model.is_available),
                        model.cooldown_until,
                        model.raw_metadata_json,
                        model.last_synced_at,
                    ),
                )

            retired = 0
            if mark_missing_unavailable:
                missing = [mid for mid in existing_ids if mid not in seen_ids]
                for mid in missing:
                    conn.execute(
                        """
                        UPDATE model_catalog
                        SET is_available = 0
                        WHERE worker = ? AND model_id = ? AND is_available = 1
                        """,
                        (worker.value, mid),
                    )
                    retired += 1

        return {"added": added, "updated": updated, "retired": retired, "total": len(models)}

    def list_models(
        self,
        *,
        worker: WorkerName | None = None,
        free_only: bool = False,
        healthy_only: bool = True,
    ) -> list[ModelCatalogRecord]:
        """Query cached worker models with optional free-tier and cooldown filtering."""
        clauses: list[str] = []
        params: list[Any] = []
        if worker is not None:
            clauses.append("worker = ?")
            params.append(worker.value)
        if free_only:
            clauses.append("is_free = 1")
        if healthy_only:
            clauses.append("is_available = 1")
            clauses.append("(cooldown_until IS NULL OR cooldown_until <= ?)")
            params.append(utc_now_iso())

        where_sql = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        with self._read_conn() as conn:
            rows = conn.execute(
                f"SELECT * FROM model_catalog {where_sql} ORDER BY worker, model_id",
                params,
            ).fetchall()
        return [self._row_to_model(r) for r in rows]

    def set_model_cooldown(
        self,
        worker: WorkerName,
        model_id: str,
        cooldown_until: str | None,
    ) -> None:
        """Set or clear a rate-limit cooldown timestamp on a cached model."""
        with self._write_tx() as conn:
            conn.execute(
                """
                UPDATE model_catalog
                SET cooldown_until = ?
                WHERE worker = ? AND model_id = ?
                """,
                (cooldown_until, worker.value, model_id),
            )
