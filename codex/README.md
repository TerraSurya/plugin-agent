# ChatGPT dan Codex Plugin Builder

Builder lokal ini membuat plugin di `codex/<nama-plugin>/`. Gunakan target portabel untuk skill dan integrasi MCP remote yang akan dipakai di ChatGPT dan Codex. Gunakan target Codex lokal jika alurnya membutuhkan proses stdio atau executable di komputer pengguna.

## Jalankan builder

Buka `codex/` sebagai workspace Codex untuk memakai konfigurasi MCP proyek. Cek dengan `codex mcp get codex_plugin_builder`.

Untuk memasang builder sebagai plugin dari marketplace lokal, jalankan dari root repo.

```bash
codex plugin marketplace add ./codex
codex plugin add codex-plugin-builder@codex-local-builder
```

Di sesi baru, gunakan skill `build-codex-plugin`. Alurnya memeriksa target dan referensi, memilih template, membuat folder, menulis fitur, lalu memvalidasi paket. Saat dipanggil dari plugin terpasang, builder menerima `target_dir` absolut di checkout.

## Pakai CLI langsung

Jalankan dari `codex/`.

```bash
builder=.agents/plugins/codex-plugin-builder/scripts
python3 "$builder/scaffold_plugin.py" --list-templates
python3 "$builder/scaffold_plugin.py" --template portable-chatgpt-codex-plugin --name my-codex-plugin
python3 "$builder/validate_plugin.py" ./my-codex-plugin --strict --surface all --json
```

| Template | Isi awal | Target validasi |
| --- | --- | --- |
| `portable-chatgpt-codex-plugin` | Manifest dan skill. Tambahkan `mcp.json` jika perlu MCP remote. | `all` |
| `local-codex-stdio-plugin` | Manifest, skill, dan server stdio dengan tool `health`. | `codex-local` |
| `repo-marketplace-bundle` | Katalog lokal dan satu paket skill portabel. | `all` |

## Plugin aplikasi

| Plugin | Cara pakai |
| --- | --- |
| [Colab CLI](colab-cli/README.md) | Codex lokal dengan binary `colab`. |
| [Colab Web](colab-web/README.md) | ChatGPT web melalui MCP resmi Colab dan OAuth Google. |
| [OpenPLC dan Factory I/O](openplc-factoryio/README.md) | Inspeksi simulator lokal melalui MCP dan tangkapan jendela. |

## Adaptasi dari Antigravity

Gunakan alur bisnis dari plugin yang sudah ada sebagai referensi. Contohnya, Colab CLI punya alur membuat job, mengambil hasil, dan melepas runtime agar Compute Units tidak terus terpakai. Versi Codex lokal dapat memakai CLI dan autentikasi lokal. Paket Colab Web memakai MCP resmi Google dengan OAuth dan pengelolaan sesi terpisah. Lihat [matriks kompatibilitas](.agents/plugins/codex-plugin-builder/references/compatibility-matrix.md) untuk contoh Colab CLI, Orchestra, dan OpenPLC.

Contoh [API Docs Helper](.agents/plugins/codex-plugin-builder/examples/example-api-docs-plugin) menunjukkan paket portabel dengan MCP remote. Jalankan audit dari root repo dengan `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --platform codex --strict --json`. Uji loading, autentikasi, dan workflow di klien tujuan secara terpisah dari audit berkas.
