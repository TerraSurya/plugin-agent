---
name: build-codex-plugin
description: Design, scaffold, implement, and adapt plugins for Codex local or ChatGPT and Codex. Use for new Agent Plugins, local marketplace packages, and migrations from other plugin platforms.
---

# Build a ChatGPT or Codex plugin

1. **Define the workflow and target.** Identify who uses the plugin, what task they need completed, what result they expect, and what data, credentials, or paid resources the workflow uses. Choose ChatGPT and Codex for skills with optional remote Streamable HTTP MCP. Choose Codex local for stdio, local hooks, or required local binaries.
2. **Map the existing plugin when adapting one.** Inspect its skills, manifest, SDK, tool contracts, and UI. Read `compatibility-matrix` via `get_spec_reference` and map each capability, side effect, and dependency to the new runtime. Use the Antigravity examples in that reference to distinguish workflow requirements from platform integration.
3. **Choose a template and scaffold.** Call `list_templates`, then `get_spec_reference` for the selected components. Use `portable-chatgpt-codex-plugin` for a portable package, `local-codex-stdio-plugin` for bundled stdio, or `repo-marketplace-bundle` for a catalog and starter plugin. Resolve the checkout from the active workspace and pass its absolute `platforms/codex/<plugin-name>` path as `target_dir` to `scaffold_plugin`. From source, the CLI can infer the destination.
4. **Implement the workflow.** Keep the Agent Plugins schema, kebab-case name, semver, and an interface short description within 30 characters. Write skill instructions for triggers, inputs, actions, and success and failure behavior. Add root `mcp.json` only if tools are needed. For remote MCP, use a real HTTPS endpoint and server-level authentication metadata. For stdio, bundle dependencies and use `${PLUGIN_ROOT}` to resolve scripts.
5. **Validate and test.** Call `validate_plugin` with the absolute output path, `strict=true` and `surface=all` or `surface=codex-local` as appropriate. Fix findings and test plugin discovery and its workflow in the intended client. Report the output path, installation method, and runtime checks that were completed.

From the `platforms/codex/` directory, use `python3 .agents/plugins/codex-plugin-builder/scripts/scaffold_plugin.py` or its sibling `validate_plugin.py` if the MCP server is unavailable.
