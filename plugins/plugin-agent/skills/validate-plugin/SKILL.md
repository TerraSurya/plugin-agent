---
name: validate-plugin
description: Diagnose contract, build and package failures.
metadata:
  pa-delivery: native
---

Run `pa validate-contract <source>` then `pa check <source> --target <id> --strict` for each profile. Fix the source and rebuild in a fresh directory. Use `--native` only in a trusted checkout. Report any missing host evidence.
