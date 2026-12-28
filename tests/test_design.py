"""Exercise the offline design checks on disposable copies of the real inputs."""
import json
from pathlib import Path
import re
import runpy
import shutil
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
CHECK = runpy.run_path(str(ROOT / "tools/check-design.py"))["check"]


class DesignTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.design = self.root / "docs/design"
        shutil.copytree(ROOT / "docs/design", self.design)
        self.links = self.design / "figcraft.connect.json"
        self.src = self.root / "crates/pa-cockpit/src"
        for src in ROOT.glob("crates/*/src"):
            shutil.copytree(src, self.root / src.relative_to(ROOT))

    def change_token(self, name, mode, **channels):
        path = self.design / "tokens.json"
        data = json.loads(path.read_text())
        token = next(t for t in data["meta"]["variables"].values() if t["name"] == name)
        token["valuesByMode"][f"{token['variableCollectionId']}/{mode}"].update(channels)
        path.write_text(json.dumps(data))

    def test_current_handoff(self):
        CHECK(self.root)

    def test_light_pill_drift(self):
        self.change_token("pill/local-fg", "mode2", b=0.4)
        with self.assertRaisesRegex(ValueError, "Light.*pill/local-fg"):
            CHECK(self.root)

    def test_backdrop_alpha_drift(self):
        self.change_token("color/backdrop", "mode1", a=1.0)
        with self.assertRaisesRegex(ValueError, "Dark.*color/backdrop"):
            CHECK(self.root)

    def test_mode_labels_cannot_be_swapped(self):
        path = self.design / "tokens.json"
        data = json.loads(path.read_text())
        modes = data["meta"]["variableCollections"]["VariableCollectionId:1"]["modes"]
        modes[0]["name"], modes[1]["name"] = modes[1]["name"], modes[0]["name"]
        path.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "invalid collection or mode"):
            CHECK(self.root)

    def test_missing_source(self):
        (self.src / "views/shell.rs").unlink()
        with self.assertRaisesRegex(ValueError, "shell.rs"):
            CHECK(self.root)

    def test_symbol_must_be_a_declaration(self):
        (self.src / "views/shell.rs").write_text("/*\nfn sidebar_rail(app)\n*/\nsidebar_rail(app);")
        with self.assertRaisesRegex(ValueError, "sidebar_rail"):
            CHECK(self.root)

    def test_missing_mapping(self):
        data = json.loads(self.links.read_text())
        data["links"] = [link for link in data["links"] if link["component"] != "ProjectRail"]
        self.links.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "ProjectRail"):
            CHECK(self.root)

    def test_orphan_svg(self):
        (self.design / "assets/icons/orphan.svg").write_text("<svg/>")
        with self.assertRaisesRegex(ValueError, "orphan.svg"):
            CHECK(self.root)

    def test_missing_svg(self):
        (self.design / "assets/icons/search.svg").unlink()
        with self.assertRaisesRegex(ValueError, "search.svg"):
            CHECK(self.root)

    def test_swapped_embeds(self):
        path = self.src / "icons.rs"
        source = path.read_text().replace("search.svg", "swap.svg")
        path.write_text(source.replace("settings.svg", "search.svg").replace("swap.svg", "settings.svg"))
        with self.assertRaisesRegex(ValueError, "SVG mismatch"):
            CHECK(self.root)

    def test_low_contrast_even_when_tokens_match(self):
        # Mutate both sources so parity alone cannot catch these regressions.
        path = self.src / "theme.rs"
        source = path.read_text()
        tokens = self.design / "tokens.json"
        original = tokens.read_bytes()
        for field, token, threshold in [
            ("fg", "color/fg", 4.5),
            ("switch_thumb", "color/switch-thumb", 3.0),
        ]:
            with self.subTest(token=token):
                tokens.write_bytes(original)
                path.write_text(re.sub(
                    rf"(?m)^    {field}: .*", f"    {field}: Color::from_rgb(0.1, 0.1, 0.1),",
                    source, count=1,
                ))
                self.change_token(token, "mode1", r=0.1, g=0.1, b=0.1)
                with self.assertRaisesRegex(ValueError, f"Dark.*{token}.*{threshold}"):
                    CHECK(self.root)
