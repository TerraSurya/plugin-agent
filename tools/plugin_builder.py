#!/usr/bin/env python3
"""Build native packages from the shared plugin sources in this checkout."""

from __future__ import annotations

import argparse
from contextlib import contextmanager, nullcontext
import json
import os
from pathlib import Path
from collections.abc import Iterator
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from urllib.parse import unquote, urlsplit

AGY_SCHEMA = "https://antigravity.google/schemas/v1/plugin.json"
UPSTREAM_PROVIDERS = {"git", "local", "npm", "pypi", "cargo", "homebrew", "release-asset", "remote-http"}
UPSTREAM_RUNNERS = {"npx", "uvx", "brew", "cargo", "pipx"}
UPSTREAM_MODES = {"vendored", "local-fetch-only", "pinned-ref", "detached", "remote-mcp", "package"}
COMPONENT_KINDS = {"skill", "rule", "agent", "command", "hook", "cli", "mcp-server"}
RISK_TIER_STRINGS = {
    "tier0-declarative": 0,
    "tier1-executable": 1,
    "tier2-runtime": 2,
}
UPSTREAM_FIELDS = {"id", "provider", "url", "ref", "mode", "riskTier", "runner"}
COMPONENT_FIELDS = {"id", "kind", "path", "platforms", "description", "riskTier", "dependsOn", "upstream"}
FRONTMATTER = re.compile(r"(?m)^([a-z][a-z0-9-]*):[ \t]*")
SLUG = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")
CONTROL_FILES = {"SKILL.md", "append.md", "frontmatter.json"}
IGNORE = shutil.ignore_patterns("node_modules", "dist", "__pycache__", "*.pyc", ".venv", ".git",
                                ".env", ".env.*", "config.env", "*.local.json", "*.local.toml",
                                "*.key", "*.pem", "credentials.json", "token.json")


def identifier(value: str) -> str:
    if not isinstance(value, str) or len(value) > 64 or not SLUG.fullmatch(value):
        raise ValueError(f"Invalid plugin, variant or skill identifier: {value!r}")
    return value


