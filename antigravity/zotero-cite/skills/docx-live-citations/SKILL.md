---
name: docx-live-citations
description: >-
  Audit and inject authentic Word (`CITATION` + `BIBLIOGRAPHY` + `customXml/item1.xml`), Zotero (`ADDIN ZOTERO_ITEM CSL_CITATION`), or Mendeley (`ADDIN CSL_CITATION`) dynamic OOXML fields into `.docx` academic manuscripts. Use whenever a lecturer, journal editor, or reviewer requires live reference fields in Microsoft Word or WordCraft, or when auditing whether a `.docx` file uses static bracket text versus dynamic citation fields.
---

# Live Word, Zotero & Mendeley `.docx` Citation Field Workflow

Academic reviewers and lecturers frequently verify reference-manager usage by clicking `[1]` or the `References` list in Microsoft Word (or pressing `Alt+F9` / `Shift+F9`) to check for **gray shaded dynamic fields** (`w:fldChar` + `w:instrText`), native bibliography sources (`customXml/item1.xml`), and custom document properties (`docProps/custom.xml`).

## Step 1: Audit the Existing `.docx`

Call `zotero-cite_core` -> `audit_docx(docx_path="/absolute/path/to/paper.docx")`.
Inspect the returned `citationMode`:
- `static_plain_text`: Visual brackets `[1]` exist, but Word has `0` dynamic citation fields.
- `word_builtin_citation`: Native MS Word & WordCraft `CITATION <Tag> \l 1033` + `BIBLIOGRAPHY \l 1033` complex fields backed by `customXml/item1.xml` (`b:Sources` IEEE).
- `zotero_live_csl`: Contains `ADDIN ZOTERO_ITEM CSL_CITATION` + `ADDIN ZOTERO_BIBL ... CSL_BIBLIOGRAPHY`.
- `mendeley_live_csl`: Contains `ADDIN CSL_CITATION` (`"mendeley": {...}`) + `ADDIN Mendeley Bibliography CSL_BIBLIOGRAPHY`.

Also check `integrity`:
- `isSequentialIeeeOrder`: Must be `true` for IEEE journals (e.g., *Register*, *SINERGI*, *JNTE*, *IJ-AI*).
- `uncitedReferences` and `citedButMissingInReferences`: Both must be empty `[]`.
- `referenceTextAlignment`: Verifies that every injected metadata title (`1..N`) aligns with the corresponding `[N]` paragraph in `References` (`isAligned == true`, `mismatches == []`).

## Step 2: Ensure Full CSL Metadata Is Loaded

If you have a curated metadata JSON (or Zotero collection), import it via `import_references` or pass `references_json_path` directly to `inject_docx_csl` (entries with `"number": 1..N` are automatically sorted sequentially) so every field embeds complete author, title, journal, volume, issue, page, year, and DOI metadata.

## Step 3: Inject Live Citation Fields into a New `.docx` Copy

Call `zotero-cite_core` -> `inject_docx_csl`:
- `input_docx`: Path to the clean manuscript `.docx`.
- `output_docx`: Always write to a **new file** (e.g., `Paper_Word_Field.docx`, `Paper_Zotero_CSL.docx`, or `Paper_Mendeley_CSL.docx`).
- `dialect`:
  - `"word"`: **Best for native Microsoft Word & WordCraft** (`References -> Manage Sources` tab + `Alt+F9` / `Shift+F9` field code toggling with zero external add-in required). Injects `CITATION <Tag1> \l 1033 [\m <Tag2> ...]` and `BIBLIOGRAPHY \l 1033` complex fields plus `customXml/item1.xml` (`b:Sources` IEEE).
  - `"zotero"`: When targeting Zotero Desktop Word Integration (`ZOTERO_ITEM` + `ZOTERO_PREF_1`).
  - `"mendeley"`: When targeting legacy Mendeley Desktop (`ADDIN CSL_CITATION` with `"mendeley"` metadata + `Mendeley Document_1` custom properties).
- Also export a companion `.ris` and `.bib` file via `export_bibliography` so collaborators using desktop Zotero or modern cloud-based Mendeley Cite can import the exact 1-to-1 library in one click.

## Step 4: Post-Injection Verification

1. Verify `postAudit.citationMode` matches the chosen dialect (`"word_builtin_citation"`, `"zotero_live_csl"`, or `"mendeley_live_csl"`), `injectedBibliographyField` is `true`, and `postAudit.integrity.referenceTextAlignment.isAligned` is `true`.
2. If `wordcraft-cli` or a WordCraft MCP (`artcraft-wordcraft` or the legacy `artcraft-suite`) is installed, run `wordcraft-cli validate <output.docx> --json` (`verdict: "Pass"`) or open the generated `.docx` (`open_document` + `inspect_document`) to confirm pagination, typography, and field codes (`fields.toggleCode`, `references.sources`) remain intact.
