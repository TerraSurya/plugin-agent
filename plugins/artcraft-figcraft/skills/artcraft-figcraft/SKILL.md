---
name: artcraft-figcraft
description: Designs, inspects, audits, prototypes, and hands off UI/UX files in .figcraft, .fig, .sketch, .xd, .svg, and Mermaid boards, including design systems (variables, styles, components, variants), auto layout, Code Connect, visual diffing, and multi-format export.
---

# FigCraft

Use FigCraft as a structured, engine-first design environment rather than guessing layouts from static screenshots or drawing loose primitives.

## Engine Execution Discipline

1. **Coordinates & Auto Layout** — Coordinates are page units (`1 unit = 1 px` at 100% zoom), `x` right, `y` down. `create_node` and `set_properties` take `x`/`y` **relative to the parent frame** (groups do not count; omit parent for page coordinates). Inside an auto-layout frame, position children with `layout` (`horizontal|vertical|grid`), `gap`, `padding`, `mainAlign`, `crossAlign`, `wrap`, and `sizingH`/`sizingV` (`fixed|hug|fill`) rather than manual `x`/`y`.
2. **Colors & Atomic Batching** — Pass colors as `"#RRGGBB"` or `"#RRGGBBAA"`. Group multi-step edits with `batch` (`onError: "abort"`) so everything commits as one undo step and rolls back cleanly on error. Name earlier steps with `"as": "card"` and link them in later steps using `{"$ref": "card"}` (or `{"$step": n}` and optional `"field"`).
3. **Discover Before Calling** — Use `list_commands` with a `filter` (e.g., `"variable"`, `"style"`, `"component"`, `"proto"`, `"design"`; add `brief: true` to scan quickly) before invoking `run_command`.
4. **Fonts & Warnings** — Check `warnings` returned by `create_node`, `set_properties`, and `open_file`. Run `run_command` `file.fontReport` after opening imported files so missing fonts and fallbacks are visible before making layout edits.
5. **Folder Boundaries & Lossless Working Copy** — File access is confined to the configured read and write roots (`ARTCRAFT_READ_ROOT` / `ARTCRAFT_WRITE_ROOT`). Never modify original source files in place unless asked. Open `.fig` (or `.sketch`/`.xd`) from the read root, inspect `warnings`, and immediately save a lossless `.figcraft` working copy into the write root. Use `save_file` ending in `.fig` (or `export` `format: "fig"`) only for experimental handback copies, and always report returned `warnings`.
6. **Live Window vs Headless** — This MCP server runs with `--when-closed headless`: if FigCraft Desktop is open with *Preferences › AI agents* enabled (and its agent folders lie inside the configured roots), calls drive the open window live; otherwise they run in an isolated headless engine session. Call `agent_folders` or `inspect_ui` when you need to confirm which mode is active.

## Workflow Router

Read the matching reference before executing complex work:

- **Maximizing a single `.fig` / `.figcraft` file** (ingestion checklist, 5–7 page blueprint, embedded Markdown `design_documents`, version history, experimental `.fig` export caveats): [single-file-architecture.md](references/single-file-architecture.md)
- **Design systems, UI authoring & anti-AI-slop review** (Variables & Light/Dark modes, Styles, Component Sets/Variants/Properties, phased `batch` authoring, `design.audit` → `design.fix` → manual polish, comment collaboration): [design-system-and-authoring.md](references/design-system-and-authoring.md)
- **Design-to-code handoff, Code Connect, boards & export** (8-step `design_context` pipeline, `component_mappings`/`sync_mappings`, `export_assets`, `compare_design`, `mermaid_to_board`, multi-format export matrix): [design-to-code-and-handoff.md](references/design-to-code-and-handoff.md)

## Mandatory Verification Checklist

1. After major mutations, call `inspect_document` or `get_node` to verify hierarchy, sizing, auto layout, bound variables, and component instances.
2. Run `run_command` `design.audit` on the target you created or modified (not unrelated pages), run `design.fix` for mechanical issues, resolve judgment issues (real copy, semantic layer names, overflow, unnecessary gradients), and re-audit until zero fixable high findings remain.
3. Call `screenshot` on the modified frame/page and visually inspect the rendered image before finishing.
4. Save the working `.figcraft` copy inside the configured write root and report the saved path, changed frame IDs, audit summary, and any `.fig` import/export or font `warnings`.
