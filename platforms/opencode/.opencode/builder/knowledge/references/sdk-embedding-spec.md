# OpenCode SDK Specification (`opencode.ai/docs/build/sdk`)

## 1. Client & Server Bootstrapping (`@opencode-ai/sdk` / `@opencode/sdk`)

```typescript
import { createOpencode } from "@opencode-ai/sdk";

const { client } = await createOpencode();

const result = await client.session.prompt({
  // session prompt options
});
```

## 2. Usage Guidelines

- Use `@opencode-ai/sdk` when booting or driving an OpenCode server programmatically from external scripts, automation, or custom frontends.
- In OpenCode 2+, `@opencode/sdk` supports in-process embedding inside desktop/CLI/web apps without spawning a detached daemon manually.
- Verify exact method signatures on `client.session.*` against `https://opencode.ai/docs/build/sdk` for the installed SDK version rather than assuming undocumented parameters.
