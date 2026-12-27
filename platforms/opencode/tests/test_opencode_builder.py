"""Unit and integration tests for the OpenCode v2 Plugin Builder."""

from __future__ import annotations

import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

PLATFORM_DIR = Path(__file__).resolve().parent.parent
BUILDER_DIR = PLATFORM_DIR / ".opencode" / "builder"
SCRIPTS_DIR = BUILDER_DIR / "scripts"
sys.path.insert(0, str(SCRIPTS_DIR))

from scaffold_plugin import list_templates, scaffold_plugin  # noqa: E402
from validate_plugin import validate_plugin  # noqa: E402


class OpenCodeBuilderTests(unittest.TestCase):
    def test_builder_workspace_itself_passes_strict(self) -> None:
        report = validate_plugin(PLATFORM_DIR, strict=True)
        self.assertTrue(report["ok"], f"OpenCode Builder failed validation: {report}")
        self.assertEqual(report["components"]["plugins"], 1)
        self.assertEqual(report["components"]["skills"], 2)
        self.assertEqual(report["components"]["commands"], 2)
        self.assertEqual(report["components"]["agents"], 1)

    def test_example_plugin_passes_strict(self) -> None:
        example = BUILDER_DIR / "knowledge" / "examples" / "example-command-guard-plugin"
        report = validate_plugin(example, strict=True)
        self.assertTrue(report["ok"], f"Example failed: {report}")

    def test_default_scaffold_writes_inside_opencode_workspace(self) -> None:
        tmp_name = "tmp-opencode-inworkspace"
        expected = PLATFORM_DIR / tmp_name
        if expected.exists():
            shutil.rmtree(expected)
        try:
            res = scaffold_plugin("server-plugin-ts", tmp_name)
            self.assertTrue(res["ok"])
            self.assertEqual(Path(res["targetDir"]), expected.resolve())
            report = validate_plugin(expected, strict=True)
            self.assertTrue(report["ok"], f"In-workspace plugin failed: {report}")
        finally:
            if expected.exists():
                shutil.rmtree(expected)

    def test_scaffold_all_templates_and_validate_strict(self) -> None:
        templates = {item["name"] for item in list_templates()}
        self.assertEqual(
            templates,
            {"server-plugin-ts", "fullstack-tui-rpc-plugin", "local-opencode-bundle"},
        )
        for tpl in templates:
            with tempfile.TemporaryDirectory() as tmp:
                out = Path(tmp) / f"sample-{tpl}"
                res = scaffold_plugin(tpl, f"sample-{tpl}", out)
                self.assertTrue(res["ok"])
                report = validate_plugin(out, strict=True)
                self.assertTrue(report["ok"], f"Template {tpl} failed validation: {report}")

    def test_detects_deprecated_v1_and_missing_env_deny_guard(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad = Path(tmp) / "legacy-v1"
            (bad / "src").mkdir(parents=True)
            (bad / "package.json").write_text(
                json.dumps(
                    {
                        "name": "legacy-v1",
                        "version": "1.0.0",
                        "type": "module",
                        "exports": {".": "./src/index.ts"},
                        "dependencies": {"@opencode-ai/plugin": "1.0.0"},
                    }
                ),
                encoding="utf-8",
            )
            (bad / "src" / "index.ts").write_text(
                'import { Plugin } from "@opencode-ai/plugin";\nexport default async () => ({});\n',
                encoding="utf-8",
            )
            (bad / "opencode.json").write_text(json.dumps({"plugin": ["legacy-v1"]}), encoding="utf-8")
            report = validate_plugin(bad, strict=True)
            self.assertFalse(report["ok"])
            joined = " | ".join(f["message"] for f in report["findings"])
            self.assertIn("@opencode-ai/plugin", joined)
            self.assertIn("*.env*", joined)
            self.assertIn("plural 'plugins'", joined)

    def test_mcp_schema_and_legacy_diagnostics(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            config = Path(tmp) / "opencode.json"
            base = json.loads((PLATFORM_DIR / "opencode.json").read_text())
            self.assertNotIn("permission", base)
            self.assertIn({"action": "external_directory", "resource": "*", "effect": "deny"}, base["permissions"])
            server = {"type": "local", "command": ["pa", "mcp-gateway"], "disabled": False}
            config.write_text(json.dumps(base | {"mcp": {"servers": {"demo": server}}}))
            self.assertTrue(validate_plugin(tmp)["ok"])
            for invalid in [
                {"permission": {"read": {"*.env*": "deny"}}},
                {"permissions": {}},
                {"mcp": {"demo": server}},
                {"mcp": {"servers": []}},
                {"mcp": {"servers": {"demo": server | {"enabled": True}}}},
                {"mcp": {"servers": {"demo": server | {"disabled": "false"}}}},
                {"mcp": {"servers": {"demo": server | {"command": "pa"}}}},
                {"mcp": {"servers": {"demo": {"type": "remote"}}}},
            ]:
                with self.subTest(invalid=invalid):
                    raw = json.dumps(base | invalid)
                    config.write_text(raw)
                    self.assertFalse(validate_plugin(tmp)["ok"])
                    self.assertEqual(config.read_text(), raw)

    def test_protects_builder_internal_and_sibling_platform_dirs(self) -> None:
        with self.assertRaises(ValueError):
            scaffold_plugin("server-plugin-ts", "bad-out", PLATFORM_DIR / ".opencode" / "overwrite")
        with self.assertRaises(ValueError):
            scaffold_plugin("server-plugin-ts", "bad-out", PLATFORM_DIR.parent / "codex" / "wrong")

    def test_scaffolder_rejects_template_traversal_symlinks_and_ts_guards(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            outside = Path(tmp) / "outside"
            outside.mkdir()
            link = Path(tmp) / "link"
            link.symlink_to(outside)
            with self.assertRaises(ValueError):
                scaffold_plugin("../../scripts", "bad-template", Path(tmp) / "dest")
            with self.assertRaises(ValueError):
                scaffold_plugin("server-plugin-ts", "bad-link", link)
            dest = Path(tmp) / "nested"
            dest.mkdir()
            (dest / "package.json").symlink_to(outside / "pwn.json")
            with self.assertRaises(ValueError):
                scaffold_plugin("server-plugin-ts", "bad-file-link", dest, force=True)
            self.assertFalse((outside / "pwn.json").exists())
        ts_src = (
            PLATFORM_DIR / ".opencode" / "plugins" / "opencode-plugin-builder" / "index.ts"
        ).read_text(encoding="utf-8")
        self.assertIn("ALLOWED_TOPICS.has(args.topic)", ts_src)
        self.assertIn("timeout: 60_000", ts_src)
        self.assertIn('cliArgs.push("--", args.target_dir)', ts_src)


if __name__ == "__main__":
    unittest.main()
