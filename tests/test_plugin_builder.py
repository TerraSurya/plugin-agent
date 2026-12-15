"""Tests for the generated, platform-specific views of a canonical plugin."""

from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from plugin_builder import TARGETS, build_plugin, catalog, init_plugin, scaffold_native


REPO = Path(__file__).resolve().parents[1]


class BuilderTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("plugin-source.json", json.dumps({
            "name": "demo", "version": "1.0.0", "description": "Shared demo.",
            "targets": {"antigravity": {"variant": "local"}, "opencode": {"variant": "local"},
                        "claude-code": {"variant": "local"}, "chatgpt-web": {}},
        }))
        self.write("skills/sample/SKILL.md", "---\nname: sample\ndescription: Sample overview.\n---\nShared workflow.\n")

    def write(self, relative, text):
        path = self.root / "plugins/demo" / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def build(self, target):
        return build_plugin(self.root, "demo", target, self.root / "generated")

    def test_build_all_skips_native_and_shares_the_codex_marketplace(self):
        for name in ("first", "second"):
            init_plugin(self.root, name, ["codex-local"], name)
        native = self.root / "antigravity/zotero-cite/plugin.json"
        native.parent.mkdir(parents=True)
        native.write_text(json.dumps({"name": "zotero-cite", "version": "1.0.0", "description": "Native"}))
        generated = self.root / "build all"
        child = subprocess.run(
            [sys.executable, str(REPO / "tools/plugin_builder.py"), "--workspace", str(self.root),
             "build-all", "--output-root", str(generated)], capture_output=True, text=True, check=True,
        )
        self.assertEqual(len(json.loads(child.stdout)["packages"]), 6)
        marketplace = generated / "codex-local/.agents/plugins/marketplace.json"
        self.assertEqual({entry["name"] for entry in json.loads(marketplace.read_text())["plugins"]},
                         {"first", "second"})
        self.assertFalse((generated / "antigravity/zotero-cite").exists())

    def test_artcraft_packages_keep_names_and_mcp_isolated(self):
        for app, title in (
            ("wordcraft", "WordCraft"), ("deckcraft", "DeckCraft"),
            ("pdfcraft", "PDFCraft"), ("gridcraft", "GridCraft"),
        ):
            plugin_id = f"artcraft-{app}"
            with self.subTest(app=app):
                package = build_plugin(REPO, plugin_id, "antigravity", self.root / "artcraft")
                manifest = json.loads((package / "plugin.json").read_text())
                self.assertEqual(manifest["name"], plugin_id)
                self.assertEqual(manifest["displayName"], f"PA - ArtCraft - {title}")
                self.assertEqual([p.name for p in (package / "skills").iterdir()], [plugin_id])
                servers = json.loads((package / "mcp_config.json").read_text())["mcpServers"]
                self.assertEqual(list(servers), ["mcp"])
                self.assertEqual(
                    {variable["name"] for variable in servers["mcp"]["variables"]},
                    {"ARTCRAFT_READ_ROOT", "ARTCRAFT_WRITE_ROOT"},
                )

    def test_display_name_reaches_catalog_and_supported_bundle_interfaces(self):
        init_plugin(self.root, "branded", ["antigravity", "codex-local", "claude-code"], "PA - Sample - Tool")
        output = self.root / "labels"
        antigravity = build_plugin(self.root, "branded", "antigravity", output)
        codex = build_plugin(self.root, "branded", "codex-local", output)
        claude = build_plugin(self.root, "branded", "claude-code", output)
        claude_manifest = json.loads((claude / ".claude-plugin/plugin.json").read_text())
        self.assertEqual(claude_manifest["displayName"], "PA - Sample - Tool")
        self.assertEqual(json.loads((antigravity / "plugin.json").read_text())["displayName"],
                         "PA - Sample - Tool")
        extension = json.loads((codex / "plugin.json").read_text())["extensions"]["com.openai"]
        self.assertEqual(extension["interface"]["displayName"], "PA - Sample - Tool")
        branded = next(entry for entry in catalog(self.root)["plugins"] if entry["name"] == "branded")
        self.assertEqual(branded["displayName"], "PA - Sample - Tool")

    def test_common_content_and_target_changes(self):
        self.write("variants/local/skills/sample/append.md", "Local workflow.")
        self.write("variants/claude-code/skills/sample/frontmatter.json",
                   '{"description":"Claude-specific discovery.","disable-model-invocation":true}')
        for name in ("antigravity", "opencode", "claude-code", "chatgpt-web"):
            output = self.build(name)
            parent = ".opencode/skills" if name == "opencode" else "skills"
            skill = (output / parent / "sample/SKILL.md").read_text()
            self.assertIn("Shared workflow.", skill)
            self.assertEqual("Local workflow." in skill, name != "chatgpt-web")
            self.assertEqual("disable-model-invocation: true" in skill, name == "claude-code")
            self.assertEqual("Claude-specific discovery." in skill, name == "claude-code")
        self.assertEqual(len(catalog(self.root)["plugins"]), 1)

    def test_replacement_keeps_id_and_has_only_one_effective_skill(self):
        self.write("variants/chatgpt-web/skills/sample/SKILL.md",
                   "---\nname: sample\ndescription: Web skill.\n---\nBrowser workflow.\n")
        output = self.build("chatgpt-web")
        files = list(output.rglob("SKILL.md"))
        self.assertEqual(len(files), 1)
        self.assertIn("Browser workflow.", files[0].read_text())
        self.assertNotIn("Shared workflow.", files[0].read_text())

    def test_duplicate_id_or_missing_link_fails_before_publication(self):
        self.write("skills/other/SKILL.md", "---\nname: sample\ndescription: Other.\n---\nBody.\n")
        with self.assertRaisesRegex(ValueError, "must match"):
            self.build("antigravity")
        duplicate = self.root / "plugins/demo/skills/other"
        (duplicate / "SKILL.md").unlink()
        duplicate.rmdir()
        self.write("variants/antigravity/skills/sample/append.md", "Read [this](references/missing.md).")
        with self.assertRaisesRegex(ValueError, "Missing skill reference"):
            self.build("antigravity")
        self.assertFalse((self.root / "generated/antigravity/demo").exists())

    def test_init_builds_for_every_target_and_preserves_existing_source(self):
        source = init_plugin(self.root, "new-skill", list(TARGETS), "New Skill")
        descriptor = source / "plugin-source.json"
        self.assertEqual(json.loads(descriptor.read_text())["displayName"], "PA - Plugin Agent - New Skill")
        for target, (_, skill_dir) in TARGETS.items():
            package = build_plugin(self.root, "new-skill", target, self.root / "generated")
            self.assertTrue((package / skill_dir / "new-skill/SKILL.md").is_file())
        original = descriptor.read_text()
        with self.assertRaisesRegex(ValueError, "unavailable"):
            init_plugin(self.root, "new-skill", ["opencode"])
        self.assertEqual(descriptor.read_text(), original)

    def test_canonical_and_native_creation_use_the_app_label(self):
        source = init_plugin(self.root, "app-tool", ["antigravity"], "Tool", app_name="Sample")
        manifest = json.loads((source / "plugin-source.json").read_text())
        self.assertEqual(manifest["name"], "app-tool")
        self.assertEqual(manifest["displayName"], "PA - Sample - Tool")
        default_source = init_plugin(self.root, "default-tool", ["antigravity"])
        default_manifest = json.loads((default_source / "plugin-source.json").read_text())
        self.assertEqual(default_manifest["displayName"], "PA - Plugin Agent - Default Tool")
        with self.assertRaisesRegex(ValueError, "does not match"):
            init_plugin(self.root, "wrong-app", ["antigravity"], "PA - Other - Tool", app_name="Sample")
        with tempfile.TemporaryDirectory(prefix="plugin-agent-native-name-") as target:
            label = 'Panel "A" <Preview>'
            for profile, template, path in (
                ("antigravity", "ui-sidecar-plugin", "plugin.json"),
                ("claude-code", "mcp-lsp-plugin", ".claude-plugin/plugin.json"),
            ):
                with self.subTest(profile=profile):
                    output = Path(target) / profile
                    result = scaffold_native(REPO, "native-demo", profile, template,
                                             output, label, app_name="Sample")
                    self.assertTrue(result["ok"], result)
                    native = json.loads((output / path).read_text())
                    self.assertEqual(native["name"], "native-demo")
                    self.assertEqual(native["displayName"], f"PA - Sample - {label}")
            view = Path(target) / "antigravity/sidecars/main_panel/index.html"
            self.assertIn("&lt;Preview&gt;", view.read_text())
            server = Path(target) / "claude-code/scripts/server.py"
            compile(server.read_text(), str(server), "exec")

    def test_init_rejects_invalid_and_native_names_without_partial_output(self):
        for name, targets in (
            ("../escape", ["opencode"]), ("bad-target", ["unknown"]),
            ("dupe", ["opencode", "opencode"]), ("empty", []),
            ("zotero-cite", ["antigravity"]),
        ):
            with self.subTest(name=name), self.assertRaises(ValueError):
                init_plugin(self.root, name, targets)
        self.assertEqual({path.name for path in (self.root / "plugins").iterdir()}, {"demo"})

    def test_mcp_init_uses_the_same_workspace_and_rejects_invalid_profiles(self):
        tools = self.root / "tools"
        tools.mkdir()
        shutil.copy2(REPO / "tools/plugin_builder.py", tools)
        calls = [
            {"plugin": "mcp-skill", "targets": ["opencode", "claude-code"], "app_name": "Demo",
             "display_name": "MCP Skill"},
            {"plugin": "bad-target", "targets": [{"target": "opencode"}]},
            {"plugin": "mcp-skill", "targets": ["antigravity"]},
        ]
        requests = [
            {"jsonrpc": "2.0", "id": index, "method": "tools/call",
             "params": {"name": "init", "arguments": arguments}}
            for index, arguments in enumerate(calls, 1)
        ]
        child = subprocess.run(
            [sys.executable, str(REPO / "plugins/meta-builder/files/scripts/mcp_server.py"),
             "--workspace", str(self.root)],
            input="".join(json.dumps(request) + "\n" for request in requests),
            text=True, capture_output=True, check=True, timeout=10,
        )
        replies = [json.loads(response) for response in child.stdout.splitlines()]
        self.assertFalse(replies[0]["result"]["isError"])
        self.assertTrue(replies[1]["result"]["isError"])
        self.assertTrue(replies[2]["result"]["isError"])
        source = self.root / "plugins/mcp-skill/plugin-source.json"
        manifest = json.loads(source.read_text())
        self.assertEqual(set(manifest["targets"]), {"opencode", "claude-code"})
        self.assertEqual(manifest["displayName"], "PA - Demo - MCP Skill")
        self.assertFalse((self.root / "plugins/bad-target").exists())

    def test_mcp_uses_host_paths_and_web_disallows_stdio(self):
        config = self.root / "plugins/demo/plugin-source.json"
        descriptor = json.loads(config.read_text())
        for options in descriptor["targets"].values():
            options["mcp"] = {"demo": {"type": "stdio", "command": "python3",
                                        "args": ["${PLUGIN_ROOT}/scripts/server.py"]}}
        config.write_text(json.dumps(descriptor))
        self.write("files/scripts/server.py", "print('fixture')\n")
        claude = json.loads((self.build("claude-code") / ".mcp.json").read_text())
        self.assertEqual(claude["mcpServers"]["demo"]["args"], ["${CLAUDE_PLUGIN_ROOT}/scripts/server.py"])
        open_code = json.loads((self.build("opencode") / "opencode.json").read_text())
        self.assertEqual(open_code["mcp"]["servers"]["demo"]["command"], ["python3", "./scripts/server.py"])
        with self.assertRaisesRegex(ValueError, "web.*stdio"):
            self.build("chatgpt-web")


if __name__ == "__main__":
    unittest.main()
