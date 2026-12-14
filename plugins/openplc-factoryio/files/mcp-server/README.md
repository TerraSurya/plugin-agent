# OpenPLC & Factory I/O MCP server

This TypeScript server is the shared Node.js runtime for the OpenPLC & Factory I/O plugin. Native Antigravity starts it directly. The other local clients reach it through the inspection gateway described in the [plugin README](../README.md).

## Build and test

With Node.js 22 or newer, run `npm ci`, `npm run build`, and `npm test` from this directory. The build produces `dist/index.js`. The tests use temporary project files, a local mock debug socket, and bundled prefab data. To include the optional stock scene tests, point `FACTORYIO_TEST_SCENES_DIR` at the Factory I/O `Scenes` directory.

`src/config.ts` defines workspace containment and resolves OpenPLC Editor, OpenPLC Runtime, and Factory I/O settings. The OpenPLC modules implement project inspection, IEC 61131-3 source generation, I/O contract validation, compilation, and debugging. The Factory I/O modules provide the prefab catalog, XML scene handling, simulator Web API, and screenshot support. `scripts/extract-prefabs.ts` rebuilds the catalog from installed scenes.

Native clients can read the server's resource summaries at `openplc://exit-codes`, `openplc://addressing-rules`, and `factoryio://prefab-summary`.
