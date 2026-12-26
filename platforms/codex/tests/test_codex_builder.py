"""Unit and integration tests for the Codex / ChatGPT Plugin Builder."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import uuid
from pathlib import Path

PLATFORM_DIR = Path(__file__).resolve().parent.parent
BUILDER_DIR = PLATFORM_DIR / ".agents" / "plugins" / "codex-plugin-builder"
SCRIPTS_DIR = BUILDER_DIR / "scripts"
sys.path.insert(0, str(SCRIPTS_DIR))

from scaffold_plugin import list_templates, scaffold_plugin  # noqa: E402
from validate_plugin import validate_plugin  # noqa: E402


class CodexBuilderTests(unittest.TestCase):
    def test_builder_itself_is_valid_codex_local(self) -> None:
        report = validate_plugin(BUILDER_DIR, strict=True, surface="codex-local")
        self.assertTrue(report["ok"], f"Builder failed validation: {report}")
        mp_report = validate_plugin(PLATFORM_DIR, strict=True, surface="codex-local")
        self.assertTrue(mp_report["ok"], f"Marketplace failed validation: {mp_report}")

    def test_example_plugin_is_valid_portable(self) -> None:
        example_dir = BUILDER_DIR / "examples" / "example-api-docs-plugin"
        report = validate_plugin(example_dir, strict=True, surface="all")
        self.assertTrue(report["ok"], f"Example failed validation: {report}")
        self.assertEqual(report["plugins"][0]["mcpServers"], 1)

    def test_default_scaffold_writes_inside_codex_workspace(self) -> None:
        expected = PLATFORM_DIR / f"test-codex-scaffold-{uuid.uuid4().hex}"
        expected.mkdir()
        try:
            res = scaffold_plugin("portable-chatgpt-codex-plugin", expected.name)
            self.assertTrue(res["ok"])
            self.assertEqual(Path(res["targetDir"]), expected.resolve())
            report = validate_plugin(expected, strict=True, surface="all")
            self.assertTrue(report["ok"], f"In-workspace plugin failed: {report}")
            self.assertFalse((expected / "mcp.json").exists())
            with self.assertRaisesRegex(ValueError, "not empty"):
                scaffold_plugin("portable-chatgpt-codex-plugin", expected.name)
        finally:
            shutil.rmtree(expected)

    def test_scaffold_all_templates_and_validate_surfaces(self) -> None:
        templates = {item["name"] for item in list_templates()}
        self.assertEqual(
            templates,
            {"portable-chatgpt-codex-plugin", "local-codex-stdio-plugin", "repo-marketplace-bundle"},
        )
        surface_map = {
            "portable-chatgpt-codex-plugin": "all",
            "local-codex-stdio-plugin": "codex-local",
            "repo-marketplace-bundle": "all",
        }
        for tpl, surface in surface_map.items():
            with tempfile.TemporaryDirectory() as tmp:
                out_dir = Path(tmp) / f"my-{tpl}"
                res = scaffold_plugin(tpl, "my-very-descriptive-plugin-name", out_dir)
                self.assertTrue(res["ok"])
                report = validate_plugin(out_dir, strict=True, surface=surface)
                self.assertTrue(report["ok"], f"Template {tpl} failed validation: {report}")

    def test_stdio_rejected_for_chatgpt_surface_and_long_short_desc_caught(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad-codex"
            bad.mkdir()
            (bad / "plugin.json").write_text(
                json.dumps(
                    {
                        "name": "bad-codex",
                        "version": "1.0.0",
                        "description": "Test",
                        "mcpServers": "./.mcp.json",
                        "extensions": {
                            "com.openai": {
                                "interface": {
                                    "shortDescription": "This short description exceeds thirty characters easily"
                                }
                            }
                        },
                    }
                ),
                encoding="utf-8",
            )
            (bad / ".mcp.json").write_text(
                json.dumps({"mcpServers": {"local": {"type": "stdio", "command": "python3"}}}),
                encoding="utf-8",
            )
            report = validate_plugin(bad, strict=True, surface="chatgpt")
            self.assertFalse(report["ok"])
            joined = " | ".join(f["message"] for f in report["findings"])
            self.assertIn("max 30", joined)
            self.assertIn("stdio", joined.lower())
            self.assertIn("Migrate legacy MCP", joined)

    def test_local_package_rejects_portable_surface(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            scaffold_plugin("local-codex-stdio-plugin", "local-check", tmp)
            report = validate_plugin(tmp, strict=True, surface="all")
            self.assertFalse(report["ok"])
            self.assertTrue(any("local stdio" in finding["message"] for finding in report["findings"]))

    def test_legacy_codex_package_accepts_declared_dot_mcp(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp)
            manifest = target / ".codex-plugin" / "plugin.json"
            manifest.parent.mkdir()
            manifest.write_text(json.dumps({
                "name": "compatibility-demo", "version": "0.1.0", "description": "Codex compatibility package.",
                "mcpServers": "./.mcp.json",
            }), encoding="utf-8")
            (target / ".mcp.json").write_text(json.dumps({
                "mcpServers": {"local": {"command": "python3", "args": ["./server.py"]}},
            }), encoding="utf-8")
            report = validate_plugin(target, strict=True, surface="codex-local")
            self.assertTrue(report["ok"], report)
            self.assertEqual(report["plugins"][0]["mcpServers"], 1)

    def test_native_antigravity_manifest_requires_adaptation(self) -> None:
        source = PLATFORM_DIR.parent / "antigravity/.agents/plugins/agy-builder"
        report = validate_plugin(source, strict=True, surface="all")
        self.assertFalse(report["ok"])
        self.assertTrue(any("Agent Plugins schema" in finding["message"] for finding in report["findings"]))

    def test_protects_builder_internal_and_sibling_platform_dirs(self) -> None:
        with self.assertRaises(ValueError):
            scaffold_plugin("portable-chatgpt-codex-plugin", "x-plugin", BUILDER_DIR / "leak")
        with self.assertRaises(ValueError):
            scaffold_plugin("portable-chatgpt-codex-plugin", "x-plugin", PLATFORM_DIR.parent / "antigravity" / "leak")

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

    def test_mcp_resource_symlink_and_jsonrpc_validation(self) -> None:
        from unittest.mock import patch
        import mcp_server  # noqa: E402

        requests = [
            json.dumps(["batch"]),
            json.dumps({"id": 1, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": True, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": None, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": {"nested": 1}, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": 2, "method": "notifications/initialized"}),
            json.dumps({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_templates", "arguments": ["bad"]}}),
            json.dumps({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {}}}),
            json.dumps({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {"topic": "skills-spec", "extra": 1}}}),
            json.dumps({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "validate_plugin", "arguments": {"target_dir": "/tmp", "surface": "invalid"}}}),
            json.dumps({"jsonrpc": "2.0", "id": 7, "method": "resources/read", "params": {"uri": "codex-builder://specs/../../README"}}),
        ]
        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "mcp_server.py")],
            input="\n".join(requests) + "\n",
            capture_output=True,
            text=True,
            check=True,
        )
        resps = [json.loads(line) for line in proc.stdout.strip().splitlines()]
        self.assertEqual(len(resps), 11)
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
                    mcp_server._read_resource("codex-builder://specs/escape")


if __name__ == "__main__":
    unittest.main()
