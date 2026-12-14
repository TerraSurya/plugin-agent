#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
shopt -s nullglob

staging=$1
destination=$2
targets=("$staging"/*/)
if ((${#targets[@]} == 0)); then
  echo 'No target packages to archive.' >&2
  exit 1
fi

mkdir -- "$destination"
destination=$(cd -- "$destination" && pwd)
for target_dir in "${targets[@]}"; do
  target=$(basename -- "$target_dir")
  tar -czf "$destination/plugin-agent-$target.tar.gz" -C "$staging" -- "$target"
done
git rev-parse HEAD > "$destination/COMMIT_SHA"
cd -- "$destination"
sha256sum COMMIT_SHA plugin-agent-*.tar.gz > SHA256SUMS
