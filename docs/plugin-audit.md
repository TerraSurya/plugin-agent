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
- **Open, portability** — Orchestra's MCP and sidecar configs reference an absolute checkout-specific path. The existing native installation remains supported in its original environment. A relocatable package remains tracked in [issue #5](https://github.com/TerraSurya/plugin-agent/issues/5).
- **Open, verification** — Host authentication, interactive activation, and equipment or fixture-dependent verification are tracked in [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6).
