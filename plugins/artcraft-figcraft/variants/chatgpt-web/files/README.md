# PA - ArtCraft - FigCraft (ChatGPT Web)

Portable Agent Plugin 1.0 package containing the `artcraft-figcraft` skill and its three reference guides:

- `skills/artcraft-figcraft/SKILL.md`
- `skills/artcraft-figcraft/references/single-file-architecture.md`
- `skills/artcraft-figcraft/references/design-system-and-authoring.md`
- `skills/artcraft-figcraft/references/design-to-code-and-handoff.md`

## Capabilities on ChatGPT Web

Because ChatGPT web does not run local `stdio` MCP servers, this bundle omits `mcp.json` and focuses on portable workflows:

- Single-file `.fig` / `.figcraft` architecture and multi-page organization.
- Design system specifications (tokens, modes, styles, components, variants).
- Authoring ready-to-run `figcraft-cli run` JSON command scripts and `figcraft.connect.json` Code Connect mappings.
- Anti-AI-slop design review and design-to-code handoff checklists.

## Running Live with Local `figcraft-cli`

For live MCP execution against local `.fig` / `.figcraft` files (including `design.audit`, `screenshot`, `export_assets`, and `compare_design`), build and install the **Codex local** package from the `plugin-agent` checkout:

```bash
python3 tools/plugin_builder.py build artcraft-figcraft --target codex-local
codex plugin marketplace add ./dist/plugins/codex-local
codex plugin add artcraft-figcraft@plugin-agent
```

Optionally export `ARTCRAFT_READ_ROOT` and `ARTCRAFT_WRITE_ROOT` as existing absolute directories before starting Codex (defaults to `~/Documents/ArtCraft/Agents` if it exists, otherwise the current working directory).
