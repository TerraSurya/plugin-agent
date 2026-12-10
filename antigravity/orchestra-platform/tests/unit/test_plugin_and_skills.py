"""Unit tests for Antigravity plugin structure, skills frontmatter, and sync_skills.py."""

from __future__ import annotations

import importlib.util
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
PLUGIN_DIR = REPO_ROOT / "plugin"
SHARED_SKILLS_DIR = REPO_ROOT / "shared-skills"
SYNC_SCRIPT_PATH = REPO_ROOT / "scripts" / "sync_skills.py"

SKILL_NAME_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")

RESERVED_BUILTIN_OR_EXISTING_SKILLS: frozenset[str] = frozenset(
    {
        # Codex built-in ~/.codex/skills/.system/
        "create-statusline",
        "imagegen",
        "openai-docs",
        "review-agent",
        "skill-creator",
        "skill-installer",
        # Existing ~/.agents/skills/ & user skills
        "ecc",
        "colab-cli",
        "bruno-cli",
        "markdown-render-rules",
        "obsidian-memory",
    }
)


def _load_sync_module():
    if "sync_skills" in sys.modules:
        return sys.modules["sync_skills"]
    spec = importlib.util.spec_from_file_location("sync_skills", SYNC_SCRIPT_PATH)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def test_plugin_manifest_and_mcp_config() -> None:
    plugin_json = PLUGIN_DIR / "plugin.json"
    mcp_config_json = PLUGIN_DIR / "mcp_config.json"

    assert plugin_json.is_file()
    assert mcp_config_json.is_file()

    manifest = json.loads(plugin_json.read_text(encoding="utf-8"))
    assert manifest["name"] == "orchestra-platform"
    assert isinstance(manifest.get("version"), str) and manifest["version"].strip()

    mcp_cfg = json.loads(mcp_config_json.read_text(encoding="utf-8"))
    servers = mcp_cfg.get("mcpServers")
    assert isinstance(servers, dict) and len(servers) == 1

    server_key, server_def = next(iter(servers.items()))
    # Antigravity limits combined prefix + tool name to 64 chars (warn if prefix leaves <= 31).
    prefix = f"mcp_{manifest['name']}_{server_key}_"
    assert 64 - len(prefix) >= 32, f"MCP prefix too long: {prefix!r} ({len(prefix)} chars)"
    assert server_def["command"] == "uv"
    assert server_def["args"] == [
        "--directory",
        "/home/surya/Workspace/projects/plugin-agent/antigravity/orchestra-platform",
        "run",
        "--offline",
        "orchestra-mcp",
    ]


def test_plugin_rules_agents_md_budget_and_concepts() -> None:
    agents_md = PLUGIN_DIR / "rules" / "AGENTS.md"
    assert agents_md.is_file()
    raw_bytes = agents_md.read_bytes()
    assert 0 < len(raw_bytes) < 24_000, f"AGENTS.md size {len(raw_bytes)} exceeds 24,000 bytes"

    content = raw_bytes.decode("utf-8")
    for required_term in (
        "task_dispatch",
        "task_wait",
        "task_inspect",
        "worktree_diff",
        "worktree_cleanup",
        "model_catalog_list",
        "sandbox",
        "reasoning_effort",
        "agent",
        "INVALID_WORKER_OPTIONS",
    ):
        assert required_term in content, f"Missing required orchestration term: {required_term}"


@pytest.mark.parametrize(
    "skill_root,expected_names",
    [
        (
            PLUGIN_DIR / "skills",
            [
                "orchestra-parallel-bakeoff",
                "orchestra-review-worktree",
                "orchestra-route-task",
            ],
        ),
        (
            SHARED_SKILLS_DIR,
            [
                "orchestra-worker-protocol",
                "orchestra-worktree-hygiene",
            ],
        ),
    ],
)
def test_skills_frontmatter_and_zero_collision(
    skill_root: Path, expected_names: list[str]
) -> None:
    sync_mod = _load_sync_module()
    discovered = sorted(p.name for p in skill_root.iterdir() if p.is_dir())
    assert discovered == expected_names

    for folder_name in discovered:
        assert folder_name not in RESERVED_BUILTIN_OR_EXISTING_SKILLS
        assert not folder_name.startswith("source-command-")
        skill_md = skill_root / folder_name / "SKILL.md"
        assert skill_md.is_file()

        fm = sync_mod.parse_skill_frontmatter(skill_md)
        assert fm.get("name") == folder_name
        assert SKILL_NAME_RE.match(fm["name"])
        assert fm.get("description", "").strip()


