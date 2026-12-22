---
name: artcraft-deckcraft
description: Core DeckCraft MCP workflow for inspecting, creating, editing, converting, and rendering PowerPoint (.pptx) and DeckCraft (.deckcraft) presentations safely within configured read/write folders.
---

# DeckCraft

Use DeckCraft as a structured, command-driven presentation engine rather than guessing slide geometry or flattening designs into static images.

## Engine Execution Discipline

1. **Inspect & Discover First** — For existing decks, inspect slides, layouts, and theme (`info` equivalent) before making edits. For new decks, sketch the slide sequence first. Discover available commands and parameter schemas (`commands` / `describe`) before invoking mutating commands across `file.*`, `slide.*`, `master.*`, `design.*`, `shape.*`, `table.*`, `smartArt.*`, `animation.*`, `transition.*`, `review.*`, and `comment.*`.
2. **Folder Boundaries & Lossless Working Copy** — File access is confined to `ARTCRAFT_READ_ROOT` (read) and `ARTCRAFT_WRITE_ROOT` (write). When doing multi-pass edits, save intermediate iterations as lossless `.deckcraft` (`file.saveAs`) inside the write folder and export final deliverables (`.pptx` or PDF) via `file.export` without overwriting the source unless explicitly asked.
3. **Preserve Masters & Themes** — Reuse existing templates (`file.templates`), themes, and slide layouts instead of deleting placeholders and recreating identical rectangles on every slide.

## Workflow Router

- **Slide visual design, masters/themes, SmartArt, tables, transitions/animations, accessibility & review QA** → load `deckcraft-slide-design`

## Mandatory Verification Checklist

1. Render representative slides (or every slide on compact decks) after edits (`render` / image export).
2. Verify slide order, readable typography, visible/unclipped images, zero text overflow or shape overlap, and intact theme contrast.
3. When transitions were added or modified, spot-check transition frames (`render-transition`).
4. Report the saved output path inside the write folder, slide count, exported format(s), and any visual or accessibility findings.
