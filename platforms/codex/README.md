# Codex and ChatGPT workspace

Open `platforms/codex/` as a Codex workspace. Run `codex mcp get codex_plugin_builder` to check the project MCP configuration. To install the builder from the local marketplace, run the following from the repository root.

```sh
codex plugin marketplace add ./platforms/codex
codex plugin add codex-plugin-builder@codex-local-builder
```

Start a new session and use `build-codex-plugin`. An installed builder needs an absolute `target_dir` in your checkout. From the source workspace, the default output is `platforms/codex/<name>/`.

## Use the CLI directly

Run these commands from `platforms/codex/`.

```sh
builder=.agents/plugins/codex-plugin-builder/scripts
python3 "$builder/scaffold_plugin.py" --list-templates
python3 "$builder/scaffold_plugin.py" --template portable-chatgpt-codex-plugin --name my-codex-plugin
python3 "$builder/validate_plugin.py" ./my-codex-plugin --strict --surface all --json
```

| Template | Contents | Validation surface |
| --- | --- | --- |
| `portable-chatgpt-codex-plugin` | Manifest and skill with optional remote MCP | `all` |
| `local-codex-stdio-plugin` | Manifest, skill and stdio server with a `health` tool | `codex-local` |
| `repo-marketplace-bundle` | Local catalog and one portable skill package | `all` |

## Adapt a native workflow

Use [shared sources](../../README.md#one-source-per-target-overlays) for Colab and OpenPLC. For Colab, preserve job creation, result retrieval and runtime cleanup. A local CLI can use local authentication. ChatGPT Web uses the remote Colab MCP with OAuth and separate session management. See the [compatibility matrix](.agents/plugins/codex-plugin-builder/references/compatibility-matrix.md) and [API Docs Helper example](.agents/plugins/codex-plugin-builder/examples/example-api-docs-plugin).

From the repository root, run `pa audit-builders --platform codex --strict`. Verify loading, authentication and workflow behavior separately in the target client.
