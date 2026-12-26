# Zotero & CSL Citations (`zotero-cite`)

Full-featured Zotero & Mendeley-compatible Citation Plugin for **Google Antigravity**:

- **Dual MCP Architecture**:
  - `zotero-cite_core`: Interactive Side-Pane MCP App UI (`ui://zotero-cite/app.html`), 3-Tier Hybrid Storage (Zotero Desktop `localhost:23119`, Zotero Cloud Web API v3, and zero-config Local CSL Vault), `.ris` / `.bib` / `.csl.json` / IEEE / APA 7th exporter, and **Word `.docx` Live CSL Field Auditor & Injector** (both Zotero & Mendeley dialects).
  - `zotero-cite_zotero`: Integrated wrapper around `zotero-mcp-server` with automatic `ZOTERO_API_KEY` -> `ZOTERO_LIBRARY_ID` resolution via `/keys/current` and local SQLite/HTTP auto-detection.
- **Native Antigravity Auth (`auth.json`)**: Connect your Zotero Cloud API key directly in Antigravity's Plugins Manager UI (or run 100% offline with Zotero Desktop or Local CSL Vault).
- **Bundled Skills, Agent & Rules**:
  - `zotero-library`
  - `docx-live-citations`
  - `citation-style-switcher`
  - `citation-auditor` subagent
  - `rules/AGENTS.md` citation integrity guardrails

## Install the MCP runtime

Both Antigravity MCP launchers use the same isolated Python environment and verify the exact `zotero-mcp-server` version before startup. Install the runtime once into the data directory Antigravity supplies as `PLUGIN_DATA`. If the environment is missing, the launcher prints that directory in its error. For direct shell use, both launchers default to `~/.local/share/zotero-cite`.

Run these commands from the Zotero Cite plugin directory. Set `zotero_data` to the data directory from the launcher message for Antigravity, or keep the default for direct shell use.

```sh
zotero_data="$HOME/.local/share/zotero-cite"
uv venv --allow-existing "$zotero_data/zotero-runtime"
uv pip install --python "$zotero_data/zotero-runtime/bin/python" -r requirements-runtime.txt
```

Stop the plugin before reinstalling the runtime when the pin changes. Restart it after installation. The runtime is stored next to the plugin data, so update the `zotero-runtime` environment independently of the citation vault and Zotero credentials.

## Upstream

The community-maintained Zotero MCP server comes from [54yyyu/zotero-mcp](https://github.com/54yyyu/zotero-mcp) via the [PyPI distribution `zotero-mcp-server`](https://pypi.org/project/zotero-mcp-server/). The version used by both native Antigravity launchers is set in [requirements-runtime.txt](requirements-runtime.txt). Version `0.18.0` predates the compromised PyPI release `0.18.1`. Review the advisory and upstream changelog before changing the pin. [GitHub advisory](https://github.com/advisories/GHSA-997x-r2vh-w8r5)

## Write an annotated DOCX

Give `inject_docx_csl` an unused output path, such as `paper-with-citations.docx`.
The plugin audits the completed package before creating the output. Choose a
destination filesystem that supports hard links. If the path is already in use,
choose a different filename.
