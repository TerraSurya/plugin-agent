# Antigravity workspace

Open `platforms/antigravity/` in Antigravity. The [project registry](.agents/plugins.json) loads the [builder](.agents/plugins/agy-builder/). Install [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) from their own repositories. Build Colab and OpenPLC from the [application catalog](../../docs/application-catalog.md).

The builder provides authoring and validation skills, the plugin auditor and MCP tools for listing templates, reading specifications, scaffolding and validation. Run this example from the workspace. Treat the generated example as local staging. Choose its [permanent home](../../docs/plugin-placement.md) before committing it.

```sh
builder=.agents/plugins/agy-builder/scripts
python3 "$builder/scaffold_plugin.py" --list-templates
python3 "$builder/scaffold_plugin.py" --template minimal-skill --name my-agy-plugin
python3 "$builder/validate_plugin.py" ./my-agy-plugin --strict --json
agy plugin validate ./my-agy-plugin --strict --json
```

Run `python3 -m unittest discover -s platforms/antigravity/tests -v` from the repository root. See the [migration guide](../README.md#migrate-a-checkout-from-v050) for existing installations.
