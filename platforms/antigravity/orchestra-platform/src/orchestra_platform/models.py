"""Domain models, enums, and structured errors for Orchestra Platform."""

from __future__ import annotations

from enum import StrEnum
from typing import Any, Literal

from pydantic import BaseModel, Field


class WorkerName(StrEnum):
    """Supported headless coding agent workers."""

    CODEX = "codex"
    OPENCODE = "opencode"


class TaskStatus(StrEnum):
    """Lifecycle states for a dispatched worker task."""

    QUEUED = "QUEUED"
    PREPARING = "PREPARING"
    RUNNING = "RUNNING"
    SUCCEEDED = "SUCCEEDED"
    FAILED = "FAILED"
    TIMED_OUT = "TIMED_OUT"
    CANCELLED = "CANCELLED"
    LOST = "LOST"
    REJECTED = "REJECTED"


TERMINAL_TASK_STATUSES: frozenset[TaskStatus] = frozenset(
    {
        TaskStatus.SUCCEEDED,
        TaskStatus.FAILED,
        TaskStatus.TIMED_OUT,
        TaskStatus.CANCELLED,
        TaskStatus.LOST,
        TaskStatus.REJECTED,
    }
)


class WorktreeStatus(StrEnum):
    """Lifecycle states for a managed Git worktree."""

    ACTIVE = "ACTIVE"
    IDLE = "IDLE"
    CLEANED = "CLEANED"
    BROKEN = "BROKEN"


class DiffMode(StrEnum):
    """Supported worktree diff inspection modes."""

    STAT = "stat"
    PATCH = "patch"
    CONFLICT_CHECK = "conflict_check"


class OrchestraError(Exception):
    """Structured domain error serialized cleanly to MCP callers."""

    def __init__(
        self,
        code: str,
        message: str,
        details: dict[str, Any] | None = None,
    ) -> None:
        super().__init__(message)
        self.code = code
        self.message = message
        self.details = details or {}

    def to_dict(self) -> dict[str, Any]:
        """Return a JSON-serializable representation of the error."""
        payload: dict[str, Any] = {"error_code": self.code, "message": self.message}
        if self.details:
            payload["details"] = self.details
        return payload


class CodexWorkerOptions(BaseModel):
    """Native execution controls exposed by Codex CLI (`codex exec`)."""

    sandbox: Literal["workspace-write", "read-only"] = "workspace-write"
    reasoning_effort: Literal["low", "medium", "high", "xhigh", "max", "ultra"] | None = None
    network_access: bool = False


class OpenCodeWorkerOptions(BaseModel):
    """Native execution controls exposed by OpenCode CLI (`opencode run`)."""

    agent: Literal["build", "plan", "explore", "general"] = "build"
    thinking: bool = False


class WorktreeRecord(BaseModel):
    """Persistent state of a managed Git worktree."""

    worktree_id: str
    repo_path: str
    worktree_path: str
    branch_name: str
    base_ref: str
    base_commit_sha: str
    status: WorktreeStatus
    active_task_id: str | None = None
    detected_stacks: list[str] = Field(default_factory=list)
    created_at: str
    cleaned_at: str | None = None


class TaskRecord(BaseModel):
    """Persistent state of a worker execution task."""

    task_id: str
    idempotency_key: str | None = None
    worktree_id: str
    worker: WorkerName
    model: str | None = None
    worker_options: dict[str, Any] = Field(default_factory=dict)
    read_only: bool = False
    prompt_sha256: str
    status: TaskStatus
    pid: int | None = None
    pgid: int | None = None
    proc_start_ticks: int | None = None
    exit_code: int | None = None
    timeout_sec: int = 600
    run_dir: str
    error_code: str | None = None
    error_summary: str | None = None
    created_at: str
    started_at: str | None = None
    finished_at: str | None = None


class TaskEventRecord(BaseModel):
    """Audit event for a task state transition."""

    event_id: int
    task_id: str
    from_status: TaskStatus | None = None
    to_status: TaskStatus
    detail: str | None = None
    created_at: str


class ModelCatalogRecord(BaseModel):
    """Cached metadata for an available worker model."""

    worker: WorkerName
    model_id: str
    provider: str
    is_free: bool = False
    reasoning_levels: list[str] = Field(default_factory=list)
    is_available: bool = True
    cooldown_until: str | None = None
    raw_metadata_json: str | None = None
    last_synced_at: str


class ChangedFileSummary(BaseModel):
    """Git status entry for a file in a worktree."""

    status: str
    path: str


class WorktreeDiffResult(BaseModel):
    """Bounded summary and optional patch of changes inside a worktree."""

    worktree_id: str
    branch_name: str
    base_commit_sha: str
    mode: DiffMode
    files: list[ChangedFileSummary] = Field(default_factory=list)
    patch: str | None = None
    truncated: bool = False
    has_conflicts: bool | None = None
    conflict_files: list[str] = Field(default_factory=list)
    summary: str = ""
