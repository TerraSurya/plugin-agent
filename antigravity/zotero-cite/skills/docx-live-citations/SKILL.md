---
name: docx-live-citations
description: >-
  Audit and inject authentic Zotero (`ADDIN ZOTERO_ITEM CSL_CITATION`) or Mendeley (`ADDIN CSL_CITATION`) dynamic Word OOXML fields into `.docx` academic manuscripts. Use whenever a lecturer, journal editor, or reviewer requires live Mendeley or Zotero fields in Microsoft Word, or when auditing whether a `.docx` file uses static bracket text versus dynamic citation manager fields.
---

# Live Zotero & Mendeley `.docx` Citation Field Workflow

Academic reviewers and lecturers frequently verify reference-manager usage by clicking `[1]` or the `References` list in Microsoft Word to check for **gray shaded dynamic fields** (`w:fldChar` + `w:instrText`) and custom document properties (`docProps/custom.xml`).

## Step 1: Audit the Existing `.docx`

Call `zotero-cite_core` -> `audit_docx(docx_path="/absolute/path/to/paper.docx")`.
Inspect the returned `citationMode`:
- `static_plain_text`: Visual brackets `[1]` exist, but Word has `0` dynamic CSL fields.
- `zotero_live_csl`: Contains `ADDIN ZOTERO_ITEM CSL_CITATION` + `ADDIN ZOTERO_BIBL ... CSL_BIBLIOGRAPHY`.
- `mendeley_live_csl`: Contains `ADDIN CSL_CITATION` (`"mendeley": {...}`) + `ADDIN Mendeley Bibliography CSL_BIBLIOGRAPHY`.
- `word_builtin_citation`: Uses MS Word's native `CITATION` XML tag rather than Zotero/Mendeley CSL.

Also check `integrity`:
- `isSequentialIeeeOrder`: Must be `true` for IEEE journals (e.g., *Register*, *SINERGI*, *JNTE*, *IJ-AI*).
- `uncitedReferences` and `citedButMissingInReferences`: Both must be empty `[]`.

## Step 2: Ensure Full CSL Metadata Is Loaded

If you have a curated metadata JSON (or Zotero collection), import it via `import_references` or pass `references_json_path` directly to `inject_docx_csl` so every field embeds complete author, title, journal, volume, issue, page, year, and DOI metadata inside `itemData`.

## Step 3: Inject Live CSL Fields into a New `.docx` Copy

Call `zotero-cite_core` -> `inject_docx_csl`:
- `input_docx`: Path to the clean manuscript `.docx`.
- `output_docx`: Always write to a **new file** (e.g., `Paper_Zotero_CSL.docx` or `Paper_Mendeley_CSL.docx`).
- `dialect`:
  - `"zotero"` when targeting Zotero Word Integration (`ZOTERO_ITEM` + `ZOTERO_PREF_1`).
  - `"mendeley"` when a lecturer specifically asks for Mendeley (`ADDIN CSL_CITATION` with `"mendeley"` metadata + `Mendeley Document_1` custom properties).
- Also export a companion `.ris` and `.bib` file via `export_bibliography` so the user can import the exact 1-to-1 library into their desktop Mendeley Reference Manager or Zotero app in one click.

## Step 4: Post-Injection Verification

1. Verify `postAudit.citationMode` equals `"zotero_live_csl"` or `"mendeley_live_csl"` and `injectedBibliographyField` is `true`.
2. If a WordCraft MCP from `artcraft-wordcraft` or the legacy `artcraft-suite` is installed and covers the workspace path, open the generated `.docx` (`open_document` + `inspect_document`) to confirm pagination and typography remain intact.
