# Styles, Tables, Layout & Long-Form References (`wordcraft-cli 0.21.0`)

Use the WordCraft command catalogue to verify exact parameter schemas before calling any command.

## 1. Verified Command Groups

| Domain | Verified Commands | When to Use |
| --- | --- | --- |
| **Styles** (`styles.*`) | `styles.list`, `styles.apply`, `styles.create`, `styles.modify`, `styles.updateToMatch`, `styles.delete`, `styles.manage`, `styles.setVisibility`, `styles.pane`, `styles.addToGallery` | Enforce consistent Heading, Normal, Quote, Table, and List formatting instead of inline overrides. |
| **Outline** (`outline.*`) | `outline.promoteToHeading1`, `outline.promote`, `outline.demote`, `outline.demoteToBody`, `outline.level`, `outline.moveUp`, `outline.moveDown`, `outline.expand`, `outline.collapse`, `outline.toggle` | Reorganize report sections and keep heading levels contiguous (`H1` → `H2` → `H3`). |
| **Tables** (`table.*`) | `table.viewGridlines`, `table.insertRowAbove`, `table.insertRowBelow`, `table.insertColumnLeft`, `table.insertColumnRight`, `table.deleteRow`, `table.deleteColumn`, `table.deleteTable`, `table.deleteCells`, `table.merge` | Build and edit structured data grids without space/tab alignment hacks. |
| **Layout** (`layout.*`) | `layout.margins`, `layout.orientation`, `layout.size`, `layout.columns`, `layout.break`, `layout.lineNumbers`, `layout.hyphenation`, `layout.manualHyphenation`, `layout.fitOnePage`, `layout.pageSetup` | Configure page geometry, landscape wide-table sections, columns, and clean section breaks. |
| **References** (`references.*`) | `references.toc`, `references.updateToc`, `references.removeToc`, `references.addText`, `references.footnote`, `references.endnote`, `references.convertNotes`, `references.nextFootnote`, `references.notes`, `references.caption` | Keep TOC, footnotes, endnotes, and figure/table captions dynamic and updatable. |
| **Equations** (`equation.*`) | `equation.edit`, `equation.exit`, `equation.type`, `equation.insertStructure`, `equation.insertSymbol`, `equation.move`, `equation.backspace`, `equation.delete`, `equation.deleteSurrounding`, `equation.enter` | Insert real editable math structures rather than pasted ASCII or blurry screenshots. |
| **Micro-typography** (`text.*`) | `text.pageBreak`, `text.columnBreak`, `text.nbsp`, `text.nbHyphen`, `text.optionalHyphen`, `text.emDash`, `text.ellipsis`, `text.copyright`, `text.registered`, `text.trademark` | Keep units/names attached across line wraps and use crisp typographic punctuation. |

## 2. Long-Form Document Blueprint

1. **Cover / Title Page** — Distinct title, subtitle, author/date metadata; follow with a section break (`layout.break`) so page numbering starts cleanly in the body.
2. **Front Matter (optional)** — Executive summary, dynamic Table of Contents (`references.toc`), and lists of figures/tables when the document exceeds ~5 pages.
3. **Numbered Body Sections** — Consistent `H1` → `H2` → `H3` outline with short scannable paragraphs, captioned figures/tables (`references.caption`), and real footnotes (`references.footnote`).
4. **Wide Tables / Appendices** — Place wide tables in a dedicated landscape section (`layout.break` + `layout.orientation`) rather than shrinking body text to unreadable sizes.
5. **Final Field Pass** — Run `references.updateToc` (or `--update-fields` on export/convert) after the last content edit.

## 3. Page-Render Audit Checklist

- [ ] No blank trailing pages caused by extra `text.newParagraph` lines after a table or page break.
- [ ] No orphaned headings stranded at the bottom of a page without following body text.
- [ ] No table overflowing page margins or clipping text inside narrow columns.
- [ ] Headers, footers, and page numbers match section intent (cover omitted or distinct, body continuous).
- [ ] `file.strictReport` (or `convert --strict` / `render --strict`) reports zero missing glyphs or undecodable images.
- [ ] TOC page numbers match actual rendered page numbers after the final update pass.
