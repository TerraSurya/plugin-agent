import io
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import tarfile
import tempfile
import textwrap
import unittest


TOOLS = Path(__file__).resolve().parents[1] / "tools"


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git("init", "--initial-branch=main", "-q")
        self.git("config", "user.name", "Release Test")
        self.git("config", "user.email", "release-test@example.invalid")
        self.git("commit", "--allow-empty", "-qm", "main commit")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

    def verify_ref(self, ref):
        return subprocess.run(["bash", TOOLS / "check-release-ref.sh", ref], cwd=self.root,
                              capture_output=True, text=True, timeout=10)

    def test_workflows_pin_third_party_actions_to_full_sha(self):
        workflows = sorted(p for p in (TOOLS.parent / ".github/workflows").iterdir()
                           if p.suffix in {".yml", ".yaml"})
        self.assertTrue(workflows)
        # Inspect step actions and job-level reusable workflows, including quoted refs.
        uses = re.compile(r"""(?:^\s*(?:-\s*)?|[{,]\s*)["']?uses["']?\s*:\s*["']?([^\s"',}]+)""")
        for path in workflows:
            for number, line in enumerate(path.read_text().splitlines(), 1):
                if line.lstrip().startswith("#"):
                    continue
                for ref in uses.findall(line):
                    if ref.startswith("./"):
                        continue
                    with self.subTest(workflow=path.name, line=number):
                        self.assertRegex(ref, r"^[^@]+@[0-9a-fA-F]{40}$", ref)

    def test_release_prep_dispatch_requires_current_merge(self):
        workflow = (TOOLS.parent / ".github/workflows/release-preview.yml").read_text()
        # Use the actual inline shell with a fake gh. Never dispatch a workflow in tests.
        script = workflow.split("        run: |\n", 1)[1]
        sha = "a" * 40
        mock = self.root / "gh"
        mock.write_text(
            '#!/bin/sh\n'
            'if [ "$1" = api ]; then echo "$MAIN_SHA"; else echo "$*"; fi\n'
        )
        mock.chmod(0o755)
        for branch, main, code, dispatch in [
            ("chore/release-v1.2.3", sha, 0, True),
            ("chore/release-v1.2.3", "b" * 40, 1, False),
            ("chore/release-v1.2.3-rc1", sha, 0, False),
            ("chore/release-v1.02.3", sha, 0, False),
            ("feat/other", sha, 0, False),
        ]:
            with self.subTest(branch=branch, main=main):
                env = dict(PATH=str(self.root), GITHUB_REPOSITORY="example/test",
                           GITHUB_HEAD_REF=branch, MERGED_SHA=sha, MAIN_SHA=main)
                result = subprocess.run(["/bin/bash", "-ec", script], cwd=self.root, env=env,
                                        text=True, capture_output=True, timeout=10)
                self.assertEqual(result.returncode, code, result.stderr)
                expected = f"workflow run release.yml -R example/test --ref main -f expected_sha={sha}"
                self.assertEqual(result.stdout.strip(), expected if dispatch else "")

    def test_preview_rejects_stale_sha_and_wrong_branch(self):
        workflow = (TOOLS.parent / ".github/workflows/release.yml").read_text()
        step = workflow.split("          EXPECTED_SHA:", 1)[1].split("        run: |\n", 1)[1]
        script = textwrap.dedent(step.split("\n\n", 1)[0])
        for ref, expected, ok in [
            ("refs/heads/main", "a" * 40, True),
            ("refs/heads/main", "", True),
            ("refs/heads/main", "b" * 40, False),
            ("refs/heads/topic", "a" * 40, False),
        ]:
            with self.subTest(ref=ref, expected=expected):
                env = dict(os.environ, GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF=ref,
                           EXPECTED_SHA=expected, GITHUB_SHA="a" * 40)
                result = subprocess.run(["bash", "-ec", script], cwd=TOOLS.parent, env=env,
                                        text=True, capture_output=True, timeout=10)
                self.assertEqual(result.returncode == 0, ok, result.stderr)

    @staticmethod
    def workspace_members():
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"],
            cwd=TOOLS.parent, text=True, timeout=30,
        ))
        return {p["name"] for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}

    def test_check_release_ref_covers_all_workspace_crates(self):
        members = self.workspace_members()
        self.assertTrue(members)
        ref = "refs/tags/v1.2.3"
        self.git("tag", "v1.2.3")
        (self.root / ".github").mkdir()
        (self.root / ".github/release-policy").write_text("source-redistribution-approved=true\n")
        (self.root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n')
        lock = self.root / "Cargo.lock"
        self.assertNotEqual(self.verify_ref(ref).returncode, 0)
        self.write_lock(members)
        self.assertEqual(self.verify_ref(ref).returncode, 0)
        for member in sorted(members):
            with self.subTest(crate=member):
                self.write_lock(members - {member})
                self.assertNotEqual(self.verify_ref(ref).returncode, 0)
                with lock.open("a") as out:
                    out.write(f'[[package]]\nname = "{member}"\nversion = "1.2.2"\n')
                mismatch = self.verify_ref(ref)
                self.assertNotEqual(mismatch.returncode, 0)
                self.assertIn(member, mismatch.stderr)

    def write_lock(self, names):
        (self.root / "Cargo.lock").write_text("".join(
            f'[[package]]\nname = "{name}"\nversion = "1.2.3"\n\n' for name in sorted(names)
        ))

    def test_tag_checks_format_main_ancestry_and_redistribution(self):
        self.git("tag", "v1.2.3")
        self.git("tag", "v1.2.3-preview")
        policy = self.root / ".github/release-policy"
        policy.parent.mkdir()
        policy.write_text("source-redistribution-approved=false\n")
        self.assertEqual(self.verify_ref("refs/heads/main").returncode, 0)
        self.assertNotEqual(self.verify_ref("refs/heads/topic").returncode, 0)
        blocked = self.verify_ref("refs/tags/v1.2.3")
        self.assertNotEqual(blocked.returncode, 0)
        self.assertIn("redistribution", blocked.stderr)
        policy.write_text("source-redistribution-approved=true\n")
        cargo_toml = self.root / "Cargo.toml"
        cargo_toml.write_text('[workspace.package]\nversion = "1.2.3" # inline comment\n')
        cargo_lock = self.root / "Cargo.lock"
        self.write_lock(self.workspace_members())
        self.assertEqual(self.verify_ref("refs/tags/v1.2.3").returncode, 0)
        cargo_lock.write_text('[[package]]\nname = "pa-core"\nversion = "0.1.0"\n')
        lock_mismatch = self.verify_ref("refs/tags/v1.2.3")
        self.assertNotEqual(lock_mismatch.returncode, 0)
        self.assertIn("Cargo.lock", lock_mismatch.stderr)
        self.write_lock(self.workspace_members())
        self.git("tag", "v1.2.5")
        mismatch = self.verify_ref("refs/tags/v1.2.5")
        self.assertNotEqual(mismatch.returncode, 0)
        self.assertIn("Cargo.toml", mismatch.stderr)
        self.assertNotEqual(self.verify_ref("refs/tags/v1.2.3-preview").returncode, 0)
        self.git("checkout", "-qb", "topic")
        self.git("commit", "--allow-empty", "-qm", "unmerged commit")
        self.git("tag", "v1.2.4")
        off_main = self.verify_ref("refs/tags/v1.2.4")
        self.assertNotEqual(off_main.returncode, 0)
        self.assertIn("origin/main", off_main.stderr)

    def test_check_release_ref_requires_single_non_empty_arg(self):
        missing = subprocess.run(["bash", TOOLS / "check-release-ref.sh"], cwd=self.root,
                                 capture_output=True, text=True, timeout=10)
        self.assertNotEqual(missing.returncode, 0)
        self.assertIn("Usage:", missing.stderr)
        extra = subprocess.run(["bash", TOOLS / "check-release-ref.sh", "a", "b"], cwd=self.root,
                               capture_output=True, text=True, timeout=10)
        self.assertNotEqual(extra.returncode, 0)
        self.assertIn("Usage:", extra.stderr)

    def stage_core(self, staging):
        for target in ("antigravity", "claude-code", "codex-local", "cursor", "opencode"):
            directory = staging / target / "plugin-agent"
            directory.mkdir(parents=True)
            (directory / ".plugin-build.json").write_text(json.dumps({
                "plugin": "plugin-agent", "target": target,
            }))
        marketplace = staging / "codex-local/.agents/plugins/marketplace.json"
        marketplace.parent.mkdir(parents=True)
        marketplace.write_text(json.dumps({"plugins": [
            {"name": "plugin-agent", "source": {"path": "./plugin-agent"}},
        ]}))
        return marketplace

    def test_rejects_mixed_or_incomplete_core_packages(self):
        for case in ("wrapper", "marketplace", "missing", "link", "identity", "target"):
            with self.subTest(case=case):
                staging = self.root / case
                index = self.stage_core(staging)
                package = staging / "cursor/plugin-agent"
                if case == "wrapper":
                    (staging / "antigravity/other").mkdir()
                elif case == "marketplace":
                    data = json.loads(index.read_text())
                    data["plugins"].append({"name": "other", "source": {"path": "./other"}})
                    index.write_text(json.dumps(data))
                elif case == "missing":
                    (staging / "opencode").rename(self.root / "removed")
                elif case == "link":
                    (package / "link").symlink_to(index)
                elif case == "identity":
                    (package / ".plugin-build.json").write_text('{"target":"cursor","plugin":"other"}')
                else:
                    (staging / "unsupported").mkdir()
                result = subprocess.run(
                    ["bash", TOOLS / "package-release.sh", staging, self.root / "out"],
                    cwd=self.root, capture_output=True, text=True, timeout=10,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Invalid core package inventory", result.stderr)
                self.assertFalse((self.root / "out").exists())

    def test_archives_preserve_hidden_marketplace_and_script_mode(self):
        staging = self.root / "package staging"
        destination = self.root / "release assets"
        marketplace = self.stage_core(staging)
        launcher = staging / "opencode/plugin-agent/scripts/start.sh"
        launcher.parent.mkdir(parents=True)
        launcher.write_text("#!/bin/sh\nexit 0\n")
        launcher.chmod(0o755)

        subprocess.run(["bash", TOOLS / "package-release.sh", staging, destination],
                       cwd=self.root, check=True, timeout=10)
        self.assertEqual((destination / "COMMIT_SHA").read_text().strip(), self.git("rev-parse", "HEAD"))
        for target, member in (("codex-local", marketplace), ("opencode", launcher)):
            with tarfile.open(destination / f"plugin-agent-{target}.tar.gz") as archive:
                item = archive.getmember(member.relative_to(staging).as_posix())
                raw_mode = os.stat(member).st_mode & 0o777
                expected_mode = (raw_mode | 0o644) & ~0o022
                if raw_mode & 0o111:
                    expected_mode |= 0o111
                self.assertEqual(item.mode, expected_mode)
                with archive.extractfile(item) as archived:
                    self.assertEqual(archived.read(), member.read_bytes())
        subprocess.run(["sha256sum", "--check", "SHA256SUMS"], cwd=destination,
                       check=True, capture_output=True, timeout=10)

    def test_linux_notices_cover_nested_and_missing_license_files(self):
        write = runpy.run_path(str(TOOLS / "linux-notices.py"))["write_notices"]
        package = {"manifest_path": str(self.root / "Cargo.toml"), "license": "MIT"}
        nested = self.root / "src/layout/DRUID_LICENSE"
        nested.parent.mkdir(parents=True)
        nested.write_text("Nested attribution")
        with self.assertRaisesRegex(SystemExit, "missing license text"):
            write(io.StringIO(), package, "unknown 1.0.0", False)
        output = io.StringIO()
        write(output, package, "vsimd 0.8.0", False)
        self.assertIn("Nested attribution", output.getvalue())
        self.assertIn("Copyright (c) 2021 Nugine", output.getvalue())
        with self.assertRaisesRegex(SystemExit, "missing license text"):
            write(io.StringIO(), package, "vsimd 0.9.0", False)

    def linux_fixture(self):
        # Exercise real offline metadata with a minimal locked workspace.
        modules = ("pa-cli", "pa-cockpit")
        (self.root / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["pa-cli", "pa-cockpit"]\nresolver = "2"\n'
        )
        for name in modules:
            module = self.root / name
            (module / "src").mkdir(parents=True)
            (module / "src/main.rs").write_text("fn main() {}\n")
            (module / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "1.2.3"\nedition = "2021"\n'
            )
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root,
                       capture_output=True, check=True, timeout=15)
        (self.root / "tools").mkdir()
        (self.root / "tools/linux-notices.py").write_bytes((TOOLS / "linux-notices.py").read_bytes())
        for name in ("LICENSE-MIT", "LICENSE-APACHE"):
            (self.root / name).write_bytes((TOOLS.parent / name).read_bytes())
        self.binaries = self.root / "release builds"
        self.binaries.mkdir()
        for name in ("pa", "pa-cockpit"):
            binary = self.binaries / name
            binary.write_text(f'#!/bin/sh\ntest "$1" = --version && echo "{name} 1.2.3"\n')
            binary.chmod(0o755)
        self.stage_core(self.root / "plugins")
        self.plugin = self.root / "plugins/cursor/plugin-agent/.cursor/mcp.json"
        self.plugin.parent.mkdir(parents=True)
        self.plugin.write_text("{}\n")

    def package_linux(self, destination):
        return subprocess.run(
            ["bash", TOOLS / "package-release.sh", "plugins", destination, self.binaries],
            cwd=self.root, capture_output=True, text=True, timeout=20,
        )

    def test_linux_tarballs_are_separate_complete_and_repeatable(self):
        self.linux_fixture()
        first = self.root / "release assets"
        repeat = self.root / "repeat"
        for out in (first, repeat):
            result = self.package_linux(out)
            self.assertEqual(result.returncode, 0, result.stderr)
            os.utime(self.plugin, (12345, 12345))
            subprocess.run(["sha256sum", "--check", "--strict", "SHA256SUMS"], cwd=out,
                           check=True, capture_output=True, timeout=10)
        self.assertEqual((first / "SHA256SUMS").read_bytes(), (repeat / "SHA256SUMS").read_bytes())
        self.assertEqual((first / "COMMIT_SHA").read_text().strip(), self.git("rev-parse", "HEAD"))
        manifest = {line.split("  ")[1] for line in (first / "SHA256SUMS").read_text().splitlines()}
        expected = {"COMMIT_SHA"}
        expected.update(f"plugin-agent-{target}.tar.gz" for target in
                        ("antigravity", "claude-code", "codex-local", "cursor", "opencode"))
        for name in ("pa", "pa-cockpit"):
            folder = f"{name}-v1.2.3-linux-x86_64"
            expected.add(folder + ".tar.gz")
            with tarfile.open(first / (folder + ".tar.gz")) as archive:
                files = {m.name for m in archive if m.isfile()}
                self.assertEqual(files, {f"{folder}/{f}" for f in
                                         (name, "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY.txt")})
                self.assertEqual(archive.getmember(f"{folder}/{name}").mode, 0o755)
                self.assertEqual(archive.extractfile(f"{folder}/{name}").read(),
                                 (self.binaries / name).read_bytes())
        self.assertEqual(manifest, expected)
        self.assertNotEqual(self.package_linux(first).returncode, 0)

    def test_linux_release_rejects_missing_nonexecutable_or_wrong_version(self):
        self.linux_fixture()
        binary = self.binaries / "pa-cockpit"
        binary.chmod(0o644)
        self.assertNotEqual(self.package_linux("nonexecutable").returncode, 0)
        binary.write_text('#!/bin/sh\necho "pa-cockpit 0.0.1"\n')
        binary.chmod(0o755)
        self.assertNotEqual(self.package_linux("wrong-version").returncode, 0)
        binary.unlink()
        self.assertNotEqual(self.package_linux("missing").returncode, 0)
