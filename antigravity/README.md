# Google Antigravity Plugin Workspace & Builder

Colab dan OpenPLC & Factory I/O dibangun dari [sumber bersama](../README.md). Perintah di bawah ini menggunakan builder kompatibilitas untuk template Antigravity.

Workspace khusus **Google Antigravity** di dalam `plugin-agent/antigravity/`:
- **Source Plugin Builder (`agy-builder`):** tersimpan rapi secara internal di `.agents/plugins/agy-builder/`.
- **Plugin Aplikasi Antigravity:** dibuat, dikembangkan, dan disimpan **langsung di dalam folder `antigravity/<nama-plugin>/`** (contoh: `antigravity/orchestra-platform/`).

---

## Cara Kerja Aktivasi Project-Local

Saat Anda membuka `/home/surya/Workspace/projects/plugin-agent/antigravity` di **Google Antigravity**:

1. Antigravity otomatis memuat `.agents/plugins/agy-builder/` beserta daftar plugin di `.agents/plugins.json`.
2. Komponen Builder (`agy-builder`) yang tersedia:
   - **Skills:** `build-antigravity-plugin` & `validate-antigravity-plugin`
   - **Subagent:** `plugin-auditor`
   - **Rules:** `rules/AGENTS.md` + `GEMINI.md`
   - **Local MCP Server (`mcp`):** menyediakan `list_templates`, `get_spec_reference`, `scaffold_plugin` (default output langsung ke `antigravity/<name>`), dan `validate_plugin`.

---

## Penggunaan Cepat via CLI

```bash
# Daftar template tersedia
python3 .agents/plugins/agy-builder/scripts/scaffold_plugin.py --list-templates

# Scaffold plugin baru langsung ke antigravity/<nama-plugin>/
python3 .agents/plugins/agy-builder/scripts/scaffold_plugin.py \
  --template minimal-skill \
  --name my-agy-plugin

# Validasi ketat (JSON schema + struktur + agy plugin validate --strict)
python3 .agents/plugins/agy-builder/scripts/validate_plugin.py ./colab-cli --strict --json
agy plugin validate ./colab-cli --strict --json
```

---

## Menjalankan Unit & Integration Tests

```bash
python3 -m unittest discover -s /home/surya/Workspace/projects/plugin-agent/antigravity/tests -v
```
