"""MCP stdio/streamable-http server exposing Orchestra Platform's 10 atomic tools."""

from __future__ import annotations

import argparse
import asyncio
import logging
import sys
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal

from mcp.server.mcpserver import MCPServer

from orchestra_platform.adapters import WorkerAdapter, build_default_adapters
from orchestra_platform.adapters.base import resolve_binary_exists, run_probe_command
from orchestra_platform.catalog import list_catalog_models, sync_model_catalog
from orchestra_platform.config import OrchestraConfig, ensure_data_dirs, load_config
from orchestra_platform.db import StateStore
from orchestra_platform.models import DiffMode, OrchestraError, TaskStatus, WorkerName
from orchestra_platform.supervisor import ProcessSupervisor
from orchestra_platform.worktree import WorktreeManager

logger = logging.getLogger(__name__)


@dataclass(slots=True)
class OrchestraRuntime:
    """Wired runtime dependencies managed across the MCP server lifecycle."""

    config: OrchestraConfig
    store: StateStore
    worktree_manager: WorktreeManager
    adapters: dict[WorkerName, WorkerAdapter]
    supervisor: ProcessSupervisor


def _configure_stderr_logging(level: str = "INFO") -> None:
    """Route all server logs strictly to stderr so stdout stays pure JSON-RPC."""
    numeric = getattr(logging, level.upper(), logging.INFO)
    handler = logging.StreamHandler(sys.stderr)
    handler.setFormatter(
        logging.Formatter("%(asctime)s %(levelname)s %(name)s: %(message)s")
    )
    root = logging.getLogger("orchestra_platform")
    root.handlers.clear()
    root.addHandler(handler)
    root.setLevel(numeric)
    root.propagate = False


def _git_health(config: OrchestraConfig) -> dict[str, Any]:
    """Inspect configured Git binary presence and version."""
    binary = config.binaries.git
    exists = resolve_binary_exists(binary)
    version: str | None = None
    if exists:
        rc, output = run_probe_command(config, [binary, "--version"])
        if rc == 0 and output:
            version = output.splitlines()[0].strip()
    return {
        "binary_path": binary,
        "binary_exists": exists,
        "version": version,
    }


def _build_runtime(config: OrchestraConfig) -> OrchestraRuntime:
    ensure_data_dirs(config)
    store = StateStore(config.db_path)
    store.initialize()
    worktree_manager = WorktreeManager(config, store)
    adapters = build_default_adapters(config)
    supervisor = ProcessSupervisor(config, store, worktree_manager, adapters=adapters)
    return OrchestraRuntime(
        config=config,
        store=store,
        worktree_manager=worktree_manager,
        adapters=adapters,
        supervisor=supervisor,
    )


