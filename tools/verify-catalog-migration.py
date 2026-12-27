"""Offline migration exercise using trusted local checkouts and CLI binaries."""

import argparse
import json
import subprocess
import tempfile
from collections import Counter
from pathlib import Path

CORE = Path(__file__).resolve().parents[1]
BASELINE = "595b3de1e9bfccff6d66fe6ba96553b3c3c93004"


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def revision(root):
    return subprocess.check_output(
        ["git", "-C", root, "rev-parse", "HEAD"], text=True, timeout=60
    ).strip()


def run(pa, *args):
    return json.loads(subprocess.check_output([pa, "--json", *args], timeout=60))


def inventory(pa, root, source):
    index = run(pa, "index", root / "plugins", "--id", source)
    return Counter((item["id"], item["kind"]) for item in index["components"])


def snapshot(project):
    return {
        p.relative_to(project).as_posix(): p.read_bytes()
        for p in project.rglob("*")
        if p.is_file()
    }


def inject(project, pa, root, source, *skills):
    args = [
        "inject",
        "--project",
        project,
        "--source",
        root / "plugins",
        "--source-id",
        source,
        "--target",
        "antigravity",
    ]
    for skill in skills:
        args.extend(["--skill", skill])
    before = snapshot(project)
    preview = run(pa, *args, "--dry-run")
    require(snapshot(project) == before, "Preview modified the project")
    require(
        all(
            change["action"] in {"create", "update", "unchanged"}
            for change in preview["plan"]["changes"]
        ),
        "Unexpected change in preview",
    )
    run(pa, *args)


def verify(project, core, catalog=None):
    files = snapshot(project)
    entries = json.loads(files[".plugin-agent/lock.json"])["entries"]
    expected = {
        "plan-plugin": ("core", core),
        "colab": ("catalog", catalog) if catalog else ("core", core),
    }
    require(entries.keys() == expected.keys(), "Unexpected lock entries")
    for skill, (source, root) in expected.items():
        entry = entries[skill]
        require(
            (entry["source_id"], entry["commit_sha"]) == (source, revision(root)),
            f"Incorrect source for {skill}",
        )
        require(files.get(f".agents/skills/{skill}/SKILL.md"), f"Missing {skill}")
    require(
        files.get(".agents/skills/plan-plugin/references/workflow.md"),
        "Missing reference",
    )
    require(files.get("keep.txt") == b"local", "Local file changed")
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous-root", required=True, type=Path)
    parser.add_argument("--previous-pa", required=True, type=Path)
    parser.add_argument("--catalog", required=True, type=Path)
    parser.add_argument("--pa", default=CORE / "target/debug/pa", type=Path)
    args = parser.parse_args()
    old, catalog = args.previous_root.resolve(), args.catalog.resolve()
    require(revision(old) == BASELINE, "Expected the combined v0.5.0 checkout")
    require(
        subprocess.check_output([args.previous_pa, "--version"], text=True, timeout=60)
        .strip()
        .endswith(" 0.5.0"),
        "Expected the v0.5.0 CLI",
    )
    previous = inventory(args.previous_pa, old, "core")
    current = inventory(args.pa, CORE, "core") + inventory(args.pa, catalog, "catalog")
    require(
        len(previous) == 43
        and all(current[key] == count for key, count in previous.items()),
        "Missing or duplicated baseline components",
    )

    with tempfile.TemporaryDirectory() as tmp:
        clean, upgrade = Path(tmp) / "clean", Path(tmp) / "upgrade"
        for project in (clean, upgrade):
            project.mkdir()
            (project / "keep.txt").write_bytes(b"local")

        def combined():
            inject(upgrade, args.previous_pa, old, "core", "plan-plugin", "colab")
            return verify(upgrade, old)

        def split(project):
            inject(project, args.pa, CORE, "core", "plan-plugin")
            inject(project, args.pa, catalog, "catalog", "colab")
            return verify(project, CORE, catalog)

        baseline = combined()
        expected = split(clean)
        require(split(clean) == expected, "Repeat sync changed the clean project")
        require(split(upgrade) == expected, "Upgrade differs from a clean project")
        require(split(upgrade) == expected, "Repeat sync changed the upgraded project")
        require(combined() == baseline, "Rollback differs from the original project")
    print(
        f"Passed inventory, clean sync, upgrade, repeat and rollback at {revision(CORE)} + {revision(catalog)}"
    )


if __name__ == "__main__":
    main()
