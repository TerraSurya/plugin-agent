# OpenCode v2 Server Plugin Specification (`@opencode/plugin`)

> **Official Sources:**
> - `https://opencode.ai/docs/build/plugins/`
> - `https://opencode.ai/docs/plugins`

## 1. Entry Point (`Plugin.define`)

```typescript
import { Plugin } from "@opencode/plugin";

export default Plugin.define({
  id: "my-plugin",
  async setup(ctx) {
    // Register tools, hooks, or subscribe to events
    await ctx.storage.set("initialized", true);
    return () => {
      // Optional teardown cleanup
    };
  },
});
```

## 2. Context (`ctx`) APIs

- **Custom Tools (`ctx.tool.transform`):**
  ```typescript
  await ctx.tool.transform((editor) => {
    editor.add({
      name: "my_tool",
      description: "Describe the tool clearly.",
      input: {
        type: "object",
        properties: { query: { type: "string" } },
        required: ["query"],
        additionalProperties: false,
      },
      async execute(args, context) {
        return `Result: ${args.query}`;
      },
    });
  });
  ```
- **Tool Lifecycle Hooks (`ctx.tool.hook`):**
  - `ctx.tool.hook("execute.before", (event) => { ... })`
  - `ctx.tool.hook("execute.after", (event) => { ... })`
- **Permission Evaluation (`ctx.permission.hook`):**
  - `ctx.permission.hook("evaluate", (event) => { if (shouldDeny) event.effect = "deny"; })`
- **Shell Interception (`ctx.shell.hook`):**
  - `ctx.shell.hook("create.before", (event) => { event.timeout = Math.min(event.timeout, 60_000); })`
- **Events (`ctx.event.subscribe`):** Subscribe to session/system events asynchronously.
- **Storage (`ctx.storage`):** Key-value persistence (`get`, `set`).
