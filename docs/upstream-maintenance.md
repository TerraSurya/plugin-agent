# Panduan pemeliharaan upstream Plugin Agent

*Upstream* adalah sumber yang menerbitkan komponen asli, misalnya pengelola layanan MCP, penerbit paket, atau pemilik repositori skill. Pakai distribusi upstream selama cocok dengan target plugin. Simpan konfigurasi, wrapper, dan penyesuaian per platform di Plugin Agent. Untuk update rutin, buka PR perubahan versi dan jalankan CI yang sudah ada. Gunakan issue jika masih ada pekerjaan atau keputusan yang perlu dilacak.

## Pilih cara integrasi

| Yang disediakan upstream | Cara pakai | Cara update |
| --- | --- | --- |
| MCP remote yang dikelola penyedia | Simpan endpoint, transport, dan konfigurasi autentikasi sesuai target. | Penyedia mengubah server. Pantau changelog atau pengumuman deprecation dan uji kontrak yang dipakai plugin, seperti nama tool, skema input, dan autentikasi. Pin versi API bila penyedia mendukungnya. |
| MCP lokal atau CLI yang terbit sebagai paket | Gunakan paket dari penerbit upstream. Pin versi di manifest atau launcher dan commit lockfile jika tersedia. Untuk CLI yang dikelola pengguna di `PATH`, dokumentasikan versi yang diuji dan cara memeriksanya. | Dependabot atau Renovate dapat membuka PR untuk dependensi yang terbaca di manifest. Versi yang hanya ada di launcher perlu konfigurasi tambahan atau PR manual. |
| Skill, template, aset, atau MCP yang tersedia sebagai source | Gunakan artefak rilis yang berizin atau salin bagian yang diperlukan dari commit tertentu (*vendoring*). Catat commit SHA lengkap dan simpan lisensi serta atribusi yang diwajibkan. | Bandingkan snapshot lama dan baru, impor dari commit yang direview, lalu terapkan ulang penyesuaian lokal. Mulai dengan PR manual. |
| Komponen yang membutuhkan perubahan lokal berulang | Pertahankan wrapper atau patch kecil selama cukup. Ajukan perbaikan umum ke upstream. | Pertimbangkan fork jika komponen penting, perubahan perlu dipelihara dalam jangka panjang, lisensi mengizinkan, dan ada maintainer yang bersedia memantau rilis serta memperbaiki masalah keamanan. |

