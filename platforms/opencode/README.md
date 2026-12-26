# OpenCode v2 workspace

The [authoring source](../../plugins/plugin-agent/) lives here. Build Colab, GitHub and OpenPLC from the [application catalog](../../docs/application-catalog.md). From the repository root, run the following.

```sh
pa build plugin-agent --target opencode
pa check plugin-agent --target opencode
```

Open the generated package as an OpenCode project. Skills live under `.opencode/skills/`. Run `opencode mcp list` to inspect configured servers and `opencode plugin list` to inspect SDK plugins. See the [OpenCode v2 reference](.opencode/builder/knowledge/references/project-customizations-spec.md) for loader paths and permissions.

## Native scaffolding

The compatibility builder uses `.opencode/plugins/opencode-plugin-builder/` and `.opencode/builder/`. From `platforms/opencode/`, create and validate a standalone SDK package in the current workspace.

```sh
builder=.opencode/builder/scripts
python3 "$builder/scaffold_plugin.py" --list-templates
python3 "$builder/scaffold_plugin.py" --template server-plugin-ts --name my-opencode-plugin
python3 "$builder/validate_plugin.py" ./my-opencode-plugin --strict --json
```
