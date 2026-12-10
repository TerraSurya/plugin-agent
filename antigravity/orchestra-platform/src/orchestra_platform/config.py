"""Configuration loading and path resolution for Orchestra Platform."""

from __future__ import annotations

import os
import tomllib
from pathlib import Path
from typing import Literal

from pydantic import BaseModel, Field

DEFAULT_DATA_DIR = "~/.local/share/orchestra-platform"
DEFAULT_CONFIG_FILENAME = "config.toml"


class RuntimeConfig(BaseModel):
    """Runtime directory, concurrency, and retention settings."""

    data_dir: Path = Field(default_factory=lambda: Path(DEFAULT_DATA_DIR).expanduser())
    max_concurrent_tasks: int = Field(default=3, ge=1, le=16)
    default_timeout_sec: int = Field(default=600, ge=10, le=7200)
    max_timeout_sec: int = Field(default=3600, ge=30, le=14400)
    worktree_ttl_hours: int = Field(default=72, ge=1)
    run_log_ttl_hours: int = Field(default=168, ge=1)


class SecurityConfig(BaseModel):
    """Filesystem allowlist, output bounding, and environment filtering."""

    allowed_repo_roots: list[Path] = Field(
        default_factory=lambda: [Path("~/Workspace/projects").expanduser()]
    )
    max_output_chars: int = Field(default=20000, ge=1000, le=200000)
    blocked_env_prefixes: list[str] = Field(
        default_factory=lambda: [
            "AWS_",
            "FIREBASE_",
            "GITHUB_TOKEN",
            "GH_TOKEN",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "NPM_TOKEN",
        ]
    )


class BinariesConfig(BaseModel):
    """Absolute or PATH-resolvable binary locations."""

    git: str = "/usr/sbin/git"
    codex: str = "/home/surya/.local/bin/codex"
    opencode: str = "/usr/sbin/opencode"


class CodexDefaultsConfig(BaseModel):
    """Default parameters for Codex CLI workers."""

    default_sandbox: Literal["workspace-write", "read-only"] = "workspace-write"
    network_access: bool = False
    ignore_user_config: bool = True
    default_reasoning_effort: Literal["low", "medium", "high", "xhigh", "max", "ultra"] = "medium"


class OpenCodeDefaultsConfig(BaseModel):
    """Default parameters for OpenCode CLI workers."""

    default_agent: Literal["build", "plan", "explore", "general"] = "build"
    standalone: bool = True
    archived: bool = True
    isolate_user_config: bool = True
    rate_limit_cooldown_minutes: int = Field(default=30, ge=1, le=1440)


class WorkersConfig(BaseModel):
    """Per-worker default configurations."""

    codex: CodexDefaultsConfig = Field(default_factory=CodexDefaultsConfig)
    opencode: OpenCodeDefaultsConfig = Field(default_factory=OpenCodeDefaultsConfig)


class OrchestraConfig(BaseModel):
    """Top-level configuration object for Orchestra Platform."""

    runtime: RuntimeConfig = Field(default_factory=RuntimeConfig)
    security: SecurityConfig = Field(default_factory=SecurityConfig)
    binaries: BinariesConfig = Field(default_factory=BinariesConfig)
    workers: WorkersConfig = Field(default_factory=WorkersConfig)

    @property
    def db_path(self) -> Path:
        """Path to the SQLite WAL state database."""
        return self.runtime.data_dir / "state.db"

    @property
    def worktrees_dir(self) -> Path:
        """Root directory holding managed Git worktrees."""
        return self.runtime.data_dir / "worktrees"

    @property
    def runs_dir(self) -> Path:
        """Root directory holding task run logs and metadata."""
        return self.runtime.data_dir / "runs"

    @property
    def locks_dir(self) -> Path:
        """Directory holding per-repository advisory flock files."""
        return self.runtime.data_dir / "locks"


def _expand_paths(raw_data: dict) -> dict:
    """Expand `~` in configured directory paths without mutating caller input."""
    data = {k: dict(v) if isinstance(v, dict) else v for k, v in raw_data.items()}
    runtime = data.get("runtime")
    if isinstance(runtime, dict) and "data_dir" in runtime:
        runtime["data_dir"] = Path(str(runtime["data_dir"])).expanduser()
    security = data.get("security")
    if isinstance(security, dict) and "allowed_repo_roots" in security:
        security["allowed_repo_roots"] = [
            Path(str(item)).expanduser() for item in security["allowed_repo_roots"]
        ]
    return data


def load_config(config_path: Path | None = None) -> OrchestraConfig:
    """Load TOML configuration from explicit path, env var, or default data dir."""
    candidate: Path | None = config_path
    if candidate is None and (env_path := os.environ.get("ORCHESTRA_CONFIG")):
        candidate = Path(env_path).expanduser()
    if candidate is None:
        default_candidate = Path(DEFAULT_DATA_DIR).expanduser() / DEFAULT_CONFIG_FILENAME
        if default_candidate.exists():
            candidate = default_candidate

    if candidate is None or not candidate.exists():
        return OrchestraConfig()

    parsed = tomllib.loads(candidate.read_text(encoding="utf-8"))
    return OrchestraConfig.model_validate(_expand_paths(parsed))


def ensure_data_dirs(config: OrchestraConfig) -> None:
    """Create runtime state, worktrees, runs, and locks directories safely."""
    for directory in (
        config.runtime.data_dir,
        config.worktrees_dir,
        config.runs_dir,
        config.locks_dir,
    ):
        directory.mkdir(parents=True, exist_ok=True)
