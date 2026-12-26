"""Security guardrails: path allowlist, env sanitization, and secret redaction."""

from __future__ import annotations

import os
import re
from collections.abc import Mapping, Sequence
from pathlib import Path

from orchestra_platform.models import OrchestraError

SENSITIVE_DIR_NAMES: frozenset[str] = frozenset({".ssh", ".gnupg", ".gemini", ".aws"})

_SECRET_PATTERNS: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\bsk-[A-Za-z0-9_\-]{16,}\b"), "sk-[REDACTED]"),
    (re.compile(r"\bgh[pousr]_[A-Za-z0-9_]{16,}\b"), "gh_[REDACTED]"),
    (re.compile(r"\bAIza[0-9A-Za-z_\-]{20,}\b"), "AIza[REDACTED]"),
    (re.compile(r"\bxox[baprs]-[0-9A-Za-z\-]{10,}\b"), "xox-[REDACTED]"),
    (re.compile(r"(?i)\b(Bearer\s+)[A-Za-z0-9\-._~+/]+=*"), r"\1[REDACTED]"),
)


def validate_repo_path(repo_path: str | Path, allowed_roots: Sequence[Path]) -> Path:
    """Resolve `repo_path`, reject symlink escapes, and verify it is a Git repository."""
    if not allowed_roots:
        raise OrchestraError(
            "REPO_NOT_ALLOWED",
            "No allowed repository roots are configured.",
        )

    raw_path = Path(repo_path).expanduser()
    try:
        resolved = raw_path.resolve(strict=True)
    except OSError as exc:
        raise OrchestraError(
            "REPO_NOT_ALLOWED",
            f"Repository path does not exist or cannot be resolved: {repo_path}",
        ) from exc

    if not resolved.is_dir():
        raise OrchestraError(
            "REPO_NOT_ALLOWED",
            f"Repository path is not a directory: {resolved}",
        )

    if any(part in SENSITIVE_DIR_NAMES for part in resolved.parts):
        raise OrchestraError(
            "REPO_NOT_ALLOWED",
            f"Refusing to operate inside sensitive directory: {resolved}",
        )

    resolved_roots = [root.expanduser().resolve() for root in allowed_roots]
    if not any(resolved.is_relative_to(root) for root in resolved_roots):
        raise OrchestraError(
            "REPO_NOT_ALLOWED",
            f"Repository path {resolved} is outside allowed_repo_roots.",
            {"allowed_roots": [str(r) for r in resolved_roots]},
        )

    if not (resolved / ".git").exists():
        raise OrchestraError(
            "NOT_A_GIT_REPO",
            f"Directory {resolved} does not contain a .git directory or file.",
        )

    return resolved


def validate_worktree_subpath(worktree_path: Path, candidate: str | Path) -> Path:
    """Ensure a relative or absolute path resolves strictly inside `worktree_path`."""
    wt_root = worktree_path.resolve(strict=True)
    target = Path(candidate)
    resolved_target = (wt_root / target).resolve() if not target.is_absolute() else target.resolve()

    if not resolved_target.is_relative_to(wt_root):
        raise OrchestraError(
            "PATH_TRAVERSAL_BLOCKED",
            f"Path {candidate} escapes worktree root {wt_root}.",
        )
    return resolved_target


def sanitize_env(
    blocked_prefixes: Sequence[str],
    *,
    base_env: Mapping[str, str] | None = None,
    extra_env: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Build a least-privilege environment dictionary for worker subprocesses."""
    source = os.environ if base_env is None else base_env
    upper_prefixes = tuple(prefix.upper() for prefix in blocked_prefixes)

    cleaned: dict[str, str] = {}
    for key, value in source.items():
        if key.upper().startswith(upper_prefixes):
            continue
        cleaned[key] = value

    # Guarantee non-interactive behavior for Git and CLI tools.
    cleaned["GIT_TERMINAL_PROMPT"] = "0"
    cleaned["TERM"] = "dumb"
    cleaned["NO_COLOR"] = "1"

    if extra_env:
        cleaned.update(extra_env)
    return cleaned


def redact_secrets(text: str) -> str:
    """Scrub common API key and bearer token patterns from logs or diffs."""
    redacted = text
    for pattern, replacement in _SECRET_PATTERNS:
        redacted = pattern.sub(replacement, redacted)
    return redacted


def truncate_output(text: str, max_chars: int) -> tuple[str, bool]:
    """Bound text length to `max_chars`, indicating whether truncation occurred."""
    if len(text) <= max_chars:
        return text, False
    notice = f"\n\n... [TRUNCATED: {len(text) - max_chars} chars omitted] ..."
    keep = max(0, max_chars - len(notice))
    return text[:keep] + notice, True
