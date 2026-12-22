---
name: gridcraft-modeling-and-formulas
description: Builds and audits dynamic spreadsheet models (.xlsx) with live formulas, structured tables, named ranges, precedent/dependent tracing, and calc-oracle verification in GridCraft.
---

# GridCraft Modeling & Formula Discipline

Build auditable, recalculable workbooks so every change to an input automatically propagates through the model.

## 1. Zero Hardcoded Calculated Values

- Every total, subtotal, variance, growth rate, ratio, lookup, or KPI **must** be a live Excel-compatible formula rather than a number computed in prose and pasted as a constant.
- Discover and verify exact function syntax among GridCraft's 1,033 built-in functions using `formulas.functions` (or `gridcraft-cli functions --search X`) before writing complex expressions (`formulas.insertFunction`, `formulas.autoSum`).

## 2. Clean Workbook Architecture

1. **Separate Layers** — Group sheets or clear zones into **Inputs/Assumptions**, **Calculations**, and **Summary/Outputs** (`sheet.rename`, `sheet.move`, `sheet.tabColor`).
2. **Named Ranges** — Assign readable names to key scalars and lookup ranges via `formulas.defineName` / `formulas.createFromSelection` and keep them tidy with `formulas.nameManager` / `formulas.deleteName`.
3. **Structured Tables** — Promote tabular data into Excel tables using `table.style`, `table.headerRow`, `table.totalRow`, `table.totalFunction`, `table.bandedRows`, and `table.rename` so formulas stay readable and expand cleanly.
4. **Consistent Formatting & Protection** — Apply matching number/currency/percentage/date formats across columns and protect read-only output templates only when requested (`review.protectSheet`, `review.protectWorkbook`).

## 3. Formula Audit & Calc-Oracle Verification

1. Trace upstream and downstream dependencies with `formulas.tracePrecedents` and `formulas.traceDependents`.
2. Inspect `review.workbookStatistics` and scan all calculated ranges for errors (`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, `#N/A`, `#NUM!`).
3. Verify critical calculations independently (`eval` / cached-value oracle) and confirm XLSX round-trip fidelity (`check` discipline: cached values match recalculated results within tolerance) after saving under `/output`.

## Detailed Reference

- Verified `formulas.*`, `table.*`, `sheet.*`, and `review.*` commands, model architecture rules, and calc-audit checklist: [formula-and-audit-discipline.md](references/formula-and-audit-discipline.md)
