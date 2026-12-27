"""Contract checks for the embedded platform registry, package layouts, and MCP tools."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
SPEC_DIR = REPO / "spec/platforms"
NATIVE_SCAFFOLDERS = ("antigravity", "codex-local", "opencode", "claude-code")


def read_json(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected an object in {path}")
    return data


def write_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def load_specs() -> dict[str, dict]:
    return {p.stem: read_json(p) for p in sorted(SPEC_DIR.glob("*.json")) if p.stem != "schema"}


class PlatformSpecs(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def pa(self, *args, cwd=None, fails=False):
        proc = subprocess.run(
            ["pa", "--json", *args],
            cwd=cwd or self.root,
            text=True,
            capture_output=True,
            timeout=30,
        )
        if fails:
            self.assertNotEqual(proc.returncode, 0, args)
            return proc.stderr
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        return json.loads(proc.stdout)

    def test_package_layouts_and_versioned_documents(self):
        expected = {
            "antigravity": ("skills", "plugin.json", "mcp_config.json"),
            "claude-code": ("skills", ".claude-plugin/plugin.json", ".mcp.json"),
            "codex-local": ("skills", "plugin.json", "mcp.json"),
            "chatgpt-web": ("skills", "plugin.json", "mcp.json"),
            "cursor": (".cursor/skills", ".cursor-plugin/plugin.json", ".cursor/mcp.json"),
            "opencode": (".opencode/skills", "opencode.json", "opencode.json"),
        }
        specs = load_specs()
        self.assertEqual(set(expected), set(specs))
        listed = {entry["id"] for entry in self.pa("spec", "list")}
        self.assertEqual(set(expected), listed)

        init_args = ["init", "probe", "--display-name", "Probe"]
        for target in expected:
            init_args.extend(["--target", target])
        self.pa(*init_args)

        manifest = self.root / "plugins/probe/plugin-source.json"
        data = read_json(manifest)
        for options in data["targets"].values():
            options["mcp"] = {"sample": {"type": "streamable-http", "url": "https://example.org/mcp"}}
        write_json(manifest, data)

        for name, (skills, plugin, mcp) in expected.items():
            with self.subTest(target=name):
                profile = specs[name]
                package = Path(
                    self.pa("build", "probe", "--target", name, "--output-root", self.root / "out")["path"]
                )
                self.assertTrue((package / skills / "probe/SKILL.md").is_file())
                self.assertFalse((package / "plugin-source.json").exists())
                metadata = read_json(package / plugin)
                config = read_json(package / mcp)
                self.assertEqual(metadata["name"], "probe")
                if name == "opencode":
                    self.assertFalse(config["mcp"]["servers"]["sample"]["disabled"])
                    self.assertIn("permissions", config)
                else:
                    self.assertIn("sample", config["mcpServers"])
                if name in ("chatgpt-web", "codex-local"):
                    self.assertEqual(metadata["$schema"], profile["agent_plugins"]["$schema"])
                    self.assertEqual(config["$schema"], profile["agent_plugins"]["mcp_schema"])

    def test_profile_validation_rejects_mismatched_schema_version(self):
        profile = read_json(SPEC_DIR / "codex-local.json")
        profile.pop("native_validator", None)
        profile.update(id="example", label="Example", target={"variant": "Example", "id": "example", "order": 90})
        profile["package"].update(order=90, label="Example")
        profile["agent_plugins_schema_version"] = "1.1.0"
        candidate = self.root / "example.json"
        write_json(candidate, profile)
        self.pa("spec", "validate", str(candidate), fails=True)
        base = "https://agent-plugins.org/schemas/1.1.0/"
        profile["agent_plugins"] = {
            "$schema": base + "plugin.schema.json",
            "mcp_schema": base + "mcp.schema.json",
            "hooks_schema": base + "hooks.schema.json",
        }
        write_json(candidate, profile)
        self.assertTrue(self.pa("spec", "validate", str(candidate))["ok"])

    def test_packaged_authoring_enums_without_checkout(self):
        request = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}) + "\n"
        env = dict(os.environ, HOME=str(self.root))
        env.pop("PLUGIN_AGENT_WORKSPACE", None)
        package = Path(
            self.pa("build", "plugin-agent", "--target", "antigravity", "--output-root", self.root, cwd=REPO)["path"]
        )
        entry = read_json(package / "mcp_config.json")["mcpServers"]["mcp"]
        self.assertEqual([entry["command"], *entry["args"]], ["pa", "mcp-author"])
        child = subprocess.run(
            [entry["command"], *entry["args"]],
            input=request,
            capture_output=True,
            text=True,
            timeout=10,
            cwd=self.root,
            env=env,
            check=True,
        )
        tools = {t["name"]: t["inputSchema"]["properties"] for t in json.loads(child.stdout)["result"]["tools"]}
        self.assertEqual(set(tools["build"]["target"]["enum"]), set(load_specs()))
        self.assertEqual(tools["scaffold_native"]["target"]["enum"], list(NATIVE_SCAFFOLDERS))
        self.assertEqual(
            tools["audit_platform_builder"]["platform"]["enum"],
            ["all", "antigravity", "codex", "opencode", "claude-code"],
        )
