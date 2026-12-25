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

### Planned `v0.4.0` Additions

- **Local Rust MCP Gateway** (`#111`): Read-only stdio JSON-RPC server (`pa mcp-gateway`) for zero-file dynamic loading.
- **Cockpit Integration** (`#112`): `InjectionStrategy::McpGateway` config emission and copy-vs-gateway token-savings preview.
