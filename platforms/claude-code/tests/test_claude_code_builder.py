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
    def test_local_marketplace_matches_builder(self) -> None:
        market = json.loads((PLATFORM_DIR / ".claude-plugin/marketplace.json").read_text())
        settings = json.loads((PLATFORM_DIR / ".claude/settings.json").read_text())
        manifest = json.loads((BUILDER_DIR / ".claude-plugin/plugin.json").read_text())
        entry = market["plugins"][0]
        self.assertEqual((PLATFORM_DIR / entry["source"]).resolve(), BUILDER_DIR)
        self.assertEqual(entry["name"], manifest["name"])
        self.assertEqual(manifest["name"], "pa-plugin-builder")
        self.assertEqual(market["name"], "claude-code-local-builder")
        self.assertNotIn("claude-plugin-builder@claude-code-local-builder", settings["enabledPlugins"])
        for root in (BUILDER_DIR, PLATFORM_DIR):
            servers = json.loads((root / ".mcp.json").read_text())["mcpServers"]
            self.assertIn("claude_plugin_builder", servers)
        self.assertTrue(settings["enabledPlugins"][f"{entry['name']}@{market['name']}"])
        self.assertEqual(manifest["agents"], "./agents/plugin-reviewer.md")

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
                manifest = json.loads((out / ".claude-plugin/plugin.json").read_text())
                if tpl == "hooks-and-subagent-plugin":
                    self.assertEqual(manifest["agents"], f"./agents/sample-{tpl}-worker.md")
                if tpl == "mcp-lsp-plugin":
                    self.assertEqual(manifest["userConfig"]["API_ENDPOINT"]["type"], "string")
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

    def test_mcp_resource_traversal_jsonrpc_validation_and_cli_timeout(self) -> None:
        from unittest.mock import patch
        import mcp_server  # noqa: E402
        import validate_plugin as vp  # noqa: E402

        requests = [
            json.dumps(["batch"]),
            json.dumps({"id": 1, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": False, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": None, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": [], "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": 2, "method": "notifications/initialized"}),
            json.dumps({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_templates", "arguments": 123}}),
            json.dumps({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {}}}),
            json.dumps({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {"topic": "hooks-spec", "extra": True}}}),
            json.dumps({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {"topic": "nope"}}}),
            json.dumps({"jsonrpc": "2.0", "id": 7, "method": "resources/read", "params": {"uri": "claude-builder://specs/../../README"}}),
            json.dumps({"jsonrpc": "2.0", "id": 8, "method": "resources/read", "params": {"uri": "claude-builder://schemas/../../../plugin.json"}}),
        ]
        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "mcp_server.py")],
            input="\n".join(requests) + "\n",
            capture_output=True,
            text=True,
            check=True,
        )
        resps = [json.loads(line) for line in proc.stdout.strip().splitlines()]
        self.assertEqual(len(resps), 12)
        for resp in resps[:6]:
            self.assertEqual(resp["error"]["code"], -32600, resp)
        for resp in resps[6:]:
            self.assertEqual(resp["error"]["code"], -32602, resp)

        # Symlinked resource inside references/ is rejected.
        with tempfile.TemporaryDirectory() as tmp:
            refs = Path(tmp) / "refs"
            refs.mkdir()
            secret = Path(tmp) / "secret.md"
            secret.write_text("top-secret", encoding="utf-8")
            (refs / "escape.md").symlink_to(secret)
            with patch.object(mcp_server, "REFERENCES_DIR", refs):
                with self.assertRaises(ValueError):
                    mcp_server._read_resource("claude-builder://specs/escape")

        # CLI timeout is caught cleanly and sets exitCode=124.
        with (
            patch.object(vp.shutil, "which", return_value="/usr/bin/claude"),
            patch.object(vp.subprocess, "run", side_effect=subprocess.TimeoutExpired("claude", 60)) as mock_run,
        ):
            cli_res = vp._run_claude_cli_validate(BUILDER_DIR)
            self.assertIsNotNone(cli_res)
            self.assertEqual(cli_res["exitCode"], 124)
            self.assertIn("timed out", cli_res["stderr"])
            self.assertEqual(mock_run.call_args.kwargs.get("timeout"), vp.CLI_VALIDATE_TIMEOUT_SECONDS)

    def test_scaffolder_rejects_template_traversal_and_symlinks(self) -> None:
        import mcp_server

        tools = {t["name"]: t for t in mcp_server.TOOLS}
        self.assertTrue(tools["scaffold_plugin"]["annotations"]["destructiveHint"])
        with tempfile.TemporaryDirectory() as tmp:
            outside = Path(tmp) / "outside"
            outside.mkdir()
            link = Path(tmp) / "link"
            link.symlink_to(outside)
            with self.assertRaises(ValueError):
                scaffold_plugin("../scripts", "bad-template", Path(tmp) / "dest")
            with self.assertRaises(ValueError):
                scaffold_plugin("standard-plugin", "bad-link", link)
            dest = Path(tmp) / "nested"
            dest.mkdir()
            (dest / "README.md").symlink_to(outside / "pwn.md")
            with self.assertRaises(ValueError):
                scaffold_plugin("standard-plugin", "bad-file-link", dest, force=True)
            self.assertFalse((outside / "pwn.md").exists())


if __name__ == "__main__":
    unittest.main()
