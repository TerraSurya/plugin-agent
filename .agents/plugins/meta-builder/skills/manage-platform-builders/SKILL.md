---
name: manage-platform-builders
description: Build and check plugin packages or inspect and audit the four platform builders from the plugin-agent root workspace.
---

# Manage platform builders

This root Antigravity entry point connects to the canonical Meta Builder using the current `plugin-agent` checkout.

- Use `get_architecture_guide` for the package build and platform audit workflow.
- Use `catalog`, `build`, and `check` for canonical plugin sources in `plugins/`.
- Use `list_platform_builders` to locate a native platform builder and its templates. Run `audit_platform_builder` after editing a platform builder.

The shared workflow lives in `plugins/meta-builder/skills/manage-platform-builders/SKILL.md`. From the checkout root, you can also run `python3 tools/plugin_builder.py --workspace "$PWD" catalog` or `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict --json`.
