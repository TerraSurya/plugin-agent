"""Codex CLI (`codex exec`) native worker adapter."""

from __future__ import annotations

import json
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from pydantic import ValidationError

from orchestra_platform.adapters.base import (
    AdapterCommand,
    ParsedWorkerOutput,
    WorkerCapabilities,
    WorkerHealthStatus,
    classify_worker_error,
    reject_disallowed_options,
    resolve_binary_exists,
    run_probe_command,
)
from orchestra_platform.config import OrchestraConfig
from orchestra_platform.models import CodexWorkerOptions, OrchestraError, WorkerName
from orchestra_platform.security import redact_secrets, sanitize_env

_ALLOWED_CODEX_KEYS: frozenset[str] = frozenset({"sandbox", "reasoning_effort", "network_access"})
_OPENCODE_ONLY_KEYS: frozenset[str] = frozenset({"agent", "thinking"})


def _extract_item_text(item: Mapping[str, Any]) -> str:
    """Extract text from a Codex JSONL `item` payload."""
    item_type = item.get("type")
    if item_type not in ("agent_message", "message", "assistant_message"):
        return ""
    if item.get("role") == "user":
        return ""
    text = item.get("text")
    if isinstance(text, str) and text.strip():
        return text.strip()
    content = item.get("content")
    if isinstance(content, list):
        parts = [
            part.get("text", "")
            for part in content
            if isinstance(part, Mapping) and isinstance(part.get("text"), str)
        ]
        joined = "\n".join(p.strip() for p in parts if p.strip())
        return joined
    return ""


def _extract_error_text(event: Mapping[str, Any]) -> str | None:
    """Extract error description from a Codex JSONL error or turn.failed event."""
    event_type = event.get("type")
    raw_error = event.get("error")
    is_error_event = event_type in ("error", "turn.failed", "response.failed") or raw_error
    if not is_error_event:
        return None

    fragments: list[str] = []
    if isinstance(raw_error, Mapping):
        for key in ("code", "status", "status_code", "message"):
            val = raw_error.get(key)
            if val is not None and str(val).strip():
                fragments.append(str(val).strip())
    elif isinstance(raw_error, str) and raw_error.strip():
        fragments.append(raw_error.strip())

    msg = event.get("message")
    if isinstance(msg, str) and msg.strip() and msg.strip() not in fragments:
        fragments.append(msg.strip())

    return " ".join(fragments) if fragments else "Codex reported an error event."


