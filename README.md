# WallCast

Aplikasi share screen LAN ringan, gratis, tanpa batas waktu, dan dapat berjalan offline menggunakan Rust + WebRTC. Dirancang khusus untuk Command Center, ruang rapat, dan presentasi di mana layar besar terhubung ke PC utama, sementara peserta presentasi langsung dari browser laptop, ponsel, atau tablet tanpa perlu menginstal aplikasi apa pun.

## Download (Windows 10/11 64-bit)

Tidak perlu install Rust atau dependensi apa pun - cukup unduh 1 file portable di bawah ini dan jalankan di PC Command Center:

- Download langsung: [`wallcast.exe` (~5,4 MB)](https://github.com/muhammadtakdir/wallcast/raw/main/dist/wallcast.exe)
- Halaman Releases: [GitHub Releases](https://github.com/muhammadtakdir/wallcast/releases/latest)

## Keunggulan Utama

- **1 File Portable (`wallcast.exe`)**: Cukup salin dan jalankan di PC penerima (Command Center). Tidak perlu instalasi di laptop atau HP peserta (Windows, macOS, Linux, Android, iOS/iPadOS).
- **Tanpa Batas Waktu dan Tanpa Internet**: Koneksi video dan audio langsung peer-to-peer (WebRTC) lewat LAN/Wi-Fi.
- **Keamanan PIN 6 Digit dan Anti Brute-Force**: Mencegah peserta salah kirim atau menebak PIN (5 kali salah otomatis diblokir sementara 5 menit).
- **Dukungan Audio dan Kontrol Layar**: Berbagi audio presentasi/video, kontrol HUD otomatis (mute, volume, fit/fill, fullscreen `F`, putuskan presenter), serta tombol ganti sumber layar.
- **Kirim File Lokal (Pengganti WhatsApp)**: Peserta rapat dapat mengirim file `.pptx`, `.pdf`, `.docx`, `.xlsx`, video, atau foto langsung ke PC Command Center lewat LAN.
- **QR Code Otomatis (Offline)**: Peserta cukup scan QR atau ketik alamat HTTPS yang tampil di layar utama.

## Cara Pakai Cepat di Command Center

1. Jalankan `wallcast.exe` di PC yang terhubung ke layar besar Command Center.
2. Browser di PC tersebut akan otomatis terbuka di halaman **Layar Penerima** (`http://127.0.0.1:8080/receiver`) tanpa peringatan sertifikat SSL.
3. Klik **"Layar Penuh & Aktifkan Audio"** agar layar siap menerima suara dan tampil penuh.
4. Di laptop atau HP peserta (presenter):
   - Pastikan berada di jaringan Wi-Fi / LAN yang sama.
   - Scan QR Code di layar besar atau buka alamat HTTPS yang tertera (misalnya `https://192.168.1.10:8443`).
   - Masukkan **PIN 6 digit** yang tampil di layar penerima, isi nama Anda, pilih kualitas, lalu klik **"Mulai Share Screen"**.

## Penggunaan di Ponsel dan Tablet (Android / iPhone / iPad)

Peserta yang menggunakan ponsel atau tablet tetap dapat langsung melakukan presentasi tanpa menginstal aplikasi apa pun (cukup scan QR Code atau buka alamat HTTPS di Chrome/Safari):

1. **Slide PDF / Gambar (Offline)**: Klik **"Pilih File Slide (PDF)"** untuk membuka pengelola dokumen/file HP (tidak terkunci ke galeri foto) atau **"Pilih Foto / Gambar"**. Mendukung deck PDF multi-halaman lengkap dengan lompat halaman, geser antar-slide, putar, zoom, laser pointer sentuh, dan coretan langsung ke layar Command Center. (Jika materi berupa PowerPoint `.pptx`, ekspor atau simpan ke PDF terlebih dahulu agar font dan tata letak tampil rapi.)
2. **Kamera**: Bagikan kamera belakang atau depan (+ suara mikrofon bila dicentang) beserta tombol balik kamera, cocok untuk menampilkan dokumen fisik, papan tulis ruangan, atau kondisi lapangan.
3. **Papan Tulis Digital**: Gambar atau tulis sketsa bebas secara real-time di layar Command Center (pilihan latar gelap/terang, warna, undo).

Catatan teknis browser mobile: Browser ponsel/tablet (Chrome Android, Safari iOS/iPadOS) tidak mengizinkan perekaman layar penuh aplikasi lain (`getDisplayMedia`) dari halaman web karena kebijakan keamanan sistem operasi. Jika perlu menampilkan layar penuh aplikasi Android lain ke layar besar, Anda dapat menggunakan alat mirroring gratis seperti `scrcpy` di PC/laptop via USB atau Wi-Fi.

## Kirim File ke PC Command Center (Pengganti WhatsApp)

Peserta rapat di ponsel, tablet, maupun laptop dapat mengirim file presentasi atau dokumen langsung ke PC Command Center tanpa WhatsApp dan tanpa internet:

1. Scan QR Code atau buka alamat HTTPS WallCast di browser perangkat peserta.
2. Pilih tab **Kirim File**, isi nama dan **PIN 6 digit**, lalu pilih satu atau beberapa file (`.pptx`, `.pdf`, `.docx`, `.xlsx`, `.mp4`, gambar, `.zip`, maksimal 100 MB per kiriman).
3. Klik **Kirim File ke Layar Utama** dan pantau progres unggahan secara langsung.
4. File otomatis tersimpan di folder `Downloads\WallCast_Files` pada PC Command Center (atau sesuai opsi `--upload-dir`) dan langsung muncul di panel **File Masuk dari Peserta** dengan tombol **Buka File** dan **Buka Folder** (1 kali klik).

## Fitur Keamanan Bawaan

- **Layar Penerima Khusus PC Utama**: Secara default, mode Layar Penerima (`/receiver`) dan daftar file masuk hanya dapat dibuka dari PC Command Center (`127.0.0.1`), sehingga perangkat lain di LAN tidak bisa mengintip PIN, melihat layar, atau mengunduh file milik peserta lain.
- **Kunci Sesi (Session Lock)**: Operator dapat menekan **Kunci Sesi** di layar penerima untuk menghentikan sementara presenter baru maupun kiriman file saat presentasi penting sedang berlangsung.
- **Filter File Berbahaya dan Protected View**: File program, skrip, pintasan Windows, serta file Office bermakro (`.exe`, `.bat`, `.ps1`, `.vbs`, `.lnk`, `.docm`, `.pptm`, `.xlsm`, dan sejenisnya) ditolak saat upload, dan file yang tersimpan diberi penanda keamanan Windows (`Zone.Identifier`) agar Office membukanya dalam mode Protected View.
- **Proteksi Browser dan Lokal**: Dilengkapi Content Security Policy (CSP) offline, validasi `Origin` dan `Host`, serta token sesi acak untuk aksi operator lokal.

## Catatan Penting Saat Pemakaian

### 1. Peringatan Sertifikat Browser (1 Kali Saja)
Browser mewajibkan koneksi HTTPS untuk mengizinkan fitur berbagi layar (`getDisplayMedia`) dan kamera. Karena aplikasi berjalan lokal di LAN tanpa domain publik, sertifikat dibuat otomatis (self-signed).
Saat pertama kali membuka alamat HTTPS di perangkat peserta:
- Chrome / Edge: Klik **Advanced** (Lanjutan) -> **Proceed to `<IP>` (unsafe)** (Lanjutkan).
- Firefox: Klik **Advanced** -> **Accept the Risk and Continue**.
- Safari (Mac / iOS): Klik **Show Details** -> **visit this website**.

### 2. Berbagi Audio (Suara Video / Presentasi)
- Centang opsi **"Bagikan Audio"** di halaman presenter.
- Saat popup browser pemilihan layar muncul di laptop, pilih **Tab Browser** atau **Seluruh Layar (Entire Screen)** dan centang kotak **"Share tab audio"** atau **"Share system audio"** di bagian bawah dialog browser.
- Jika saat video mulai di PC penerima tombol **"Klik untuk Aktifkan Suara"** muncul (karena kebijakan autoplay browser), klik sekali pada PC Command Center.

### 3. Windows Defender Firewall
Saat pertama kali menjalankan `wallcast.exe`, jika muncul popup **Windows Security Alert / Firewall**, centang **Private networks** (dan **Public networks** jika menggunakan Wi-Fi kantor) lalu klik **Allow access**, agar laptop dan HP peserta bisa mengakses server.

## Opsi Baris Perintah (CLI)

```text
wallcast.exe [OPSI]

Opsi:
  --port <PORT>            Port HTTPS untuk presenter & WebRTC [default: 8443]
  --http-port <HTTP_PORT>  Port HTTP lokal untuk layar penerima [default: 8080]
  --pin <PIN>              Tentukan PIN akses awal secara manual (default: 6 digit acak)
  --no-open                Jangan otomatis membuka browser saat dijalankan
  --upload-dir <DIR>       Folder tujuan file kiriman peserta [default: Downloads\WallCast_Files]
  --allow-remote-receivers Izinkan perangkat jaringan lain membuka Layar Penerima (dengan PIN)
  --max-upload-mb <MB>     Batas maksimal ukuran per kiriman file dalam MB [default: 100]
  -h, --help               Tampilkan bantuan
```

Contoh:

```powershell
.\wallcast.exe --pin 202601 --port 8443
```

## Cara Build dari Source

Pastikan Rust (`cargo` dan `rustc`) serta MSVC Build Tools sudah terpasang:

```powershell
cargo build --release
```

Hasil executable berada di `target\release\wallcast.exe`.
