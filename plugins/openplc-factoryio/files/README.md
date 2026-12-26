# OpenPLC & Factory I/O

Antigravity includes the native OpenPLC and Factory I/O authoring and commissioning tools, skills, and commissioning auditor. Codex local, OpenCode, and Claude Code use the simulator inspection gateway. They can read OpenPLC project metadata and POUs, read simulator status and tags, and use the packaged simulator-window capture script.

## Build the external MCP server (not vendored)

This repository does **not** vendor the third-party `openplc-factoryio-mcp` source because its upstream repository does not publish a redistribution license. Clone and build it locally with Node.js 22 or newer from your own trusted directory:

~~~sh
git clone https://github.com/setyanoegraha/openplc-factoryio-mcp.git ~/Workspace/tools/openplc-factoryio-mcp
cd ~/Workspace/tools/openplc-factoryio-mcp
npm ci
npm run build
npm test
~~~

Then point the plugin launcher to that directory using `OPENPLC_FACTORYIO_SOURCE` (either directly at the cloned `openplc-factoryio-mcp` directory containing `package.json` and `dist/index.js`, or at a built plugin root containing `mcp-server/dist/index.js`). When supplied by the host, the plugin data directory can also contain a `source-path` file with the absolute path. An unbuilt package can use the existing `$XDG_CONFIG_HOME/openplc-factoryio/codex-source` path file, which defaults to `~/.config/openplc-factoryio/codex-source` when `XDG_CONFIG_HOME` is unset.

The launcher reads `config.env` under `~/.config/openplc-factoryio`, the configured XDG directory when different, and the host plugin data directory. Use `OPENPLC_WORKSPACE_ROOT` to set the allowed root for project paths. The default Factory I/O API URL is `http://127.0.0.1:7410`, configurable with `FACTORYIO_WEB_API_URL`.

Antigravity's `config.env.example` lists optional Editor paths and the Runtime v4 credentials used for its upload and debug tools. The native commissioning auditor can check paths and readiness using the Antigravity package's `scripts/check-stack.sh`.

## Simulator inspection

The restricted clients require Python 3. The gateway exposes these MCP tools and actions:

| MCP tool | Actions |
| --- | --- |
| `factoryio_control` | `status` |
| `factoryio_tags` | `list`, `read` |
| `openplc_project` | `summary`, `list_pous` |

For a screenshot, run this from the emitted plugin package. The script needs X11 or XWayland, `xdotool`, `pgrep`, and ImageMagick `import`.

~~~sh
sh scripts/capture-simulator-window.sh > factoryio-window.png
~~~

The capture fails unless it finds exactly one visible Factory I/O window with an owner PID matching the simulator process.

## Offline verification

`npm test` checks the server without launching the Editor, the simulator, or hardware. Set `FACTORYIO_TEST_SCENES_DIR` to a directory containing the stock Sorting Station and Automated Warehouse scene files to include the two optional scene cloning cases. These cases read the installed scene files and write their results to temporary directories.

From the repository root, the Codex adaptation regression checks exercise the inspection gateway and screenshot script against process and window command fixtures:

~~~sh
python3 -m unittest discover -s platforms/codex/tests -p test_plugin_adaptations.py -k factory
~~~
