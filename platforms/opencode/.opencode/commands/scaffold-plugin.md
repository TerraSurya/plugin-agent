---
description: Scaffold a new OpenCode v2 plugin into platforms/opencode/<name> using the OpenCode Plugin Builder
agent: plugin-architect
---
Design and scaffold a custom OpenCode v2 plugin based on the user's arguments: `$ARGUMENTS`.

1. Default the target directory to `platforms/opencode/<plugin-name>` (or use the user's requested path) and confirm the template (`server-plugin-ts`, `fullstack-tui-rpc-plugin`, or `local-opencode-bundle`).
2. Load `build-opencode-plugin` skill instructions and consult `.opencode/builder/knowledge/references/`.
3. Scaffold via `opencode_builder_scaffold` (or `python3 .opencode/builder/scripts/scaffold_plugin.py`), customize the implementation, and validate via `opencode_builder_validate` (`--strict`).
