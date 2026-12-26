import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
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
        cargo_lock.write_text('[[package]]\nname = "pa-core"\nversion = "1.2.3"\n')
        self.assertEqual(self.verify_ref("refs/tags/v1.2.3").returncode, 0)
        cargo_lock.write_text('[[package]]\nname = "pa-core"\nversion = "0.1.0"\n')
        lock_mismatch = self.verify_ref("refs/tags/v1.2.3")
        self.assertNotEqual(lock_mismatch.returncode, 0)
        self.assertIn("Cargo.lock", lock_mismatch.stderr)
        cargo_lock.write_text('[[package]]\nname = "pa-core"\nversion = "1.2.3"\n')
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

    def test_archives_preserve_hidden_marketplace_and_script_mode(self):
        staging = self.root / "package staging"
        destination = self.root / "release assets"
        marketplace = staging / "codex-local/.agents/plugins/marketplace.json"
        marketplace.parent.mkdir(parents=True)
        marketplace.write_text('{"plugins": []}\n')
        launcher = staging / "opencode/demo/scripts/start.sh"
        launcher.parent.mkdir(parents=True)
        launcher.write_text("#!/bin/sh\nexit 0\n")
        launcher.chmod(0o755)

        subprocess.run(["bash", TOOLS / "package-release.sh", staging, destination],
                       cwd=self.root, check=True, timeout=10)
        self.assertEqual((destination / "COMMIT_SHA").read_text().strip(), self.git("rev-parse", "HEAD"))
        for target, member in (("codex-local", marketplace), ("opencode", launcher)):
            with tarfile.open(destination / f"plugin-agent-{target}.tar.gz") as archive:
                item = archive.getmember(member.relative_to(staging).as_posix())
                self.assertEqual(item.mode, os.stat(member).st_mode & 0o777)
                with archive.extractfile(item) as archived:
                    self.assertEqual(archived.read(), member.read_bytes())
        subprocess.run(["sha256sum", "--check", "SHA256SUMS"], cwd=destination,
                       check=True, capture_output=True, timeout=10)
