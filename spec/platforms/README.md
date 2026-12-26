# Platform registry

Each JSON profile describes a package format and, optionally, a local sync target.
Cargo validates all profiles against [schema.json](schema.json) when building
`pa-adapters`. It generates the local enum and adapters in registry order.
No checkout or network access is needed to read platform data at runtime.

| Profile | Local target | Packaged skills | Project skills |
| --- | --- | --- | --- |
| antigravity | antigravity | skills | .agents/skills |
| claude-code | claude-code | skills | .claude/skills |
| codex-local | codex | skills | .agents/skills |
| opencode | opencode | .opencode/skills | .opencode/skills |
| cursor | cursor | .cursor/skills | .cursor/skills |
| chatgpt-web | package only | skills | none |

The top-level `$schema` points to the registry schema. For portable packages,
`agent_plugins.$schema` identifies the generated plugin manifest. Its version
must agree with `agent_plugins_schema_version` and the MCP schema. Existing
profiles stay on [1.0.0](https://agent-plugins.org/schemas/1.0.0/plugin.schema.json).
A 1.1.0 profile also declares the [hooks schema](https://agent-plugins.org/schemas/1.1.0/hooks.schema.json).
The transition builder checks the version on a supplied `hooks.json`. It does
not execute hooks or validate their entire payload. Native hook support is
independent of the portable schema version.

## Native workspaces

`target.id` identifies a sync target in user projects. `native_workspace` locates the builder workspace relative to the trusted checkout. `native_validator` is the full checkout-relative path to its script. Update both paths together when relocating a builder. Existing profiles without a workspace use their local target ID for builder audits.

A profile can register native applications in `native_plugins`, keyed by their manifest names. Each entry supplies a workspace-relative package `path` and its `capabilities`. The CLI reserves these names for in-repository creation, lists applications whose manifests exist and excludes native sources from `build-all`. Native applications stay in the source checkout when [verifying with external builders](../../docs/plugin-devkit.md#verify-a-separate-catalog). Keep the path and ID reserved while an external catalog supports that native layout. An absent manifest is skipped. The [catalog](https://github.com/TerraSurya/plugin-agent-catalog#native-projects) owns checkout pins and the application repositories own the sources. Rebuild `pa` after changing profiles.

## Add a standard Markdown and MCP host

1. Copy a profile to `<id>.json`. Keep the package ID equal to the filename stem.
   Choose distinct package and target order numbers, a unique Rust variant, and a
   stable CLI ID. Existing variant names determine saved project settings.
2. Use `package.format = "agent-plugins"` for portable packages. Set the package
   paths separately from the project paths. Omit `native_validator` for a host
   without a native builder. The four native builders have sibling validator
   and scaffold scripts. Only local profiles with a native validator appear in
   the scaffold menu.
3. Set `mcp_entry_template` to `standard` for command and argument entries.
   List project configs in discovery order and include the default. Set
   unsupported component directories to null and supply a reason in
   `capability_matrix`. OpenCode v2 uses a command array, `disabled`, and
   `mcp/servers`. ChatGPT Web uses `target: null` and remote MCP only.
4. Add a package snapshot row in [test_platform_specs.py](../../tests/test_platform_specs.py).
   Run the checks below. The Rust contract test iterates all registered targets.

```sh
cargo build --locked -p pa-cli
export PATH="$PWD/target/debug:$PATH"
pa spec validate
cargo test --locked -p pa-adapters --test platform_specs
python3 -m unittest discover -s tests -p test_platform_specs.py -v
pa catalog --verify
pa audit-builders --strict
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict
```

Rebuild `pa` after changing a profile. The authoring tools and package layouts
use the same embedded registry. The standalone CLI can validate a candidate
with `pa spec validate <profile.json>` before recompilation. The source
descriptor `plugin-source.json` remains build-time input.
