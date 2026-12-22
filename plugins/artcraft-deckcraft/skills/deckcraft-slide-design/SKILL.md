---
name: deckcraft-slide-design
description: Designs polished, non-cluttered PowerPoint (.pptx) and DeckCraft (.deckcraft) slide decks using slide masters, themes, visual hierarchy, SmartArt, tables, transitions, animations, accessibility checks, and rendered visual QA.
---

# DeckCraft Slide Design

Follow this craft discipline so decks communicate clearly and look intentionally designed—never like generic walls of bullet points.

## 1. Theme & Master First

1. Inspect existing styling (`design.themes`, `design.colors`, `design.fonts`, `design.effects`, `design.variants`, `master.placeholders`) before building slides.
2. Adjust palette, font pairing, or custom layouts at the **theme/master** layer (`design.theme`, `design.colors`, `design.fonts`, `master.insertLayout`, `master.insertPlaceholder`, `master.preserve`) so changes propagate consistently across the deck.
3. Hide distracting background chrome on title/section dividers with `design.hideBackgroundGraphics` where appropriate.

## 2. Anti-Clutter & Visual Rhythm

1. **One Core Takeaway Per Slide** — Draft crisp action titles and concise scannable copy; split dense topics across two slides rather than shrinking text below comfortable reading size.
2. **Vary Layout Archetypes** — Avoid repeating the exact same text-box layout on consecutive slides. Alternate cleanly between:
   - Hero / section divider slides
   - Structured tables (`table.insertRowBelow`, `table.merge`, `table.style`, `table.options`)
   - Process / hierarchy diagrams (`smartArt.fromText`, `smartArt.layout`, `smartArt.addNode`, `smartArt.promote`/`demote`)
   - Connected callouts & shapes (`shape.presets`, `shape.connect`, `shape.setBounds`, `shape.move`, `shape.resize`)
   - Visual focal slides (`picture.*` + brief caption)
3. **Generous Whitespace & Alignment** — Keep consistent outer margins, align sibling elements on shared edges, and verify aspect ratios on pictures/icons.

## 3. Motion, Accessibility & Review

- **Purposeful Motion**: Use subtle, consistent slide transitions (`transition.set`, `transition.timing`, `transition.applyAll`) and restrained element animations (`animation.set`, `animation.add`, `animation.timing`, `animation.list`). Clear unused clutter with `animation.clear`.
- **Quality & Review Checks**: Run `review.accessibility` and `review.spelling` on finished decks. Use `comment.add`, `comment.reply`, `comment.resolve`, and `comment.list` for structured review notes instead of dropping temporary text boxes on slides.

## 4. Mandatory Visual Critique Loop

1. Render modified/representative slides (and `render-transition` frames when motion changed).
2. Inspect rendered images for clipped text, overlapping shapes, cramped tables, illegible contrast, or misaligned placeholders.
3. Fix defects at the layout/bounds/theme level and re-render before finishing.

## Detailed Reference

- Verified `slide.*`, `master.*`, `design.*`, `shape.*`, `table.*`, `smartArt.*`, `animation.*`, `transition.*`, `review.*`, and `comment.*` commands, density targets, and visual QA checklist: [layout-master-and-motion.md](references/layout-master-and-motion.md)
