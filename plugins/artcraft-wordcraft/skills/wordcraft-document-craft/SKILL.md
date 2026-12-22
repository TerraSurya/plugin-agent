---
name: wordcraft-document-craft
description: Authors polished, well-structured Word documents (.docx) such as reports, proposals, theses, letters, and SOPs using semantic styles, clean tables, page layout controls, TOC, footnotes, equations, and visual page audits.
---

# WordCraft Document Craft

Follow this discipline when authoring new DOCX files or overhauling layout so documents look intentionally typeset rather than generated with ad-hoc bold/size overrides.

## Authoring Rules (Anti-AI-Slop)

1. **Outline & Semantic Styles First** — Check existing styles (`styles.list`) and build or modify reusable definitions (`styles.create`, `styles.modify`, `styles.updateToMatch`) before writing body content. Structure headings with `styles.apply` and `outline.promoteToHeading1`, `outline.promote`, `outline.demote`, and `outline.level` so navigation panes and automatic TOCs stay live.
2. **Clean, Proportional Tables** — Use dedicated table commands (`table.insertRowAbove`, `table.insertRowBelow`, `table.insertColumnLeft`, `table.insertColumnRight`, `table.deleteRow`, `table.deleteColumn`, `table.merge`) instead of manual tabs or space-aligned text. Keep column widths proportional, mark clear header rows, align numbers right and text left, and avoid awkward mid-row page breaks.
3. **Deliberate Page Setup & Breaks** — Configure `layout.pageSetup`, `layout.margins`, `layout.orientation`, `layout.size`, and `layout.columns` before fine-tuning content. Use `layout.break` (section/page breaks) and `text.pageBreak` / `text.columnBreak` instead of stacking blank paragraphs to push content onto the next page.
4. **Long-Form Apparatus** — Use native `references.toc` and `references.updateToc` for tables of contents, `references.footnote` / `references.endnote` for notes, `references.caption` for numbered figures/tables, and `equation.insertStructure` / `equation.insertSymbol` for mathematical formulas.
5. **Typography & Whitespace** — Use nonbreaking spaces (`text.nbsp`), nonbreaking hyphens (`text.nbHyphen`), proper em dashes (`text.emDash`), and typographic ellipses (`text.ellipsis`) where appropriate. Control hyphenation and spacing via paragraph/style properties rather than manual line breaks.

## Visual Critique Loop

1. Render representative pages (`file.exportPng` / `file.exportPdf` and `file.strictReport`).
2. Inspect title/cover spacing, heading hierarchy, orphan/widow headings, table alignment/wrapping, page-number continuity across sections, and blank trailing pages.
3. Fix layout defects at the style or break level and re-render affected pages before reporting completion.

## Detailed Reference

- Verified `styles.*`, `outline.*`, `table.*`, `layout.*`, `references.*`, and `equation.*` command groups, long-form blueprint, and visual audit checklist: [styles-tables-and-references.md](references/styles-tables-and-references.md)
