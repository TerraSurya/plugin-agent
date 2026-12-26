# Plugin Agent integration audit

Audit scope and tracking are in [issue #4](https://github.com/TerraSurya/plugin-agent/issues/4).

| Plugin | Declared targets | Local evidence | Remaining verification |
| --- | --- | --- | --- |
| Meta Builder | Antigravity, Codex local, OpenCode, Claude Code | Strict validation of four packages, native install in temporary Antigravity and Codex profiles, CLI/MCP initialization tests covering all five output profiles, and file and mode parity for 13 native templates | Interactive activation in each supported host |
| Colab | Antigravity, Codex local, ChatGPT web, OpenCode, Claude Code | Strict validation of five packages, successful Antigravity and Codex local installation, and a Colab CLI startup check | OAuth, an actual notebook session, and the official ChatGPT web MCP login |
| OpenPLC & Factory I/O | Antigravity, Codex local, OpenCode, Claude Code | Strict validation of four packages, successful Antigravity and Codex local installation, TypeScript compilation, native launcher MCP discovery, and five simulator-side unit tests | Two stock-scene tests skipped for missing fixtures. Live PLC and Factory I/O commissioning unverified |
| Zotero Cite | Antigravity | Strict validation and successful native installation. Seven tests cover local citation data and DOCX output, including conflicts and failed audits | Desktop and Cloud backends, and live field refresh in Word |
| Orchestra | Antigravity | Strict validation and successful native Antigravity installation. 63 tests cover the MCP stdio protocol, fixture workers, Git worktrees, shutdown and sidecar state | Real workers and opening the relocated sidecar panel in Antigravity Desktop |

The four compatibility builder suites passed all 37 tests, including the OpenPLC native MCP roundtrip with a compiled server. CI now builds and tests OpenPLC at its canonical source path and verifies the entire catalog.

## Findings

- **Fixed, integration** — Plugin creation previously required entering a platform-specific builder. The Meta Builder now initializes canonical sources through the same CLI and MCP implementation and delegates native templates to their original renderers. Checks cover one and several profiles, duplicate and unsupported profiles, malformed MCP input, and an occupied source.
- **Fixed, integration** — The CI prerequisite for OpenPLC used the previous source location after unification. It now builds and tests the relocated source before running the strict audit.
- **Open, portability** — The [native renderer](https://github.com/TerraSurya/plugin-agent/blob/2faf592ca6110263b069e1de532ca02f926b2765/platforms/antigravity/orchestra-platform/docs/SKILLS_AND_PLUGIN_GUIDE.md#installing-from-a-different-checkout) generates both launch configurations for the selected checkout. Antigravity CLI 1.5.30 validated the package strictly and installed, disabled, and re-enabled it in a temporary profile. Starting the installed MCP and sidecar commands twice from outside a checkout whose path contained spaces verified MCP initialization, tool discovery, the sidecar HTTP UI and API, and retained SQLite data. Antigravity Desktop 2.40.0 on Wayland also launched the sidecar and started a new process after the test process received SIGTERM. Opening the panel and discovering MCP tools within an authenticated Desktop session remain in [issue #5](https://github.com/TerraSurya/plugin-agent/issues/5).
- **Open, verification** — Host authentication, interactive activation, and equipment or fixture-dependent verification are tracked in [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6).

## Follow-up checks on 2026-12-15

| Target | Evidence | Still required |
| --- | --- | --- |
| Colab CLI 0.8.1 | The bounded `colab sessions` probe reached the OAuth flow and requested an authorization code. | Account sign-in and real notebook execution on the CLI. ChatGPT web also needs its own OAuth and notebook check. |
| OpenPLC MCP 1.0.0, Node.js 26.3.0 | TypeScript build and all seven tests passed using the local Sorting Station and Automated Warehouse stock scenes. OpenPLC Editor CLI 4.4.1 created a temporary Structured Text project and returned `unknown_command` for `simulate`. | A supported simulator or Runtime v4 session for an end-to-end run, and a live Factory I/O check. |
| Zotero Desktop 10.0.10 | The headless client responded on port 23119 using a temporary profile with the local API enabled. Zotero Cite detected the API and queried the temporary library. | Reading populated library data, a connected Zotero Cloud account, and a live Word DOCX field refresh. |

Interactive activation on the supported hosts remains open in [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6).

## Tindak lanjut profil Antigravity

| Paket | ID di profil | Skill terverifikasi | Uji MCP |
| --- | --- | --- | --- |
| WordCraft | `pg-artcraft-wordcraft` | `artcraft-wordcraft` | Membuat, memeriksa, dan menyimpan DOCX |
| DeckCraft | `pg-artcraft-deckcraft` | `artcraft-deckcraft` | Membuat, merender, dan menyimpan PPTX |
| PDFCraft | `pg-artcraft-pdfcraft` | `artcraft-pdfcraft` | Membuka, memeriksa, dan menyimpan PDF |
| GridCraft | `pg-artcraft-gridcraft` | `artcraft-gridcraft` | Mengedit rumus dan memeriksa hasil dalam XLSX dan CSV |
| Colab | `pg-colab` | `colab` | Paket Antigravity memakai Colab CLI. Uji OAuth dan eksekusi notebook masih terbuka. |

Keempat skill ArtCraft yang terpasang identik dengan hasil build dan masing-masing paket lolos validasi ketat. Uji launcher menggunakan direktori baca dan tulis sementara. Di profil pengguna, Colab aktif dan ArtCraft masih nonaktif. Untuk menyelesaikan [#22](https://github.com/TerraSurya/plugin-agent/issues/22), aktifkan satu paket ArtCraft per percakapan, isi direktori baca dan tulis, lalu minta operasi DOCX, PPTX, PDF, atau spreadsheet tanpa menyebut nama tool. Catat skill dan tool yang dipilih. Ulangi dengan keempat paket aktif. Suite lama sudah dicadangkan dan dikeluarkan dari profil.

Pengguna mengonfirmasi urutan lokal di [#23](https://github.com/TerraSurya/plugin-agent/issues/23) selesai setelah mengganti `name` di manifest. Pertahankan ID `pg-…` pada pemasangan ulang karena ID dipakai dalam lookup tool dan tautan sidecar. Renderer Orchestra kini menerima `--plugin-id` dan menyesuaikan tautan panel bersama manifest.

### Rencana pembaruan

1. Selesaikan peninjauan [PR Zod #18](https://github.com/TerraSurya/plugin-agent/pull/18) terlebih dahulu karena advisory aktif di `main`. Tambahkan tipe Node eksplisit dan jalankan ulang CI untuk [PR TypeScript #19](https://github.com/TerraSurya/plugin-agent/pull/19). Tujuh tes OpenPLC, termasuk dua skenario dengan fixture Factory I/O, lulus secara lokal. Uji PLC dan simulator tetap dicatat di [#6](https://github.com/TerraSurya/plugin-agent/issues/6).
2. Selesaikan verifikasi Desktop untuk [#22](https://github.com/TerraSurya/plugin-agent/issues/22) dan [#5](https://github.com/TerraSurya/plugin-agent/issues/5). Untuk Orchestra, buka panel dari toolbar atau tautan chat dengan ID terpasang lalu pastikan tool MCP muncul di percakapan. Untuk Colab, selesaikan OAuth dan jalankan satu notebook uji dari Antigravity. Catat hasilnya di [#6](https://github.com/TerraSurya/plugin-agent/issues/6).
3. Gunakan [installer Antigravity](../tools/install_antigravity.py) untuk build, validasi, dan pemasangan paket yang dipilih. Uji perilaku pemasangan ulang pada profil sementara sebelum mengotomatisasi pembaruan paket dengan konfigurasi pengguna. Gunakan marketplace lokal untuk Codex, direktori plugin untuk Claude Code, workspace untuk OpenCode, dan registrasi MCP serta OAuth untuk ChatGPT web. [Panduan pemasangan](../README.md#pasang-paket-yang-dibangun)
4. Minta bukti izin redistribusi dari maintainer upstream OpenPLC dan dokumentasikan snapshot serta notice yang diperlukan. Metadata upstream dan direktori root cabang default masih belum menerbitkan lisensi. Pertahankan pembatas rilis sampai bukti izin dicatat. [Issue #9](https://github.com/TerraSurya/plugin-agent/issues/9)
