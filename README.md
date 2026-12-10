# Multi-Platform Plugin Builder (`plugin-agent`)

Repositori ini menerapkan **Arsitektur Plugin Builder 2-Tingkat** untuk merancang, membuat, mengembangkan, dan memvalidasi plugin custom secara native pada empat platform AI coding agent:

1. **Google Antigravity** (`antigravity/`)
2. **ChatGPT / OpenAI Codex** (`codex/`)
3. **OpenCode v2** (`opencode/`)
4. **Claude Code** (`claude-code/`)

---

## Arsitektur 2-Tingkat (Master Builder → Platform Builders → App Plugins)

1. **Tingkat 1 — Master Meta-Builder di Root (`.agents/plugins/meta-builder/`)**:
   - Aktif secara *project-local* ketika Anda membuka root `/home/surya/Workspace/projects/plugin-agent/` di **Google Antigravity**.
   - Bertugas membangun, memelihara, mengaudit, dan menjalankan test suite untuk **keempat Platform Plugin Builder** di bawahnya.

2. **Tingkat 2 — Platform Builders & Workspace Plugin per Aplikasi (`<platform>/`)**:
   - Ketika Anda membuka salah satu folder platform (`antigravity/`, `codex/`, `opencode/`, atau `claude-code/`) menggunakan aplikasi terkait, **Plugin Builder** native milik platform tersebut aktif secara otomatis dari dalam folder konfigurasi tersembunyinya.
   - Semua **plugin hasil buatan** untuk aplikasi tersebut dibuat dan disimpan **langsung di dalam folder platformnya** (`plugin-agent/<platform>/<nama-plugin>/`), terpisah bersih dari source internal Builder-nya:

| Workspace Platform | Lokasi Source Builder (Internal) | Lokasi Default Output Plugin Aplikasi |
| :--- | :--- | :--- |
| **`antigravity/`** | `antigravity/.agents/plugins/agy-builder/` | `antigravity/<nama-plugin>/` *(contoh: `orchestra-platform/`, `colab-cli/`)* |
| **`codex/`** | `codex/.agents/plugins/codex-plugin-builder/` | `codex/<nama-plugin>/` |
| **`opencode/`** | `opencode/.opencode/plugins/opencode-plugin-builder/` + `.opencode/builder/` | `opencode/<nama-plugin>/` |
| **`claude-code/`** | `claude-code/.claude/builders/claude-plugin-builder/` | `claude-code/<nama-plugin>/` |

---

## Struktur Direktori

```text
plugin-agent/
├── GEMINI.md                                       # Konteks root Master Meta-Builder
├── README.md                                       # Dokumentasi utama (file ini)
├── .agents/plugins/meta-builder/                   # [TIER 1] Master Meta-Builder (Antigravity)
│
├── antigravity/                                    # Workspace Google Antigravity
│   ├── .agents/plugins/agy-builder/                # [TIER 2] Antigravity Plugin Builder
│   ├── orchestra-platform/                         # [PLUGIN APP] Orchestra Platform (MCP + Skills + UI Sidecar)
│   ├── colab-cli/                                  # [PLUGIN APP] Google Colab CLI (v1 Plugin Bundle)
│   └── tests/
│
├── codex/                                          # Workspace ChatGPT / OpenAI Codex
│   ├── .agents/plugins/codex-plugin-builder/       # [TIER 2] Codex & ChatGPT Plugin Builder
│   ├── .codex/
│   └── tests/
│
├── opencode/                                       # Workspace OpenCode v2
│   ├── .opencode/plugins/opencode-plugin-builder/  # [TIER 2] OpenCode v2 Plugin.define Builder
│   ├── .opencode/builder/{knowledge,scripts}/
│   ├── opencode.json
│   └── tests/
│
├── claude-code/                                    # Workspace Claude Code
│   ├── .claude/builders/claude-plugin-builder/     # [TIER 2] Claude Code Plugin Builder
│   ├── .claude-plugin/marketplace.json
│   └── tests/
│
└── archive/                                        # Arsip backup referensi awal
```

---

## Cara Audit & Verifikasi Seluruh Builder

Jalankan dari root `/home/surya/Workspace/projects/plugin-agent/`:

```bash
# Audit seluruh Tier-1 + 4 Tier-2 Platform Builders beserta 23+ unit test:
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict

# Lihat daftar builder & daftar plugin aplikasi yang sudah ada di tiap workspace:
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --list --json
```
