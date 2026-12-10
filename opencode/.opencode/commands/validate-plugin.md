---
description: Validate an existing OpenCode v2 plugin or .opencode bundle strictly
agent: plugin-architect
---
Validate the target OpenCode plugin specified in `$ARGUMENTS`.

1. Run `opencode_builder_validate` (or `python3 .opencode/builder/scripts/validate_plugin.py <target> --strict --json`).
2. Audit `package.json` exports, `@opencode/plugin` v2 compliance, `opencode.json` schema/permissions, and skill/command/agent frontmatter.
3. Report concrete file-level findings and fixes.
