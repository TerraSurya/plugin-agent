# Google Colab CLI untuk Codex lokal

Paket ini memakai binary `colab` yang tersedia di executor Codex. Dari root `plugin-agent`, daftar marketplace jika diperlukan dan pasang paketnya.

```bash
codex plugin marketplace add ./codex
codex plugin add colab-cli@codex-local-builder
```

Dalam sesi Codex baru, gunakan skill `colab-cli`. Mulai dengan `colab --help` dan pengecekan sesi baca-saja. Selesaikan login Google secara interaktif bila diminta. Jalankan berkas Python sekali jalan dengan `colab run`, atau gunakan sesi bernama untuk notebook dan artefak yang perlu diunduh sebelum runtime dilepas.
