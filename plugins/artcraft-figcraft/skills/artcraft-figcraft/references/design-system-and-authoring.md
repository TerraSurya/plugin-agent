# Design System & Authoring Workflows

Adapted from the modular Figma agent workflow (`figma-use` → `figma-generate-library` → `figma-generate-design`) and mapped directly onto FigCraft 0.21.0 MCP tools and commands.

## 1. Phase-by-Phase Execution (No Monolithic Dumps)

Never try to generate an entire design system and all application screens in a single giant call. Announce a concise phase checklist and execute incrementally:

### Phase 1 — Foundations: Variables & Modes
1. Inspect existing variables first: `run_command` `variable.list` and `style.list`.
2. Create a collection with explicit modes:
   - `variable.createCollection` `{"name": "Core colours", "modes": ["Light", "Dark"]}`
3. Create semantic variables with per-mode values (and optional `codeSyntax` when targeting a codebase):
   - `variable.create` for `color/bg`, `color/surface`, `color/fg`, `color/fg-muted`, `color/border`, `color/primary`, `color/danger`, etc.
   - Add numeric tokens for spacing and radii when needed.
4. Configure the file's audit preset and rules early:
   - `design.rules` to inspect available checks and presets.
   - `design.configure` (`preset`, `grid`, `radii`, `brand`, `disabled`) so `design.audit` enforces your design system.
5. Export/backup token sets with `variable.export` (or import an existing token JSON with `variable.import`).

### Phase 2 — Shared Paint, Text & Effect Styles
1. Create reference swatches (or typographic samples) on `01 - Foundations & Tokens`.
2. Create styles with `style.create` (`type: "paint" | "text" | "effect"`, `name: "Core/Primary"`, `from: <node_id>`).
3. Bind variables inside styles with `style.bind` so mode switches propagate automatically.
4. Keep hierarchy clean (`Core/Heading/H1`, `Core/Body/Regular`, `Core/Caption`).

### Phase 3 — Components, Variants & Component Properties
Repeated UI (buttons, inputs, cards, list rows, navbars, tab bars, badges, icons) **must** be built as components, never copy-pasted frames:

1. Build the base layer with Auto Layout, styles, and bound variables (`variable.bind` `{"ids": [...], "field": "fill", "variable": <id>}`).
2. Convert to a main component via `component.create` (or `create_node` with `type: "component"`).
3. Build states/sizes as variants named `Property=Value` (e.g., `Variant=Primary, State=Default`, `Variant=Primary, State=Hover`, `Variant=Secondary, State=Default`).
4. Combine mains into a component set with `component.combineVariants`. Add extra variants with `component.addVariant` `{"id": <set_or_variant>}`.
5. Expose editable content and toggles with `component.addProperty` (`type: "text" | "boolean" | "instanceSwap"`, `layer`) on the set, then bind matching layers in sibling variants using `component.bindProperty` `{"layer": <id>, "property": <prop>}`.
6. Reuse components everywhere with `instance.create` `{"component": <id>, "parent": <id>}` and override values via `instance.setProperties`.
7. Verify mode switching by calling `variable.setMode` on a preview frame and checking Light and Dark renders.

### Phase 4 — Section-by-Section Auto Layout Screen Authoring
1. Read `design_documents` and `component.list` first. Reuse existing components and tokens; never drop loose hex codes or rebuild a component from rectangles unless explicitly requested.
2. Build one screen section per atomic `batch` (`onError: "abort"`), linking created parents and children with `"as"` and `{"$ref": "..."}`:
   ```json
   [
     {"command": "node.create", "as": "card", "params": {"type": "frame", "name": "PricingCard", "props": {"layout": "vertical", "gap": 16, "padding": 24, "cornerRadius": 12, "sizingH": "fill", "sizingV": "hug"}}},
     {"command": "node.create", "params": {"type": "text", "text": "Team", "parent": {"$ref": "card"}, "props": {"fontSize": 20, "fontStyle": "SemiBold"}}},
     {"command": "node.create", "params": {"type": "text", "text": "Shared design system and version history.", "parent": {"$ref": "card"}, "props": {"fontSize": 14}}}
   ]
   ```
3. Verify each major section with `get_node` before moving to the next section.

## 2. Anti-AI-Slop Design Review Loop

Follow this disciplined review loop (matching FigCraft's built-in `design_review` workflow):

1. **Read & Set a 5-Line Direction** (before editing):
   - **Product**: one plain sentence describing what it is and who it serves.
   - **Character**: 2–3 concrete words (avoid vague terms like *clean*, *modern*, or *minimal*).
   - **World**: material, domain, or environment the product belongs to.
   - **Moments**: 1–2 intentional places for color, material, or detail.
   - **Signature**: one small recurring craft detail.
2. **Mechanical Audit & Fix**:
   - Run `run_command` `design.audit` `{"scope": "page"}` (or `"selection"` / specific target).
   - Run `run_command` `design.fix` `{"scope": "page"}` as one undo step to repair arithmetic issues.
   - Leave findings marked `fixable: false` or bound to a style/variable when they belong to the design system, and list them in your report.
3. **Judgment Fixes** (worst first, smallest edit, one `batch` per area):
   - Rewrite hype, greeting, or exclamation copy into specific product copy.
   - Rename default layers (`Frame 12`, `Rectangle 4`) semantically by role.
   - Replace unmotivated hue gradients or gradient text with solid tokens from the direction.
   - Resize or reflow containers whose text clips or overflows.
   - Do not invent fake metrics, claims, or unrequested features.
4. **Re-Audit & Visual Verification**:
   - Re-run `design.audit` until no permitted high findings remain.
   - Call `screenshot` on the changed frames and inspect the actual pixels for alignment, contrast, truncation, and balance.
   - Report before/after scores and counts, the 5-line direction, mechanical fixes, judgment fixes, and any findings intentionally left open.

## 3. Comment Collaboration Loop

When working with designer feedback (especially attached to an open Desktop window):

1. Read open threads via `comment.list` (or resource `figcraft://comments`).
2. Fix the anchored node/frame, verify with `inspect_document` / `screenshot`, reply explaining what changed, and resolve the thread (note: replying reopens a resolved thread, so reply *before* resolving).
3. To wait for live feedback in attached mode, call `wait_for_changes` with the returned `cursor` and `timeoutMs`.
