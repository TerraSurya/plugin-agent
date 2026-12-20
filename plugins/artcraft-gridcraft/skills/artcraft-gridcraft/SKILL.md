---
name: artcraft-gridcraft
description: Inspects and edits spreadsheets (.xlsx and .csv), workbook sheets, cell ranges, formulas, and tables using GridCraft.
---

# GridCraft

1. Use the GridCraft MCP server in this plugin. Open inputs under `/input`, which maps to the configured read folder, and inspect the workbook and target sheet. Use cell reads and small edits, or discover the engine command for the requested operation.
2. Verify affected ranges and formula results. Export or save a copy under `/output`, which maps to the configured write folder. Use XLSX for workbooks with formulas, styles, or multiple sheets and CSV for single-sheet data requested in CSV form.
3. Reopen the saved copy when verification requires checking the exported format. Report the path relative to the configured write folder and preserve the source unless the user asked to overwrite.
