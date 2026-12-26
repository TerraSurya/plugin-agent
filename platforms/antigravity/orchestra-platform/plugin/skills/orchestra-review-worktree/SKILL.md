---
name: orchestra-review-worktree
description: >-
  Verify, diff-review, conflict-check, merge, and clean up a completed worker
  Git worktree before integrating changes into the main repository.
---

# Orchestra Review Worktree

Use this skill after a worker task reaches `SUCCEEDED` (or before discarding a failed/cancelled worktree). Never merge a worker branch without completing these checks.

## Steps

1. **Inspect Worker Output**
   - Call `task_inspect(task_id, stream="parsed", tail_lines=80)` to confirm `exit_code == 0` and read the worker's reported file list and local checks.
   - If the output looks incomplete or failed, inspect `stream="stderr"` or `stream="stdout"`.

2. **Run Mandatory Worktree Diff Checks**
   - Call `worktree_diff(worktree_id, mode="stat")` to verify changed and untracked files stay strictly within task scope.
   - Call `worktree_diff(worktree_id, mode="patch")` (pass `paths=[...]` if truncated) to review code quality, error handling, and secret redaction.
   - Call `worktree_diff(worktree_id, mode="conflict_check")` to verify `has_conflicts` is `false` against current `HEAD`.

3. **Integrate Safely into Main Repository**
   - If changes are uncommitted inside the worktree, either commit them on the `orchestra/*` branch or apply the reviewed diff cleanly in `repo_path`.
   - If committed on `branch_name` (`orchestra/<slug>-<id>`), merge or cherry-pick into the target branch in `repo_path`.
   - Run the repository's full test suite and linter in `repo_path` after integration.

4. **Clean Up Worktree**
   - Call `worktree_cleanup(worktree_id, force=False, delete_branch=True)` once integrated.
   - If discarding an uncommitted or failed worktree, pass `force=True, delete_branch=True`.
