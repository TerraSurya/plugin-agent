"""Standalone authoring, native operator delivery and strict package inventory."""
import json
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
OPERATOR = ROOT / "plugins/plugin-agent"
CORE = set("""
plan-plugin wrap-upstream create-plugin edit-plugin validate-plugin
track-setup track-plan track-review-revert add-target add-platform-spec audit-builders
install-plugin sync-and-conflicts manage-overlays doctor-updates optimize-tokens
""".split())


class OperatorTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="pa devkit ")
        self.addCleanup(tmp.cleanup)
        self.project = Path(tmp.name)

    def pa(self, *args, cwd=None, fail=False):
        result = subprocess.run(["pa", "--json", *args], cwd=cwd or self.project,
                                text=True, capture_output=True, timeout=30)
        if fail:
            self.assertNotEqual(result.returncode, 0)
            return json.loads(result.stderr)["error"]
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_standalone_and_strict(self):
        conflict = subprocess.run(["pa", "init", "hello", "--target", "cursor",
                                   "--standalone", "--output-dir", "."],
                                  cwd=self.project, capture_output=True)
        self.assertNotEqual(conflict.returncode, 0)
        self.pa("init", "hello", "--standalone", "--target", "cursor",
                "--lang", "go", "--hook-lang", "sh", "--license", "MIT")
        source = self.project / "hello"
        self.assertFalse((self.project / "plugins").exists())
        args = ("check", ".", "--target", "cursor", "--strict")
        self.assertTrue(self.pa(*args, cwd=source)["ok"])
        descriptor = source / "plugin-source.json"
        manifest = json.loads(descriptor.read_text())
        del manifest["license"]
        descriptor.write_text(json.dumps(manifest))
        self.assertIn("license", self.pa(*args, cwd=source, fail=True))
        manifest["license"] = "MIT"
        manifest["components"][-1]["riskTier"] = 1
        descriptor.write_text(json.dumps(manifest))
        self.assertIn("riskTier", self.pa(*args, cwd=source, fail=True))
        manifest["components"][-1]["riskTier"] = 2
        manifest["components"].pop(0)
        descriptor.write_text(json.dumps(manifest))
        self.assertIn("skills differ", self.pa(*args, cwd=source, fail=True))

    def test_strict_canonical_profiles(self):
        for plugin in self.pa("validate-contract", "--all", cwd=ROOT)["plugins"]:
            for target in plugin["targets"]:
                with self.subTest(plugin=plugin["plugin"], target=target):
                    report = self.pa("check", plugin["plugin"], "--target", target, "--strict", cwd=ROOT)
                    self.assertIn("strict", [item["tool"] for item in report["checks"]])

    def test_core_budget(self):
        skills = sorted(OPERATOR.glob("skills/*/SKILL.md"))
        self.assertEqual({p.parent.name for p in skills}, CORE)
        report = self.pa("budget", *skills)
        # Baseline at be04703. See docs/plugin-devkit.md for the measurement.
        self.assertLess(report["tier2_on_demand_tokens"], 3382)
        self.assertLess(report["total_active_tokens"], 3534)
        for path in skills:
            self.assertLess(self.pa("budget", path)["tier2_on_demand_tokens"], 150, path)

    def test_gateway_excludes_native_skills_across_source_and_packages(self):
        self.pa("init", "ordinary", "--target", "cursor", "--standalone")
        roots = [OPERATOR]
        for target in json.loads((OPERATOR / "plugin-source.json").read_text())["targets"]:
            self.pa("build", OPERATOR, "--target", target)
            package = self.project / "dist/plugins" / target / "plugin-agent"
            files = list(package.rglob("SKILL.md"))
            self.assertEqual({f.parent.name for f in files}, CORE)
            self.assertEqual(len(files), len(CORE))
            for config in package.rglob("*.json"):
                self.assertNotIn("mcp-gateway", config.read_text())
            roots.append(package)
        for root in roots:
            calls = [("load_skill", {"skill_id": name}) for name in sorted(CORE)]
            calls += [("read_skill_resource", {"skill_id": "plan-plugin", "path": "references/workflow.md"}),
                      ("load_skill", {"skill_id": "ordinary"}),
                      ("search_skills", {"query": "ordinary " + " ".join(sorted(CORE))})]
            frames = [dict(jsonrpc="2.0", id=i, method="tools/call",
                           params=dict(name=name, arguments=args))
                      for i, (name, args) in enumerate(calls)]
            command = ["pa", "mcp-gateway", "--root", root, "--root", self.project / "ordinary"]
            proc = subprocess.run(command, input="".join(json.dumps(f) + "\n" for f in frames),
                                  text=True, capture_output=True, timeout=15, check=True)
            results = [json.loads(line)["result"] for line in proc.stdout.splitlines()]
            self.assertEqual([r["isError"] for r in results[:-1]], [True] * (len(CORE) + 1) + [False], root)
            self.assertEqual(results[-1]["structuredContent"]["selected"], ["ordinary"], root)

    def test_docs_local_links(self):
        for name in ("plugin-devkit.md", "README.md"):
            path = ROOT / "docs" / name
            for href in re.findall(r"\]\(([^)]+)\)", path.read_text()):
                if not href.startswith("https://"):
                    self.assertTrue((path.parent / href.split("#")[0]).exists(), href)
