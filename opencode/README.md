# OpenCode v2 Plugin Workspace & Builder

Workspace khusus **OpenCode v2** di dalam `plugin-agent/opencode/`:
- **Source Plugin Builder (`opencode-plugin-builder`):** tersimpan internal di `.opencode/plugins/opencode-plugin-builder/` dan `.opencode/builder/{knowledge,scripts}/`.
- **Plugin Aplikasi OpenCode:** dibuat dan disimpan **langsung di dalam folder `opencode/<nama-plugin>/`**.

---

## Penggunaan Cepat via CLI

```bash
# Daftar template tersedia
python3 .opencode/builder/scripts/scaffold_plugin.py --list-templates

# Scaffold plugin baru langsung ke opencode/<nama-plugin>/
python3 .opencode/builder/scripts/scaffold_plugin.py \
  --template server-plugin-ts \
  --name my-opencode-plugin

# Validasi ketat
python3 .opencode/builder/scripts/validate_plugin.py ./my-opencode-plugin --strict --json
```