def create_server(
    config: OrchestraConfig | None = None,
    *,
    log_level: Literal["DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"] = "INFO",
) -> MCPServer[OrchestraRuntime]:
    """Build and configure the `MCPServer` with all 10 atomic Orchestra tools."""
    resolved_config = config if config is not None else load_config()
    runtime = _build_runtime(resolved_config)

    @asynccontextmanager
    async def lifespan(_app: MCPServer[OrchestraRuntime]) -> AsyncIterator[OrchestraRuntime]:
        await runtime.supervisor.reconcile_running_tasks()
        try:
            yield runtime
        finally:
            await runtime.supervisor.aclose()

    mcp = MCPServer(
        name="orchestra-platform",
        title="Orchestra Platform",
        description=(
            "Deterministic MCP execution bridge for Codex CLI and OpenCode CLI workers "
            "using isolated Git worktrees and SQLite WAL state."
        ),
        version="0.1.0",
        log_level=log_level,
        lifespan=lifespan,
    )

    @mcp.tool()
    async def worker_health(check_auth: bool = False) -> dict[str, Any]:
        """Check git/codex/opencode readiness, native capabilities, and active slot capacity."""
        try:
            await runtime.supervisor.reconcile_running_tasks()
            git_info = await asyncio.to_thread(_git_health, runtime.config)

            workers_payload: dict[str, Any] = {}
            for worker_name, adapter in runtime.adapters.items():
                status = await asyncio.to_thread(adapter.healthcheck, check_auth)
                workers_payload[worker_name.value] = status.model_dump(mode="json")

            active_tasks = len(
                runtime.store.list_tasks(
                    statuses=[TaskStatus.PREPARING, TaskStatus.RUNNING],
                    limit=100,
                )
            )
            max_tasks = runtime.config.runtime.max_concurrent_tasks
            return {
                "git": git_info,
                "workers": workers_payload,
                "capacity": {
                    "active_tasks": active_tasks,
                    "max_concurrent_tasks": max_tasks,
                    "available_slots": max(0, max_tasks - active_tasks),
                },
            }
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def model_catalog_list(
        worker: Literal["opencode", "codex"] | None = None,
        free_only: bool = True,
        healthy_only: bool = True,
    ) -> dict[str, Any]:
        """List cached worker models (OpenCode free models and Codex slugs) from SQLite."""
        try:
            worker_enum = WorkerName(worker) if worker is not None else None
            return await asyncio.to_thread(
                list_catalog_models,
                runtime.store,
                worker=worker_enum,
                free_only=free_only,
                healthy_only=healthy_only,
            )
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def model_catalog_refresh(
        worker: Literal["opencode", "codex", "all"] = "all",
    ) -> dict[str, Any]:
        """Refresh SQLite model_catalog from `opencode models` and `~/.codex/models_cache.json`."""
        try:
            return await asyncio.to_thread(
                sync_model_catalog,
                runtime.config,
                runtime.store,
                worker=worker,
            )
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def worktree_prepare(
        repo_path: str,
        base_ref: str = "HEAD",
        task_slug: str = "task",
    ) -> dict[str, Any]:
        """Create and lock an isolated Git worktree (`orchestra/*` branch) outside the repo."""
        try:
            record = await runtime.worktree_manager.prepare_worktree(
                repo_path,
                base_ref=base_ref,
                task_slug=task_slug,
            )
            return record.model_dump(mode="json")
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def task_dispatch(
        repo_path: str,
        worker: Literal["codex", "opencode"],
        prompt: str,
        model: str | None = None,
        read_only: bool = False,
        agent: Literal["build", "plan", "explore", "general"] | None = None,
        sandbox: Literal["workspace-write", "read-only"] | None = None,
        reasoning_effort: Literal["low", "medium", "high", "xhigh", "max", "ultra"] | None = None,
        worktree_id: str | None = None,
        base_ref: str = "HEAD",
        timeout_sec: int | None = None,
        idempotency_key: str | None = None,
    ) -> dict[str, Any]:
        """Dispatch a non-blocking worker task into an isolated Git worktree."""
        try:
            worker_options: dict[str, Any] = {}
            if agent is not None:
                worker_options["agent"] = agent
            if sandbox is not None:
                worker_options["sandbox"] = sandbox
            if reasoning_effort is not None:
                worker_options["reasoning_effort"] = reasoning_effort

            task = await runtime.supervisor.dispatch_task(
                repo_path=repo_path,
                worker=worker,
                prompt=prompt,
                model=model,
                read_only=read_only,
                worker_options=worker_options or None,
                worktree_id=worktree_id,
                base_ref=base_ref,
                timeout_sec=timeout_sec,
                idempotency_key=idempotency_key,
            )
            wt = runtime.store.get_worktree(task.worktree_id)
            branch_name = wt.branch_name if wt is not None else None
            worktree_path = wt.worktree_path if wt is not None else None
            resolved_summary = (
                f"{task.worker.value} "
                f"(model={task.model or 'default'}, read_only={task.read_only}, "
                f"options={task.worker_options})"
            )
            return {
                "task_id": task.task_id,
                "status": task.status.value,
                "worker": task.worker.value,
                "model": task.model,
                "worktree_id": task.worktree_id,
                "worktree_path": worktree_path,
                "branch_name": branch_name,
                "pid": task.pid,
                "timeout_sec": task.timeout_sec,
                "resolved_command_summary": resolved_summary,
                "run_dir": task.run_dir,
            }
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def task_wait(
        task_ids: list[str],
        wait_seconds: int = 20,
        wait_for_all: bool = True,
    ) -> dict[str, Any]:
        """Short-poll one or more dispatched tasks (capped at 25s per call)."""
        try:
            return await runtime.supervisor.wait_for_tasks(
                task_ids,
                wait_seconds=float(wait_seconds),
                wait_for_all=wait_for_all,
            )
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def task_inspect(
        task_id: str,
        stream: Literal["parsed", "stdout", "stderr"] = "parsed",
        tail_lines: int = 80,
    ) -> dict[str, Any]:
        """Inspect final parsed output, error classification, and bounded log tails for a task."""
        try:
            await runtime.supervisor.reconcile_running_tasks()
            return await asyncio.to_thread(
                runtime.supervisor.inspect_task,
                task_id,
                stream=stream,
                tail_lines=tail_lines,
            )
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def task_cancel(
        task_id: str,
        reason: str = "Cancelled by orchestrator",
    ) -> dict[str, Any]:
        """Terminate a running task's process group cleanly (SIGTERM -> 5s -> SIGKILL)."""
        try:
            return await runtime.supervisor.cancel_task(task_id, reason=reason)
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def worktree_diff(
        worktree_id: str,
        mode: Literal["stat", "patch", "conflict_check"] = "stat",
        paths: list[str] | None = None,
        max_chars: int | None = None,
    ) -> dict[str, Any]:
        """Inspect worktree file stats, bounded diff patch, or merge conflict status."""
        try:
            limit = runtime.config.security.max_output_chars
            effective_max = min(max_chars, limit) if max_chars is not None else limit
            diff_result = await runtime.worktree_manager.diff_worktree(
                worktree_id,
                mode=DiffMode(mode),
                paths=paths,
                max_chars=effective_max,
            )
            return diff_result.model_dump(mode="json")
        except OrchestraError as exc:
            return exc.to_dict()

    @mcp.tool()
    async def worktree_cleanup(
        worktree_id: str,
        force: bool = False,
        delete_branch: bool = False,
    ) -> dict[str, Any]:
        """Unlock, remove, and prune a managed Git worktree after integration or discard."""
        try:
            return await runtime.worktree_manager.cleanup_worktree(
                worktree_id,
                force=force,
                delete_branch=delete_branch,
            )
        except OrchestraError as exc:
            return exc.to_dict()

    return mcp


