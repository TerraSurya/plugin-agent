"""Base protocol, shared schemas, and helpers for worker CLI adapters."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Protocol, runtime_checkable

from pydantic import BaseModel, Field

from orchestra_platform.config import OrchestraConfig
from orchestra_platform.models import OrchestraError, WorkerName
from orchestra_platform.security import redact_secrets, sanitize_env, truncate_output

_RATE_LIMIT_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"\b429\b"),
    re.compile(r"rate[\s_-]*limit", re.IGNORECASE),
    re.compile(r"too many requests", re.IGNORECASE),
    re.compile(r"quota exceeded", re.IGNORECASE),
    re.compile(r"insufficient_quota", re.IGNORECASE),
    re.compile(r"usage limit", re.IGNORECASE),
)

_AUTH_ERROR_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"\b401\b"),
    re.compile(r"\bunauthorized\b", re.IGNORECASE),
    re.compile(r"authentication\s+(failed|required|error)", re.IGNORECASE),
    re.compile(r"auth\s+expired", re.IGNORECASE),
    re.compile(r"invalid[\s_]+api[\s_]+key", re.IGNORECASE),
    re.compile(r"token\s+(has\s+)?expired", re.IGNORECASE),
    re.compile(r"not\s+logged\s+in", re.IGNORECASE),
    re.compile(r"login\s+required", re.IGNORECASE),
    re.compile(r"re-?authenticate", re.IGNORECASE),
)

_MODEL_UNAVAILABLE_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"model[\s_-]+not[\s_-]+found", re.IGNORECASE),
    re.compile(r"providermodelnotfound", re.IGNORECASE),
    re.compile(r"unknown\s+model", re.IGNORECASE),
    re.compile(r"model\s+(is\s+)?(currently\s+)?unavailable", re.IGNORECASE),
    re.compile(r"unsupported\s+model", re.IGNORECASE),
    re.compile(r"no\s+such\s+model", re.IGNORECASE),
)

_MAX_ERROR_SUMMARY_CHARS = 1000


@dataclass(slots=True)
class AdapterCommand:
    """Subprocess invocation specification produced by a WorkerAdapter."""

    argv: list[str]
    env: dict[str, str]
    metadata: dict[str, Any] = field(default_factory=dict)
    cwd: Path | None = None


@dataclass(slots=True)
class ParsedWorkerOutput:
    """Normalized execution output and failure classification for a worker run."""

    final_message: str = ""
    error_code: str | None = None
    error_summary: str | None = None
    is_rate_limited: bool = False
    is_auth_error: bool = False
    is_model_unavailable: bool = False
    events_count: int = 0
    raw_metadata: dict[str, Any] = field(default_factory=dict)


class WorkerCapabilities(BaseModel):
    """Native execution controls and capabilities exposed by a worker CLI."""

    worker: WorkerName
    supports_read_only: bool = True
    supports_model_override: bool = True
    native_options: dict[str, Any] = Field(default_factory=dict)
    default_options: dict[str, Any] = Field(default_factory=dict)
    execution_topology: str = "one-shot"
    notes: str = ""


class WorkerHealthStatus(BaseModel):
    """Availability, version, auth check, and capabilities for a worker CLI."""

    worker: WorkerName
    binary_path: str
    binary_exists: bool
    version: str | None = None
    auth_checked: bool = False
    auth_ok: bool | None = None
    auth_detail: str | None = None
    capabilities: WorkerCapabilities


@runtime_checkable
class WorkerAdapter(Protocol):
    """Contract implemented by each native coding CLI adapter."""

    worker: WorkerName

    def capabilities(self) -> WorkerCapabilities:
        """Describe native worker flags, defaults, and execution topology."""
        ...

    def healthcheck(self, check_auth: bool = False) -> WorkerHealthStatus:
        """Inspect binary presence, CLI version, and optional auth readiness."""
        ...

    def build_command(
        self,
        prompt: str,
        worktree_path: Path,
        run_dir: Path,
        *,
        model: str | None = None,
        read_only: bool = False,
        worker_options: Mapping[str, Any] | None = None,
        base_env: Mapping[str, str] | None = None,
    ) -> AdapterCommand:
        """Validate native options and construct a safe `shell=False` command."""
        ...

    def parse_output(
        self,
        stdout_text: str,
        stderr_text: str = "",
        exit_code: int | None = None,
    ) -> ParsedWorkerOutput:
        """Extract final assistant text and classify auth/rate-limit/model errors."""
        ...


def reject_disallowed_options(
    worker: WorkerName,
    raw_options: Mapping[str, Any] | None,
    *,
    allowed_keys: frozenset[str],
    foreign_worker_name: str,
    foreign_keys: frozenset[str],
) -> dict[str, Any]:
    """Validate option keys, rejecting foreign-platform and unknown options explicitly."""
    if not raw_options:
        return {}

    foreign_present = sorted(
        key for key in raw_options if key in foreign_keys and raw_options[key] is not None
    )
    if foreign_present:
        joined = ", ".join(foreign_present)
        raise OrchestraError(
            "INVALID_WORKER_OPTIONS",
            (
                f"Worker '{worker.value}' does not accept {foreign_worker_name}-only "
                f"option(s): {joined}."
            ),
            {"worker": worker.value, "rejected_options": foreign_present},
        )

    unknown_present = sorted(
        key
        for key in raw_options
        if key not in allowed_keys and key not in foreign_keys and raw_options[key] is not None
    )
    if unknown_present:
        joined = ", ".join(unknown_present)
        raise OrchestraError(
            "INVALID_WORKER_OPTIONS",
            f"Unknown option(s) for worker '{worker.value}': {joined}.",
            {"worker": worker.value, "unknown_options": unknown_present},
        )

    return {k: v for k, v in raw_options.items() if k in allowed_keys and v is not None}


def resolve_binary_exists(binary: str) -> bool:
    """Return True if an absolute path is executable or a command exists on PATH."""
    candidate = Path(binary)
    if candidate.is_absolute() or os.sep in binary:
        return candidate.is_file() and os.access(candidate, os.X_OK)
    return shutil.which(binary) is not None


def run_probe_command(
    config: OrchestraConfig,
    argv: Sequence[str],
    *,
    timeout_sec: float = 5.0,
) -> tuple[int | None, str]:
    """Run a short, non-interactive CLI probe (`--version`, `login status`, etc.)."""
    env = sanitize_env(config.security.blocked_env_prefixes)
    try:
        proc = subprocess.run(
            list(argv),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout_sec,
            env=env,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return None, redact_secrets(str(exc))

    combined = "\n".join(part for part in (proc.stdout.strip(), proc.stderr.strip()) if part)
    bounded, _ = truncate_output(redact_secrets(combined), _MAX_ERROR_SUMMARY_CHARS)
    return proc.returncode, bounded


def classify_worker_error(
    *,
    diagnostic_texts: Sequence[str],
    exit_code: int | None,
    has_explicit_error: bool,
) -> tuple[str | None, str | None, bool, bool, bool]:
    """Classify worker failure signals into structured error flags and summary."""
    combined = "\n".join(t.strip() for t in diagnostic_texts if t and t.strip())
    is_rate_limited = any(p.search(combined) for p in _RATE_LIMIT_PATTERNS)
    is_auth_error = any(p.search(combined) for p in _AUTH_ERROR_PATTERNS)
    is_model_unavailable = any(p.search(combined) for p in _MODEL_UNAVAILABLE_PATTERNS)

    error_code: str | None = None
    if is_auth_error:
        error_code = "WORKER_AUTH_EXPIRED"
    elif is_rate_limited:
        error_code = "WORKER_RATE_LIMITED"
    elif is_model_unavailable:
        error_code = "WORKER_MODEL_UNAVAILABLE"
    elif has_explicit_error or (exit_code is not None and exit_code != 0):
        error_code = "WORKER_FAILED"

    if error_code is None:
        return None, None, False, False, False

    summary_source = combined or f"Worker exited with code {exit_code}."
    bounded_summary, _ = truncate_output(redact_secrets(summary_source), _MAX_ERROR_SUMMARY_CHARS)
    return error_code, bounded_summary, is_rate_limited, is_auth_error, is_model_unavailable
