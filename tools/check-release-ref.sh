#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || -z "$1" ]]; then
  echo "Usage: $0 <git-ref>" >&2
  exit 1
fi
ref=$1
if [[ "$ref" == refs/heads/main ]]; then
  exit 0
fi

if [[ ! "$ref" =~ ^refs/tags/v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
  echo 'Use main for a preview or a vMAJOR.MINOR.PATCH tag for a release.' >&2
  exit 1
fi

if [[ "$(git rev-parse --verify "${ref}^{commit}")" != "$(git rev-parse HEAD)" ]]; then
  echo 'The checked-out commit does not match the release tag.' >&2
  exit 1
fi

if ! git merge-base --is-ancestor HEAD refs/remotes/origin/main; then
  echo 'The release commit must be in the history of origin/main.' >&2
  exit 1
fi

if ! grep -qx 'source-redistribution-approved=true' .github/release-policy; then
  echo 'Source redistribution must be approved before drafting a release. See docs/releases.md.' >&2
  exit 1
fi

if [[ ! -f Cargo.toml ]]; then
  echo 'Cargo.toml not found; cannot verify release tag against [workspace.package] version.' >&2
  exit 1
fi

tag_version="${ref#refs/tags/v}"
cargo_version="$(awk '
  /^[[:space:]]*\[workspace\.package\][[:space:]]*(#.*)?$/ { in_section = 1; next }
  /^[[:space:]]*\[/ { in_section = 0 }
  in_section && /^[[:space:]]*version[[:space:]]*=/ {
    sub(/^[[:space:]]*version[[:space:]]*=[[:space:]]*"/, "")
    sub(/".*$/, "")
    print
    exit
  }
' Cargo.toml)"

if [[ -z "$cargo_version" ]]; then
  echo 'Could not read [workspace.package] version from Cargo.toml.' >&2
  exit 1
fi

if [[ "$cargo_version" != "$tag_version" ]]; then
  echo "Tag version ($tag_version) does not match Cargo.toml [workspace.package] version ($cargo_version). Run a Release-Prep PR first." >&2
  exit 1
fi

if [[ ! -f Cargo.lock ]]; then
  echo 'Cargo.lock is required for a release tag.' >&2
  exit 1
fi

# The offline release test checks this list against cargo metadata.
awk -v expected="$tag_version" '
  BEGIN {
    split("pa-core pa-adapters pa-cli pa-cockpit", members, " ")
    for (i in members) required[members[i]] = 1
  }
  /^\[\[package\]\]$/ { pkg = ""; next }
  /^name = "/ { split($0, fields, "\""); pkg = fields[2]; next }
  /^version = "/ && (pkg in required) {
    split($0, fields, "\"")
    found[pkg]++
    if (fields[2] != expected) {
      print "Cargo.lock version mismatch for " pkg ": " fields[2] " (expected " expected ")"
      failed = 1
    }
  }
  END {
    for (pkg in required) {
      if (found[pkg] != 1) {
        print "Cargo.lock must contain exactly one entry for " pkg
        failed = 1
      }
    }
    exit failed
  }
' Cargo.lock >&2
