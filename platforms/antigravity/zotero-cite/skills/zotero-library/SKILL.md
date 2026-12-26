---
name: zotero-library
description: >-
  Manage Zotero libraries, collections, tags, PDF full-text search, and RIS/BibTeX/CSL exports across Zotero Desktop (localhost:23119), Zotero Cloud Web API v3, uv zotero-mcp, and the Local CSL Vault. Use whenever the user asks to organize references in Zotero, import DOIs/arXiv papers, open the Zotero visual library panel, or export .ris/.bib files for Mendeley or LaTeX.
---

# Zotero & CSL Library Workflow

This plugin pairs two complementary MCP servers under the `zotero-cite` namespace:
1. **`zotero-cite_core`**: Interactive MCP App UI (`open_library`), 3-tier Local CSL Vault + Cloud/Desktop sync (`status`, `import_references`, `add_by_identifier`, `export_bibliography`), and Word `.docx` live CSL field injection (`audit_docx`, `inject_docx_csl`).
2. **`zotero-cite_zotero`**: Full `zotero-mcp-server` engine for deep Zotero SQLite / Local API / Web API operations (semantic search, PDF annotation reading, collection hierarchy, and notes).

## 1. Check Connection & Open Interactive UI

1. Call `zotero-cite_core` -> `status` to see which tier is active:
   - `zotero_desktop_local_api`: Zotero Desktop is running on `localhost:23119`.
   - `zotero_cloud_web_api_v3`: Connected via `ZOTERO_API_KEY` (configured in Antigravity Plugins Manager via `auth.json` or `~/.env`).
   - `local_csl_vault`: Offline Local CSL Vault (`~/.local/share/zotero-cite/vault.json`) — works immediately even if Zotero Desktop is closed or not installed.
2. When the user wants to browse, filter, copy citations, or attach selected papers to their next prompt, call `zotero-cite_core` -> `open_library` to launch the interactive **Zotero Citations** side-pane / inline UI.

## 2. Adding & Organizing References

- **From DOIs or arXiv IDs**: Call `add_by_identifier` with `identifiers=["10.1016/...", "2401.12345"]` and a descriptive `collection` name (e.g., `"Register-Energy-2026"`). Set `push_to_zotero_cloud=True` if the user connected their Zotero Cloud API key and wants cloud sync.
- **From Manuscript JSON / OpenAlex Curations**: Call `import_references` with `source_json_path` pointing to the curated JSON file.

## 3. Exporting for Mendeley, Zotero Desktop, or Overleaf/LaTeX

Call `export_bibliography`:
- `format="ris"`: Produces standard `.ris` (`TY  - JOUR` ... `ER  - `) ready for 1-click **File -> Import** in **Mendeley Reference Manager** or **Zotero Desktop**.
- `format="bibtex"`: Produces deterministic Better-BibTeX-style keys (`@article{authorYearWord, ...}`) for LaTeX / Overleaf.
- `format="csl-json"`: Produces strict CSL-JSON for Pandoc / Citeproc workflows.
