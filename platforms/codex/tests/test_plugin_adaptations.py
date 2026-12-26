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
ROOT = CODEX.parents[1]
FACTORY = ROOT / "plugins/openplc-factoryio/files"
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(CODEX / ".agents/plugins/codex-plugin-builder/scripts"))

from plugin_builder import build_plugin, write_local_marketplace
from validate_plugin import validate_plugin


class PluginAdaptationTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="pilot-package-")
        self.addCleanup(directory.cleanup)
        self.generated = Path(directory.name)

    def test_packages_and_marketplace(self):
        for name, target, surface in (
            ("colab", "codex-local", "codex-local"),
            ("openplc-factoryio", "codex-local", "codex-local"),
            ("colab", "chatgpt-web", "all"),
        ):
            with self.subTest(plugin=name, target=target):
                package = build_plugin(ROOT, name, target, self.generated)
                report = validate_plugin(package, strict=True, surface=surface)
                self.assertTrue(report["ok"], report)
                self.assertGreater(report["plugins"][0]["skills"], 0)
                if surface == "codex-local":
                    self.assertFalse(validate_plugin(package, strict=True, surface="all")["ok"])
        path = write_local_marketplace(self.generated / "codex-local")
        entries = {entry["name"]: entry["source"]["path"] for entry in json.loads(path.read_text())["plugins"]}
        self.assertEqual(entries, {"colab": "./colab", "openplc-factoryio": "./openplc-factoryio"})

    def test_web_config_uses_google_mcp_and_documents_oauth(self):
        web = build_plugin(ROOT, "colab", "chatgpt-web", self.generated)
        local = build_plugin(ROOT, "colab", "codex-local", self.generated)
        server = json.loads((web / "mcp.json").read_text())["mcpServers"]["colab"]
        self.assertEqual(server, {"url": "https://colaboratory.googleapis.com/mcp", "type": "streamable-http"})
        self.assertIn("OAuth", (web / "README.md").read_text())
        self.assertNotIn("colab run", (web / "skills/colab/SKILL.md").read_text())
        self.assertIn("colab run", (local / "skills/colab/SKILL.md").read_text())
        self.assertFalse((local / "mcp.json").exists())

    def test_factory_launcher_uses_only_package_or_explicit_override(self):
        launcher = FACTORY / "scripts/run-mcp.sh"
        root = self.generated
        source = root / "fixture"
        compiled = source / "mcp-server/dist/index.js"
        compiled.parent.mkdir(parents=True)
        compiled.touch()
        scripts = source / "scripts"
        scripts.mkdir()
        bundled = scripts / launcher.name
        shutil.copyfile(launcher, bundled)
        bin_dir = root / "bin"
        bin_dir.mkdir()
        node = bin_dir / "node"
        node.write_text('#!/bin/sh\nprintf "%s\\n" "$1"\n')
        node.chmod(0o755)
        env = os.environ | {"XDG_CONFIG_HOME": str(root / "config"), "PATH": f"{bin_dir}:{os.defpath}"}
        env.pop("OPENPLC_FACTORYIO_SOURCE", None)
        env.pop("PLUGIN_DATA", None)
        for script, extra in [(bundled, {}), (launcher, {"OPENPLC_FACTORYIO_SOURCE": str(source)})]:
            proc = subprocess.run(["sh", str(script)], cwd=root, env=env | extra,
                                  capture_output=True, text=True, check=True)
            self.assertEqual(proc.stdout.strip(), str(compiled))
        cached = root / "cache/scripts/run-mcp.sh"
        cached.parent.mkdir(parents=True)
        shutil.copyfile(launcher, cached)
        proc = subprocess.run(["sh", str(cached)], cwd=source, env=env, capture_output=True, text=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("OPENPLC_FACTORYIO_SOURCE", proc.stderr)

    def test_factory_capture_refuses_ambiguous_windows(self):
        capture = FACTORY / "scripts/capture-simulator-window.sh"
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
        gateway = FACTORY / "scripts/simulator-mcp.py"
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
            shutil.copyfile(gateway, stub.with_name(gateway.name))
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
                [sys.executable, str(stub.with_name(gateway.name))],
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
