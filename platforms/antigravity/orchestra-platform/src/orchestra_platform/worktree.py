"""Stack-agnostic Git worktree lifecycle manager with per-repo advisory locking."""

from __future__ import annotations

import asyncio
import fcntl
import hashlib
import re
import subprocess
import uuid
from collections.abc import Iterator, Sequence
from contextlib import contextmanager
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from orchestra_platform.config import OrchestraConfig, ensure_data_dirs
from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import (
    ChangedFileSummary,
    DiffMode,
    OrchestraError,
    WorktreeDiffResult,
    WorktreeRecord,
    WorktreeStatus,
)
from orchestra_platform.security import (
    redact_secrets,
    sanitize_env,
    truncate_output,
    validate_repo_path,
    validate_worktree_subpath,
)

_MANIFEST_MARKERS: tuple[tuple[str, str], ...] = (
    ("pyproject.toml", "python"),
    ("requirements.txt", "python"),
    ("package.json", "node"),
    ("pnpm-lock.yaml", "pnpm"),
    ("Cargo.toml", "rust"),
    ("go.mod", "go"),
    ("pubspec.yaml", "flutter/dart"),
    ("CMakeLists.txt", "cmake"),
    ("Makefile", "make"),
    ("Dockerfile", "docker"),
)

_SLUG_SANITIZE_RE = re.compile(r"[^a-z0-9-]+")


def _slugify(value: str, max_len: int = 24) -> str:
    cleaned = _SLUG_SANITIZE_RE.sub("-", value.lower()).strip("-")
    return (cleaned or "task")[:max_len].strip("-") or "task"


def detect_stacks(worktree_path: Path) -> list[str]:
    """Detect project ecosystem markers present at the root of a repository."""
    found: list[str] = []
    for filename, stack_name in _MANIFEST_MARKERS:
        if (worktree_path / filename).exists() and stack_name not in found:
            found.append(stack_name)
    return found


