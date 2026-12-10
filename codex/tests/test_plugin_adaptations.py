"""Verify the Colab and Factory I/O packages and the local launcher."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

CODEX = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(CODEX / ".agents/plugins/codex-plugin-builder/scripts"))

from validate_plugin import validate_plugin


class PluginAdaptationTests(unittest.TestCase):
    def test_packages_and_marketplace(self):
        catalog = json.loads((CODEX / ".agents/plugins/marketplace.json").read_text())
        entries = {entry["name"]: entry["source"]["path"] for entry in catalog["plugins"]}
        for name, surface in {
            "colab-cli": "codex-local",
            "openplc-factoryio": "codex-local",
            "colab-web": "all",
        }.items():
            with self.subTest(plugin=name):
                self.assertEqual(entries.get(name), f"./{name}")
                package = CODEX / name
                report = validate_plugin(package, strict=True, surface=surface)
                self.assertTrue(report["ok"], report)
                self.assertGreater(report["plugins"][0]["skills"], 0)
                if surface == "codex-local":
                    self.assertFalse(validate_plugin(package, strict=True, surface="all")["ok"])

    def test_web_config_uses_google_mcp_and_documents_oauth(self):
        config = CODEX / "colab-web/mcp.json"
        self.assertTrue(config.is_file())
        server = json.loads(config.read_text())["mcpServers"]["colab"]
        self.assertEqual(server["url"], "https://colaboratory.googleapis.com/mcp")
        self.assertEqual(server["type"], "streamable-http")
        self.assertEqual(set(server), {"url", "type"})
        setup = (CODEX / "colab-web/README.md").read_text()
        self.assertIn("https://www.googleapis.com/auth/colaboratory", setup)
        self.assertIn("list_runtimes", setup)

    def test_factory_launcher_uses_trusted_source_or_explicit_override(self):
        launcher = CODEX / "openplc-factoryio/scripts/run-mcp.sh"
        self.assertTrue(launcher.is_file())
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / "antigravity/openplc-factoryio"
            original = source / "scripts/run-mcp.sh"
            original.parent.mkdir(parents=True)
            original.write_text('printf "%s\\n" "loaded original server"')
            compiled = source / "mcp-server/dist/index.js"
            compiled.parent.mkdir(parents=True)
            compiled.touch()
            from_source = root / "codex/openplc-factoryio/scripts/run-mcp.sh"
            from_source.parent.mkdir(parents=True)
            shutil.copyfile(launcher, from_source)
            env = os.environ | {"XDG_CONFIG_HOME": str(root / "config")}
            env.pop("OPENPLC_FACTORYIO_SOURCE", None)
            env.pop("PLUGIN_DATA", None)
            for script, extra in [(from_source, {}), (launcher, {"OPENPLC_FACTORYIO_SOURCE": str(source)})]:
                with self.subTest(script=script):
                    proc = subprocess.run(
                        ["sh", str(script)], cwd=tempfile.gettempdir(), env=env | extra,
                        capture_output=True, text=True, check=True,
                    )
                    self.assertEqual(proc.stdout.strip(), "loaded original server")
            cached = root / "cache/openplc-factoryio/0.1.0/scripts/run-mcp.sh"
            cached.parent.mkdir(parents=True)
            shutil.copyfile(launcher, cached)
            proc = subprocess.run(["sh", str(cached)], cwd=root, env=env, capture_output=True, text=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("OPENPLC_FACTORYIO_SOURCE", proc.stderr)
            compiled.unlink()
            proc = subprocess.run(
                ["sh", str(from_source)], cwd=root, env=env, capture_output=True, text=True,
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("npm run build", proc.stderr)

    def test_factory_capture_refuses_ambiguous_windows(self):
        capture = CODEX / "openplc-factoryio/scripts/capture-simulator-window.sh"
        self.assertTrue(capture.is_file())
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            search = path / "xdotool"
            search.write_text("#!/bin/sh\nprintf '42\\n43\\n'\n")
            search.chmod(0o755)
            capture_stub = path / "import"
            capture_stub.write_text("#!/bin/sh\nprintf 'capture called\\n'\n")
            capture_stub.chmod(0o755)
            env = os.environ | {"DISPLAY": ":test", "PATH": f"{temp}:{os.defpath}"}
            proc = subprocess.run(["sh", str(capture)], env=env, capture_output=True, text=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertEqual(proc.stdout, "")
            search.write_text("#!/bin/sh\ncase \"$1\" in search) echo 42;; getwindowpid) echo 500;; esac\n")
            process_lookup = path / "pgrep"
            process_lookup.write_text("#!/bin/sh\necho 501\n")
            process_lookup.chmod(0o755)
            proc = subprocess.run(["sh", str(capture)], env=env, capture_output=True, text=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertEqual(proc.stdout, "")
            process_lookup.write_text("#!/bin/sh\necho 500\n")
            proc = subprocess.run(["sh", str(capture)], env=env, capture_output=True, text=True, check=True)
            self.assertEqual(proc.stdout, "capture called\n")

    def test_factory_mcp_restricts_tool_actions(self):
        gateway = CODEX / "openplc-factoryio/scripts/simulator-mcp.py"
        self.assertTrue(gateway.is_file())
        with tempfile.TemporaryDirectory() as temp:
            source = Path(temp)
            stub = source / "scripts/run-mcp.sh"
            stub.parent.mkdir()
            stub.write_text(
                "python3 -c 'import json, sys\n"
                "for line in sys.stdin:\n"
                "    req = json.loads(line)\n"
                "    if req[\"method\"] == \"tools/list\":\n"
                "        tools = [{\"name\": n, \"inputSchema\": {\"properties\": {\"action\": {\"enum\": [\"status\", \"start\"]}}}} "
                "for n in (\"factoryio_control\", \"openplc_build_upload\")]\n"
                "        result = {\"tools\": tools}\n"
                "    else:\n"
                "        result = {\"forwarded\": True}\n"
                "    print(json.dumps({\"jsonrpc\": \"2.0\", \"id\": req[\"id\"], \"result\": result}), flush=True)'\n"
            )
            binary = source / "mcp-server/dist/index.js"
            binary.parent.mkdir(parents=True)
            binary.touch()
            requests = [
                {"jsonrpc": "1.0", "id": "malformed", "method": "tools/list"},
                {"jsonrpc": "2.0", "id": "extra", "method": "tools/list", "extra": True},
                {"jsonrpc": "2.0", "id": "bad-meta", "method": "tools/list", "params": {"_meta": False}},
                {"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
            ]
            for rid, name, action in [
                (2, "factoryio_control", "status"),
                (3, "factoryio_control", "start"),
                (4, "openplc_build_upload", "upload"),
                (5, "factoryio_control", ["status"]),
            ]:
                requests.append({"jsonrpc": "2.0", "id": rid, "method": "tools/call",
                                 "params": {"name": name, "arguments": {"action": action}}})
            proc = subprocess.run(
                [sys.executable, str(gateway)], env=os.environ | {"OPENPLC_FACTORYIO_SOURCE": temp},
                input="".join(json.dumps(request) + "\n" for request in requests),
                capture_output=True, text=True, check=True, timeout=10,
            )
            bad_version, extra_field, bad_meta, listed, status, start, upload, malformed = map(
                json.loads, proc.stdout.splitlines()
            )
            for invalid in (bad_version, extra_field, bad_meta):
                self.assertEqual(invalid.get("error", {}).get("code"), -32600)
            tools = listed["result"]["tools"]
            self.assertEqual([tool["name"] for tool in tools], ["factoryio_control"])
            self.assertEqual(tools[0]["inputSchema"]["properties"]["action"]["enum"], ["status"])
            self.assertTrue(status["result"]["forwarded"])
            self.assertTrue(start["result"]["isError"])
            self.assertTrue(upload["result"]["isError"])
            self.assertTrue(malformed["result"]["isError"])
