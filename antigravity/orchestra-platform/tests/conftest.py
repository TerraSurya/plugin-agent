"""Shared pytest fixtures for Orchestra Platform tests."""

from __future__ import annotations

import subprocess
from pathlib import Path

import pytest

from orchestra_platform.config import OrchestraConfig, RuntimeConfig, SecurityConfig
from orchestra_platform.db import StateStore


def run_git_cmd(cwd: Path, *args: str) -> str:
    """Execute a git command cleanly inside a test fixture."""
    proc = subprocess.run(
        ["git", *args],
        cwd=cwd,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        check=True,
    )
    return proc.stdout.strip()


@pytest.fixture()
def temp_git_repo(tmp_path: Path) -> Path:
    """Create a real initialized Git repository inside tmp_path."""
    repo = tmp_path / "workspace" / "sample-repo"
    repo.mkdir(parents=True)
    run_git_cmd(repo, "init")
    run_git_cmd(repo, "config", "user.name", "Test User")
    run_git_cmd(repo, "config", "user.email", "test@example.com")
    (repo / "pyproject.toml").write_text('[project]\nname = "sample-repo"\n', encoding="utf-8")
    (repo / "app.py").write_text("def hello() -> str:\n    return 'world'\n", encoding="utf-8")
    run_git_cmd(repo, "add", ".")
    run_git_cmd(repo, "commit", "-m", "initial commit")
    return repo


@pytest.fixture()
def test_config(tmp_path: Path, temp_git_repo: Path) -> OrchestraConfig:
    """Build an isolated OrchestraConfig rooted inside tmp_path."""
    return OrchestraConfig(
        runtime=RuntimeConfig(
            data_dir=tmp_path / "data",
            max_concurrent_tasks=3,
        ),
        security=SecurityConfig(
            allowed_repo_roots=[temp_git_repo.parent],
            max_output_chars=2000,
        ),
    )


@pytest.fixture()
def state_store(test_config: OrchestraConfig) -> StateStore:
    """Initialize and return an isolated SQLite WAL StateStore."""
    store = StateStore(test_config.db_path)
    store.initialize()
    return store
