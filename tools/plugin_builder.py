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
from urllib.parse import unquote, urlsplit

AGENT_SCHEMA = "https://agent-plugins.org/schemas/1.0.0/"
AGY_SCHEMA = "https://antigravity.google/schemas/v1/plugin.json"
TARGETS = {
    "antigravity": ("Antigravity", "skills"),
    "codex-local": ("ChatGPT/Codex", "skills"),
    "chatgpt-web": ("ChatGPT/Codex", "skills"),
    "opencode": ("OpenCode", ".opencode/skills"),
    "claude-code": ("Claude Code", "skills"),
}
FRONTMATTER = re.compile(r"(?m)^([a-z][a-z0-9-]*):[ \t]*")
SLUG = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")
CONTROL_FILES = {"SKILL.md", "append.md", "frontmatter.json"}
MANIFESTS = {"plugin.json", ".antigravity-plugin/plugin.json", ".claude-plugin/plugin.json",
             "mcp.json", ".mcp.json", "mcp_config.json", "opencode.json", ".plugin-build.json"}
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
    return source, manifest


NATIVE_PLUGINS = {
    "zotero-cite": ("antigravity/zotero-cite", ["skills", "mcp-stdio", "citation panel"]),
    "orchestra-platform": ("antigravity/orchestra-platform/plugin", ["skills", "mcp-stdio", "sidecar"]),
}


