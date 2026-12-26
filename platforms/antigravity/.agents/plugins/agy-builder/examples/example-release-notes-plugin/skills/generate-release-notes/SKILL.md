---
name: generate-release-notes
description: Collect git history since the previous release tag and format compliant release notes. Activate when the user asks to draft or update release notes or CHANGELOG entries.
---

# Generate Release Notes

1. Inspect recent git commits (`git log --oneline -n 30`) or tags (`git describe --tags --abbrev=0`).
2. Categorize verified changes into `Added`, `Changed`, `Fixed`, and `Breaking Changes`.
3. Verify no unverified claims appear before presenting the draft.
