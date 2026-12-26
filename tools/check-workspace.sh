#!/usr/bin/env bash
# Run from the repository root. bash -n accepts just one script per invocation.
set -euo pipefail

for link in CLAUDE.md GEMINI.md; do
  if [[ ! -L "$link" || "$(readlink "$link")" != AGENTS.md || ! -f "$link" ]]; then
    echo "$link must point to AGENTS.md" >&2
    exit 1
  fi
done

find tools plugins platforms/antigravity/zotero-cite/scripts -type f -name '*.sh' -print0 |
  while IFS= read -r -d '' script; do
    bash -n "$script"
  done
