"""Unit tests for security guardrails."""

from __future__ import annotations

from pathlib import Path

import pytest

from orchestra_platform.models import OrchestraError
from orchestra_platform.security import (
    redact_secrets,
    sanitize_env,
    truncate_output,
    validate_repo_path,
    validate_worktree_subpath,
)


def test_validate_repo_path_accepts_allowed_git_repo(temp_git_repo: Path) -> None:
    resolved = validate_repo_path(temp_git_repo, [temp_git_repo.parent])
    assert resolved == temp_git_repo.resolve()


def test_validate_repo_path_rejects_outside_root(tmp_path: Path, temp_git_repo: Path) -> None:
    outside = tmp_path / "outside-repo"
    outside.mkdir()
    (outside / ".git").mkdir()

    with pytest.raises(OrchestraError) as exc_info:
        validate_repo_path(outside, [temp_git_repo.parent])
    assert exc_info.value.code == "REPO_NOT_ALLOWED"


def test_validate_repo_path_rejects_symlink_escape(tmp_path: Path, temp_git_repo: Path) -> None:
    outside = tmp_path / "outside-secret"
    outside.mkdir()
    (outside / ".git").mkdir()

    symlink_inside = temp_git_repo.parent / "escaped-link"
    symlink_inside.symlink_to(outside)

    with pytest.raises(OrchestraError) as exc_info:
        validate_repo_path(symlink_inside, [temp_git_repo.parent])
    assert exc_info.value.code == "REPO_NOT_ALLOWED"


def test_validate_repo_path_rejects_non_git_dir(temp_git_repo: Path) -> None:
    plain_dir = temp_git_repo.parent / "not-a-repo"
    plain_dir.mkdir()

    with pytest.raises(OrchestraError) as exc_info:
        validate_repo_path(plain_dir, [temp_git_repo.parent])
    assert exc_info.value.code == "NOT_A_GIT_REPO"


def test_validate_worktree_subpath_blocks_traversal(tmp_path: Path) -> None:
    wt = tmp_path / "wt"
    wt.mkdir()
    (wt / "src").mkdir()

    safe = validate_worktree_subpath(wt, "src/main.py")
    assert safe == (wt / "src" / "main.py").resolve()

    with pytest.raises(OrchestraError) as exc_info:
        validate_worktree_subpath(wt, "../../etc/passwd")
    assert exc_info.value.code == "PATH_TRAVERSAL_BLOCKED"


def test_sanitize_env_strips_blocked_prefixes() -> None:
    env = sanitize_env(
        ["AWS_", "GITHUB_TOKEN"],
        base_env={
            "PATH": "/usr/bin",
            "AWS_SECRET_ACCESS_KEY": "supersecret",
            "GITHUB_TOKEN": "ghp_12345678901234567890",
            "OPENAI_API_KEY": "sk-keep",
        },
    )
    assert "AWS_SECRET_ACCESS_KEY" not in env
    assert "GITHUB_TOKEN" not in env
    assert env["OPENAI_API_KEY"] == "sk-keep"
    assert env["GIT_TERMINAL_PROMPT"] == "0"


def test_redact_secrets_and_truncate() -> None:
    raw = "key=sk-abcdefghijklmnop12345 token=ghp_1234567890abcdef1234 auth=Bearer abcDEF123"
    redacted = redact_secrets(raw)
    assert "abcdefghijklmnop12345" not in redacted
    assert "ghp_1234567890" not in redacted
    assert "abcDEF123" not in redacted

    bounded, truncated = truncate_output("x" * 500, 120)
    assert truncated is True
    assert len(bounded) <= 120
