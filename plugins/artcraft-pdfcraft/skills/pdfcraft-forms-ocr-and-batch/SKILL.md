---
name: pdfcraft-forms-ocr-and-batch
description: Inspects, creates, and fills interactive PDF forms, runs OCR on scanned documents, builds bookmarks/links/annotations, and executes multi-file PDF optimization and batch pipelines in PDFCraft.
---

# PDFCraft Forms, OCR, Navigation & Batch

Use this skill when working with fillable PDF forms, scanned documents needing searchable text, document navigation/annotations, or multi-file PDF optimization and conversion pipelines.

## 1. Interactive Forms (`form_*`)

1. Inspect existing fields first with `form_fields` (field names, types, options, current values).
2. Fill single documents with `form_fill` or merge structured datasets with `form_merge_data`.
3. When authoring new forms, use `form_add_field`, `form_add_field_table`, `form_set_props`, and `form_set_image`; verify ergonomic keyboard flow with `form_tab_order` and dependent math with `form_calculation_order`.
4. Reset unwanted test entries with `form_reset` and render filled pages (`page_render`) to verify text fits cleanly inside field bounds without clipping.

## 2. OCR & Scan Cleanup (`ocr_*`)

1. Check current OCR state with `ocr_status` and inspect pages before reprocessing already-searchable PDFs.
2. When scans are skewed or low-contrast, improve legibility first (`page_enhance_scan`, `page_enhance_camera`).
3. Run `ocr_recognize` (single file) or `ocr_recognize_files` (multi-file), inspect uncertain tokens via `ocr_words` (and `ocr_dictionary` when relevant), and apply corrections with `ocr_review_apply`.
4. Verify searchability with `text_extract` / `text_find` and inspect representative renders to confirm visual fidelity.

## 3. Navigation, Links, Comments & Bates Numbering

- **Bookmarks**: `bookmark_list`, `bookmark_from_text_styles` (auto-generate outline from headings), `bookmark_add`, `bookmark_rename`, `bookmark_move`, `bookmark_set_page`, `bookmark_set_style`, `bookmark_export`/`bookmark_import`.
- **Links & Comments**: `link_list`, `link_add`, `link_edit`, `link_delete`, `comment_list`, `comment_add`, `comment_reply`, `comment_set_status`, `comment_edit`, `comment_delete`.
- **Bates Numbering**: `doc_bates_multi` for legal/archival production sets across multiple files.

## 4. Space Audit, Optimization & Batch Pipelines

1. Audit bloat before shrinking with `doc_audit_space`, then run `doc_optimize` (keeping readable DPI/quality suitable for the document's purpose).
2. For multi-file jobs (`convert`, `ocr`, `optimize`), use `doc_batch` (or `pdfcraft-cli batch --steps ... --out-dir DIR`) writing strictly inside `ARTCRAFT_WRITE_ROOT`.
3. Report processed file count, before/after sizes, OCR language/DPI settings, and any errors or skipped files.
