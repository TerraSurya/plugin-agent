#!/usr/bin/env python3
"""Audit and test all 4 Tier-2 Platform Plugin Builders from the Tier-1 Master Meta-Builder."""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

def _find_repo_root(start: Path) -> Path:
    for candidate in (start, *start.parents):
        if (candidate / "tools/plugin_builder.py").is_file() and (candidate / "Cargo.toml").is_file():
            return candidate
    return start.parents[4]


REPO_ROOT = _find_repo_root(Path(__file__).resolve())
PLUGIN_MANIFEST_MARKERS = (
    "plugin.json",
    ".antigravity-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    ".agents/plugins/marketplace.json",
    ".cursor-plugin/plugin.json",
    "opencode.json",
    "package.json",
)

PLATFORM_SPECS: dict[str, dict[str, str]] = {
    "antigravity": {
        "workspace": "antigravity",
        "builder_dir": "antigravity/.agents/plugins/agy-builder",
        "templates_dir": "antigravity/.agents/plugins/agy-builder/templates",
        "references_dir": "antigravity/.agents/plugins/agy-builder/references",
        "schemas_dir": "antigravity/.agents/plugins/agy-builder/schemas",
        "validator": "antigravity/.agents/plugins/agy-builder/scripts/validate_plugin.py",
        "validate_target": "antigravity/.agents/plugins/agy-builder",
        "tests_dir": "antigravity/tests",
        "default_output_dir": "antigravity/<plugin-name>",
    },
    "codex": {
        "workspace": "codex",
        "builder_dir": "codex/.agents/plugins/codex-plugin-builder",
        "templates_dir": "codex/.agents/plugins/codex-plugin-builder/templates",
        "references_dir": "codex/.agents/plugins/codex-plugin-builder/references",
        "schemas_dir": "codex/.agents/plugins/codex-plugin-builder/schemas",
        "validator": "codex/.agents/plugins/codex-plugin-builder/scripts/validate_plugin.py",
        "validate_target": "codex/.agents/plugins/codex-plugin-builder",
        "tests_dir": "codex/tests",
        "default_output_dir": "codex/<plugin-name>",
    },
    "opencode": {
        "workspace": "opencode",
        "builder_dir": "opencode/.opencode/plugins/opencode-plugin-builder",
        "templates_dir": "opencode/.opencode/builder/knowledge/templates",
        "references_dir": "opencode/.opencode/builder/knowledge/references",
        "schemas_dir": "opencode/.opencode/builder/knowledge/schemas",
        "validator": "opencode/.opencode/builder/scripts/validate_plugin.py",
        "validate_target": "opencode",
        "tests_dir": "opencode/tests",
        "default_output_dir": "opencode/<plugin-name>",
    },
    "claude-code": {
        "workspace": "claude-code",
        "builder_dir": "claude-code/.claude/builders/claude-plugin-builder",
        "templates_dir": "claude-code/.claude/builders/claude-plugin-builder/templates",
        "references_dir": "claude-code/.claude/builders/claude-plugin-builder/references",
        "schemas_dir": "claude-code/.claude/builders/claude-plugin-builder/schemas",
        "validator": "claude-code/.claude/builders/claude-plugin-builder/scripts/validate_plugin.py",
        "validate_target": "claude-code/.claude/builders/claude-plugin-builder",
        "tests_dir": "claude-code/tests",
        "default_output_dir": "claude-code/<plugin-name>",
    },
}


def list_platform_builders() -> list[dict[str, Any]]:
    """Summarize each Tier-2 Platform Builder's location, assets, and generated app plugins."""
    items: list[dict[str, Any]] = []
    cli = REPO_ROOT / "tools/plugin_builder.py"
    canonical = []
    if cli.is_file():
        output = subprocess.check_output(
            [sys.executable, "-B", str(cli), "catalog"], text=True, timeout=60
        )
        canonical = json.loads(output)["plugins"]
    reserved = {"tests", "README.md", "GEMINI.md", "AGENTS.md", "CLAUDE.md", "opencode.json"}
    for platform, cfg in PLATFORM_SPECS.items():
        ws = REPO_ROOT / cfg["workspace"]
        bdir = REPO_ROOT / cfg["builder_dir"]
        tdir = REPO_ROOT / cfg["templates_dir"]
        rdir = REPO_ROOT / cfg["references_dir"]
        sdir = REPO_ROOT / cfg["schemas_dir"]
        app_plugins: list[str] = []
        if ws.is_dir():
            for entry in sorted(ws.iterdir()):
                if entry.name.startswith(".") or entry.name in reserved or not entry.is_dir():
                    continue
                if any((entry / marker).is_file() for marker in PLUGIN_MANIFEST_MARKERS):
                    app_plugins.append(entry.name)
        profiles = {"codex-local", "chatgpt-web"} if platform == "codex" else {platform}
        canonical_plugins = [
            {"name": plugin["name"], "targets": sorted(profiles & plugin["targets"].keys())}
            for plugin in canonical
            if "nativePath" not in plugin and profiles & plugin["targets"].keys()
        ]
        items.append(
            {
                "platform": platform,
                "workspace": str(ws),
                "builderDir": str(bdir),
                "builderExists": bdir.is_dir(),
                "templates": sorted(p.name for p in tdir.iterdir() if p.is_dir()) if tdir.is_dir() else [],
                "referencesCount": len(list(rdir.glob("*.md"))) if rdir.is_dir() else 0,
                "schemasCount": len(list(sdir.glob("*.json"))) if sdir.is_dir() else 0,
                "defaultOutputPattern": str(REPO_ROOT / cfg["default_output_dir"]),
                "appPluginsInWorkspace": app_plugins,
                "canonicalAppPlugins": canonical_plugins,
            }
        )
    return items


