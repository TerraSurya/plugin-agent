"""Unit and integration tests for the Google Antigravity Plugin Builder."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

PLATFORM_DIR = Path(__file__).resolve().parent.parent
BUILDER_DIR = PLATFORM_DIR / ".agents" / "plugins" / "agy-builder"
SCRIPTS_DIR = BUILDER_DIR / "scripts"
sys.path.insert(0, str(SCRIPTS_DIR))

from scaffold_plugin import list_templates, scaffold_plugin  # noqa: E402
from validate_plugin import validate_plugin  # noqa: E402


class AntigravityBuilderTests(unittest.TestCase):
    def test_builder_itself_is_valid_strict(self) -> None:
        report = validate_plugin(BUILDER_DIR, strict=True, run_cli=True)
        self.assertTrue(report["ok"], f"Builder validation failed: {report}")
        self.assertEqual(report["findings"], [])

    def test_example_plugin_is_valid_strict(self) -> None:
        example_dir = BUILDER_DIR / "examples" / "example-release-notes-plugin"
        report = validate_plugin(example_dir, strict=True, run_cli=True)
        self.assertTrue(report["ok"], f"Example validation failed: {report}")
        self.assertEqual(report["findings"], [])

    def test_default_scaffold_writes_inside_antigravity_workspace(self) -> None:
        temp_plugin_name = "tmp-inworkspace-check"
        expected_dir = PLATFORM_DIR / temp_plugin_name
        if expected_dir.exists():
            shutil.rmtree(expected_dir)
        try:
            res = scaffold_plugin("minimal-skill", temp_plugin_name)
            self.assertTrue(res["ok"])
            self.assertEqual(Path(res["targetDir"]), expected_dir.resolve())
            report = validate_plugin(expected_dir, strict=True, run_cli=True)
            self.assertTrue(report["ok"], f"In-workspace plugin failed validation: {report}")
        finally:
            if expected_dir.exists():
                shutil.rmtree(expected_dir)

    def test_scaffold_all_templates_and_validate(self) -> None:
        templates = [item["name"] for item in list_templates()]
        self.assertEqual(
            set(templates),
            {"minimal-skill", "full-bundle", "mcp-app-plugin", "ui-sidecar-plugin"},
        )
        for tpl in templates:
            with tempfile.TemporaryDirectory() as tmp:
                out_dir = Path(tmp) / f"sample-{tpl}"
                res = scaffold_plugin(tpl, f"sample-{tpl}", out_dir)
                self.assertTrue(res["ok"])
                report = validate_plugin(out_dir, strict=True, run_cli=True)
                self.assertTrue(report["ok"], f"Template {tpl} failed strict validation: {report}")

    def test_protects_builder_internal_and_sibling_platform_dirs(self) -> None:
        with self.assertRaises(ValueError):
            scaffold_plugin("minimal-skill", "bad-target", BUILDER_DIR / "overwrite-self")
        with self.assertRaises(ValueError):
            scaffold_plugin("minimal-skill", "bad-sibling", PLATFORM_DIR.parent / "codex" / "wrong-platform")

    def test_negative_validation_catches_errors(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad_dir = Path(tmp) / "bad-plugin"
            (bad_dir / "hooks").mkdir(parents=True)
            (bad_dir / "plugin.json").write_text(
                json.dumps(
                    {
                        "name": "bad-plugin",
                        "displayName": "Antigravity Bad",
                        "unknownTopKey": 123,
                    }
                ),
                encoding="utf-8",
            )
            (bad_dir / "hooks" / "hooks.json").write_text("{}", encoding="utf-8")
            report = validate_plugin(bad_dir, strict=True, run_cli=False)
            self.assertFalse(report["ok"])
            messages = " | ".join(f["message"] for f in report["findings"])
            self.assertIn("hooks.json", messages)
            self.assertIn("unknownTopKey", messages)
            self.assertIn("antigravity", messages.lower())

    def test_mcp_server_stdio_roundtrip(self) -> None:
        requests = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_templates", "arguments": {}}},
            {"jsonrpc": "2.0", "id": 4, "method": "resources/list"},
            {"jsonrpc": "2.0", "id": 5, "method": "resources/read", "params": {"uri": "antigravity-builder://specs/plugin-spec"}},
        ]
        stdin_payload = "\n".join(json.dumps(r) for r in requests) + "\n"
        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "mcp_server.py")],
            input=stdin_payload,
            capture_output=True,
            text=True,
            check=True,
        )
        responses = [json.loads(line) for line in proc.stdout.strip().splitlines()]
        self.assertEqual([r["id"] for r in responses], [1, 2, 3, 4, 5])
        self.assertEqual(len(responses[1]["result"]["tools"]), 4)
        self.assertFalse(responses[2]["result"]["isError"])
        self.assertTrue(any(r["uri"].endswith("plugin-spec") for r in responses[3]["result"]["resources"]))
        self.assertIn("plugin.json", responses[4]["result"]["contents"][0]["text"])

    def test_openplc_factoryio_plugin_strict(self) -> None:
        root = PLATFORM_DIR.parents[1]
        result = subprocess.run(
            [sys.executable, "-B", str(root / "tools/plugin_builder.py"), "check",
             "openplc-factoryio", "--target", "antigravity"],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_openplc_factoryio_native_mcp_roundtrip(self) -> None:
        canonical = PLATFORM_DIR.parents[1] / "plugins/openplc-factoryio"
        source = Path(os.environ.get("OPENPLC_FACTORYIO_SOURCE", str(canonical)))
        packaged = source / "mcp-server/dist/index.js"
        from_source = source / "files/mcp-server/dist/index.js"
        if not packaged.is_file() and not from_source.is_file():
            self.skipTest("Build the canonical Factory I/O server with npm run build")
        launcher = canonical / "files/scripts/run-mcp.sh"

        requests = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "test", "version": "1.0"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "resources/list"},
        ]
        stdin_payload = "\n".join(json.dumps(r) for r in requests) + "\n"
        proc = subprocess.run(
            ["/bin/sh", str(launcher)],
            env=os.environ | {"OPENPLC_FACTORYIO_SOURCE": str(source)},
            input=stdin_payload,
            capture_output=True,
            text=True,
            check=True,
        )
        responses = [json.loads(line) for line in proc.stdout.strip().splitlines()]
        self.assertEqual([r["id"] for r in responses], [1, 2, 3])
        tool_names = {t["name"] for t in responses[1]["result"]["tools"]}
        self.assertEqual(len(tool_names), 11)
        self.assertIn("openplc_ladder", tool_names)
        self.assertIn("factoryio_scene", tool_names)
        resource_uris = {r["uri"] for r in responses[2]["result"]["resources"]}
        self.assertEqual(
            resource_uris,
            {"openplc://exit-codes", "openplc://addressing-rules", "factoryio://prefab-summary"},
        )

    def test_mcp_resource_traversal_jsonrpc_validation_and_cli_timeout(self) -> None:
        from unittest.mock import patch
        import mcp_server  # noqa: E402
        import validate_plugin as vp  # noqa: E402

        requests = [
            json.dumps(["batch"]),
            json.dumps({"id": 1, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": True, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": None, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": {}, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": 2, "method": "notifications/initialized"}),
            json.dumps({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_templates", "arguments": "bad"}}),
            json.dumps({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {}}}),
            json.dumps({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {"topic": "plugin-spec", "extra": 1}}}),
            json.dumps({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "get_spec_reference", "arguments": {"topic": "unknown-topic"}}}),
            json.dumps({"jsonrpc": "2.0", "id": 7, "method": "resources/read", "params": {"uri": "antigravity-builder://specs/../../README"}}),
            json.dumps({"jsonrpc": "2.0", "id": 8, "method": "resources/read", "params": {"uri": "antigravity-builder://schemas/../../../plugin.json"}}),
            json.dumps({"jsonrpc": "2.0", "id": 9, "method": "ping", "params": "bad"}),
        ]
        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "mcp_server.py")],
            input="\n".join(requests) + "\n",
            capture_output=True,
            text=True,
            check=True,
        )
        resps = [json.loads(line) for line in proc.stdout.strip().splitlines()]
        self.assertEqual(len(resps), 13)
        for resp in resps[:6]:
            self.assertEqual(resp["error"]["code"], -32600, resp)
        for resp in resps[6:12]:
            self.assertEqual(resp["error"]["code"], -32602, resp)
        self.assertEqual(resps[12]["error"]["code"], -32600, resps[12])

        # Symlinked resource inside references/ is rejected.
        with tempfile.TemporaryDirectory() as tmp:
            refs = Path(tmp) / "refs"
            refs.mkdir()
            secret = Path(tmp) / "secret.md"
            secret.write_text("top-secret", encoding="utf-8")
            (refs / "escape.md").symlink_to(secret)
            with patch.object(mcp_server, "REFERENCES_DIR", refs):
                with self.assertRaises(ValueError):
                    mcp_server._read_resource("antigravity-builder://specs/escape")

        # CLI timeout is caught cleanly and sets ok=False with exitCode=124.
        with (
            patch.object(vp.shutil, "which", return_value="/usr/bin/agy"),
            patch.object(vp.subprocess, "run", side_effect=subprocess.TimeoutExpired("agy", 60)) as mock_run,
        ):
            cli_res = vp.run_agy_cli_validate(BUILDER_DIR, strict=True)
            self.assertIsNotNone(cli_res)
            self.assertEqual(cli_res["exitCode"], 124)
            self.assertIn("timed out", cli_res["stderr"])
            self.assertEqual(mock_run.call_args.kwargs.get("timeout"), vp.CLI_VALIDATE_TIMEOUT_SECONDS)


if __name__ == "__main__":
    unittest.main()