class CodexAdapter:
    """Native adapter for `codex-cli` (`codex exec`) without forced plan/build modes."""

    worker: WorkerName = WorkerName.CODEX

    def __init__(self, config: OrchestraConfig) -> None:
        self._config = config

    def capabilities(self) -> WorkerCapabilities:
        """Return native Codex CLI capabilities (`sandbox`, `reasoning_effort`, network)."""
        defaults = self._config.workers.codex
        return WorkerCapabilities(
            worker=self.worker,
            supports_read_only=True,
            supports_model_override=True,
            execution_topology="one-shot",
            native_options={
                "sandbox": ["workspace-write", "read-only"],
                "reasoning_effort": ["low", "medium", "high", "xhigh", "max", "ultra"],
                "network_access": "boolean (applies to workspace-write sandbox)",
            },
            default_options={
                "sandbox": defaults.default_sandbox,
                "reasoning_effort": defaults.default_reasoning_effort,
                "network_access": defaults.network_access,
                "ignore_user_config": defaults.ignore_user_config,
            },
            notes=(
                "One-shot ephemeral CLI controlled via OS sandbox and reasoning effort; "
                "uses --ignore-user-config to skip personal MCP servers while preserving auth."
            ),
        )

    def healthcheck(self, check_auth: bool = False) -> WorkerHealthStatus:
        """Verify Codex CLI binary presence, version, and optional ChatGPT/API auth status."""
        binary = self._config.binaries.codex
        exists = resolve_binary_exists(binary)
        version: str | None = None
        auth_ok: bool | None = None
        auth_detail: str | None = None

        if exists:
            rc, version_out = run_probe_command(self._config, [binary, "--version"])
            if rc == 0 and version_out:
                version = version_out.splitlines()[0].strip()
            elif version_out:
                auth_detail = version_out

            if check_auth:
                auth_rc, auth_out = run_probe_command(self._config, [binary, "login", "status"])
                auth_ok = auth_rc == 0
                auth_detail = auth_out or (
                    "Codex login ready" if auth_ok else "Codex auth check failed"
                )
        elif check_auth:
            auth_ok = False
            auth_detail = f"Codex binary not found: {binary}"

        return WorkerHealthStatus(
            worker=self.worker,
            binary_path=binary,
            binary_exists=exists,
            version=version,
            auth_checked=check_auth,
            auth_ok=auth_ok,
            auth_detail=auth_detail,
            capabilities=self.capabilities(),
        )

    def validate_options(
        self,
        worker_options: Mapping[str, Any] | None = None,
        *,
        read_only: bool = False,
    ) -> CodexWorkerOptions:
        """Validate native Codex options and reject OpenCode-only parameters."""
        filtered = reject_disallowed_options(
            self.worker,
            worker_options,
            allowed_keys=_ALLOWED_CODEX_KEYS,
            foreign_worker_name="OpenCode",
            foreign_keys=_OPENCODE_ONLY_KEYS,
        )
        defaults = self._config.workers.codex
        merged: dict[str, Any] = {
            "sandbox": "read-only" if read_only else defaults.default_sandbox,
            "reasoning_effort": defaults.default_reasoning_effort,
            "network_access": defaults.network_access,
        }
        merged.update(filtered)
        if read_only:
            merged["sandbox"] = "read-only"

        try:
            return CodexWorkerOptions.model_validate(merged)
        except ValidationError as exc:
            raise OrchestraError(
                "INVALID_WORKER_OPTIONS",
                f"Invalid Codex worker options: {exc.errors()[0]['msg']}",
                {"worker": self.worker.value, "errors": exc.errors()},
            ) from exc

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
        """Build an isolated `codex exec` invocation targeting `worktree_path`."""
        options = self.validate_options(worker_options, read_only=read_only)
        defaults = self._config.workers.codex

        argv: list[str] = [self._config.binaries.codex, "exec"]
        if defaults.ignore_user_config:
            argv.append("--ignore-user-config")

        argv.extend(
            [
                "--cd",
                str(worktree_path),
                "--sandbox",
                options.sandbox,
                "-c",
                'approval_policy="never"',
                "--ephemeral",
                "--json",
                "--color",
                "never",
            ]
        )

        if options.sandbox == "workspace-write":
            network_value = "true" if options.network_access else "false"
            argv.extend(["-c", f"sandbox_workspace_write.network_access={network_value}"])

        if options.reasoning_effort is not None:
            argv.extend(["-c", f'model_reasoning_effort="{options.reasoning_effort}"'])

        if model:
            argv.extend(["--model", model])

        argv.append(prompt)

        env = sanitize_env(self._config.security.blocked_env_prefixes, base_env=base_env)
        metadata: dict[str, Any] = {
            "worker": self.worker.value,
            "cwd": str(worktree_path),
            "run_dir": str(run_dir),
            "sandbox": options.sandbox,
            "reasoning_effort": options.reasoning_effort,
            "network_access": options.network_access,
            "ignore_user_config": defaults.ignore_user_config,
            "model": model,
            "read_only": read_only,
        }
        return AdapterCommand(argv=argv, env=env, metadata=metadata, cwd=worktree_path)

    def parse_output(
        self,
        stdout_text: str,
        stderr_text: str = "",
        exit_code: int | None = None,
    ) -> ParsedWorkerOutput:
        """Parse Codex JSONL stdout and stderr into final text and error classifications."""
        agent_messages: list[str] = []
        plain_lines: list[str] = []
        json_errors: list[str] = []
        events_count = 0
        thread_id: str | None = None

        for raw_line in stdout_text.splitlines():
            stripped = raw_line.strip()
            if not stripped:
                continue
            try:
                event = json.loads(stripped)
            except json.JSONDecodeError:
                plain_lines.append(stripped)
                continue

            if not isinstance(event, Mapping):
                plain_lines.append(stripped)
                continue

            events_count += 1
            if isinstance(event.get("thread_id"), str):
                thread_id = event["thread_id"]

            item = event.get("item")
            if isinstance(item, Mapping):
                msg_text = _extract_item_text(item)
                if msg_text:
                    agent_messages.append(msg_text)

            if event.get("type") == "agent_message" and isinstance(event.get("text"), str):
                agent_messages.append(event["text"].strip())

            legacy_msg = event.get("msg")
            if isinstance(legacy_msg, Mapping) and legacy_msg.get("type") == "agent_message":
                text_val = legacy_msg.get("message") or legacy_msg.get("text")
                if isinstance(text_val, str) and text_val.strip():
                    agent_messages.append(text_val.strip())

            err_text = _extract_error_text(event)
            if err_text is not None:
                json_errors.append(err_text)

        final_raw = agent_messages[-1] if agent_messages else "\n".join(plain_lines).strip()
        final_message = redact_secrets(final_raw)

        diagnostic_texts: list[str] = [*json_errors]
        if stderr_text.strip():
            diagnostic_texts.append(stderr_text.strip())
        if exit_code not in (None, 0) and not diagnostic_texts and plain_lines:
            diagnostic_texts.append("\n".join(plain_lines))

        error_code, error_summary, is_rate_limited, is_auth_error, is_model_unavailable = (
            classify_worker_error(
                diagnostic_texts=diagnostic_texts,
                exit_code=exit_code,
                has_explicit_error=bool(json_errors),
            )
        )

        raw_metadata: dict[str, Any] = {}
        if thread_id is not None:
            raw_metadata["thread_id"] = thread_id

        return ParsedWorkerOutput(
            final_message=final_message,
            error_code=error_code,
            error_summary=error_summary,
            is_rate_limited=is_rate_limited,
            is_auth_error=is_auth_error,
            is_model_unavailable=is_model_unavailable,
            events_count=events_count,
            raw_metadata=raw_metadata,
        )