def read_json(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected an object in {path}")
    return data


def write_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def validate_relative_posix_path(value: object, label: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"Invalid {label}: expected a non-empty relative path")
    if value.startswith("/") or "\\" in value or "\x00" in value:
        raise ValueError(f"Invalid {label}: must be a relative POSIX path: {value!r}")
    parts = value.split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise ValueError(f"Invalid {label}: unsafe path segment in {value!r}")
    return value


def load_platform_specs(directory: Path) -> dict[str, dict]:
    """Load trusted builder data from this checkout, never from --workspace."""
    specs = {}
    for path in sorted(directory.glob("*.json")):
        if path.name == "schema.json":
            continue
        spec = read_json(path)
        name = identifier(spec["id"])
        if name != path.stem or spec["$schema"] != "./schema.json":
            raise ValueError(f"Invalid platform identity in {path}")
        package = spec["package"]
        for key in ("skills_dir", "manifest", "mcp"):
            validate_relative_posix_path(package[key], f"{name}.package.{key}")
        if "native_validator" in spec:
            validate_relative_posix_path(spec["native_validator"], f"{name}.native_validator")
        version = spec["agent_plugins_schema_version"]
        base = f"https://agent-plugins.org/schemas/{version}/"
        schemas = {"$schema": base + "plugin.schema.json", "mcp_schema": base + "mcp.schema.json"}
        if version == "1.1.0":
            schemas["hooks_schema"] = base + "hooks.schema.json"
        if version not in ("1.0.0", "1.1.0") or spec["agent_plugins"] != schemas:
            raise ValueError(f"Mismatched Agent Plugins schema version in {path}")
        specs[name] = spec
    if not specs:
        raise ValueError(f"No platform profiles in {directory}")
    return dict(sorted(specs.items(), key=lambda pair: pair[1]["package"]["order"]))


PLATFORM_SPECS = load_platform_specs(Path(__file__).resolve().parents[1] / "spec/platforms")
TARGETS = {name: (spec["package"]["label"], spec["package"]["skills_dir"])
           for name, spec in PLATFORM_SPECS.items()}
PLATFORM_NAMES = set(TARGETS) | {spec["target"]["id"] for spec in PLATFORM_SPECS.values() if spec["target"]}
MANIFESTS = {".antigravity-plugin/plugin.json", ".plugin-build.json"} | {
    spec["package"][key] for spec in PLATFORM_SPECS.values() for key in ("manifest", "mcp")
}
NATIVE_SCAFFOLDERS = {
    name: str(Path(spec["native_validator"]).with_name("scaffold_plugin.py"))
    for name, spec in PLATFORM_SPECS.items() if spec["target"] and "native_validator" in spec
}
AUTHORING_TARGETS = {
    "platforms": ["all", *(PLATFORM_SPECS[name]["target"]["id"] for name in NATIVE_SCAFFOLDERS)],
    "targets": list(TARGETS),
    "scaffold": list(NATIVE_SCAFFOLDERS),
}


def validate_risk_tier(value: object, label: str) -> int:
    if isinstance(value, bool):
        raise ValueError(f"Invalid {label}: boolean is not a valid riskTier")
    if isinstance(value, int) and value in (0, 1, 2):
        return value
    if isinstance(value, str) and value in RISK_TIER_STRINGS:
        return RISK_TIER_STRINGS[value]
    raise ValueError(
        f"Invalid {label}: expected 0, 1, 2, or tier0-declarative/tier1-executable/tier2-runtime"
    )


def validate_platform_list(value: object, label: str) -> list[str]:
    if not isinstance(value, list) or not value or not all(isinstance(p, str) for p in value):
        raise ValueError(f"Invalid {label}: expected a non-empty list of platform names")
    unknown = set(value) - PLATFORM_NAMES
    if unknown:
        raise ValueError(f"Invalid {label}: unknown platform(s): {', '.join(sorted(unknown))}")
    return value


def _validate_upstream_obj(upstream: object, label: str, *, require_id: bool = False) -> dict:
    if not isinstance(upstream, dict):
        raise ValueError(f"Invalid {label}: expected an object")
    unknown_keys = upstream.keys() - UPSTREAM_FIELDS
    if unknown_keys:
        raise ValueError(f"Unknown field(s) in {label}: {', '.join(sorted(unknown_keys))}")
    out: dict = {}
    if require_id or ("id" in upstream and upstream["id"] is not None):
        out["id"] = identifier(upstream.get("id"))
    provider = upstream.get("provider")
    if not isinstance(provider, str) or provider not in UPSTREAM_PROVIDERS:
        raise ValueError(
            f"Invalid {label}.provider: expected one of {', '.join(sorted(UPSTREAM_PROVIDERS))}"
        )
    url = upstream.get("url")
    if not isinstance(url, str) or not url.strip():
        raise ValueError(f"Invalid {label}.url: expected a non-empty string")
    ref = upstream.get("ref")
    if ref is not None and (not isinstance(ref, str) or not ref.strip()):
        raise ValueError(f"Invalid {label}.ref: expected a non-empty string")
    mode = upstream.get("mode")
    if mode is not None and (not isinstance(mode, str) or mode not in UPSTREAM_MODES):
        raise ValueError(
            f"Invalid {label}.mode: expected one of {', '.join(sorted(UPSTREAM_MODES))}"
        )
    runner = upstream.get("runner")
    if runner is not None and (not isinstance(runner, str) or runner not in UPSTREAM_RUNNERS):
        raise ValueError(
            f"Invalid {label}.runner: expected one of {', '.join(sorted(UPSTREAM_RUNNERS))}"
        )
    risk_tier = validate_risk_tier(upstream.get("riskTier"), f"{label}.riskTier")
    out["provider"] = provider
    out["url"] = url.strip()
    out["riskTier"] = risk_tier
    if ref is not None:
        out["ref"] = ref.strip()
    if mode is not None:
        out["mode"] = mode
    if runner is not None:
        out["runner"] = runner
    return out


def validate_handoff_contract(manifest: dict, name: str, *, source_dir: Path | None = None, check_paths: bool = False) -> dict:
    summary: dict = {"plugin": name, "hasContractFields": False}

    if "license" in manifest:
        lic = manifest["license"]
        if not isinstance(lic, str) or not lic.strip():
            raise ValueError(f"Invalid license for {name}: expected a non-empty SPDX identifier or note")
        summary["license"] = lic.strip()
        summary["hasContractFields"] = True

    if "supported_platforms" in manifest:
        summary["supported_platforms"] = validate_platform_list(
            manifest["supported_platforms"], f"supported_platforms for {name}"
        )
        summary["hasContractFields"] = True

    if "upstream" in manifest:
        summary["upstream"] = _validate_upstream_obj(manifest["upstream"], f"upstream for {name}")
        summary["hasContractFields"] = True

    upstream_ids: set[str] = set()
    if "upstreams" in manifest:
        raw_upstreams = manifest["upstreams"]
        if not isinstance(raw_upstreams, list) or not raw_upstreams:
            raise ValueError(f"Invalid upstreams for {name}: expected a non-empty list")
        normalized_upstreams: list[dict] = []
        for idx, item in enumerate(raw_upstreams):
            entry = _validate_upstream_obj(item, f"upstreams[{idx}] for {name}", require_id=True)
            uid = entry["id"]
            if uid in upstream_ids:
                raise ValueError(f"Duplicate upstream id {uid!r} in {name}")
            upstream_ids.add(uid)
            normalized_upstreams.append(entry)
        summary["upstreams"] = normalized_upstreams
        summary["hasContractFields"] = True

    if "components" in manifest:
        components = manifest["components"]
        if not isinstance(components, list):
            raise ValueError(f"Invalid components for {name}: expected a list")
        seen_keys: set[tuple[str, str]] = set()
        normalized: list[dict] = []
        for idx, item in enumerate(components):
            label = f"components[{idx}] for {name}"
            if not isinstance(item, dict):
                raise ValueError(f"Invalid {label}: expected an object")
            unknown_keys = item.keys() - COMPONENT_FIELDS
            if unknown_keys:
                raise ValueError(f"Unknown field(s) in {label}: {', '.join(sorted(unknown_keys))}")
            comp_id = identifier(item.get("id"))
            kind = item.get("kind")
            if not isinstance(kind, str) or kind not in COMPONENT_KINDS:
                raise ValueError(
                    f"Invalid kind in {label}: expected one of {', '.join(sorted(COMPONENT_KINDS))}"
                )
            key = (comp_id, kind)
            if key in seen_keys:
                raise ValueError(f"Duplicate component ({comp_id}, {kind}) in {name}")
            seen_keys.add(key)
            rel_path = validate_relative_posix_path(item.get("path"), f"path in {label}")
            platforms = validate_platform_list(item.get("platforms"), f"platforms in {label}")
            if "description" in item and (not isinstance(item["description"], str) or not item["description"].strip()):
                raise ValueError(f"Invalid description in {label}: expected a non-empty string")
            if "riskTier" in item:
                validate_risk_tier(item["riskTier"], f"riskTier in {label}")
            if "dependsOn" in item:
                deps = item["dependsOn"]
                if not isinstance(deps, list):
                    raise ValueError(f"Invalid dependsOn in {label}: expected a list of skill IDs")
                for dep in deps:
                    identifier(dep)
            comp_summary: dict = {"id": comp_id, "kind": kind, "path": rel_path, "platforms": platforms}
            if "upstream" in item and item["upstream"] is not None:
                comp_up = item["upstream"]
                if isinstance(comp_up, str):
                    if comp_up not in upstream_ids:
                        raise ValueError(
                            f"Unknown upstream reference {comp_up!r} in {label} (not declared in upstreams[])"
                        )
                    comp_summary["upstream"] = comp_up
                elif isinstance(comp_up, dict):
                    comp_summary["upstream"] = _validate_upstream_obj(comp_up, f"{label}.upstream")
                else:
                    raise ValueError(
                        f"Invalid upstream in {label}: expected an upstream ID string or object"
                    )
            if check_paths and source_dir is not None:
                resolved = (source_dir / rel_path).resolve()
                if not resolved.is_relative_to(source_dir.resolve()):
                    raise ValueError(f"Component path escapes plugin root in {label}: {rel_path}")
                if not resolved.exists():
                    raise ValueError(f"Declared component path does not exist in {label}: {rel_path}")
            normalized.append(comp_summary)
        summary["components"] = normalized
        summary["hasContractFields"] = True

    return summary


def _resolve_target_descriptor(root: Path, target: str) -> tuple[Path, dict, str, bool]:
    """Resolves a plugin ID (preferring `root/plugins/<id>`) or explicit path."""
    is_explicit_path = (
        target.startswith(("./", "../", "/"))
        or target.endswith("plugin-source.json")
        or os.sep in target
    )
    if not is_explicit_path and SLUG.fullmatch(target) and (root / "plugins" / target / "plugin-source.json").exists():
        source_dir, manifest = read_source(root, target)
        return source_dir / "plugin-source.json", manifest, manifest["name"], False
    candidate = Path(target)
    if is_explicit_path or candidate.exists():
        descriptor = candidate / "plugin-source.json" if candidate.is_dir() else candidate
        if not descriptor.is_file():
            raise ValueError(f"Plugin descriptor not found: {descriptor}")
        if descriptor.is_symlink() or descriptor.parent.is_symlink():
            raise ValueError(f"Symlinks are not validated: {descriptor}")
        manifest = read_json(descriptor)
        name = identifier(manifest.get("name"))
        for field in ("version", "description"):
            if not isinstance(manifest.get(field), str) or not manifest[field].strip():
                raise ValueError(f"Invalid {field} for {name}")
        supported = manifest.get("targets")
        if not isinstance(supported, dict) or not supported or supported.keys() - TARGETS.keys():
            raise ValueError(f"Invalid target profiles for {name}")
        return descriptor, manifest, name, True
    source_dir, manifest = read_source(root, target)
    return source_dir / "plugin-source.json", manifest, manifest["name"], False


def validate_contract_target(root: Path, target: str) -> dict:
    descriptor, manifest, name, _ = _resolve_target_descriptor(root, target)
    source_dir = descriptor.parent
    summary = validate_handoff_contract(manifest, name, source_dir=source_dir, check_paths=True)
    return {"ok": True, "descriptor": str(descriptor)} | summary


def read_source(root: Path, name: str) -> tuple[Path, dict]:
    source = root / "plugins" / identifier(name)
    descriptor = source / "plugin-source.json"
    if descriptor.resolve() != descriptor:
        raise ValueError(f"Symlinks are not packaged: {descriptor}")
    manifest = read_json(descriptor)
    if manifest.get("name") != name:
        raise ValueError(f"Plugin source name must match its directory: {source}")
    for field in ("version", "description"):
        if not isinstance(manifest.get(field), str) or not manifest[field].strip():
            raise ValueError(f"Invalid {field} for {name}")
    supported = manifest.get("targets")
    if not isinstance(supported, dict) or not supported or supported.keys() - TARGETS.keys():
        raise ValueError(f"Invalid target profiles for {name}")
    for target, options in supported.items():
        if not isinstance(options, dict):
            raise ValueError(f"Invalid profile {target} for {name}")
    validate_handoff_contract(manifest, name, source_dir=source, check_paths=False)
    return source, manifest


NATIVE_PLUGINS = {
    "zotero-cite": ("antigravity/zotero-cite", ["skills", "mcp-stdio", "citation panel"]),
    "orchestra-platform": ("antigravity/orchestra-platform/plugin", ["skills", "mcp-stdio", "sidecar"]),
}


def plugin_display_name(name: str, display_name: str | None, app_name: str | None) -> str:
    label = name.replace("-", " ").title() if display_name is None else display_name.strip()
    app = "Plugin Agent" if app_name is None else app_name.strip()
    if label.startswith("PA - "):
        supplied_app, separator, label = label.removeprefix("PA - ").partition(" - ")
        if not separator:
            raise ValueError("A full display name must follow PA - App Name - Plugin Name")
        if app_name is not None and app != supplied_app.strip():
            raise ValueError("App name does not match the app in the supplied display name")
        app, label = supplied_app.strip(), label.strip()
    if not app or not label or not app.isprintable() or not label.isprintable() or " - " in app:
        raise ValueError("App name and plugin display name must be non-empty and printable")
    return f"PA - {app} - {label}"


def scaffold_native(
    root: Path, name: str, target: str, template: str, destination: Path | None,
    display_name: str | None = None, *, app_name: str | None = None,
) -> dict:
    identifier(name)
    identifier(template)
    script = root / NATIVE_SCAFFOLDERS[target]
    command = [sys.executable, str(script), "--json", "--template", template, "--name", name]
    title = plugin_display_name(name, display_name, app_name)
    if target != "opencode":
        command.extend(("--display-name", title))
    if destination is not None:
        command.extend(("--target-dir", str(destination)))
    child = subprocess.run(command, capture_output=True, text=True, timeout=60, cwd=root)
    if not child.stdout.strip():
        raise ValueError(child.stderr.strip() or "Native scaffolder did not return a result")
    result = json.loads(child.stdout)
    if not isinstance(result, dict):
        raise ValueError("Native scaffolder did not return a JSON object")
    return result | {"ok": child.returncode == 0 and result.get("ok") is True}


def init_plugin(
    root: Path,
    name: str,
    targets: list[str],
    display_name: str | None = None,
    *,
    app_name: str | None = None,
    output_dir: Path | None = None,
    license_id: str | None = None,
    upstream: dict | None = None,
) -> Path:
    name = identifier(name)
    if not targets or len(set(targets)) != len(targets) or set(targets) - TARGETS.keys():
        raise ValueError("Select one or more distinct supported targets")
    title = plugin_display_name(name, display_name, app_name)
    if output_dir is None and name in NATIVE_PLUGINS:
        raise ValueError(f"Plugin name is already used by a native package: {name}")
    parent = output_dir.resolve() if output_dir is not None else (root.resolve() / "plugins")
    if parent.is_symlink():
        raise ValueError("Canonical source directory must not be a symlink")
    parent.mkdir(parents=True, exist_ok=True)
    destination = parent / name
    description = f"Starter skill for {name}."
    profiles = {target: {"capabilities": ["skills"]} for target in targets}
    manifest: dict = {
        "name": name,
        "displayName": title,
        "version": "0.1.0",
        "description": description,
        "supported_platforms": list(targets),
        "components": [
            {
                "id": name,
                "kind": "skill",
                "path": f"skills/{name}/SKILL.md",
                "platforms": list(targets),
            }
        ],
        "targets": profiles,
    }
    if license_id is not None:
        manifest["license"] = license_id.strip()
    if upstream is not None:
        manifest["upstream"] = upstream
    validate_handoff_contract(manifest, name, check_paths=False)
    with output_lock(parent):
        if parent.is_symlink() or destination.exists() or destination.is_symlink():
            raise ValueError(f"Plugin source destination is unavailable: {destination}")
        with tempfile.TemporaryDirectory(prefix=".source-", dir=parent) as temp:
            source = Path(temp)
            write_json(source / "plugin-source.json", manifest)
            skill = source / "skills" / name / "SKILL.md"
            skill.parent.mkdir(parents=True)
            skill.write_text(
                f"---\nname: {name}\ndescription: {description}\n---\n\n"
                f"# {title}\n\nDescribe when to use this skill, its steps, and how to verify the result.\n",
                encoding="utf-8",
            )
            source.rename(destination)
    return destination


def add_target_to_plugin(
    root: Path,
    target_ref: str,
    target: str,
    *,
    capabilities: list[str] | None = None,
    variant: str | None = None,
) -> dict:
    if target not in TARGETS:
        raise ValueError(f"Unsupported target: {target}")
    descriptor, _, _, _ = _resolve_target_descriptor(root, target_ref)
    if descriptor.resolve() != descriptor:
        raise ValueError(f"Plugin descriptor path must not contain symlinks: {descriptor}")
    source_dir = descriptor.parent

    with output_lock(source_dir):
        if descriptor.is_symlink() or descriptor.resolve() != descriptor:
            raise ValueError(f"Plugin descriptor path must not contain symlinks: {descriptor}")
        manifest = read_json(descriptor)
        name = identifier(manifest.get("name"))
        profiles = manifest.get("targets")
        if not isinstance(profiles, dict):
            raise ValueError(f"Invalid target profiles for {name}")
        if target in profiles:
            raise ValueError(f"Target {target!r} is already declared for {name}")

        profile: dict = {"capabilities": capabilities or ["skills"]}
        if variant is not None:
            profile["variant"] = identifier(variant)
        profiles[target] = profile

        if isinstance(manifest.get("supported_platforms"), list):
            if target not in manifest["supported_platforms"]:
                manifest["supported_platforms"].append(target)

        if isinstance(manifest.get("components"), list):
            for comp in manifest["components"]:
                if (
                    isinstance(comp, dict)
                    and isinstance(comp.get("platforms"), list)
                    and target not in comp["platforms"]
                ):
                    comp["platforms"].append(target)

        validate_handoff_contract(manifest, name, source_dir=source_dir, check_paths=False)
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            prefix=".plugin-source-",
            suffix=".tmp",
            dir=source_dir,
            delete=False,
        ) as tmp:
            tmp_path = Path(tmp.name)
            tmp.write(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n")
        try:
            os.replace(tmp_path, descriptor)
        except OSError:
            tmp_path.unlink(missing_ok=True)
            raise
    return {
        "ok": True,
        "plugin": name,
        "target": target,
        "descriptor": str(descriptor),
        "targets": sorted(profiles.keys()),
    }


def catalog(root: Path) -> dict:
    plugins = []
    fields = ("name", "description", "version", "displayName")
    for path in sorted((root / "plugins").glob("*/plugin-source.json")):
        _, manifest = read_source(root, path.parent.name)
        profiles = {}
        for target, options in manifest["targets"].items():
            profiles[target] = {
                "platform": TARGETS[target][0],
                "capabilities": options.get("capabilities", []),
                "prerequisites": options.get("prerequisites", []),
                "installation": (
                    "Connect the remote MCP in ChatGPT and follow the package README."
                    if target == "chatgpt-web" and options.get("mcp")
                    else PLATFORM_SPECS[target]["package"]["installation"]
                ),
            }
        plugins.append({key: manifest[key] for key in fields if key in manifest} | {"targets": profiles})
    for location, capabilities in NATIVE_PLUGINS.values():
        manifest_path = root / location / "plugin.json"
        if not manifest_path.is_file():
            continue
        manifest = read_json(manifest_path)
        plugins.append({key: manifest[key] for key in fields if key in manifest} | {
            "nativePath": location,
            "targets": {"antigravity": {
                "platform": "Antigravity", "capabilities": capabilities,
                "installation": f"Follow the native setup instructions under {Path(location).parent if location.endswith('/plugin') else location}.",
            }},
        })
    return {"platforms": list(dict.fromkeys(platform for platform, _ in TARGETS.values())), "plugins": sorted(plugins, key=lambda plugin: plugin["name"])}


def layers_for(source: Path, target: str, options: dict) -> list[Path]:
    names = [identifier(options.get("variant", target)), target]
    layers = [source, *(source / "variants" / name for name in dict.fromkeys(names))]
    for layer in layers:
        if layer.resolve() != layer:
            raise ValueError(f"Symlinks are not packaged: {layer}")
    return layers


def copy_tree(source: Path, destination: Path, skip: set[str] | None = None) -> None:
    if source.is_symlink():
        raise ValueError(f"Symlinks are not packaged: {source}")
    if not source.is_dir():
        return
    for directory, directories, files in os.walk(source):
        current = Path(directory)
        directories.sort()
        excluded = set(IGNORE(current, directories + files)) - {".env.example"}
        directories[:] = [name for name in directories if name not in excluded]
        for name in directories + sorted(files):
            src = current / name
            relative = src.relative_to(source)
            if name in excluded or (skip and relative.as_posix() in skip):
                continue
            if src.is_symlink():
                raise ValueError(f"Symlinks are not packaged: {src}")
            out = destination / relative
            if src.is_dir():
                out.mkdir(parents=True, exist_ok=True)
            elif src.is_file():
                out.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(src, out)


def parse_skill(content: str, skill_id: str) -> tuple[dict[str, str], str]:
    parts = re.split(r"(?m)^---[ \t]*\r?\n", content, maxsplit=2)
    if len(parts) != 3 or parts[0]:
        raise ValueError(f"Skill {skill_id} requires YAML frontmatter")
    metadata, body = parts[1:]
    matches = list(FRONTMATTER.finditer(metadata))
    fields = {}
    for index, match in enumerate(matches):
        name = match[1]
        if name in fields:
            raise ValueError(f"Duplicate skill field {name} in {skill_id}")
        end = matches[index + 1].start() if index + 1 < len(matches) else len(metadata)
        fields[name] = metadata[match.end():end].rstrip()
    if fields.get("name", "").strip("'\x22") != skill_id:
        raise ValueError(f"Skill name must match its directory: {skill_id}")
    if not fields.get("description") or not body.strip():
        raise ValueError(f"Skill {skill_id} requires a description and guidance")
    return fields, body


def validate_skill_fields(fields: dict, target: str, skill_id: str, *, shared: bool = False) -> None:
    portable = {"name", "description", "license", "compatibility", "metadata"}
    claude = {"disable-model-invocation", "user-invocable", "allowed-tools", "argument-hint", "context", "agent"}
    native = claude if target == "claude-code" and not shared else set()
    unsupported = fields.keys() - portable - native
    if unsupported:
        raise ValueError(f"Unsupported fields in {skill_id} for {target}: {', '.join(sorted(unsupported))}")


def _strip_fenced_code_blocks(text: str) -> str:
    """Strips CommonMark fenced code blocks (LF/CRLF, 0-3 leading spaces, >= opening length)."""
    out: list[str] = []
    fence_char = ""
    fence_len = 0
    for line in text.splitlines(keepends=True):
        stripped_eol = line.rstrip("\r\n")
        if not fence_char:
            match = re.match(r"^[ ]{0,3}(`{3,}|~{3,})", stripped_eol)
            if match:
                marker = match.group(1)
                if marker[0] == "~" or "`" not in stripped_eol[match.end():]:
                    fence_char = marker[0]
                    fence_len = len(marker)
                    continue
            out.append(line)
        else:
            close = re.match(r"^[ ]{0,3}(`{3,}|~{3,})[ \t]*$", stripped_eol)
            if close and close.group(1)[0] == fence_char and len(close.group(1)) >= fence_len:
                fence_char = ""
                fence_len = 0
    return "".join(out)


def render_skills(layers: list[Path], package: Path, target: str, options: dict) -> None:
    directories = [layer / "skills" for layer in layers]
    if any(directory.is_symlink() for directory in directories):
        raise ValueError("Skill directories must not be symlinks")
    skill_ids = sorted({p.name for folder in directories for p in folder.glob("*") if p.is_dir()})
    excluded = {identifier(value) for value in options.get("excludeSkills", [])}
    if excluded - set(skill_ids):
        raise ValueError(f"Unknown excluded skills: {', '.join(sorted(excluded - set(skill_ids)))}")
    paths = []
    for skill_id in skill_ids:
        identifier(skill_id)
        if skill_id in excluded:
            continue
        out = package / TARGETS[target][1] / skill_id
        effective = ""
        for index, folder in enumerate(directories):
            variant = folder / skill_id
            if variant.is_symlink() or any((variant / name).is_symlink() for name in CONTROL_FILES):
                raise ValueError(f"Symlinks are not packaged: {variant}")
            skill = variant / "SKILL.md"
            if skill.is_file():
                effective = skill.read_text(encoding="utf-8")
                fields, _ = parse_skill(effective, skill_id)
                validate_skill_fields(fields, target, skill_id, shared=index == 0)
            if not variant.is_dir():
                continue
            if not effective:
                raise ValueError(f"Missing SKILL.md for {skill_id}")
            metadata = variant / "frontmatter.json"
            if metadata.is_file():
                fields, body = parse_skill(effective, skill_id)
                overrides = read_json(metadata)
                if "name" in overrides:
                    raise ValueError(f"Platform metadata cannot rename skill {skill_id}")
                validate_skill_fields(overrides, target, skill_id, shared=index == 0)
                fields.update({key: json.dumps(value, ensure_ascii=False) for key, value in overrides.items()})
                encoded = "\n".join(f"{key}: {value}" for key, value in fields.items())
                effective = f"---\n{encoded}\n---\n{body}"
            append = variant / "append.md"
            if append.is_file():
                effective = effective.rstrip() + "\n\n" + append.read_text(encoding="utf-8").strip() + "\n"
            copy_tree(variant, out, CONTROL_FILES)
        if not effective:
            raise ValueError(f"Missing SKILL.md for {skill_id}")
        out.mkdir(parents=True, exist_ok=True)
        path = out / "SKILL.md"
        path.write_text(effective, encoding="utf-8")
        paths.append(path)
    for path in paths:
        raw_skill = path.read_text(encoding="utf-8")
        # Strip fenced code blocks before checking relative markdown links.
        unscoped = _strip_fenced_code_blocks(raw_skill)
        for link in re.findall(r"\]\(([^\s()]+)\)", unscoped):
            parts = urlsplit(link)
            if parts.scheme or parts.netloc or not parts.path:
                continue
            resolved = (path.parent / unquote(parts.path)).resolve()
            if not resolved.is_relative_to(package) or not resolved.exists():
                raise ValueError(f"Missing skill reference {link} in {path.relative_to(package)}")


def render_mcp(package: Path, target: str, options: dict) -> dict:
    spec = PLATFORM_SPECS[target]
    flavor = spec["package"]["format"]
    servers = options.get("mcp", {})
    if not isinstance(servers, dict):
        raise ValueError("MCP configuration must be a map")
    result = {}
    for name, server in servers.items():
        if not isinstance(server, dict):
            raise ValueError(f"Invalid MCP server {name}")
        transport = server.get("type")
        if spec["mcp_entry_template"] == "opencode-v2":
            flags = [key for key in ("enabled", "disabled") if key in server]
            if len(flags) > 1 or any(not isinstance(server[key], bool) for key in flags):
                raise ValueError(f"Use a single boolean disabled or enabled flag for {name}")
            disabled = server.get("disabled", not server.get("enabled", True))
        if transport == "stdio":
            if spec["mcp_entry_template"] == "remote-only":
                raise ValueError("ChatGPT web cannot package stdio MCP")
            command = server.get("command")
            args = server.get("args", [])
            if not isinstance(command, str) or not command or not isinstance(args, list) or not all(isinstance(arg, str) for arg in args):
                raise ValueError(f"Invalid command or args for {name}")
            env = server.get("env", {})
            if not isinstance(env, dict) or any(not isinstance(value, str) for value in env.values()):
                raise ValueError(f"Invalid MCP environment for {name}")
            cwd = server.get("cwd")
            if cwd is not None and (not isinstance(cwd, str) or flavor in ("opencode", "claude-code", "cursor")):
                raise ValueError(f"Unsupported explicit MCP cwd on {target}: {name}")
            paths = [command, *args]
            if cwd:
                paths.append(cwd)
            for token in paths:
                if token.startswith("${PLUGIN_ROOT}/"):
                    path = (package / token.removeprefix("${PLUGIN_ROOT}/")).resolve()
                    if not path.is_relative_to(package) or not path.exists():
                        raise ValueError(f"Missing or external MCP path for {name}: {token}")
            if spec["mcp_entry_template"] == "opencode-v2":
                launch = [part.replace("${PLUGIN_ROOT}", ".") for part in [command, *args]]
                server = {"type": "local", "command": launch, "disabled": disabled}
                if env:
                    server["environment"] = {key: value.replace("${PLUGIN_ROOT}", ".") for key, value in env.items()}
            elif flavor == "claude-code":
                launch = [part.replace("${PLUGIN_ROOT}", "${CLAUDE_PLUGIN_ROOT}") for part in [command, *args]]
                server = {"command": launch[0], "args": launch[1:]}
                if env:
                    server["env"] = {
                        key: value.replace("${PLUGIN_ROOT}", "${CLAUDE_PLUGIN_ROOT}") for key, value in env.items()
                    }
            elif flavor == "cursor":
                launch = [part.replace("${PLUGIN_ROOT}", ".") for part in [command, *args]]
                server = {"command": launch[0], "args": launch[1:]}
                if env:
                    server["env"] = {key: value.replace("${PLUGIN_ROOT}", ".") for key, value in env.items()}
            elif flavor == "antigravity":
                server = {key: value for key, value in server.items() if key != "type"}
        elif transport == "streamable-http":
            raw_url = server.get("url")
            if not isinstance(raw_url, str) or not raw_url.strip():
                raise ValueError(f"MCP server {name} requires a non-empty string url")
            url = urlsplit(raw_url)
            if url.scheme != "https" or not url.hostname or url.username or url.password:
                raise ValueError(f"MCP server {name} needs an HTTPS URL without credentials")
            headers: dict[str, dict[str, str]] = {}
            if "headers" in server:
                raw_headers = server["headers"]
                if not isinstance(raw_headers, dict) or any(
                    not isinstance(k, str) or not isinstance(v, str) for k, v in raw_headers.items()
                ):
                    raise ValueError(f"MCP server {name} headers must be a string-to-string object")
                headers = {"headers": raw_headers}
            if spec["mcp_entry_template"] == "opencode-v2":
                server = {"type": "remote", "url": raw_url, "disabled": disabled} | headers
            elif flavor == "antigravity":
                extras = {key: server[key] for key in ("variables", "disabled") if key in server}
                server = {"url": raw_url} | headers | extras
            elif flavor == "claude-code":
                server = {"type": "http", "url": raw_url} | headers
            elif flavor == "cursor":
                server = {"url": raw_url} | headers
        else:
            raise ValueError(f"Unsupported MCP transport for {name}: {transport}")
        result[name] = server
    return result


def write_package_manifest(package: Path, manifest: dict, target: str, options: dict) -> None:
    identity = {key: manifest[key] for key in ("name", "version", "description")}
    author = manifest.get("author", "Plugin Agent Team")
    native = options.get("manifest", {})
    servers = render_mcp(package, target, options)
    display = {"displayName": manifest["displayName"]} if manifest.get("displayName") else {}
    spec = PLATFORM_SPECS[target]
    layout = spec["package"]
    flavor = layout["format"]
    schema = spec["agent_plugins"]
    if flavor == "opencode":
        config = {
            "$schema": "https://opencode.ai/config.json",
            "name": manifest["name"],
            "permissions": [{"action": "read", "resource": "*.env*", "effect": "deny"}],
        } | native
        if servers:
            config["mcp"] = {"servers": servers}
        write_json(package / layout["manifest"], config)
        return

    if flavor == "antigravity":
        data = display | native | identity | {"$schema": AGY_SCHEMA, "author": author}
    elif flavor in ("claude-code", "cursor"):
        data = display | native | identity | {"author": {"name": author}}
    elif flavor == "agent-plugins":
        if native.get("$schema", schema["$schema"]) != schema["$schema"]:
            raise ValueError(f"Mismatched plugin.json schema for {target}")
        hooks = package / "hooks.json"
        if hooks.exists() and ("hooks_schema" not in schema or read_json(hooks).get("$schema") != schema["hooks_schema"]):
            raise ValueError(f"Mismatched hooks.json schema for {target}")
        data = identity | {"$schema": schema["$schema"], "author": {"name": author}}
        if target in ("codex-local", "chatgpt-web"):
            openai = dict(native)
            if display:
                openai["interface"] = display | openai.get("interface", {})
            if target == "codex-local":
                openai["requires_local_executor"] = True
            if openai:
                data["extensions"] = {"com.openai": openai}
        elif native:
            data["extensions"] = native
    else:
        raise ValueError(f"Unsupported package format: {flavor}")
    write_json(package / layout["manifest"], data)
    if servers:
        config = {"$schema": schema["mcp_schema"]} if flavor == "agent-plugins" else {}
        write_json(package / layout["mcp"], config | {"mcpServers": servers})


@contextmanager
def output_lock(directory: Path) -> Iterator[None]:
    lock = directory / ".plugin-build.lock"
    try:
        lock.mkdir()
    except FileExistsError as exc:
        raise ValueError(
            f"Another build is publishing to {directory} "
            f"(if no build is running, remove stale lock directory {lock})"
        ) from exc
    try:
        yield
    finally:
        lock.rmdir()


def build_plugin(root: Path, name: str, target: str, output_root: Path, *, replace: bool = False) -> Path:
    root = root.resolve()
    if name in NATIVE_PLUGINS:
        raise ValueError(f"{name} uses native installation at {NATIVE_PLUGINS[name][0]}")
    source, manifest = read_source(root, name)
    if target not in manifest["targets"]:
        raise ValueError(f"Plugin {name} does not support {target}")
    options = manifest["targets"][target]
    base = output_root.resolve()
    destination = base / target / name
    if destination.resolve() != destination:
        raise ValueError(f"Output path must not contain symlinks: {destination}")
    if destination.is_relative_to(root / "plugins"):
        raise ValueError("Build output must be outside the canonical sources")
    marker = {"plugin": name, "target": target}
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".package-", dir=destination.parent) as temp:
        staging = Path(temp)
        package = staging / name
        package.mkdir()
        layers = layers_for(source, target, options)
        for layer in layers:
            copy_tree(layer / "files", package)
        for path in MANIFESTS:
            if (package / path).exists():
                raise ValueError(f"Only the builder may write {path}")
        if any((package / skills).exists() for _, skills in TARGETS.values()):
            raise ValueError("Put skills in the source skills directory or a target's skills overlay")
        render_skills(layers, package, target, options)
        write_package_manifest(package, manifest, target, options)
        if name in ("plugin-agent", "meta-builder") and (package / "scripts/mcp_server.py").is_file():
            write_json(package / "scripts/authoring-targets.json", AUTHORING_TARGETS)
        write_json(package / ".plugin-build.json", marker)
        with output_lock(destination.parent):
            backup = staging / "previous"
            if destination.resolve() != destination:
                raise ValueError(f"Output path must not contain symlinks: {destination}")
            if destination.exists():
                manifest_path = destination / ".plugin-build.json"
                if not replace or not manifest_path.is_file() or read_json(manifest_path) != marker:
                    raise ValueError(f"Output already exists: {destination}. Use --replace only for generated packages.")
                destination.rename(backup)
            published = False
            try:
                package.rename(destination)
                published = True
                if target == "codex-local":
                    write_local_marketplace(destination.parent)
            except (OSError, ValueError):
                if published:
                    destination.rename(package)
                if backup.exists() and not destination.exists():
                    backup.rename(destination)
                raise
    return destination