def main(argv: list[str] | None = None) -> int:
    """CLI entrypoint (`orchestra-mcp` / `python -m orchestra_platform.server`)."""
    parser = argparse.ArgumentParser(
        description="Run the Orchestra Platform MCP server.",
    )
    parser.add_argument(
        "--transport",
        choices=("stdio", "streamable-http"),
        default="stdio",
        help="MCP transport protocol (default: stdio).",
    )
    parser.add_argument(
        "--config",
        type=Path,
        default=None,
        help="Optional path to Orchestra TOML config file.",
    )
    parser.add_argument(
        "--host",
        default="127.0.0.1",
        help="Bind host for streamable-http transport (default: 127.0.0.1).",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=8000,
        help="Bind port for streamable-http transport (default: 8000).",
    )
    parser.add_argument(
        "--log-level",
        choices=("DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"),
        default="INFO",
        help="Stderr logging verbosity (default: INFO).",
    )
    args = parser.parse_args(argv)

    _configure_stderr_logging(args.log_level)
    config = load_config(args.config)
    mcp = create_server(config, log_level=args.log_level)
    logger.info("Starting Orchestra Platform MCP server using transport=%s", args.transport)

    if args.transport == "streamable-http":
        mcp.run("streamable-http", host=args.host, port=args.port)
    else:
        mcp.run("stdio")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
