# Documentation Index

Use the active guides for current workflows. The historical notes at the end of this page record earlier plans and decisions.

## Active Documentation

| Guide | What it covers |
| --- | --- |
| [Rust plugin authoring](../README.md) | Author standalone plugins, configure MCP, build packages and run native checks with `pa`. |
| [Plugin placement](plugin-placement.md) | Choose the owning repository for new, imported and private plugins. |
| [Application catalog](application-catalog.md) | Build applications separately, register both sources and roll back a migration. |
| [Native plugin inventory](plugin-inventory.md) | Inspect registrations, apply reviewed plans and recover interrupted changes in the Linux CLI and Cockpit. |
| [Global plugin verification](global-plugin-verification.md) | Test two projects and a clean profile, distinguish registration from invocation and check the OpenCode package format. |
| [Plugin DevKit](plugin-devkit.md) | Follow a standalone walkthrough, run examples, validate plugins in strict mode and sync with Cockpit. |
| [Platform registry](../spec/platforms/README.md) | Inspect embedded profiles, manifest versions and validation rules. |
| [Language profiles and tracks](../spec/languages/README.md) | Choose a starter mode, query the registry, review changes and preview rollbacks. |
| [Cockpit guide](cockpit-guide.md) | Manage global plugins, choose project or local overlay sync, and interpret `Staged`, `Synced` and `Conflict` badges. The guide also covers context cost, risk tiers, shortcuts and troubleshooting. |
| [Design files](design/) | Use `plugin-agent.figcraft` as the canonical FigCraft file. See `design/README.md` for the exported `tokens.json` and `figcraft.connect.json` files. |
| [Releases](releases.md) | Verify CI artifacts, prepare GitHub releases and roll back an installation. |
| [Token optimizer](token-optimizer.md) | Learn how the deterministic pipeline handles dependency graph retrieval (`pa retrieve`), routing and the local MCP gateway. The guide also describes planned compression. |
| [Upstream maintenance](upstream-maintenance.md) | Maintain skills, MCP servers, CLIs and assets from external sources. |

## Architecture Decisions & Planning Hub (GitHub)

Read the [architecture decision index](decisions/README.md) for durable commitments. [Discussion #283](https://github.com/TerraSurya/plugin-agent/discussions/283) records the pilot approval. Earlier decisions remain in their original Discussions.

- [Project #1 — Plugin Agent Development](https://github.com/users/TerraSurya/projects/1)
- [Discussion #36 — Rust Cockpit, ECC upstream adapter, multi-folder skill injector and token efficiency research](https://github.com/TerraSurya/plugin-agent/discussions/36)
- [Discussion #37 — Package management and synchronization for third-party components](https://github.com/TerraSurya/plugin-agent/discussions/37)
- [Discussion #47 — `pa-cockpit` v0.1.0 UI and UX design and FigCraft artifacts](https://github.com/TerraSurya/plugin-agent/discussions/47)
- [Discussion #58 — Remote Workspace support in Create Project](https://github.com/TerraSurya/plugin-agent/discussions/58)
- [Discussion #71 — Handling Pre-Existing Project Components across primary and member folders](https://github.com/TerraSurya/plugin-agent/discussions/71)
- [Discussion #91 — Unified Agent Plugin Architecture](https://github.com/TerraSurya/plugin-agent/discussions/91)
- [Discussion #139 — Workflow & Release Gate decisions](https://github.com/TerraSurya/plugin-agent/discussions/139)
- [Discussion #187 — Global Plugin Management](https://github.com/TerraSurya/plugin-agent/discussions/187)

## Historical / Planning Notes

These notes remain in their original locations to preserve existing links.

- [Initial plugin audit](plugin-audit.md) — Review of plugin packages before the repository became public.
- [Unified builder plan](unified-builder-plan.md) — Proposal to unify builders across platforms.
- [Colab and Factory I/O pilot](superpowers/plans/2026-12-10-colab-and-factoryio.md) — Planning notes for the two pilot integrations.
