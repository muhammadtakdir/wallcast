# WallCast

Aplikasi share screen LAN ringan, gratis, tanpa batas waktu, dan dapat berjalan offline menggunakan Rust + WebRTC. Dirancang khusus untuk Command Center, ruang rapat, dan presentasi di mana layar besar terhubung ke PC utama, sementara peserta presentasi langsung dari browser laptop, ponsel, atau tablet tanpa perlu menginstal aplikasi apa pun.

## Download (Windows, Linux, dan macOS)

- **Untuk peserta (presenter / penonton)**: Tidak perlu menginstal apa pun di Windows, Linux, macOS, Android, maupun iOS/iPadOS. Cukup buka browser dan masukkan alamat HTTPS + PIN 6 digit. (Khusus HP/tablet Android yang ingin membagikan **layar penuh beserta aplikasi aktif lain** seperti Termux atau browser, tersedia aplikasi pendamping **`wallcast-android.apk`** di halaman [GitHub Releases](https://github.com/muhammadtakdir/wallcast/releases/latest).)
- **Untuk PC utama / layar penerima (Command Center)**:
  - **Windows 10/11 64-bit** (download langsung): [`wallcast.exe` (~5,9 MB)](https://github.com/muhammadtakdir/wallcast/raw/main/dist/wallcast.exe)
  - **Linux 64-bit** (`wallcast-linux-x64`) dan **macOS** (`wallcast-macos-arm64` untuk Apple Silicon / `wallcast-macos-x64` untuk Intel): unduh dari [GitHub Releases](https://github.com/muhammadtakdir/wallcast/releases/latest) atau build langsung dari source (lihat panduan di bawah).

## Verifikasi Keaslian Unduhan

- **Checksum SHA-256**: Unduh `SHA256SUMS.txt` dari halaman rilis, lalu cocokkan hasil hash file yang diunduh:
  - Windows (PowerShell): `Get-FileHash .\wallcast.exe -Algorithm SHA256`
  - Linux: `sha256sum -c SHA256SUMS.txt --ignore-missing`
  - macOS: `shasum -a 256 -c SHA256SUMS.txt --ignore-missing`
- **Build Attestation (opsional, membutuhkan GitHub CLI)**: Verifikasi bahwa file benar-benar dibangun dari repositori ini dengan `gh attestation verify wallcast.exe --repo muhammadtakdir/wallcast` (ganti nama file sesuai unduhan Anda).
- **Penandatangan APK Android**: Verifikasi tanda tangan `wallcast-android.apk` dengan `apksigner verify --print-certs wallcast-android.apk` dan pastikan sidik jari SHA-256 sertifikat cocok dengan penandatangan resmi WallCast:
  - Format `apksigner`: `ecb9068d05694e8d22737b15fc6af3c1669a64bbfb5858a9c40ba7dea0e92f28`
  - Format `keytool`: `EC:B9:06:8D:05:69:4E:8D:22:73:7B:15:FC:6A:F3:C1:66:9A:64:BB:FB:58:58:A9:C4:0B:A7:DE:A0:E9:2F:28`

## Keunggulan Utama

- **1 File Portable (`wallcast.exe`)**: Cukup salin dan jalankan di PC penerima (Command Center). Tidak perlu instalasi di laptop atau HP peserta (Windows, macOS, Linux, Android, iOS/iPadOS).
- **Tanpa Batas Waktu dan Tanpa Internet**: Koneksi video dan audio langsung peer-to-peer (WebRTC) lewat LAN/Wi-Fi.
- **Keamanan PIN 6 Digit dan Anti Brute-Force**: Mencegah peserta salah kirim atau menebak PIN (5 kali salah otomatis diblokir sementara 5 menit).
- **Multi-Presenter dengan Preview Thumbnail Terpisah**: Hingga 8 peserta dapat terhubung bersamaan. Preview thumbnail antrean dan daftar file masuk tampil privat di **Panel Operator** (`/control`), bukan di layar besar (`/receiver`). Operator memilih layar yang tampil dengan 1 klik atau tombol angka `1`-`8`.
- **Hemat CPU, RAM, dan Wi-Fi**: Hanya presenter yang sedang tampil di layar besar yang mengalirkan video WebRTC; presenter lain berada dalam mode standby hemat daya.
- **Mode Penonton LAN (Opsional dengan PIN)**: Operator dapat mengaktifkan izin **Penonton LAN** dengan 1 klik agar peserta di ponsel, tablet, atau laptop yang duduk jauh dari proyektor maupun peserta lapangan yang sedang berbagi kamera bisa ikut menonton layar utama secara read-only.
- **Dukungan Audio dan Kontrol Layar**: Berbagi audio presentasi/video, kontrol HUD otomatis (mute, volume, fit/fill, fullscreen `F`, putuskan presenter), serta tombol ganti sumber layar.
- **Kirim File Lokal (Pengganti WhatsApp)**: Peserta rapat dapat mengirim file `.pptx`, `.pdf`, `.docx`, `.xlsx`, video, atau foto langsung ke PC Command Center lewat LAN.
- **QR Code Otomatis (Offline)**: Peserta cukup scan QR atau ketik alamat HTTPS yang tampil di layar utama.

## Cara Pakai Cepat di Command Center

1. Jalankan `wallcast.exe` di PC Command Center.
2. Browser otomatis membuka **Layar Utama** (`http://127.0.0.1:8080/receiver`) untuk ditampilkan ke videowall / layar besar (tampilan bersih: hanya QR Code & PIN saat standby, serta layar presenter aktif saat live).
3. Untuk mengatur antrean presenter atau membuka file kiriman peserta tanpa terlihat di layar besar, klik **Buka Panel Operator** atau buka `http://127.0.0.1:8080/control` pada monitor operator (Monitor 1).
4. Klik **"Layar Penuh & Aktifkan Audio"** pada Layar Utama agar suara presentasi aktif dan tampil penuh.
5. Di laptop atau HP peserta (presenter):
   - Pastikan berada di jaringan Wi-Fi / LAN yang sama.
   - Scan QR Code di layar besar atau buka alamat HTTPS yang tertera (misalnya `https://192.168.1.10:8443`).
   - Masukkan **PIN 6 digit** yang tampil di layar penerima, isi nama Anda, pilih kualitas, lalu klik **"Mulai Share Screen"**.
6. Jika ada beberapa peserta yang terhubung bersamaan:
   - Presenter pertama langsung tampil di layar utama; peserta berikutnya otomatis masuk ke antrean dalam status **STANDBY** (tanpa memutus presenter yang sedang tampil).
   - Operator dapat melihat **preview thumbnail** masing-masing presenter di **Panel Operator (`/control`)**, lalu klik thumbnail mana saja atau tekan tombol angka `1` sampai `8` untuk berpindah layar secara instan.
   - Klik **Layar Standby** di Panel Operator (atau **Standby** di HUD) untuk kembali ke tampilan QR tanpa memutus koneksi presenter yang sedang antre.

## Penggunaan di Ponsel dan Tablet (Android / iPhone / iPad)

Peserta yang menggunakan ponsel atau tablet tetap dapat langsung melakukan presentasi tanpa menginstal aplikasi apa pun (cukup scan QR Code atau buka alamat HTTPS di Chrome/Safari):

1. **Slide PDF / Gambar (Offline)**: Klik **"Pilih File Slide (PDF)"** untuk membuka pengelola dokumen/file HP (tidak terkunci ke galeri foto) atau **"Pilih Foto / Gambar"**. Mendukung deck PDF multi-halaman lengkap dengan lompat halaman, geser antar-slide, putar, zoom, laser pointer sentuh, dan coretan langsung ke layar Command Center. (Jika materi berupa PowerPoint `.pptx`, ekspor atau simpan ke PDF terlebih dahulu agar font dan tata letak tampil rapi.)
2. **Kamera**: Bagikan kamera belakang atau depan (+ suara mikrofon bila dicentang) beserta tombol balik kamera, cocok untuk menampilkan dokumen fisik, papan tulis ruangan, atau kondisi lapangan.
3. **Papan Tulis Digital**: Gambar atau tulis sketsa bebas secara real-time di layar Command Center (pilihan latar gelap/terang, warna, undo).

Catatan teknis browser mobile: Browser ponsel/tablet (Chrome Android, Safari iOS/iPadOS) tidak mengizinkan perekaman layar penuh aplikasi lain (`getDisplayMedia`) dari halaman web karena kebijakan keamanan sistem operasi. Untuk menampilkan aplikasi Android aktif (seperti Termux, browser, atau aplikasi kantor) tanpa kabel dan tanpa laptop, gunakan aplikasi pendamping **`wallcast-android.apk`** di bawah ini.

### Share Layar Penuh Aplikasi Aktif di Android (`wallcast-android.apk`)

Jika peserta memakai HP atau tablet Android dan ingin membagikan **seluruh layar beserta aplikasi lain yang sedang aktif** (Termux, browser, dokumen, dll.) langsung ke WallCast tanpa kabel/laptop:

1. Unduh dan pasang `wallcast-android.apk` dari halaman [GitHub Releases](https://github.com/muhammadtakdir/wallcast/releases/latest) (izinkan pemasangan dari sumber tepercaya bila diminta Android). Catatan transisi: pengguna yang sudah memasang APK v0.4.0 (bertanda tangan debug) perlu meng-uninstall sekali sebelum memasang v0.4.1 yang memakai keystore rilis resmi; pembaruan versi berikutnya bisa langsung dipasang di atasnya.
2. Pastikan HP/tablet Android berada di Wi-Fi / LAN yang sama dengan PC Command Center.
3. Buka aplikasi **WallCast Android**, ketuk **Scan QR** untuk memindai QR Code di Layar Utama agar alamat server dan pin sertifikat TLS (`#fp=<sha256>`) otomatis terverifikasi (atau ketik alamat `https://<IP>:8443`), isi nama dan **PIN 6 digit**.
4. Ketuk **Mulai Share Layar Penuh** dan setujui izin perekaman layar Android (`MediaProjection`). Jika mengetik alamat secara manual lalu sertifikat server di jaringan berubah, aplikasi akan menampilkan dialog perbandingan sidik jari sertifikat sebelum melanjutkan (tersedia juga tombol **Lupakan Sertifikat Tersimpan** untuk mereset pin lokal).
5. Setelah status menjadi `STANDBY` atau `LIVE`, Anda bebas berpindah ke **Termux**, browser, atau aplikasi lain—tampilan layar HP akan terus mengalir ke layar utama Command Center (dan thumbnail-nya muncul di Panel Operator `/control`).

## Kirim File ke PC Command Center (Pengganti WhatsApp)

Peserta rapat di ponsel, tablet, maupun laptop dapat mengirim file presentasi atau dokumen langsung ke PC Command Center tanpa WhatsApp dan tanpa internet:

1. Scan QR Code atau buka alamat HTTPS WallCast di browser perangkat peserta.
2. Pilih tab **Kirim File**, isi nama dan **PIN 6 digit**, lalu pilih satu atau beberapa file (`.pptx`, `.pdf`, `.docx`, `.xlsx`, `.mp4`, gambar, `.zip`, maksimal 100 MB per kiriman).
3. Klik **Kirim File ke Layar Utama** dan pantau progres unggahan secara langsung.
4. File otomatis tersimpan di folder `Downloads\WallCast_Files` (Windows) atau `~/Downloads/WallCast_Files` (Linux/macOS) pada PC Command Center (atau sesuai opsi `--upload-dir`) dan langsung muncul di panel **File Masuk dari Peserta** dengan tombol **Buka File** dan **Buka Folder** (1 kali klik).

## Instalasi dan Penggunaan di Linux dan macOS

WallCast dapat berjalan penuh sebagai server penerima (Command Center) di Linux dan macOS karena aplikasi ini 100% dikompilasi menjadi single binary tanpa ketergantungan UI sistem. Sedangkan pengguna Linux/macOS yang hanya menjadi **peserta (presenter / penonton)** cukup membuka alamat HTTPS WallCast di browser (Chrome, Chromium, Firefox, atau Safari) tanpa instalasi apa pun.

### Linux (Ubuntu, Debian, Fedora, Arch, dll.)

**Cara 1: Memakai binary siap pakai dari GitHub Releases**

```bash
chmod +x wallcast-linux-x64
./wallcast-linux-x64
```

**Cara 2: Build dari source**

1. Pasang kompiler C dan toolchain Rust (`rustup`):
   - Ubuntu / Debian: `sudo apt update && sudo apt install -y build-essential git curl`
   - Fedora: `sudo dnf install -y gcc git curl`
   - Arch Linux: `sudo pacman -S --needed base-devel git curl`
   - Pasang Rust: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh` (lalu muat ulang shell / `source ~/.cargo/env`).
2. Clone repositori, build, dan jalankan:

```bash
git clone https://github.com/muhammadtakdir/wallcast.git
cd wallcast
cargo build --release --locked
./target/release/wallcast
```

Catatan Linux:
- Bila firewall aktif (`ufw` atau `firewalld`), izinkan port `8443/tcp` (dan `8080/tcp` bila diperlukan), misalnya `sudo ufw allow 8443/tcp`.
- Sertifikat TLS lokal di-cache di `~/.cache/wallcast/certs` dengan izin ketat (`0700`/`0600`) dan file kiriman peserta disimpan di `~/Downloads/WallCast_Files`.
- Pada sesi desktop Wayland, presenter yang ingin berbagi layar di Linux disarankan memakai Chrome/Chromium/Firefox modern agar `getDisplayMedia` lewat PipeWire/xdg-desktop-portal berjalan lancar.

### macOS (Apple Silicon M1/M2/M3/M4 dan Intel)

**Cara 1: Memakai binary siap pakai dari GitHub Releases**

Unduh `wallcast-macos-arm64` (Mac Apple Silicon) atau `wallcast-macos-x64` (Mac Intel), lalu jalankan di Terminal:

```bash
chmod +x wallcast-macos-arm64
xattr -d com.apple.quarantine ./wallcast-macos-arm64
./wallcast-macos-arm64
```

Keterangan: perintah `xattr -d com.apple.quarantine` diperlukan satu kali karena binary rilis open-source ini belum ditandatangani dengan sertifikat berbayar Apple Developer (Gatekeeper).

**Cara 2: Build dari source**

```bash
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
git clone https://github.com/muhammadtakdir/wallcast.git
cd wallcast
cargo build --release --locked
./target/release/wallcast
```

Catatan macOS:
- Saat berbagi layar dari Mac sebagai presenter, izinkan browser pada **System Settings -> Privacy & Security -> Screen & System Audio Recording** (mungkin perlu membuka ulang browser setelah izin diberikan).
- Bila macOS Firewall aktif, klik **Allow** saat muncul konfirmasi jaringan untuk `wallcast`.
- Sertifikat TLS lokal di-cache di `~/Library/Caches/wallcast/certs` dan file kiriman peserta disimpan di `~/Downloads/WallCast_Files`.

## Mode Penonton LAN (Tonton dari Ponsel / Tablet / Laptop)

Untuk peserta rapat yang duduk jauh dari layar proyektor atau peserta di luar ruangan yang sedang membagikan kamera dan ingin memantau tampilan layar utama di perangkatnya sendiri:

1. Di PC Command Center, operator mengaktifkan tombol **Penonton LAN** pada **Panel Operator** (`/control`) atau pada **Layar Utama** (`/receiver`), atau menjalankan server dengan opsi `--allow-remote-receivers`. Setelah diaktifkan, **PIN Penonton LAN** (6 digit yang berbeda dari PIN Presenter) tampil khusus di **Panel Operator** (`/control`), tidak pernah ditampilkan di Layar Utama.
2. Peserta membuka `https://<IP-SERVER>:8443/receiver` di browser ponsel, tablet, atau laptop (atau klik tautan **Buka Mode Penonton (/receiver)** di bagian bawah halaman presenter — bisa dibuka di tab terpisah sambil tetap berbagi kamera/slide).
3. Masukkan **PIN Penonton 6 digit** dari operator (atau **PIN Presenter** bagi presenter yang ingin memantau layar), lalu klik **Tonton Layar Utama**.
4. Mode Penonton LAN bersifat **read-only** (hanya menonton + kontrol mute/volume/fullscreen di perangkat sendiri; tidak bisa berbagi layar atau mengirim file, tidak menampilkan antrean presenter lain, thumbnail, atau file masuk, dan tidak bisa mengambil alih kontrol operator), dibatasi maksimal **8 penonton LAN bersamaan**, serta nonaktif secara default sampai diizinkan oleh operator. Jika operator mematikan **Penonton LAN**, seluruh penonton jarak jauh otomatis terputus.

## Fitur Keamanan Bawaan

- **Pinning Sertifikat TLS (QR + TOFU) & Sidik Jari Visual**: QR Code di Layar Utama menyertakan sidik jari SHA-256 sertifikat server (`#fp=...`), sehingga aplikasi **WallCast Android** otomatis memverifikasi keaslian server sejak koneksi pertama. Jika alamat diketik manual, aplikasi memakai TOFU (*Trust On First Use*) dan akan menolak koneksi serta meminta konfirmasi dialog bila sertifikat berubah. Sidik jari pendek TLS (SHA-256) juga tampil di Layar Utama (`/receiver`), Panel Operator (`/control`), dan terminal server agar pengguna laptop yang menyalin tautan dapat mencocokkannya di detail sertifikat browser.
- **Pemisahan PIN Presenter dan PIN Penonton LAN**: WallCast memisahkan **PIN Presenter** (untuk share layar dan kirim file, tampil di Layar Utama) dengan **PIN Penonton LAN** (read-only, hanya tampil di Panel Operator `/control` saat Penonton LAN diaktifkan). Pemegang PIN Penonton tidak dapat berbagi layar ataupun mengunggah file ke PC Command Center.
- **Mode Moderasi Operator (`STANDBY` Awal)**: Operator dapat mengaktifkan tombol **Moderasi: Wajib Pilih (STANDBY)** di `/control` atau `/receiver` (maupun flag `--require-approval`) sehingga setiap presenter baru selalu masuk antrean `STANDBY` dan tidak langsung tampil ke layar utama sebelum dipilih oleh operator.
- **Layar Penerima dan Panel Operator Khusus PC Utama**: Secara default, mode Layar Penerima (`/receiver`), Panel Operator (`/control`), dan daftar file masuk hanya dapat dibuka dari PC Command Center (`127.0.0.1`), sehingga perangkat lain di LAN tidak bisa mengintip PIN, melihat layar, atau mengunduh file milik peserta lain. Bila mode **Penonton LAN** diaktifkan oleh operator, perangkat di jaringan hanya dapat mengakses siaran layar secara read-only dengan PIN Penonton 6 digit (maksimal 8 perangkat) tanpa pernah menerima PIN, thumbnail antrean, daftar file, atau tombol kendali operator.
- **Privasi Layar Besar**: Thumbnail presenter yang sedang mengantre serta daftar file masuk peserta hanya dikirim ke Panel Operator (`/control`), tidak pernah ditampilkan di Layar Utama (`/receiver`).
- **Kunci Sesi (Session Lock)**: Operator dapat menekan **Kunci Sesi** untuk menghentikan sementara presenter baru maupun kiriman file saat presentasi penting sedang berlangsung.
- **Filter File Berbahaya dan Protected View**: File program, skrip, pintasan Windows, serta file Office bermakro (`.exe`, `.bat`, `.ps1`, `.vbs`, `.lnk`, `.docm`, `.pptm`, `.xlsm`, dan sejenisnya) ditolak saat upload, dan file yang tersimpan diberi penanda keamanan Windows (`Zone.Identifier`) agar Office membukanya dalam mode Protected View.
- **Proteksi Jaringan dan Anti-DoS**: Dilengkapi batas koneksi WebSocket & presenter per-IP (PC utama dikecualikan agar tidak terblokir), timeout koneksi WebSocket tidak terautentikasi (15 detik), batas upload paralel + reservasi kuota total, validasi URL QR lokal, anti open-redirect, Content Security Policy (CSP) offline, validasi `Origin` dan `Host` (HTTP/1.1 & HTTP/2), serta token sesi acak untuk aksi operator lokal.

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
  --pin <PIN>              Tentukan PIN presenter awal secara manual (default: 6 digit acak)
  --viewer-pin <PIN>       Tentukan PIN penonton LAN awal secara manual (default: 6 digit acak berbeda)
  --no-open                Jangan otomatis membuka browser saat dijalankan
  --upload-dir <DIR>       Folder tujuan file kiriman peserta [default: Downloads\WallCast_Files]
  --allow-remote-receivers Izinkan perangkat jaringan lain membuka Layar Penerima (dengan PIN Penonton)
  --require-approval       Mode moderasi: setiap presenter baru selalu masuk STANDBY sampai dipilih operator
  --max-upload-mb <MB>     Batas maksimal ukuran per kiriman file dalam MB [default: 100]
  -h, --help               Tampilkan bantuan
```

Contoh:

```powershell
.\wallcast.exe --pin 202601 --port 8443
```

## Cara Build dari Source

Pastikan Rust (`cargo` dan `rustc` lewat `rustup`) serta toolchain C/C++ sistem (MSVC Build Tools di Windows, `build-essential`/`gcc` di Linux, atau Xcode Command Line Tools di macOS) sudah terpasang:

```bash
cargo build --release --locked
```

Hasil executable berada di `target\release\wallcast.exe` (Windows) atau `target/release/wallcast` (Linux/macOS).
