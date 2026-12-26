"""Check the release boundary before archiving a core build."""
import json
from pathlib import Path
import sys

TARGETS = {"antigravity", "claude-code", "codex-local", "cursor", "opencode"}


def require_entries(root, expected):
    actual = {p.name for p in root.iterdir()}
    if actual != expected:
        raise ValueError(f"{root}: missing {sorted(expected - actual)}, unexpected {sorted(actual - expected)}")


def check(root):
    if root.is_symlink() or any(p.is_symlink() for p in root.rglob("*")):
        raise ValueError("Core packages must not contain symbolic links")
    require_entries(root, TARGETS)
    for target in TARGETS:
        profile = root / target
        expected = {"plugin-agent"}
        if target == "codex-local":
            expected.add(".agents")
            require_entries(profile / ".agents", {"plugins"})
            directory = profile / ".agents/plugins"
            require_entries(directory, {"marketplace.json"})
            marketplace = json.loads((directory / "marketplace.json").read_text())
            entries = [(p["name"], p["source"]["path"]) for p in marketplace["plugins"]]
            if entries != [("plugin-agent", "./plugin-agent")]:
                raise ValueError("Expected only the local authoring plugin in the Codex marketplace")
        require_entries(profile, expected)
        metadata = json.loads((profile / "plugin-agent/.plugin-build.json").read_text())
        if metadata["plugin"] != "plugin-agent" or metadata["target"] != target:
            raise ValueError(f"Unexpected package identity for {target}")


if __name__ == "__main__":
    try:
        check(Path(sys.argv[1]))
    except (KeyError, OSError, TypeError, ValueError) as error:
        sys.exit(f"Invalid core package inventory: {error}")
