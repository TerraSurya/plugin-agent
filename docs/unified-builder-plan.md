# Rencana satu builder untuk semua platform

Gunakan Meta Builder sebagai pintu masuk pembuatan plugin. Implementasi bersama berada di `tools/plugin_builder.py` dan paket Meta Builder memanggil CLI yang sama dari MCP. Paket aplikasi dibangun dari `plugins/<nama>/` dengan profil target Antigravity, Codex lokal, ChatGPT web, OpenCode, dan Claude Code. Profil hanya diaktifkan jika kemampuan plugin tersedia pada target itu.

1. Tambahkan perintah `init` untuk membuat sumber kanonis baru. Terima nama, nama tampilan, profil target, dan jenis awal yang didukung. Buat manifest sumber, skill minimal, serta overlay yang diperlukan. Tolak tujuan yang sudah ada dan hapus hasil sementara jika validasi gagal.
2. Paparkan `init` lewat MCP Meta Builder. Letakkan aturan validasi dan penulisan di CLI agar hasil CLI dan MCP sama, lalu dokumentasikan urutan `init`, `check`, `build`, dan instalasi.
3. Pertahankan validator dan renderer native untuk kontrak setiap target. Inventarisasi fitur scaffold lama, termasuk hook, agen, sidecar, MCP, dan LSP. Pindahkan template yang masih dibutuhkan setelah ada pemeriksaan kesetaraan. Perbarui registrasi workspace agar pengguna menemukan satu builder dan biarkan jalur lama berfungsi selama migrasi.
4. Masukkan Zotero Cite dan Orchestra ke katalog setelah alur Antigravity, data konfigurasi, dan pengujian runtime masing-masing terpetakan. Pertahankan profil Antigravity untuk keduanya sampai dukungan target tambahan terbukti.
5. Uji scaffold sumber baru dari satu profil dan beberapa profil, validasi paket untuk semua target, uji pemasangan melalui klien asli, lalu audit perilaku setiap plugin. Catat kemampuan yang bergantung pada akun, aplikasi desktop, simulator, atau perangkat eksternal.

Integrasi awal membawa sumber kanonis Meta Builder, Colab, dan OpenPLC & Factory I/O ke branch yang juga berisi Zotero Cite dan perbaikan Orchestra. Command `init`, migrasi scaffold, dan pengujian pada klien asli adalah tahap berikutnya.
