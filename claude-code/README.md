# Claude Code Plugin Workspace & Builder

Workspace khusus **Claude Code** di dalam `plugin-agent/claude-code/`:
- **Source Plugin Builder (`claude-plugin-builder`):** tersimpan internal di `.claude/builders/claude-plugin-builder/`.
- **Plugin Aplikasi Claude Code:** dibuat dan disimpan **langsung di dalam folder `claude-code/<nama-plugin>/`**.

---

## Penggunaan Cepat via CLI

```bash
# Daftar template tersedia
python3 .claude/builders/claude-plugin-builder/scripts/scaffold_plugin.py --list-templates

# Scaffold plugin baru langsung ke claude-code/<nama-plugin>/
python3 .claude/builders/claude-plugin-builder/scripts/scaffold_plugin.py \
  --template standard-plugin \
  --name my-claude-plugin

# Validasi ketat
python3 .claude/builders/claude-plugin-builder/scripts/validate_plugin.py ./my-claude-plugin --strict --json
```
