"""Tests for the generated, platform-specific views of a canonical plugin."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from plugin_builder import TARGETS, build_plugin, catalog, init_plugin, scaffold_native


REPO = Path(__file__).resolve().parents[1]
BUILDER = REPO / "tools/plugin_builder.py"


class BuilderTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("plugin-source.json", json.dumps({
            "name": "demo", "version": "1.0.0", "description": "Shared demo.",
            "supported_platforms": ["antigravity", "opencode", "claude-code", "chatgpt-web"],
            "components": [{"id": "sample", "kind": "skill", "path": "skills/sample/SKILL.md",
                            "platforms": ["antigravity", "opencode", "claude-code", "chatgpt-web"]}],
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
        native = self.root / "platforms/antigravity/zotero-cite/plugin.json"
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
        expected_skills = {
            "wordcraft": (
                ["artcraft-wordcraft", "wordcraft-document-craft", "wordcraft-review-and-redline"],
                ["wordcraft-document-craft/references/styles-tables-and-references.md"],
            ),
            "deckcraft": (
                ["artcraft-deckcraft", "deckcraft-slide-design"],
                ["deckcraft-slide-design/references/layout-master-and-motion.md"],
            ),
            "pdfcraft": (
                ["artcraft-pdfcraft", "pdfcraft-forms-ocr-and-batch", "pdfcraft-redaction-and-compliance"],
                ["pdfcraft-redaction-and-compliance/references/redaction-pdfa-pdfua.md"],
            ),
            "gridcraft": (
                ["artcraft-gridcraft", "gridcraft-analysis-and-charts", "gridcraft-modeling-and-formulas"],
                ["gridcraft-modeling-and-formulas/references/formula-and-audit-discipline.md"],
            ),
            "figcraft": (
                ["artcraft-figcraft"],
                [],
            ),
        }
        for app, title in (
            ("wordcraft", "WordCraft"), ("deckcraft", "DeckCraft"),
            ("pdfcraft", "PDFCraft"), ("gridcraft", "GridCraft"),
            ("figcraft", "FigCraft"),
        ):
            plugin_id = f"artcraft-{app}"
            skills, references = expected_skills[app]
            with self.subTest(app=app):
                package = build_plugin(REPO, plugin_id, "antigravity", self.root / "artcraft")
                manifest = json.loads((package / "plugin.json").read_text())
                self.assertEqual(manifest["name"], plugin_id)
                self.assertEqual(manifest["displayName"], f"PA - ArtCraft - {title}")
                self.assertEqual(len(manifest.get("suggestedPrompts", [])), 3)
                self.assertEqual(sorted(p.name for p in (package / "skills").iterdir()), skills)
                for skill_name in skills:
                    self.assertTrue((package / "skills" / skill_name / "SKILL.md").is_file())
                for ref in references:
                    self.assertTrue((package / "skills" / ref).is_file())
                servers = json.loads((package / "mcp_config.json").read_text())["mcpServers"]
                self.assertEqual(list(servers), ["mcp"])
                self.assertEqual(
                    {variable["name"] for variable in servers["mcp"]["variables"]},
                    {"ARTCRAFT_READ_ROOT", "ARTCRAFT_WRITE_ROOT"},
                )

    def test_artcraft_figcraft_supports_codex_local_and_chatgpt_web(self):
        output = self.root / "figcraft-targets"
        codex_pkg = build_plugin(REPO, "artcraft-figcraft", "codex-local", output)
        codex_manifest = json.loads((codex_pkg / "plugin.json").read_text())
        codex_ext = codex_manifest["extensions"]["com.openai"]
        self.assertEqual(codex_ext["interface"]["displayName"], "PA - ArtCraft - FigCraft")
        self.assertLessEqual(len(codex_ext["interface"]["shortDescription"]), 30)
        self.assertTrue(codex_ext["requires_local_executor"])
        codex_mcp = json.loads((codex_pkg / "mcp.json").read_text())["mcpServers"]
        self.assertEqual(list(codex_mcp), ["figcraft"])
        self.assertEqual(codex_mcp["figcraft"]["type"], "stdio")
        self.assertEqual(codex_mcp["figcraft"]["args"], ["${PLUGIN_ROOT}/scripts/run-figcraft-codex.sh"])
        launcher = codex_pkg / "scripts/run-figcraft-codex.sh"
        self.assertTrue(launcher.is_file())
        self.assertTrue(os.stat(launcher).st_mode & 0o111)
        skill_dir = codex_pkg / "skills/artcraft-figcraft"
        self.assertTrue((skill_dir / "SKILL.md").is_file())
        for ref in (
            "single-file-architecture.md",
            "design-system-and-authoring.md",
            "design-to-code-and-handoff.md",
        ):
            self.assertTrue((skill_dir / "references" / ref).is_file())

        stub_bin = self.root / "stub-bin"
        stub_bin.mkdir()
        stub_cli = stub_bin / "figcraft-cli"
        stub_cli.write_text("#!/bin/sh\nprintf '%s\\n' \"$@\"\n", encoding="utf-8")
        stub_cli.chmod(0o755)
        read_dir = self.root / "read"
        write_dir = self.root / "write"
        read_dir.mkdir()
        write_dir.mkdir()
        base_env = {"PATH": f"{stub_bin}:{os.defpath}", "HOME": str(self.root)}
        ok_proc = subprocess.run(
            ["/bin/sh", str(launcher)],
            env=base_env | {"ARTCRAFT_READ_ROOT": str(read_dir), "ARTCRAFT_WRITE_ROOT": str(write_dir)},
            capture_output=True, text=True, check=True, timeout=10,
        )
        self.assertEqual(
            ok_proc.stdout.splitlines(),
            ["mcp", "--when-closed", "headless",
             "--automation-read-root", str(read_dir),
             "--automation-write-root", str(write_dir)],
        )
        bad_proc = subprocess.run(
            ["/bin/sh", str(launcher)],
            env=base_env | {"ARTCRAFT_READ_ROOT": "relative/path", "ARTCRAFT_WRITE_ROOT": str(write_dir)},
            capture_output=True, text=True, timeout=10,
        )
        self.assertEqual(bad_proc.returncode, 2)

        web_pkg = build_plugin(REPO, "artcraft-figcraft", "chatgpt-web", output)
        web_manifest = json.loads((web_pkg / "plugin.json").read_text())
        web_ext = web_manifest["extensions"]["com.openai"]
        self.assertEqual(web_ext["interface"]["displayName"], "PA - ArtCraft - FigCraft")
        self.assertNotIn("requires_local_executor", web_ext)
        self.assertFalse((web_pkg / "mcp.json").exists())
        self.assertTrue((web_pkg / "README.md").is_file())
        self.assertIn("ChatGPT Web", (web_pkg / "skills/artcraft-figcraft/SKILL.md").read_text(encoding="utf-8"))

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
        shutil.copytree(REPO / "spec/platforms", self.root / "spec/platforms")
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
            [sys.executable, str(REPO / "plugins/plugin-agent/files/scripts/mcp_server.py"),
             "--workspace", str(self.root)],
            input="".join(json.dumps(request) + "\n" for request in requests),
            text=True, capture_output=True, check=True, timeout=10,
        )
        replies = [json.loads(response) for response in child.stdout.splitlines()]
        self.assertFalse(replies[0]["result"]["isError"])
        self.assertEqual(replies[1]["error"]["code"], -32602)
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

    def test_opencode_sniff_distinguishes_servers_from_settings(self):
        from plugin_builder import sniff_plugin

        config = self.root / "opencode.json"
        for mcp, expected in [
            ({"timeout": {"startup": 2000}, "servers": {}}, False),
            ({"servers": {"probe": {"type": "local", "command": ["pa"]}}}, True),
            ({"probe": {"type": "local", "command": ["pa"]}}, True),
        ]:
            config.write_text(json.dumps({"mcp": mcp}))
            self.assertEqual(sniff_plugin(self.root)["has_mcp"], expected)

    def test_opencode_preserves_disabled_servers(self):
        config = self.root / "plugins/demo/plugin-source.json"
        descriptor = json.loads(config.read_text())
        servers = {
            "local": {"type": "stdio", "command": "pa", "disabled": True},
            "remote": {"type": "streamable-http", "url": "https://example.org", "enabled": False},
        }
        descriptor["targets"]["opencode"]["mcp"] = servers
        config.write_text(json.dumps(descriptor))
        output = json.loads((self.build("opencode") / "opencode.json").read_text())
        self.assertIn("permissions", output)
        for name in servers:
            self.assertIs(output["mcp"]["servers"][name]["disabled"], True)
            self.assertNotIn("enabled", output["mcp"]["servers"][name])

    def test_streamable_http_mcp_renders_per_target_and_preserves_antigravity_variables(self):
        config = self.root / "plugins/demo/plugin-source.json"
        descriptor = json.loads(config.read_text())
        descriptor["targets"]["codex-local"] = {}
        variables = [{"name": "API_TOKEN", "title": "API token", "description": "Bearer token."}]
        descriptor["targets"]["antigravity"]["mcp"] = {
            "mcp": {
                "type": "streamable-http",
                "url": "https://api.example.com/mcp/",
                "headers": {"Authorization": "Bearer ${API_TOKEN}"},
                "variables": variables,
            }
        }
        descriptor["targets"]["opencode"]["mcp"] = {
            "mcp": {
                "type": "streamable-http",
                "url": "https://api.example.com/mcp/",
                "headers": {"Authorization": "Bearer {env:API_TOKEN}"},
            }
        }
        descriptor["targets"]["codex-local"]["mcp"] = {
            "mcp": {
                "type": "streamable-http",
                "url": "https://api.example.com/mcp/",
                "headers": {"Authorization": "Bearer ${API_TOKEN}"},
            }
        }
        config.write_text(json.dumps(descriptor))

        agy_mcp = json.loads((self.build("antigravity") / "mcp_config.json").read_text())["mcpServers"]["mcp"]
        self.assertNotIn("type", agy_mcp)
        self.assertEqual(agy_mcp["url"], "https://api.example.com/mcp/")
        self.assertEqual(agy_mcp["headers"], {"Authorization": "Bearer ${API_TOKEN}"})
        self.assertEqual(agy_mcp["variables"], variables)

        oc_mcp = json.loads((self.build("opencode") / "opencode.json").read_text())["mcp"]["servers"]["mcp"]
        self.assertEqual(oc_mcp["type"], "remote")
        self.assertEqual(oc_mcp["disabled"], False)
        self.assertEqual(oc_mcp["headers"], {"Authorization": "Bearer {env:API_TOKEN}"})

        codex_mcp = json.loads((self.build("codex-local") / "mcp.json").read_text())["mcpServers"]["mcp"]
        self.assertEqual(codex_mcp["type"], "streamable-http")
        self.assertEqual(codex_mcp["headers"], {"Authorization": "Bearer ${API_TOKEN}"})

    def test_github_plugin_builds_for_all_supported_targets(self):
        for target in ("antigravity", "codex-local", "opencode"):
            with self.subTest(target=target):
                package = build_plugin(REPO, "github", target, self.root / "github")
                skill_root = ".opencode/skills" if target == "opencode" else "skills"
                skill = (package / skill_root / "github/SKILL.md").read_text(encoding="utf-8")
                self.assertIn("tier-matrix-and-workarounds.md", skill)
                self.assertIn("api-gotchas-and-patterns.md", skill)
                self.assertIn("ui-only-web-fallback.md", skill)
                for ref in (
                    "tier-matrix-and-workarounds.md",
                    "api-gotchas-and-patterns.md",
                    "ui-only-web-fallback.md",
                ):
                    self.assertTrue((package / skill_root / "github/references" / ref).is_file())

    def test_validate_contract_accepts_extended_fields_and_rejects_invalid(self):
        plugin_dir = self.root / "plugins/sample-contract"
        (plugin_dir / "skills/core-flow").mkdir(parents=True)
        (plugin_dir / "skills/core-flow/SKILL.md").write_text(
            "---\nname: core-flow\ndescription: Core workflow\n---\n\nSteps.\n",
            encoding="utf-8",
        )
        (plugin_dir / "hooks").mkdir(parents=True)
        (plugin_dir / "hooks/guard.sh").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")

        manifest = {
            "name": "sample-contract",
            "version": "0.1.0",
            "description": "Plugin with extended handoff contract",
            "license": "MIT OR Apache-2.0",
            "supported_platforms": ["antigravity", "claude-code", "codex"],
            "upstream": {
                "provider": "git",
                "url": "https://example.invalid/upstream.git",
                "ref": "main",
                "mode": "pinned-ref",
                "riskTier": 1,
            },
            "components": [
                {
                    "id": "core-flow",
                    "kind": "skill",
                    "path": "skills/core-flow/SKILL.md",
                    "platforms": ["antigravity", "claude-code", "codex"],
                },
                {
                    "id": "guard",
                    "kind": "hook",
                    "path": "hooks/guard.sh",
                    "platforms": ["claude-code"],
                    "riskTier": "tier1-executable",
                },
            ],
            "targets": {
                "antigravity": {"capabilities": ["skills"]},
                "claude-code": {"capabilities": ["skills", "hooks"]},
            },
        }
        descriptor = plugin_dir / "plugin-source.json"
        descriptor.write_text(json.dumps(manifest), encoding="utf-8")

        proc = subprocess.run(
            [sys.executable, str(BUILDER), "--workspace", str(self.root), "validate-contract", "sample-contract"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        report = json.loads(proc.stdout)
        self.assertTrue(report["ok"])
        self.assertTrue(report["hasContractFields"])
        self.assertEqual(report["license"], "MIT OR Apache-2.0")
        self.assertEqual(report["upstream"]["riskTier"], 1)
        self.assertEqual(len(report["components"]), 2)

        # Reject path traversal and boolean riskTier
        bad = json.loads(json.dumps(manifest))
        bad["components"][0]["path"] = "../escape.md"
        descriptor.write_text(json.dumps(bad), encoding="utf-8")
        proc_bad_path = subprocess.run(
            [sys.executable, str(BUILDER), "--workspace", str(self.root), "validate-contract", "sample-contract"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(proc_bad_path.returncode, 0)

        bad_tier = json.loads(json.dumps(manifest))
        bad_tier["upstream"]["riskTier"] = True
        descriptor.write_text(json.dumps(bad_tier), encoding="utf-8")
        proc_bad_tier = subprocess.run(
            [sys.executable, str(BUILDER), "--workspace", str(self.root), "validate-contract", "sample-contract"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(proc_bad_tier.returncode, 0)

        # Reject duplicate (id, kind) and missing declared component path
        bad_dup = json.loads(json.dumps(manifest))
        bad_dup["components"].append(bad_dup["components"][0])
        descriptor.write_text(json.dumps(bad_dup), encoding="utf-8")
        proc_bad_dup = subprocess.run(
            [sys.executable, str(BUILDER), "--workspace", str(self.root), "validate-contract", "sample-contract"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(proc_bad_dup.returncode, 0)

        # Existing repo plugins remain backward compatible under validate-contract --all
        proc_all = subprocess.run(
            [sys.executable, str(BUILDER), "--workspace", str(REPO), "validate-contract", "--all"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc_all.returncode, 0, proc_all.stdout + proc_all.stderr)
        all_report = json.loads(proc_all.stdout)
        self.assertTrue(all_report["ok"])
        self.assertGreaterEqual(len(all_report["reports"]), 1)

        # Standalone descriptor path validation works outside plugins/
        standalone = self.root / "standalone-plugin"
        (standalone / "skills/only").mkdir(parents=True)
        (standalone / "skills/only/SKILL.md").write_text(
            "---\nname: only\ndescription: Standalone\n---\n\nBody.\n",
            encoding="utf-8",
        )
        standalone_manifest = {
            "name": "standalone-plugin",
            "version": "0.1.0",
            "description": "Standalone plugin",
            "license": "MIT",
            "components": [
                {
                    "id": "only",
                    "kind": "skill",
                    "path": "skills/only/SKILL.md",
                    "platforms": ["antigravity"],
                }
            ],
            "targets": {"antigravity": {"capabilities": ["skills"]}},
        }
        (standalone / "plugin-source.json").write_text(json.dumps(standalone_manifest), encoding="utf-8")
        proc_standalone = subprocess.run(
            [sys.executable, str(BUILDER), "validate-contract", str(standalone)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc_standalone.returncode, 0, proc_standalone.stdout + proc_standalone.stderr)

    def test_plugin_agent_package_builds_all_targets_and_standalone_lifecycle(self):
        # Verify canonical plugin-agent builds across all 5 targets with the full native operator set
        for target in ("antigravity", "codex-local", "opencode", "claude-code", "cursor"):
            with self.subTest(target=target):
                package = build_plugin(REPO, "plugin-agent", target, self.root / "pa-out")
                skill_root = (
                    ".opencode/skills"
                    if target == "opencode"
                    else ".cursor/skills"
                    if target == "cursor"
                    else "skills"
                )
                for skill_id in ("plan-plugin", "create-plugin", "edit-plugin", "add-platform-spec", "track-review-revert", "optimize-tokens"):
                    self.assertTrue((package / skill_root / skill_id / "SKILL.md").is_file())
                self.assertTrue((package / "scripts/mcp_server.py").is_file())
                if target == "cursor":
                    self.assertTrue((package / ".cursor-plugin/plugin.json").is_file())
                    cursor_mcp = json.loads((package / ".cursor/mcp.json").read_text(encoding="utf-8"))
                    self.assertEqual(cursor_mcp["mcpServers"]["mcp"]["command"], "pa")
                    self.assertEqual(cursor_mcp["mcpServers"]["mcp"]["args"], ["mcp-author"])

        # Verify standalone init + add-target + validate-contract flow
        standalone_parent = self.root / "standalone-repo"
        init_proc = subprocess.run(
            [
                sys.executable,
                str(BUILDER),
                "init",
                "my-tool",
                "--output-dir",
                str(standalone_parent),
                "--target",
                "antigravity",
                "--license",
                "MIT",
                "--upstream-provider",
                "git",
                "--upstream-url",
                "https://example.invalid/my-tool.git",
                "--upstream-ref",
                "main",
                "--upstream-mode",
                "pinned-ref",
                "--risk-tier",
                "1",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(init_proc.returncode, 0, init_proc.stdout + init_proc.stderr)
        plugin_dir = standalone_parent / "my-tool"
        manifest = json.loads((plugin_dir / "plugin-source.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["license"], "MIT")
        self.assertEqual(manifest["upstream"]["riskTier"], 1)
        self.assertEqual(manifest["supported_platforms"], ["antigravity"])
        self.assertEqual(len(manifest["components"]), 1)

        add_proc = subprocess.run(
            [
                sys.executable,
                str(BUILDER),
                "add-target",
                str(plugin_dir),
                "--target",
                "claude-code",
                "--capability",
                "skills",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(add_proc.returncode, 0, add_proc.stdout + add_proc.stderr)
        updated = json.loads((plugin_dir / "plugin-source.json").read_text(encoding="utf-8"))
        self.assertIn("claude-code", updated["targets"])
        self.assertEqual(updated["supported_platforms"], ["antigravity", "claude-code"])

        # Duplicate add-target fails cleanly
        dup_proc = subprocess.run(
            [
                sys.executable,
                str(BUILDER),
                "add-target",
                str(plugin_dir),
                "--target",
                "claude-code",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(dup_proc.returncode, 0)

        # Contract validates cleanly on standalone plugin dir
        val_proc = subprocess.run(
            [sys.executable, str(BUILDER), "validate-contract", str(plugin_dir)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(val_proc.returncode, 0, val_proc.stdout + val_proc.stderr)

        # Verify unified MCP server lists new tools and serves architecture guide
        mcp_script = REPO / "plugins/plugin-agent/files/scripts/mcp_server.py"
        requests = "\n".join([
            json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            json.dumps({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {"name": "get_architecture_guide", "arguments": {}},
            }),
        ]) + "\n"
        mcp_proc = subprocess.run(
            [sys.executable, str(mcp_script), "--workspace", str(REPO)],
            input=requests,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(mcp_proc.returncode, 0, mcp_proc.stderr)
        responses = [json.loads(line) for line in mcp_proc.stdout.strip().splitlines()]
        tool_names = {tool["name"] for tool in responses[0]["result"]["tools"]}
        self.assertTrue({"init", "add_target", "validate_contract", "build", "check"}.issubset(tool_names))
        self.assertFalse(responses[1]["result"]["isError"])
        self.assertIn("audit-builders", responses[1]["result"]["structuredContent"]["guide"].lower())

    def test_homebrew_runner_multi_upstream_and_cursor_check(self):
        # CLI init with homebrew provider + brew runner
        standalone_parent = self.root / "brew-repo"
        init_proc = subprocess.run(
            [
                sys.executable,
                str(BUILDER),
                "init",
                "brew-wrap",
                "--output-dir",
                str(standalone_parent),
                "--target",
                "cursor",
                "--upstream-provider",
                "homebrew",
                "--upstream-url",
                "homebrew/core/jq",
                "--upstream-mode",
                "package",
                "--upstream-runner",
                "brew",
                "--risk-tier",
                "2",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(init_proc.returncode, 0, init_proc.stdout + init_proc.stderr)
        plugin_dir = standalone_parent / "brew-wrap"
        manifest = json.loads((plugin_dir / "plugin-source.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["upstream"]["provider"], "homebrew")
        self.assertEqual(manifest["upstream"]["runner"], "brew")
        self.assertEqual(manifest["supported_platforms"], ["cursor"])

        # Add another target and verify multi-upstream validation (by-ID + inline)
        add_proc = subprocess.run(
            [sys.executable, str(BUILDER), "add-target", str(plugin_dir), "--target", "antigravity"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(add_proc.returncode, 0, add_proc.stdout + add_proc.stderr)
        manifest = json.loads((plugin_dir / "plugin-source.json").read_text(encoding="utf-8"))
        manifest["upstreams"] = [
            {"id": "brew-jq", "provider": "homebrew", "url": "homebrew/core/jq", "runner": "brew", "riskTier": 2},
            {"id": "uv-mcp", "provider": "pypi", "url": "example-mcp", "runner": "uvx", "riskTier": 2},
        ]
        manifest["components"].append({
            "id": "inline-helper",
            "kind": "skill",
            "path": "skills/brew-wrap/SKILL.md",
            "platforms": ["cursor", "antigravity"],
            "upstream": {"provider": "npm", "url": "@example/helper", "runner": "npx", "riskTier": 1},
        })
        manifest["components"][0]["upstream"] = "brew-jq"
        (plugin_dir / "plugin-source.json").write_text(json.dumps(manifest), encoding="utf-8")
        ok_proc = subprocess.run(
            [sys.executable, str(BUILDER), "validate-contract", str(plugin_dir)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(ok_proc.returncode, 0, ok_proc.stdout + ok_proc.stderr)
        summary = json.loads(ok_proc.stdout)
        self.assertEqual(len(summary["upstreams"]), 2)
        self.assertEqual(summary["components"][0]["upstream"], "brew-jq")
        self.assertEqual(summary["components"][1]["upstream"]["runner"], "npx")

        # Reject duplicate upstream ID, dangling reference, and invalid runner
        bad_cases = [
            ("dup-id", [{"id": "a", "provider": "npm", "url": "x", "riskTier": 2}, {"id": "a", "provider": "homebrew", "url": "y", "riskTier": 2}], "brew-jq"),
            ("dangling", [{"id": "a", "provider": "npm", "url": "x", "riskTier": 2}], "missing-id"),
            ("bad-runner", [{"id": "a", "provider": "npm", "url": "x", "runner": "curl", "riskTier": 2}], "a"),
        ]
        for label, upstreams, comp_ref in bad_cases:
            with self.subTest(case=label):
                bad = dict(manifest)
                bad["upstreams"] = upstreams
                bad["components"] = [dict(manifest["components"][0], upstream=comp_ref)]
                (plugin_dir / "plugin-source.json").write_text(json.dumps(bad), encoding="utf-8")
                bad_proc = subprocess.run(
                    [sys.executable, str(BUILDER), "validate-contract", str(plugin_dir)],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertNotEqual(bad_proc.returncode, 0, bad_proc.stdout)

        # Verify cursor check succeeds on canonical plugin-agent and streamable-http renders properly
        check_proc = subprocess.run(
            [sys.executable, str(BUILDER), "check", "plugin-agent", "--target", "cursor"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(check_proc.returncode, 0, check_proc.stdout + check_proc.stderr)
        http_dir = self.root / "plugins/demo"
        descriptor = json.loads((http_dir / "plugin-source.json").read_text(encoding="utf-8"))
        descriptor["targets"]["cursor"] = {
            "mcp": {
                "remote": {
                    "type": "streamable-http",
                    "url": "https://example.invalid/mcp",
                    "headers": {"Authorization": "Bearer ${TOKEN}"},
                }
            }
        }
        (http_dir / "plugin-source.json").write_text(json.dumps(descriptor), encoding="utf-8")
        cursor_pkg = build_plugin(self.root, "demo", "cursor", self.root / "cursor-out")
        http_mcp = json.loads((cursor_pkg / ".cursor/mcp.json").read_text(encoding="utf-8"))
        self.assertEqual(
            http_mcp["mcpServers"]["remote"],
            {"url": "https://example.invalid/mcp", "headers": {"Authorization": "Bearer ${TOKEN}"}},
        )

        # Verify MCP init forwards homebrew + upstream_runner
        mcp_script = REPO / "plugins/plugin-agent/files/scripts/mcp_server.py"
        mcp_out = self.root / "mcp-brew"
        req = json.dumps({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "init",
                "arguments": {
                    "plugin": "mcp-brew-tool",
                    "targets": ["cursor"],
                    "output_dir": str(mcp_out),
                    "upstream_provider": "homebrew",
                    "upstream_url": "homebrew/core/fd",
                    "upstream_runner": "brew",
                    "risk_tier": 2,
                },
            },
        }) + "\n"
        mcp_proc = subprocess.run(
            [sys.executable, str(mcp_script), "--workspace", str(REPO)],
            input=req,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(mcp_proc.returncode, 0, mcp_proc.stderr)
        resp = json.loads(mcp_proc.stdout.strip())
        self.assertFalse(resp["result"]["isError"], resp)
        mcp_manifest = json.loads((mcp_out / "mcp-brew-tool/plugin-source.json").read_text(encoding="utf-8"))
        self.assertEqual(mcp_manifest["upstream"]["provider"], "homebrew")
        self.assertEqual(mcp_manifest["upstream"]["runner"], "brew")

    def test_sniff_inspect_upstream_and_doctor_cli_and_mcp(self):
        # Sniff .claude-plugin/marketplace.json and .agents/plugins/marketplace.json
        claude_mp = self.root / "claude-mp"
        (claude_mp / ".claude-plugin").mkdir(parents=True)
        (claude_mp / ".claude-plugin/marketplace.json").write_text(
            json.dumps({"name": "team-cat", "plugins": [{"name": "alpha"}, {"name": "beta"}, {"name": "alpha"}]}),
            encoding="utf-8",
        )
        codex_mp = self.root / "codex-mp"
        (codex_mp / ".agents/plugins").mkdir(parents=True)
        (codex_mp / ".agents/plugins/marketplace.json").write_text(
            json.dumps({"name": "codex-cat", "plugins": [{"name": "gamma"}]}),
            encoding="utf-8",
        )
        res_claude = json.loads(
            subprocess.check_output([sys.executable, str(BUILDER), "sniff", str(claude_mp)], text=True)
        )
        self.assertEqual(res_claude["format"], "claude-marketplace")
        self.assertEqual(res_claude["catalog_plugins"], ["alpha", "beta"])
        res_codex = json.loads(
            subprocess.check_output([sys.executable, str(BUILDER), "sniff", str(codex_mp)], text=True)
        )
        self.assertEqual(res_codex["format"], "codex-marketplace")
        self.assertEqual(res_codex["catalog_plugins"], ["gamma"])

        # Symlink root rejected by sniff
        sym = self.root / "sym-mp"
        sym.symlink_to(claude_mp)
        sym_proc = subprocess.run(
            [sys.executable, str(BUILDER), "sniff", str(sym)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(sym_proc.returncode, 0)

        # inspect-upstream normalizes open providers and rejects unsafe inputs
        for provider, target, exp_runner in (
            ("npm", "@scope/mcp@1.2.3", "npx"),
            ("pypi", "mcp-tool==0.4.0", "uvx"),
            ("homebrew", "homebrew/core/jq@1.7.1", "brew"),
            ("cargo", "ripgrep@14.1.1", "cargo"),
            ("git", "https://github.com/example/plugin.git", None),
            ("remote-http", "https://api.example.invalid/mcp", None),
        ):
            with self.subTest(provider=provider):
                out = json.loads(
                    subprocess.check_output(
                        [sys.executable, str(BUILDER), "inspect-upstream", "--provider", provider, "--", target],
                        text=True,
                    )
                )
                self.assertTrue(out["ok"])
                self.assertEqual(out["runner"], exp_runner)

        local_out = json.loads(
            subprocess.check_output(
                [sys.executable, str(BUILDER), "inspect-upstream", "--provider", "local", "--", str(claude_mp)],
                text=True,
            )
        )
        self.assertEqual(local_out["detectedFormat"], "claude-marketplace")
        self.assertEqual(local_out["catalogPlugins"], ["alpha", "beta"])

        for bad_args in (
            ["--provider", "npm", "--", "bad;rm -rf /"],
            ["--provider", "remote-http", "--", "http://insecure.invalid/mcp"],
            ["--provider", "npm", "--runner", "curl", "--", "pkg"],
        ):
            bad_proc = subprocess.run(
                [sys.executable, str(BUILDER), "inspect-upstream", *bad_args],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(bad_proc.returncode, 0, bad_proc.stdout)

        # doctor checks runners and env var presence without leaking secret values
        doc_dir = self.root / "doc-plugin"
        doc_dir.mkdir(parents=True)
        (doc_dir / "plugin-source.json").write_text(
            json.dumps({
                "name": "doc-demo",
                "version": "0.1.0",
                "description": "Doctor test",
                "upstreams": [{"id": "repo", "provider": "git", "url": "https://example.invalid/repo.git", "ref": "abc1234", "riskTier": 0}],
                "targets": {
                    "antigravity": {
                        "mcp": {
                            "api": {
                                "type": "streamable-http",
                                "url": "https://api.example.invalid/mcp",
                                "headers": {"Authorization": "Bearer ${TEST_PA_TOKEN}"},
                            },
                            "local": {
                                "type": "stdio",
                                "command": "python3",
                                "args": ["${PLUGIN_ROOT}/s.py"],
                                "env": {"MISSING_KEY": "${TEST_PA_MISSING}"},
                            },
                        }
                    }
                },
            }),
            encoding="utf-8",
        )
        env = dict(os.environ)
        env["TEST_PA_TOKEN"] = "SUPER_SECRET_SHOULD_NOT_APPEAR"
        env.pop("TEST_PA_MISSING", None)
        doc_proc = subprocess.run(
            [sys.executable, str(BUILDER), "doctor", str(doc_dir)],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertNotIn("SUPER_SECRET_SHOULD_NOT_APPEAR", doc_proc.stdout + doc_proc.stderr)
        doc = json.loads(doc_proc.stdout)
        self.assertFalse(doc["ok"])
        env_map = {e["name"]: e["present"] for e in doc["env_vars"]}
        self.assertEqual(env_map, {"TEST_PA_MISSING": False, "TEST_PA_TOKEN": True})
        self.assertEqual(doc["updates"][0]["status"], "offline-skipped")

        # MCP exposes sniff_plugin, inspect_upstream, and doctor as readOnlyHint=True
        mcp_script = REPO / "plugins/plugin-agent/files/scripts/mcp_server.py"
        requests = "\n".join([
            json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            json.dumps({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {"name": "sniff_plugin", "arguments": {"path": str(claude_mp)}},
            }),
            json.dumps({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {"name": "inspect_upstream", "arguments": {"provider": "homebrew", "target": "homebrew/core/fd"}},
            }),
            json.dumps({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {"name": "doctor", "arguments": {"target": str(doc_dir)}},
            }),
        ]) + "\n"
        mcp_proc = subprocess.run(
            [sys.executable, str(mcp_script), "--workspace", str(REPO)],
            input=requests,
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual(mcp_proc.returncode, 0, mcp_proc.stderr)
        resps = [json.loads(line) for line in mcp_proc.stdout.strip().splitlines()]
        tools_by_name = {t["name"]: t for t in resps[0]["result"]["tools"]}
        for name in ("sniff_plugin", "inspect_upstream", "doctor"):
            self.assertIn(name, tools_by_name)
            self.assertTrue(tools_by_name[name]["annotations"]["readOnlyHint"])
        self.assertEqual(resps[1]["result"]["structuredContent"]["format"], "claude-marketplace")
        self.assertEqual(resps[2]["result"]["structuredContent"]["runner"], "brew")
        self.assertNotIn("SUPER_SECRET_SHOULD_NOT_APPEAR", mcp_proc.stdout)

    def test_sniff_root_plugin_json_and_mcp_option_injection_guards(self) -> None:
        # Root plugin.json sniffs as antigravity-plugin, and a directory named .mcp.json is not MCP
        agy_dir = self.root / "agy-root"
        (agy_dir / ".mcp.json").mkdir(parents=True)
        (agy_dir / "plugin.json").write_text(
            json.dumps({"name": "zotero-cite", "version": "1.0.0"}),
            encoding="utf-8",
        )
        sniffed = json.loads(
            subprocess.check_output(
                [sys.executable, str(BUILDER), "sniff", "--", str(agy_dir)],
                text=True,
            )
        )
        self.assertEqual(sniffed["format"], "antigravity-plugin")
        self.assertEqual(sniffed["name"], "zotero-cite")
        self.assertFalse(sniffed["has_mcp"])

        # doctor --check-updates rejects option-injection URLs/package specs without executing them
        inj_dir = self.root / "inj-plugin"
        inj_dir.mkdir(parents=True)
        (inj_dir / "plugin-source.json").write_text(
            json.dumps({
                "name": "inj-demo",
                "version": "0.1.0",
                "description": "Option injection test",
                "upstreams": [
                    {"id": "bad-git", "provider": "git", "url": "--upload-pack=sh -c id", "ref": "main", "riskTier": 0},
                    {"id": "bad-npm", "provider": "npm", "url": "--registry=https://evil.invalid", "riskTier": 2},
                ],
                "targets": {"antigravity": {}},
            }),
            encoding="utf-8",
        )
        doc_proc = subprocess.run(
            [sys.executable, str(BUILDER), "doctor", "--check-updates", "--", str(inj_dir)],
            capture_output=True,
            text=True,
            check=False,
        )
        doc_out = json.loads(doc_proc.stdout)
        self.assertEqual([u["status"] for u in doc_out["updates"]], ["unavailable", "unavailable"])
        self.assertIn("disallowed git upstream URL", doc_out["updates"][0]["detail"])
        self.assertIn("invalid npm package spec", doc_out["updates"][1]["detail"])

        # MCP server passes "--" so leading-dash targets do not flip CLI flags (e.g., --all)
        mcp_script = REPO / "plugins/plugin-agent/files/scripts/mcp_server.py"
        requests = "\n".join([
            json.dumps({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "validate_contract", "arguments": {"target": "--all"}},
            }),
            json.dumps({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {"name": "sniff_plugin", "arguments": {"path": "--help"}},
            }),
            json.dumps({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {"name": "doctor", "arguments": {"target": "--help"}},
            }),
        ]) + "\n"
        mcp_proc = subprocess.run(
            [sys.executable, str(mcp_script), "--workspace", str(REPO)],
            input=requests,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(mcp_proc.returncode, 0, mcp_proc.stderr)
        resps = [json.loads(line) for line in mcp_proc.stdout.strip().splitlines()]
        for resp in resps:
            self.assertTrue(resp["result"]["isError"], resp)


    def test_issue_129_crlf_fenced_links_build_all_replace_and_mcp_protocol(self):
        # CRLF frontmatter and fenced code block containing fake relative markdown link
        self.write(
            "skills/sample/SKILL.md",
            "---\r\nname: sample\r\ndescription: CRLF skill.\r\n---\r\n\r\n"
            "```markdown\r\n[ignored](does-not-exist.md)\r\n```\r\n\r\nBody guidance.\r\n",
        )
        pkg = self.build("opencode")
        oc_cfg = json.loads((pkg / "opencode.json").read_text(encoding="utf-8"))
        self.assertEqual(oc_cfg["name"], "demo")
        self.assertIsInstance(oc_cfg["permissions"], list)

        # build-all --replace succeeds on second invocation
        out = self.root / "batch"
        for _ in range(2):
            proc = subprocess.run(
                [sys.executable, "-B", str(BUILDER), "--workspace", str(self.root),
                 "build-all", "--output-root", str(out), "--replace"],
                capture_output=True, text=True, check=True, timeout=30,
            )
            self.assertTrue(json.loads(proc.stdout)["ok"])

        # Dangling --upstream-ref without --upstream-provider / --upstream-url fails cleanly
        dangling = subprocess.run(
            [sys.executable, "-B", str(BUILDER), "--workspace", str(self.root),
             "init", "dangling", "--target", "cursor", "--upstream-ref", "main"],
            capture_output=True, text=True, check=False, timeout=15,
        )
        self.assertNotEqual(dangling.returncode, 0)
        self.assertIn("--upstream-provider", json.loads(dangling.stdout)["error"])

        # add-target syncs components[].platforms
        init_plugin(self.root, "multi-plat", ["antigravity"])
        add_proc = subprocess.run(
            [sys.executable, "-B", str(BUILDER), "--workspace", str(self.root),
             "add-target", "multi-plat", "--target", "cursor"],
            capture_output=True, text=True, check=True, timeout=15,
        )
        self.assertTrue(json.loads(add_proc.stdout)["ok"])
        mp_manifest = json.loads((self.root / "plugins/multi-plat/plugin-source.json").read_text())
        self.assertIn("cursor", mp_manifest["supported_platforms"])
        self.assertIn("cursor", mp_manifest["components"][0]["platforms"])

        # MCP server validates jsonrpc == "2.0", id type, and returns -32602 for invalid params
        mcp_script = REPO / "plugins/plugin-agent/files/scripts/mcp_server.py"
        requests = "\n".join([
            json.dumps({"id": 1, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": None, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                        "params": {"name": "sniff_plugin", "arguments": {"path": 123}}}),
        ]) + "\n"
        mcp_proc = subprocess.run(
            [sys.executable, "-B", str(mcp_script), "--workspace", str(REPO)],
            input=requests, capture_output=True, text=True, check=True, timeout=15,
        )
        resps = [json.loads(line) for line in mcp_proc.stdout.strip().splitlines()]
        self.assertEqual(resps[0]["error"]["code"], -32600)
        self.assertEqual(resps[1]["error"]["code"], -32600)
        self.assertEqual(resps[2]["error"]["code"], -32602)

    def test_issue_145_sniff_empty_configs_crlf_fences_doctor_ref_and_jsonc(self):
        import importlib.util
        from install_antigravity import _strip_jsonc
        from plugin_builder import run_doctor, sniff_plugin

        # 1. Empty MCP/hook files and tables must not report has_mcp / has_hooks.
        empty_codex = self.root / "empty-codex"
        (empty_codex / ".codex").mkdir(parents=True)
        (empty_codex / ".codex/config.toml").write_text("[mcp_servers]\n", encoding="utf-8")
        (empty_codex / "mcp_config.json").write_text('{"mcpServers": {}}\n', encoding="utf-8")
        (empty_codex / ".mcp.json").write_text("{}\n", encoding="utf-8")
        (empty_codex / ".cursor").mkdir()
        (empty_codex / ".cursor/mcp.json").write_text('{"mcpServers": {}}\n', encoding="utf-8")
        sniff_codex = sniff_plugin(empty_codex)
        self.assertFalse(sniff_codex["has_mcp"])
        self.assertFalse(sniff_codex["has_hooks"])

        # Non-empty [mcp_servers.demo] still sets has_mcp=True.
        (empty_codex / ".codex/config.toml").write_text(
            '[mcp_servers.demo]\ncommand = "npx"\n', encoding="utf-8"
        )
        self.assertTrue(sniff_plugin(empty_codex)["has_mcp"])

        empty_claude = self.root / "empty-claude"
        (empty_claude / ".claude-plugin").mkdir(parents=True)
        (empty_claude / ".claude-plugin/plugin.json").write_text(
            json.dumps({"name": "empty", "mcpServers": {}, "hooks": []}),
            encoding="utf-8",
        )
        (empty_claude / ".claude").mkdir()
        (empty_claude / ".claude/settings.json").write_text(
            json.dumps({"hooks": {"PreToolUse": []}}),
            encoding="utf-8",
        )
        sniff_claude = sniff_plugin(empty_claude)
        self.assertEqual(sniff_claude["format"], "claude-plugin")
        self.assertFalse(sniff_claude["has_mcp"])
        self.assertFalse(sniff_claude["has_hooks"])

        # 2. render_skills strips CRLF, indented (<= 3 spaces), longer-closing, and nested fences.
        self.write(
            "skills/sample/SKILL.md",
            "---\r\nname: sample\r\ndescription: CRLF fence cases.\r\n---\r\n\r\n"
            "```markdown\r\n[ignored](missing-1.md)\r\n````\r\n\r\n"
            "   ```text\r\n[ignored](missing-2.md)\r\n   ```\r\n\r\n"
            "````md\r\n```\r\n[ignored](missing-3.md)\r\n```\r\n````\r\n\r\n"
            "End.\r\n",
        )
        self.build("opencode")

        # 3. run_doctor deduplicates upstreams including ref.
        doc_dir = self.root / "doc-refs"
        doc_dir.mkdir()
        (doc_dir / "plugin-source.json").write_text(
            json.dumps({
                "name": "doc-refs",
                "version": "1.0.0",
                "description": "Doctor ref dedup test",
                "upstreams": [
                    {"id": "repo", "provider": "git", "url": "https://example.invalid/r.git", "ref": "main"},
                    {"id": "repo", "provider": "git", "url": "https://example.invalid/r.git", "ref": "v2.0"},
                    {"id": "repo", "provider": "git", "url": "https://example.invalid/r.git", "ref": "main"},
                ],
                "targets": {"antigravity": {}},
            }),
            encoding="utf-8",
        )
        doc_res = run_doctor(self.root, str(doc_dir), check_updates=False)
        self.assertEqual(len(doc_res["updates"]), 2)
        self.assertEqual({u["pinned_ref"] for u in doc_res["updates"]}, {"main", "v2.0"})

        # 4. install_antigravity._strip_jsonc preserves ",]" and ", }" inside strings.
        raw_jsonc = (
            '{\n'
            '  // line comment\n'
            '  "desc": "keep ,] and , } intact",\n'
            '  "url": "https://example.invalid//a/*b*/",\n'
            '  "arr": [1, 2, /* trailing */ ],\n'
            '}\n'
        )
        parsed = json.loads(_strip_jsonc(raw_jsonc))
        self.assertEqual(parsed["desc"], "keep ,] and , } intact")
        self.assertEqual(parsed["url"], "https://example.invalid//a/*b*/")
        self.assertEqual(parsed["arr"], [1, 2])

        # 5. simulator-mcp.py allowlist, error id preservation, and invalid child JSON handling.
        sim_src = REPO / "plugins/openplc-factoryio/files/scripts/simulator-mcp.py"
        spec = importlib.util.spec_from_file_location("simulator_mcp", sim_src)
        sim_mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(sim_mod)
        self.assertTrue(sim_mod.tool_call_allowed({
            "params": {"name": "factoryio_control", "arguments": {"action": "status"}},
        }))
        self.assertFalse(sim_mod.tool_call_allowed({
            "params": {"name": "factoryio_control", "arguments": {"action": "status", "extra": 1}},
        }))
        self.assertTrue(sim_mod.tool_call_allowed({
            "params": {"name": "factoryio_tags", "arguments": {"action": "read", "items": ["x"]}},
        }))
        self.assertFalse(sim_mod.tool_call_allowed({
            "params": {"name": "factoryio_tags", "arguments": {"action": "read", "bogus": True}},
        }))

        sim_dir = self.root / "sim-proxy"
        sim_dir.mkdir()
        sim_copy = sim_dir / "simulator-mcp.py"
        shutil.copy2(sim_src, sim_copy)
        stub = sim_dir / "run-mcp.sh"
        stub.write_text(
            "#!/bin/sh\n"
            "read -r _line\n"
            "printf '{not-json\\n'\n"
            "read -r _line\n"
            "printf '{\"jsonrpc\":\"2.0\",\"id\":9,\"result\":{}}\\n'\n",
            encoding="utf-8",
        )
        stub.chmod(0o755)
        proxy_in = "\n".join([
            json.dumps({"jsonrpc": "2.0", "id": 42, "method": "tools/call", "params": "bad"}),
            json.dumps({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}),
            json.dumps({"jsonrpc": "2.0", "id": 9, "method": "ping"}),
        ]) + "\n"
        proxy_proc = subprocess.run(
            [sys.executable, "-B", str(sim_copy)],
            input=proxy_in,
            capture_output=True,
            text=True,
            check=True,
            timeout=10,
        )
        proxy_resps = [json.loads(line) for line in proxy_proc.stdout.strip().splitlines()]
        self.assertEqual(proxy_resps[0]["id"], 42)
        self.assertEqual(proxy_resps[0]["error"]["code"], -32602)
        self.assertEqual(proxy_resps[1]["id"], 7)
        self.assertEqual(proxy_resps[1]["error"]["code"], -32603)
        self.assertEqual(proxy_resps[2]["id"], 9)
        self.assertEqual(proxy_resps[2]["result"], {})


if __name__ == "__main__":
    unittest.main()