NATIVE_SCAFFOLDERS = {
    "antigravity": "antigravity/.agents/plugins/agy-builder/scripts/scaffold_plugin.py",
    "codex-local": "codex/.agents/plugins/codex-plugin-builder/scripts/scaffold_plugin.py",
    "opencode": "opencode/.opencode/builder/scripts/scaffold_plugin.py",
    "claude-code": "claude-code/.claude/builders/claude-plugin-builder/scripts/scaffold_plugin.py",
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
    return result | {"ok": child.returncode == 0 and result.get("ok") is True}


def init_plugin(
    root: Path, name: str, targets: list[str], display_name: str | None = None,
    *, app_name: str | None = None,
) -> Path:
    name = identifier(name)
    if not targets or len(set(targets)) != len(targets) or set(targets) - TARGETS.keys():
        raise ValueError("Select one or more distinct supported targets")
    title = plugin_display_name(name, display_name, app_name)
    if name in NATIVE_PLUGINS:
        raise ValueError(f"Plugin name is already used by a native package: {name}")
    parent = root.resolve() / "plugins"
    if parent.is_symlink():
        raise ValueError("Canonical source directory must not be a symlink")
    parent.mkdir(parents=True, exist_ok=True)
    destination = parent / name
    description = f"Starter skill for {name}."
    profiles = {target: {"capabilities": ["skills"]} for target in targets}
    with output_lock(parent):
        if parent.is_symlink() or destination.exists() or destination.is_symlink():
            raise ValueError(f"Plugin source destination is unavailable: {destination}")
        with tempfile.TemporaryDirectory(prefix=".source-", dir=parent) as temp:
            source = Path(temp)
            write_json(source / "plugin-source.json", {
                "name": name, "displayName": title, "version": "0.1.0",
                "description": description, "targets": profiles,
            })
            skill = source / "skills" / name / "SKILL.md"
            skill.parent.mkdir(parents=True)
            skill.write_text(
                f"---\nname: {name}\ndescription: {description}\n---\n\n"
                f"# {title}\n\nDescribe when to use this skill, its steps, and how to verify the result.\n",
                encoding="utf-8",
            )
            source.rename(destination)
    return destination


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
                "installation": {
                    "antigravity": "Install the generated directory with agy plugin install.",
                    "codex-local": "Add the generated directory to a Codex local marketplace.",
                    "chatgpt-web": (
                        "Connect the remote MCP in ChatGPT and follow the package README."
                        if options.get("mcp") else "Use the generated Agent Plugin package on a supported ChatGPT surface."
                    ),
                    "opencode": "Open the generated directory as an OpenCode workspace bundle.",
                    "claude-code": "Load the generated directory with claude --plugin-dir.",
                }[target],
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
    parts = re.split(r"(?m)^---[ \t]*\n", content, maxsplit=2)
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
        for link in re.findall(r"\]\(([^\s()]+)\)", path.read_text(encoding="utf-8")):
            parts = urlsplit(link)
            if parts.scheme or parts.netloc or not parts.path:
                continue
            resolved = (path.parent / unquote(parts.path)).resolve()
            if not resolved.is_relative_to(package) or not resolved.exists():
                raise ValueError(f"Missing skill reference {link} in {path.relative_to(package)}")


def render_mcp(package: Path, target: str, options: dict) -> dict:
    servers = options.get("mcp", {})
    if not isinstance(servers, dict):
        raise ValueError("MCP configuration must be a map")
    result = {}
    for name, server in servers.items():
        if not isinstance(server, dict):
            raise ValueError(f"Invalid MCP server {name}")
        transport = server.get("type")
        if transport == "stdio":
            if target == "chatgpt-web":
                raise ValueError("ChatGPT web cannot package stdio MCP")
            command = server.get("command")
            args = server.get("args", [])
            if not isinstance(command, str) or not command or not isinstance(args, list) or not all(isinstance(arg, str) for arg in args):
                raise ValueError(f"Invalid command or args for {name}")
            env = server.get("env", {})
            if not isinstance(env, dict) or any(not isinstance(value, str) for value in env.values()):
                raise ValueError(f"Invalid MCP environment for {name}")
            cwd = server.get("cwd")
            if cwd is not None and (not isinstance(cwd, str) or target in ("opencode", "claude-code")):
                raise ValueError(f"Unsupported explicit MCP cwd on {target}: {name}")
            paths = [command, *args]
            if cwd:
                paths.append(cwd)
            for token in paths:
                if token.startswith("${PLUGIN_ROOT}/"):
                    path = (package / token.removeprefix("${PLUGIN_ROOT}/")).resolve()
                    if not path.is_relative_to(package) or not path.exists():
                        raise ValueError(f"Missing or external MCP path for {name}: {token}")
            if target == "opencode":
                launch = [part.replace("${PLUGIN_ROOT}", ".") for part in [command, *args]]
                server = {"type": "local", "command": launch, "disabled": False}
                if env:
                    server["environment"] = {key: value.replace("${PLUGIN_ROOT}", ".") for key, value in env.items()}
            elif target == "claude-code":
                launch = [part.replace("${PLUGIN_ROOT}", "${CLAUDE_PLUGIN_ROOT}") for part in [command, *args]]
                server = {"command": launch[0], "args": launch[1:]}
                if env:
                    server["env"] = {
                        key: value.replace("${PLUGIN_ROOT}", "${CLAUDE_PLUGIN_ROOT}") for key, value in env.items()
                    }
            elif target == "antigravity":
                server = {key: value for key, value in server.items() if key != "type"}
        elif transport == "streamable-http":
            url = urlsplit(server.get("url", ""))
            if url.scheme != "https" or not url.hostname or url.username or url.password:
                raise ValueError(f"MCP server {name} needs an HTTPS URL without credentials")
            headers = {"headers": server["headers"]} if "headers" in server else {}
            if target == "opencode":
                server = {"type": "remote", "url": server["url"], "disabled": False} | headers
            elif target == "antigravity":
                extras = {key: server[key] for key in ("variables", "disabled") if key in server}
                server = {"url": server["url"]} | headers | extras
            elif target == "claude-code":
                server = {"type": "http", "url": server["url"]} | headers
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
    if target == "antigravity":
        write_json(package / "plugin.json", display | native | identity | {"$schema": AGY_SCHEMA, "author": author})
        if servers:
            write_json(package / "mcp_config.json", {"mcpServers": servers})
    elif target == "claude-code":
        write_json(package / ".claude-plugin/plugin.json", display | native | identity | {"author": {"name": author}})
        if servers:
            write_json(package / ".mcp.json", {"mcpServers": servers})
    elif target == "opencode":
        config = {
            "$schema": "https://opencode.ai/config.json",
            "permissions": [{"action": "read", "resource": "*.env*", "effect": "deny"}],
        } | native
        if servers:
            config["mcp"] = {"servers": servers}
        write_json(package / "opencode.json", config)
    else:
        openai = dict(native)
        if display:
            openai["interface"] = display | openai.get("interface", {})
        if target == "codex-local":
            openai["requires_local_executor"] = True
        data = identity | {"$schema": AGENT_SCHEMA + "plugin.schema.json", "author": {"name": author}}
        if openai:
            data["extensions"] = {"com.openai": openai}
        write_json(package / "plugin.json", data)
        if servers:
            write_json(package / "mcp.json", {"$schema": AGENT_SCHEMA + "mcp.schema.json", "mcpServers": servers})


@contextmanager
def output_lock(directory: Path) -> Iterator[None]:
    lock = directory / ".plugin-build.lock"
    try:
        lock.mkdir()
    except FileExistsError as exc:
        raise ValueError(f"Another build is publishing to {directory}") from exc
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
        if (package / "skills").exists() or (package / ".opencode/skills").exists():
            raise ValueError("Put skills in the source skills directory or a target's skills overlay")
        render_skills(layers, package, target, options)
        write_package_manifest(package, manifest, target, options)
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


def check_plugin(root: Path, name: str, target: str) -> dict:
    validators = {
        "antigravity": "antigravity/.agents/plugins/agy-builder/scripts/validate_plugin.py",
        "codex-local": "codex/.agents/plugins/codex-plugin-builder/scripts/validate_plugin.py",
        "chatgpt-web": "codex/.agents/plugins/codex-plugin-builder/scripts/validate_plugin.py",
        "opencode": "opencode/.opencode/builder/scripts/validate_plugin.py",
        "claude-code": "claude-code/.claude/builders/claude-plugin-builder/scripts/validate_plugin.py",
    }
    native = NATIVE_PLUGINS.get(name)
    if native and target != "antigravity":
        raise ValueError(f"Plugin {name} does not support {target}")
    staging = nullcontext() if native else tempfile.TemporaryDirectory(prefix="plugin-check-")
    with staging as directory:
        path = root / native[0] if native else build_plugin(root, name, target, Path(directory))
        cmd = [sys.executable, "-B", str(root / validators[target]), str(path), "--strict", "--json"]
        if target in ("codex-local", "chatgpt-web"):
            cmd += ["--surface", "all" if target == "chatgpt-web" else target]
        checks = [("repo-validator", cmd)]
        if target == "antigravity" and shutil.which("agy"):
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


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", type=Path, default=Path(__file__).resolve().parents[1])
    commands = parser.add_subparsers(dest="action", required=True)
    listing = commands.add_parser("catalog")
    listing.add_argument("--verify", action="store_true", help="Validate every declared plugin and target")
    batch = commands.add_parser("build-all", help="Build all generated profiles into one output root")
    batch.add_argument("--output-root", type=Path, required=True)
    initialize = commands.add_parser("init", help="Create a canonical plugin source")
    initialize.add_argument("plugin")
    initialize.add_argument("--target", required=True, choices=TARGETS, action="append")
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
                    path = build_plugin(root, name, target, args.output_root)
                    packages.append({"plugin": name, "target": target, "path": str(path)})
            result = {"ok": True, "packages": packages}
        elif args.action == "scaffold-native":
            result = scaffold_native(
                root, args.plugin, args.target, args.template, args.output_dir,
                args.display_name, app_name=args.app_name,
            )
        elif args.action == "init":
            path = init_plugin(root, args.plugin, args.target, args.display_name, app_name=args.app_name)
            result = {"ok": True, "plugin": args.plugin, "targets": args.target, "path": str(path)}
        elif args.action == "check":
            result = check_plugin(root, args.plugin, args.target)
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
