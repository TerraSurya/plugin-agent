# Plugin Agent integration audit

Audit scope and tracking are in [issue #4](https://github.com/TerraSurya/plugin-agent/issues/4).

| Plugin | Declared targets | Local evidence | Remaining verification |
| --- | --- | --- | --- |
| Meta Builder | Antigravity, Codex local, OpenCode, Claude Code | Strict validation of four packages, native install in temporary Antigravity and Codex profiles, CLI/MCP initialization tests covering all five output profiles, and file and mode parity for 13 native templates | Interactive activation in each supported host |
| Colab | Antigravity, Codex local, ChatGPT web, OpenCode, Claude Code | Strict validation of five packages, successful Antigravity and Codex local installation, and a Colab CLI startup check | OAuth, an actual notebook session, and the official ChatGPT web MCP login |
| OpenPLC & Factory I/O | Antigravity, Codex local, OpenCode, Claude Code | Strict validation of four packages, successful Antigravity and Codex local installation, TypeScript compilation, native launcher MCP discovery, and five simulator-side unit tests | Two stock-scene tests skipped for missing fixtures. Live PLC and Factory I/O commissioning unverified |
| Zotero Cite | Antigravity | Strict validation and successful native installation. Seven tests cover local citation data and DOCX output, including conflicts and failed audits | Desktop and Cloud backends, and live field refresh in Word |
| Orchestra | Antigravity | Strict validation and successful native Antigravity installation. 63 tests cover the MCP stdio protocol, fixture workers, Git worktrees, shutdown and sidecar state | Real workers and the interactive sidecar on a relocated install |

The four compatibility builder suites passed all 37 tests, including the OpenPLC native MCP roundtrip with a compiled server. CI now builds and tests OpenPLC at its canonical source path and verifies the entire catalog.

## Findings

- **Fixed, integration** — Plugin creation previously required entering a platform-specific builder. The Meta Builder now initializes canonical sources through the same CLI and MCP implementation and delegates native templates to their original renderers. Checks cover one and several profiles, duplicate and unsupported profiles, malformed MCP input, and an occupied source.
- **Fixed, integration** — The CI prerequisite for OpenPLC used the previous source location after unification. It now builds and tests the relocated source before running the strict audit.
- **Open, portability** — The [native renderer](../antigravity/orchestra-platform/docs/SKILLS_AND_PLUGIN_GUIDE.md#installing-from-a-different-checkout) generates both launch configurations for the selected checkout. Antigravity CLI 1.5.30 validated the package strictly and installed, disabled, and re-enabled it in a temporary profile. Starting the installed MCP and sidecar commands twice from outside a checkout whose path contained spaces verified MCP initialization, tool discovery, the sidecar HTTP UI and API, and retained SQLite data. Opening the panel and verifying the host-managed sidecar restart in Antigravity Desktop remain in [issue #5](https://github.com/TerraSurya/plugin-agent/issues/5).
- **Open, verification** — Host authentication, interactive activation, and equipment or fixture-dependent verification are tracked in [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6).

## Follow-up checks on 2026-12-15

| Target | Evidence | Still required |
| --- | --- | --- |
| Colab CLI 0.8.1 | The bounded `colab sessions` probe reached the OAuth flow and requested an authorization code. | Account sign-in and real notebook execution on the CLI. ChatGPT web also needs its own OAuth and notebook check. |
| OpenPLC MCP 1.0.0, Node.js 26.3.0 | TypeScript build passed. Five tests passed, including scene generation and Modbus mapping. Two tests were skipped because stock Factory I/O scenes were unavailable. | Licensed stock scenes and a live PLC or simulator session. |
| Zotero Desktop 10.0.10 | The installed client's local API did not accept a connection on port 23119 during the probe. | A running Zotero Desktop with the local API enabled, a connected Zotero Cloud account, and a live Word DOCX field refresh. |

Interactive activation on the supported hosts remains open in [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6).
