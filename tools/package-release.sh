#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
shopt -s nullglob

if (($# < 2 || $# > 3)); then
  echo "Usage: $0 <plugin-staging-dir> <empty-destination-dir> [linux-release-dir]" >&2
  exit 1
fi

staging=$1
destination=$2
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
python3 "$script_dir/check-core-packages.py" "$staging"
targets=("$staging"/*/)

mkdir -p -- "$destination"
destination=$(cd -- "$destination" && pwd)
if [[ -n "$(find "$destination" -mindepth 1 -print -quit)" ]]; then
  echo 'Use an empty release destination to avoid mixing revisions.' >&2
  exit 1
fi

commit=$(git rev-parse HEAD)
epoch=$(git show -s --format=%ct "$commit")
archive() {
  local root=$1 member=$2 name=$3
  tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner \
    --mode='u+rwX,go+rX,go-w' -cf - -C "$root" -- "$member" |
    gzip -n > "$destination/$name.tar.gz"
}

# The two-argument form still supports plugin-only local builds.
if (($# == 3)); then
  binaries=$3
  work=$(mktemp -d)
  trap 'rm -rf -- "$work"' EXIT
  version=$(python3 "$script_dir/linux-notices.py" "$work")
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
  for bin in pa pa-cockpit; do
    file="$binaries/$bin"
    if [[ ! -x "$file" || -L "$file" || ! -f "$file" ]] ||
       [[ "$("$file" --version)" != "$bin $version" ]]; then
      echo "Expected executable $bin $version from the locked workspace." >&2
      exit 1
    fi
    name="$bin-v$version-linux-x86_64"
    mkdir "$work/$name"
    install -m 755 "$file" "$work/$name/$bin"
    install -m 644 "$repo_root/LICENSE-MIT" "$repo_root/LICENSE-APACHE" "$work/$name/"
    crate=$bin
    if [[ "$bin" == pa ]]; then crate=pa-cli; fi
    install -m 644 "$work/$crate.txt" "$work/$name/THIRD-PARTY.txt"
    archive "$work" "$name" "$name"
  done
fi
for target_dir in "${targets[@]}"; do
  target=$(basename -- "$target_dir")
  archive "$staging" "$target" "plugin-agent-$target"
done
printf '%s\n' "$commit" > "$destination/COMMIT_SHA"
cd -- "$destination"
sha256sum COMMIT_SHA *.tar.gz > SHA256SUMS
