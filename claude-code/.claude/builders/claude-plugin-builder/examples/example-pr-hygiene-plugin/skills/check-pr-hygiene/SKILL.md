---
name: check-pr-hygiene
description: Run a structured pull-request hygiene check before pushing or opening a PR.
allowed-tools: Read, Glob, Grep, Bash
---

# Check PR Hygiene

1. Delegate diff inspection to the `diff-auditor` subagent.
2. Verify tests and linters pass cleanly without stray artifacts.
