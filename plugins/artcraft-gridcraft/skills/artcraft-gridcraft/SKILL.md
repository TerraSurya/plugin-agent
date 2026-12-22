---
name: artcraft-gridcraft
description: Core GridCraft MCP workflow for inspecting, editing, verifying, and exporting spreadsheet workbooks (.xlsx, .csv, .tsv, .json, .html, .pdf) safely inside GridCraft's Linux Bubblewrap sandbox.
---

# GridCraft

Use GridCraft as a formula-aware spreadsheet engine running inside a confined Linux Bubblewrap sandbox.

## Engine Execution Discipline

1. **Sandbox Path Mapping** — Inside GridCraft, `/input` maps to `ARTCRAFT_READ_ROOT` (source files) and `/output` maps to `ARTCRAFT_WRITE_ROOT` (saved copies and exports). Always open inputs from `/input`, write new copies under `/output`, preserve source files unless the user explicitly asks to overwrite, and report output paths relative to the configured write folder.
2. **Inspect & Discover First** — Before mutating, inspect the workbook structure (sheets, used ranges, tables, charts, named ranges) and read target cell values **and** formulas (`sheet.read` / `cat --formulas`). Discover unfamiliar engine commands (`commands`) and function signatures (`functions`) before calling them.
3. **Output Format Rule** — Save as `.xlsx` (`file.saveAs`) whenever the workbook contains formulas, formatting, structured tables, charts, or multiple sheets. Export as `.csv` (`file.exportCsv`) only for single-sheet flat tabular data explicitly requested in CSV format.

## Workflow Router

Load the matching specialized skill when the task goes beyond quick inspection or minor cell edits:

- **Dynamic models, live formulas, structured tables, named ranges & calc-oracle audits** → `gridcraft-modeling-and-formulas`
- **Data cleaning, sorting/filtering, validation, Pivot Tables, charts & print layouts** → `gridcraft-analysis-and-charts`

## Mandatory Verification Checklist

1. Verify every edited range and evaluated formula result; confirm zero formula errors (`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, `#N/A`, `#NUM!`).
2. Reopen the saved copy under `/output` when verifying exported format fidelity (especially XLSX round-trip or CSV encoding/delimiters).
3. Report the saved path relative to the configured write folder, sheets modified, verification summary, and any unverified assumptions or warnings.
