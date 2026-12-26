# Plugin DevKit

Build a standalone plugin, inspect its package and try a skill in a disposable project. The CLI embeds its platform and language profiles. Run `cargo install --locked --path crates/pa-cli` once from the repository if you need `pa` on PATH. You can author elsewhere without setting `PLUGIN_AGENT_WORKSPACE`.

Before creating or importing an application, [choose the owning repository](plugin-placement.md). Use the [native migration guide](application-catalog.md#native-installations) for existing Zotero Cite and Orchestra installations.

## Five-minute standalone quickstart

Use a new directory with Git, Go, a POSIX shell and jq installed. This example assumes you own the sample and choose MIT. Replace that license for your own project as needed.

```sh
pa init hello --standalone --target cursor --lang go --hook-lang sh --license MIT
cd hello
git init
git add plugin-source.json skills files
git commit -m "Create hello starter"
pa track setup
pa track new greet
```

Open `.plugin-agent/authoring/tracks/greet/spec.md` and describe a greeting skill. In `plan.md` record the expected greeting and test. Once you approve the scope, run the following.

```sh
pa track approve greet
pa track start greet
printf '\nWhen asked to greet the team, reply "Hello, team!"\n' >> skills/hello/SKILL.md
pa validate-contract .
pa check . --target cursor --strict
pa doctor .
pa track review
pa track status
pa track revert greet --phase 3 --dry-run
pa build . --target cursor
```

Expect a Verified track with `build_ready` true, a preview containing the edited skill, and a package under `dist/plugins/cursor/hello/`. The preview never restores files. Verify the source still contains the greeting. Tracks are optional. Skip Git and `pa track` for a simple build. See [language profiles and track phases](../spec/languages/README.md).

`--standalone` creates `./hello`. Without it `pa init` defaults to `plugins/hello`. Use `--output-dir <parent>` for another parent. The default language fills all three executable roles. Request just one with `--cli-lang`, `--hook-lang` or `--mcp-lang`. Starters are source examples. Executing a hook or starting a server requires explicit runtime configuration and host support.

## Source and package boundaries

| Concern | Authoring input | Generated output |
| --- | --- | --- |
| Identity | `plugin-source.json` holds name, display label, license and version | The target manifest uses the stable plugin ID. Keep MCP keys stable too. |
| Inventory | `supported_platforms`, `components[]`, paths, risk and dependencies | Native skill directories contain [Agent Skills](https://agentskills.io/specification) frontmatter, instructions and optional references. |
| Portable package | The [platform registry](../spec/platforms/README.md) selects a schema | [Agent Plugins](https://agent-plugins.org/) profiles emit `plugin.json` and optional `mcp.json`. Version `1.0.0` is the current portable default. The `1.1.0` profile contract adds versioned `hooks.json` support. |
| Host settings | `targets.<id>.mcp` selects transport and launcher. `files/` and `variants/` supply assets and overrides. | Native profiles emit their own paths and settings. Inspect `pa spec list` before installing. A declared starter component alone does not register a host command. |

Edit source files and rebuild. Keep compiler outputs outside the source. Use `pa add-target . --target codex-local` to add an existing profile, reconcile component platform lists and rerun checks for every affected target.

## Try a hook and server

From `hello/` build a temporary executable and send a JSON object to the shell hook. Use a trusted local checkout for these commands.

```sh
scratch=$(mktemp -d)
go build -o "$scratch/hello" files/starters/go/main.go
"$scratch/hello" cli
printf '%s\n' '{"event":"example"}' | sh files/starters/sh/main.sh hook
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | "$scratch/hello" mcp
```

Expect `starter`, `{"continue":true}` and an empty tools list. Keep diagnostics on stderr. After reviewing the [MCP Inspector](https://modelcontextprotocol.io/docs/tools/inspector) package and its Node requirements, exercise the handshake and tool listing with `npx @modelcontextprotocol/inspector --cli "$scratch/hello" mcp --method tools/list`. Add tools with an official SDK before using a starter in production.

Run the following recipes in a disposable copy of `files/starters/<language>/`. Each command accepts `mcp` or `hook` as its final argument. For a hook, pipe one JSON object to stdin and check the decision on stdout.

| Language | Build or check | MCP invocation | Hook invocation and next step |
| --- | --- | --- | --- |
| sh | `sh -n main.sh` | `sh main.sh mcp` | `sh main.sh hook` uses jq. Keep hot hooks small. |
| Python | `python3 -I -m py_compile main.py` | `python3 -I main.py mcp` | `python3 -I main.py hook`. Extend with the [Python SDK](https://github.com/modelcontextprotocol/python-sdk). |
| TypeScript | `node --experimental-vm-modules check.cjs` | `node main.mts mcp` | `node main.mts hook`. Use the [TypeScript SDK](https://github.com/modelcontextprotocol/typescript-sdk) for tool schemas. |
| Rust | `cargo build --release` | `./target/release/starter mcp` | `./target/release/starter hook`. See [Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) for rmcp. |
| Go | `go build -o starter main.go` | `./starter mcp` | `./starter hook`. See the [Go SDK](https://github.com/modelcontextprotocol/go-sdk) for transports. |
| Java | `javac -proc:none Starter.java` | `java Starter mcp` or `java Starter http` | `java Starter hook` needs jq. Prefer a persistent [Java SDK](https://github.com/modelcontextprotocol/java-sdk) server over repeated JVM cold starts on per-tool hooks. |

## Validate and consume in Cockpit

1. Run `pa validate-contract .` and `pa check . --target cursor --strict`. Strict checks require a license declaration, appropriate risk tiers and agreement between declared and emitted skills. In a trusted builder checkout, `--native` separately runs available host validators. Use `pa doctor .` on the source to check prerequisites. Confirm toolchain versions separately.
2. Run `pa index .`. Expect one skill named `hello` and three starter components. Open `pa-cockpit` with a new profile, add the local `hello/` folder as a source and refresh the catalog. Add a disposable project with a different primary folder and choose Cursor with managed copy.
3. Select only `hello`, open **Diff & Sync** and preview. Expect one write to `.cursor/skills/hello/SKILL.md`. Apply the selection, compare that file with the source, then preview and sync again. Expect zero changes and conflicts. Keep local edits when resolving a conflict. A clean sync verifies the copy. Check activation separately in the host.
4. Run `pa retrieve . --query hello --budget 2000` and `pa reduce skills/hello/SKILL.md`. Confirm the intended skill is selected and inspect the reduction before applying any change. Use [token optimization](token-optimizer.md) for larger catalogs.

## Verify a separate catalog

See [application catalog migration](application-catalog.md) for the eight application sources. Use `tests/fixtures/catalog` as the example catalog for an offline check.

Keep the source catalog and the trusted Plugin Agent checkout in separate directories. Build `pa` from the same revision as the validators and put it on PATH. Run the following from the trusted checkout, replacing the example catalog path.

```sh
builders=$(pwd -P)
cd /path/to/catalog
pa validate-contract --all
pa catalog --verify --builders-root "$builders"
```

The catalog may contain `plugins/<name>/plugin-source.json` files or a single `plugin-source.json` at its root. The CLI stages packages from that directory. It uses its embedded [platform profiles](../spec/platforms/README.md) to select native scripts under the trusted checkout and runs them there. Missing or failed validators fail the check. Profiles without a native validator use the built-in checks. Keep the separate `pa check <source> --target <id> --strict` step for license, risk and skill checks.

Only point `--builders-root` at a checkout you trust. Use a physical directory without symlinks or parent traversal. Omitting the option keeps the existing behavior of running registered scripts from the current checkout. Use plain `pa catalog` for an inventory without executing validators.

## Core operator budget and gateway

The operator has 16 focused native skills. Its authoring server exposes tools through `pa mcp-author`. Each core skill carries `metadata.pa-delivery` set to `native`. The read-only `pa mcp-gateway` skips those entries even when a broad root includes them. Cockpit blocks gateway sync when a native-only skill is selected. Choose Managed Copy or deselect it. Opt into a separate gateway for large packs, complete dependency closures, zero-file projects or clients without native lazy loading. Avoid also installing the same pack natively.

Measured with `pa --json budget plugins/plugin-agent/skills/*/SKILL.md` in each checkout. The estimator counts metadata and Markdown bodies. Separate reference files are read on demand and excluded from these totals.

| Revision | Skills | Always-on metadata | On-demand bodies | Both combined |
| --- | ---: | ---: | ---: | ---: |
| `be04703` | 4 | 152 | 3,382 | 3,534 |
| Focused operator | 16 | 255 | 923 | 1,178 |

The split adds 103 estimated metadata tokens. Combined body cost drops by 2,459 tokens (73%). The estimator flags the larger skill count as a routing candidate. The core remains native to avoid duplicate discovery.

## Publication checklist

- Use Tier 0 for declarative skills, rules and agents, Tier 1 for local executable commands and hooks, and Tier 2 for persistent MCP runtimes. Review executable paths, arguments, network access and environment allowlists. Keep credentials and local paths outside the package.
- Check each pinned dependency's license, authorship and redistribution terms. Preserve required notices. A declared wrapper license covers the wrapper. Keep external tools external when rights are unclear. Follow [upstream maintenance](upstream-maintenance.md).
- Verify a clean build, host discovery and repeat sync. Review the diff against the previous release. Use patch versions for compatible fixes, minor versions for compatible features and major versions for breaking stable interfaces. Tag the reviewed commit only with release approval. For this repository follow the [release guide](releases.md).
