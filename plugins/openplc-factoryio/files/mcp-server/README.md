# OpenPLC & Factory I/O MCP server

This TypeScript server is the shared Node.js runtime for the OpenPLC & Factory I/O plugin. Native Antigravity starts it directly. The other local clients reach it through the inspection gateway described in the [plugin README](../README.md).

## Build and test

With Node.js 22 or newer, run `npm ci`, `npm run build`, and `npm test` from this directory. The build produces `dist/index.js`. The tests use temporary project files, a local mock debug socket, and bundled prefab data. To include the optional stock scene tests, point `FACTORYIO_TEST_SCENES_DIR` at the Factory I/O `Scenes` directory.

`src/config.ts` defines workspace containment and resolves OpenPLC Editor, OpenPLC Runtime, and Factory I/O settings. The OpenPLC modules implement project inspection, IEC 61131-3 source generation, I/O contract validation, compilation, and debugging. The Factory I/O modules provide the prefab catalog, XML scene handling, simulator Web API, and screenshot support. `scripts/extract-prefabs.ts` rebuilds the catalog from installed scenes.

Native clients can read the server's resource summaries at `openplc://exit-codes`, `openplc://addressing-rules`, and `factoryio://prefab-summary`.

## Upstream

This bundled server is compared against [`setyanoegraha/openplc-factoryio-mcp` at `4cb961177116d07c64fce09dcb13bd0cee64a35d`](https://github.com/setyanoegraha/openplc-factoryio-mcp/tree/4cb961177116d07c64fce09dcb13bd0cee64a35d). Git blob comparison matched 15 of 19 tracked server files. The comparison establishes a baseline for future imports. The exact commit originally imported was not recorded.

| Local difference | Purpose |
| --- | --- |
| `README.md` | Documents the bundled server and its responsibilities. |
| `src/config.ts` | Adds local installation and workspace path discovery. |
| `src/factoryio/screen-capture.ts` | Adds ImageMagick and Wayland backends to native screenshots. |
| `tests/mcp.test.ts` | Makes stock-scene fixtures configurable via `FACTORYIO_TEST_SCENES_DIR`. |

The server is used by Antigravity directly and by the Codex, OpenCode, and Claude Code gateways. The npm runtime dependencies are managed in `package-lock.json`. The upstream repository metadata and the compared tree do not declare a license. Redistribution permission and any required notices are tracked in [Plugin Agent issue #9](https://github.com/TerraSurya/plugin-agent/issues/9).
