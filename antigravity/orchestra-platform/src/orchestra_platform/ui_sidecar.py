"""Read-only HTTP sidecar server powering the Orchestra Aux Pane UI (Swarm-style)."""

from __future__ import annotations

import argparse
import hashlib
import json
import logging
import os
import re
import sqlite3
import subprocess
import sys
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs, quote, unquote, urlparse

from orchestra_platform.adapters import build_default_adapters
from orchestra_platform.adapters.base import resolve_binary_exists, run_probe_command
from orchestra_platform.config import OrchestraConfig, load_config
from orchestra_platform.db import StateStore
from orchestra_platform.models import (
    TERMINAL_TASK_STATUSES,
    ChangedFileSummary,
    DiffMode,
    OrchestraError,
    TaskRecord,
    TaskStatus,
    WorkerName,
    WorktreeDiffResult,
    WorktreeRecord,
    WorktreeStatus,
)
from orchestra_platform.security import redact_secrets, sanitize_env, truncate_output
from orchestra_platform.supervisor import is_process_alive
from orchestra_platform.worktree import WorktreeManager

logger = logging.getLogger(__name__)

_DEFAULT_HOST = "127.0.0.1"
_DEFAULT_PORT = 8765
_HEALTH_TTL_SEC = 20.0
_MAX_PROMPT_PREVIEW_CHARS = 360
_MAX_PROMPT_FULL_CHARS = 8000
_MAX_LOG_TAIL_LINES = 400
_HREF_SRC_RE = re.compile(r"""\b(href|src)=(["'])(/[^"'\s>]*)\2""")


def _find_static_dir() -> Path:
    """Resolve `plugin/sidecars/orchestra_board/` relative to env override or repository root."""
    if env_dir := os.environ.get("ORCHESTRA_UI_STATIC_DIR"):
        candidate = Path(env_dir).expanduser().resolve()
        if candidate.is_dir():
            return candidate

    repo_root = Path(__file__).resolve().parents[2]
    candidate = repo_root / "plugin" / "sidecars" / "orchestra_board"
    if candidate.is_dir():
        return candidate

    msg = f"Orchestra UI static directory not found at {candidate}"
    raise FileNotFoundError(msg)


def inject_sidecar_query_tokens(
    html: str,
    token: str | None,
    conversation_id: str | None = None,
) -> str:
    """Append `?token=...&conversationId=...` to root-relative `href`/`src` attributes."""
    clean_token = (token or "").strip()
    if not clean_token:
        return html

    query = f"token={quote(clean_token, safe='')}"
    clean_conv = (conversation_id or "").strip()
    if clean_conv:
        query += f"&conversationId={quote(clean_conv, safe='')}"

    def _replace(match: re.Match[str]) -> str:
        attr, quote_char, raw_url = match.group(1), match.group(2), match.group(3)
        if raw_url.startswith("//"):
            return match.group(0)
        base, *frag_parts = raw_url.split("#")
        fragment = f"#{'#'.join(frag_parts)}" if frag_parts else ""
        sep = "&" if "?" in base else "?"
        return f"{attr}={quote_char}{base}{sep}{query}{fragment}{quote_char}"

    return _HREF_SRC_RE.sub(_replace, html)


def _normalize_workspace_paths(raw_workspaces: str | None) -> list[Path]:
    """Parse comma-separated `file://` URIs or filesystem paths into resolved `Path` objects."""
    if not raw_workspaces:
        return []
    result: list[Path] = []
    for item in raw_workspaces.split(","):
        part = item.strip()
        if not part:
            continue
        if part.startswith("file://"):
            parsed = urlparse(part)
            fs_path = unquote(parsed.path)
        else:
            fs_path = part
        if not fs_path:
            continue
        try:
            resolved = Path(fs_path).expanduser().resolve()
        except OSError:
            continue
        if resolved not in result:
            result.append(resolved)
    return result


def _repo_matches_workspaces(repo_path_str: str, workspace_roots: list[Path]) -> bool:
    """Return True if `repo_path_str` lies inside or contains one of `workspace_roots`."""
    if not workspace_roots:
        return True
    try:
        repo = Path(repo_path_str).resolve()
    except OSError:
        return False
    return any(repo == ws or ws in repo.parents or repo in ws.parents for ws in workspace_roots)


