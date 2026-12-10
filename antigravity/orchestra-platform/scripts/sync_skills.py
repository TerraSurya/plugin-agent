"""Idempotent synchronization script for Orchestra Platform shared global skills."""

from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

SKILL_NAME_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")


@dataclass(slots=True)
class SymlinkAction:
    """Represents a planned or executed skill symlink operation."""

    skill_name: str
    source: Path
    target: Path
    status: str  # create | update | unchanged | conflict
    detail: str = ""


@dataclass(slots=True)
class SyncReport:
    """Summary of a sync_skills run."""

    dry_run: bool
    skills: list[str] = field(default_factory=list)
    actions: list[SymlinkAction] = field(default_factory=list)
    gemini_skills_json: Path | None = None
    gemini_entry_status: str = "unchanged"  # add | unchanged | invalid
    codex_synced: bool = False
    conflicts: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        """Serialize report into JSON-friendly dictionary."""
        return {
            "dry_run": self.dry_run,
            "skills": self.skills,
            "actions": [
                {
                    "skill_name": a.skill_name,
                    "source": str(a.source),
                    "target": str(a.target),
                    "status": a.status,
                    "detail": a.detail,
                }
                for a in self.actions
            ],
            "gemini_skills_json": str(self.gemini_skills_json) if self.gemini_skills_json else None,
            "gemini_entry_status": self.gemini_entry_status,
            "codex_synced": self.codex_synced,
            "conflicts": self.conflicts,
        }


def default_repo_root() -> Path:
    """Return the repository root containing this script."""
    return Path(__file__).resolve().parent.parent


def parse_skill_frontmatter(skill_md: Path) -> dict[str, str]:
    """Extract simple YAML frontmatter keys (`name`, `description`) from SKILL.md."""
    text = skill_md.read_text(encoding="utf-8")
    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        raise ValueError(f"{skill_md} is missing opening YAML frontmatter '---'")

    fm_lines: list[str] = []
    closing_idx: int | None = None
    for idx in range(1, len(lines)):
        if lines[idx].strip() == "---":
            closing_idx = idx
            break
        fm_lines.append(lines[idx])

    if closing_idx is None:
        raise ValueError(f"{skill_md} is missing closing YAML frontmatter '---'")

    result: dict[str, str] = {}
    current_key: str | None = None
    block_lines: list[str] = []

    def _flush() -> None:
        nonlocal current_key, block_lines
        if current_key is not None:
            result[current_key] = " ".join(part.strip() for part in block_lines if part.strip())
            current_key = None
            block_lines = []

    for line in fm_lines:
        if not line.strip():
            continue
        if not line.startswith((" ", "\t")) and ":" in line:
            _flush()
            key, val = line.split(":", 1)
            key = key.strip()
            val = val.strip()
            if val in {">-", "|", ">", "|-"}:
                current_key = key
                block_lines = []
            else:
                result[key] = val.strip("\"'")
        elif current_key is not None:
            block_lines.append(line)

    _flush()
    return result


def discover_shared_skills(source_dir: Path) -> list[Path]:
    """Discover and validate shared skill directories inside `source_dir`."""
    if not source_dir.is_dir():
        raise FileNotFoundError(f"Shared skills source directory does not exist: {source_dir}")

    skills: list[Path] = []
    for entry in sorted(source_dir.iterdir(), key=lambda p: p.name):
        if not entry.is_dir() or entry.name.startswith("."):
            continue
        skill_md = entry / "SKILL.md"
        if not skill_md.is_file():
            continue
        fm = parse_skill_frontmatter(skill_md)
        skill_name = fm.get("name", "")
        description = fm.get("description", "")
        if not SKILL_NAME_RE.match(skill_name):
            raise ValueError(
                f"Invalid skill name {skill_name!r} in {skill_md}: must be lowercase-hyphenated"
            )
        if skill_name != entry.name:
            raise ValueError(
                f"Skill frontmatter name {skill_name!r} does not match folder {entry.name!r}"
            )
        if not description.strip():
            raise ValueError(f"Skill {skill_name} in {skill_md} has an empty description")
        skills.append(entry)
    return skills


def _collect_reserved_names(codex_system_dir: Path | None) -> set[str]:
    if codex_system_dir is None or not codex_system_dir.is_dir():
        return set()
    return {p.name for p in codex_system_dir.iterdir() if p.is_dir()}


