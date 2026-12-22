---
name: artcraft-pdfcraft
description: Core PDFCraft MCP workflow for inspecting, extracting, combining, splitting, reorganizing, comparing, exporting, and rendering PDF documents safely within configured read/write folders.
---

# PDFCraft

Use PDFCraft's compact MCP server (`pdfcraft-cli mcp --compact`) to inspect and transform PDFs with verifiable, engine-level operations.

## Engine Execution Discipline

1. **Compact Tool Discovery** — The MCP server runs with `--compact` exposing 217 automation tools behind `tool_search` and `tool_call`. Always search with `tool_search` to inspect exact tool names and JSON schemas before calling unfamiliar operations.
2. **Inspect Before Mutating** — Open and inspect every input first (`doc_open`, `doc_info`) to capture page count, metadata, encryption, declared PDF/A or PDF/UA level, and existing signatures before making changes.
3. **Core Document & Page Operations** — Use `doc_combine`, `doc_split`, `page_extract`, `page_rotate`, `page_delete`, `page_move`, `page_insert_blank`, `page_insert_file`, `text_extract`, `text_find`, `doc_compare`/`doc_compare_report`, and `doc_export_office`/`doc_export_text`/`doc_export_images` as appropriate.
4. **Folder Boundaries & Source Preservation** — File access is confined to `ARTCRAFT_READ_ROOT` (read) and `ARTCRAFT_WRITE_ROOT` (write). Always write outputs as new copies in the write folder unless the user explicitly asks to overwrite the original.

## Workflow Router

Load the matching specialized skill for higher-risk or multi-step workflows:

- **Permanent redaction, faux-redaction audit, PDF/A archival, PDF/UA accessibility & digital signatures** → `pdfcraft-redaction-and-compliance`
- **Interactive forms, OCR for scanned PDFs, bookmarks/links/comments, optimization & batch pipelines** → `pdfcraft-forms-ocr-and-batch`

## Mandatory Verification Checklist

1. Verify resulting page count, page order, and metadata (`doc_info`) on the saved output file.
2. Render representative pages (`page_render`) and visually inspect them for rotation, cropping, missing glyphs, or layout regressions.
3. Report the saved output path inside the write folder, verification results, and any pages, encrypted content, or operations that could not be verified.
