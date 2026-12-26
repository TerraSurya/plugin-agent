# Choose the target runtime

| Component | ChatGPT and Codex package | Codex local |
| --- | --- | --- |
| Manifest and skills | Root `plugin.json` and `skills/` | Same format or a Codex compatibility manifest |
| Remote MCP | Optional root `mcp.json` with `streamable-http` and an HTTPS URL | Supported |
| Stdio MCP and local executables | Require a local executor, outside the portable target | Supported with installed dependencies and workspace permissions |
| Local lifecycle hooks | Outside the portable target | Supported in compatible local clients |
| Antigravity sidecar | Design a UI for the target client if the workflow needs one | Requires a separate Codex-compatible interface |

Package validation checks local files. Test tool execution, authentication, permissions and any UI in each intended client.

## Review an Antigravity plugin before adapting it

1. Identify the user, the task they need to complete, the expected output, and who owns credentials, costs, or state changes. Preserve these requirements in the target skill.
2. Inventory the source manifest, skills, rules, hooks, MCP, sidecar and runtime dependencies. Check how each supported target provides the underlying capability. If the workflow needs a local executable, keep the local target or design a separate managed backend with an appropriate tool API.
3. Record the inputs, outputs, authorization and retry behavior at the new runtime boundary. Validate the package, then test the actual workflow with a test account, fixture or simulator as appropriate.

| Source example | Workflow to preserve | Adaptation to check |
| --- | --- | --- |
| [Colab CLI](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/colab/plugin-source.json) | Run Colab jobs, capture outputs, and release billable runtimes | In Codex local, keep the CLI and local OAuth or ADC setup. For ChatGPT web, connect to the [official Colab MCP](https://developers.google.com/colab/api/reference/mcp) with Google OAuth. Verify session cleanup, runtime quota, and the required output formats. |
| [Orchestra Platform](../../../../../antigravity/orchestra-platform/README.md) | Route work, isolate Git changes and review worker results | The Antigravity sidecar and repo-local stdio launcher need target-specific replacements or wiring. A web workflow would need a remote execution and workspace model. |
| [OpenPLC and Factory I/O](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/openplc-factoryio/files/README.md) | Develop and verify automation in a simulation workflow | The plugin expects local tooling or a reachable integration service. Verify the target can actually reach the simulator before promising live control or screenshots. |

[OpenAI plugin packaging](https://developers.openai.com/plugins/build/plugins) · [OpenAI desktop-only plugins](https://developers.openai.com/plugins/deploy/desktop-only)