def _plan_or_apply_symlink(
    skill_dir: Path,
    target_root: Path,
    *,
    dry_run: bool,
    reserved_names: set[str],
) -> SymlinkAction:
    skill_name = skill_dir.name
    src = skill_dir.resolve()
    dst = target_root / skill_name

    if skill_name in reserved_names:
        return SymlinkAction(
            skill_name=skill_name,
            source=src,
            target=dst,
            status="conflict",
            detail=f"Collides with Codex built-in system skill {skill_name!r}",
        )

    if dst.is_symlink():
        try:
            existing_target = dst.resolve(strict=False)
        except OSError:
            existing_target = Path()
        if existing_target == src:
            return SymlinkAction(
                skill_name=skill_name,
                source=src,
                target=dst,
                status="unchanged",
                detail="Symlink already points to shared skill",
            )
        # Only replace broken/stale symlinks pointing inside the same repo's shared-skills.
        if existing_target.name == skill_name and existing_target.parent.name == "shared-skills":
            if not dry_run:
                target_root.mkdir(parents=True, exist_ok=True)
                dst.unlink()
                dst.symlink_to(src)
            return SymlinkAction(
                skill_name=skill_name,
                source=src,
                target=dst,
                status="update",
                detail=f"Updated symlink from {existing_target} to {src}",
            )
        return SymlinkAction(
            skill_name=skill_name,
            source=src,
            target=dst,
            status="conflict",
            detail=f"Existing symlink points elsewhere: {existing_target}",
        )

    if dst.exists():
        return SymlinkAction(
            skill_name=skill_name,
            source=src,
            target=dst,
            status="conflict",
            detail=f"Non-symlink path already exists at {dst}",
        )

    if not dry_run:
        target_root.mkdir(parents=True, exist_ok=True)
        dst.symlink_to(src)

    return SymlinkAction(
        skill_name=skill_name,
        source=src,
        target=dst,
        status="create",
        detail=f"Symlink {dst} -> {src}",
    )


def _format_skills_json_entry(agents_skills_dir: Path) -> str:
    default_agents = Path("~/.agents/skills").expanduser().resolve()
    if agents_skills_dir.expanduser().resolve() == default_agents:
        return "~/.agents/skills"
    return str(agents_skills_dir.expanduser().resolve())


def _sync_gemini_skills_json(
    gemini_skills_json: Path,
    agents_skills_dir: Path,
    *,
    dry_run: bool,
) -> str:
    resolved_agents = agents_skills_dir.expanduser().resolve()
    data: dict[str, Any]
    if gemini_skills_json.exists():
        raw_text = gemini_skills_json.read_text(encoding="utf-8").strip()
        parsed = json.loads(raw_text) if raw_text else {}
        if not isinstance(parsed, dict):
            return "invalid"
        data = parsed
    else:
        data = {}

    entries = data.get("entries")
    if entries is None:
        entries = []
    elif not isinstance(entries, list):
        return "invalid"

    for item in entries:
        if isinstance(item, dict) and isinstance(item.get("path"), str):
            raw_entry_path = item["path"]
            if raw_entry_path == "~/.agents/skills" and resolved_agents == (
                Path("~/.agents/skills").expanduser().resolve()
            ):
                return "unchanged"
            try:
                if Path(raw_entry_path).expanduser().resolve() == resolved_agents:
                    return "unchanged"
            except OSError:
                continue

    new_entries = list(entries)
    new_entries.append({"path": _format_skills_json_entry(agents_skills_dir)})
    data["entries"] = new_entries

    if not dry_run:
        gemini_skills_json.parent.mkdir(parents=True, exist_ok=True)
        gemini_skills_json.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")

    return "add"


