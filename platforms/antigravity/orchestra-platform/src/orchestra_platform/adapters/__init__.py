"""Native worker CLI adapters for Orchestra Platform."""

from __future__ import annotations

from orchestra_platform.adapters.base import (
    AdapterCommand,
    ParsedWorkerOutput,
    WorkerAdapter,
    WorkerCapabilities,
    WorkerHealthStatus,
)
from orchestra_platform.adapters.codex import CodexAdapter
from orchestra_platform.adapters.opencode import OpenCodeAdapter
from orchestra_platform.config import OrchestraConfig
from orchestra_platform.models import WorkerName

__all__ = [
    "AdapterCommand",
    "CodexAdapter",
    "OpenCodeAdapter",
    "ParsedWorkerOutput",
    "WorkerAdapter",
    "WorkerCapabilities",
    "WorkerHealthStatus",
    "build_default_adapters",
]


def build_default_adapters(config: OrchestraConfig) -> dict[WorkerName, WorkerAdapter]:
    """Instantiate all built-in worker adapters keyed by `WorkerName`."""
    return {
        WorkerName.CODEX: CodexAdapter(config),
        WorkerName.OPENCODE: OpenCodeAdapter(config),
    }
