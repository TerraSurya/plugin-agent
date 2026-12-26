import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import venv


PLUGIN = Path(__file__).resolve().parents[1]


class LauncherTests(unittest.TestCase):
    def test_both_launchers_only_use_the_reviewed_plugin_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            plugin = root / "plugin"
            shutil.copytree(PLUGIN, plugin, ignore=shutil.ignore_patterns("__pycache__"))
            (plugin / "server/zotero_cite_mcp.py").write_text("print('core fixture')\n")
            home = root / "home"
            bin_dir = home / ".local/bin"
            bin_dir.mkdir(parents=True)
            for name in ("zotero-mcp", "uv", "uvx"):
                binary = bin_dir / name
                binary.write_text("#!/bin/sh\nprintf 'unexpected global command\\n'\n")
                binary.chmod(0o755)
            data = root / "plugin data"
            environment = {"HOME": str(home), "PATH": f"{bin_dir}:/usr/bin:/bin", "ZOTERO_LOCAL": "true"}
            launchers = {"cite": "core fixture", "zotero": "zotero fixture"}

            def run_launcher(name):
                return subprocess.run(
                    ["/bin/sh", str(plugin / f"scripts/run-{name}-mcp.sh"), str(data)],
                    env=environment, capture_output=True, text=True, timeout=10,
                )

            for name in launchers:
                with self.subTest(launcher=name, installed=False):
                    child = run_launcher(name)
                    self.assertNotEqual(child.returncode, 0)
                    self.assertEqual(child.stdout, "")
                    self.assertIn("Install the pinned Zotero Cite runtime", child.stderr)

            runtime = data / "zotero-runtime"
            venv.EnvBuilder(with_pip=False, symlinks=True).create(runtime)
            site = runtime / "lib" / f"python{sys.version_info.major}.{sys.version_info.minor}" / "site-packages"
            package = site / "zotero_mcp"
            package.mkdir()
            (package / "__main__.py").write_text("import sys\nassert sys.argv[1:] == ['serve']\nprint('zotero fixture')\n")
            pin = (plugin / "requirements-runtime.txt").read_text().strip().split("==", 1)[1]
            for version in ("0.0.1", pin):
                metadata = site / f"zotero_mcp_server-{version}.dist-info"
                metadata.mkdir()
                (metadata / "METADATA").write_text(f"Name: zotero-mcp-server\nVersion: {version}\n")
                for name, output in launchers.items():
                    with self.subTest(launcher=name, version=version):
                        child = run_launcher(name)
                        if version == pin:
                            self.assertEqual(child.returncode, 0, child.stderr)
                            self.assertEqual(child.stdout.strip(), output)
                        else:
                            self.assertNotEqual(child.returncode, 0)
                            self.assertEqual(child.stdout, "")
                            self.assertIn(version, child.stderr)
                shutil.rmtree(metadata)
