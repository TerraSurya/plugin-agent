# Claude Code Lifecycle Hooks Specification (`hooks/hooks.json`)

> **Official Source:** `https://code.claude.com/docs/en/hooks`

## Supported Lifecycle Events
- **Per Session:** `SessionStart`, `SessionEnd`
- **Per Turn:** `UserPromptSubmit`, `Stop`, `StopFailure`
- **Per Tool Call:** `PreToolUse`, `PostToolUse` (matcher regex against Claude Code tool names: `Bash`, `Read`, `Write`, `Edit`, `Write|Edit`, `Glob`, `Grep`)

## Supported Handler Types (`type`)
- `command`: Shell command receiving stdin JSON; use `"${CLAUDE_PLUGIN_ROOT}/scripts/..."`.
- `http`: HTTP POST endpoint.
- `mcp_tool`: Invoke an MCP tool.
- `prompt`: LLM prompt evaluation.
- `agent`: Delegate hook evaluation to an agent.

## Example (`hooks/hooks.json`)
```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write|Edit",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}/scripts/format.sh\""
          }
        ]
      }
    ]
  }
}
```