def _validate_cursor_package(path: Path) -> tuple[bool, dict]:
    errors: list[str] = []
    forbidden_names = {".env", "config.env", "credentials.json", "token.json"}
    if path.is_symlink() or not path.is_dir():
        return False, {"errors": ["Cursor package root must be a non-symlink directory"]}
    for root_dir, dirs, files in os.walk(path):
        cur = Path(root_dir)
        for name in dirs + files:
            entry = cur / name
            if entry.is_symlink():
                errors.append(f"Symlink not allowed: {entry.relative_to(path).as_posix()}")
            if name in forbidden_names or name.startswith(".env.") and name != ".env.example" or name.endswith((".key", ".pem")):
                errors.append(f"Forbidden secret-like file: {entry.relative_to(path).as_posix()}")
    manifest_path = path / ".cursor-plugin/plugin.json"
    if not manifest_path.is_file() or manifest_path.is_symlink():
        errors.append("Missing .cursor-plugin/plugin.json")
    else:
        try:
            manifest = read_json(manifest_path)
            for field in ("name", "version", "description"):
                if not isinstance(manifest.get(field), str) or not manifest[field].strip():
                    errors.append(f"Invalid .cursor-plugin/plugin.json field: {field}")
        except (ValueError, OSError) as exc:
            errors.append(f"Invalid .cursor-plugin/plugin.json: {exc}")
    skills_dir = path / ".cursor/skills"
    if skills_dir.is_dir():
        for skill_dir in sorted(skills_dir.iterdir()):
            if not skill_dir.is_dir():
                continue
            skill_md = skill_dir / "SKILL.md"
            if not skill_md.is_file():
                errors.append(f"Missing SKILL.md in .cursor/skills/{skill_dir.name}")
                continue
            try:
                fields, _ = parse_skill(skill_md.read_text(encoding="utf-8"), skill_dir.name)
                validate_skill_fields(fields, "cursor", skill_dir.name, shared=True)
            except (ValueError, OSError) as exc:
                errors.append(str(exc))
    mcp_path = path / ".cursor/mcp.json"
    if mcp_path.exists():
        if mcp_path.is_symlink() or not mcp_path.is_file():
            errors.append(".cursor/mcp.json must be a regular non-symlink file")
        else:
            try:
                mcp_data = read_json(mcp_path)
                servers = mcp_data.get("mcpServers")
                if not isinstance(servers, dict):
                    errors.append(".cursor/mcp.json requires an mcpServers object")
                else:
                    for srv_name, cfg in servers.items():
                        if not isinstance(cfg, dict):
                            errors.append(f"Invalid MCP entry {srv_name}")
                            continue
                        if "url" in cfg:
                            parsed = urlsplit(str(cfg["url"]))
                            if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password:
                                errors.append(f"MCP server {srv_name} requires HTTPS URL without credentials")
                        elif not isinstance(cfg.get("command"), str) or not cfg["command"]:
                            errors.append(f"MCP server {srv_name} requires command or https url")
            except (ValueError, OSError) as exc:
                errors.append(f"Invalid .cursor/mcp.json: {exc}")
    return (not errors), {"ok": not errors, "errors": errors, "target": "cursor"}


