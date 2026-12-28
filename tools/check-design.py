"""Check the Cockpit handoff offline using only the Python standard library."""
from collections import Counter
import json
from pathlib import Path
import re
import sys
from zipfile import BadZipFile, ZipFile


# These design references have no corresponding runtime field.
DESIGN_ONLY = {
    "color/fg-subtle", "status/tier0", "status/conflict", "status/over-budget",
    "status/diff-add", "status/diff-del",
}


def token_name(field):
    if field == "fg_subtle":
        return "color/fg-subtle-aa"  # The old fg-subtle is design-only.
    if field in ("tier1_amber", "tier2_red"):
        return "status/" + field.split("_")[0]
    if field.startswith("cat_"):
        return "category/" + field[4:]
    return "color/" + field.replace("_", "-")


def parse_color(expr):
    """Accept only the literal Iced colors used in theme.rs, never evaluate Rust."""
    if expr == "Color::WHITE":
        return (1, 1, 1, 1)
    rgb = re.fullmatch(r"Color::from_rgb(8?)\(([^()]*)\)", expr)
    if rgb:
        channels = []
        for arg in rgb[2].rstrip(", ").split(","):
            value, slash, divisor = arg.partition("/")
            if slash and divisor.strip() != "255.0":
                raise ValueError(f"Unsupported channel: {arg}")
            channels.append(float(value) / (255 if rgb[1] or slash else 1))
        if len(channels) == 3:
            return (*channels, 1)
    rgba = re.fullmatch(r"Color\s*\{([^{}]*)\}", expr)
    if rgba:
        fields = dict(pair.split(":") for pair in rgba[1].replace(" ", "").strip(",").split(","))
        return tuple(float(fields[c]) for c in "rgba")
    raise ValueError(f"Unsupported Color literal: {expr}")


def palette(source, mode):
    # Read complete rustfmt field initializers, including multiline pill pairs.
    block = re.search(rf"pub const {mode.upper()}: Palette = Palette \{{(.*?)\n\}};", source, re.S)
    if not block:
        raise ValueError(f"Missing {mode} Palette in theme.rs")
    fields = re.findall(r"^    (\w+): (.*?)(?=^    \w+: |\Z)", block[1], re.M | re.S)
    declaration = source.partition("pub struct Palette {")[2].partition("}")[0]
    expected = re.findall(r"^    pub (\w+):", declaration, re.M)
    if not fields or Counter(name for name, _ in fields) != Counter(expected):
        raise ValueError(f"{mode} fields do not match the Palette declaration")
    colors = {}
    for field, value in fields:
        expr = " ".join(value.split()).removesuffix(",")
        if field.startswith("pill_"):
            bg, fg = re.split(r",\s*(?=Color)", expr[1:-1].strip().removesuffix(","))
            name = "pill/" + field[5:].replace("_", "-")
            colors[name + "-bg"] = parse_color(bg)
            colors[name + "-fg"] = parse_color(fg)
        else:
            colors[token_name(field)] = parse_color(expr)
    return colors


def luminance(color):
    def linear(v):
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4

    r, g, b, alpha = color
    if alpha != 1:
        raise ValueError("Contrast checks require opaque colors")
    return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)


def check_contrast(mode, colors):
    def pair(fg, bg, minimum=4.5):
        low, high = sorted((luminance(colors[fg]), luminance(colors[bg])))
        ratio = (high + 0.05) / (low + 0.05)
        if ratio < minimum:
            raise ValueError(f"{mode} {fg} on {bg}: {ratio:.4f}:1 below {minimum}:1")

    for surface in ("chrome", "canvas", "drawer", "card", "code-bg", "elevated",
                    "popover-bg", "active", "track-bg", "segmented-hover", "mode-selected-bg"):
        for ink in ("fg", "fg-soft", "fg-muted", "fg-subtle-aa", "disabled-text", "link-blue"):
            pair("color/" + ink, "color/" + surface)
    for bg in ("accent-primary", "accent-primary-hover", "accent-primary-press"):
        pair("color/accent-primary-fg", "color/" + bg)
    for bg in ("danger-bg", "danger-hover"):
        pair("color/danger-fg", "color/" + bg)
    pair("status/tier1", "color/warn-bg")
    pair("status/tier2", "color/danger-bg")
    for name in colors:
        if name.startswith("pill/") and name.endswith("-fg"):
            pair(name, name[:-2] + "bg")
    for track in ("switch-off", "control-active"):
        pair("color/switch-thumb", "color/" + track, 3.0)


