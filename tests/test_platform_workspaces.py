"""Exercise native workspace discovery and scaffolding in a disposable checkout."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
TEMPLATES = {
    "antigravity": "minimal-skill",
    "claude-code": "standard-plugin",
    "codex-local": "portable-chatgpt-codex-plugin",
    "opencode": "server-plugin-ts",
}


class PlatformWorkspaces(unittest.TestCase):
    def test_registered_paths_and_default_destinations(self):
        profiles = json.loads(subprocess.check_output(["pa", "spec", "list"], cwd=ROOT))
        with tempfile.TemporaryDirectory(prefix="native workspace ") as temp:
            checkout = Path(temp).resolve()
            for profile in profiles:
                target = profile["id"]
                if target not in TEMPLATES:
                    continue
                with self.subTest(target=target):
                    workspace = Path("platforms") / profile["target"]["id"]
                    self.assertEqual(Path(profile["native_workspace"]), workspace)
                    validator = Path(profile["native_validator"])
                    self.assertTrue(validator.is_relative_to(workspace))
                    builder = validator.parents[1]
                    shutil.copytree(ROOT / builder, checkout / builder,
                                    ignore=shutil.ignore_patterns("__pycache__", "node_modules"))
                    result = subprocess.run(
                        ["pa", "scaffold-native", "workspace-test", "--target", target,
                         "--template", TEMPLATES[target]], cwd=checkout,
                        capture_output=True, text=True, timeout=30,
                    )
                    self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
                    self.assertTrue((checkout / workspace / "workspace-test").is_dir())
                    self.assertFalse((checkout / workspace.name).exists())
                    script = checkout / validator.with_name("scaffold_plugin.py")
                    for dest in (checkout / ".agents/blocked", checkout / "platforms",
                                 checkout / workspace / "tests/blocked"):
                        result = subprocess.run(
                            [sys.executable, str(script), "--name", "blocked", "--template",
                             TEMPLATES[target], "--target-dir", str(dest), "--force"],
                            cwd=checkout, capture_output=True, text=True, timeout=15,
                        )
                        self.assertNotEqual(result.returncode, 0, dest)
                        self.assertIn("Refusing", result.stderr + result.stdout)
                        self.assertFalse((dest / profile["package"]["manifest"]).exists())
            self.assertEqual({p.name for p in (checkout / "platforms").iterdir()},
                             {"antigravity", "claude-code", "codex", "opencode"})

    def test_installed_codex_builder_recognizes_checkout(self):
        builder = Path("platforms/codex/.agents/plugins/codex-plugin-builder")
        with tempfile.TemporaryDirectory() as temp:
            checkout = Path(temp).resolve() / "repo"
            installed = Path(temp) / "cache/codex-plugin-builder/1.0.0"
            shutil.copytree(ROOT / builder, installed)
            (checkout / builder).mkdir(parents=True)
            shutil.copyfile(installed / "plugin.json", checkout / builder / "plugin.json")
            command = [
                sys.executable, str(installed / "scripts/scaffold_plugin.py"),
                "--template", TEMPLATES["codex-local"], "--name", "sample", "--force",
                "--target-dir",
            ]
            for path in (".agents/sample", "platforms/antigravity/sample"):
                dest = checkout / path
                result = subprocess.run([*command, str(dest)], capture_output=True,
                                        text=True, timeout=15)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Refusing", result.stderr + result.stdout)
                self.assertFalse(dest.exists())
            safe = checkout / "platforms/codex/sample"
            subprocess.run([*command, str(safe)], check=True, capture_output=True, timeout=15)
            self.assertTrue((safe / "plugin.json").is_file())
