# Single-File `.fig` / `.figcraft` Architecture

Treat a single `.fig` or `.figcraft` file as a self-contained **Single Source of Truth** rather than a flat pile of disconnected screens.

## 1. `.fig` Ingestion Checklist

When starting from an existing `.fig` (or `.sketch` / `.xd` / REST JSON) file in the read root:

1. Call `open_file` with the path inside `ARTCRAFT_READ_ROOT`.
2. **Record every import warning** returned in `warnings` (unsupported Figma properties, effects, or vectors). Surface these before promising pixel-exact roundtrips.
3. Run `run_command` `file.fontReport` to identify missing system fonts or fallback faces. (Pass `--no-system-fonts` only when reproducible cross-machine renders are required.)
4. Inspect high-level structure with `inspect_document` (`depth: 2`, `allPages: true` on small files, or `page.list` + per-page `get_node` on large files to avoid truncation).
5. Save a **lossless `.figcraft` working copy** in `ARTCRAFT_WRITE_ROOT` via `save_file` (`path: "<write_root>/<name>.figcraft"`). Keep the original `.fig` untouched.

## 2. Recommended 5–7 Page Blueprint

Organize a single file with predictable pages so both humans and AI agents locate rules, tokens, and screens without scanning thousands of layers:

| Page | Purpose | Key FigCraft Primitives |
| --- | --- | --- |
| `00 - Cover & Design Docs` | Project overview, status, and agent-readable design rules | Cover frame + Markdown `document` layers (`design_documents`) |
| `01 - Foundations & Tokens` | Colors, typography, spacing, radii, shadows, and theme modes | `variable.createCollection` (`Light`/`Dark` or brands), `style.create` (paint/text/effect), `design.configure` |
| `02 - Components & Variants` | Reusable UI kit mapped to codebase components | `component.create`, `component.combineVariants`, `component.addProperty`, `codeConnect` / `sync_mappings` |
| `03 - Screens (Desktop & Mobile)` | Product flows built strictly from instances and tokens | Auto Layout frames, `instance.create`, `variable.bind`, `annotation.*`, `responsive.*` |
| `04 - Prototype & Flows` | Clickable user journeys and transition specs | `proto.*` interactions + Flow Starting Point → `file.exportPrototypeHtml` |
| `05 - Handoff & Specs` | Edge states (empty/loading/error), redlines, and export slices | Slices, `export.add`, notes/annotations, `file.exportMarkdown` |

For user flows, sitemaps, or architecture diagrams, create a companion **board** with `run_command` `file.newBoard` and populate it via `mermaid_to_board` (separate from UI design pages).

## 3. Embedded Markdown Design Documents (`design_documents`)

Store durable design rules inside the file itself so every future AI session automatically inherits project constraints:

- **Write rules**: Create a Markdown document layer on `00 - Cover & Design Docs` using `run_command` `node.create` with `type: "document"` and `markdown: "..."` covering:
  - Product voice & copy rules (concrete terminology, forbidden hype words)
  - Grid, spacing scale, and corner-radius rules
  - Component usage guidelines ("when to use Card vs ListRow")
  - Accessibility & contrast requirements
  - Responsive breakpoint expectations
- **Read rules**: At the start of any design or handoff task, call `design_documents` (with no arguments to read the file's docs plus library guidelines, or `id` for one doc) and follow them strictly.

## 4. Checkpointing, Version History & Drift Checks

- Create named checkpoints before large refactors or AI-driven restyles: `run_command` `file.saveVersion`.
- Inspect or compare history with `version.list`, `version.compare`, and `version.preview`.
- Compare two saved files outside an active MCP session via CLI: `figcraft-cli diff a.figcraft b.figcraft` (exits `1` when counts differ by kind).
- Print structural counts quickly with `figcraft-cli info <file>`.

## 5. Experimental `.fig` Export Caveats

- `save_file` with a path ending in `.fig` (or `export` with `format: "fig"`) writes an **experimental `.fig` copy** built from public format knowledge and leaves the open `.figcraft` document path and dirty state untouched.
- Always treat `.figcraft` as the canonical lossless working file.
- Whenever exporting `.fig`, explicitly report every item in `warnings` to the user and note that third-party apps may not open every feature identically.
