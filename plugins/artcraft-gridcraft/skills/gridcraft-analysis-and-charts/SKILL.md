---
name: gridcraft-analysis-and-charts
description: Cleans tabular data, builds Pivot Tables and charts, applies sorting/filtering/validation, and configures print-ready page layouts for XLSX workbooks in GridCraft.
---

# GridCraft Analysis, Pivot Tables, Charts & Print Layout

Use this skill when transforming raw tabular data into clean summaries, Pivot Tables, readable charts, and print-ready executive workbooks.

## 1. Data Cleaning & Validation (`data.*`)

1. Inspect row counts, blanks, duplicates, and mixed types before transforming data.
2. Clean explicitly with `data.removeDuplicates`, `data.textToColumns`, `data.sort`, `data.sortAscending`, `data.sortDescending`, `data.filter`, `data.filterBy`, `data.clearFilter`, and `data.reapply`.
3. Add input guardrails with `data.validation` on template columns that users will edit later.
4. Report exact counts for deduplicated, filtered, or normalized rows—never silently discard records.

## 2. Pivot Tables (`pivot.*`)

1. Build Pivot Tables from clean, headered source ranges or structured tables (`table.*`).
2. Inspect available source fields (`pivot.fields`, `pivot.fieldList`, `pivot.list`) and configure structure via `pivot.addField`, `pivot.removeField`, `pivot.moveField`, `pivot.valueSettings`, `pivot.calculatedField`, `pivot.filter`, and `pivot.sort`.
3. Cross-check Pivot totals against the raw source range sum/count to confirm zero omitted rows or wrong aggregation types (e.g., `SUM` vs `COUNT`).

## 3. Charts (`chart.*`)

1. Create and configure charts with `chart.set`, `chart.changeType`, `chart.selectData`, `chart.setValuesRange`, `chart.switchRowColumn`, `chart.addElement`, `chart.quickLayout`, `chart.changeColors`, and `chart.move`.
2. Choose chart types that fit the comparison (column/bar for categories, line for time series, avoid cluttering pie charts with many slices).
3. Always include a descriptive title, readable axis/data labels, and legends when multiple series exist. Position charts cleanly **beside or on a summary sheet**—never covering source data or formula totals.

## 4. Print & PDF Export Layout (`pageLayout.*`)

- Before exporting to PDF/HTML or handing off executive workbooks, configure `pageLayout.orientation`, `pageLayout.size`, `pageLayout.margins`, `pageLayout.printArea`, `pageLayout.printTitles`, `pageLayout.scaleToFit`, `pageLayout.breaks`, `pageLayout.headerFooter`, `pageLayout.printGridlines`, and `pageLayout.printHeadings`.
- Verify wide tables fit cleanly onto readable pages (typically landscape, fit-to-1-page-wide) without orphaned trailing columns.
