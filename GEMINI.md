# Plugin Agent workspace

Use tools/plugin_builder.py to discover, build, or check the canonical sources in plugins/. A build selects one target profile and emits its native package under dist/plugins/. Edit the common skill or the relevant variant at the source.

New Plugin Agent packages use `PA - App Name - Plugin Name` as their display label. Use Meta Builder's `init` or `scaffold-native` with the app family and plugin label. Keep `name` in lowercase kebab-case and preserve existing IDs and MCP server keys when changing labels.

The Antigravity Meta Builder still exposes the platform inventory and audit commands. Platform subdirectories retain their native template scaffold commands for existing workflows. The Colab and Factory I/O pilots use the canonical source layout described in README.md.