Jika upstream sulit di-update, tahan sementara pada versi yang sudah ditinjau dan masih layak digunakan. Buat issue dengan alasan, pemilik, dan tanggal evaluasi ulang. Bila komponen opsional dan ada pengganti yang layak, ganti atau nonaktifkan integrasinya. Repositori publik saja belum memberi hak untuk menyertakan ulang kodenya. Jika lisensi tidak jelas, minta izin tertulis atau pilih alternatif sebelum mendistribusikan salinan. [Choose a License](https://choosealicense.com/no-permission/)

## Catat sumber dan versi

Gunakan bagian **Upstream** di README komponen. Untuk sumber bersama tanpa README, README di folder plugin cukup. Letakkan pin yang dipakai saat runtime di manifest, lockfile, atau launcher terkait, lalu tautkan file tersebut dari catatan.

- Nama komponen, URL upstream, registry atau kanal rilis, dan nama paket yang tepat.
- Mode integrasi dan target yang terdampak, misalnya MCP remote, paket di `PATH`, paket terkelola, atau snapshot source.
- Versi atau SHA yang diuji. Untuk artefak unduhan, catat juga checksum dari sumber tepercaya bila tersedia. Untuk layanan remote tanpa versi, catat kontrak yang diuji dan tanggal verifikasi.
- Untuk salinan source, catat asal subdirektori, lokasi salinan, lisensi atau izin, serta patch lokal. Versi plugin dan versi komponen eksternal bisa berbeda.
- Siapa yang meninjau, langkah uji, dan cara kembali ke versi yang terakhir lulus.

## Alur PR update

1. Baca changelog dan advisory. Pastikan rilis berasal dari proyek dan penerbit yang benar, lalu tinjau perubahan tool, izin, kredensial, atau akses filesystem. Untuk skill, periksa `SKILL.md`, referensi, dan skrip yang ikut dibawa.
2. Ubah sumber plugin di `plugins/<id>/` atau direktori native untuk plugin lama. Pakai `variants/` untuk penyesuaian per target. Untuk source yang disalin, pisahkan perubahan impor dan patch lokal agar diff bisa ditelusuri. Build ulang paket dari sumber setelah perubahan.
3. Jalankan perintah berikut dari root repo. Jalankan juga suite khusus yang tercantum di workflow untuk komponen terkait. Untuk MCP, uji startup dan `tools/list` dengan data uji tanpa kredensial produksi. Untuk CLI, uji perintah yang dipakai skill. Lakukan smoke test pada target dan lingkungan yang terpengaruh, termasuk login atau simulator bila diperlukan.

   ```bash
   python3 tools/plugin_builder.py catalog --verify
   python3 -m unittest discover -s tests -v
   ```

4. Isi PR dengan pin lama dan baru, tautan rilis atau diff upstream, dampak per target, hasil uji, dan cara rollback. Setelah review dan CI lulus, merge lalu bangun ulang dan pasang paket sesuai petunjuk target. Jika ada regresi, pulihkan pin atau snapshot beserta lockfile dan bangun kembali paket. Untuk perubahan layanan remote, pulihkan konfigurasi yang masih didukung penyedia atau nonaktifkan integrasi sementara.

## Kapan pakai issue, bot, atau CI

| Situasi | Penanganan |
| --- | --- |
| Versi baru dan diff bisa langsung diuji | Satu PR manual atau dari bot sudah cukup. |
| Update tertahan karena breaking change, lisensi, patch, migrasi, atau uji yang belum tersedia | Buat satu issue di Plugin Agent dengan pin saat ini, target update, kendala, pemilik, dan syarat selesai. Tautkan PR update jika sudah siap. |
| Perbaikan dibutuhkan di proyek asal | Gunakan issue atau PR upstream jika belum ada. Untuk masalah keamanan, ikuti kanal pelaporan privat yang disediakan upstream. |
| File dependensi didukung bot | Mulai dari Dependabot mingguan untuk npm di `/plugins/openplc-factoryio/files/mcp-server` dan GitHub Actions di `/`. Bot mengusulkan PR dan [workflow yang ada](../.github/workflows/ci.yml) memvalidasi perubahan. Pertahankan review sebelum merge. [Dokumentasi Dependabot](https://docs.github.com/en/code-security/concepts/supply-chain-security/about-the-dependabot-yml-file) |
| Pin hanya muncul di wrapper atau metadata, atau skill disalin dari GitHub | Renovate bisa membaca pin dengan custom manager dan memantau GitHub Releases. Untuk snapshot, mulai dengan impor manual. Jika frekuensi update membenarkan otomatisasi, buat pemeriksaan terjadwal yang membaca metadata rilis dan membuka atau memperbarui satu PR per komponen. Langkah impor dan pengujian tetap perlu didefinisikan. [Renovate custom manager](https://docs.renovatebot.com/modules/manager/regex/), [GitHub Releases datasource](https://docs.renovatebot.com/modules/datasource/github-releases/) |

CI di repo ini sudah berjalan pada PR dan push ke `main`. Pakai CI itu sebagai gerbang untuk PR update. Mulai tanpa auto-merge atau auto-publish, terutama untuk perubahan MCP, skill, launcher, dan snapshot. Jalankan pengujian perubahan eksternal dengan token berizin minimum dan tanpa secret produksi. [Panduan keamanan GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use)

## Prioritas untuk plugin yang sekarang

1. **Zotero Cite** — [launcher native](../antigravity/zotero-cite/scripts/run-zotero-mcp.sh) memilih `~/.local/bin/zotero-mcp`, lalu `PATH`, lalu `uvx` tanpa pin. Buat satu issue prioritas untuk mendokumentasikan dan menegakkan kebijakan versi pada ketiga jalur. Untuk instalasi yang dikelola plugin, gunakan versi `zotero-mcp-server` yang telah diverifikasi dan uji juga [launcher Cite](../antigravity/zotero-cite/scripts/run-cite-mcp.sh) yang merujuk ke environment `uv tool`. Versi PyPI `0.18.1` tercatat disusupi. Bila versi tersebut pernah dijalankan, ikuti penanganan insiden dari advisori dan maintainer. [GitHub advisory](https://github.com/advisories/GHSA-997x-r2vh-w8r5), [laporan upstream](https://github.com/54yyyu/zotero-mcp/issues/955), [panduan uv](https://docs.astral.sh/uv/guides/tools/)
2. **OpenPLC & Factory I/O** — [manifest](../plugins/openplc-factoryio/plugin-source.json) menunjuk repositori asal dan [source server](../plugins/openplc-factoryio/files/mcp-server/) disertakan dalam plugin. Buat satu issue untuk melacak kecocokan snapshot dengan commit asal, perubahan lokal, dan bukti izin redistribusi. Mulai update server dengan PR manual setelah baseline terverifikasi. Untuk dependensi npm server, gunakan lockfile dan CI yang sudah menjalankan `npm ci`, `npm run build`, dan `npm test`. Uji jalur native Antigravity dan gateway baca-saja target lokal yang lain. [Repositori upstream](https://github.com/setyanoegraha/openplc-factoryio-mcp)
3. **Colab** — [manifest](../plugins/colab/plugin-source.json) menghubungkan ChatGPT web ke MCP remote dan memakai CLI dari `PATH` pada empat target lokal. Untuk web, uji OAuth dan `list_runtimes` sesuai [panduan setup](../plugins/colab/variants/chatgpt-web/files/README.md) saat integrasi atau layanan berubah. Untuk target lokal, catat versi CLI yang diuji dan perbarui petunjuk instalasi jika perintah berubah.

Setelah pekerjaan Zotero dan baseline OpenPLC tercatat, mulai otomatisasi dari dependensi npm dan GitHub Actions. Tambahkan bot untuk pin custom setelah ada format pin dan proses verifikasi yang terbukti berjalan.
