# Design System v2.1 (`plugin-agent.figcraft`)

Single-file FigCraft Source of Truth for **all** `plugin-agent` UI/UX (`pa-cockpit` desktop app, in-app icons, Option A hybrid monochrome tokens, reusable Iced `0.14` components, safety modals, and post-`v0.1.0` concepts).

> Aligned with **9 live Google Antigravity Desktop visual references** documented in [Issue #56](https://github.com/TerraSurya/plugin-agent/issues/56). Remote Workspace tab RFC is tracked in [Discussion #58](https://github.com/TerraSurya/plugin-agent/discussions/58).

## Files
- `plugin-agent.figcraft` — Canonical lossless working file (open in FigCraft Desktop).
- `tokens.json` — Exported `Core Surfaces & Ink`, `Semantic & Category Accents`, and `Layout & Metrics` variable collections (`Dark` / `Light` modes).
- `figcraft.connect.json` — **14 Code Connect mappings** linking v2.1 components to `crates/pa-cockpit/src/` and `crates/pa-core/src/`.
- `assets/icons/*.svg` — **30 in-app monochrome UI icons + `app-icon.svg`** strictly for `pa-cockpit` (`iced::widget::svg`), *not* `dwlux` DE system/tray icons.

## Page Blueprint
1. **`00 - Cover & Design Docs`** — Antigravity-aligned v2.1 cover + embedded Markdown rules & 9 reference specs (`design_documents`).
2. **`01 - Foundations & Tokens`** — 4-level surface hierarchy (`#111214` rail / `#000000` inset canvas / `#08090B` grouped cards / `#141519` controls), subtle category accents, 7 registered Text Styles, layout metrics.
3. **`02 - Assets, Icons & Components`** — `pa-cockpit` brand mark (`16`–`128px`), **30 in-app vector icons**, source & platform tiles, full UI kit components (`ProjectContextMenu`, `CreateProjectModal`, stacked `Estimated Context Cost` bar + expanded breakdown).
4. **`03 - Screens (Cockpit & Surfaces)`** — 6 desktop `1280×800` screens (`Plugins Catalog`, `Plugins Installed`, `Project Workspace`, `Diff & Inspector Drawer`, `Settings Modal`, `Project Context Menu & Create Project`) + `v0.2.0`/`v0.3.0` placeholders + conceptual `dwlux` popup reference.
5. **`04 - Prototype & Flows`** — 3 end-to-end user flows (`Onboarding & Context Menu`, `Browse & Inject`, `Safety & Atomic Sync`).
6. **`05 - Handoff, Modals & Specs`** — Tier 1/2/Conflict modals, `CreateProjectModal` (Empty & Selected), `Modal_Delete_Project_Confirm`, Empty/Offline/High-Cost edge states, and Iced `0.14` implementation spec.

## Quick CLI Checks
```bash
figcraft-cli info docs/design/plugin-agent.figcraft --json
figcraft-cli connect publish docs/design/plugin-agent.figcraft --mappings docs/design/figcraft.connect.json --no-system-fonts
figcraft-cli render --no-system-fonts --page "03 - Screens (Cockpit & Surfaces)" --out /tmp/v2_1_screens.png docs/design/plugin-agent.figcraft
```