def _parse_iso(ts: str | None) -> datetime | None:
    if not ts:
        return None
    try:
        dt = datetime.fromisoformat(ts)
    except ValueError:
        return None
    return dt if dt.tzinfo is not None else dt.replace(tzinfo=UTC)


def _duration_sec(task: TaskRecord, now: datetime) -> float | None:
    start = _parse_iso(task.started_at or task.created_at)
    if start is None:
        return None
    end = _parse_iso(task.finished_at) if task.finished_at else now
    if end is None:
        end = now
    return round(max(0.0, (end - start).total_seconds()), 1)


def _read_text_bounded(path: Path, max_chars: int) -> tuple[str, bool]:
    if not path.is_file():
        return "", False
    try:
        raw = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return "", False
    redacted = redact_secrets(raw.strip())
    return truncate_output(redacted, max_chars)


def _read_tail_lines(path: Path, max_lines: int, max_chars: int) -> tuple[str, bool]:
    if not path.is_file():
        return "", False
    try:
        size = path.stat().st_size
        with path.open("rb") as handle:
            if size > 262_144:
                handle.seek(size - 262_144)
            data = handle.read()
    except OSError:
        return "", False

    text = data.decode("utf-8", errors="replace")
    lines = text.splitlines()
    truncated_lines = len(lines) > max_lines or size > 262_144
    sliced = "\n".join(lines[-max_lines:])
    redacted = redact_secrets(sliced)
    bounded, truncated_chars = truncate_output(redacted, max_chars)
    return bounded, (truncated_lines or truncated_chars)


