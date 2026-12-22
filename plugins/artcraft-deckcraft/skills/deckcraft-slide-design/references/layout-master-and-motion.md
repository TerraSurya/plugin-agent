# Layout, Master, Motion & Review Reference (`deckcraft-cli 0.20.0`)

Always verify parameter names with `deckcraft-cli describe <command>` (or MCP command discovery) before calling unfamiliar commands.

## 1. Verified Command Groups

| Domain | Verified Commands | Notes |
| --- | --- | --- |
| **Files** (`file.*`) | `file.new`, `file.templates`, `file.open`, `file.save`, `file.saveAs`, `file.saveTemplate`, `file.export` | Iterate in `.deckcraft` when refining heavily; export `.pptx`/PDF to `ARTCRAFT_WRITE_ROOT`. |
| **Slides** (`slide.*`) | `slide.new`, `slide.duplicate`, `slide.delete`, `slide.move`, `slide.go`, `slide.next`, `slide.previous`, `slide.first`, `slide.last`, `slide.colorAt` | Manage narrative sequence and verify exact slide order after moves. |
| **Masters** (`master.*`) | `master.insertLayout`, `master.renameLayout`, `master.deleteLayout`, `master.insertPlaceholder`, `master.preserve`, `master.placeholders` | Build reusable slide templates instead of duplicating manual shapes. |
| **Theme & Design** (`design.*`) | `design.theme`, `design.themes`, `design.browseTheme`, `design.colors`, `design.variant`, `design.variants`, `design.fonts`, `design.effects`, `design.background`, `design.hideBackgroundGraphics` | Set consistent palette, font family, and background styling globally. |
| **Shapes** (`shape.*`) | `shape.insert`, `shape.presets`, `shape.action`, `shape.connect`, `shape.freeform`, `shape.sites`, `shape.move`, `shape.resize`, `shape.setBounds`, `shape.rotate` | Use `shape.connect` and `shape.sites` for clean flow diagrams; set explicit bounds to prevent drift. |
| **Tables** (`table.*`) | `table.insertRowAbove`, `table.insertRowBelow`, `table.insertColumnLeft`, `table.insertColumnRight`, `table.deleteRow`, `table.deleteColumn`, `table.merge`, `table.split`, `table.style`, `table.options` | Keep tables compact and scannable; split overflowing tables across slides. |
| **SmartArt** (`smartArt.*`) | `smartArt.nodes`, `smartArt.setNodes`, `smartArt.addNode`, `smartArt.removeNode`, `smartArt.promote`, `smartArt.demote`, `smartArt.layout`, `smartArt.fromText`, `smartArt.toText`, `smartArt.toShapes` | Convert bullet hierarchies into structured visual flows/trees. |
| **Animations** (`animation.*`) | `animation.set`, `animation.add`, `animation.remove`, `animation.move`, `animation.timing`, `animation.options`, `animation.clear`, `animation.painter`, `animation.painterApply`, `animation.list` | Keep sequences minimal and timed consistently; inspect `animation.list` before saving. |
| **Transitions** (`transition.*`) | `transition.set`, `transition.options`, `transition.timing`, `transition.sound`, `transition.applyAll`, `transition.list` | Verify visual smoothness with `deckcraft-cli render-transition` when motion matters. |
| **Review & Comments** (`review.*`, `comment.*`) | `review.accessibility`, `review.spelling`, `review.spellingChange`, `review.compare`, `review.revisions`, `review.accept`, `comment.add`, `comment.reply`, `comment.delete`, `comment.resolve`, `comment.list`, `comment.next`, `comment.prev` | Run accessibility/spelling audits and leave review feedback in comments. |

## 2. Anti-AI-Slop Slide Hygiene

- **One headline idea**: Keep slide titles short and informative (takeaway, not vague label like "Overview").
- **Readable density**: Favor short scannable lines over dense prose paragraphs; leave generous whitespace around every block.
- **No decorative noise**: Every shape, connector, icon, or animation must clarify structure or hierarchy—remove filler boxes and random gradients.
- **Contrast check**: Verify light-on-dark and dark-on-light contrast directly on rendered PNGs, especially over tinted backgrounds or images.

## 3. Rendered Slide QA Checklist

- [ ] Slide count and narrative order match the outline or request.
- [ ] Zero text overflowing containers, wrapping awkwardly onto single-word orphan lines, or clipping at slide edges.
- [ ] No overlapping shapes, labels, tables, or misplaced connectors.
- [ ] Images are visible, crisp, and un-stretched.
- [ ] `review.accessibility` and `review.spelling` checked; unresolved warnings reported.
- [ ] Original source file untouched unless overwrite was explicitly requested.