def check_plugin(root: Path, name: str, target: str) -> dict:
    native = NATIVE_PLUGINS.get(name)
    if native and target != "antigravity":
        raise ValueError(f"Plugin {name} does not support {target}")
    staging = nullcontext() if native else tempfile.TemporaryDirectory(prefix="plugin-check-")
    with staging as directory:
        path = root / native[0] if native else build_plugin(root, name, target, Path(directory))
        if target == "cursor":
            ok, report = _validate_cursor_package(path)
            return {"ok": ok, "plugin": name, "target": target, "checks": [{"tool": "cursor-validator", "ok": ok, "report": report}]}
        spec = PLATFORM_SPECS[target]
        if "native_validator" not in spec:
            layout = spec["package"]
            checks = []
            for key, schema in ((layout["manifest"], "$schema"), (layout["mcp"], "mcp_schema")):
                if key == layout["manifest"] or (path / key).exists():
                    matches = read_json(path / key).get("$schema") == spec["agent_plugins"][schema]
                    checks.append({"tool": f"{key} schema version", "ok": matches})
            return {"ok": all(check["ok"] for check in checks), "plugin": name, "target": target, "checks": checks}
        cmd = [sys.executable, "-B", str(root / spec["native_validator"]), str(path), "--strict", "--json"]
        if target in ("codex-local", "chatgpt-web"):
            cmd += ["--surface", "all" if target == "chatgpt-web" else target]
        has_agy = target == "antigravity" and shutil.which("agy") is not None
        if has_agy:
            cmd.append("--no-cli")
        checks = [("repo-validator", cmd)]
        if has_agy:
            checks.append(("agy", ["agy", "plugin", "validate", str(path), "--strict", "--json"]))
        results = []
        for label, command in checks:
            child = subprocess.run(command, capture_output=True, text=True, timeout=60, cwd=root)
            try:
                report = json.loads(child.stdout)
            except json.JSONDecodeError:
                report = {"output": child.stdout, "stderr": child.stderr}
            results.append({"tool": label, "ok": child.returncode == 0, "report": report})
    return {"ok": all(item["ok"] for item in results), "plugin": name, "target": target, "checks": results}


