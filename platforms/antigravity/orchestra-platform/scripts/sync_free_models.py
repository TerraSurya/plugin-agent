"""CLI entrypoint to sync OpenCode free models and Codex cached models into SQLite."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from orchestra_platform.catalog import sync_model_catalog
from orchestra_platform.config import ensure_data_dirs, load_config
from orchestra_platform.db import StateStore
from orchestra_platform.models import OrchestraError


def main(argv: list[str] | None = None) -> int:
    """Run model catalog sync and print human-readable or JSON summary."""
    parser = argparse.ArgumentParser(
        description="Sync OpenCode free models and Codex cached models into Orchestra SQLite.",
    )
    parser.add_argument(
        "--config",
        type=Path,
        default=None,
        help="Optional path to Orchestra TOML config file.",
    )
    parser.add_argument(
        "--worker",
        choices=("opencode", "codex", "all"),
        default="all",
        help="Which worker catalog to refresh (default: all).",
    )
    parser.add_argument(
        "--codex-cache",
        type=Path,
        default=None,
        help="Optional override path for Codex models_cache.json.",
    )
    parser.add_argument(
        "--timeout-sec",
        type=float,
        default=15.0,
        help="Subprocess timeout in seconds for `opencode models` (default: 15).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON summary to stdout.",
    )
    args = parser.parse_args(argv)

    config = load_config(args.config)
    ensure_data_dirs(config)
    store = StateStore(config.db_path)
    store.initialize()

    try:
        result = sync_model_catalog(
            config,
            store,
            worker=args.worker,
            codex_cache_path=args.codex_cache,
            timeout_sec=args.timeout_sec,
        )
    except OrchestraError as exc:
        if args.json:
            print(json.dumps(exc.to_dict(), indent=2))
        else:
            print(f"[error] {exc.code}: {exc.message}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(result, indent=2))
        return 0

    for worker_name, summary in result.get("workers", {}).items():
        print(
            f"[{worker_name}] total={summary['total']} added={summary['added']} "
            f"updated={summary['updated']} retired={summary['retired']}"
        )
    for worker_name, err in result.get("errors", {}).items():
        print(f"[{worker_name}] warning: {err['error_code']} - {err['message']}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
