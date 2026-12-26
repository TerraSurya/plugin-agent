"""Model catalog parsing, synchronization, and cooldown tracking."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from collections.abc import Mapping
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any, Literal

from orchestra_platform.adapters.base import resolve_binary_exists
from orchestra_platform.config import OrchestraConfig
from orchestra_platform.db import StateStore, utc_now_iso
from orchestra_platform.models import ModelCatalogRecord, OrchestraError, WorkerName
from orchestra_platform.security import redact_secrets, sanitize_env, truncate_output

_MAX_SYNC_ERROR_CHARS = 1000
_CODEX_METADATA_KEYS: tuple[str, ...] = (
    "display_name",
    "description",
    "default_reasoning_level",
    "visibility",
    "priority",
    "context_window",
    "max_context_window",
    "supported_in_api",
)


def default_codex_cache_path() -> Path:
    """Return the read-only path to Codex CLI's local `models_cache.json`."""
    codex_home = os.environ.get("CODEX_HOME", "~/.codex")
    return Path(codex_home).expanduser() / "models_cache.json"


def is_opencode_free_model(model_id: str, provider: str) -> bool:
    """Return True when an OpenCode model ID represents a $0 free-tier model."""
    return provider == "opencode" or model_id.endswith("-free") or model_id == "opencode/big-pickle"


def parse_opencode_models_output(
    output: str,
    *,
    synced_at: str | None = None,
) -> list[ModelCatalogRecord]:
    """Parse line-delimited `opencode models` stdout into `ModelCatalogRecord` entries."""
    timestamp = synced_at or utc_now_iso()
    records: list[ModelCatalogRecord] = []
    seen: set[str] = set()

    for raw_line in output.splitlines():
        token = raw_line.strip()
        if not token or token.startswith("#"):
            continue
        if any(ch.isspace() for ch in token):
            continue
        if token in seen:
            continue
        seen.add(token)

        provider = token.split("/", 1)[0] if "/" in token else "opencode"
        records.append(
            ModelCatalogRecord(
                worker=WorkerName.OPENCODE,
                model_id=token,
                provider=provider,
                is_free=is_opencode_free_model(token, provider),
                reasoning_levels=[],
                is_available=True,
                cooldown_until=None,
                raw_metadata_json=None,
                last_synced_at=timestamp,
            )
        )

    return records


def parse_codex_models_cache_payload(
    payload: Mapping[str, Any],
    *,
    synced_at: str | None = None,
) -> list[ModelCatalogRecord]:
    """Parse an in-memory `~/.codex/models_cache.json` object into `ModelCatalogRecord` items."""
    raw_models = payload.get("models")
    if not isinstance(raw_models, list):
        raise OrchestraError(
            "CATALOG_PARSE_ERROR",
            "Codex models cache JSON does not contain a 'models' list.",
        )

    timestamp = synced_at or utc_now_iso()
    cache_context: dict[str, Any] = {}
    for key in ("client_version", "fetched_at"):
        val = payload.get(key)
        if isinstance(val, str) and val.strip():
            cache_context[key] = val.strip()

    records: list[ModelCatalogRecord] = []
    seen: set[str] = set()

    for entry in raw_models:
        if not isinstance(entry, Mapping):
            continue
        slug = entry.get("slug")
        if not isinstance(slug, str) or not slug.strip():
            continue
        slug = slug.strip()
        if slug in seen:
            continue
        seen.add(slug)

        reasoning_levels: list[str] = []
        raw_levels = entry.get("supported_reasoning_levels")
        if isinstance(raw_levels, list):
            for level in raw_levels:
                if isinstance(level, Mapping):
                    effort = level.get("effort")
                    if (
                        isinstance(effort, str)
                        and effort.strip()
                        and effort not in reasoning_levels
                    ):
                        reasoning_levels.append(effort.strip())

        metadata: dict[str, Any] = dict(cache_context)
        for key in _CODEX_METADATA_KEYS:
            if key in entry and entry[key] is not None:
                metadata[key] = entry[key]

        supported_in_api = entry.get("supported_in_api")
        is_available = True if supported_in_api is None else bool(supported_in_api)

        records.append(
            ModelCatalogRecord(
                worker=WorkerName.CODEX,
                model_id=slug,
                provider="openai",
                is_free=False,
                reasoning_levels=reasoning_levels,
                is_available=is_available,
                cooldown_until=None,
                raw_metadata_json=json.dumps(metadata, sort_keys=True) if metadata else None,
                last_synced_at=timestamp,
            )
        )

    return records