def write_local_marketplace(directory: Path) -> Path:
    plugins = []
    for child in sorted(directory.iterdir()):
        if not child.is_dir() or child.is_symlink() or not (child / ".plugin-build.json").is_file():
            continue
        plugin = read_json(child / "plugin.json")
        plugins.append({
            "name": plugin["name"],
            "source": {"source": "local", "path": f"./{child.name}"},
            "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"},
        })
    path = directory / ".agents/plugins/marketplace.json"
    if path.resolve() != path:
        raise ValueError(f"Marketplace output must not contain symlinks: {path}")
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".catalog-", dir=path.parent) as temp:
        pending = Path(temp) / path.name
        write_json(pending, {
            "name": "plugin-agent",
            "interface": {"displayName": "Plugin Agent"},
            "plugins": plugins,
        })
        pending.replace(path)
    return path


def _safe_child_path(root: Path, canon_root: Path, rel: str) -> Path | None:
    parts = [p for p in rel.split("/") if p]
    if not parts or any(p in (".", "..") for p in parts):
        return None
    cur = root
    for idx, part in enumerate(parts):
        cur = cur / part
        if not cur.exists() and not cur.is_symlink():
            return None
        if cur.is_symlink():
            return None
        if idx + 1 < len(parts) and not cur.is_dir():
            return None
    resolved = cur.resolve()
    if not resolved.is_relative_to(canon_root):
        return None
    return cur


def _read_json_obj_safe(path: Path | None) -> dict | None:
    if path is None or path.is_symlink() or not path.is_file():
        return None
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else None
    except (ValueError, OSError):
        return None


def _extract_catalog_plugins(data: dict | None) -> list[str]:
    if not isinstance(data, dict):
        return []
    raw = data.get("plugins")
    if not isinstance(raw, list):
        return []
    out: list[str] = []
    for entry in raw:
        if isinstance(entry, dict) and isinstance(entry.get("name"), str):
            name = entry["name"].strip()
            if name and name not in out:
                out.append(name)
    return out


def _json_value_non_empty_mcp(val: object) -> bool:
    return isinstance(val, (dict, list)) and len(val) > 0


def _file_has_non_empty_mcp_json(path: Path | None) -> bool:
    obj = _read_json_obj_safe(path)
    if obj is None:
        return False
    if any(_json_value_non_empty_mcp(obj.get(k)) for k in ("mcpServers", "mcp", "mcp_servers")):
        return True
    return "command" in obj or "url" in obj


def _json_value_non_empty_hooks(val: object) -> bool:
    if isinstance(val, list):
        return len(val) > 0
    if isinstance(val, dict):
        return any((len(v) > 0 if isinstance(v, (dict, list)) else v is not None) for v in val.values())
    return False


def _file_has_non_empty_hooks_json(path: Path | None) -> bool:
    obj = _read_json_obj_safe(path)
    if obj is None:
        return False
    return _json_value_non_empty_hooks(obj.get("hooks"))


def _codex_toml_has_mcp(path: Path | None) -> bool:
    if path is None or path.is_symlink() or not path.is_file():
        return False
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return False
    servers = data.get("mcp_servers")
    return isinstance(servers, dict) and len(servers) > 0


def _opencode_has_mcp(path: Path | None) -> bool:
    mcp = (_read_json_obj_safe(path) or {}).get("mcp")
    if not isinstance(mcp, dict):
        return False
    # v2 wraps servers alongside timeout settings. Keep detecting v1 entries.
    return _json_value_non_empty_mcp(mcp.get("servers")) or any(
        key not in ("timeout", "servers") for key in mcp
    )


