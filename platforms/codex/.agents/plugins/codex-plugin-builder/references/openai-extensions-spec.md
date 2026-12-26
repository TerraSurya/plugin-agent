# OpenAI-Specific Extensions (`extensions.com.openai`)

Place plugin presentation configuration under `extensions["com.openai"]` inside `plugin.json`. Put MCP authentication settings on the specific server in `mcp.json`.

## 1. `interface` Object

```json
"extensions": {
  "com.openai": {
    "interface": {
      "displayName": "My Plugin",
      "shortDescription": "Concise <= 30 char subtitle",
      "longDescription": "Detailed explanation of capabilities.",
      "developerName": "Org Name",
      "category": "Developer Tools",
      "capabilities": ["Interactive"],
      "defaultPrompt": "Run my workflow on the current repository."
    }
  }
}
```

### Constraints
- `shortDescription`: **Maximum 30 characters** (enforced strictly for directory/card UI).
- `defaultPrompt`: String or array of up to 3 starter prompt strings.

## 2. `auth` and `ui` Extensions

- `requires_local_executor`: Set to `true` on the plugin extension for workflows requiring a local executor.
- For remote authentication and MCP UI, use the server-level integration and verify support in the intended client. [OpenAI plugin packaging](https://developers.openai.com/plugins/build/plugins)