def sync_skills(
    *,
    source_dir: Path | None = None,
    agents_skills_dir: Path | None = None,
    gemini_skills_json: Path | None = None,
    codex_skills_dir: Path | None = None,
    codex_system_dir: Path | None = None,
    include_codex: bool | None = None,
    dry_run: bool = True,
) -> SyncReport:
    """Sync shared skills to `~/.agents/skills`, `~/.gemini/config/skills.json`, and Codex."""
    src_dir = (source_dir or (default_repo_root() / "shared-skills")).expanduser()
    agents_dir = (agents_skills_dir or Path("~/.agents/skills")).expanduser()
    gemini_json = (gemini_skills_json or Path("~/.gemini/config/skills.json")).expanduser()
    codex_dir = (codex_skills_dir or Path("~/.codex/skills")).expanduser()
    system_dir = (codex_system_dir or (codex_dir / ".system")).expanduser()

    skill_dirs = discover_shared_skills(src_dir)
    reserved = _collect_reserved_names(system_dir)
    should_sync_codex = (
        include_codex
        if include_codex is not None
        else (codex_dir.exists() or codex_dir.parent.exists())
    )

    def _run_pass(pass_dry_run: bool) -> SyncReport:
        pass_report = SyncReport(
            dry_run=dry_run,
            skills=[d.name for d in skill_dirs],
            gemini_skills_json=gemini_json,
            codex_synced=should_sync_codex,
        )
        for skill_dir in skill_dirs:
            action = _plan_or_apply_symlink(
                skill_dir,
                agents_dir,
                dry_run=pass_dry_run,
                reserved_names=reserved,
            )
            pass_report.actions.append(action)
            if action.status == "conflict":
                pass_report.conflicts.append(f"{action.target}: {action.detail}")

        entry_status = _sync_gemini_skills_json(gemini_json, agents_dir, dry_run=pass_dry_run)
        pass_report.gemini_entry_status = entry_status
        if entry_status == "invalid":
            pass_report.conflicts.append(
                f"{gemini_json}: existing JSON is not an object with entries list"
            )

        if should_sync_codex:
            for skill_dir in skill_dirs:
                action = _plan_or_apply_symlink(
                    skill_dir,
                    codex_dir,
                    dry_run=pass_dry_run,
                    reserved_names=reserved,
                )
                pass_report.actions.append(action)
                if action.status == "conflict":
                    pass_report.conflicts.append(f"{action.target}: {action.detail}")
        return pass_report

    preflight = _run_pass(pass_dry_run=True)
    if dry_run or preflight.conflicts:
        return preflight
    return _run_pass(pass_dry_run=False)


def build_parser() -> argparse.ArgumentParser:
    """Build CLI argument parser for `sync_skills.py`."""
    parser = argparse.ArgumentParser(
        description="Idempotently symlink Orchestra shared-skills and register Antigravity skills.",
    )
    mode_group = parser.add_mutually_exclusive_group()
    mode_group.add_argument(
        "--dry-run",
        action="store_true",
        help="Show planned changes without modifying the filesystem (default).",
    )
    mode_group.add_argument(
        "--apply",
        action="store_true",
        help="Apply symlinks and register ~/.agents/skills in ~/.gemini/config/skills.json.",
    )
    parser.add_argument("--source-dir", type=Path, default=None, help="Path to shared-skills/.")
    parser.add_argument(
        "--agents-dir",
        type=Path,
        default=None,
        help="Target global agents skills directory (default: ~/.agents/skills).",
    )
    parser.add_argument(
        "--gemini-skills-json",
        type=Path,
        default=None,
        help="Path to Antigravity skills.json (default: ~/.gemini/config/skills.json).",
    )
    parser.add_argument(
        "--codex-dir",
        type=Path,
        default=None,
        help="Target Codex skills directory (default: ~/.codex/skills).",
    )
    codex_group = parser.add_mutually_exclusive_group()
    codex_group.add_argument(
        "--codex",
        action="store_true",
        help="Always sync symlinks into ~/.codex/skills/ even if ~/.codex does not exist yet.",
    )
    codex_group.add_argument(
        "--skip-codex",
        action="store_true",
        help="Skip symlinking into ~/.codex/skills/.",
    )
    parser.add_argument("--json", action="store_true", help="Emit JSON summary.")
    return parser


def main(argv: list[str] | None = None) -> int:
    """CLI entrypoint."""
    parser = build_parser()
    args = parser.parse_args(argv)
    dry_run = not args.apply
    include_codex: bool | None = None
    if args.codex:
        include_codex = True
    elif args.skip_codex:
        include_codex = False

    report = sync_skills(
        source_dir=args.source_dir,
        agents_skills_dir=args.agents_dir,
        gemini_skills_json=args.gemini_skills_json,
        codex_skills_dir=args.codex_dir,
        include_codex=include_codex,
        dry_run=dry_run,
    )

    if args.json:
        print(json.dumps(report.to_dict(), indent=2))
    else:
        mode_label = "DRY-RUN" if report.dry_run else "APPLIED"
        print(f"[{mode_label}] Discovered {len(report.skills)} shared skill(s): {report.skills}")
        for act in report.actions:
            print(f"  - {act.status.upper()}: {act.target} ({act.detail})")
        print(f"  - GEMINI skills.json ({report.gemini_skills_json}): {report.gemini_entry_status}")
        if report.conflicts:
            print("Conflicts detected:", file=sys.stderr)
            for item in report.conflicts:
                print(f"  ! {item}", file=sys.stderr)

    return 1 if report.conflicts else 0


if __name__ == "__main__":
    raise SystemExit(main())