class WorktreeManager:
    """Manages isolated Git worktrees outside the target repository tree."""

    def __init__(self, config: OrchestraConfig, store: StateStore) -> None:
        self.config = config
        self.store = store
        ensure_data_dirs(config)

    @contextmanager
    def _repo_lock(self, repo_path: Path) -> Iterator[None]:
        """Serialize administrative Git mutations (`add`/`remove`/`prune`) per repository."""
        repo_hash = hashlib.sha256(str(repo_path).encode("utf-8")).hexdigest()[:12]
        lock_file = self.config.locks_dir / f"{repo_hash}.lock"
        lock_file.parent.mkdir(parents=True, exist_ok=True)
        with lock_file.open("w", encoding="utf-8") as handle:
            fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
            try:
                yield
            finally:
                fcntl.flock(handle.fileno(), fcntl.LOCK_UN)

    def _run_git_sync(
        self,
        args: Sequence[str],
        *,
        cwd: Path,
        check: bool = True,
    ) -> subprocess.CompletedProcess[str]:
        env = sanitize_env(self.config.security.blocked_env_prefixes)
        proc = subprocess.run(
            [self.config.binaries.git, *args],
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            shell=False,
        )
        if check and proc.returncode != 0:
            err_msg = proc.stderr.strip() or proc.stdout.strip()
            raise OrchestraError(
                "GIT_COMMAND_FAILED",
                f"Git command failed ({' '.join(args)}): {err_msg}",
                {"returncode": proc.returncode, "args": list(args)},
            )
        return proc

    async def _run_git(
        self,
        args: Sequence[str],
        *,
        cwd: Path,
        check: bool = True,
    ) -> subprocess.CompletedProcess[str]:
        return await asyncio.to_thread(self._run_git_sync, args, cwd=cwd, check=check)

    async def prepare_worktree(
        self,
        repo_path: str | Path,
        *,
        base_ref: str = "HEAD",
        task_slug: str = "task",
    ) -> WorktreeRecord:
        """Create and lock a dedicated Git worktree with a unique `orchestra/*` branch."""
        resolved_repo = validate_repo_path(repo_path, self.config.security.allowed_repo_roots)

        sha_proc = await self._run_git(
            ["rev-parse", "--verify", f"{base_ref}^{{commit}}"],
            cwd=resolved_repo,
        )
        base_commit_sha = sha_proc.stdout.strip()

        stamp = datetime.now(UTC).strftime("%Y%m%d_%H%M%S")
        short_id = uuid.uuid4().hex[:6]
        slug = _slugify(task_slug)
        worktree_id = f"wt_{stamp}_{short_id}"
        branch_name = f"orchestra/{slug}-{short_id}"

        repo_hash = hashlib.sha256(str(resolved_repo).encode("utf-8")).hexdigest()[:10]
        repo_bucket = f"{_slugify(resolved_repo.name, 20)}_{repo_hash}"
        wt_path = self.config.worktrees_dir / repo_bucket / worktree_id
        wt_path.parent.mkdir(parents=True, exist_ok=True)

        def _create_locked() -> None:
            with self._repo_lock(resolved_repo):
                self._run_git_sync(
                    [
                        "worktree",
                        "add",
                        "--lock",
                        "--reason",
                        f"orchestra:{worktree_id}",
                        "-b",
                        branch_name,
                        str(wt_path),
                        base_commit_sha,
                    ],
                    cwd=resolved_repo,
                )

        await asyncio.to_thread(_create_locked)

        record = WorktreeRecord(
            worktree_id=worktree_id,
            repo_path=str(resolved_repo),
            worktree_path=str(wt_path),
            branch_name=branch_name,
            base_ref=base_ref,
            base_commit_sha=base_commit_sha,
            status=WorktreeStatus.IDLE,
            active_task_id=None,
            detected_stacks=detect_stacks(wt_path),
            created_at=utc_now_iso(),
        )
        return self.store.register_worktree(record)

    @staticmethod
    def _parse_porcelain_status(output: str) -> list[ChangedFileSummary]:
        entries: list[ChangedFileSummary] = []
        for line in output.splitlines():
            if not line.strip():
                continue
            code = line[:2].strip() or line[:2]
            rel_path = line[3:]
            entries.append(ChangedFileSummary(status=code, path=rel_path))
        return entries

    async def diff_worktree(
        self,
        worktree_id: str,
        *,
        mode: DiffMode = DiffMode.STAT,
        paths: Sequence[str] | None = None,
        max_chars: int | None = None,
    ) -> WorktreeDiffResult:
        """Inspect modified/untracked files, bounded patch, or conflict risk for a worktree."""
        wt = self.store.get_worktree(worktree_id)
        if wt is None:
            raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {worktree_id}")

        wt_path = Path(wt.worktree_path)
        if not wt_path.exists():
            raise OrchestraError("WORKTREE_MISSING", f"Worktree path missing on disk: {wt_path}")

        repo_path = Path(wt.repo_path)
        limit = max_chars if max_chars is not None else self.config.security.max_output_chars

        rel_paths: list[str] = []
        if paths:
            for item in paths:
                safe = validate_worktree_subpath(wt_path, item)
                rel_paths.append(str(safe.relative_to(wt_path.resolve())))

        status_proc = await self._run_git(["status", "--porcelain=v1", "-uall"], cwd=wt_path)
        files = self._parse_porcelain_status(status_proc.stdout)

        # Include committed changes on the worktree branch relative to base_commit_sha.
        committed_proc = await self._run_git(
            ["diff", "--name-status", wt.base_commit_sha, "HEAD"],
            cwd=wt_path,
        )
        seen_paths = {f.path for f in files}
        for line in committed_proc.stdout.splitlines():
            parts = line.split("\t", 1)
            if len(parts) == 2 and parts[1] not in seen_paths:
                files.append(ChangedFileSummary(status=parts[0], path=parts[1]))

        if mode == DiffMode.STAT:
            stat_args = ["diff", "--stat", wt.base_commit_sha]
            if rel_paths:
                stat_args.extend(["--", *rel_paths])
            stat_proc = await self._run_git(stat_args, cwd=wt_path)
            summary_raw = redact_secrets(stat_proc.stdout.strip())
            summary, truncated = truncate_output(summary_raw, limit)
            return WorktreeDiffResult(
                worktree_id=wt.worktree_id,
                branch_name=wt.branch_name,
                base_commit_sha=wt.base_commit_sha,
                mode=mode,
                files=files,
                truncated=truncated,
                summary=summary or f"{len(files)} changed/untracked file(s).",
            )

        if mode == DiffMode.PATCH:
            patch_args = ["diff", wt.base_commit_sha]
            if rel_paths:
                patch_args.extend(["--", *rel_paths])
            patch_proc = await self._run_git(patch_args, cwd=wt_path)
            patch_text = redact_secrets(patch_proc.stdout)
            bounded_patch, truncated = truncate_output(patch_text, limit)
            return WorktreeDiffResult(
                worktree_id=wt.worktree_id,
                branch_name=wt.branch_name,
                base_commit_sha=wt.base_commit_sha,
                mode=mode,
                files=files,
                patch=bounded_patch,
                truncated=truncated,
                summary=f"{len(files)} changed/untracked file(s).",
            )

        # DiffMode.CONFLICT_CHECK: check committed merge-tree + uncommitted overlap against HEAD.
        conflict_files: list[str] = []
        has_conflicts = False

        head_sha = (await self._run_git(["rev-parse", "HEAD"], cwd=repo_path)).stdout.strip()
        wt_head_sha = (await self._run_git(["rev-parse", "HEAD"], cwd=wt_path)).stdout.strip()

        if wt_head_sha != wt.base_commit_sha and head_sha != wt.base_commit_sha:
            mt_proc = await self._run_git(
                ["merge-tree", "--write-tree", "--name-only", head_sha, wt_head_sha],
                cwd=repo_path,
                check=False,
            )
            if mt_proc.returncode != 0:
                has_conflicts = True
                for line in mt_proc.stdout.splitlines()[1:]:
                    if line.strip() and not line.startswith("CONFLICT "):
                        conflict_files.append(line.strip())

        if files and head_sha != wt.base_commit_sha:
            upstream_changed = await self._run_git(
                ["diff", "--name-only", f"{wt.base_commit_sha}..{head_sha}"],
                cwd=repo_path,
            )
            upstream_set = set(upstream_changed.stdout.splitlines())
            for entry in files:
                if entry.path in upstream_set and entry.path not in conflict_files:
                    has_conflicts = True
                    conflict_files.append(entry.path)

        return WorktreeDiffResult(
            worktree_id=wt.worktree_id,
            branch_name=wt.branch_name,
            base_commit_sha=wt.base_commit_sha,
            mode=mode,
            files=files,
            has_conflicts=has_conflicts,
            conflict_files=conflict_files,
            summary=(
                f"Potential conflicts on {len(conflict_files)} file(s)."
                if has_conflicts
                else "No merge conflicts detected against current HEAD."
            ),
        )

    async def cleanup_worktree(
        self,
        worktree_id: str,
        *,
        force: bool = False,
        delete_branch: bool = False,
    ) -> dict[str, Any]:
        """Unlock, remove, and prune a worktree safely after review/integration."""
        wt = self.store.get_worktree(worktree_id)
        if wt is None:
            raise OrchestraError("WORKTREE_NOT_FOUND", f"Unknown worktree: {worktree_id}")
        if wt.active_task_id is not None:
            raise OrchestraError(
                "WORKTREE_BUSY",
                f"Worktree {worktree_id} still has active task {wt.active_task_id}.",
            )

        wt_path = Path(wt.worktree_path)
        repo_path = Path(wt.repo_path)

        if wt_path.exists() and not force:
            status_proc = await self._run_git(["status", "--porcelain=v1"], cwd=wt_path)
            if status_proc.stdout.strip():
                raise OrchestraError(
                    "DIRTY_WORKTREE_CLEANUP",
                    (
                        f"Worktree {worktree_id} has uncommitted changes. "
                        "Review diff or pass force=True."
                    ),
                )

        def _remove_locked() -> None:
            with self._repo_lock(repo_path):
                if wt_path.exists():
                    self._run_git_sync(
                        ["worktree", "unlock", str(wt_path)],
                        cwd=repo_path,
                        check=False,
                    )
                    remove_args = ["worktree", "remove"]
                    if force:
                        remove_args.append("--force")
                    remove_args.append(str(wt_path))
                    self._run_git_sync(remove_args, cwd=repo_path)
                self._run_git_sync(["worktree", "prune"], cwd=repo_path, check=False)
                if delete_branch:
                    flag = "-D" if force else "-d"
                    self._run_git_sync(["branch", flag, wt.branch_name], cwd=repo_path, check=False)

        await asyncio.to_thread(_remove_locked)
        cleaned = self.store.mark_worktree_cleaned(worktree_id)
        return {
            "worktree_id": cleaned.worktree_id,
            "status": cleaned.status.value,
            "branch_deleted": delete_branch,
        }
