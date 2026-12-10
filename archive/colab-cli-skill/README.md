# Colab CLI Agent Skill (`colab-cli`)

Paket **Agent Skill** standar (`SKILL.md` + `references/`) untuk mengajarkan AI Agent di **Google Antigravity** (maupun agent lain yang mendukung standar Agent Skills) cara mengoperasikan **Google Colab CLI (`google-colab-cli`)** secara aman, non-interaktif, dan hemat Compute Units.

## Struktur Skill

```text
colab-cli-skill/
├── skills/
│   └── colab-cli/
│       ├── SKILL.md                                # Instruksi utama & aturan kritis AI agent
│       └── references/
│           ├── command_reference.md                # Referensi lengkap command, flag, GPU/TPU, & SSH
│           └── troubleshooting_and_auth.md         # Panduan auth (oauth2 vs 4-scope ADC) & recovery error
└── README.md
```

## Lokasi Pemasangan Global

Skill ini dipasang secara global di:
- `~/.gemini/config/skills/colab-cli/`

Jika Anda memperbarui isi `skills/colab-cli/` di folder ini, sinkronkan ke Global Skill dengan:

```bash
cp -r /home/surya/Workspace/projects/colab-cli-skill/skills/colab-cli ~/.gemini/config/skills/
```
