# Token Optimizer Guide

Overview of the deterministic, zero-network token optimization pipeline introduced in `v0.4.0` (background research in [Discussion #36](https://github.com/TerraSurya/plugin-agent/discussions/36)).

## Dependency-Graph Retrieval

`pa-core::retrieval` ranks skills using lexical seeding and deterministic reverse-aware personalized PageRank (PPR), then greedily packs complete prerequisite closures within a token budget.

### Scoring and Graph Propagation

1. **Lexical seeding (`lexical_scores`)**: Lowercases text, splits on non-alphanumeric boundaries, and ignores tokens shorter than 2 characters. Matching a query token in `name` adds `3.0`; matching in `description` adds `1.0`. The top `max_seeds` (default `5`) positive matches form the normalized teleport distribution.
2. **Reverse-aware PPR (`personalized_pagerank`)**: Iterates deterministically over `BTreeMap` adjacency. Mass flows from dependent to prerequisite (`1.0`) and from prerequisite to dependent (`reverse_weight`, default `0.5`), teleporting back to the seed vector with damping factor `0.85` for `20` iterations.
3. **Whole-closure budget packing (`retrieve_within_budget`)**:
   - Ranks positive-scored candidates by score descending, then skill ID ascending.
   - Resolves each candidate's full prerequisite closure using `SkillGraph::resolve_closure`.
   - Adds the closure only when all remaining un-selected skills in that closure fit inside `budget_tokens`; otherwise the candidate is recorded in `dropped` (never partially hydrated).
   - Unknown dependency references are recorded in `missing_dependencies` and excluded from traversal.
   - Dependency cycles surface `CoreError::DependencyCycle` unchanged.
   - Returns `selected` in topological order (prerequisites before dependents).

### CLI Usage

```bash
pa retrieve <path> --query "<keywords>" --budget <tokens>
pa retrieve <path> --query "<keywords>" --budget <tokens> --json
```

Example JSON fields returned by `pa retrieve --json`:

- `selected`: Ordered list of selected skill IDs (`prerequisite -> dependent`).
- `scores`: Ranked `[skill_id, ppr_score]` pairs for all positive-scored candidates.
- `total_tokens`: Total estimated tokens across `selected`.
- `dropped`: Ranked skill IDs skipped because their full prerequisite closure exceeded the remaining budget.
- `missing_dependencies`: Unknown `[skill_id, missing_dep_id]` pairs encountered in the scanned tree.

## SkillReducer

`pa-core::reducer` (`reduce_skill_markdown`) deterministically compresses raw `SKILL.md` documents without calling external services or re-rendering YAML frontmatter from scratch.

### Compression Rules

1. **Frontmatter preservation**: Copies every frontmatter line verbatim except a single-line top-level `description:` scalar, which is trimmed to its first sentence (ending at `. `, `! `, or `? `) and capped at `description_max_chars` (default `200`) on a UTF-8 char boundary while keeping the original quote style.
2. **Code-fence guarantee**: Tracks fenced code blocks (` ``` ` and `~~~`). Lines inside fences are preserved byte-identically in both standard and aggressive modes (trailing spaces, comments, and heading-like lines inside fences are untouched).
3. **Outside-fence cleanup**:
   - Strips single-line and multi-line HTML comments (`<!-- ... -->`).
   - Trims trailing whitespace and collapses consecutive blank lines to a single blank line.
   - **Aggressive mode (opt-in)**: Removes sections whose ATX heading matches `drop_headings` (default: `background`, `overview`, `history`, `motivation`, `introduction`), ignoring headings inside code fences or HTML comments.
4. **Validation and metrics**: Validates input and output compatibility with `parse_skill_markdown` and reports `before_tokens`, `after_tokens`, `saved_tokens`, `removed_sections`, and `description_trimmed`.

### CLI Usage

```bash
# Dry-run (default; writes nothing)
pa reduce <skill-dir-or-SKILL.md>
pa reduce <skill-dir-or-SKILL.md> --aggressive --json

# Write compressed SKILL.md to a separate output directory
pa reduce <skill-dir-or-SKILL.md> --out <out-dir> [--aggressive] [--json]
```

Safety guards:
- Dry-run is the default and never modifies the source file.
- `--out` refuses to write into the source directory or any subdirectory inside it.
- Refuses to read or overwrite symlinked `SKILL.md` files.

## Router Skill Compiler

`pa-core::router` splits oversized `SKILL.md` files into a thin router skill plus on-demand `references/<slug>.md` files, and compiles group hub Router Skills for multi-skill directories.

### Splitting Rules (`split_oversized_skill`)

1. **Optional compression pass**: When `--reduce` (or `--aggressive`) is enabled, `reduce_skill_markdown` runs before measuring line count and splitting.
2. **Threshold**: When trimmed body lines are `<= max_body_lines` (default `400`), the document is returned unchanged (`split: false`).
3. **Fence-safe boundaries**: Only level-2 ATX headings (`## `) outside fenced code blocks (` ``` ` / `~~~`) start a new reference file. Text before the first `## ` stays as the preamble in the router; `###` subheadings stay inside their parent section.
4. **Verbatim sections**: Each extracted section is copied verbatim to `references/<slug>.md` with a trailing newline. Slugs normalize non-alphanumeric characters to `-`, fall back to `section`, and deduplicate against both earlier slugs and `reserved_names` (existing regular files in source `references/`).
5. **Index table**: The router keeps all original frontmatter lines verbatim and renders a Markdown table (`Section | Summary | File`) with escaped pipes and 120-character capped one-line summaries.

### Hub Mode (`compile_hub_router`)

Compiles a single thin `SKILL.md` indexing every skill under a root directory, sorted by skill ID, with first-sentence trigger summaries (160-character cap, pipes escaped) and forward-slash relative paths.

### CLI Usage

```bash
# Split an oversized skill into a separate output directory
pa compile-router <skill-dir-or-SKILL.md> --out <out-dir> [--max-lines 400] [--reduce] [--aggressive] [--json]

# Compile a hub Router Skill for a directory of skills
pa compile-router <skills-root> --hub --out <out-dir> [--name skill-router] [--description "..."] [--json]
```

Safety guards:
- `--out` is required and refuses to write into the source directory or any subdirectory inside it.
- Refuses to read or overwrite symlinked `SKILL.md` or reference files; skips symlinks when preserving existing `references/`.

## Local Rust MCP Gateway (`pa mcp-gateway`)

`pa mcp-gateway` runs a zero-dependency, read-only stdio JSON-RPC 2.0 MCP server so AI agents can search and load skills and Tier-3 reference files dynamically without copying `SKILL.md` files into project folders.

### Protocol Methods

- `initialize` — negotiates protocol version `2025-03-26` and reports `serverInfo` (`plugin-agent-gateway`).
- `ping` — returns `{}`.
- `tools/list` — exposes three read-only tools (`readOnlyHint: true`, `destructiveHint: false`).
- `tools/call` — dispatches tool calls and returns structured JSON-RPC errors (`-32602` / `-32603`) for invalid parameters, unknown skills, or blocked paths.
- Notifications (requests without `id`, such as `notifications/initialized`) receive no response.

### Tools

| Tool | Purpose |
| --- | --- |
| `search_skills` | Runs `retrieve_within_budget` over indexed roots and returns ranked skill IDs with complete prerequisite closures within `budget_tokens` (default `2000`). |
| `load_skill` | Returns a skill's Tier-2 `SKILL.md` body (optionally compressed via `reduced: true` or `aggressive: true`) plus safe Tier-3 resource paths. |
| `read_skill_resource` | Reads a UTF-8 Tier-3 file strictly inside the skill directory (1 MiB cap). |

### Security Boundary

- **Read-only**: `exec_skill_script` and arbitrary command execution are intentionally excluded.
- **Traversal & symlink guard**: `read_skill_resource` rejects absolute paths, NUL bytes, `..` components, any symlink component along the path, non-regular files, and canonical paths escaping the skill directory.
- **Clean stdio framing**: `stdout` carries strictly single-line JSON-RPC 2.0 frames; all diagnostics (such as duplicate skill ID warnings across roots) go to `stderr`.

### CLI Usage

```bash
pa mcp-gateway --root <dir-1> [--root <dir-2> ...]
```

## Cockpit Integration (`InjectionStrategy::McpGateway`)

`pa-cockpit` and `pa-adapters` support opting into zero-file MCP gateway delivery per project or as the default for new projects (preserving `ManagedCopy` as the default for existing projects).

### Platform MCP Config Targets

When `InjectionStrategy::McpGateway` is enabled, skills are **not** copied into project directories. Instead, `build_mcp_gateway_config_patch` merges a single `plugin-agent-gateway` server entry (pointing at `pa mcp-gateway --root <dir>...`) via the key-level JSON/TOML merge engine, preserving unrelated user MCP entries and guarding owned keys against silent overwrites:

| Platform | Config File | Key Path |
| --- | --- | --- |
| Antigravity | `.agents/mcp_config.json` | `/mcpServers/plugin-agent-gateway` |
| Claude Code | `.mcp.json` | `/mcpServers/plugin-agent-gateway` |
| Codex | `.codex/config.toml` | `mcp_servers.plugin-agent-gateway` |
| OpenCode | `opencode.json` (or existing `.opencode/opencode.json`) | `/mcp/servers/plugin-agent-gateway` |
| Cursor | `.cursor/mcp.json` | `/mcpServers/plugin-agent-gateway` |

### Settings & Token-Savings Preview

- **Settings → Defaults:** `Zero-file MCP Gateway (default)` sets the initial strategy for new projects (`default_strategy` in `cockpit.toml`).
- **Settings → Project:** `Zero-file MCP Gateway (pa mcp-gateway)` toggles the strategy for the active project (`injection_strategy` in `cockpit.toml`).
- **Project Workspace → Estimated Context Cost:** Shows the **Copy vs. MCP Gateway** preview comparing full copied skill tokens against the fixed gateway overhead (`~240` tokens), estimated savings, percentage, and an inline toggle button.
