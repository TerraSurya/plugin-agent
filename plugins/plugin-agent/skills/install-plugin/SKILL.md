---
name: install-plugin
description: Install a built package, manage global user registrations, or inject a selected skill.
metadata:
  pa-delivery: native
---

Check host, scope and `pa plugins capabilities` on Linux. OpenCode global inventory is read-only. Run `pa plugins list --target opencode --json` in the relevant directory. Verify loading and make changes in OpenCode. Preview supported changes on other hosts.

Build packages with `pa build <source> --target <id>` and use `pa install` or the host installer. Preview project skills with `pa inject`. Verify discovery in a fresh session. See [installation paths](references/install.md).
