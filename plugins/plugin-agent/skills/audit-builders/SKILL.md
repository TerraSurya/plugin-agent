---
name: audit-builders
description: Verify native validators and builder tests.
metadata:
  pa-delivery: native
---

In a trusted checkout run `pa audit-builders --list` then `pa audit-builders --strict`. Identify the first failing validator or suite, fix its source and rerun. Report skipped executables separately from passed checks.
