# Formula, Table & Audit Reference (`gridcraft-cli 0.20.0`)

GridCraft exposes 783 commands and 1,033 formula functions. Verify exact schemas via `commands --search X` and `functions --search X` before executing unfamiliar calls.

## 1. Verified Command Groups

| Domain | Verified Commands | Purpose |
| --- | --- | --- |
| **Files** (`file.*`) | `file.new`, `file.open`, `file.save`, `file.saveAs`, `file.close`, `file.exportCsv`, `file.exportHtml`, `file.properties`, `file.options` | Open from `/input`, save `.xlsx` or exports under `/output`. |
| **Sheets** (`sheet.*`) | `sheet.rename`, `sheet.move`, `sheet.moveColumns`, `sheet.tabColor`, `sheet.hide`, `sheet.unhide`, `sheet.activate`, `sheet.next`, `sheet.previous`, `sheet.read` | Structure multi-sheet models cleanly and color-code input/calc/output tabs. |
| **Formulas** (`formulas.*`) | `formulas.autoSum`, `formulas.insertFunction`, `formulas.functions`, `formulas.defineName`, `formulas.deleteName`, `formulas.nameManager`, `formulas.createFromSelection`, `formulas.pasteName`, `formulas.tracePrecedents`, `formulas.traceDependents` | Author dynamic formulas, manage named ranges, and trace formula graphs. |
| **Tables** (`table.*`) | `table.rename`, `table.style`, `table.headerRow`, `table.totalRow`, `table.totalFunction`, `table.bandedRows`, `table.bandedColumns`, `table.firstColumn`, `table.lastColumn`, `table.convertToRange` | Build resilient tabular ranges with automatic header/total behavior. |
| **Review** (`review.*`) | `review.newNote`, `review.newComment`, `review.replyComment`, `review.resolveComment`, `review.deleteComment`, `review.showNote`, `review.protectSheet`, `review.unprotectSheet`, `review.protectWorkbook`, `review.workbookStatistics` | Document formula assumptions in notes/comments and gather workbook metrics. |

## 2. Model Quality Rules

- **Zero hardcoded totals/ratios**: Every derived cell must hold a formula referencing inputs or upstream calc cells.
- **No magic numbers buried in formulas**: Move tax rates, discounts, FX rates, and growth assumptions into clearly labeled Input cells (or named ranges).
- **Safe denominators**: Guard ratios and percentage changes against divide-by-zero cleanly when zero denominators are plausible.
- **Stable units & headers**: Label units explicitly (e.g., `USD`, `IDR`, `%`, `kg`) in column headers or adjacent rows.

## 3. Calc-Oracle & Round-Trip Audit Checklist

- [ ] `review.workbookStatistics` matches expected sheet, table, formula, and cell counts.
- [ ] Zero `#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, `#N/A`, or `#NUM!` cells anywhere in calculated sheets.
- [ ] Perturbing a key input cell in a scratch check confirms downstream outputs recalculate as expected.
- [ ] `gridcraft-cli eval` / `gridcraft-cli check` (when run via CLI) reports zero cached-value vs recalculated drift beyond tolerance (`1e-9`) and clean XLSX round-trip fidelity.
- [ ] Saved `.xlsx` copy reopened from `/output` preserves formulas, formatting, tables, and sheet names.
