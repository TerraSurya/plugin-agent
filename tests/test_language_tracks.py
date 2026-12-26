"""Exercise the real CLI and emitted starters in disposable projects."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import unittest


PROFILES = Path(__file__).resolve().parents[1] / "spec" / "languages"


class LanguageTracks(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="pa track ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.runtime = self.root / ".plugin-agent"
        self.authoring = self.runtime / "authoring"

    def pa(self, *args, fails=False):
        result = subprocess.run(["pa", "--json", *args], cwd=self.root,
                                text=True, capture_output=True, timeout=90)
        if fails:
            self.assertNotEqual(result.returncode, 0, args)
            return result.stderr
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def git(self, *args):
        return subprocess.check_output(["git", "-c", "user.name=Tester",
                                        "-c", "user.email=test@example.invalid", *args],
                                       cwd=self.root)

    def test_starters(self):
        for language in ("sh", "python", "typescript", "rust", "go", "java"):
            with self.subTest(language=language):
                profile = tomllib.loads((PROFILES / f"{language}.toml").read_text())
                self.pa("init", language, "--lang", language, "--target", "cursor",
                        "--license", "MIT")
                source = self.root / "plugins" / language
                manifest = json.loads((source / "plugin-source.json").read_text())
                self.assertEqual({c["kind"]: c["riskTier"] for c in manifest["components"][1:]},
                                 profile["riskTier"])
                self.pa("check", language, "--target", "cursor")
                items = self.pa("index", source)["components"]
                self.assertEqual(len({item["id"] for item in items}), 4)
                self.assertEqual(sum(item["kind"] == "skill" for item in items), 1)
                # Build before review so a compiler failure reports toolchain diagnostics.
                work = self.root / language
                shutil.copytree(source / "files" / "starters" / language, work)
                env = dict(os.environ, CARGO_NET_OFFLINE="true", GOWORK="off")
                env.pop("CARGO_TARGET_DIR", None)

                def invoke(command, data=""):
                    p = subprocess.run(command, input=data, cwd=work, env=env,
                                       capture_output=True, text=True, timeout=90)
                    self.assertEqual(p.returncode, 0, p.stderr)
                    return p.stdout.strip()

                invoke(profile["build"])
                self.pa("track", "setup")
                self.pa("track", "new", language, "--plugin", language)
                self.pa("track", "approve", language)
                self.pa("track", "start", language)
                self.assertEqual(self.pa("track", "review", language)["review"]["language_checks"], [language])

                run = profile["run"]
                self.assertEqual(invoke([*run, "cli"]), "starter")
                self.assertEqual(json.loads(invoke([*run, "hook"], '{"event":"example"}')),
                                 {"continue": True})
                requests = [{"method": "initialize", "id": 0},
                            {"method": "notifications/initialized"},
                            {"method": "tools/list", "id": "list"},
                            {"method": "ping", "id": 2},
                            {"method": "unknown", "id": 3}]
                data = "".join(json.dumps(dict(m, jsonrpc="2.0")) + "\n" for m in requests)
                responses = [json.loads(line) for line in invoke([*run, "mcp"], data).splitlines()]
                self.assertEqual([r["id"] for r in responses], [0, "list", 2, 3])
                self.assertEqual(responses[0]["result"]["protocolVersion"], "2025-03-26")
                self.assertEqual(responses[1]["result"]["tools"], [])
                self.assertEqual(responses[2]["result"], {})
                self.assertEqual(responses[3]["error"]["code"], -32601)

    def test_typescript_review_parses_without_running_source_or_project_checker(self):
        self.pa("init", "demo", "--target", "cursor", "--license", "MIT", "--cli-lang", "typescript")
        starter = self.root / "plugins/demo/files/starters/typescript"
        self.pa("track", "setup")
        self.pa("track", "new", "syntax")
        self.pa("track", "approve", "syntax")
        self.pa("track", "start", "syntax")
        (starter / "check.cjs").write_text("process.exit(0)")
        (starter / "main.mts").write_text("const invalid: = ;")
        self.assertIn("typescript check failed", self.pa("track", "review", fails=True))
        (starter / "check.cjs").write_text("process.exit(1)")
        (starter / "main.mts").write_text('throw new Error("should never run")')
        self.assertEqual(self.pa("track", "review")["stage"], "Verified")

        # Fail a second review without changing any source bytes.
        command = [shutil.which("pa"), "track", "review", "syntax"]
        failed = subprocess.run(command, cwd=self.root, env=dict(os.environ, PATH=str(self.root)),
                                capture_output=True, text=True, timeout=15)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("node unavailable", failed.stderr)
        row = self.pa("track", "status")["active"][0]
        self.assertFalse(row["build_ready"])
        self.assertEqual(row["stage"], "Implementing")
        self.assertEqual(self.pa("track", "review")["stage"], "Verified")

    def test_review_guards_and_readiness(self):
        self.pa("init", "demo", "--target", "cursor", "--mcp-lang", "go",
                "--hook-lang", "sh", "--cli-lang", "python")
        source = self.root / "plugins/demo"
        descriptor = source / "plugin-source.json"
        self.assertFalse(self.runtime.exists())
        self.pa("track", "new", "example", fails=True)
        self.pa("track", "setup")
        product = self.authoring / "product.md"
        product.write_text("keep this")
        self.pa("track", "setup")
        self.assertEqual(product.read_text(), "keep this")
        draft = self.pa("track", "new", "example", "--plugin", "demo")
        self.assertEqual(draft["stage"], "Draft")
        self.pa("track", "new", "example", fails=True)
        self.pa("track", "start", "example", fails=True)
        self.pa("track", "review", "example", fails=True)
        self.assertEqual(self.pa("track", "approve", "example")["stage"], "Approved")
        self.assertEqual(self.pa("track", "start", "example")["stage"], "Implementing")
        self.assertIn("license", self.pa("track", "review", fails=True))
        manifest = json.loads(descriptor.read_text())
        manifest["license"] = "MIT"
        manifest["components"][-1]["riskTier"] = 1
        descriptor.write_text(json.dumps(manifest))
        self.assertIn("riskTier", self.pa("track", "review", fails=True))
        manifest["components"][-1]["riskTier"] = 2
        descriptor.write_text(json.dumps(manifest))
        notes = source / "notes"
        for private in ["token = " + "z" * 24, "/" + "home/example/plugin"]:
            notes.write_text(private)
            error = self.pa("track", "review", fails=True)
            self.assertIn("secret", error)
            self.assertNotIn(private, error)
        notes.write_text("public")
        hook = source / "files/starters/sh/main.sh"
        script = hook.read_text()
        hook.write_text("if then")
        self.assertIn("sh check failed", self.pa("track", "review", fails=True))
        self.assertEqual(self.pa("track", "status")["active"][0]["stage"], "Implementing")
        hook.write_text(script)
        result = self.pa("track", "review")
        self.assertEqual(result["stage"], "Verified")
        self.assertEqual(result["review"]["language_checks"], ["go", "python", "sh"])
        self.assertTrue(self.pa("track", "status")["completed"][0]["build_ready"])
        notes.write_text("changed")
        self.assertFalse(self.pa("track", "status")["completed"][0]["build_ready"])
        self.assertEqual(self.pa("track", "review", "example")["stage"], "Verified")

    def test_revert_preview_preserves_runtime_and_git(self):
        self.git("init", "-q")
        self.runtime.mkdir()
        config = self.runtime / "manifest.toml"
        lock = self.runtime / "lock.json"
        config.write_text("version = 1")
        lock.write_text("{}")
        self.git("add", ".plugin-agent")
        self.git("commit", "-qm", "initial")
        self.pa("track", "setup")
        self.pa("track", "new", "safe")
        (self.root / "committed").touch()
        self.git("add", "committed")
        self.git("commit", "-qm", "phase one")
        self.pa("track", "approve", "safe")
        self.pa("track", "start", "safe")
        (self.root / "staged").touch()
        self.git("add", "staged")
        (self.root / "other").touch()
        overlay = self.root / ".git/info/plugin-agent-overlay.json"
        overlay.write_text("{}")
        exclude = overlay.with_name("exclude")
        exclude.write_text("# BEGIN plugin-agent local overlay (managed)\n")
        paths = [config, lock, overlay, exclude, self.root / ".git/index"]
        before = [(p.read_bytes(), p.stat().st_mtime_ns) for p in paths]
        report = self.pa("track", "revert", "safe")
        self.assertTrue(report["dry_run"])
        self.assertFalse(report["safe"])
        self.assertIn("local overlay present", report["warnings"])
        self.assertIn(".plugin-agent/lock.json", report["warnings"])
        self.assertEqual(report["paths"], ["committed", "other", "staged"])
        phase = self.pa("track", "revert", "safe", "--phase", "3", "--dry-run")
        self.assertEqual(phase["paths"], ["other", "staged"])
        for n in ["0", "4"]:
            self.pa("track", "revert", "safe", "--phase", n, fails=True)
        self.assertEqual(before, [(p.read_bytes(), p.stat().st_mtime_ns) for p in paths])

    def test_private_state_paths(self):
        self.pa("track", "setup")
        self.pa("track", "new", "../other", fails=True)
        self.pa("track", "new", "safe", "--plugin", "../other", fails=True)
        self.pa("track", "new", "safe")
        self.pa("track", "revert", "safe", fails=True)
        state = self.authoring / "tracks/safe/state.json"
        lock = self.runtime / "lock.json"
        state.rename(lock)
        before = lock.read_bytes()
        state.symlink_to(lock)
        self.pa("track", "approve", "safe", fails=True)
        self.assertEqual(lock.read_bytes(), before)
        self.authoring.rename(self.runtime / "old")
        self.authoring.symlink_to(self.root)
        self.pa("track", "setup", fails=True)
        self.assertFalse((self.root / "product.md").exists())

    def test_pinned_inspect(self):
        for provider, target, version in [
                ("go", "example.org/test@v1.2.0", "v1.2.0"),
                ("java", "org.example:demo:1.2", "1.2")]:
            result = self.pa("inspect", "--provider", provider, target)
            self.assertEqual(result["version"], version)
            self.assertEqual(result["provider"], provider)
