"""OpenCode CLI (`opencode run`) native worker adapter."""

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
from orchestra_platform.models import OpenCodeWorkerOptions, OrchestraError, WorkerName
from orchestra_platform.security import redact_secrets, sanitize_env

_ALLOWED_OPENCODE_KEYS: frozenset[str] = frozenset({"agent", "thinking"})
_CODEX_ONLY_KEYS: frozenset[str] = frozenset({"sandbox", "reasoning_effort", "network_access"})


def build_isolated_opencode_config(*, read_only: bool) -> dict[str, Any]:
    """Generate an isolated `opencode.json` with zero personal MCPs and no `ask` hangs."""
    edit_rule: str | dict[str, str] = (
        "deny"
        if read_only
        else {
            "*": "allow",
            "*.env*": "deny",
        }
    )
    bash_rules: dict[str, str] = (
        {
            "*": "deny",
            "git status*": "allow",
            "git diff*": "allow",
            "git log*": "allow",
        }
        if read_only
        else {
            "*": "allow",
            "git push *": "deny",
            "git push": "deny",
            "sudo *": "deny",
            "rm -rf /*": "deny",
            "rm -rf /": "deny",
        }
    )
    return {
        "$schema": "https://opencode.ai/config.json",
        "mcp": {},
        "permission": {
            "*": "deny" if read_only else "allow",
            "read": {
                "*": "allow",
                "*.env": "deny",
                "*.env.*": "deny",
                "*.env*": "deny",
            },
            "glob": "allow",
            "grep": "allow",
            "list": "allow",
            "edit": edit_rule,
            "bash": bash_rules,
            "skill": "allow",
            "webfetch": "deny",
            "external_directory": "deny",
        },
    }


def _extract_opencode_text(event: Mapping[str, Any]) -> str:
    """Extract assistant text content from an OpenCode JSON event."""
    event_type = event.get("type")
    part = event.get("part")
    if isinstance(part, Mapping) and part.get("type") == "text":
        text_val = part.get("text")
        if isinstance(text_val, str) and text_val.strip():
            return text_val.strip()

    if event_type == "text" and isinstance(event.get("text"), str):
        return event["text"].strip()

    if event_type == "message" and event.get("role") != "user":
        content = event.get("content")
        if isinstance(content, str) and content.strip():
            return content.strip()
        if isinstance(content, list):
            parts = [
                p.get("text", "")
                for p in content
                if isinstance(p, Mapping) and isinstance(p.get("text"), str)
            ]
            return "\n".join(p.strip() for p in parts if p.strip())

    return ""


def _extract_opencode_error(event: Mapping[str, Any]) -> str | None:
    """Extract error message and status code from an OpenCode JSON error event."""
    raw_error = event.get("error")
    if event.get("type") != "error" and not raw_error:
        return None

    fragments: list[str] = []
    if isinstance(raw_error, Mapping):
        for key in ("name", "code", "status", "statusCode", "message"):
            val = raw_error.get(key)
            if val is not None and str(val).strip():
                fragments.append(str(val).strip())
        data = raw_error.get("data")
        if isinstance(data, Mapping):
            for key in ("statusCode", "status", "code", "message", "providerID", "modelID"):
                val = data.get(key)
                if val is not None and str(val).strip():
                    fragments.append(str(val).strip())
    elif isinstance(raw_error, str) and raw_error.strip():
        fragments.append(raw_error.strip())

    msg = event.get("message")
    if isinstance(msg, str) and msg.strip():
        fragments.append(msg.strip())

    return " ".join(fragments) if fragments else "OpenCode reported an error event."


