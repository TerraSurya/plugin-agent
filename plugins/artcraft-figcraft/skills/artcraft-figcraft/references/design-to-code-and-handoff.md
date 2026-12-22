# Design-to-Code, Code Connect, Boards & Multi-Format Export

Adapted from the structured Figma handoff pipeline (`figma-implement-design`, `figma-code-connect`, `figma-use-figjam`) and mapped to FigCraft 0.21.0 MCP tools.

## 1. 8-Step Design-to-Code Pipeline

Never guess CSS from a screenshot alone. Follow this sequence to build production code with 1:1 fidelity:

1. **Fetch Structured Context (`design_context`)**
   - Call `design_context {}` (or pass `ids` / `scope`).
   - Check `target.source`: if it is `"page"` and nothing was selected, confirm with the user which frame to build unless the full page is requested.
   - If `truncated` is returned, paginate by calling `design_context` with the child `ids` you still need.
   - Treat **`explicit`** properties as the design specification. Treat **`derived`** properties as layout outcomes—express them with native layout (Flexbox/Grid, SwiftUI/Compose stacks, `hug`/`fill` semantics) instead of hard-coding pixel positions.
   - Never silently drop **`unsupported`** entries; approximate as closely as the platform allows and document them.
2. **Read Design Rules & Annotations**
   - Call `design_documents` to load project guidelines stored in the file (plus library docs).
   - Run `run_command` `annotation.list` `{"page": <page_id>}` and keep annotations attached to layers inside the target tree for interaction notes, states, and edge cases.
3. **Reuse Mapped Code Components (`component_mappings` & `sync_mappings`)**
   - Call `component_mappings` (and `component_mappings {"unmapped": true}` to find components lacking mappings).
   - Whenever a layer has `code`, reuse its `importPath`, `code` snippet, and `notes`—**never rebuild its children manually**.
   - Search the target codebase for any `unmapped` components before creating new ones.
   - If the repo has a `figcraft.connect.json` with mappings not yet shown, **ask the user before calling `sync_mappings {"direction": "import", "path": "<abs_or_root_path>/figcraft.connect.json"}`** because `import` mutates the design document (one undo step).
4. **Map Tokens First (Avoid Hardcoded Values)**
   - Read each layer's `tokens` references for variables and shared styles.
   - Prefer the variable's `codeSyntax` or matching project token (CSS custom property, Tailwind theme token, design-token constant). Fall back to raw resolved values only when no token exists.
5. **Export Real Assets (`export_assets`)**
   - Call `export_assets {"ids": [...], "dir": "<project_asset_dir>"}` (use `dryRun: true` first to preview).
   - Use exported original image bytes and SVGs—never screenshots or hand-redrawn stand-ins.
   - Check each asset's `source`: if it is `"rendered"`, apply listed `adjustments` in code. Review `skipped` and `fonts` (fonts are not exported; verify the project provides and licenses them).
   - If `truncated`, call `export_assets` again with the remaining `ids`.
6. **Follow Responsive Rules**
   - Inspect `responsive.versions` (same screen across breakpoints) and `responsive.rules`. Read sibling breakpoint frames with `design_context {"ids": [...]}`.
   - When `responsive.explicit` is `false`, do not invent undocumented breakpoints—follow existing constraints, sizing, and annotations, and note it in the report.
7. **Visual Verification (`compare_design`)**
   - When a browser capture of the built UI is available, resize the browser to the frame's exact CSS pixel `viewport`, capture the page to a file inside the allowed root, and call `compare_design {"id": <frame_id>, "image": "<capture_path>"}` one frame at a time.
   - Fix reported `differences` (largest first; a layer appears when ≥ 2% of its pixels differ) and re-compare. Do not chase a 100% pixel score due to font antialiasing differences. Delete temporary captures afterward.
   - If no browser tool is available, explicitly state that pixel comparison was not run.
8. **Write a Complete Handoff Report**
   - List files changed, components reused vs newly created, `unsupported` approximations, assumptions made for `missing` specs, asset/font caveats, and whether `compare_design` was executed.

## 2. Flowchart & Architecture Boards (`mermaid_to_board`)

1. Open or create a board file with `run_command` `file.newBoard` (Mermaid conversion works on boards only, not standard design pages).
2. Call `mermaid_to_board` with `source` (directions `TD`, `TB`, `BT`, `LR`, `RL`).
   - Supported node shapes map to editable shapes with live attached connectors (rectangle, rounded, stadium, circle, diamond, hexagon, database, subroutine, parallelograms, trapezoids).
   - Unsupported constructs (other diagram types, subgraphs, classes, inline styles) are rejected without placing partial nodes.
3. Inspect with `screenshot` and save the board `.figcraft` file into `ARTCRAFT_WRITE_ROOT`.

## 3. Multi-Format Export Matrix

Use the `export` MCP tool (or matching `file.export*` commands) to produce multiple deliverables from a single `.figcraft` file:

| Deliverable | Tool / Command | Key Options & Notes |
| --- | --- | --- |
| Raster previews / assets | `export` (`png`, `jpg`, `webp`) | `scale`, `size`, `quality`, `colorProfile`, `contentsOnly`, `includeBoundingBox` |
| Web vectors / icons | `export` (`svg`) | `svgOutlineText`, `svgIdAttribute`, `svgSimplifyStroke` |
| Print-ready PDF | `export` (`pdf`) or `file.exportFramesPdf` | `bleed`, `cropMarks`, `bleedMarks`, `cmyk`, `outputIntent` |
| Android Vector Drawable | `export` (`xml`) | `vdCompat`, `svgIdAttribute`; check returned `warnings` |
| Interactive Prototype | `run_command` `file.exportPrototypeHtml` | Exports linked `proto.*` flows as standalone HTML |
| Markdown Design Spec | `run_command` `file.exportMarkdown` | Extracts document/spec content as Markdown |
| Design Tokens (JSON) | `run_command` `variable.export` | Share tokens with CSS/Tailwind/build pipelines |
| Experimental Figma Copy | `export` (`fig`) or `save_file` ending in `.fig` | Experimental; always report `warnings` and keep `.figcraft` as source of truth |
| Headless Scripted Batch | `figcraft-cli run script.json --out out.figcraft` | Useful for CI or non-MCP environments |