def audit_platform_builder(platform: str = "all", *, strict: bool = True, run_tests: bool = True) -> dict[str, Any]:
    """Validate one or all Tier-2 Platform Builders and run their unit test suites."""
    targets = list(PLATFORM_SPECS.keys()) if platform == "all" else [platform]
    for p in targets:
        if p not in PLATFORM_SPECS:
            raise ValueError(f"Unknown platform '{p}'. Expected one of: all, {', '.join(PLATFORM_SPECS)}")

    results: dict[str, Any] = {}
    overall_ok = True

    # Validate Tier-1 meta-builder itself via `agy` when installed, or fall back to agy-builder --no-cli in CI.
    meta_dir = REPO_ROOT / ".agents" / "plugins" / "meta-builder"
    agy_bin = shutil.which("agy")
    meta_check: dict[str, Any] = {"exists": meta_dir.is_dir(), "ok": meta_dir.is_dir()}
    if meta_dir.is_dir():
        if agy_bin:
            cmd = [agy_bin, "plugin", "validate", str(meta_dir), "--json"]
            if strict:
                cmd.append("--strict")
            proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60, check=False)
            meta_check["validator"] = "agy"
        else:
            agy_validator = REPO_ROOT / PLATFORM_SPECS["antigravity"]["validator"]
            cmd = [sys.executable, "-B", str(agy_validator), str(meta_dir), "--no-cli", "--json"]
            if strict:
                cmd.append("--strict")
            proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60, check=False)
            meta_check["validator"] = "agy-builder-no-cli"
        meta_check["exitCode"] = proc.returncode
        meta_check["ok"] = proc.returncode == 0
        try:
            meta_check["report"] = json.loads(proc.stdout) if proc.stdout.strip() else None
        except json.JSONDecodeError:
            meta_check["report"] = proc.stdout.strip()
        if not meta_check["ok"]:
            overall_ok = False

    for p in targets:
        cfg = PLATFORM_SPECS[p]
        validator = REPO_ROOT / cfg["validator"]
        val_target = REPO_ROOT / cfg["validate_target"]
        tests_dir = REPO_ROOT / cfg["tests_dir"]
        entry: dict[str, Any] = {"platform": p, "validatorOk": False, "testsOk": not run_tests}

        val_cmd = [sys.executable, "-B", str(validator), str(val_target), "--json"]
        if strict:
            val_cmd.append("--strict")
        if p == "codex":
            val_cmd.extend(["--surface", "codex-local"])
        val_proc = subprocess.run(val_cmd, capture_output=True, text=True, timeout=60, check=False)
        entry["validatorExitCode"] = val_proc.returncode
        entry["validatorOk"] = val_proc.returncode == 0
        try:
            entry["validatorReport"] = json.loads(val_proc.stdout) if val_proc.stdout.strip() else None
        except json.JSONDecodeError:
            entry["validatorReport"] = val_proc.stdout.strip()

        if run_tests:
            test_proc = subprocess.run(
                [sys.executable, "-B", "-m", "unittest", "discover", "-s", str(tests_dir), "-v"],
                capture_output=True,
                text=True,
                timeout=120,
                check=False,
            )
            entry["testsExitCode"] = test_proc.returncode
            entry["testsOk"] = test_proc.returncode == 0
            entry["testsSummary"] = "\n".join(test_proc.stderr.strip().splitlines()[-4:])

        entry["ok"] = entry["validatorOk"] and entry["testsOk"]
        if not entry["ok"]:
            overall_ok = False
        results[p] = entry

    return {
        "ok": overall_ok,
        "metaBuilder": meta_check,
        "platforms": results,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Audit Tier-2 Platform Plugin Builders.")
    parser.add_argument("--list", action="store_true", help="List platform builders and app plugins")
    parser.add_argument("--platform", default="all", help="Platform name or 'all'")
    parser.add_argument("--strict", action="store_true", help="Enable strict validation")
    parser.add_argument("--no-tests", action="store_true", help="Skip unittest suites")
    parser.add_argument("--json", action="store_true", help="Output JSON")
    args = parser.parse_args()

    if args.list:
        payload = {"builders": list_platform_builders()}
        print(json.dumps(payload, indent=2))
        return 0

    report = audit_platform_builder(args.platform, strict=args.strict, run_tests=not args.no_tests)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        status = "PASS" if report["ok"] else "FAIL"
        print(f"[{status}] Master Meta-Builder Audit")
        for p, info in report["platforms"].items():
            p_status = "PASS" if info["ok"] else "FAIL"
            print(f"  - {p}: {p_status} (validator={info['validatorOk']}, tests={info['testsOk']})")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
