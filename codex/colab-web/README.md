# Google Colab Web

Paket ini menautkan skill Colab ke MCP resmi Google. Untuk koneksi privat di ChatGPT web, daftarkan URL `https://colaboratory.googleapis.com/mcp` sebagai **Streamable HTTP** dan konfigurasi OAuth di form koneksi. [Uji koneksi ChatGPT](https://developers.openai.com/plugins/deploy/connect-chatgpt)

1. Gunakan proyek Google Cloud yang mengaktifkan Colab API dan MCP untuk layanan tersebut. Buat klien OAuth untuk koneksi web dan daftarkan redirect URI yang ditampilkan oleh ChatGPT. [Aktivasi MCP](https://docs.cloud.google.com/mcp/enable-disable-mcp-servers) · [Autentikasi Google MCP](https://docs.cloud.google.com/mcp/authenticate-mcp)
2. Gunakan klien OAuth yang sudah didaftarkan. Masukkan client ID dan secret di form koneksi ChatGPT. Authorization URL adalah `https://accounts.google.com/o/oauth2/v2/auth`, token URL adalah `https://oauth2.googleapis.com/token`, dan scope Colab adalah `https://www.googleapis.com/auth/colaboratory`.
3. Masuk dengan akun Google yang akan memakai Colab. Panggil `list_runtimes` sebagai uji pertama. Setelah itu, gunakan skill `colab-web` untuk membuka sesi dan menjalankan Python sesuai permintaan.

Google mengembalikan hasil eksekusi dalam teks. Untuk artefak seperti gambar atau file, API Google memakai alur transfer terpisah. [Referensi Colab MCP](https://developers.google.com/colab/api/reference/mcp)