def sniff_plugin(target_path: Path) -> dict:
    if target_path.is_symlink() or not target_path.is_dir():
        raise ValueError(f"Plugin root must be a non-symlink directory: {target_path}")
    canon_root = target_path.resolve()

    ps_json = _safe_child_path(target_path, canon_root, "plugin-source.json")
    claude_json = _safe_child_path(target_path, canon_root, ".claude-plugin/plugin.json")
    claude_mp = _safe_child_path(target_path, canon_root, ".claude-plugin/marketplace.json")
    agy_json = _safe_child_path(target_path, canon_root, ".antigravity-plugin/plugin.json")
    agy_root_json = _safe_child_path(target_path, canon_root, "plugin.json")
    codex_mp = _safe_child_path(target_path, canon_root, ".agents/plugins/marketplace.json")
    oc_root = _safe_child_path(target_path, canon_root, "opencode.json")
    oc_nested = _safe_child_path(target_path, canon_root, ".opencode/opencode.json")
    oc_plugins = _safe_child_path(target_path, canon_root, ".opencode/plugins")
    cursor_json = _safe_child_path(target_path, canon_root, ".cursor-plugin/plugin.json")
    cursor_rules = _safe_child_path(target_path, canon_root, ".cursor/rules")
    cursor_skills = _safe_child_path(target_path, canon_root, ".cursor/skills")
    cursor_mcp = _safe_child_path(target_path, canon_root, ".cursor/mcp.json")

    codex_toml = _safe_child_path(target_path, canon_root, ".codex/config.toml")
    codex_has_mcp = _codex_toml_has_mcp(codex_toml)

    has_mcp = (
        _file_has_non_empty_mcp_json(_safe_child_path(target_path, canon_root, "mcp_config.json"))
        or _file_has_non_empty_mcp_json(_safe_child_path(target_path, canon_root, ".mcp.json"))
        or _file_has_non_empty_mcp_json(_safe_child_path(target_path, canon_root, ".claude/.mcp.json"))
        or _file_has_non_empty_mcp_json(_safe_child_path(target_path, canon_root, ".agents/mcp_config.json"))
        or _file_has_non_empty_mcp_json(cursor_mcp)
        or _opencode_has_mcp(oc_root)
        or _opencode_has_mcp(oc_nested)
        or codex_has_mcp
    )

    def _dir_non_empty(path: Path | None) -> bool:
        if path is None or not path.is_dir() or path.is_symlink():
            return False
        return any(not child.is_symlink() and child.resolve().is_relative_to(canon_root) for child in path.iterdir())

    has_hooks = (
        _dir_non_empty(_safe_child_path(target_path, canon_root, "hooks"))
        or _dir_non_empty(_safe_child_path(target_path, canon_root, ".claude/hooks"))
        or _dir_non_empty(oc_plugins)
        or _file_has_non_empty_hooks_json(_safe_child_path(target_path, canon_root, ".claude/settings.json"))
        or _file_has_non_empty_hooks_json(_safe_child_path(target_path, canon_root, ".claude/settings.local.json"))
    )

    catalog_plugins: list[str] = []
    name: str | None = None
    if ps_json and ps_json.is_file():
        fmt = "plugin-source-json"
        obj = _read_json_obj_safe(ps_json) or {}
        name = obj.get("name").strip() if isinstance(obj.get("name"), str) and obj["name"].strip() else None
        for comp in obj.get("components", []) if isinstance(obj.get("components"), list) else []:
            if isinstance(comp, dict):
                if comp.get("kind") == "mcp-server":
                    has_mcp = True
                elif comp.get("kind") == "hook":
                    has_hooks = True
    elif claude_json and claude_json.is_file():
        fmt = "claude-plugin"
        obj = _read_json_obj_safe(claude_json) or {}
        name = obj.get("name").strip() if isinstance(obj.get("name"), str) and obj["name"].strip() else None
        if _json_value_non_empty_mcp(obj.get("mcpServers")):
            has_mcp = True
        if _json_value_non_empty_hooks(obj.get("hooks")):
            has_hooks = True
        catalog_plugins = _extract_catalog_plugins(_read_json_obj_safe(claude_mp))
    elif claude_mp and claude_mp.is_file():
        fmt = "claude-marketplace"
        obj = _read_json_obj_safe(claude_mp) or {}
        raw_name = obj.get("name") or obj.get("title")
        name = raw_name.strip() if isinstance(raw_name, str) and raw_name.strip() else None
        catalog_plugins = _extract_catalog_plugins(obj)
    elif (agy_json and agy_json.is_file()) or (agy_root_json and agy_root_json.is_file()):
        fmt = "antigravity-plugin"
        obj = _read_json_obj_safe(agy_json) or _read_json_obj_safe(agy_root_json) or {}
        name = obj.get("name").strip() if isinstance(obj.get("name"), str) and obj["name"].strip() else None
    elif codex_mp and codex_mp.is_file():
        fmt = "codex-marketplace"
        obj = _read_json_obj_safe(codex_mp) or {}
        raw_name = obj.get("name") or obj.get("title")
        name = raw_name.strip() if isinstance(raw_name, str) and raw_name.strip() else None
        catalog_plugins = _extract_catalog_plugins(obj)
    elif (oc_root and oc_root.is_file()) or (oc_nested and oc_nested.is_file()) or (oc_plugins and oc_plugins.is_dir()):
        fmt = "opencode-plugin"
        obj = _read_json_obj_safe(oc_root) or _read_json_obj_safe(oc_nested) or {}
        name = obj.get("name").strip() if isinstance(obj.get("name"), str) and obj["name"].strip() else None
    elif (
        (cursor_json and cursor_json.is_file())
        or (cursor_rules and cursor_rules.is_dir())
        or (cursor_skills and cursor_skills.is_dir())
        or (cursor_mcp and cursor_mcp.is_file())
    ):
        fmt = "cursor-plugin"
        obj = _read_json_obj_safe(cursor_json) or {}
        name = obj.get("name").strip() if isinstance(obj.get("name"), str) and obj["name"].strip() else None
    else:
        found_skill = False
        for root_dir, dirs, files in os.walk(target_path):
            cur = Path(root_dir)
            depth = len(cur.relative_to(target_path).parts)
            dirs[:] = [d for d in sorted(dirs) if d not in {".git", "target", "node_modules", "__pycache__"} and not (cur / d).is_symlink()]
            if depth > 4:
                dirs[:] = []
                continue
            if "SKILL.md" in files and not (cur / "SKILL.md").is_symlink() and (cur / "SKILL.md").resolve().is_relative_to(canon_root):
                found_skill = True
                break
        if found_skill:
            fmt = "raw-skills-dir"
            name = target_path.name or None
        else:
            fmt = "unknown"

    return {
        "ok": True,
        "format": fmt,
        "name": name,
        "root": str(target_path),
        "has_mcp": has_mcp,
        "has_hooks": has_hooks,
        "catalog_plugins": catalog_plugins,
    }


def _validate_pkg_spec(spec: str) -> None:
    if spec.startswith("-") or not re.fullmatch(r"[A-Za-z0-9._/@=:+\\-]+", spec) or "\\" in spec:
        raise ValueError(f"Invalid package identifier: {spec!r}")


def _split_pkg_version(spec: str, *, pypi: bool = False) -> tuple[str, str | None]:
    if pypi and "==" in spec:
        pkg, ver = spec.split("==", 1)
        return pkg, (ver or None)
    if spec.startswith("@"):
        rest = spec[1:]
        if "@" in rest:
            idx = rest.find("@") + 1
            return spec[:idx], (spec[idx + 1:] or None)
        return spec, None
    if "@" in spec:
        pkg, ver = spec.rsplit("@", 1)
        return pkg, (ver or None)
    return spec, None


