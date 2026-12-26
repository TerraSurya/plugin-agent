"""Transition contract for the registry, native packages and installed MCP tools."""

import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO / "tools"))

import plugin_builder as builder


class PlatformSpecs(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_package_layouts_and_versioned_documents(self):
        # Snapshot old package paths independently of the project sync paths.
        expected = {
            "antigravity": ("skills", "plugin.json", "mcp_config.json"),
            "claude-code": ("skills", ".claude-plugin/plugin.json", ".mcp.json"),
            "codex-local": ("skills", "plugin.json", "mcp.json"),
            "chatgpt-web": ("skills", "plugin.json", "mcp.json"),
            "cursor": (".cursor/skills", ".cursor-plugin/plugin.json", ".cursor/mcp.json"),
            "opencode": (".opencode/skills", "opencode.json", "opencode.json"),
        }
        self.assertEqual(set(expected), set(builder.TARGETS))
        source = builder.init_plugin(self.root, "probe", list(expected), "Probe")
        manifest = source / "plugin-source.json"
        data = builder.read_json(manifest)
        for options in data["targets"].values():
            options["mcp"] = {"sample": {"type": "streamable-http", "url": "https://example.org/mcp"}}
        builder.write_json(manifest, data)
        for name, (skills, plugin, mcp) in expected.items():
            with self.subTest(target=name):
                profile = builder.PLATFORM_SPECS[name]
                self.assertEqual(builder.TARGETS[name], (profile["package"]["label"], skills))
                package = builder.build_plugin(self.root, "probe", name, self.root / "out")
                self.assertTrue((package / skills / "probe/SKILL.md").is_file())
                self.assertFalse((package / "plugin-source.json").exists())
                metadata = builder.read_json(package / plugin)
                config = builder.read_json(package / mcp)
                self.assertEqual(metadata["name"], "probe")
                if name == "opencode":
                    self.assertFalse(config["mcp"]["servers"]["sample"]["disabled"])
                    self.assertIn("permissions", config)
                else:
                    self.assertIn("sample", config["mcpServers"])
                if name in ("chatgpt-web", "codex-local"):
                    self.assertEqual(metadata["$schema"], profile["agent_plugins"]["$schema"])
                    self.assertEqual(config["$schema"], profile["agent_plugins"]["mcp_schema"])

    def test_new_standard_profile_and_hooks_version(self):
        # A copied builder discovers an additional standard profile without edits.
        tools = self.root / "tools"
        tools.mkdir()
        shutil.copy2(REPO / "tools/plugin_builder.py", tools)
        directory = self.root / "spec/platforms"
        shutil.copytree(REPO / "spec/platforms", directory)
        profile = builder.read_json(directory / "codex-local.json")
        profile.pop("native_validator")
        profile.update(id="example", label="Example", target={"variant": "Example", "id": "example", "order": 90})
        profile["package"].update(order=90, label="Example")
        profile["agent_plugins_schema_version"] = "1.1.0"
        builder.write_json(directory / "example.json", profile)
        with self.assertRaisesRegex(ValueError, "schema version"):
            builder.load_platform_specs(directory)
        base = "https://agent-plugins.org/schemas/1.1.0/"
        profile["agent_plugins"] = {
            "$schema": base + "plugin.schema.json", "mcp_schema": base + "mcp.schema.json",
            "hooks_schema": base + "hooks.schema.json",
        }
        builder.write_json(directory / "example.json", profile)

        def run(*args):
            return subprocess.run([sys.executable, str(tools / "plugin_builder.py"), *args],
                                  capture_output=True, text=True, cwd=self.root, timeout=10)

        # Exercise a new profile before rebuilding the Rust registry.
        fixture = runpy.run_path(str(tools / "plugin_builder.py"))
        fixture["init_plugin"](self.root, "sample", ["example"])
        hooks = self.root / "plugins/sample/files/hooks.json"
        builder.write_json(hooks, {"$schema": "https://agent-plugins.org/schemas/1.0.0/hooks.schema.json"})
        self.assertNotEqual(run("check", "sample", "--target", "example").returncode, 0)
        builder.write_json(hooks, {"$schema": base + "hooks.schema.json", "hooks": {}})
        result = run("check", "sample", "--target", "example")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_packaged_authoring_enums_without_checkout(self):
        request = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}) + "\n"
        env = dict(os.environ, HOME=str(self.root))
        env.pop("PLUGIN_AGENT_WORKSPACE", None)
        package = builder.build_plugin(REPO, "plugin-agent", "antigravity", self.root)
        entry = builder.read_json(package / "mcp_config.json")["mcpServers"]["mcp"]
        self.assertEqual([entry["command"], *entry["args"]], ["pa", "mcp-author"])
        child = subprocess.run(
            [entry["command"], *entry["args"]],
            input=request, capture_output=True, text=True, timeout=10, cwd=self.root, env=env, check=True,
        )
        tools = {t["name"]: t["inputSchema"]["properties"] for t in json.loads(child.stdout)["result"]["tools"]}
        self.assertEqual(tools["build"]["target"]["enum"], list(builder.TARGETS))
        self.assertEqual(tools["scaffold_native"]["target"]["enum"], list(builder.NATIVE_SCAFFOLDERS))
        self.assertEqual(tools["audit_platform_builder"]["platform"]["enum"],
                         ["all", "antigravity", "codex", "opencode", "claude-code"])
