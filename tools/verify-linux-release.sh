#!/usr/bin/env bash
# Smoke-test trusted build output on an X11 display.
set -euo pipefail
export LC_ALL=C
assets=$(realpath "$1")
expected=$2
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$assets"
sha256sum --check --strict SHA256SUMS
test "$(cat COMMIT_SHA)" = "$expected"
test "$(sha256sum COMMIT_SHA *.tar.gz)" = "$(cat SHA256SUMS)"
for name in pa pa-cockpit; do
  archives=("$name"-v*-linux-x86_64.tar.gz)
  test "${#archives[@]}" = 1
  tar -xzf "${archives[0]}" -C "$work"
  folder="$work/${archives[0]%.tar.gz}"
  for license in LICENSE-MIT LICENSE-APACHE THIRD-PARTY.txt; do test -s "$folder/$license"; done
  test -x "$folder/$name"
  readelf -h "$folder/$name" | grep 'Machine:.*Advanced Micro Devices X86-64'
  install -Dm755 "$folder/$name" "$work/bin/$name"
done

cd "$work"
unset PLUGIN_AGENT_WORKSPACE XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME WAYLAND_DISPLAY
export HOME="$work/home" PATH="$work/bin:/usr/bin:/bin"
mkdir -p "$HOME"
version=$(pa --version)
version="${version#pa }"
test -d "pa-v$version-linux-x86_64"
test -d "pa-cockpit-v$version-linux-x86_64"
test "$(pa-cockpit --version)" = "pa-cockpit $version"
pa init hello --standalone --target cursor --license MIT
pa check ./hello --target cursor --strict
pa build ./hello --target cursor
test -s dist/plugins/cursor/hello/.cursor/skills/hello/SKILL.md

pa-cockpit &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true; rm -rf -- "$work"' EXIT
timeout 45 xdotool search --sync --onlyvisible --pid "$pid" --name '^Plugin Agent Cockpit$' getwindowname
kill -0 "$pid"
