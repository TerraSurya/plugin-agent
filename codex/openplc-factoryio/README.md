# OpenPLC dan Factory I/O untuk Codex lokal

Plugin ini memakai server MCP dari checkout OpenPLC & Factory I/O yang tepercaya. Jalur Codex mengekspos status simulator, baca tag, dan inspeksi metadata proyek. Tangkapan jendela memakai skrip terpisah.

## Pasang

Dari root `plugin-agent`, pastikan server sumber sudah dibangun.

```bash
cd antigravity/openplc-factoryio/mcp-server
npm ci
npm run build
cd ../../..
```

Tentukan direktori sumber agar salinan Codex yang dipasang di cache tahu server mana yang harus dijalankan.

```bash
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/openplc-factoryio"
mkdir -p "$config_dir"
printf '%s\n' "$(pwd -P)/antigravity/openplc-factoryio" > "$config_dir/codex-source"
codex plugin marketplace add ./codex
codex plugin add openplc-factoryio@codex-local-builder
```

Untuk menjalankan launcher secara langsung, `OPENPLC_FACTORYIO_SOURCE` dapat menunjuk ke direktori sumber absolut. Untuk profil yang terisolasi, server juga membaca `source-path` di direktori data plugin. Buka sesi Codex baru dan jalankan `factoryio_control` dengan aksi `status` sebagai pemeriksaan pertama.

## Tangkapan jendela

Jika simulator aktif, skrip di bawah menghasilkan PNG dari satu jendela simulasinya. Dibutuhkan X11 atau XWayland, `xdotool`, dan ImageMagick `import`.

```bash
sh codex/openplc-factoryio/scripts/capture-simulator-window.sh > factoryio-window.png
```
