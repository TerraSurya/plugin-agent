# OpenCode v2 workspace

1. Edit `../../plugins/plugin-agent/` for Plugin Agent. Edit the [application catalog](../../docs/application-catalog.md) for Colab, GitHub and OpenPLC & Factory I/O. Use `variants/opencode/` for OpenCode-only differences and run the shared builder from the repository root.
2. Use a workspace bundle for project skills and MCP integrations. Add a native SDK plugin when the feature needs OpenCode hooks, custom SDK tools, or a client extension. Consult the [OpenCode integration reference](.opencode/builder/knowledge/references/project-customizations-spec.md) for loader paths and official sources.
3. Keep authoring instructions in `AGENTS.md` and shared workflow instructions in skills. Use native v2 `permissions` for runtime actions and enforce an MCP tool allowlist in the server when capabilities are restricted. Keep bundled references with the skill. Use the native `references` setting only for external project context.
4. Follow [plugin placement](../../docs/plugin-placement.md) before scaffolding or importing. Treat generated output here as local staging. Keep it outside the internal `.opencode/` builder directory.
5. From the repository root, run `pa check <plugin> --target opencode` for shared-source packages or `python3 platforms/opencode/.opencode/builder/scripts/validate_plugin.py <target> --strict --json` for standalone packages.
