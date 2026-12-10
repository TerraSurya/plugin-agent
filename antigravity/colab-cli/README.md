# Google Colab CLI Plugin (`colab-cli`)

Plugin native **Google Antigravity v1** (dibangun dari `archive/colab-cli-skill` menggunakan `agy-builder`) untuk mengoperasikan runtime cloud **Google Colab** (CPU, GPU `T4`/`L4`/`G4`/`H100`/`A100`, dan TPU `v5e1`/`v6e1`) secara aman, non-interaktif, dan hemat Compute Units melalui `google-colab-cli` (`colab`).

## Komponen Plugin

```text
colab-cli/
├── plugin.json                                     # Manifest resmi Antigravity v1
├── assets/
│   └── logo.svg                                    # Ikon vektor plugin (128x128)
├── rules/
│   └── AGENTS.md                                   # Guardrail anti-TTY hang & penghematan Compute Units
├── skills/
│   └── colab-cli/
│       ├── SKILL.md                                # Workflow utama (ephemeral run & stateful session)
│       └── references/
│           ├── command_reference.md                # Referensi lengkap command, global flag, GPU/TPU, & SSH
│           └── troubleshooting_and_auth.md         # Panduan auth (oauth2 vs 4-scope ADC) & pemulihan error
└── README.md
```

## Cara Pemasangan

### 1. Project-Local (di dalam `plugin-agent/antigravity`)
Sudah terdaftar otomatis melalui `antigravity/.agents/plugins.json`.

### 2. Global Antigravity
Buat symlink ke direktori plugin global Antigravity:

```bash
ln -sfn /home/surya/Workspace/projects/plugin-agent/antigravity/colab-cli \
  ~/.gemini/config/plugins/colab-cli
```

## Validasi

```bash
agy plugin validate /home/surya/Workspace/projects/plugin-agent/antigravity/colab-cli --strict --json
```