class OrchestraBoardProvider:
    """Read-only data aggregator over Orchestra Platform's SQLite WAL DB and run directories."""

    def __init__(self, config: OrchestraConfig | None = None) -> None:
        self.config = config if config is not None else load_config()
        self.adapters = build_default_adapters(self.config)
        self._health_lock = threading.Lock()
        self._health_cache: tuple[float, dict[str, Any]] | None = None

    def _db_ready(self) -> bool:
        return self.config.db_path.is_file()

    @contextmanager
    def _ro_conn(self) -> Iterator[sqlite3.Connection]:
        """Open `state.db` in pure read-only URI mode without triggering WAL mutations."""
        db_uri = f"{self.config.db_path.resolve().as_uri()}?mode=ro"
        conn = sqlite3.connect(db_uri, uri=True, timeout=5.0, check_same_thread=False)
        conn.row_factory = sqlite3.Row
        try:
            yield conn
        finally:
            conn.close()

    def _safe_query_tasks(self, limit: int = 80) -> list[TaskRecord]:
        if not self._db_ready():
            return []
        try:
            with self._ro_conn() as conn:
                rows = conn.execute(
                    "SELECT * FROM tasks ORDER BY created_at DESC LIMIT ?",
                    (limit,),
                ).fetchall()
            return [StateStore._row_to_task(r) for r in rows]
        except sqlite3.Error:
            return []

    def _safe_query_worktrees(self, include_cleaned: bool = True) -> list[WorktreeRecord]:
        if not self._db_ready():
            return []
        try:
            where_sql = "" if include_cleaned else "WHERE status != 'CLEANED'"
            with self._ro_conn() as conn:
                rows = conn.execute(
                    f"SELECT * FROM worktrees {where_sql} ORDER BY created_at DESC"
                ).fetchall()
            return [StateStore._row_to_worktree(r) for r in rows]
        except sqlite3.Error:
            return []

    def _safe_query_events(self, limit: int = 160) -> list[dict[str, Any]]:
        if not self._db_ready():
            return []
        try:
            with self._ro_conn() as conn:
                rows = conn.execute(
                    """
                    SELECT e.event_id, e.task_id, e.from_status, e.to_status, e.detail,
                           e.created_at, t.worker, t.model, t.worktree_id,
                           w.branch_name, w.repo_path
                    FROM task_events e
                    LEFT JOIN tasks t ON t.task_id = e.task_id
                    LEFT JOIN worktrees w ON w.worktree_id = t.worktree_id
                    ORDER BY e.event_id DESC
                    LIMIT ?
                    """,
                    (limit,),
                ).fetchall()
        except sqlite3.Error:
            return []

        items: list[dict[str, Any]] = []
        for r in reversed(rows):
            items.append(
                {
                    "seq": int(r["event_id"]),
                    "task_id": r["task_id"],
                    "from_status": r["from_status"],
                    "to_status": r["to_status"],
                    "detail": redact_secrets(str(r["detail"])) if r["detail"] else "",
                    "created_at": r["created_at"],
                    "worker": r["worker"] or "orchestra",
                    "model": r["model"],
                    "worktree_id": r["worktree_id"],
                    "branch_name": r["branch_name"],
                    "repo_path": r["repo_path"],
                }
            )
        return items

    def _safe_query_models(self) -> list[dict[str, Any]]:
        if not self._db_ready():
            return []
        try:
            with self._ro_conn() as conn:
                rows = conn.execute(
                    "SELECT * FROM model_catalog ORDER BY worker, model_id"
                ).fetchall()
            records = [StateStore._row_to_model(r) for r in rows]
        except sqlite3.Error:
            return []

        now_iso = datetime.now(UTC).isoformat()
        models: list[dict[str, Any]] = []
        for m in records:
            in_cooldown = bool(m.cooldown_until and m.cooldown_until > now_iso)
            models.append(
                {
                    "worker": m.worker.value,
                    "model_id": m.model_id,
                    "provider": m.provider,
                    "is_free": m.is_free,
                    "reasoning_levels": m.reasoning_levels,
                    "is_available": m.is_available,
                    "in_cooldown": in_cooldown,
                    "cooldown_until": m.cooldown_until,
                    "healthy": m.is_available and not in_cooldown,
                    "last_synced_at": m.last_synced_at,
                }
            )
        return models

    def _cached_worker_health(self) -> dict[str, Any]:
        now = time.monotonic()
        with self._health_lock:
            if self._health_cache is not None and (now - self._health_cache[0]) < _HEALTH_TTL_SEC:
                return self._health_cache[1]

        git_bin = self.config.binaries.git
        git_exists = resolve_binary_exists(git_bin)
        git_ver: str | None = None
        if git_exists:
            rc, out = run_probe_command(self.config, [git_bin, "--version"])
            if rc == 0 and out:
                git_ver = out.splitlines()[0].strip()

        workers: dict[str, Any] = {}
        for worker_name, adapter in self.adapters.items():
            status = adapter.healthcheck(check_auth=False)
            workers[worker_name.value] = status.model_dump(mode="json")

        payload = {
            "git": {
                "binary_path": git_bin,
                "binary_exists": git_exists,
                "version": git_ver,
            },
            "workers": workers,
        }
        with self._health_lock:
            self._health_cache = (now, payload)
        return payload

    def _git_readonly(
        self,
        args: list[str],
        *,
        cwd: Path,
        timeout: float = 4.0,
    ) -> subprocess.CompletedProcess[str]:
        env = sanitize_env(self.config.security.blocked_env_prefixes)
        env["GIT_OPTIONAL_LOCKS"] = "0"
        return subprocess.run(
            [self.config.binaries.git, *args],
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout,
            shell=False,
            check=False,
        )

    def _serialize_task(
        self,
        task: TaskRecord,
        wt_by_id: dict[str, WorktreeRecord],
        now: datetime,
    ) -> dict[str, Any]:
        run_dir = Path(task.run_dir)
        prompt_preview, prompt_truncated = _read_text_bounded(
            run_dir / "prompt.md",
            _MAX_PROMPT_PREVIEW_CHARS,
        )
        summary = ""
        result_path = run_dir / "result.json"
        if result_path.is_file():
            try:
                res_data = json.loads(result_path.read_text(encoding="utf-8", errors="replace"))
                msg = str(res_data.get("final_message") or "").strip()
                if msg:
                    summary, _ = truncate_output(redact_secrets(msg), 280)
            except (OSError, json.JSONDecodeError):
                pass
        if not summary and task.error_summary:
            summary, _ = truncate_output(redact_secrets(task.error_summary), 280)

        wt = wt_by_id.get(task.worktree_id)
        is_terminal = task.status in TERMINAL_TASK_STATUSES
        proc_alive = (
            is_process_alive(task.pid, task.proc_start_ticks)
            if not is_terminal and task.pid is not None
            else False
        )
        return {
            "task_id": task.task_id,
            "worktree_id": task.worktree_id,
            "branch_name": wt.branch_name if wt else None,
            "repo_path": wt.repo_path if wt else None,
            "repo_name": Path(wt.repo_path).name if wt else None,
            "worker": task.worker.value,
            "model": task.model,
            "worker_options": task.worker_options,
            "read_only": task.read_only,
            "status": task.status.value,
            "is_terminal": is_terminal,
            "pid": task.pid,
            "process_alive": proc_alive,
            "exit_code": task.exit_code,
            "timeout_sec": task.timeout_sec,
            "error_code": task.error_code,
            "error_summary": redact_secrets(task.error_summary) if task.error_summary else None,
            "prompt_preview": prompt_preview,
            "prompt_truncated": prompt_truncated,
            "summary": summary,
            "duration_sec": _duration_sec(task, now),
            "created_at": task.created_at,
            "started_at": task.started_at,
            "finished_at": task.finished_at,
        }

    def _serialize_worktree(self, wt: WorktreeRecord) -> dict[str, Any]:
        wt_path = Path(wt.worktree_path)
        exists_on_disk = wt_path.is_dir()
        changed_count: int | None = None
        if exists_on_disk and wt.status != WorktreeStatus.CLEANED:
            try:
                proc = self._git_readonly(["status", "--porcelain=v1"], cwd=wt_path, timeout=2.0)
                if proc.returncode == 0:
                    lines = [ln for ln in proc.stdout.splitlines() if ln.strip()]
                    changed_count = len(lines)
            except (OSError, subprocess.SubprocessError):
                changed_count = None

        return {
            "worktree_id": wt.worktree_id,
            "repo_path": wt.repo_path,
            "repo_name": Path(wt.repo_path).name,
            "worktree_path": wt.worktree_path,
            "branch_name": wt.branch_name,
            "base_ref": wt.base_ref,
            "base_commit_sha": wt.base_commit_sha,
            "status": wt.status.value,
            "active_task_id": wt.active_task_id,
            "detected_stacks": wt.detected_stacks,
            "exists_on_disk": exists_on_disk,
            "changed_files_count": changed_count,
            "created_at": wt.created_at,
            "cleaned_at": wt.cleaned_at,
        }

    def get_snapshot(
        self,
        *,
        etag: str | None = None,
        workspaces_raw: str | None = None,
        scope: str = "all",
    ) -> dict[str, Any]:
        """Build a full or `unchanged: true` snapshot of Orchestra state."""
        workspace_roots = _normalize_workspace_paths(workspaces_raw)
        filter_by_ws = scope == "workspace" and bool(workspace_roots)

        all_worktrees = self._safe_query_worktrees(include_cleaned=True)
        wt_by_id = {w.worktree_id: w for w in all_worktrees}

        if filter_by_ws:
            visible_worktrees = [
                w for w in all_worktrees if _repo_matches_workspaces(w.repo_path, workspace_roots)
            ]
        else:
            visible_worktrees = all_worktrees
        visible_wt_ids = {w.worktree_id for w in visible_worktrees}

        all_tasks = self._safe_query_tasks(limit=80)
        visible_tasks = (
            [t for t in all_tasks if t.worktree_id in visible_wt_ids]
            if filter_by_ws
            else all_tasks
        )

        all_events = self._safe_query_events(limit=160)
        visible_events = (
            [
                ev
                for ev in all_events
                if ev["worktree_id"] in visible_wt_ids
                or (ev["repo_path"] and _repo_matches_workspaces(ev["repo_path"], workspace_roots))
            ]
            if filter_by_ws
            else all_events
        )

        models = self._safe_query_models()
        health = self._cached_worker_health()

        active_global = sum(
            1 for t in all_tasks if t.status in (TaskStatus.PREPARING, TaskStatus.RUNNING)
        )
        max_slots = self.config.runtime.max_concurrent_tasks

        has_active_visible = any(
            t.status in (TaskStatus.PREPARING, TaskStatus.RUNNING) for t in visible_tasks
        )
        live_tick = int(time.time() // 2) if has_active_visible else 0
        sig_payload = json.dumps(
            {
                "db_exists": self._db_ready(),
                "scope": scope,
                "ws": [str(p) for p in workspace_roots],
                "tick": live_tick,
                "tasks": [
                    (
                        t.task_id,
                        t.status.value,
                        t.pid,
                        t.exit_code,
                        t.error_code,
                        t.started_at,
                        t.finished_at,
                    )
                    for t in visible_tasks
                ],
                "worktrees": [
                    (w.worktree_id, w.status.value, w.active_task_id, w.cleaned_at)
                    for w in visible_worktrees
                ],
                "last_event_seq": visible_events[-1]["seq"] if visible_events else 0,
                "models": [
                    (m["worker"], m["model_id"], m["healthy"], m["cooldown_until"])
                    for m in models
                ],
                "active_global": active_global,
            },
            sort_keys=True,
        )
        computed_etag = hashlib.sha256(sig_payload.encode("utf-8")).hexdigest()[:32]
        if etag and etag == computed_etag:
            return {"unchanged": True, "etag": computed_etag}

        now = datetime.now(UTC)
        serialized_tasks = [self._serialize_task(t, wt_by_id, now) for t in visible_tasks]
        serialized_worktrees = [
            self._serialize_worktree(w)
            for w in visible_worktrees
            if w.status != WorktreeStatus.CLEANED
        ]
        cleaned_count = sum(1 for w in visible_worktrees if w.status == WorktreeStatus.CLEANED)

        counts = {
            "running": sum(
                1 for t in visible_tasks if t.status in (TaskStatus.PREPARING, TaskStatus.RUNNING)
            ),
            "succeeded": sum(1 for t in visible_tasks if t.status == TaskStatus.SUCCEEDED),
            "failed": sum(
                1
                for t in visible_tasks
                if t.status
                in (
                    TaskStatus.FAILED,
                    TaskStatus.TIMED_OUT,
                    TaskStatus.LOST,
                    TaskStatus.REJECTED,
                )
            ),
            "cancelled": sum(1 for t in visible_tasks if t.status == TaskStatus.CANCELLED),
            "total_tasks": len(visible_tasks),
            "active_worktrees": sum(
                1 for w in visible_worktrees if w.status == WorktreeStatus.ACTIVE
            ),
            "idle_worktrees": sum(1 for w in visible_worktrees if w.status == WorktreeStatus.IDLE),
            "cleaned_worktrees": cleaned_count,
            "healthy_free_models": sum(1 for m in models if m["is_free"] and m["healthy"]),
            "total_models": len(models),
        }

        return {
            "etag": computed_etag,
            "db_ready": self._db_ready(),
            "db_path": str(self.config.db_path),
            "scope": scope,
            "workspace_roots": [str(p) for p in workspace_roots],
            "capacity": {
                "active_tasks": active_global,
                "max_concurrent_tasks": max_slots,
                "available_slots": max(0, max_slots - active_global),
            },
            "health": health,
            "counts": counts,
            "tasks": serialized_tasks,
            "worktrees": serialized_worktrees,
            "events": visible_events,
            "models": models,
        }

    def get_task_detail(self, task_id: str, tail_lines: int = 120) -> dict[str, Any]:
        """Return bounded, secret-redacted prompt, parsed result, events, and log tails."""
        if not task_id or not self._db_ready():
            raise OrchestraError("TASK_NOT_FOUND", f"Unknown task: {task_id}")
        with self._ro_conn() as conn:
            row = conn.execute("SELECT * FROM tasks WHERE task_id = ?", (task_id,)).fetchone()
            if row is None:
                raise OrchestraError("TASK_NOT_FOUND", f"Unknown task: {task_id}")
            task = StateStore._row_to_task(row)
            wt_row = conn.execute(
                "SELECT * FROM worktrees WHERE worktree_id = ?",
                (task.worktree_id,),
            ).fetchone()
            wt = StateStore._row_to_worktree(wt_row) if wt_row is not None else None
            ev_rows = conn.execute(
                "SELECT * FROM task_events WHERE task_id = ? ORDER BY event_id ASC",
                (task_id,),
            ).fetchall()

        bounded_lines = max(20, min(int(tail_lines), _MAX_LOG_TAIL_LINES))
        max_chars = self.config.security.max_output_chars
        run_dir = Path(task.run_dir)

        prompt_text, prompt_truncated = _read_text_bounded(
            run_dir / "prompt.md",
            _MAX_PROMPT_FULL_CHARS,
        )
        stdout_tail, stdout_truncated = _read_tail_lines(
            run_dir / "stdout.log",
            bounded_lines,
            max_chars,
        )
        stderr_tail, stderr_truncated = _read_tail_lines(
            run_dir / "stderr.log",
            bounded_lines,
            max_chars,
        )

        final_message = ""
        raw_metadata: dict[str, Any] = {}
        result_path = run_dir / "result.json"
        if result_path.is_file():
            try:
                result_data = json.loads(result_path.read_text(encoding="utf-8", errors="replace"))
                raw_msg = str(result_data.get("final_message") or "")
                final_message, _ = truncate_output(redact_secrets(raw_msg), max_chars)
                if isinstance(result_data.get("raw_metadata"), dict):
                    raw_metadata = result_data["raw_metadata"]
            except (OSError, json.JSONDecodeError):
                pass
        elif stdout_tail or stderr_tail:
            adapter = self.adapters.get(WorkerName(task.worker))
            if adapter is not None:
                parsed = adapter.parse_output(stdout_tail, stderr_tail, exit_code=task.exit_code)
                final_message, _ = truncate_output(redact_secrets(parsed.final_message), max_chars)
                raw_metadata = parsed.raw_metadata

        events = [
            {
                "event_id": int(r["event_id"]),
                "task_id": r["task_id"],
                "from_status": r["from_status"],
                "to_status": r["to_status"],
                "detail": redact_secrets(str(r["detail"])) if r["detail"] else None,
                "created_at": r["created_at"],
            }
            for r in ev_rows
        ]
        wt_dict = {wt.worktree_id: wt} if wt else {}

        return {
            "task": self._serialize_task(task, wt_dict, datetime.now(UTC)),
            "prompt": prompt_text,
            "prompt_truncated": prompt_truncated,
            "final_message": final_message,
            "stdout_tail": stdout_tail,
            "stdout_truncated": stdout_truncated,
            "stderr_tail": stderr_tail,
            "stderr_truncated": stderr_truncated,
            "raw_metadata": raw_metadata,
            "events": events,
        }

    def get_worktree_diff(self, worktree_id: str, mode: str = "stat") -> dict[str, Any]:
        """Return bounded, secret-redacted worktree diff (`stat`, `patch`, `conflict_check`)."""
        if not worktree_id or not self._db_ready():
            raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {worktree_id}")
        if mode not in ("stat", "patch", "conflict_check"):
            raise OrchestraError("INVALID_DIFF_MODE", f"Unsupported diff mode: {mode}")

        with self._ro_conn() as conn:
            wt_row = conn.execute(
                "SELECT * FROM worktrees WHERE worktree_id = ?",
                (worktree_id,),
            ).fetchone()
        if wt_row is None:
            raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {worktree_id}")
        wt = StateStore._row_to_worktree(wt_row)

        wt_path = Path(wt.worktree_path)
        repo_path = Path(wt.repo_path)
        if not wt_path.exists():
            raise OrchestraError(
                "WORKTREE_MISSING",
                f"Worktree directory missing on disk: {wt.worktree_path}",
            )

        diff_mode = DiffMode(mode)
        limit = self.config.security.max_output_chars

        status_proc = self._git_readonly(["status", "--porcelain=v1", "-uall"], cwd=wt_path)
        files = (
            WorktreeManager._parse_porcelain_status(status_proc.stdout)
            if status_proc.returncode == 0
            else []
        )
        committed_proc = self._git_readonly(
            ["diff", "--name-status", wt.base_commit_sha, "HEAD"],
            cwd=wt_path,
        )
        if committed_proc.returncode == 0:
            seen_paths = {f.path for f in files}
            for line in committed_proc.stdout.splitlines():
                parts = line.split("\t", 1)
                if len(parts) == 2 and parts[1] not in seen_paths:
                    files.append(ChangedFileSummary(status=parts[0], path=parts[1]))

        if diff_mode == DiffMode.STAT:
            stat_proc = self._git_readonly(["diff", "--stat", wt.base_commit_sha], cwd=wt_path)
            summary_raw = redact_secrets(stat_proc.stdout.strip())
            summary, truncated = truncate_output(summary_raw, limit)
            return WorktreeDiffResult(
                worktree_id=wt.worktree_id,
                branch_name=wt.branch_name,
                base_commit_sha=wt.base_commit_sha,
                mode=diff_mode,
                files=files,
                truncated=truncated,
                summary=summary or f"{len(files)} changed/untracked file(s).",
            ).model_dump(mode="json")

        if diff_mode == DiffMode.PATCH:
            patch_proc = self._git_readonly(["diff", wt.base_commit_sha], cwd=wt_path)
            patch_text = redact_secrets(patch_proc.stdout)
            bounded_patch, truncated = truncate_output(patch_text, limit)
            return WorktreeDiffResult(
                worktree_id=wt.worktree_id,
                branch_name=wt.branch_name,
                base_commit_sha=wt.base_commit_sha,
                mode=diff_mode,
                files=files,
                patch=bounded_patch,
                truncated=truncated,
                summary=f"{len(files)} changed/untracked file(s).",
            ).model_dump(mode="json")

        conflict_files: list[str] = []
        has_conflicts = False
        head_proc = self._git_readonly(["rev-parse", "HEAD"], cwd=repo_path)
        wt_head_proc = self._git_readonly(["rev-parse", "HEAD"], cwd=wt_path)
        head_sha = head_proc.stdout.strip()
        wt_head_sha = wt_head_proc.stdout.strip()

        if (
            head_proc.returncode == 0
            and wt_head_proc.returncode == 0
            and wt_head_sha != wt.base_commit_sha
            and head_sha != wt.base_commit_sha
        ):
            mt_proc = self._git_readonly(
                ["merge-tree", "--write-tree", "--name-only", head_sha, wt_head_sha],
                cwd=repo_path,
            )
            if mt_proc.returncode != 0 and "fatal:" not in mt_proc.stderr.lower():
                has_conflicts = True
                for line in mt_proc.stdout.splitlines()[1:]:
                    if line.strip() and not line.startswith("CONFLICT "):
                        conflict_files.append(line.strip())

        if head_proc.returncode == 0 and files and head_sha != wt.base_commit_sha:
            upstream = self._git_readonly(
                ["diff", "--name-only", f"{wt.base_commit_sha}..{head_sha}"],
                cwd=repo_path,
            )
            if upstream.returncode == 0:
                upstream_set = set(upstream.stdout.splitlines())
                for entry in files:
                    if entry.path in upstream_set and entry.path not in conflict_files:
                        has_conflicts = True
                        conflict_files.append(entry.path)

        return WorktreeDiffResult(
            worktree_id=wt.worktree_id,
            branch_name=wt.branch_name,
            base_commit_sha=wt.base_commit_sha,
            mode=diff_mode,
            files=files,
            has_conflicts=has_conflicts,
            conflict_files=conflict_files,
            summary=(
                f"Potential conflicts on {len(conflict_files)} file(s)."
                if has_conflicts
                else "No merge conflicts detected against current HEAD."
            ),
        ).model_dump(mode="json")


def create_sidecar_http_server(
    provider: OrchestraBoardProvider,
    *,
    static_dir: Path,
    host: str = _DEFAULT_HOST,
    port: int = _DEFAULT_PORT,
    ui_token: str | None = None,
) -> ThreadingHTTPServer:
    """Create a loopback `ThreadingHTTPServer` serving the Orchestra Aux Pane UI."""
    static_files: dict[str, tuple[str, str]] = {
        "/styles.css": ("styles.css", "text/css; charset=utf-8"),
        "/app.js": ("app.js", "application/javascript; charset=utf-8"),
        "/preload.js": ("preload.js", "application/javascript; charset=utf-8"),
    }

    class SidecarRequestHandler(BaseHTTPRequestHandler):
        server_version = "OrchestraSidecar/0.1"

        def log_message(self, fmt: str, *args: Any) -> None:
            logger.debug("%s - %s", self.address_string(), fmt % args)

        def _send_bytes(
            self,
            body: bytes,
            *,
            status: int = HTTPStatus.OK,
            content_type: str = "application/json; charset=utf-8",
        ) -> None:
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Access-Control-Allow-Methods", "GET, OPTIONS")
            self.send_header("Access-Control-Allow-Headers", "Content-Type, X-Sidecar-Token")
            self.end_headers()
            self.wfile.write(body)

        def _send_json(self, payload: Any, *, status: int = HTTPStatus.OK) -> None:
            encoded = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self._send_bytes(encoded, status=status)

        def do_OPTIONS(self) -> None:  # noqa: N802
            self._send_bytes(b"", status=HTTPStatus.NO_CONTENT, content_type="text/plain")

        def do_GET(self) -> None:  # noqa: N802
            parsed = urlparse(self.path)
            pathname = parsed.path or "/"
            qs = parse_qs(parsed.query)

            def _q(name: str, default: str = "") -> str:
                vals = qs.get(name)
                return vals[0] if vals else default

            try:
                if pathname in ("/", "/index.html"):
                    html_raw = (static_dir / "index.html").read_text(encoding="utf-8")
                    header_tok = self.headers.get("X-Sidecar-Token", "").strip()
                    effective_tok = _q("token").strip() or header_tok or ui_token
                    conv_id = _q("conversationId").strip()
                    rendered = inject_sidecar_query_tokens(html_raw, effective_tok, conv_id)
                    self._send_bytes(
                        rendered.encode("utf-8"),
                        content_type="text/html; charset=utf-8",
                    )
                    return

                if pathname in static_files:
                    filename, content_type = static_files[pathname]
                    raw_bytes = (static_dir / filename).read_bytes()
                    self._send_bytes(raw_bytes, content_type=content_type)
                    return

                if pathname == "/api/orchestra":
                    snap = provider.get_snapshot(
                        etag=_q("etag") or None,
                        workspaces_raw=_q("workspaces") or None,
                        scope=_q("scope", "all"),
                    )
                    self._send_json(snap)
                    return

                if pathname == "/api/orchestra/task":
                    task_id = _q("taskId").strip()
                    tail_str = _q("tailLines", "120")
                    tail_lines = int(tail_str) if tail_str.isdigit() else 120
                    detail = provider.get_task_detail(task_id, tail_lines=tail_lines)
                    self._send_json(detail)
                    return

                if pathname == "/api/orchestra/diff":
                    worktree_id = _q("worktreeId").strip()
                    mode = _q("mode", "stat").strip() or "stat"
                    diff = provider.get_worktree_diff(worktree_id, mode=mode)
                    self._send_json(diff)
                    return

                if pathname == "/healthz":
                    self._send_json({"ok": True})
                    return

                self._send_json({"error": "Not Found"}, status=HTTPStatus.NOT_FOUND)
            except OrchestraError as exc:
                status_code = (
                    HTTPStatus.NOT_FOUND
                    if exc.code.endswith("_NOT_FOUND")
                    else HTTPStatus.BAD_REQUEST
                )
                self._send_json(exc.to_dict(), status=status_code)
            except Exception as exc:  # pragma: no cover - defensive boundary
                logger.exception("Unhandled sidecar request error on %s", pathname)
                self._send_json(
                    {"error_code": "INTERNAL_ERROR", "message": str(exc)},
                    status=HTTPStatus.INTERNAL_SERVER_ERROR,
                )

    return ThreadingHTTPServer((host, port), SidecarRequestHandler)


def main(argv: list[str] | None = None) -> int:
    """CLI entrypoint for the Orchestra UI sidecar (`orchestra-ui-sidecar`)."""
    parser = argparse.ArgumentParser(description="Run the Orchestra Platform Aux Pane UI sidecar.")
    parser.add_argument(
        "--config",
        type=Path,
        default=None,
        help="Optional path to Orchestra TOML config file.",
    )
    parser.add_argument(
        "--host",
        default=_DEFAULT_HOST,
        help="Loopback bind host (default: 127.0.0.1).",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=None,
        help="Bind port (defaults to ANTIGRAVITY_SIDECAR_WEB_PORT or 8765).",
    )
    parser.add_argument(
        "--static-dir",
        type=Path,
        default=None,
        help="Optional path to static web assets directory.",
    )
    args = parser.parse_args(argv)

    logging.basicConfig(
        level=logging.INFO,
        stream=sys.stderr,
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )

    env_port = os.environ.get("ANTIGRAVITY_SIDECAR_WEB_PORT", "").strip()
    port = (
        args.port
        if args.port is not None
        else (int(env_port) if env_port.isdigit() else _DEFAULT_PORT)
    )
    ui_token = os.environ.get("ANTIGRAVITY_SIDECAR_UI_TOKEN")

    config = load_config(args.config)
    static_dir = args.static_dir.resolve() if args.static_dir else _find_static_dir()
    provider = OrchestraBoardProvider(config)

    server = create_sidecar_http_server(
        provider,
        static_dir=static_dir,
        host=args.host,
        port=port,
        ui_token=ui_token,
    )
    actual_port = server.server_address[1]
    logger.info("Orchestra UI sidecar listening on http://%s:%d", args.host, actual_port)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
