# Documentation Index

Peta cepat dokumentasi di `docs/` agar manusia dan AI agent dapat langsung membedakan dokumen aktif dari catatan perencanaan historis.

## Active Documentation

| Path | Isi |
| --- | --- |
| [Rust plugin authoring](../README.md) | Standalone authoring, MCP setup, package builds and native checks with `pa`. |
| [Plugin DevKit](plugin-devkit.md) | Standalone walkthrough, executable recipes, strict checks and Cockpit sync. |
| [Platform registry](../spec/platforms/README.md) | Embedded profiles, manifest versions and validation. |
| [Language profiles and tracks](../spec/languages/README.md) | Starter modes, registry queries, review checks and rollback previews. |
| [`cockpit-guide.md`](cockpit-guide.md) | User guide for `pa-cockpit`: 5-step workflow, `Team-Committed` vs `Local Overlay`, status badges (`Staged`/`Synced`/`Conflict`), context cost, Risk Tiers, shortcuts, and troubleshooting. |
| [`design/`](design/) | Single-file FigCraft Source of Truth (`plugin-agent.figcraft`), exported `tokens.json`, `figcraft.connect.json`, dan panduan `design/README.md`. |
| [`releases.md`](releases.md) | Panduan artifact CI, GitHub Releases, dan rollback. |
| [`token-optimizer.md`](token-optimizer.md) | Deterministic token optimization pipeline: dependency-graph retrieval (`pa retrieve`), planned compression, routing, and local MCP gateway. |
| [`upstream-maintenance.md`](upstream-maintenance.md) | Panduan pemeliharaan skill, MCP, CLI, atau aset dari upstream eksternal. |

## Architecture Decisions & Planning Hub (GitHub)

Keputusan arsitektur lintas platform & perangkat disimpan sebagai single source of truth di GitHub:

- [Project #1 — Plugin Agent Development](https://github.com/users/TerraSurya/projects/1)
- [Discussion #36 — Cockpit Rust, ECC Upstream Adapter, Multi-Folder Skill Injector & Riset Hemat Token](https://github.com/TerraSurya/plugin-agent/discussions/36)
- [Discussion #37 — Model Package Manager & Sync Engine untuk Komponen Pihak Ketiga](https://github.com/TerraSurya/plugin-agent/discussions/37)
- [Discussion #47 — Desain UI/UX `pa-cockpit` v0.1.0 & Artefak FigCraft](https://github.com/TerraSurya/plugin-agent/discussions/47)

## Historical / Planning Notes

Catatan lama dipertahankan di lokasi semula agar tautan internal tidak patah:

- [`plugin-audit.md`](plugin-audit.md) — audit paket plugin awal sebelum go-public.
- [`unified-builder-plan.md`](unified-builder-plan.md) — rencana penyatuan builder lintas platform.
- [`superpowers/plans/2026-12-10-colab-and-factoryio.md`](superpowers/plans/2026-12-10-colab-and-factoryio.md) — catatan rencana pilot Colab & Factory I/O.
