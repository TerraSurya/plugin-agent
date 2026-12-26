"""Write an offline inventory of the locked Linux dependencies and available notices."""

import json
from pathlib import Path
import subprocess
import sys


# A few published crates omit the repository-level license file.
# Recheck the linked sources before extending coverage to new versions.
SUPPLEMENTS = {
    "uuid-simd 0.8.0": "simd",
    "vsimd 0.8.0": "simd",
    "profiling 1.0.18": "profiling",
    "svg_fmt 0.4.5": "svg_fmt",
    "zune-core 0.4.12": "zune",
    "zune-jpeg 0.4.21": "zune",
}


def write_notices(out, package, crate, iced_license):
    root = Path(package["manifest_path"]).parent
    names = ("license", "licence", "notice", "copying", "copyright")
    files = []
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not path.is_file():
            continue
        name = path.name.lower()
        if name.startswith(names) or name.endswith(("-license", "_license")):
            files.append(path)
    if not any(path.parent == root for path in files):
        if crate in SUPPLEMENTS:
            files.append(Path(__file__).with_name("linux-notices") / (SUPPLEMENTS[crate] + ".txt"))
        elif crate == "hexf-parse 0.2.1":
            print("https://creativecommons.org/publicdomain/zero/1.0/legalcode", file=out)
        elif crate.startswith("iced_") and package["license"] == "MIT" and iced_license:
            print("See the shared iced MIT license in this inventory.", file=out)
        else:
            raise SystemExit(f"Review missing license text for {crate} before packaging")
    for path in files:
        print(path.read_text(encoding="utf-8"), file=out)


def main():
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--offline",
        "--filter-platform", "x86_64-unknown-linux-gnu",
    ]))
    packages = {p["id"]: p for p in metadata["packages"]}
    workspace = [packages[key] for key in metadata["workspace_members"]]
    versions = {p["version"] for p in workspace}
    if len(versions) != 1:
        raise SystemExit("Expected a single workspace version")
    edges = {
        node["id"]: {dep["pkg"] for dep in node["deps"]
                     if any(k["kind"] != "dev" for k in dep["dep_kinds"])}
        for node in metadata["resolve"]["nodes"]
    }
    output = Path(sys.argv[1])
    for name in ("pa-cli", "pa-cockpit"):
        pending = [next(p["id"] for p in workspace if p["name"] == name)]
        seen = set()
        while pending:
            key = pending.pop()
            if key not in seen:
                seen.add(key)
                pending.extend(edges[key])
        iced_license = any(
            packages[key]["name"] == "iced" and
            Path(packages[key]["manifest_path"]).with_name("LICENSE").is_file()
            for key in seen
        )
        with (output / f"{name}.txt").open("w", encoding="utf-8") as out:
            print("Cargo dependency inventory including build dependencies and available notices.", file=out)
            for key in sorted(seen - set(metadata["workspace_members"])):
                package = packages[key]
                crate = f'{package["name"]} {package["version"]}'
                print(f'\n=== {crate} | {package["license"] or "see upstream license"} ===', file=out)
                print(f'https://crates.io/crates/{package["name"]}/{package["version"]}', file=out)
                write_notices(out, package, crate, iced_license)
    print(versions.pop())


if __name__ == "__main__":
    main()
