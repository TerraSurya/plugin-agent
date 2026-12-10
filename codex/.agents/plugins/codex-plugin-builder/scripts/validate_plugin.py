#!/usr/bin/env python3
"""Strict validator for OpenAI Codex & ChatGPT Agent Plugins (1.0 schema, skills, MCP, marketplace)."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any
from urllib.parse import urlsplit

KEBAB_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+([+-].+)?$")
AGENT_PLUGIN_SCHEMA = "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"


def _add(findings: list[dict[str, str]], severity: str, file_rel: str, message: str) -> None:
    findings.append({"severity": severity, "file": file_rel, "message": message})


def _parse_frontmatter(text: str) -> dict[str, Any] | None:
    if not text.startswith("---\n") and not text.startswith("---\r\n"):
        return None
    lines = text.splitlines()
    end_idx = next((idx for idx in range(1, len(lines)) if lines[idx].strip() == "---"), None)
    if end_idx is None:
        return None
    data: dict[str, Any] = {}
    fm = lines[1:end_idx]
    i = 0
    while i < len(fm):
        line = fm[i]
        if not line.strip() or line.strip().startswith("#") or ":" not in line or line.startswith((" ", "\t", "-")):
            i += 1
            continue
        k, raw = line.split(":", 1)
        k = k.strip()
        v = raw.strip()
        if v in (">", ">-", "|", "|-"):
            buf: list[str] = []
            i += 1
            while i < len(fm) and (fm[i].startswith((" ", "\t")) or fm[i].strip() == ""):
                buf.append(fm[i].strip())
                i += 1
            data[k] = " ".join(p for p in buf if p) if v.startswith(">") else "\n".join(buf)
            continue
        data[k] = v.strip("'\"")
        i += 1
    return data


def _resolve_safe(base: Path, rel_str: str, label: str, findings: list[dict[str, str]], file_rel: str) -> Path | None:
    candidate = (base / rel_str).resolve()
    try:
        candidate.relative_to(base.resolve())
    except ValueError:
        _add(findings, "error", file_rel, f"Path '{rel_str}' in '{label}' escapes root directory.")
        return None
    return candidate


def _validate_skills_dir(skills_dir: Path, root: Path, findings: list[dict[str, str]]) -> int:
    if not skills_dir.is_dir():
        return 0
    count = 0
    for entry in sorted(skills_dir.iterdir()):
        if not entry.is_dir():
            continue
        skill_md = entry / "SKILL.md"
        rel = skill_md.relative_to(root).as_posix()
        if not skill_md.is_file():
            _add(findings, "error", rel, "Skill directory missing SKILL.md.")
            continue
        count += 1
        fm = _parse_frontmatter(skill_md.read_text(encoding="utf-8"))
        if fm is None:
            _add(findings, "error", rel, "SKILL.md missing YAML frontmatter.")
            continue
        s_name = fm.get("name")
        if not isinstance(s_name, str) or not KEBAB_RE.match(s_name) or len(s_name) > 64:
            _add(findings, "error", rel, "Skill 'name' must be kebab-case <= 64 chars.")
        elif s_name != entry.name:
            _add(findings, "error", rel, f"Skill 'name' ('{s_name}') must match directory '{entry.name}'.")
        s_desc = fm.get("description")
        if not isinstance(s_desc, str) or not s_desc.strip() or len(s_desc) > 1024:
            _add(findings, "error", rel, "Skill 'description' must be 1..1024 chars.")
    return count


def _validate_mcp_file(
    mcp_path: Path, root: Path, surface: str, findings: list[dict[str, str]], *, portable_manifest: bool
) -> int:
    rel = mcp_path.relative_to(root).as_posix()
    try:
        data = json.loads(mcp_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add(findings, "error", rel, f"Invalid JSON in MCP config: {exc}")
        return 0
    servers = data.get("mcpServers") if isinstance(data, dict) else None
    if not isinstance(servers, dict):
        _add(findings, "error", rel, "MCP config must contain 'mcpServers' object.")
        return 0

    for srv_name, cfg in servers.items():
        if not isinstance(cfg, dict):
            _add(findings, "error", rel, f"MCP server '{srv_name}' must be an object.")
            continue
        label = f"MCP server '{srv_name}'"
        transport = cfg.get("type")
        portable_target = surface in {"all", "chatgpt"}
        if portable_manifest and transport not in ("stdio", "streamable-http"):
            _add(findings, "error", rel, f"{label} must declare type 'streamable-http' or 'stdio'.")
        if transport == "stdio" or "command" in cfg:
            command = cfg.get("command")
            if not isinstance(command, str) or not command.strip() or "url" in cfg or transport in ("http", "streamable-http"):
                _add(findings, "error", rel, f"{label} needs a stdio command without a remote URL.")
            if portable_target:
                _add(findings, "error", rel, f"{label} uses local stdio, which requires Codex local.")
            continue

        url = cfg.get("url")
        try:
            parsed = urlsplit(url) if isinstance(url, str) else None
            schemes = ("https",) if portable_target else ("http", "https")
            valid_url = (
                parsed is not None and parsed.scheme in schemes and bool(parsed.hostname)
                and parsed.username is None and parsed.password is None and not parsed.fragment
            )
        except ValueError:
            valid_url = False
        if not valid_url:
            expected = "an absolute HTTPS URL" if portable_target else "an absolute HTTP or HTTPS URL"
            _add(findings, "error", rel, f"{label} requires {expected} without credentials or a fragment.")
        extensions = cfg.get("extensions")
        openai = extensions.get("com.openai") if isinstance(extensions, dict) else None
        if isinstance(openai, dict) and "auth" in openai:
            auth = openai["auth"]
            if not isinstance(auth, dict) or auth.get("type") not in ("none", "oauth", "mixed", "api_key"):
                _add(findings, "error", rel, f"{label} has an invalid OpenAI server authentication type.")
    return len(servers)


def _validate_single_plugin(plugin_dir: Path, root: Path, surface: str, findings: list[dict[str, str]]) -> dict[str, Any]:
    manifest_path = plugin_dir / "plugin.json"
    portable_manifest = manifest_path.is_file()
    if not portable_manifest:
        legacy_path = plugin_dir / ".codex-plugin" / "plugin.json"
        if legacy_path.is_file():
            manifest_path = legacy_path
        else:
            _add(findings, "error", (plugin_dir / "plugin.json").relative_to(root).as_posix(), "Missing plugin.json manifest.")
            return {}

    rel = manifest_path.relative_to(root).as_posix()
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _add(findings, "error", rel, f"Invalid JSON: {exc}")
        return {}

    if not isinstance(manifest, dict):
        _add(findings, "error", rel, "Manifest root must be an object.")
        return {}

    if portable_manifest and manifest.get("$schema") != AGENT_PLUGIN_SCHEMA:
        _add(findings, "error", rel, f"Root plugin.json must declare the Agent Plugins schema {AGENT_PLUGIN_SCHEMA}.")

    name = manifest.get("name")
    if not isinstance(name, str) or not KEBAB_RE.match(name) or len(name) > 64:
        _add(findings, "error", rel, "Field 'name' is required and must be kebab-case <= 64 chars.")
    version = manifest.get("version")
    if not isinstance(version, str) or not SEMVER_RE.match(version):
        _add(findings, "error", rel, "Field 'version' is required and must be semver (e.g. 1.0.0).")
    desc = manifest.get("description")
    if not isinstance(desc, str) or not desc.strip():
        _add(findings, "error", rel, "Field 'description' is required and must be non-empty.")

    openai_ext = (manifest.get("extensions") or {}).get("com.openai") if isinstance(manifest.get("extensions"), dict) else None
    if isinstance(openai_ext, dict):
        if "auth" in openai_ext:
            _add(findings, "error", rel, "Declare OpenAI MCP authentication on the server entry in mcp.json.")
        iface = openai_ext.get("interface")
        if isinstance(iface, dict):
            sd = iface.get("shortDescription")
            if isinstance(sd, str) and len(sd) > 30:
                _add(findings, "error", rel, f"extensions.com.openai.interface.shortDescription is {len(sd)} chars (max 30).")
            dp = iface.get("defaultPrompt")
            if isinstance(dp, list) and len(dp) > 3:
                _add(findings, "warning", rel, "defaultPrompt array has more than 3 prompts.")

    skills_rel = "./skills/" if portable_manifest else manifest.get("skills", "./skills/")
    if portable_manifest and manifest.get("skills", "./skills/") not in ("./skills/", "./skills"):
        _add(findings, "error", rel, "Root plugin.json discovers skills only in the root skills/ directory.")
    skills_count = 0
    if isinstance(skills_rel, str):
        skills_path = _resolve_safe(plugin_dir, skills_rel, "skills", findings, rel)
        if skills_path:
            if "skills" in manifest and not skills_path.is_dir():
                _add(findings, "error", rel, f"Configured skills path '{skills_rel}' does not exist.")
            else:
                skills_count = _validate_skills_dir(skills_path, root, findings)

    mcp_count = 0
    mcp_rel = manifest.get("mcpServers")
    if portable_manifest:
        if (plugin_dir / ".mcp.json").is_file() or mcp_rel not in (None, "./mcp.json"):
            _add(findings, "error", rel, "Root plugin.json discovers root mcp.json. Migrate legacy MCP declarations.")
        if (plugin_dir / "mcp.json").is_file() or mcp_rel == "./mcp.json":
            mcp_rel = "./mcp.json"
        elif (plugin_dir / ".mcp.json").is_file():
            mcp_rel = "./.mcp.json"
    if isinstance(mcp_rel, str):
        mcp_path = _resolve_safe(plugin_dir, mcp_rel, "mcpServers", findings, rel)
        if mcp_path and mcp_path.is_file():
            mcp_count = _validate_mcp_file(mcp_path, root, surface, findings, portable_manifest=portable_manifest)
        elif mcp_path:
            _add(findings, "error", rel, f"Configured mcpServers file '{mcp_rel}' does not exist.")
    elif not portable_manifest and (plugin_dir / ".mcp.json").is_file():
        _add(findings, "error", rel, "Codex compatibility manifest must declare mcpServers to load .mcp.json.")

    extension = openai_ext if portable_manifest else manifest
    if surface in {"all", "chatgpt"}:
        if isinstance(extension, dict) and extension.get("requires_local_executor") is True:
            _add(findings, "error", rel, "This plugin declares requires_local_executor and requires a local client.")
        if (
            (plugin_dir / "hooks" / "hooks.json").is_file() or (plugin_dir / "hooks.json").is_file()
            or (isinstance(extension, dict) and "hooks" in extension)
        ):
            _add(findings, "error", rel, f"Local hooks detected; unsupported for portable/ChatGPT surface '{surface}'.")

    return {"name": name, "skills": skills_count, "mcpServers": mcp_count}


def validate_plugin(target_dir: str | Path, *, strict: bool = True, surface: str = "all") -> dict[str, Any]:
    """Validate a Codex / ChatGPT plugin or repo marketplace bundle."""
    if surface not in {"all", "chatgpt", "codex-local"}:
        raise ValueError("surface must be one of: all, chatgpt, codex-local")

    root = Path(target_dir).expanduser().resolve()
    findings: list[dict[str, str]] = []
    if not root.is_dir():
        _add(findings, "error", ".", f"Directory does not exist: {root}")
        return {"ok": False, "platform": "codex", "surface": surface, "targetDir": str(root), "findings": findings}

    marketplace_path = root / ".agents" / "plugins" / "marketplace.json"
    validated_plugins: list[dict[str, Any]] = []

    if marketplace_path.is_file() and not (root / "plugin.json").is_file() and not (root / ".codex-plugin" / "plugin.json").is_file():
        rel = ".agents/plugins/marketplace.json"
        try:
            mp = json.loads(marketplace_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            _add(findings, "error", rel, f"Invalid marketplace.json: {exc}")
            mp = {}
        plugins = mp.get("plugins") if isinstance(mp, dict) else None
        if not isinstance(plugins, list) or not plugins:
            _add(findings, "error", rel, "Marketplace must contain a non-empty 'plugins' array.")
        else:
            for item in plugins:
                if not isinstance(item, dict) or not isinstance(item.get("source"), dict):
                    _add(findings, "error", rel, "Each marketplace entry needs a source object.")
                    continue
                src = item["source"]
                policy = item.get("policy", {})
                if not isinstance(policy, dict) or policy.get("authentication", "ON_INSTALL") not in ("ON_INSTALL", "ON_USE"):
                    _add(findings, "error", rel, "Marketplace authentication must be ON_INSTALL or ON_USE.")
                if src.get("source") != "local":
                    continue
                source_path = src.get("path")
                if not isinstance(source_path, str) or not source_path.startswith("./"):
                    _add(findings, "error", rel, "Marketplace local source.path must start with './'.")
                    continue
                p_dir = _resolve_safe(root, source_path, "source.path", findings, rel)
                if p_dir and p_dir.is_dir():
                    validated_plugins.append(_validate_single_plugin(p_dir, root, surface, findings))
                elif p_dir:
                    _add(findings, "error", rel, f"Marketplace local plugin path '{source_path}' not found.")
    else:
        validated_plugins.append(_validate_single_plugin(root, root, surface, findings))

    has_errors = any(f["severity"] == "error" for f in findings)
    has_warnings = any(f["severity"] == "warning" for f in findings)
    ok = (not has_errors) and (not (strict and has_warnings))

    return {
        "ok": ok,
        "platform": "codex",
        "surface": surface,
        "targetDir": str(root),
        "plugins": validated_plugins,
        "findings": findings,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate an OpenAI Codex / ChatGPT plugin or marketplace bundle.")
    parser.add_argument("target", help="Path to plugin or marketplace repository root")
    parser.add_argument("--strict", action="store_true", help="Treat warnings as failures")
    parser.add_argument("--surface", default="all", choices=["all", "chatgpt", "codex-local"], help="Target runtime surface")
    parser.add_argument("--json", action="store_true", help="Output JSON")
    args = parser.parse_args()

    report = validate_plugin(args.target, strict=args.strict, surface=args.surface)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        status = "PASS" if report["ok"] else "FAIL"
        print(f"[{status}] Codex plugin ({report['surface']}) - {len(report['findings'])} findings")
        for f in report["findings"]:
            print(f"  - {f['severity'].upper()} {f['file']}: {f['message']}")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
