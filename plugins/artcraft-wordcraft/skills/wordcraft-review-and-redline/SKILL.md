---
name: wordcraft-review-and-redline
description: Performs collaborative DOCX review, redlining with tracked changes and attributed comments, Print Markup PDF/PNG export, mail-merge generation, and strict structural/render validation in WordCraft.
---

# WordCraft Review, Redline & Mail-Merge

Use this skill for legal/editorial redlining, multi-author review cycles, data-driven mail-merge documents, and strict pre-delivery validation.

## 1. Tracked Changes & Comment Discipline

1. **Always Work on a Copy** — Never alter or overwrite the incoming source DOCX unless explicitly asked; save redlined outputs to a clearly named copy inside `ARTCRAFT_WRITE_ROOT` (e.g., `contract-redlined.docx`).
2. **Attribute Every Change** — Enable `review.trackChanges` before making redline edits and pass an explicit author name (`--author NAME` when running CLI/MCP). Inspect existing comments first with `review.comments`.
3. **Structured Commenting** — Use `review.newComment`, `review.reply`, `review.editComment`, `review.resolveComment`, `review.nextComment`, `review.previousComment`, and `review.deleteComment` to anchor feedback to the exact clause or paragraph. Explain *why* a change is proposed rather than silently altering intent.
4. **Never Auto-Accept Unasked** — Do not run `review.acceptAll` (or strip revision history) unless the user explicitly requests a finalized clean copy. When both deliverables are requested, save the **redlined** copy first and produce the **clean** accepted copy separately.

## 2. Print Markup & Final Export

- Export a **Print Markup** review artifact (`file.printMarkup`, or `wordcraft-cli convert <in> <out> --markup`) so reviewers see comments beside each page and tracked changes rendered in PDF/PNG (or a comment list in HTML/MD/TXT).
- Use `--update-fields` when converting/exporting so unlocked dynamic fields (TOC, dates, cross-references) reflect final content. If document protection blocks field updates, report the warning clearly.
- For sensitive documents, keep `file.encrypt` in mind when encryption is requested, and verify recipients can open the intended format (`.docx`, `.pdf`, `.xml` / Flat OPC / WordML 2003).

## 3. Mail-Merge Automation

1. Keep recipient data files strictly inside `ARTCRAFT_READ_ROOT` and write merged outputs into `ARTCRAFT_WRITE_ROOT`.
2. Inspect and verify field mapping before generating outputs: `mailings.start`, `mailings.recipients`, `mailings.editRecipients`, `mailings.filterRecipients`, `mailings.sortRecipients`, `mailings.matchFields`, `mailings.insertField`, `mailings.addressBlock`, `mailings.greetingLine`, and `mailings.rules`.
3. Render or inspect sample merged records (first, last, and an edge-case row with missing/long fields) to catch layout overflow or unresolved placeholders before delivering the full batch.

## 4. Strict Validation Gate

- Run structural integrity check (`wordcraft-cli validate <file> --json`: exit `0` pass, `1` fail, `2` incomplete, `3` usage/IO).
- Run strict render check (`file.strictReport`, or `convert --strict` / `render --strict` for PDF/PNG; exits `3` with a JSON report on stderr if any glyph cannot be drawn or any picture is missing/undecodable).
- Report the saved file paths, author name used, comment/revision counts, field-update warnings, and validation exit status.