class OpenCodeAdapter:
    """Native adapter for `opencode` (`opencode run`) supporting agents and free models."""

    worker: WorkerName = WorkerName.OPENCODE

    def __init__(self, config: OrchestraConfig) -> None:
        self._config = config

    def capabilities(self) -> WorkerCapabilities:
        """Return native OpenCode CLI capabilities (`agent`, `thinking`, free-model gateway)."""
        defaults = self._config.workers.opencode
        return WorkerCapabilities(
            worker=self.worker,
            supports_read_only=True,
            supports_model_override=True,
            execution_topology="standalone-private-server",
            native_options={
                "agent": ["build", "plan", "explore", "general"],
                "thinking": "boolean",
            },
            default_options={
                "agent": defaults.default_agent,
                "thinking": False,
                "standalone": defaults.standalone,
                "archived": defaults.archived,
                "isolate_user_config": defaults.isolate_user_config,
            },
            notes=(
                "Uses --standalone --archived with isolated OPENCODE_CONFIG (zero personal MCPs, "
                "*.env* and destructive bash denied) and supports $0 opencode/* free models."
            ),
        )

    def healthcheck(self, check_auth: bool = False) -> WorkerHealthStatus:
        """Verify OpenCode CLI binary presence, version, and optional auth/gateway readiness."""
        binary = self._config.binaries.opencode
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
                auth_rc, auth_out = run_probe_command(self._config, [binary, "auth", "list"])
                # OpenCode's opencode/* free gateway works even with no paid auth integrations.
                auth_ok = auth_rc == 0
                if auth_ok:
                    auth_detail = (
                        f"{auth_out} (free opencode/* gateway available)"
                        if "no authenticated" in auth_out.lower()
                        else (auth_out or "OpenCode auth ready")
                    )
                else:
                    auth_detail = auth_out or "OpenCode auth check failed"
        elif check_auth:
            auth_ok = False
            auth_detail = f"OpenCode binary not found: {binary}"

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
    ) -> OpenCodeWorkerOptions:
        """Validate native OpenCode options and reject Codex-only parameters."""
        filtered = reject_disallowed_options(
            self.worker,
            worker_options,
            allowed_keys=_ALLOWED_OPENCODE_KEYS,
            foreign_worker_name="Codex",
            foreign_keys=_CODEX_ONLY_KEYS,
        )
        defaults = self._config.workers.opencode
        merged: dict[str, Any] = {
            "agent": "plan" if read_only else defaults.default_agent,
            "thinking": False,
        }
        merged.update(filtered)
        if read_only and merged["agent"] not in ("plan", "explore"):
            merged["agent"] = "plan"

        try:
            return OpenCodeWorkerOptions.model_validate(merged)
        except ValidationError as exc:
            raise OrchestraError(
                "INVALID_WORKER_OPTIONS",
                f"Invalid OpenCode worker options: {exc.errors()[0]['msg']}",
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
        """Write isolated `opencode.json` in `run_dir` and build `opencode run` command."""
        options = self.validate_options(worker_options, read_only=read_only)
        defaults = self._config.workers.opencode

        argv: list[str] = [self._config.binaries.opencode, "run"]
        if defaults.standalone:
            argv.append("--standalone")
        if defaults.archived:
            argv.append("--archived")

        argv.extend(["--agent", options.agent, "--format", "json"])

        if options.agent == "build" and not read_only:
            argv.append("--auto")
        if options.thinking:
            argv.append("--thinking")
        if model:
            argv.extend(["--model", model])

        argv.append(prompt)

        extra_env: dict[str, str] = {}
        isolated_config_path: Path | None = None
        if defaults.isolate_user_config:
            run_dir.mkdir(parents=True, exist_ok=True)
            isolated_config_path = run_dir / "opencode.json"
            isolated_payload = build_isolated_opencode_config(
                read_only=read_only or options.agent in ("plan", "explore")
            )
            isolated_config_path.write_text(
                json.dumps(isolated_payload, indent=2) + "\n",
                encoding="utf-8",
            )
            xdg_config_dir = run_dir / "xdg_config"
            xdg_config_dir.mkdir(parents=True, exist_ok=True)
            extra_env["OPENCODE_CONFIG"] = str(isolated_config_path)
            extra_env["XDG_CONFIG_HOME"] = str(xdg_config_dir)

        env = sanitize_env(
            self._config.security.blocked_env_prefixes,
            base_env=base_env,
            extra_env=extra_env,
        )
        metadata: dict[str, Any] = {
            "worker": self.worker.value,
            "cwd": str(worktree_path),
            "run_dir": str(run_dir),
            "agent": options.agent,
            "thinking": options.thinking,
            "standalone": defaults.standalone,
            "archived": defaults.archived,
            "isolated_config_path": str(isolated_config_path) if isolated_config_path else None,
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
        """Parse OpenCode JSON stdout and stderr into final text and error classifications."""
        text_parts: list[str] = []
        plain_lines: list[str] = []
        json_errors: list[str] = []
        events_count = 0
        session_id: str | None = None

        stripped_stdout = stdout_text.strip()
        parsed_events: list[Mapping[str, Any]] = []

        for raw_line in stdout_text.splitlines():
            stripped = raw_line.strip()
            if not stripped:
                continue
            try:
                loaded = json.loads(stripped)
            except json.JSONDecodeError:
                plain_lines.append(stripped)
                continue
            if isinstance(loaded, Mapping):
                parsed_events.append(loaded)
            else:
                plain_lines.append(stripped)

        if not parsed_events and stripped_stdout.startswith("{"):
            try:
                single_obj = json.loads(stripped_stdout)
            except json.JSONDecodeError:
                single_obj = None
            if isinstance(single_obj, Mapping):
                parsed_events.append(single_obj)
                plain_lines.clear()

        for event in parsed_events:
            events_count += 1
            if isinstance(event.get("sessionID"), str):
                session_id = event["sessionID"]

            text_piece = _extract_opencode_text(event)
            if text_piece:
                text_parts.append(text_piece)

            err_text = _extract_opencode_error(event)
            if err_text is not None:
                json_errors.append(err_text)

        final_raw = "\n\n".join(text_parts) if text_parts else "\n".join(plain_lines).strip()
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
        if session_id is not None:
            raw_metadata["session_id"] = session_id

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
