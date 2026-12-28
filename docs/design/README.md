# Plugin Agent Design System v3.0

Open [plugin-agent.figcraft](plugin-agent.figcraft) in FigCraft Desktop. This is the editable master for the v0.9.0 Cockpit design work in [#241](https://github.com/TerraSurya/plugin-agent/issues/241). The Linux examples use [v0.8.1](../releases/v0.8.1.md) as their behavioral baseline. The design version is independent of the Cargo version.

## Find a screen

| Page | Contents |
| --- | --- |
| 00 · Cover & Design Docs | Start here for the design rules, scope and desktop references from [#56](https://github.com/TerraSurya/plugin-agent/issues/56). |
| 01 · Foundations & Tokens | Dark and Light palette sheets, seven text styles and layout metrics. |
| 02 · Assets, Icons & Components | App mark, 28 interface icons, five platform badges, shared controls, local folder entry, group staging, workspace menu, status toast and dependency notice. |
| 03 · Screens (Cockpit & Surfaces) | Ten 1280 × 800 desktop frames. Screens 01–06 cover Catalog, Installed, project overview, Diff & Sync, Settings and project creation. Screens 07 and 10 show the same OpenCode inventory in Dark and Light. Screens 08 and 09 cover project components and the file editor. |
| 04 · Prototype & Flows | Five storyboards. A–C cover project setup, staging and sync. D covers global registration, adoption, rollback and reconciliation on supported hosts. E covers inspecting and editing a project file. |
| 05 · Handoff, Modals & Specs | Risk approvals, inline conflict example, folder picker and path input, project removal, edge states, risk labels, command palette and a separate dwlux concept. |
| 06 · Responsive Cockpit & Focus | [Resize and keyboard handoff](responsive-cockpit.md) for the project inventory and file inspector. Frames 01–07 cover three sizes, file views and pending edits in Dark and Light. |

In page 03's prototype, start **Plugins and inventory** and switch between Catalog, Installed and Manage. Start **Inspect a project file**, choose **Inspect** on the first row and use **Back** to return. These links navigate sample frames. The editor illustrates a dirty navigation prompt. In the app, resolve unsaved changes before leaving.

Use [Cockpit's guide](../cockpit-guide.md) for actual controls. A platform badge indicates a project target. Global management depends on the [host capability table](../plugin-inventory.md). OpenCode only lists declarations. Keep duplicate scopes visible and check load status in OpenCode. Cursor has no global management tab.

## Handoff and planned work

- [tokens.json](tokens.json) contains 81 local variables in three collections. Each mode includes all 50 fields of [Palette](../../crates/pa-cockpit/src/theme.rs) as 56 colors. Each of the six pill pairs has separate background and foreground values. Map snake case to kebab case under `color/`, `cat_*` to `category/*`, `pill_*` to `pill/*-bg` and `pill/*-fg`, and the risk colors to `status/tier1` and `status/tier2`.
- Cockpit uses `color/switch-thumb` on both switch tracks and `color/disabled-text` for inactive controls. Map `fg_subtle` to `color/fg-subtle-aa` for readable secondary text. The original `color/fg-subtle` remains in the approved design for existing references. Run `cargo test --locked -p pa-cockpit theme::tests` to check both palettes. Narrow layouts and focus recovery are tracked in [#284](https://github.com/TerraSurya/plugin-agent/issues/284).
- The Explorer filters (#247), command palette (#249), multi-target matrix (#250), TokenMeter thresholds and risk badges (#252) illustrate future work. Context counts are estimates. Risk labels never grant permission to execute.
- [figcraft.connect.json](figcraft.connect.json) links 27 components to Rust functions. A template names the arguments in declaration order. Where a row is rendered inside a larger view, the link opens its owning function. The [SVG assets](assets/icons/) correspond to [icons.rs](../../crates/pa-cockpit/src/icons.rs).

## Verify a change

Run `python3 tools/check-design.py` from the repository root for the offline check used by CI. It compares both Rust palettes with the exported RGBA values, checks Code Connect targets against the master and Rust declarations, and matches each SVG to its embedded constant. It reads the literal color expressions in `theme.rs`. Update the checker and its tests if you introduce another constructor.

The contrast checks require 4.5:1 for the tested text, button and badge pairs and 3:1 for the switch thumb on both tracks. Run `python3 -m unittest discover -s tests -p test_design.py -v` to exercise the failure cases in temporary copies. Keep the desktop review for focus, clipping and visual quality.

Use FigCraft CLI 0.21.0 or a compatible version from the repository root. Save any Desktop edits before publishing mappings. Publishing updates the master in place. Inspect the resulting diff and reopen the file before committing.

```bash
set -euo pipefail
file=docs/design/plugin-agent.figcraft
out=$(mktemp -d)
figcraft-cli connect publish "$file" --mappings docs/design/figcraft.connect.json --no-system-fonts
figcraft-cli info "$file" --json > "$out/info.json"
jq -e '.missingFonts == [] and (.pages | length) == 7' "$out/info.json"
jq -r '.pages[].name' "$out/info.json" | while IFS= read -r page; do
  figcraft-cli render --no-system-fonts --page "$page" --out "$out/$page.png" "$file"
done
printf '%s\n' '[{"command":"variable.export","params":{"format":"json"}}]' > "$out/export.json"
figcraft-cli run --no-system-fonts --in "$file" "$out/export.json" | jq -r .result.text > "$out/tokens.json"
diff -u docs/design/tokens.json "$out/tokens.json"
```

Review page 03 at full size in Desktop. Compare the spacing, typography and status labels on screens 07 and 10. Follow the two prototype routes and inspect both the empty and populated Create Project examples on page 05. Record visual approval separately from the automated checks.
