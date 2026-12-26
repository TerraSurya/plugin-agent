# Native platform workspaces

Open the directory for your host to load its project configuration. Run `pa` commands from the repository root unless a guide specifies another directory.

| Workspace | Local builder | Package target |
| --- | --- | --- |
| [Antigravity](antigravity/README.md) | `.agents/plugins/agy-builder/` | `antigravity` |
| [Claude Code](claude-code/README.md) | `.claude/builders/claude-plugin-builder/` | `claude-code` |
| [Codex](codex/README.md) | `.agents/plugins/codex-plugin-builder/` | `codex-local` and `chatgpt-web` |
| [OpenCode](opencode/README.md) | `.opencode/builder/` and `.opencode/plugins/opencode-plugin-builder/` | `opencode` |

Use `pa scaffold-native` for a native template. It creates a directory inside the matching workspace by default. For cross-platform plugins, edit [canonical sources](../plugins/) and use `pa build`. Cursor uses a [registry profile](../spec/platforms/cursor.json) without a separate native builder.

## Migrate a checkout from v0.5.0

1. Commit or back up local changes first. After switching revisions, move any untracked app sources you want to keep from the old top-level workspace into its matching directory here. Inspect conflicts before copying. Recreate local environments and caches at their new paths.
2. Rebuild `pa` from this revision. The [registry](../spec/platforms/README.md) embeds validator paths at compile time. Use `cargo build --locked -p pa-cli` and put `target/debug` first on PATH, or reinstall using the [source instructions](../README.md#build-from-source).
3. Update editor folders, local marketplace registrations, MCP launch paths, service files and symlinks referring to the four former top-level workspaces. Reopen the workspace. Follow the [Claude Code builder ID migration](claude-code/README.md#migrate-the-local-builder). Keep application IDs, server keys, `dist/plugins/<target>` and project settings such as `.codex/` and `.opencode/` unchanged.
4. For installed native apps, repeat the [Zotero runtime setup](antigravity/zotero-cite/README.md#install-the-mcp-runtime) or [render Orchestra again](antigravity/orchestra-platform/docs/SKILLS_AND_PLUGIN_GUIDE.md#installing-from-a-different-checkout). Existing rendered configurations can contain absolute paths.
5. From the repository root, run `pa audit-builders --list` and `pa audit-builders --strict`. For a [separate catalog](../docs/plugin-devkit.md#verify-a-separate-catalog), keep `--builders-root` pointed at the checkout root.

To roll back, use the previous checkout and matching CLI together. Restore the old local paths and registrations, then repeat the native setup checks. The v0.5.0 tag retains its original layout.
