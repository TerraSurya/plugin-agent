# Build dan rilis Plugin Agent di GitHub

## PR dan pratinjau

Ajukan perubahan sumber melalui PR ke `main`. Workflow **Plugin checks** menjalankan job `builders`, `zotero-cite`, dan `orchestra`. Pastikan ketiganya hijau pada revisi terakhir PR, tinjau diff, dan gunakan squash merge. Jadikan ketiganya required checks bila fitur GitHub tersedia. Pada repo privat ini, API ruleset dan branch protection saat penyiapan mengembalikan HTTP 403 karena paket akun. Pemeriksaan sebelum merge dilakukan oleh maintainer.

Workflow PR mengarsipkan hasil build sebagai `plugin-packages-preview`. Untuk menguji format distribusi yang sama dengan rilis, pilih **Actions → Plugin release → Run workflow → main**. Unduh artifact `plugin-release-assets` dari run itu. Job draft dilewati pada pratinjau.

## Verifikasi dan pasang paket

Jalankan dari direktori hasil ekstraksi artifact atau setelah mengunduh semua aset dari rilis GitHub.

```sh
sha256sum --check SHA256SUMS
cat COMMIT_SHA
tar -xzf plugin-agent-codex-local.tar.gz
codex plugin marketplace add ./codex-local
```

`COMMIT_SHA` harus sama dengan commit sumber run. Gunakan file `plugin-agent-<target>.tar.gz` yang sesuai. Jalankan petunjuk instalasi target pada [README repo](../README.md#pasang-paket-yang-dibangun) dengan mengganti `dist/plugins/` menjadi direktori ekstraksi. Marketplace Codex berada di `.agents/plugins/marketplace.json` di dalam direktori `codex-local/`.

Setelah ekstraksi OpenPLC & Factory I/O, masuk ke `<target>/openplc-factoryio/mcp-server/` dan jalankan `npm ci` serta `npm run build` dengan Node.js 22 atau lebih baru. Paket membawa source dan lockfile server. Ikuti [panduan Factory I/O](../plugins/openplc-factoryio/files/README.md) untuk konfigurasi simulator.

Untuk Zotero Cite, jalankan `agy plugin install ./antigravity/zotero-cite` dari checkout commit atau tag yang sama, lalu [siapkan runtime MCP](../antigravity/zotero-cite/README.md#install-the-mcp-runtime). Untuk Orchestra, ikuti [panduan instalasi native](../antigravity/orchestra-platform/docs/SKILLS_AND_PLUGIN_GUIDE.md) dari checkout itu. Gunakan [renderer Orchestra](../antigravity/orchestra-platform/docs/SKILLS_AND_PLUGIN_GUIDE.md#installing-from-a-different-checkout) jika checkout berada di lokasi lain. [Issue portabilitas Orchestra #5](https://github.com/TerraSurya/plugin-agent/issues/5)

## Rilis dengan tag

1. Sebelum membuat tag pertama, periksa hak redistribusi seluruh isi snapshot, termasuk source bundled dan `archive/`. GitHub menyertakan arsip source dari tag. Catat bukti izin di repo, selesaikan [issue OpenPLC #9](https://github.com/TerraSurya/plugin-agent/issues/9), lalu ubah `source-redistribution-approved` menjadi `true` di [kebijakan rilis](../.github/release-policy) melalui PR yang direview. [Arsip GitHub Releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)
2. Pilih commit di riwayat `origin/main` dengan workflow **Plugin checks** sukses. Gunakan tag `vMAJOR.MINOR.PATCH`. Naikkan tag project terpisah dari versi masing-masing plugin. Contoh untuk commit terbaru yang sudah diperiksa.

   ```sh
   git fetch origin main --tags
   git tag -a v1.0.0 origin/main -m 'Plugin Agent v1.0.0'
   git push origin refs/tags/v1.0.0
   ```

3. Workflow tag menjalankan ulang tiga job CI, membangun paket, memeriksa checksum, dan membuat draft. Bandingkan `COMMIT_SHA` dengan commit tag dan uji hasil ekstraksi. Gunakan [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6) untuk mencatat uji OAuth, aplikasi desktop, atau simulator yang bergantung pada akses eksternal. Publikasikan draft secara manual setelah pengecekan selesai.
4. Jika job draft gagal, periksa apakah draft sudah terbentuk sebelum mencoba lagi. Jika sudah ada, cocokkan aset dengan artifact dari run yang sama dan selesaikan draft tersebut secara manual. Biarkan tag dan aset rilis yang sudah terbit tetap menunjuk revisi aslinya.

## Rollback

Pasang ulang paket dari rilis terakhir yang lulus verifikasi dan cocokkan `SHA256SUMS` sebelum ekstraksi. Untuk plugin native, gunakan checkout tag lama. Revert sumber dan pin yang menyebabkan regresi lewat PR, lalu terbitkan tag patch baru dari `main` setelah CI berhasil. Untuk perubahan MCP remote, gunakan konfigurasi kompatibel yang masih didukung penyedia atau nonaktifkan sementara sambil melacak perbaikannya.
