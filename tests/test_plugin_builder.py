"""Tests for the generated, platform-specific views of a canonical plugin."""

from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from plugin_builder import build_plugin, catalog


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