def test_sync_skills_dry_run_and_apply_idempotent(tmp_path: Path) -> None:
    sync_mod = _load_sync_module()
    agents_dir = tmp_path / ".agents" / "skills"
    gemini_json = tmp_path / ".gemini" / "config" / "skills.json"
    codex_dir = tmp_path / ".codex" / "skills"
    codex_dir.parent.mkdir(parents=True, exist_ok=True)

    # Pre-seed skills.json to verify existing entries and inherits are preserved.
    gemini_json.parent.mkdir(parents=True, exist_ok=True)
    gemini_json.write_text(
        json.dumps(
            {
                "inherits": [{"path": "/tmp/shared.json"}],
                "entries": [{"path": "~/custom-skills"}],
            },
            indent=2,
        ),
        encoding="utf-8",
    )

    # 1. Dry-run makes zero filesystem mutations.
    dry_report = sync_mod.sync_skills(
        source_dir=SHARED_SKILLS_DIR,
        agents_skills_dir=agents_dir,
        gemini_skills_json=gemini_json,
        codex_skills_dir=codex_dir,
        dry_run=True,
    )
    assert dry_report.dry_run is True
    assert not dry_report.conflicts
    assert not agents_dir.exists()
    assert not codex_dir.exists()
    assert dry_report.gemini_entry_status == "add"
    assert all(action.status == "create" for action in dry_report.actions)

    # 2. Apply creates symlinks and appends entry without overwriting existing ones.
    apply_report = sync_mod.sync_skills(
        source_dir=SHARED_SKILLS_DIR,
        agents_skills_dir=agents_dir,
        gemini_skills_json=gemini_json,
        codex_skills_dir=codex_dir,
        dry_run=False,
    )
    assert apply_report.dry_run is False
    assert not apply_report.conflicts
    assert apply_report.codex_synced is True
    assert apply_report.gemini_entry_status == "add"

    for skill_name in ("orchestra-worker-protocol", "orchestra-worktree-hygiene"):
        expected_src = (SHARED_SKILLS_DIR / skill_name).resolve()
        agents_link = agents_dir / skill_name
        codex_link = codex_dir / skill_name
        assert agents_link.is_symlink() and agents_link.resolve() == expected_src
        assert codex_link.is_symlink() and codex_link.resolve() == expected_src

    saved_cfg = json.loads(gemini_json.read_text(encoding="utf-8"))
    assert saved_cfg["inherits"] == [{"path": "/tmp/shared.json"}]
    assert saved_cfg["entries"] == [
        {"path": "~/custom-skills"},
        {"path": str(agents_dir.resolve())},
    ]

    # 3. Second apply is strictly idempotent.
    second_report = sync_mod.sync_skills(
        source_dir=SHARED_SKILLS_DIR,
        agents_skills_dir=agents_dir,
        gemini_skills_json=gemini_json,
        codex_skills_dir=codex_dir,
        dry_run=False,
    )
    assert not second_report.conflicts
    assert second_report.gemini_entry_status == "unchanged"
    assert all(action.status == "unchanged" for action in second_report.actions)
    saved_after = json.loads(gemini_json.read_text(encoding="utf-8"))
    assert len(saved_after["entries"]) == 2


def test_sync_skills_conflict_and_cli_modes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sync_mod = _load_sync_module()
    agents_dir = tmp_path / ".agents" / "skills"
    gemini_json = tmp_path / ".gemini" / "config" / "skills.json"
    codex_dir = tmp_path / ".codex" / "skills"

    # Place an unrelated directory in agents_dir to verify collision protection.
    existing_dir = agents_dir / "orchestra-worker-protocol"
    existing_dir.mkdir(parents=True)
    sentinel = existing_dir / "KEEP.txt"
    sentinel.write_text("do not delete", encoding="utf-8")

    exit_code = sync_mod.main(
        [
            "--apply",
            "--source-dir",
            str(SHARED_SKILLS_DIR),
            "--agents-dir",
            str(agents_dir),
            "--gemini-skills-json",
            str(gemini_json),
            "--codex-dir",
            str(codex_dir),
            "--skip-codex",
            "--json",
        ]
    )
    assert exit_code == 1
    assert sentinel.read_text(encoding="utf-8") == "do not delete"

    captured = capsys.readouterr()
    payload = json.loads(captured.out)
    assert payload["dry_run"] is False
    assert any("orchestra-worker-protocol" in msg for msg in payload["conflicts"])

    # Clean up conflict and verify default CLI mode is dry-run and exits 0.
    shutil.rmtree(existing_dir)
    dry_exit = sync_mod.main(
        [
            "--source-dir",
            str(SHARED_SKILLS_DIR),
            "--agents-dir",
            str(agents_dir),
            "--gemini-skills-json",
            str(gemini_json),
            "--skip-codex",
        ]
    )
    assert dry_exit == 0
    assert not gemini_json.exists()


def test_agy_plugin_validate_strict_when_available() -> None:
    agy_bin = shutil.which("agy")
    if agy_bin is None:
        pytest.skip("agy CLI not installed in PATH")

    proc = subprocess.run(
        [agy_bin, "plugin", "validate", str(PLUGIN_DIR), "--strict"],
        capture_output=True,
        text=True,
        check=False,
    )
    assert proc.returncode == 0, f"agy plugin validate failed:\n{proc.stdout}\n{proc.stderr}"
