# Design System (`plugin-agent.figcraft`)

Single-file FigCraft Source of Truth for **all** `plugin-agent` UI/UX, brand marks, icons, monochrome tokens (`dwlux` Dark/Light), reusable Iced `0.14` components, safety modals, and post-v0.1.0 references.

## Files
- `plugin-agent.figcraft` — Canonical lossless working file (open in FigCraft Desktop).
- `tokens.json` — Exported `Core Monochrome`, `Semantic Status`, and `Metrics` variable collections.
- `figcraft.connect.json` — Code Connect mappings linking design components to `crates/pa-cockpit/` and `crates/pa-core/`.

## Page Blueprint
1. **`00 - Cover & Design Docs`** — Project cover + embedded Markdown rules (`design_documents`).
2. **`01 - Foundations & Tokens`** — Monochrome Dark/Light variables, functional status accents, typography scale.
3. **`02 - Assets, Icons & Components`** — Scalable app icons (`16`–`128px`), monochrome icon set, UI kit components.
4. **`03 - Screens (Cockpit & Surfaces)`** — `v0.1.0` desktop screens (`1280×800`), `dwlux` applet wireframe (`360×400`), `v0.2.0`/`v0.3.0` placeholders.
5. **`04 - Prototype & Flows`** — End-to-end user flow overview.
6. **`05 - Handoff, Modals & Specs`** — Tier 1/2 & Conflict modals + empty/offline/over-budget edge states.

## Quick CLI Checks
```bash
figcraft-cli info docs/design/plugin-agent.figcraft
figcraft-cli diff old.figcraft docs/design/plugin-agent.figcraft
figcraft-cli render --no-system-fonts --page "03 - Screens (Cockpit & Surfaces)" --out /tmp/screens.png docs/design/plugin-agent.figcraft
```
