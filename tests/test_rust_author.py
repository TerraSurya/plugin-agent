"""Exercise the installed CLI/MCP interface against isolated source and host profiles."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
SPEC_DIR = REPO / "spec/platforms"


def read_json(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected an object in {path}")
    return data


def write_json(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def load_specs():
    return {p.stem: read_json(p) for p in sorted(SPEC_DIR.glob("*.json")) if p.stem != "schema"}


def snapshot(directory):
    """Compare paths, executable bits, JSON structures and all other bytes."""
    return {
        path.relative_to(directory): (
            path.stat().st_mode & 0o777,
            json.loads(path.read_bytes()) if path.suffix == ".json" else path.read_bytes(),
        )
        for path in directory.rglob("*") if path.is_file()
    }


class RustAuthor(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="pa author ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def pa(self, *args, cwd=None, fails=False):
        proc = subprocess.run(
            ["pa", "--json", *args], cwd=cwd or self.root, text=True,
            capture_output=True, timeout=30,
        )
        if fails:
            self.assertNotEqual(proc.returncode, 0, args)
            return proc.stderr
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        return json.loads(proc.stdout)

    def test_external_catalog_uses_only_selected_builder_checkout(self):
        source = self.root / "catalog"
        source.mkdir()
        self.pa("init", "sample", "--target", "opencode", "--license", "MIT", cwd=source)
        validator = Path(load_specs()["opencode"]["native_validator"])
        trusted = self.root / "trusted builders"
        script = trusted / validator
        script.parent.mkdir(parents=True)
        local = source / validator
        local.parent.mkdir(parents=True)
        local.write_text("from pathlib import Path\nPath('executed').touch()\n")
        args = ("catalog", "--verify", "--builders-root", str(trusted))
        self.pa(*args, cwd=source, fails=True)
        script.write_text("import sys\nsys.exit(1)\n")
        self.pa(*args, cwd=source, fails=True)
        script.write_text(
            "import sys\nfrom pathlib import Path\n"
            f"assert str(Path.cwd()) == {str(trusted)!r}\n"
            "assert '--strict' in sys.argv and (Path(sys.argv[1]) / 'opencode.json').is_file()\n"
            "print('{\"ok\":true}')\n"
        )
        self.assertTrue(self.pa(*args, cwd=source)["ok"])
        self.assertFalse((source / "executed").exists())
        self.pa("catalog", "--builders-root", str(trusted), cwd=source, fails=True)
        self.assertTrue(self.pa("catalog", "--verify", cwd=source)["ok"])
        self.assertTrue((source / "executed").exists())
        script.unlink()
        script.symlink_to(local)
        self.pa(*args, cwd=source, fails=True)

    def test_standalone_catalog_uses_descriptor_and_embedded_specs(self):
        self.pa("init", "example", "--standalone", "--target", "opencode", "--license", "MIT")
        directory = self.root / "example"
        fake = directory / "spec/platforms/opencode.json"
        fake.parent.mkdir(parents=True)
        fake.write_text("{}")
        result = self.pa("catalog", "--verify", "--builders-root", str(REPO), cwd=directory)
        self.assertTrue(result["ok"])
        validation = result["plugins"][0]["targets"]["opencode"]["validation"]
        self.assertEqual(validation["plugin"], "example")
        self.assertEqual([item["name"] for item in result["plugins"]], ["example"])

    def test_native_inventory_uses_profile_paths_and_checks_identity(self):
        profile = load_specs()["antigravity"]
        for name, app in profile["native_plugins"].items():
            package = self.root / profile["native_workspace"] / app["path"]
            package.mkdir(parents=True)
            manifest = package / profile["package"]["manifest"]
            manifest.write_text(json.dumps({"name": "mismatch"}))
            self.pa("catalog", fails=True)
            self.pa("init", name, "--target", "antigravity", fails=True)
            manifest.write_text(json.dumps({"name": name, "displayName": name,
                                            "description": "Native", "version": "1.0.0"}))
            self.assertTrue(self.pa("check", name, "--target", "antigravity")["ok"])
        listed = {entry["name"]: entry for entry in self.pa("catalog")["plugins"]}
        self.assertEqual(set(listed), set(profile["native_plugins"]))
        for name in profile["native_plugins"]:
            self.assertIn("nativePath", listed[name])

    def test_native_workspace_and_app_paths_cannot_escape_registry(self):
        for key in ("native_workspace", "path"):
            profile = read_json(REPO / "spec/platforms/antigravity.json")
            entry = profile if key == "native_workspace" else next(iter(profile["native_plugins"].values()))
            entry[key] = "../outside"
            write_json(self.root / "bad.json", profile)
            self.pa("spec", "validate", "bad.json", fails=True)

    def test_external_fixture_builds_all_targets_without_bundling_examples(self):
        source = REPO / "tests/fixtures/catalog"
        self.assertTrue(self.pa("validate-contract", "--all", cwd=source)["ok"])
        report = self.pa("catalog", "--verify", "--builders-root", REPO, cwd=source)
        self.assertTrue(report["ok"])
        self.assertEqual([p["name"] for p in report["plugins"]], ["field-notes"])
        expected = {"antigravity", "chatgpt-web", "claude-code", "codex-local", "cursor", "opencode"}
        self.assertEqual(set(report["plugins"][0]["targets"]), expected)
        output = self.root / "fixture output"
        packages = self.pa("build-all", "--output-root", output, cwd=source)["packages"]
        self.assertCountEqual([p["target"] for p in packages], expected)
        for package in packages:
            target = package["target"]
            with self.subTest(target=target):
                self.assertTrue(self.pa("check", "field-notes", "--target", target,
                                        "--strict", cwd=source)["ok"])
                skill, = Path(package["path"]).rglob("SKILL.md")
                self.assertEqual("directly in the chat" in skill.read_text(), target == "chatgpt-web")
        self.pa("build", "plugin-agent", "--target", "codex-local", "--output-root", output, cwd=REPO)
        market = read_json(output / "codex-local/.agents/plugins/marketplace.json")
        self.assertCountEqual([p["name"] for p in market["plugins"]], ["plugin-agent", "field-notes"])
        self.assertFalse((REPO / "plugins/field-notes").exists())

    def test_core_build_all_excludes_retired_meta_builder(self):
        rust = self.root / "rust"
        result = self.pa("build-all", "--output-root", rust, cwd=REPO)
        self.assertTrue(result["ok"])
        self.assertTrue(result["packages"])
        self.assertFalse((REPO / "plugins/meta-builder").exists())
        for pkg in result["packages"]:
            self.assertTrue((Path(pkg["path"]) / ".plugin-build.json").is_file())

    def test_standalone_upstreams_and_atomic_edits(self):
        source = self.root / "standalone/demo"
        args = ["init", "demo", "--output-dir", source.parent, "--target", "cursor",
                "--lang", "rust", "--risk-tier", "1"]
        for name in ("one", "two"):
            args.extend(["--upstream", json.dumps({
                "provider": "npm", "url": name, "id": name, "riskTier": 2, "runner": "npx",
            })])
        self.pa(*args)
        self.pa(*args, fails=True)
        file = source / "plugin-source.json"
        before = file.read_bytes()
        self.pa("add-target", file, "--target", "invalid", fails=True)
        self.pa("add-target", file, "--target", "cursor", fails=True)
        self.assertEqual(before, file.read_bytes())
        self.pa("add-target", file, "--target", "codex-local")
        data = read_json(file)
        self.assertEqual(data["components"][0]["platforms"], ["cursor", "codex-local"])
        self.assertEqual(len(data["upstreams"]), 2)
        self.assertEqual(data["lang"], "rust")
        self.pa("validate-contract", source)
        self.pa("check", source, "--target", "cursor")
        self.pa("build", ".", "--target", "codex-local", cwd=source)
        self.assertTrue((source / "dist/plugins/codex-local/demo/plugin.json").is_file())
        data["components"][0]["upstream"] = "missing"
        write_json(file, data)
        self.pa("validate-contract", file, fails=True)
        data.pop("components")
        write_json(file, data)
        self.pa("validate-contract", file, fails=True)

    def test_publish_lock_marker_and_rollback(self):
        self.pa("init", "demo", "--target", "codex-local")
        args = ("build", "demo", "--target", "codex-local")
        package = Path(self.pa(*args)["path"])
        self.pa(*args, fails=True)
        if sys.platform == "linux":
            import fcntl

            fd = os.open(package.parent, os.O_RDONLY)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.assertIn("lock", self.pa(*args, "--replace", fails=True))
            finally:
                os.close(fd)
        else:
            lock = package.parent / ".plugin-build.lock"
            lock.mkdir()
            self.assertIn("lock", self.pa(*args, "--replace", fails=True))
            self.assertTrue(lock.exists())
            lock.rmdir()
        old = snapshot(package)
        source = self.root / "plugins/demo/skills/demo/SKILL.md"
        source.write_text(source.read_text() + "\nUpdated\n")
        market = package.parent / ".agents/plugins/marketplace.json"
        original = market.read_bytes()
        market.write_text('{"name":"user-owned"}')
        self.pa(*args, "--replace", fails=True)
        self.assertEqual(old, snapshot(package))
        self.assertEqual(read_json(market)["name"], "user-owned")
        market.write_bytes(original)
        self.pa(*args, "--replace")
        self.assertNotEqual(old, snapshot(package))
        marker = package / ".plugin-build.json"
        marker.write_text("{}")
        self.pa(*args, "--replace", fails=True)
        self.assertEqual(marker.read_text(), "{}")

    @unittest.skipUnless(os.name == "posix", "requires symbolic links")
    def test_symlinks_are_rejected_before_writes(self):
        outside = self.root / "outside"
        outside.mkdir()
        link = self.root / "link"
        link.symlink_to(outside, target_is_directory=True)
        self.pa("init", "demo", "--target", "cursor", "--output-dir", link, fails=True)
        self.pa("init", "demo", "--target", "cursor")
        self.pa("build", "demo", "--target", "cursor", "--output-root", link, fails=True)
        source = self.root / "plugins/demo"
        (source / "files").symlink_to(outside, target_is_directory=True)
        self.pa("build", "demo", "--target", "cursor", fails=True)
        self.assertEqual(list(outside.iterdir()), [])
        alias = self.root / "alias"
        alias.symlink_to(source, target_is_directory=True)
        self.pa("add-target", alias, "--target", "opencode", fails=True)
        self.assertNotIn("opencode", read_json(source / "plugin-source.json")["targets"])

    def test_embedded_registry_and_schema_mismatch(self):
        self.assertEqual({p["id"] for p in self.pa("spec", "list")}, set(load_specs()))
        self.pa("spec", "validate")
        profile = read_json(REPO / "spec/platforms/codex-local.json")
        profile["agent_plugins_schema_version"] = "1.1.0"
        write_json(self.root / "profile.json", profile)
        self.pa("spec", "validate", "profile.json", fails=True)

    def test_installed_commands_can_author_without_a_checkout(self):
        specs = load_specs()
        for target in ("antigravity", "claude-code", "codex-local", "opencode", "cursor"):
            with self.subTest(target=target):
                profile = self.root / target
                profile.mkdir()
                path = Path(self.pa("build", "plugin-agent", "--target", target,
                                    "--output-root", self.root / "packages", cwd=REPO)["path"])
                config = read_json(path / specs[target]["package"]["mcp"])
                if target == "opencode":
                    command = config["mcp"]["servers"]["mcp"]["command"]
                else:
                    entry = config["mcpServers"]["mcp"]
                    command = [entry["command"], *entry["args"]]
                self.assertEqual(command, ["pa", "mcp-author"])
                calls = [
                    ("init", {"plugin": "demo", "targets": [target], "standalone": True, "license": "MIT"}),
                    ("validate_contract", {"target": "./demo"}),
                    ("check", {"plugin": "./demo", "target": target, "strict": True}),
                    ("get_architecture_guide", {}),
                    ("build", {"plugin": "./demo", "target": target}),
                    ("audit_platform_builder", {}),
                ]
                messages = [{"jsonrpc": "2.0", "method": "initialize", "id": 0}]
                messages.extend({"jsonrpc": "2.0", "method": "tools/call", "id": i,
                                 "params": {"name": name, "arguments": args}}
                                for i, (name, args) in enumerate(calls, 1))
                result = subprocess.run(
                    command, env={"HOME": str(profile), "PATH": os.environ["PATH"]}, cwd=profile,
                    input="".join(json.dumps(m) + "\n" for m in messages),
                    capture_output=True, text=True, check=True, timeout=20,
                )
                frames = [json.loads(line)["result"] for line in result.stdout.splitlines()]
                self.assertEqual(frames[0]["protocolVersion"], "2025-03-26")
                self.assertEqual([f["isError"] for f in frames[1:]], [False] * 5 + [True], frames)
                self.assertIn("audit-builders", frames[4]["structuredContent"]["guide"])
                self.assertTrue((profile / "dist/plugins" / target / "demo/.plugin-build.json").exists())

    def test_native_check_timeout_and_audit_inventory(self):
        self.pa("init", "sample", "--target", "opencode")
        args = ("check", "sample", "--target", "opencode")
        validator = self.root / load_specs()["opencode"]["native_validator"]
        validator.parent.mkdir(parents=True)
        validator.write_text("import time\ntime.sleep(15)\n")
        self.pa(*args)
        self.assertIn("timeout", self.pa(*args, "--native", "--timeout", "1", fails=True))
        listing = self.pa("audit-builders", "--list", cwd=REPO)
        self.assertEqual(
            [b["platform"] for b in listing["builders"]],
            ["antigravity", "codex", "opencode", "claude-code"],
        )
        self.assertTrue(all(b["builderExists"] for b in listing["builders"]))

    def test_unsafe_references_and_remote_transports_are_rejected(self):
        self.pa("init", "sample", "--target", "chatgpt-web")
        descriptor = self.root / "plugins/sample/plugin-source.json"
        data = read_json(descriptor)
        for server in ({"type": "stdio", "command": "pa"},
                       {"type": "streamable-http", "url": "http://example.org/"},
                       {"type": "streamable-http", "url": "https://user@example.org/"}):
            data["targets"]["chatgpt-web"]["mcp"] = {"test": server}
            write_json(descriptor, data)
            self.pa("check", "sample", "--target", "chatgpt-web", fails=True)
        data["targets"]["chatgpt-web"].pop("mcp")
        write_json(descriptor, data)
        skill = descriptor.parent / "skills/sample/SKILL.md"
        skill.write_text(skill.read_text() + "\n[test](%2e%2e/absent.txt)\n")
        self.pa("check", "sample", "--target", "chatgpt-web", fails=True)