def parse_codex_models_cache(
    cache_path: Path | None = None,
    *,
    synced_at: str | None = None,
) -> list[ModelCatalogRecord]:
    """Read `~/.codex/models_cache.json` (read-only) and return parsed Codex model records."""
    target = cache_path.expanduser() if cache_path is not None else default_codex_cache_path()
    if not target.is_file():
        raise OrchestraError(
            "CATALOG_SOURCE_NOT_FOUND",
            f"Codex models cache file not found: {target}",
            {"path": str(target)},
        )

    try:
        raw_text = target.read_text(encoding="utf-8")
        payload = json.loads(raw_text)
    except (OSError, json.JSONDecodeError) as exc:
        raise OrchestraError(
            "CATALOG_PARSE_ERROR",
            f"Failed to read or parse Codex models cache at {target}: {exc}",
            {"path": str(target)},
        ) from exc

    if not isinstance(payload, Mapping):
        raise OrchestraError(
            "CATALOG_PARSE_ERROR",
            f"Codex models cache at {target} must be a JSON object.",
            {"path": str(target)},
        )

    return parse_codex_models_cache_payload(payload, synced_at=synced_at)


def sync_opencode_models(
    config: OrchestraConfig,
    store: StateStore,
    *,
    timeout_sec: float = 15.0,
    base_env: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Execute `opencode models` and upsert discovered models into `model_catalog`."""
    binary = config.binaries.opencode
    if not resolve_binary_exists(binary):
        raise OrchestraError(
            "CATALOG_SYNC_FAILED",
            f"OpenCode binary not found or not executable: {binary}",
            {"worker": WorkerName.OPENCODE.value, "binary_path": binary},
        )

    argv: list[str] = [binary, "models"]
    if config.workers.opencode.standalone:
        argv.append("--standalone")

    def _run_with_env(extra_env: Mapping[str, str] | None) -> subprocess.CompletedProcess[str]:
        env = sanitize_env(
            config.security.blocked_env_prefixes,
            base_env=base_env,
            extra_env=extra_env,
        )
        return subprocess.run(
            argv,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout_sec,
            env=env,
            shell=False,
            check=False,
        )

    try:
        if config.workers.opencode.isolate_user_config:
            with tempfile.TemporaryDirectory(prefix="orchestra-oc-models-") as tmp_dir:
                iso_cfg = Path(tmp_dir) / "opencode.json"
                iso_cfg.write_text('{"mcp": {}}\n', encoding="utf-8")
                proc = _run_with_env({"OPENCODE_CONFIG": str(iso_cfg)})
        else:
            proc = _run_with_env(None)
    except (OSError, subprocess.SubprocessError) as exc:
        raise OrchestraError(
            "CATALOG_SYNC_FAILED",
            f"Failed to execute OpenCode model discovery: {redact_secrets(str(exc))}",
            {"worker": WorkerName.OPENCODE.value},
        ) from exc

    if proc.returncode != 0:
        detail = "\n".join(p for p in (proc.stderr.strip(), proc.stdout.strip()) if p)
        bounded, _ = truncate_output(redact_secrets(detail), _MAX_SYNC_ERROR_CHARS)
        raise OrchestraError(
            "CATALOG_SYNC_FAILED",
            f"`opencode models` failed with exit code {proc.returncode}: {bounded}",
            {"worker": WorkerName.OPENCODE.value, "returncode": proc.returncode},
        )

    records = parse_opencode_models_output(proc.stdout)
    if not records:
        raise OrchestraError(
            "CATALOG_SYNC_FAILED",
            "`opencode models` returned no parseable model IDs.",
            {"worker": WorkerName.OPENCODE.value},
        )

    counts = store.upsert_models(
        WorkerName.OPENCODE,
        records,
        mark_missing_unavailable=True,
    )
    return {
        "worker": WorkerName.OPENCODE.value,
        **counts,
        "free_models": sum(1 for r in records if r.is_free),
        "model_ids": [r.model_id for r in records],
        "last_synced_at": records[0].last_synced_at,
    }


def sync_codex_models(
    config: OrchestraConfig,
    store: StateStore,
    *,
    cache_path: Path | None = None,
) -> dict[str, Any]:
    """Read `~/.codex/models_cache.json` and upsert Codex models into `model_catalog`."""
    _ = config
    records = parse_codex_models_cache(cache_path)
    counts = store.upsert_models(
        WorkerName.CODEX,
        records,
        mark_missing_unavailable=bool(records),
    )
    return {
        "worker": WorkerName.CODEX.value,
        **counts,
        "model_ids": [r.model_id for r in records],
        "last_synced_at": records[0].last_synced_at if records else utc_now_iso(),
    }


def sync_model_catalog(
    config: OrchestraConfig,
    store: StateStore,
    *,
    worker: Literal["opencode", "codex", "all"] = "all",
    codex_cache_path: Path | None = None,
    timeout_sec: float = 15.0,
) -> dict[str, Any]:
    """Refresh one or both worker model catalogs into SQLite."""
    if worker == "opencode":
        res = sync_opencode_models(config, store, timeout_sec=timeout_sec)
        return {"workers": {"opencode": res}, "errors": {}}

    if worker == "codex":
        res = sync_codex_models(config, store, cache_path=codex_cache_path)
        return {"workers": {"codex": res}, "errors": {}}

    if worker != "all":
        raise OrchestraError(
            "INVALID_ARGUMENT",
            f"Unsupported worker filter for catalog refresh: {worker!r}",
            {"worker": worker},
        )

    workers_result: dict[str, Any] = {}
    errors: dict[str, dict[str, Any]] = {}
    first_error: OrchestraError | None = None

    try:
        workers_result["opencode"] = sync_opencode_models(
            config,
            store,
            timeout_sec=timeout_sec,
        )
    except OrchestraError as exc:
        errors["opencode"] = exc.to_dict()
        first_error = exc

    try:
        workers_result["codex"] = sync_codex_models(
            config,
            store,
            cache_path=codex_cache_path,
        )
    except OrchestraError as exc:
        errors["codex"] = exc.to_dict()
        if first_error is None:
            first_error = exc

    if not workers_result and first_error is not None:
        raise OrchestraError(
            "CATALOG_SYNC_FAILED",
            "Model catalog refresh failed for all requested workers.",
            {"errors": errors},
        ) from first_error

    return {"workers": workers_result, "errors": errors}


def list_catalog_models(
    store: StateStore,
    *,
    worker: WorkerName | None = None,
    free_only: bool = True,
    healthy_only: bool = True,
) -> dict[str, Any]:
    """Query `model_catalog` and return a JSON-serializable payload."""
    records = store.list_models(
        worker=worker,
        free_only=free_only,
        healthy_only=healthy_only,
    )
    items: list[dict[str, Any]] = []
    for record in records:
        item = record.model_dump(mode="json")
        if record.raw_metadata_json:
            try:
                item["metadata"] = json.loads(record.raw_metadata_json)
            except json.JSONDecodeError:
                item["metadata"] = None
        else:
            item["metadata"] = None
        items.append(item)

    return {
        "worker": worker.value if worker is not None else None,
        "free_only": free_only,
        "healthy_only": healthy_only,
        "count": len(items),
        "models": items,
    }


def apply_rate_limit_cooldown(
    config: OrchestraConfig,
    store: StateStore,
    worker: WorkerName,
    model_id: str | None,
) -> str | None:
    """Set `cooldown_until` on a rate-limited model and return the ISO timestamp."""
    if not model_id:
        return None
    minutes = config.workers.opencode.rate_limit_cooldown_minutes
    cooldown_until = (datetime.now(UTC) + timedelta(minutes=minutes)).isoformat()
    store.set_model_cooldown(worker, model_id, cooldown_until)
    return cooldown_until
