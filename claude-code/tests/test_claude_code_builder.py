"""Unit and integration tests for the Claude Code Plugin Builder."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

PLATFORM_DIR = Path(__file__).resolve().parent.parent
BUILDER_DIR = PLATFORM_DIR / ".claude" / "builders" / "claude-plugin-builder"
SCRIPTS_DIR = BUILDER_DIR / "scripts"
sys.path.insert(0, str(SCRIPTS_DIR))

from scaffold_plugin import list_templates, scaffold_plugin  # noqa: E402
from validate_plugin import validate_plugin  # noqa: E402


class ClaudeCodeBuilderTests(unittest.TestCase):
    def test_builder_itself_passes_strict(self) -> None:
        report = validate_plugin(BUILDER_DIR, strict=True, run_cli=False)
        self.assertTrue(report["ok"], f"Claude Code Builder failed validation: {report}")
        self.assertEqual(report["components"]["skills"], 2)
        self.assertEqual(report["components"]["agents"], 1)
        self.assertEqual(report["components"]["hooks"], 1)
        self.assertEqual(report["components"]["mcpServers"], 1)

    def test_example_plugin_passes_strict(self) -> None:
        example = BUILDER_DIR / "examples" / "example-pr-hygiene-plugin"
        report = validate_plugin(example, strict=True, run_cli=False)
        self.assertTrue(report["ok"], f"Example failed validation: {report}")

    def test_default_scaffold_writes_inside_claude_workspace(self) -> None:
        tmp_name = "tmp-claude-inworkspace"
        expected = PLATFORM_DIR / tmp_name
        if expected.exists():
            shutil.rmtree(expected)
        try:
            res = scaffold_plugin("standard-plugin", tmp_name)
            self.assertTrue(res["ok"])
            self.assertEqual(Path(res["targetDir"]), expected.resolve())
            report = validate_plugin(expected, strict=True, run_cli=False)
            self.assertTrue(report["ok"], f"In-workspace plugin failed: {report}")
        finally:
            if expected.exists():
                shutil.rmtree(expected)

    def test_scaffold_all_templates_and_validate_strict(self) -> None:
        templates = {item["name"] for item in list_templates()}
        self.assertEqual(
            templates,
            {"standard-plugin", "hooks-and-subagent-plugin", "mcp-lsp-plugin"},
        )
        for tpl in templates:
            with tempfile.TemporaryDirectory() as tmp:
                out = Path(tmp) / f"sample-{tpl}"
                res = scaffold_plugin(tpl, f"sample-{tpl}", out)
                self.assertTrue(res["ok"])
                report = validate_plugin(out, strict=True, run_cli=False)
                self.assertTrue(report["ok"], f"Template {tpl} failed validation: {report}")

    def test_detects_nested_components_inside_dot_claude_plugin_and_subagent_security_fields(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad-claude"
            (bad / ".claude-plugin" / "skills").mkdir(parents=True)
            (bad / "agents").mkdir(parents=True)
            (bad / ".claude-plugin" / "plugin.json").write_text(
                json.dumps({"name": "bad-claude", "skills": "../escape"}),
                encoding="utf-8",
            )
            (bad / "agents" / "bad-agent.md").write_text(
                "---\nname: bad-agent\ndescription: Bad subagent\npermissionMode: bypassPermissions\n---\nPrompt.\n",
                encoding="utf-8",
            )
            report = validate_plugin(bad, strict=True, run_cli=False)
            self.assertFalse(report["ok"])
            joined = " | ".join(f["message"] for f in report["findings"])
            self.assertIn("Only plugin.json belongs inside .claude-plugin", joined)
            self.assertIn("Path traversal", joined)
            self.assertIn("permissionMode", joined)

    def test_protects_builder_internal_and_sibling_platform_dirs(self) -> None:
        with self.assertRaises(ValueError):
            scaffold_plugin("standard-plugin", "bad-out", BUILDER_DIR / "leak")
        with self.assertRaises(ValueError):
            scaffold_plugin("standard-plugin", "bad-out", PLATFORM_DIR.parent / "opencode" / "leak")

    def test_mcp_server_stdio_roundtrip(self) -> None:
        requests = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_templates", "arguments": {}}},
            {"jsonrpc": "2.0", "id": 4, "method": "resources/list"},
        ]
        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "mcp_server.py")],
            input="\n".join(json.dumps(r) for r in requests) + "\n",
            capture_output=True,
            text=True,
            check=True,
        )
        responses = [json.loads(line) for line in proc.stdout.strip().splitlines()]
        self.assertEqual([r["id"] for r in responses], [1, 2, 3, 4])
        self.assertFalse(responses[2]["result"]["isError"])


if __name__ == "__main__":
    unittest.main()
