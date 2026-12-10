"""Integration tests for concurrent stack-agnostic Git worktree operations."""

from __future__ import annotations

import asyncio
import subprocess
from pathlib import Path

import pytest

from orchestra_platform.config import OrchestraConfig
from orchestra_platform.db import StateStore
from orchestra_platform.models import DiffMode, OrchestraError
from orchestra_platform.worktree import WorktreeManager


def _git(cwd: Path, *args: str) -> None:
    subprocess.run(
        ["git", *args],
        cwd=cwd,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        check=True,
    )


async def test_parallel_worktree_prepare_diff_and_cleanup(
    test_config: OrchestraConfig,
    state_store: StateStore,
    temp_git_repo: Path,
) -> None:
    manager = WorktreeManager(test_config, state_store)

    worktrees = await asyncio.gather(
        *(
            manager.prepare_worktree(temp_git_repo, task_slug=f"parallel-{i}")
            for i in range(5)
        )
    )
    assert len(worktrees) == 5
    branches = {wt.branch_name for wt in worktrees}
    assert len(branches) == 5
    for wt in worktrees:
        wt_dir = Path(wt.worktree_path)
        assert wt_dir.exists()
        assert wt.detected_stacks == ["python"]
        assert not wt_dir.is_relative_to(temp_git_repo)

    # Modify a file in worktree 0 including a fake secret to verify redaction.
    wt0 = worktrees[0]
    wt0_app = Path(wt0.worktree_path) / "app.py"
    wt0_app.write_text(
        "def hello() -> str:\n    token = 'sk-secretkey1234567890abcdef'\n    return token\n",
        encoding="utf-8",
    )
    (Path(wt0.worktree_path) / "notes.txt").write_text("untracked\n", encoding="utf-8")

    stat_res = await manager.diff_worktree(wt0.worktree_id, mode=DiffMode.STAT)
    assert {f.path for f in stat_res.files} == {"app.py", "notes.txt"}

    patch_res = await manager.diff_worktree(wt0.worktree_id, mode=DiffMode.PATCH)
    assert patch_res.patch is not None
    assert "sk-secretkey1234567890abcdef" not in patch_res.patch
    assert "sk-[REDACTED]" in patch_res.patch

    # Advance main repo HEAD on app.py to test conflict detection.
    (temp_git_repo / "app.py").write_text(
        "def hello() -> str:\n    return 'upstream'\n",
        encoding="utf-8",
    )
    _git(temp_git_repo, "add", "app.py")
    _git(temp_git_repo, "commit", "-m", "upstream change")

    conflict_res = await manager.diff_worktree(wt0.worktree_id, mode=DiffMode.CONFLICT_CHECK)
    assert conflict_res.has_conflicts is True
    assert "app.py" in conflict_res.conflict_files

    # Dirty worktree cleanup refuses without force=True.
    with pytest.raises(OrchestraError) as exc_info:
        await manager.cleanup_worktree(wt0.worktree_id, force=False)
    assert exc_info.value.code == "DIRTY_WORKTREE_CLEANUP"

    # Cleanup all worktrees cleanly (force=True on dirty wt0, normal on clean wt1..4).
    for idx, wt in enumerate(worktrees):
        res = await manager.cleanup_worktree(wt.worktree_id, force=(idx == 0), delete_branch=True)
        assert res["status"] == "CLEANED"
        assert not Path(wt.worktree_path).exists()