def inspect_upstream(provider: str, target: str, runner: str | None = None) -> dict:
    if provider not in UPSTREAM_PROVIDERS:
        raise ValueError(f"Unsupported provider: {provider!r}")
    spec = target.strip()
    if not spec or any(ord(ch) < 32 for ch in spec):
        raise ValueError("Upstream target must be non-empty without control characters")
    if runner is not None and runner not in UPSTREAM_RUNNERS:
        raise ValueError(f"Invalid runner {runner!r}: expected one of {', '.join(sorted(UPSTREAM_RUNNERS))}")

    warnings: list[str] = []
    if provider == "local":
        sniffed = sniff_plugin(Path(spec))
        ps_obj = _read_json_obj_safe(Path(spec) / "plugin-source.json")
        license_id = ps_obj.get("license") if ps_obj and isinstance(ps_obj.get("license"), str) else None
        risk = 2 if sniffed["has_mcp"] else 1 if sniffed["has_hooks"] else 0
        if sniffed["format"] == "unknown":
            warnings.append("No recognized plugin manifest or SKILL.md layout found.")
        return {
            "ok": True,
            "provider": provider,
            "target": spec,
            "runner": runner,
            "riskTier": risk,
            "version": None,
            "license": license_id,
            "recommendedInvocation": None,
            "recommendedMcp": None,
            "prerequisites": [],
            "detectedFormat": sniffed["format"],
            "catalogPlugins": sniffed["catalog_plugins"],
            "warnings": warnings,
        }
    if provider == "git":
        if not spec.startswith(("https://", "http://", "ssh://", "git@")):
            raise ValueError("Git upstream must use https://, http://, ssh://, or git@ URL")
        return {
            "ok": True,
            "provider": provider,
            "target": spec,
            "runner": runner,
            "riskTier": 0,
            "version": None,
            "license": None,
            "recommendedInvocation": f"git clone --depth 1 {spec}",
            "recommendedMcp": None,
            "prerequisites": ["git available on PATH", "Pin an exact commit SHA and verify upstream license"],
            "detectedFormat": None,
            "catalogPlugins": [],
            "warnings": ["Inspect contents with `sniff` after fetching to confirm Risk Tier and MCP/hook presence."],
        }
    if provider in ("remote-http", "release-asset"):
        parsed = urlsplit(spec)
        if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password:
            raise ValueError(f"{provider} target must be an HTTPS URL without credentials")
        mcp = {"type": "streamable-http", "url": spec} if provider == "remote-http" else None
        prereq = (
            ["Network access to the HTTPS endpoint", "Configure auth headers via environment variables"]
            if provider == "remote-http"
            else ["Verify release archive SHA-256 checksum before execution"]
        )
        return {
            "ok": True,
            "provider": provider,
            "target": spec,
            "runner": None if provider == "remote-http" else runner,
            "riskTier": 2,
            "version": None,
            "license": None,
            "recommendedInvocation": None,
            "recommendedMcp": mcp,
            "prerequisites": prereq,
            "detectedFormat": None,
            "catalogPlugins": [],
            "warnings": warnings,
        }

    _validate_pkg_spec(spec)
    pkg, version = _split_pkg_version(spec, pypi=(provider == "pypi"))
    if provider == "npm":
        chosen = runner or "npx"
        args = ["-y", spec] if chosen == "npx" else [spec]
        if not version:
            warnings.append("Consider pinning an exact package version (e.g. pkg@x.y.z).")
        return {
            "ok": True,
            "provider": provider,
            "target": pkg,
            "runner": chosen,
            "riskTier": 2,
            "version": version,
            "license": None,
            "recommendedInvocation": f"{chosen} {' '.join(args)}",
            "recommendedMcp": {"type": "stdio", "command": chosen, "args": args},
            "prerequisites": [f"{chosen} installed on PATH", "Node.js runtime available"],
            "detectedFormat": None,
            "catalogPlugins": [],
            "warnings": warnings,
        }
    if provider == "pypi":
        chosen = runner or "uvx"
        if not version:
            warnings.append("Consider pinning an exact package version (e.g. pkg==x.y.z).")
        return {
            "ok": True,
            "provider": provider,
            "target": pkg,
            "runner": chosen,
            "riskTier": 2,
            "version": version,
            "license": None,
            "recommendedInvocation": f"{chosen} {spec}",
            "recommendedMcp": {"type": "stdio", "command": chosen, "args": [spec]},
            "prerequisites": [f"{chosen} installed on PATH"],
            "detectedFormat": None,
            "catalogPlugins": [],
            "warnings": warnings,
        }
    if provider == "homebrew":
        chosen = runner or "brew"
        bin_name = pkg.rsplit("/", 1)[-1]
        return {
            "ok": True,
            "provider": provider,
            "target": pkg,
            "runner": chosen,
            "riskTier": 2,
            "version": version,
            "license": None,
            "recommendedInvocation": f"brew install {pkg}",
            "recommendedMcp": {"type": "stdio", "command": bin_name, "args": []},
            "prerequisites": ["Homebrew (`brew`) installed on PATH", f"Installed formula binary `{bin_name}` on PATH"],
            "detectedFormat": None,
            "catalogPlugins": [],
            "warnings": warnings,
        }
    chosen = runner or "cargo"
    inv = f"cargo install --locked {pkg} --version {version}" if version else f"cargo install --locked {pkg}"
    return {
        "ok": True,
        "provider": provider,
        "target": pkg,
        "runner": chosen,
        "riskTier": 2,
        "version": version,
        "license": None,
        "recommendedInvocation": inv,
        "recommendedMcp": {"type": "stdio", "command": pkg, "args": []},
        "prerequisites": ["Rust toolchain (`cargo`) installed on PATH", f"Installed binary `{pkg}` on PATH"],
        "detectedFormat": None,
        "catalogPlugins": [],
        "warnings": warnings,
    }


def _extract_env_var_names(text: str, out: set[str]) -> None:
    ignored = {"PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"}
    for match in re.findall(r"\$\{([A-Z0-9_]+)\}", text):
        if match not in ignored:
            out.add(match)
    for match in re.findall(r"\{env:([A-Z0-9_]+)\}", text):
        if match not in ignored:
            out.add(match)


_GIT_HEX_SHA_RE = re.compile(r"^[0-9a-fA-F]{7,40}$")
_SAFE_NPM_SPEC_RE = re.compile(r"^[A-Za-z0-9._/@=:+~^-]+$")


def _is_git_hex_sha(value: str) -> bool:
    return bool(_GIT_HEX_SHA_RE.fullmatch(value))


def _validate_doctor_git_url(url: str) -> str | None:
    if not url or url.startswith("-") or any(c.isspace() or c == "\x00" for c in url):
        return f"disallowed git upstream URL: {url!r}"
    for prefix in ("https://", "http://", "ssh://"):
        if url.startswith(prefix):
            authority = url[len(prefix):].split("/", 1)[0]
            return None if authority else f"git upstream URL missing host: {url!r}"
    if url.startswith("git@") and len(url) > 4:
        return None
    return "git upstream must use https://, http://, ssh://, or git@ URL"


def _validate_doctor_git_ref(ref: str) -> str | None:
    if not ref or ref.startswith("-") or any(c.isspace() or c == "\x00" for c in ref):
        return f"invalid git ref: {ref!r}"
    return None


def _validate_doctor_npm_spec(spec: str) -> str | None:
    if not spec or spec.startswith("-") or not _SAFE_NPM_SPEC_RE.fullmatch(spec):
        return f"invalid npm package spec: {spec!r}"
    return None


