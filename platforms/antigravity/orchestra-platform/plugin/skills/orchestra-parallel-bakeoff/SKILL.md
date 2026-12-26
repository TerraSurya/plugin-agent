---
name: orchestra-parallel-bakeoff
description: >-
  Run 2 to 3 competing worker implementations concurrently across isolated Git
  worktrees (e.g., Codex vs OpenCode free models), compare diffs, merge the
  winner, and clean up losing worktrees.
---

# Orchestra Parallel Bakeoff

Use this skill when comparing multiple worker strategies or models on the same problem in isolated Git worktrees.

## Steps

1. **Verify Slot Budget**
   - Call `worker_health()` and confirm available slots (`max_concurrent_tasks - active_tasks >= N`, typically `N = 2` or `3`).
   - Query `model_catalog_list(worker="opencode", free_only=True, healthy_only=True)` to pick distinct healthy models if running multiple OpenCode candidates.

2. **Prepare Distinct Worktrees**
   - Call `worktree_prepare(repo_path, base_ref="HEAD", task_slug="bakeoff-a")` and `worktree_prepare(..., task_slug="bakeoff-b")` (up to 3) from the exact same `base_ref`.

3. **Dispatch Candidates Concurrently**
   - Call `task_dispatch` once per prepared `worktree_id` using each worker's native parameters:
     - Candidate A (`codex`): `sandbox="workspace-write"`, `reasoning_effort="high"`.
     - Candidate B (`opencode`): `agent="build"`, `model="<healthy-free-model>"`.
   - Keep the task prompt identical across candidates for a fair bake-off.

4. **Wait in Batches**
   - Poll all active IDs together via `task_wait(task_ids=[id_a, id_b], wait_seconds=20)` until all tasks reach terminal states.
   - Run `task_inspect(task_id, stream="parsed")` on each completed task.

5. **Compare Diffs and Select One Winner**
   - Run `worktree_diff(worktree_id, mode="stat")`, `mode="patch"`, and `mode="conflict_check"` on each candidate.
   - Choose at most one winning worktree to integrate into `repo_path`, then verify tests on the main repository.

6. **Clean Up All Worktrees**
   - Call `worktree_cleanup(wt_id, force=True, delete_branch=True)` for every losing/discarded worktree, and `worktree_cleanup(winner_wt_id, delete_branch=True)` after merging the winner.
