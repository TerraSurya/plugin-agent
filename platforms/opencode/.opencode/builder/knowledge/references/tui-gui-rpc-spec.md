# OpenCode v2 Multi-Part Packages: TUI, GUI, and Typed RPC

## 1. `package.json` Subpath Exports

```json
{
  "name": "opencode-acme-plugin",
  "version": "1.0.0",
  "type": "module",
  "exports": {
    ".": "./src/index.ts",
    "./tui": "./src/tui.tsx",
    "./rpc": "./src/rpc.ts",
    "./gui-experimental": "./dist/gui-experimental.cjs"
  },
  "files": ["src", "dist"],
  "dependencies": {
    "@opencode/plugin": "latest"
  }
}
```

## 2. TUI Part (`@opencode/plugin/tui`)

```tsx
import { Plugin } from "@opencode/plugin/tui";

export default Plugin.define({
  id: "acme.tui",
  setup(context) {
    context.ui.toast.show({
      message: "Acme TUI loaded",
      variant: "success",
    });
  },
});
```

## 3. Typed RPC Contract (`@opencode/plugin/rpc`)

```typescript
import { Rpc } from "@opencode/plugin/rpc";

export const AcmeRpc = Rpc.define({
  id: "acme",
  methods: {
    ping: {
      input: { type: "object", properties: {}, additionalProperties: false },
      output: {
        type: "object",
        properties: { ok: { type: "boolean" } },
        required: ["ok"],
        additionalProperties: false,
      },
    },
  },
});
```

> **Verification Boundary:** `./gui-experimental` APIs are explicitly experimental; verify exact desktop UI exports against `https://opencode.ai/docs/build/plugins/` for your target OpenCode desktop build before shipping GUI views.
