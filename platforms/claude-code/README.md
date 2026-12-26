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

### Local builder compatibility

Claude Code 2.1.358 can install and enable the existing `claude-plugin-builder@claude-code-local-builder` from this workspace. Its `plugin validate` command rejects the reserved `claude-` prefix on the builder and its marketplace entry. This also affects the previous layout. Use your own project name when scaffolding a plugin. The three templates support validation with an independent name.
