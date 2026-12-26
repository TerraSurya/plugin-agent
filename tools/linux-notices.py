"""Write an offline inventory of the locked Linux dependencies and available notices."""

import json
from pathlib import Path
import subprocess
import sys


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
        with (output / f"{name}.txt").open("w", encoding="utf-8") as out:
            print("Cargo dependency inventory including build dependencies and available notices.", file=out)
            for key in sorted(seen - set(metadata["workspace_members"])):
                package = packages[key]
                crate = f'{package["name"]} {package["version"]}'
                print(f'\n=== {crate} | {package["license"] or "see upstream license"} ===', file=out)
                print(f'https://crates.io/crates/{package["name"]}/{package["version"]}', file=out)
                for path in sorted(Path(package["manifest_path"]).parent.iterdir()):
                    if path.is_symlink() or not path.is_file():
                        continue
                    if path.name.lower().startswith(("license", "licence", "notice", "copying", "copyright")):
                        print(path.read_text(encoding="utf-8"), file=out)
    print(versions.pop())


if __name__ == "__main__":
    main()
