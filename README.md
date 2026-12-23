# Plugin Agent

Satu sumber untuk setiap plugin. Meta Builder menghasilkan paket Antigravity, Codex lokal, ChatGPT web, OpenCode, dan Claude Code dari sumber di [plugins/](plugins/).

| Plugin | Antigravity | Codex lokal | ChatGPT web | OpenCode | Claude Code |
| --- | --- | --- | --- | --- | --- |
| [Meta Builder](plugins/meta-builder/) | Builder lokal | Builder lokal | — | Builder lokal | Builder lokal |
| [Colab](plugins/colab/) | CLI | CLI | MCP Google dan OAuth | CLI | CLI |
| [OpenPLC & Factory I/O](plugins/openplc-factoryio/) | Integrasi native | Inspeksi simulator | — | Inspeksi simulator | Inspeksi simulator |
| [GitHub](plugins/github/) | Remote MCP + `gh` CLI | Remote MCP + `gh` CLI | — | Remote MCP + `gh` CLI | — |
| [ArtCraft](#artcraft-di-antigravity) | WordCraft, DeckCraft, PDFCraft, GridCraft, FigCraft | FigCraft | FigCraft (skill portabel) | — | — |

Jalankan dari root checkout dengan Python 3.10 atau lebih baru.

```bash
python3 tools/plugin_builder.py catalog
python3 tools/plugin_builder.py init contoh-plugin --app-name "Contoh App" --display-name "Contoh Plugin" --target antigravity --target codex-local
python3 tools/plugin_builder.py check contoh-plugin --target antigravity
python3 tools/plugin_builder.py build meta-builder --target codex-local
python3 tools/plugin_builder.py build-all --output-root dist/preview
python3 tools/plugin_builder.py check colab --target chatgpt-web
python3 tools/plugin_builder.py catalog --verify
```

Katalog JSON melaporkan kemampuan, prasyarat, dan cara pasang dari setiap sumber. `--verify` menambahkan hasil validator paket. Uji instalasi dan autentikasi dilakukan di klien tujuan.

Saat membuat plugin, gunakan format nama tampil `PA - Nama App - Nama Plugin`. Isi `--app-name` dengan nama aplikasi atau keluarga dan `--display-name` dengan nama pluginnya. Contoh di atas menghasilkan `PA - Contoh App - Contoh Plugin`. Jika keduanya kosong, builder memakai `Plugin Agent` dan nama yang diambil dari ID. Format ini berlaku pada target yang mendukung nama tampil. ID plugin dan namespace MCP tetap mengikuti `name`.

## Satu sumber, penyesuaian per target

Setiap direktori di `plugins/` menyimpan metadata dan profilnya di `plugin-source.json`. Simpan skill dasar di `skills/<id>/SKILL.md`, termasuk referensi atau skrip yang dipakai bersama. Simpan file paket yang umum di `files/`.

Build menerapkan lapisan bersama, varian grup yang opsional, lalu varian target. Setiap varian diletakkan di `variants/<nama>/`. Pada `skills/<id>/` di dalam varian, `append.md` menambahkan langkah, `frontmatter.json` menyesuaikan metadata, dan `SKILL.md` mengganti isi jika alurnya berbeda. ID skill tetap sama. File native seperti aturan dan agen masuk ke `variants/<nama>/files/`.

Colab memakai satu varian CLI bersama bagi empat klien lokal dan satu varian web. Factory I/O menggunakan model *local-fetch-only* (tanpa salinan source server MCP pihak ketiga di repositori ini; lihat [panduan Factory I/O](plugins/openplc-factoryio/files/README.md)). Integrasi Antigravity membawa kemampuan native, sementara Codex, OpenCode, dan Claude Code memakai gateway inspeksi baca-saja.

Untuk skill, MCP, CLI, atau aset dari proyek lain, ikuti [panduan pemeliharaan upstream](docs/upstream-maintenance.md).

Untuk artifact CI, GitHub Releases, dan rollback, ikuti [panduan rilis](docs/releases.md).

## Pasang paket yang dibangun

Hasil build ada di `dist/plugins/<target>/<plugin>/`. Direktori ini diabaikan Git. Tambahkan `--replace` untuk mengganti paket hasil build yang tercatat. Simpan data dan konfigurasi pengguna di luar paket agar tetap ada saat paket diperbarui.

- **Antigravity** — jalankan `python3 tools/install_antigravity.py colab` untuk membangun, memvalidasi, dan memasang paket yang dihasilkan builder. Ganti `colab` dengan ID sumber yang ingin dipasang. Tambahkan `--dry-run` untuk memeriksa paket sebelum memasang. Paket yang sudah dibangun juga bisa dipasang dengan `agy plugin install ./dist/plugins/antigravity/<plugin>`.
- **Codex lokal** — setelah build, jalankan `codex plugin marketplace add ./dist/plugins/codex-local` dan `codex plugin add <plugin>@plugin-agent`. Buka sesi baru setelah pemasangan.
- **ChatGPT web** — untuk Colab, ikuti README di paket `dist/plugins/chatgpt-web/colab` untuk mendaftarkan MCP resmi dan menguji `list_runtimes` dengan OAuth.
- **OpenCode** — buka direktori hasil build sebagai workspace OpenCode. Skill berada di `.opencode/skills/` dan konfigurasi MCP berada di `opencode.json`.
- **Claude Code** — jalankan `claude --plugin-dir ./dist/plugins/claude-code/<plugin>`.

Untuk profil Antigravity yang memakai ID berawalan `pg-`, gunakan installer dengan ID yang sama, misalnya `python3 tools/install_antigravity.py colab --plugin-id pg-colab`. Gunakan `--action list` untuk melihat ID dan nama tampil, tambahkan `--action update` untuk memperbarui paket dari checkout, dan jalankan `python3 tools/install_antigravity.py pg-colab --action uninstall` untuk menghapus ID yang dipilih. Tambahkan `--dry-run` untuk memeriksa operasi sebelum mengubah profil. Lengkapi konfigurasi atau login layanan melalui klien tujuan.

Untuk Meta Builder yang terpasang, arahkan MCP ke checkout tepercaya. Tentukan path absolut saat menjalankan server dengan `--workspace` atau `PLUGIN_AGENT_WORKSPACE`. Konfigurasi lintas klien juga bisa disimpan sebagai satu baris path di `${XDG_CONFIG_HOME:-$HOME/.config}/plugin-agent/workspace`, atau di file `workspace` dalam direktori data plugin bila disediakan klien. Factory I/O memerlukan build server Node dan konfigurasi simulator yang dijelaskan pada [panduan Factory I/O](plugins/openplc-factoryio/files/README.md).

## ArtCraft di Antigravity

Pilih plugin sesuai file yang dikerjakan. Semua paket memakai executable lokal yang sudah terpasang.

| Paket | Nama di Antigravity | Skill | Penggunaan |
| --- | --- | --- | --- |
| `artcraft-wordcraft` | PA - ArtCraft - WordCraft | `artcraft-wordcraft`, `wordcraft-document-craft`, `wordcraft-review-and-redline` | DOCX, gaya, tabel, redline/mail-merge, dan render halaman |
| `artcraft-deckcraft` | PA - ArtCraft - DeckCraft | `artcraft-deckcraft`, `deckcraft-slide-design` | PPTX, deck, master/tema, animasi/transisi, dan render slide |
| `artcraft-pdfcraft` | PA - ArtCraft - PDFCraft | `artcraft-pdfcraft`, `pdfcraft-redaction-and-compliance`, `pdfcraft-forms-ocr-and-batch` | PDF, redaksi terverifikasi, PDF/A & PDF/UA, form, OCR, dan batch |
| `artcraft-gridcraft` | PA - ArtCraft - GridCraft | `artcraft-gridcraft`, `gridcraft-modeling-and-formulas`, `gridcraft-analysis-and-charts` | XLSX, CSV, rumus dinamis, tabel, pivot/chart, dan layout cetak |
| `artcraft-figcraft` | PA - ArtCraft - FigCraft | `artcraft-figcraft` | FIG, FigCraft, design system, auto layout, prototipe, dan handoff kode |

Contoh pemasangan WordCraft dari root repositori:

```bash
python3 tools/plugin_builder.py build artcraft-wordcraft --target antigravity
agy plugin install ./dist/plugins/antigravity/artcraft-wordcraft
```

Ganti ID paket untuk memasang aplikasi lain. Untuk memasang semuanya, ulangi perintah untuk empat ID pada tabel. Di **Customizations → Installed**, aktifkan paket yang dipilih dan isi **Read folder** serta **Write folder** dengan path absolut ke direktori yang sudah ada. Antigravity meminta konfigurasi tersebut saat pertama kali mengaktifkan setiap paket. Untuk migrasi dari `artcraft-suite`, salin pengaturan folder lama ke paket mandiri dan nonaktifkan suite lama setelah memeriksa paket penggantinya agar server MCP tidak terdaftar ganda.

CLI yang dipakai pada pengujian adalah WordCraft 0.21.0, DeckCraft 0.20.0, PDFCraft 0.23.2, GridCraft 0.20.0, dan FigCraft 0.21.0. FigCraft menjalankan `figcraft-cli mcp --when-closed headless` sehingga panggilan otomatis terhubung ke jendela FigCraft Desktop bila *Preferences › AI agents* aktif (dan folder agent-nya berada di dalam **Read folder**/**Write folder**), lalu turun ke sesi headless bila aplikasi tertutup. Paket `artcraft-figcraft` juga tersedia untuk `codex-local` (menggunakan `ARTCRAFT_READ_ROOT`/`ARTCRAFT_WRITE_ROOT` atau `FIGCRAFT_READ_ROOT`/`FIGCRAFT_WRITE_ROOT`, default ke `~/Documents/ArtCraft/Agents` bila ada atau direktori kerja saat ini) dan `chatgpt-web` (paket skill portabel tanpa MCP stdio lokal). GridCraft memerlukan Linux dan Bubblewrap. Di dalam sesi GridCraft, `/input` memetakan folder baca dan `/output` memetakan folder tulis. Gunakan folder hasil terpisah jika file sumber harus tetap terlindungi dari penulisan. Bubblewrap membatasi filesystem dan jaringan untuk proses GridCraft. [Panduan plugin Antigravity](https://antigravity.google/docs/build-plugins/#mcp-servers) · [Panduan CLI GridCraft](https://github.com/storytold/gridcraft/blob/main/docs/cli.md)

Untuk menambah aplikasi ArtCraft, buat satu sumber langsung di `plugins/` dengan ID stabil `artcraft-<app>`, nama tampil `PA - ArtCraft - <App>`, satu skill inti `artcraft-<app>` (disiplin MCP, batas folder, dan verifikasi), serta skill spesialis atau `references/` opsional sesuai kompleksitas workflow aplikasinya. Uji perintah MCP dan batas akses folder pada versi CLI yang didukung sebelum memasukkan aplikasi ke katalog.

## Jalur kompatibilitas

Meta Builder menyediakan `init` untuk sumber bersama dan `scaffold-native` untuk template khusus platform yang sudah ada. Daftar nama template tersedia melalui `list_platform_builders`. Gunakan contoh berikut untuk menghasilkan proyek native dengan struktur dan perilaku template Antigravity yang sama.

```bash
python3 tools/plugin_builder.py scaffold-native contoh-sidecar --app-name "Contoh App" --display-name "Panel" --target antigravity --template ui-sidecar-plugin
```

Zotero Cite dan Orchestra terdaftar dalam katalog dengan profil Antigravity. Ikuti panduan instalasi native masing-masing di [Zotero Cite](antigravity/zotero-cite/) dan [Orchestra](antigravity/orchestra-platform/). `check` memvalidasi paket native di lokasi tersebut.

```bash
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --list --json
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict
python3 -m unittest discover -s tests
```

## Rust Workspace (`pa-core`, `pa-adapters`, `pa-cli`, `pa-cockpit`)

Repositori ini juga mengembangkan engine **Rust (edition 2024)** dan aplikasi desktop mandiri **Iced `0.14.0`** (`tiny-skia`, `wayland`, `x11`, `smol`):

| Crate | Peran |
| --- | --- |
| [`crates/pa-core`](crates/pa-core/) | Core pure-Rust zero-UI: domain model (`Manifest`/`Lockfile`/`RiskTier`/`InjectionMode`), parser `SKILL.md`, estimator token Progressive Disclosure, graf dependensi skill, dan conflict-aware SHA-256 sync planner. |
| [`crates/pa-adapters`](crates/pa-adapters/) | Trait `PlatformAdapter` (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`) & `SourceProvider` (`LocalPluginsSource`, `EccUpstreamSource`). |
| [`crates/pa-cli`](crates/pa-cli/) | CLI tipis (`pa`) untuk CI dan otomasi agent (`pa platforms`, `pa scan`, `pa budget`, `--json`). |
| [`crates/pa-cockpit`](crates/pa-cockpit/) | Aplikasi desktop mandiri Cockpit (`Sources (ECC)`, `Project Injector`, `Diff & Sync`). |

```bash
cargo test --workspace --locked
cargo run -p pa-cli -- platforms
cargo run -p pa-cli -- scan plugins
```

## Design System & GitHub Hub

- **Single-File Design System:** [docs/design/plugin-agent.figcraft](docs/design/plugin-agent.figcraft) (monokrom ala `dwlux`, token Dark/Light, brand/app icons, UI kit + Code Connect, layar MVP `v0.1.0`, wireframe kasar applet `dwlux`, dan safety modals).
- **Indeks Dokumentasi:** [docs/README.md](docs/README.md) (dokumen aktif vs catatan perencanaan historis).
- **Roadmap & Keputusan Arsitektur (Single Source of Truth):**
  - [Project #1 — Plugin Agent Development](https://github.com/users/TerraSurya/projects/1)
  - [Discussion #36 — Cockpit Rust, ECC Adapter, Multi-Folder Injector & Riset Hemat Token](https://github.com/TerraSurya/plugin-agent/discussions/36)
  - [Discussion #37 — Model Package Manager & Sync Engine Komponen Pihak Ketiga](https://github.com/TerraSurya/plugin-agent/discussions/37)
  - [Discussion #47 — Desain UI/UX `pa-cockpit` v0.1.0 & Artefak FigCraft](https://github.com/TerraSurya/plugin-agent/discussions/47)

## Lisensi

Proyek ini dirilis dengan lisensi ganda **`MIT OR Apache-2.0`**. Kamu bebas memilih salah satu:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

Komponen atau server MCP pihak ketiga yang tidak menyertakan izin redistribusi eksplisit **tidak** disalin (*vendored*) ke repositori ini; ikuti panduan setup upstream masing-masing di README plugin terkait.
