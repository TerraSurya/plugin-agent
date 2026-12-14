# Zotero & CSL Citations (`zotero-cite`)

Full-featured Zotero & Mendeley-compatible Citation Plugin for **Google Antigravity**:

- **Dual MCP Architecture**:
  - `zotero-cite_core`: Interactive Side-Pane MCP App UI (`ui://zotero-cite/app.html`), 3-Tier Hybrid Storage (Zotero Desktop `localhost:23119`, Zotero Cloud Web API v3, and zero-config Local CSL Vault), `.ris` / `.bib` / `.csl.json` / IEEE / APA 7th exporter, and **Word `.docx` Live CSL Field Auditor & Injector** (both Zotero & Mendeley dialects).
  - `zotero-cite_zotero`: Integrated wrapper around `zotero-mcp-server` (`uv tool install zotero-mcp-server`) with automatic `ZOTERO_API_KEY` -> `ZOTERO_LIBRARY_ID` resolution via `/keys/current` and local SQLite/HTTP auto-detection.
- **Native Antigravity Auth (`auth.json`)**: Connect your Zotero Cloud API key directly in Antigravity's Plugins Manager UI (or run 100% offline with Zotero Desktop or Local CSL Vault).
- **Bundled Skills, Agent & Rules**:
  - `zotero-library`
  - `docx-live-citations`
  - `citation-style-switcher`
  - `citation-auditor` subagent
  - `rules/AGENTS.md` citation integrity guardrails

## Write an annotated DOCX

Give `inject_docx_csl` an unused output path, such as `paper-with-citations.docx`.
The plugin audits the completed package before creating the output. Choose a
destination filesystem that supports hard links. If the path is already in use,
choose a different filename.
