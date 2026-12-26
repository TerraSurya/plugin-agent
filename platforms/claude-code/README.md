# Claude Code workspace

Open `platforms/claude-code/` in Claude Code to use the [project MCP configuration](.mcp.json). The builder in `.claude/builders/claude-plugin-builder/` creates native plugins directly inside this workspace.

Run these commands from the workspace directory.

```sh
builder=.claude/builders/claude-plugin-builder/scripts
python3 "$builder/scaffold_plugin.py" --list-templates
python3 "$builder/scaffold_plugin.py" --template standard-plugin --name my-claude-plugin
python3 "$builder/validate_plugin.py" ./my-claude-plugin --strict --json
```

When the Claude CLI is available, also run `claude plugin validate ./my-claude-plugin`. Keep only `plugin.json` in the generated `.claude-plugin/` directory.

## Migrate the local builder

The local builder now uses `pa-plugin-builder@claude-code-local-builder` because Claude Code reserves the `claude-` prefix. The source folder, marketplace name, MCP key `claude_plugin_builder` and application IDs are unchanged. The checked-in project settings already enable the new ID. Reopen this workspace and check `claude plugin list`.

If you previously registered **a user-scoped copy** of this local marketplace, check `claude plugin marketplace list` and `claude plugin list` first. Back up your settings. From outside the project, remove only the old registration you own. Skip the uninstall command if the old installation never succeeded.

```sh
claude plugin uninstall --scope user --keep-data claude-plugin-builder@claude-code-local-builder
claude plugin marketplace remove --scope user claude-code-local-builder
```

To register a user-scoped copy from `platforms/claude-code/`, run the following commands. For project-only use, keep the checked-in settings and skip the user installation.

```sh
claude plugin validate --strict ./.claude-plugin/marketplace.json
claude plugin validate --strict ./.claude/builders/claude-plugin-builder
claude plugin marketplace add "$PWD"
claude plugin install pa-plugin-builder@claude-code-local-builder
claude plugin list
```

Expect one enabled local builder. Update any custom references to the old plugin ID. Keeping data preserves the previous plugin directory for rollback. Check any personal settings separately.

To roll back a user installation, repeat the removal steps with `pa-plugin-builder` and register the previous checkout using its original ID. Claude Code 2.1.358 can reinstall the previous ID with the corrected `agents` file reference in `6c1737f`. Earlier manifests pointing at the `agents/` directory fail installation on that client.
