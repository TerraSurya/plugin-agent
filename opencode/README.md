# OpenCode v2 Plugin Workspace & Builder

## Paket dari sumber bersama

Meta Builder, Colab, dan OpenPLC & Factory I/O memakai sumber di `plugins/<nama>/`. Jalankan dari root repo.

```bash
python3 tools/plugin_builder.py build meta-builder --target opencode
python3 tools/plugin_builder.py check meta-builder --target opencode
```

Buka direktori keluaran yang dicetak builder sebagai proyek OpenCode. Skill ditemukan di `.opencode/skills/`. Untuk paket yang menyediakan MCP, periksa koneksinya dengan `opencode mcp list` dari direktori paket. `opencode plugin list` menampilkan plugin SDK yang dimuat. Panduan loader, izin, dan referensi tersedia di [referensi OpenCode v2](.opencode/builder/knowledge/references/project-customizations-spec.md).

## Scaffold native

Builder kompatibilitas berada di `.opencode/plugins/opencode-plugin-builder/` dan `.opencode/builder/`. Jalankan contoh ini dari direktori `opencode/` untuk membuat paket SDK mandiri di `opencode/<nama-plugin>/`.

```bash
python3 .opencode/builder/scripts/scaffold_plugin.py --list-templates

python3 .opencode/builder/scripts/scaffold_plugin.py \
  --template server-plugin-ts \
  --name my-opencode-plugin

python3 .opencode/builder/scripts/validate_plugin.py ./my-opencode-plugin --strict --json
```
