#!/usr/bin/env bash
set -euo pipefail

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
