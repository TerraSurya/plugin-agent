---
name: citation-style-switcher
description: >-
  Format and convert academic bibliographies and in-text citations across IEEE, APA 7th, BibTeX, RIS, and CSL-JSON styles using Zotero & CSL Vault items. Use when switching target journal templates (e.g. IEEE numbered brackets to APA author-year) or preparing clean reference lists.
---

# Citation Style Switcher Workflow

Use this skill when converting references between major academic styles:

| Target Venue Type | Style Key | In-Text Format | Bibliography Order |
| :--- | :--- | :--- | :--- |
| Computer Science, Electrical Eng., *Register*, *SINERGI*, *IJ-AI* | `ieee` | `[1]`, `[2, 3]`, `[4]–[6]` | Order of first appearance (`[1]`..`[N]`) |
| Information Systems, Education, Management, General Thesis | `apa7` | `(Author, Year)` / `(Author et al., Year)` | Alphabetical A–Z by first author surname |
| LaTeX / Overleaf | `bibtex` | `\cite{citekey}` | Controlled by `.bst` / `biblatex` |
| Mendeley / Zotero Desktop Exchange | `ris` | — | Universal `TY  - ` / `ER  - ` interchange |

## Procedure

1. Load or query the target collection via `zotero-cite_core` -> `open_library` or `export_bibliography`.
2. Call `export_bibliography(format="<ieee|apa7|bibtex|ris|csl-json>", collection="<name>", output_path="<optional_file>")`.
3. If updating a `.docx` manuscript's custom CSL style metadata, pass the matching `style_uri` to `inject_docx_csl`:
   - IEEE: `http://www.zotero.org/styles/ieee`
   - APA 7th: `http://www.zotero.org/styles/apa`
   - Vancouver: `http://www.zotero.org/styles/vancouver`
   - Harvard: `http://www.zotero.org/styles/harvard-cite-them-right`
