---
name: manage-platform-builders
description: Build and check plugin packages or inspect and audit the four platform builders from the plugin-agent root workspace.
---

# Manage platform builders

This root Antigravity entry point connects to the Plugin Agent authoring server using the current `plugin-agent` checkout.

- Use `get_architecture_guide` for the package build and platform audit workflow.
- Use `catalog`, `build`, and `check` for canonical plugin sources in `plugins/`.
- Use `list_platform_builders` to locate a native platform builder and its templates. Run `audit_platform_builder` after editing a platform builder.

The shared workflow lives in `plugins/plugin-agent/skills/add-platform-spec/references/builders.md`. From the checkout root, you can also run `pa catalog` or `pa audit-builders --strict --json`.