def run_doctor(root: Path, target: str, *, check_updates: bool = False) -> dict:
    _, manifest, name, _ = _resolve_target_descriptor(root, target)

    default_runners = {"git": "git", "npm": "npx", "pypi": "uvx", "homebrew": "brew", "cargo": "cargo"}
    known_launchers = {"npx", "uvx", "brew", "cargo", "pipx", "python3", "node"}
    runners_needed: set[str] = set()
    env_needed: set[str] = set()
    upstreams: list[dict] = []
    seen_up: set[tuple[str, str, str, str]] = set()

    def _add_up(entry: dict) -> None:
        prov = str(entry.get("provider", ""))
        url = str(entry.get("url", ""))
        uid = str(entry.get("id", ""))
        ref = str(entry.get("ref") or "")
        r = entry.get("runner") or default_runners.get(prov)
        if isinstance(r, str) and r:
            runners_needed.add(r)
        key = (uid, prov, url, ref)
        if key not in seen_up:
            seen_up.add(key)
            upstreams.append(entry)

    if isinstance(manifest.get("upstream"), dict):
        _add_up(manifest["upstream"])
    for item in manifest.get("upstreams", []) if isinstance(manifest.get("upstreams"), list) else []:
        if isinstance(item, dict):
            _add_up(item)
    for comp in manifest.get("components", []) if isinstance(manifest.get("components"), list) else []:
        if isinstance(comp, dict) and isinstance(comp.get("upstream"), dict):
            _add_up(comp["upstream"])

    targets = manifest.get("targets", {})
    if isinstance(targets, dict):
        for profile in targets.values():
            servers = profile.get("mcp", {}) if isinstance(profile, dict) else {}
            if not isinstance(servers, dict):
                continue
            for srv in servers.values():
                if not isinstance(srv, dict):
                    continue
                cmd = srv.get("command")
                if isinstance(cmd, str) and cmd in known_launchers:
                    runners_needed.add(cmd)
                for map_key in ("headers", "env"):
                    mapping = srv.get(map_key)
                    if isinstance(mapping, dict):
                        for val in mapping.values():
                            if isinstance(val, str):
                                _extract_env_var_names(val, env_needed)
                variables = srv.get("variables")
                if isinstance(variables, list):
                    for var in variables:
                        if isinstance(var, dict) and isinstance(var.get("name"), str):
                            vname = var["name"].strip()
                            if vname and vname not in {"PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"}:
                                env_needed.add(vname)

    runner_checks = [
        {"runner": r, "available": shutil.which(r) is not None, "resolved_path": shutil.which(r)}
        for r in sorted(runners_needed)
    ]
    env_checks = [
        {"name": var, "present": bool(os.environ.get(var))}
        for var in sorted(env_needed)
    ]

    updates: list[dict] = []
    warnings: list[str] = []
    for idx, up in enumerate(upstreams):
        uid = up.get("id") or f"upstream-{idx + 1}"
        prov = str(up.get("provider", ""))
        url = str(up.get("url", ""))
        pinned = up.get("ref")
        if not check_updates:
            updates.append({
                "id": uid,
                "provider": prov,
                "target": url,
                "pinned_ref": pinned,
                "latest_ref": None,
                "status": "offline-skipped",
                "detail": "Pass --check-updates to query upstream refs.",
            })
            continue
        latest: str | None = None
        err: str | None = None
        try:
            if prov == "git":
                url_err = _validate_doctor_git_url(url)
                if url_err is not None:
                    err = url_err
                else:
                    pinned_str = str(pinned) if pinned else ""
                    if not pinned_str or _is_git_hex_sha(pinned_str):
                        ref_arg = "HEAD"
                    else:
                        ref_err = _validate_doctor_git_ref(pinned_str)
                        if ref_err is not None:
                            err = ref_err
                            ref_arg = ""
                        else:
                            ref_arg = pinned_str
                    if err is None:
                        git_env = {**os.environ, "GIT_TERMINAL_PROMPT": "0"}
                        proc = subprocess.run(
                            ["git", "ls-remote", "--", url, ref_arg],
                            capture_output=True,
                            text=True,
                            timeout=20,
                            stdin=subprocess.DEVNULL,
                            env=git_env,
                            check=False,
                        )
                        if proc.returncode == 0 and proc.stdout.strip():
                            latest = proc.stdout.strip().splitlines()[0].split()[0]
                        else:
                            err = proc.stderr.strip() or f"no remote ref found for {ref_arg}"
            elif prov == "npm":
                npm_err = _validate_doctor_npm_spec(url)
                if npm_err is not None:
                    err = npm_err
                else:
                    proc = subprocess.run(
                        ["npm", "view", "--", url, "version"],
                        capture_output=True,
                        text=True,
                        timeout=20,
                        stdin=subprocess.DEVNULL,
                        check=False,
                    )
                    if proc.returncode == 0 and proc.stdout.strip():
                        latest = proc.stdout.strip()
                    else:
                        err = proc.stderr.strip() or "npm view returned empty output"
            else:
                err = "automatic remote update probing not supported for this provider offline"
        except (OSError, subprocess.TimeoutExpired) as exc:
            err = str(exc)

        if err is not None or latest is None:
            status, detail = "unavailable", err
        elif not pinned:
            status, detail = "unpinned", "No pinned ref/version declared in plugin-source.json."
        elif prov == "git" and not _is_git_hex_sha(str(pinned)) and not (
            str(pinned) == latest
            or (len(str(pinned)) >= 7 and latest.startswith(str(pinned)))
            or (len(latest) >= 7 and str(pinned).startswith(latest))
        ):
            status = "unpinned"
            detail = (
                f"Ref `{pinned}` is symbolic (resolves to `{latest[:12]}`); "
                "pin an exact commit SHA to detect drift."
            )
        elif str(pinned) == latest or (len(str(pinned)) >= 7 and latest.startswith(str(pinned))) or (len(latest) >= 7 and str(pinned).startswith(latest)):
            status, detail = "up-to-date", None
        else:
            status, detail = "outdated", f"Pinned `{pinned}` differs from upstream `{latest}`."
            warnings.append(f"Upstream `{uid}` has newer ref `{latest}`.")
        updates.append({
            "id": uid,
            "provider": prov,
            "target": url,
            "pinned_ref": pinned,
            "latest_ref": latest,
            "status": status,
            "detail": detail,
        })

    ok = (
        all(r["available"] for r in runner_checks)
        and all(e["present"] for e in env_checks)
        and all(u["status"] != "outdated" for u in updates)
    )
    return {
        "ok": ok,
        "plugin": name,
        "runners": runner_checks,
        "env_vars": env_checks,
        "updates": updates,
        "warnings": warnings,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", type=Path, default=Path(__file__).resolve().parents[1])
    commands = parser.add_subparsers(dest="action", required=True)
    listing = commands.add_parser("catalog")
    listing.add_argument("--verify", action="store_true", help="Validate every declared plugin and target")
    batch = commands.add_parser("build-all", help="Build all generated profiles into one output root")
    batch.add_argument("--output-root", type=Path, required=True)
    batch.add_argument("--replace", action="store_true")
    initialize = commands.add_parser("init", help="Create a canonical plugin source")
    initialize.add_argument("plugin")
    initialize.add_argument("--target", required=True, choices=TARGETS, action="append")
    initialize.add_argument("--output-dir", type=Path, help="Parent directory for standalone repos outside plugins/")
    initialize.add_argument("--license", dest="license_id", help="Optional SPDX license identifier or note")
    initialize.add_argument("--upstream-provider", choices=sorted(UPSTREAM_PROVIDERS))
    initialize.add_argument("--upstream-url")
    initialize.add_argument("--upstream-ref")
    initialize.add_argument("--upstream-mode", choices=sorted(UPSTREAM_MODES))
    initialize.add_argument("--upstream-runner", choices=sorted(UPSTREAM_RUNNERS))
    initialize.add_argument("--risk-tier", type=int, choices=(0, 1, 2))
    add_target = commands.add_parser("add-target", help="Add a target platform profile to an existing plugin-source.json")
    add_target.add_argument("plugin", help="Plugin ID under plugins/ or path to plugin dir / plugin-source.json")
    add_target.add_argument("--target", required=True, choices=TARGETS)
    add_target.add_argument("--capability", action="append", dest="capabilities", help="Capability label (repeatable)")
    add_target.add_argument("--variant", help="Optional variant overlay name")
    scaffold = commands.add_parser("scaffold-native", help="Use an existing platform-native template")
    scaffold.add_argument("plugin")
    scaffold.add_argument("--target", required=True, choices=NATIVE_SCAFFOLDERS)
    scaffold.add_argument("--template", required=True)
    scaffold.add_argument("--output-dir", type=Path)
    for creation in (initialize, scaffold):
        creation.add_argument("--app-name", help="App or product family (default: Plugin Agent)")
        creation.add_argument("--display-name", help="Plugin label or full PA - App Name - Plugin Name")
    for action in ("build", "check"):
        command = commands.add_parser(action)
        command.add_argument("plugin")
        command.add_argument("--target", required=True, choices=TARGETS)
        if action == "build":
            command.add_argument("--output-root", type=Path)
            command.add_argument("--replace", action="store_true")
    contract = commands.add_parser("validate-contract", help="Validate extended plugin-source.json handoff contract")
    contract.add_argument("target", nargs="?", help="Plugin ID under plugins/ or path to plugin dir / plugin-source.json")
    contract.add_argument("--all", action="store_true", help="Validate all canonical sources under plugins/")
    sniffer = commands.add_parser("sniff", help="Read-only format sniffer for an external plugin or marketplace directory")
    sniffer.add_argument("path", type=Path)
    inspector = commands.add_parser("inspect-upstream", help="Read-only metadata inspector for open Git/package/MCP sources")
    inspector.add_argument("--provider", required=True, choices=sorted(UPSTREAM_PROVIDERS))
    inspector.add_argument("--runner", choices=sorted(UPSTREAM_RUNNERS))
    inspector.add_argument("target")
    doctor_cmd = commands.add_parser("doctor", help="Check required runners, env var presence, and optional upstream updates")
    doctor_cmd.add_argument("target", help="Plugin ID under plugins/ or path to plugin dir / plugin-source.json")
    doctor_cmd.add_argument("--check-updates", action="store_true")
    args = parser.parse_args()
    root = args.workspace.resolve()
    try:
        if args.action == "catalog":
            result = {"ok": True} | catalog(root)
            if args.verify:
                for plugin in result["plugins"]:
                    for target, profile in plugin["targets"].items():
                        report = check_plugin(root, plugin["name"], target)
                        profile["validation"] = report
                        result["ok"] = result["ok"] and report["ok"]
        elif args.action == "build-all":
            packages = []
            for plugin in catalog(root)["plugins"]:
                if "nativePath" in plugin:
                    continue
                name = plugin["name"]
                for target in plugin["targets"]:
                    path = build_plugin(root, name, target, args.output_root, replace=args.replace)
                    packages.append({"plugin": name, "target": target, "path": str(path)})
            result = {"ok": True, "packages": packages}
        elif args.action == "scaffold-native":
            result = scaffold_native(
                root, args.plugin, args.target, args.template, args.output_dir,
                args.display_name, app_name=args.app_name,
            )
        elif args.action == "init":
            upstream = None
            has_upstream_opt = any((
                args.upstream_provider,
                args.upstream_url,
                args.upstream_ref,
                args.upstream_mode,
                args.upstream_runner,
                args.risk_tier is not None,
            ))
            if has_upstream_opt:
                if not args.upstream_provider or not args.upstream_url:
                    raise ValueError(
                        "Provide both --upstream-provider and --upstream-url when specifying upstream options"
                    )
                upstream = {
                    "provider": args.upstream_provider,
                    "url": args.upstream_url,
                    "riskTier": 0 if args.risk_tier is None else args.risk_tier,
                }
                if args.upstream_ref:
                    upstream["ref"] = args.upstream_ref
                if args.upstream_mode:
                    upstream["mode"] = args.upstream_mode
                if args.upstream_runner:
                    upstream["runner"] = args.upstream_runner
            path = init_plugin(
                root,
                args.plugin,
                args.target,
                args.display_name,
                app_name=args.app_name,
                output_dir=args.output_dir,
                license_id=args.license_id,
                upstream=upstream,
            )
            result = {"ok": True, "plugin": args.plugin, "targets": args.target, "path": str(path)}
        elif args.action == "add-target":
            result = add_target_to_plugin(
                root,
                args.plugin,
                args.target,
                capabilities=args.capabilities,
                variant=args.variant,
            )
        elif args.action == "check":
            result = check_plugin(root, args.plugin, args.target)
        elif args.action == "validate-contract":
            if args.all:
                reports = [
                    validate_contract_target(root, path.parent.name)
                    for path in sorted((root / "plugins").glob("*/plugin-source.json"))
                ]
                result = {"ok": all(r["ok"] for r in reports), "reports": reports}
            elif args.target:
                result = validate_contract_target(root, args.target)
            else:
                raise ValueError("Provide a plugin ID/path or pass --all")
        elif args.action == "sniff":
            result = sniff_plugin(args.path)
        elif args.action == "inspect-upstream":
            result = inspect_upstream(args.provider, args.target, runner=args.runner)
        elif args.action == "doctor":
            result = run_doctor(root, args.target, check_updates=args.check_updates)
        else:
            path = build_plugin(root, args.plugin, args.target, args.output_root or root / "dist/plugins",
                                replace=args.replace)
            result = {"ok": True, "plugin": args.plugin, "target": args.target, "path": str(path)}
            if args.target == "codex-local":
                result["marketplace"] = str(path.parent / ".agents/plugins/marketplace.json")
    except (ValueError, OSError, subprocess.TimeoutExpired) as exc:
        result = {"ok": False, "error": str(exc)}
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