def check_palettes(theme, meta):
    source = re.sub(r"//[^\n]*", "", theme.read_text())
    tokens = {}
    for token in meta["variables"].values():
        name = token["name"]
        if token["resolvedType"] != "COLOR" or name in DESIGN_ONLY:
            continue
        if name in tokens:
            raise ValueError(f"Duplicate token: {name}")
        tokens[name] = token

    for number, mode in enumerate(("Dark", "Light"), 1):
        colors = palette(source, mode)
        if colors.keys() != tokens.keys():
            raise ValueError(f"{mode} unmatched tokens: {sorted(colors.keys() ^ tokens.keys())}")
        for name, color in colors.items():
            token = tokens[name]
            collection = token["variableCollectionId"]
            key = f"{collection}/mode{number}"
            group = meta["variableCollections"][collection]
            modes = {m["modeId"]: m["name"] for m in group["modes"]}
            if modes.get(key) != mode or token["id"] not in group["variableIds"]:
                raise ValueError(f"{mode} {name}: invalid collection or mode")
            if key not in token["valuesByMode"]:
                raise ValueError(f"{mode} {name}: missing {key}")
            value = token["valuesByMode"][key]
            rgba = tuple(value[c] for c in "rgba")
            # The FigCraft export serializes f32 channels as decimal JSON numbers.
            if not all(0 <= x <= 1 and 0 <= y <= 1 and abs(x - y) <= 1e-6
                       for x, y in zip(rgba, color)):
                raise ValueError(f"{mode} {name}: tokens.json {rgba} != theme.rs {color}")
        check_contrast(mode, colors)


def check_links(root, design):
    links = json.loads((design / "figcraft.connect.json").read_text())["links"]
    for link in links:
        source = Path(link["source"])
        path = (root / source).resolve()
        name = link["name"]
        if (source.is_absolute() or ".." in source.parts or not path.is_relative_to(root / "crates")
                or path.suffix != ".rs" or not path.is_file()):
            raise ValueError(f"{link['component']}: invalid Rust source {link['source']}")
        declaration = rf"^\s*(?:pub(?:\(\w+\))?\s+)?fn\s+{re.escape(name)}\s*[<(]"
        code = re.sub(r"/\*.*?\*/", "", path.read_text(), flags=re.S)
        if not re.search(declaration, code, re.M):
            raise ValueError(f"{link['component']}: missing fn {name} in {link['source']}")

    # A deleted mapping must fail even if all remaining paths resolve.
    with ZipFile(design / "plugin-agent.figcraft") as archive:
        nodes = json.loads(archive.read("document.json"))["nodes"]
    published = [dict(component=node["name"], **link) for node in nodes.values()
                 if node.get("type") == "component" for link in node.get("code_links", [])]

    def targets(records):
        return Counter((r["component"], r["source"], r["name"], r["template"]) for r in records)

    actual, expected = targets(links), targets(published)
    if not actual or actual != expected:
        raise ValueError(f"Code Connect drift: missing {list(expected - actual)}, "
                         f"extra {list(actual - expected)}")


def check_icons(src, design):
    directory = design / "assets/icons"
    expected = Counter()
    for path in directory.glob("*.svg"):
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected a regular SVG file: {path}")
        expected[path.stem.upper().replace("-", "_"), path] += 1
    pattern = r'^pub const (\w+): &\[u8\] =\s*include_bytes!\("([^"]+)"\);'
    embeds = re.findall(pattern, (src / "icons.rs").read_text(), re.M)
    actual = Counter((name, (src / path).resolve()) for name, path in embeds)
    if not expected or actual != expected:
        raise ValueError(f"SVG mismatch: unlinked {list(expected - actual)}, "
                         f"unexpected embeds {list(actual - expected)}")


def check(root):
    design = root / "docs/design"
    src = root / "crates/pa-cockpit/src"
    check_palettes(src / "theme.rs", json.loads((design / "tokens.json").read_text())["meta"])
    check_links(root, design)
    check_icons(src, design)


if __name__ == "__main__":
    try:
        check(Path(__file__).resolve().parents[1])
    except (BadZipFile, KeyError, OSError, TypeError, ValueError) as error:
        sys.exit(f"Invalid Cockpit design handoff: {error}")
    print("Cockpit palettes, contrast, Code Connect and icons passed.")
