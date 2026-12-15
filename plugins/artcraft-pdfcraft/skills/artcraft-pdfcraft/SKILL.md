---
name: artcraft-pdfcraft
description: Inspects, extracts, combines, splits, edits, and renders PDF pages, including page-level text and redaction verification.
---

# PDFCraft

1. Use the PDFCraft MCP server in this plugin. Use its compact tool search and inspect page count and document structure before editing.
2. Use the relevant PDF command and write a copy in the configured write folder unless the user asked to overwrite. Verify page order, page counts, and representative page renders. For redaction, verify the content is absent from extraction as well as from the page preview.
3. Report the saved path, relevant verification results, and any pages or operations that could not be verified.
