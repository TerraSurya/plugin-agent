# Antigravity workspace

Open `platforms/antigravity/` in Antigravity. The [project registry](.agents/plugins.json) includes the [builder](.agents/plugins/agy-builder/), [Orchestra](orchestra-platform/README.md) and [Zotero Cite](zotero-cite/README.md). Build Colab and OpenPLC from the [shared sources](../../README.md#one-source-per-target-overlays).

The builder provides authoring and validation skills, the plugin auditor and MCP tools for listing templates, reading specifications, scaffolding and validation. Run this example from the workspace. The new plugin appears alongside the native apps.

```sh
builder=.agents/plugins/agy-builder/scripts
python3 "$builder/scaffold_plugin.py" --list-templates
python3 "$builder/scaffold_plugin.py" --template minimal-skill --name my-agy-plugin
python3 "$builder/validate_plugin.py" ./my-agy-plugin --strict --json
agy plugin validate ./my-agy-plugin --strict --json
```

Run `python3 -m unittest discover -s platforms/antigravity/tests -v` from the repository root. See the [migration guide](../README.md#migrate-a-checkout-from-v050) for existing installations.
