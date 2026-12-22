---
name: artcraft-wordcraft
description: Core WordCraft MCP workflow for inspecting, creating, editing, converting, validating, and rendering Word documents (.docx, .doc, .odt, .rtf, .pdf, .xml) safely within configured read/write folders.
---

# WordCraft

Use WordCraft as a structured, command-driven document engine rather than applying blind text replacements or fragile manual formatting.

## Engine Execution Discipline

1. **Discover Before Calling** — Use the WordCraft MCP command catalogue (`wordcraft-cli commands --json` equivalent) across namespaces (`file.*`, `para.*`, `styles.*`, `table.*`, `insert.*`, `format.*`, `layout.*`, `review.*`, `references.*`, `mailings.*`, `equation.*`, `outline.*`) before executing edits.
2. **Folder Boundaries & Working Copy** — File access is confined to `ARTCRAFT_READ_ROOT` (read) and `ARTCRAFT_WRITE_ROOT` (write). Inspect existing documents first or outline new ones; always apply edits to a working copy and save under a new name in the configured write folder unless the user explicitly asks to overwrite.
3. **Preserve Structure & Live Fields** — Keep existing styles, section geometry, headers/footers, and live fields (TOC, page numbers, cross-references, citations) intact. Refresh unlocked fields (`--update-fields`) rather than flattening them to static text; note any warnings when protection blocks updates.
4. **Recover Safely on Unknown Delivery** — If WordCraft reports an unknown delivery outcome, inspect the document state before retrying any mutating command so edits are not duplicated or corrupted.

## Workflow Router

Load the matching specialized skill when the task goes beyond basic inspection or minor edits:

- **Long-form authoring, typography, tables, TOC, footnotes, equations & visual layout** → `wordcraft-document-craft`
- **Tracked changes, comments, redlining, Print Markup export, mail-merge & strict validation** → `wordcraft-review-and-redline`

## Mandatory Verification Checklist

1. After major edits, inspect the document structure (`inspect` / `info`) to confirm headings, sections, tables, and live fields match the request.
2. Run structural integrity validation (`validate --json` when available via CLI) and strict render checks (`file.strictReport` / `--strict`) for missing glyphs or undecodable/missing pictures.
3. Export or render representative pages (`file.exportPng` / `file.exportPdf`) and visually inspect them for layout breaks, clipped tables, or blank trailing pages.
4. Report the saved output path inside the write folder, page/word summary, verification results, and any protection, font, or media warnings.
