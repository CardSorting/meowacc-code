<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Kendalikan AI di Komputer Anda Sendiri, Tanpa Pajak Cloud

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Kokpit Bedah Natif Anda untuk Rekayasa Perangkat Lunak AI • `$0` Selamanya di VS Code & CLI • 0% Markup Token

[![Rilis](https://img.shields.io/badge/Release-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Pengujian Terverifikasi](https://img.shields.io/badge/Verified_Tests-576_Passed-2ea44f.svg?style=flat-square)](#-apa-yang-benar-benar-anda-rasakan-kecepatan-dan-keamanan-terverifikasi)
[![Arsitektur](https://img.shields.io/badge/Architecture-97.01%25_Sovereign-22d3ee.svg?style=flat-square)](#-untuk-maintainer-arsitektur-bersih-dalam-5-menit)
[![Markup Token](https://img.shields.io/badge/Token_Markup-0%25_Forever-ec4899.svg?style=flat-square)](#-dua-pintu-satu-mesin-dibangun-untuk-developer-tim-dan-pemangku-kepentingan)
[![Lisensi](https://img.shields.io/badge/License-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Belum pernah memakai kokpit coding AI sebelumnya? Mulai langsung di sini.</b><br/>
  <b>HEAV3NS-MICRO</b> memungkinkan AI membaca proyek Anda, mengusulkan suntingan dengan pensil sebelum menyentuh berkas asli, membatalkan kesalahan apa pun dalam satu klik, bahkan mengoperasikan aplikasi desktop dengan aman — berjalan secara natif di <b>komputer Anda sendiri</b> dengan dukungan <b>65+ penyedia AI</b>, model lokal gratis, serta <b>langganan ChatGPT, Claude, atau Gemini yang sudah Anda bayar</b>, dengan <b>0% markup selamanya</b>.
</p>

<p align="center">
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-419.md">Español</a> ·
  <a href="README.pt-BR.md">Português</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.hi.md">हिन्दी</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <a href="README.it.md">Italiano</a> ·
  <a href="README.pl.md">Polski</a> ·
  <a href="README.ar.md">العربية</a> ·
  <a href="README.ca.md">Català</a>
</p>

</div>

---

## 🧭 Mulai dari Apa yang Anda Butuhkan

Anda tidak perlu membaca halaman ini seperti buku panduan. Langsung lompat ke bagian yang paling relevan untuk Anda saat ini:

| Siapa Anda / Apa yang Anda Inginkan | Langsung ke Sini | Waktu |
| :--- | :--- | :---: |
| **Baru mengenal agen coding AI** — *"Jelaskan apa fungsinya dengan bahasa sehari-hari."* | [Mengapa Kami Membangun Ini (Misi & Harapan)](#-misi-dan-harapan-kami-mengapa-proyek-ini-ada) → [Tonton 5 Animasi Langsung](#-lihat-cara-kerjanya-dalam-60-detik-tanpa-istilah-rumit) | 2 mnt |
| **Developer** — *"Biarkan saya mencoba gratis tanpa kunci API dan melihat perbandingannya."* | [Coba dalam 30 Detik](#-coba-dalam-30-detik-tanpa-perlu-kunci-api) · [Standar Industri vs. Strategi Kami](#-standar-industri-saat-ini-vs-strategi-kami) | 1 mnt |
| **Founder, Manajer, atau Pemangku Kepentingan** — *"Tunjukkan hitungan harga, keamanan, dan peta jalannya."* | [Dua Pintu, Satu Mesin](#-dua-pintu-satu-mesin-dibangun-untuk-developer-tim-dan-pemangku-kepentingan) · [Pencapaian & Peta Jalan 4 Horizon](#-pencapaian-yang-sudah-dirilis-dan-empat-horizon-ke-depan) | 3 mnt |
| **Maintainer atau Kontributor** — *"Tunjukkan bagaimana basis kode tetap bersih dan cara menjalankan pengujian."* | [Lab 5 Menit untuk Maintainer](#-untuk-maintainer-arsitektur-bersih-dalam-5-menit) · [Kecepatan & Keamanan Terverifikasi](#-apa-yang-benar-benar-anda-rasakan-kecepatan-dan-keamanan-terverifikasi) | 5 mnt |

---

## 🎯 Misi dan Harapan Kami: Mengapa Proyek Ini Ada

> [!IMPORTANT]
> **Misi Kami:** Memberikan setiap pembuat perangkat lunak, tim, dan maintainer open-source sebuah **kokpit yang cepat, tenang, dapat dibatalkan kapan saja, dan sepenuhnya dimiliki pengguna** untuk rekayasa perangkat lunak otonom — berjalan secara natif di perangkat keras Anda sendiri, dengan **nol beban browser**, **nol markup token**, serta **kendali keputusan manusia selalu di kursi pengemudi**.

### Masalah yang Dirasakan Semua Orang Saat Ini

Model AI telah melampaui batas bersejarah: kini mereka dapat membaca seluruh repositori, menulis fitur, memperbaiki bug, menjalankan pengujian, dan mengeklik aplikasi nyata dalam hitungan detik.

Namun, sebagian besar alat coding AI masih memaksa Anda menerima kompromi yang tidak nyaman:
- **Tab browser yang berat** yang menghabiskan bergiga-giga RAM sambil membuat Anda harus mengawasi setiap baris perubahan.
- **Tagihan ganda:** membayar `$20–$49/kursi/bln` untuk pembungkus editor *di atas* paket ChatGPT, Claude, atau API yang sudah Anda bayar — sering kali disertai markup token tersembunyi.
- **Kecemasan diam-diam:** khawatir perintah AI berikutnya akan menimpa berkas yang belum disimpan, membakar `$40` dalam perulangan tak disengaja, mengeklik tombol yang salah di layar Anda, atau membaca rahasia `.env` Anda.

### Harapan Kami untuk Proyek Ini

**`HEAV3NS-MICRO`** dibangun dari satu keyakinan sederhana: **kecerdasan perangkat lunak harus menjadi milik orang-orang yang membangun perangkat lunak, bukan perantara cloud sewaan.**

Kami berharap platform ini membantu melahirkan era berkarya yang lebih tenang dan berkualitas tinggi, di mana:
1. **Komputer Anda adalah markas utama.** Dikompilasi dalam Rust murni dan Swift/AppKit natif macOS, semuanya berjalan lokal di perangkat keras Anda sendiri — cepat, hening, dan bahkan mampu berjalan **100% luring** dengan model AI lokal.
2. **Delegasi besar terasa benar-benar aman.** Setiap suntingan dimulai di atas kertas pensil sebelum menyentuh disk, setiap langkah memiliki titik pemulihan satu klik (bahkan di luar Git), dan lima kunci pengaman fisik berdiri di antara kesalahan AI dan data pribadi Anda.
3. **Alat hebat melipatgandakan keahlian Anda tanpa mengunci Anda.** Mulai gratis selamanya di dalam VS Code atau terminal Anda (`MEOWACC-VS` Classic), hubungkan salah satu dari **65+ penyedia** atau langganan AI Anda yang ada dengan **0% markup**, dan beralihlah ke kokpit Mac natif hanya ketika Anda menginginkan kecepatan multi-jendela dan swarm paralel.

![Dua Pintu, Satu Mesin Berdaulat — Classic ($0 di VS Code) dan Native Mac ($8/mo) menyatu ke dalam inti Rust HEAV3NS-MICRO di 65+ penyedia dengan 0% markup](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Lihat Cara Kerjanya dalam 60 Detik (Tanpa Istilah Rumit)

Jika Anda belum pernah menggunakan agen coding otonom sebelumnya, lupakan istilah teknis yang membingungkan. Semua yang dilakukan `HEAV3NS-MICRO` bertumpu pada **lima gagasan keamanan dan kecepatan sehari-hari** yang dapat Anda lihat langsung di bawah ini.

![Alur Operasi Kokpit Bedah — Dial Postur 5-Henti, Kaset Rewind SHA-256, dan Swarm 4-Pod di dalam Pengurungan Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Sketsa dengan Pensil Terlebih Dahulu. Batalkan Apa Pun dalam Satu Klik.
**Yang terjadi saat ini:** Sebagian besar alat AI langsung menulis menimpa berkas asli Anda. Jika terjadi kesalahan di folder yang berantakan (atau folder tanpa Git), Anda sendiri yang harus membereskan kekacauannya.
**Yang terjadi di sini:** Anda memilih seberapa besar kebebasan yang diberikan kepada AI (`Look Only`, `Ask First`, `Preview Edits`, atau `Auto-Pilot`). Perubahan dibuat drafnya di atas **lembar pratinjau pensil** terlebih dahulu agar Anda bisa memeriksa selisihnya sebelum menyimpan — dan **snapshot Mesin Waktu** otomatis memungkinkan Anda memutar balik berkas sekaligus status percakapan dalam satu klik.

![Animasi Sketsa dengan Pensil Terlebih Dahulu dan Batalkan Apa Pun dalam Satu Klik](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Tugas Cepat Tidak Pernah Menunggu Tugas Lambat (`3.65×` Lebih Cepat)
**Yang terjadi saat ini:** Agen naif menjalankan satu langkah pada satu waktu seperti kemacetan satu jalur — tiga pembacaan berkas yang cepat tertahan di belakang satu suntingan yang lambat. Lebih buruk lagi, bot paralel menyunting berkas yang sama bersamaan hingga merusaknya.
**Yang terjadi di sini:** Tugas baca-saja melaju kencang di **jalur ekspres paralel**, sementara suntingan berkas mengantre rapi di **satu jalur tulis terkunci** — memangkas tolok ukur multi-langkah langsung kami dari `190 ms` menjadi `52 ms` (**`3.65×` lebih cepat**) tanpa satu pun tabrakan berkas.

![Animasi Tugas Cepat Tidak Pernah Menunggu Tugas Lambat](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Lihat Dua Kali Sebelum Mengeklik — dan Kendali Tetap di Tangan Anda
**Yang terjadi saat ini:** Skrip otomatisasi layar biasa mengambil tangkapan layar yang lamban sekitar `~8.5 s`, mengeklik membabi buta pada koordinat lama (tak sengaja mengenai popup), atau berebut kendali mouse Anda sendiri.
**Yang terjadi di sini:** Penglihatan layar natif macOS membaca struktur UI langsung dalam **`13.45 ms`**, memastikan tombol tidak tertutup oleh popup *sebelum* mengeklik, memverifikasi tombol benar-benar berubah status *setelah* diklik, dan **langsung berhenti seketika saat Anda menyentuh mouse atau keyboard**.

![Animasi Lihat Dua Kali Sebelum Mengeklik dan Kendali Tetap di Tangan Anda](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Jangan Pernah Bayar Dua Kali untuk Konteks yang Sama — Jangan Pernah Mogok di Tengah Tugas
**Yang terjadi saat ini:** Pada tugas panjang, alat AI mengirim ulang berhalaman-halaman riwayat lama di setiap giliran — membuat tagihan token melonjak tajam (habis `$47`) — lalu mogok total jika API mencapai batas laju atau kehabisan kredit.
**Yang terjadi di sini:** **Penanda memori** cerdas menjaga konteks sebelumnya tetap tersimpan di cache (memangkas biaya agen layar multi-langkah termodelkan hingga **`~94%`**). Jika API berbayar mencapai batas di tengah tugas, pengalih otomatis secara mulus memindahkan eksekusi ke **langganan ChatGPT/Claude Anda yang sudah ada (`$0`)** atau **Ollama lokal** sehingga tugas selesai tanpa kehilangan satu kalimat pun.

![Animasi Jangan Pernah Bayar Dua Kali untuk Konteks dan Jangan Pernah Mogok di Tengah Tugas](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Lima Kunci Pengaman Independen Melindungi Komputer Anda
**Yang terjadi saat ini:** Banyak alat agen hanya *meminta AI dengan sopan* agar tidak menghapus basis data atau membaca kata sandi `.env` Anda — sambil memberinya terminal tanpa batas.
**Yang terjadi di sini:** Bahkan jika AI membuat tebakan buruk, **lima kunci independen yang ditegakkan oleh Rust dan macOS** menangkisnya seketika (memblokir pengalihan rahasia, penghapusan produksi/DB, pelarian sandbox, kebocoran rahasia, dan perulangan tak terkendali) sementara kontrol **Jeda / Henti / Batalkan** Anda tetap instan secara permanen (`0 ms`).

![Animasi Lima Kunci Pengaman Independen Melindungi Komputer Anda](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Lima Janji Sederhana yang Mudah Diingat

1. **Tidak ada yang menyentuh disk sebelum Anda mengizinkan** — pratinjau dengan pensil, terapkan dengan aman, batalkan kapan saja.
2. **Pembacaan cepat, penulisan terkunci** — kecepatan paralel tanpa race condition.
3. **Nol markup token, selamanya** — gunakan salah satu dari **65+ penyedia AI**, model lokal gratis, atau paket Anda yang sudah ada.
4. **Anda selalu memegang kursor** — otomatisasi layar memeriksa dua kali dan langsung mengalah begitu Anda bergerak.
5. **Pagar pengaman OS nyata, bukan sekadar prompt sopan** — keamanan ditegakkan di Rust terkompilasi dan macOS Seatbelt.

<details>
<summary>📖 <b>Penasaran apa nama tiap mekanisme di balik kap mesinnya? (Glosarium Teknis Opsional)</b></summary>
<br/>

| Konsep Bahasa Sehari | Nama di Dalam Basis Kode | Lokasi |
| :--- | :--- | :--- |
| **Dial Kendali Anda (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Lembar Pratinjau Pensil (`/vfs`, `/diff`)** | `SessionVfs` (overlay RAM dengan pemeriksaan hash dasar sebelum `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Pembatalan Mesin Waktu (`/undo`, `/restore`)** | `REWIND` (brankas SHA-256 `WorkspaceSnapshotCas` + `ArenaAllocator` 16-MiB) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Penglihatan Struktural Sebelum Menyunting** | `SPIDER` (AST kode, aturan impor, tata letak UI & deteksi popup) | [`src/plumbing/`](../../src/plumbing/) |
| **Memori Otot Jangka Panjang & Antrean Cepat** | `BROCCOLI` (memori alur kerja terkalibrasi + `BroccoliJobQueue` 4-heap tangguh) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Lihat Dua Kali Sebelum & Sesudah Mengeklik** | `Wrapper A` (hitbox/oklusi/sewa desktop) + `Wrapper B` (bukti delta-status) | [`src/core/`](../../src/core/) |
| **Penjaga Produksi & Perintah Destruktif** | `TITAN-FIREWALL` + macOS `sandbox-exec` Seatbelt + HTTP `Policy::none()` | [`src/plumbing/`](../../src/plumbing/) |
| **Konteks Bertanda & Pengalih Cadangan `$0`** | Cache KV Bergulir 4-Breakpoint + Pelipatan Histeresis + Failover Paket-Auth | [`src/infrastructure/`](../../src/infrastructure/) |
| **Aturan Folder 5-Lapisan yang Bersih** | Joyzoning 5-Zona (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Standar Industri Saat Ini vs. Strategi Kami

Mengapa membangun mesin baru dari nol dengan Rust dan Swift alih-alih merilis ekstensi browser atau pembungkus cloud lainnya? Karena **strategi dasarnyalah yang mengubah seluruh pengalaman Anda — kecepatan, harga, privasi, dan keandalan.**

![Pembungkus Cloud vs. Silikon Anda Sendiri — Membandingkan tumpukan browser berpajak cloud yang membengkak dengan kokpit natif Rust dan Apple Silicon](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Bagaimana Strategi Produk & Rekayasa Kami Dibandingkan

| Pertanyaan Sehari-hari | Standar Industri Umum *(IDE Electron Per-Kursi & VM Agen Cloud)* | Strategi Kami di `HEAV3NS-MICRO` | Apa yang Berubah bagi Anda |
| :--- | :--- | :--- | :--- |
| **Di mana ia berjalan?** | Editor Electron/Chromium yang berat atau VM cloud jarak jauh sewaan | **Mesin Rust murni + kokpit natif macOS Swift/AppKit** di mesin Anda sendiri | Mulai seketika, nol pemborosan RAM browser, berjalan luring dengan model lokal |
| **Bagaimana cara bayarnya?** | `$20–$49/seat/mo` ditambah batas kredit buram atau markup token | **`$0` Classic selamanya** (VS Code + CLI), **`$8/mo` Native Mac**, **`$39/mo` flat untuk 15 kursi**, **0% markup token** | Pertahankan langganan AI Anda yang ada; studio menghemat hingga **`$6,552/thn`** |
| **Bagaimana jika AI merusak berkas?** | Menulis langsung ke disk; bergantung pada `git checkout` (berantakan pada folder kotor atau non-Git) | **Pratinjau pensil (`SessionVfs`) + snapshot Mesin Waktu SHA-256 `O(1)` (`REWIND`)** | Periksa selisih sebelum menulis ke disk dan putar balik dengan bersih di mana saja |
| **Apa yang terjadi di tugas panjang?** | Mengirim ulang riwayat membengkak tiap giliran (tebing `$47`); mogok pada batas `402`/`429` | **Penanda memori 4-breakpoint + pelipatan histeresis + pengalih cadangan `$0` di tengah giliran** | Belanja token CUA multi-langkah termodelkan **`-94%`** dan nol mogok di tengah tugas |
| **Bagaimana ia mengeklik tombol?** | Skrip lambat `~8.5 s` menembak koordinat buta yang berebut mouse Anda | **Penglihatan layar natif macOS `13.45 ms` + verifikasi ganda + langsung mengalah ke manusia** | Pembacaan layar **`~600×` lebih cepat** dan nol perulangan klik buta |
| **Bagaimana mesin Anda dilindungi?** | Peringatan system-prompt ("tolong jangan jalankan `rm -rf`") dengan akses shell terbuka | **5 kunci fisik di Rust & macOS**: sandbox Seatbelt, `TITAN`, HTTP tanpa-redirect, pembersihan rahasia, isolasi udara `--local-only` | Keamanan tidak pernah bergantung pada harapan agar model AI bersikap sopan |

---

## 💼 Dua Pintu, Satu Mesin: Dibangun untuk Developer, Tim, dan Pemangku Kepentingan

Kami percaya alat developer hebat harus meraih kepercayaan Anda **sebelum** meminta sepeser pun — dan tidak pernah menyandera pekerjaan Anda. Baik permukaan Classic gratis kami maupun kokpit Native Mac yang didanai karya penggunanya menjalankan **mesin Rust `HEAV3NS-MICRO` yang persis sama** serta berbagi 100% riwayat, snapshot pembatalan, dan kunci Anda.

| Paket | Permukaan | Harga | Yang Anda Dapatkan |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Ekstensi VS Code + CLI Terbuka | **`$0` selamanya** | Mesin Rust `HEAV3NS-MICRO` penuh, draf pensil `/diff`, pembatalan instan `REWIND`, pemeriksaan keamanan struktural, model gratis bawaan, **0% markup** di 65+ penyedia. |
| **`Native` (`MEOWACC` Mac)** | Kokpit macOS Swift/AppKit Bertanda Tangan | **`$8/mo` tahunan** (`$10/mo` bulanan) | Semua fitur Classic + kecepatan natif macOS (nol Electron), 4 Pod ruang kerja bersamaan, **Agent Swarm** paralel, **Auto-Review**, **Computer Use**, pembaruan Sparkle. |
| **`Small Studio`** | Lisensi Organisasi Flat (hingga 15 kursi) | **`$39/mo` tahunan** (`$49/mo` bulanan) | Kokpit Native Mac untuk seluruh tim Anda (**`$2.60/seat`** saat penuh), Radar Swarm bersama, Tim Spesialis, observabilitas belanja & paket audit. |
| **`Enterprise`** | Natif Skala Organisasi (hingga 250 kursi) | **`$249/mo` tahunan** (`$299/mo` bulanan) | Semua fitur Small Studio (**`$1.00/seat`** saat penuh), tata kelola isolasi udara `--local-only`, kursi auditor Keuangan baca-saja & SLA prioritas. |

### Mengapa Harganya Sangat Rendah (Ekonomi Karya yang Transparan)

Sebagian besar IDE AI mematok `$20–$49/seat/mo` karena mereka menyewa VM cloud atau membakar dana VC. Karena **`HEAV3NS-MICRO` berjalan di silikon Anda sendiri** dan tidak pernah menjual ulang token Anda (`$0` biaya VM cloud, `$0` penjualan ulang token), **`$8/mo` tahunan (`$10/mo` bulanan)** langsung mendanai notarisasi Apple Developer, pemeliharaan 65-penyedia, dan rekayasa independen tanpa bloat.

| Siapa Anda | Biaya Bulanan dengan `HEAV3NS` | Biaya Umum IDE AI Per-Kursi | Penghematan Anda Setiap Tahun |
| :--- | :--- | :--- | :---: |
| **Developer Solo di VS Code / CLI** | **`$20/mo`** *(Paket AI Anda `$20` + Classic **`$0`**)* | `$40/mo` *(Paket AI `$20` + IDE `$20`)* | **`$240 / thn`** |
| **Pilot Solo di Native Mac** | **`$28/mo`** *(Paket AI Anda `$20` + Native **`$8/mo`**)* | `$40/mo` *(Paket AI `$20` + IDE/Cloud VM `$20`)* | **`$144 / thn`** |
| **Tim Startup 5 Orang** | **`$39/mo`** *(Small Studio flat · `$7.80/seat`)* | `$195/mo` *(`5 × $39/seat/mo`)* | **`$1,872 / thn`** |
| **Studio Produk 15 Orang** | **`$39/mo`** *(Small Studio flat · `$2.60/seat`)* | `$585/mo` *(`15 × $39/seat/mo`)* | **`$6,552 / thn`** |

---

## 🗺️ Pencapaian yang Sudah Dirilis dan Empat Horizon ke Depan

Kami merilis fondasi rekayasa yang dapat diverifikasi terlebih dahulu — lalu membagikan visi jangka panjang kami secara terbuka agar developer, maintainer, dan pemangku kepentingan tahu persis apa yang sudah bekerja **hari ini** dan ke mana platform ini **melangkah berikutnya** (daftar periksa rinci ada di [`ROADMAP.md`](../../ROADMAP.md)).

![Dirilis Hari Ini Menuju Empat Horizon ke Depan — Lima tonggak fondasi terverifikasi naik menembus empat gerbang horizon masa depan](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Sudah Dirilis & Terverifikasi Hari Ini (`v0.1.0` → `v1.1.26`)

| Tonggak | Status | Apa yang Dihadirkan bagi Pengguna |
| :--- | :---: | :--- |
| **1. Pembatalan Aman & Inti Reversibel** | ✅ Aktif | Runtime Rust murni, dial otonomi 5-henti `Shift+Tab`, pratinjau draf pensil `/vfs`, pembatalan SHA-256 `O(1)` `REWIND`, dan verifikasi luring tanpa kunci (`--flight`). |
| **2. 65+ Model AI dengan 0% Markup** | ✅ Aktif | Dukungan langsung untuk OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, Ollama/vLLM lokal, dan OAuth PKCE ChatGPT Rust murni — nol pajak perantara. |
| **3. Swarm Cepat & Antrean Tangguh** | ✅ Aktif | Penjadwalan baca paralel / tulis berpagar (DAG **`3.65×` lebih cepat**), antrean prioritas 4-heap tangguh (`66,805` pekerjaan/dtk), log CRC32 tahan-crash, dan pengurungan keamanan 5-cincin. |
| **4. Kokpit Native Mac & Penglihatan Cepat** | ✅ Aktif | Aplikasi desktop Swift/AppKit bertanda tangan (`172` berkas Swift natif), Studio Multi-Bot, penglihatan layar natif macOS `13.45 ms`, sewa desktop lintas-proses, dan Pengambilalihan Manusia instan. |
| **5. Penjaga Biaya Cerdas & MCP (`v1.1.26`)** | ✅ Aktif | Penanda memori KV 4-breakpoint, pelipatan histeresis (`-94%` biaya CUA termodelkan), failover cadangan `$0` di tengah giliran, pemulihan diri luapan darurat, dan **29 alat MCP natif**. |

### Empat Horizon ke Depan (Peta Jalan Jangka Panjang Kami)

| Horizon | Target | Apa yang Sedang Kami Bangun Berikutnya & Mengapa Penting |
| :--- | :---: | :--- |
| **Horizon I — Penglihatan Layar 60 Hz Real-Time** | `v0.2.0` | Terhubung langsung ke framebuffer `ScreenCaptureKit` macOS tanpa-salin dan pemancangan glif optik perangkat keras (`< 16.6 ms` persepsi-ke-aksi layar penuh) ditambah federasi MCP dua arah penuh sehingga alat atau editor apa pun dapat langsung terpasang. |
| **Horizon II — Cabang Perjalanan Waktu & Pelacakan Kode-ke-Piksel** | `v0.3.0` | Menghubungkan setiap tombol yang dapat diklik di layar Anda langsung kembali ke baris kode sumber persis yang menggambarnya — dan memungkinkan agen paralel **membuat 3 cabang semesta perjalanan waktu yang terisolasi**, menguji perbaikan bersaing secara bersamaan, lalu menggabungkan hanya pemenang yang terverifikasi. |
| **Horizon III — Keterampilan Belajar-Mandiri & Verifikasi Merah-Biru** | `v0.4.0` | Mengubah setiap hambatan sulit yang berhasil dipecahkan agen menjadi keterampilan pakai-ulang yang teruji otomatis dan lolos pemeriksaan keamanan untuk dibagikan lintas proyek — serta memasangkan setiap agen penulis kode dengan penguji adversarial independen sebelum apa pun di-commit. |
| **Horizon IV — Kecerdasan Hibrida Lokal + Frontier** | `v1.0.0` | Menjalankan persepsi instan, pemancangan keamanan, dan pemeriksaan cepat pada Apple Silicon Neural Engine milik Mac Anda sendiri seharga `$0` sambil mencadangkan model frontier untuk terobosan arsitektur mendalam — menjaga setiap basis kode tetap sehat dan berdaulat secara berkesinambungan. |

---

## 📊 Apa yang Benar-Benar Anda Rasakan: Kecepatan dan Keamanan Terverifikasi

Alih-alih meminta Anda memercayai klaim pemasaran, setiap angka di bawah ini **diukur langsung di atas laptop standar** menggunakan perintah bawaan dengan **nol kunci API**:

![Apa yang Benar-Benar Anda Rasakan — Terverifikasi di Laptop Anda: kerja paralel 3.65x lebih cepat, penglihatan layar natif 13.45 ms, 0% markup di 65+ penyedia, dan 576/576 pengujian terverifikasi](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Apa yang Anda Rasakan Sehari-hari | Pengukuran Terverifikasi (`v1.1.26`) | Cara Memverifikasinya Sendiri |
| :--- | :--- | :--- |
| **Alur kerja multi-langkah yang responsif** | **`52 ms` vs `190 ms` (`3.65×` lebih cepat)** dengan rantai audit 100% valid | `heav3ns-micro work-bench --items 6` |
| **Penglihatan layar nyaris seketika** | **Observasi AX stabil `13.45 ms`** (pemeriksaan jendela terdepan `0.06 ms` vs skrip `~8.5 s`) | Terpasang langsung di jembatan CUA natif macOS |
| **Overhead keamanan tak terasa** | **`5.49M` pemeriksaan anggaran/dtk** · **`66,805` pekerjaan antrean/dtk** · **`14,095` frame log tangguh/dtk** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Keandalan kokoh bak batu karang** | **`576` pengujian Rust lulus (`0` gagal)** · **`5/5` pemeriksaan penerbangan luring** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Nol pembusukan arsitektur** | **`97.01%` Stabilitas Berdaulat · `100.0%` Tanpa Noda** di seluruh `797` berkas (`0` siklus) | Diverifikasi terus-menerus oleh linter arsitektur kami |

---

## 🚀 Coba dalam 30 Detik (Tanpa Perlu Kunci API)

### 1. Pasang dalam 10 Detik

| Cara Pemasangan yang Anda Inginkan | Perintah | Paling Cocok Untuk |
| :--- | :--- | :--- |
| **Pemasang Satu Baris** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Penyiapan tercepat (`--app` juga memasang aplikasi Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Pembaruan macOS terkelola & pencopotan bersih |
| **Bangun Aplikasi Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Build desktop natif Swift/AppKit bertanda tangan |
| **Cargo (Dari Sumber)** | `cargo install --path .` | Developer Rust, Linux & kontributor |

### 2. 3 Perintah Pertama Anda

| Langkah | Tujuan | Perintah | Apa yang Terjadi |
| :---: | :--- | :--- | :--- |
| **1** | **Uji coba tanpa kunci** | `heav3ns-micro demo` | Memandu Anda mencoba draf pensil aman, `/diff`, dan `/undo` instan — tanpa akun atau kunci API |
| **2** | **Hubungkan AI pilihan Anda** | `heav3ns-micro init` | Pilih dari **65+ penyedia**, Ollama lokal (`$0`), atau masuk dengan paket ChatGPT Anda |
| **3** | **Buka kokpit Anda** | `heav3ns-micro` *(atau `cd native && swift run`)* | Meluncurkan kokpit terminal interaktif atau aplikasi natif macOS AppKit |

### 3. Berkembang Sesuai Ritme Anda Sendiri (Tangga Adopsi 4-Tahap)

```mermaid
flowchart LR
  S1["1. Coba Luring (demo · --flight)"] --> S2["2. Lihat Saja (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Pratinjau & Batalkan (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Swarm & Kendali Layar (/legion · /spatial · mcp)"]
```

| Ketika Anda Ingin… | Tekan atau Ketik | Bayangkan Seperti… |
| :--- | :--- | :--- |
| **Mengubah seberapa bebas AI bertindak** | `Shift+Tab` atau `/mode` | Memutar sakelar peredup keamanan 5-henti |
| **Melihat pemakaian token persis sebelum mengirim** | `/context` atau `heav3ns-micro preview-request` | Memeriksa pengukur bahan bakar sebelum lepas landas |
| **Meninjau draf suntingan sebelum menyimpan** | `/vfs`, `/diff`, `/commit` | Memeriksa sketsa pensil Anda sebelum menintainya |
| **Membatalkan satu giliran seketika** | `/undo` atau `/restore` | Menekan tombol putar balik mesin waktu |
| **Menukar model AI di tengah percakapan** | `/models` atau `heav3ns-micro providers` | Mengganti mesin di tengah penerbangan dengan 0% markup |
| **Menjalankan asisten paralel atau kendali desktop** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Mengirim kru spesialis atau tangan bersarung pengaman |
| **Memeriksa kesehatan sistem & mengosongkan disk** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Menjalankan pemeriksaan pra-penerbangan 1 detik |

---

## 🧰 Untuk Maintainer: Arsitektur Bersih dalam 5 Menit

Baik Anda ingin mengaudit cara kerja mesin maupun mengirim PR pertama Anda, basis kode (`552` modul Rust + `172` modul Swift) ditata layaknya **dapur yang dikelola rapi**, di mana setiap pos memiliki satu tugas jelas dan tidak pernah melintasi jalur pos lain:

```mermaid
flowchart TD
    UI["Ruang Makan · src/ui/ (50 Rust) & native/ (172 Swift) — CLI, Aplikasi Natif Mac, Stdio & MCP"]
    CORE["Kepala Koki · src/core/ (180 Rust) — Loop Giliran, Penjadwal Wavefront, Failover, Swarm & CUA"]
    DOMAIN["Buku Resep · src/domain/ (140 Rust) — Aturan Murni, Tipe & Port Antarmuka (0% I/O Disk/Jaringan)"]
    INFRA["Kompor & Gudang · src/infrastructure/ (106 Rust) — HTTP, OAuth, Brankas Undo, Antrean WAL & IPC macOS"]
    PLUMBING["Pisau & Persiapan · src/plumbing/ (74 Rust) — Parser Tanpa-Status, Matematika, Seatbelt & Aturan Keamanan"]

    UI -->|"perintah & maksud pengguna"| CORE
    CORE -->|"mengorkestrasi kontrak murni"| DOMAIN
    INFRA -->|"mengimplementasikan port domain"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Peta "Di Mana Kode Saya Harus Ditaruh?" dalam 10 Detik

```mermaid
flowchart LR
    New["Kode Baru atau Perbaikan"] --> Q1{"Matematika murni, parser,<br/>atau aturan keamanan?"}
    Q1 -- "Ya" --> P["src/plumbing/<br/>(tanpa status, 0 impor ke atas)"]
    Q1 -- "Tidak" --> Q2{"Tipe data murni atau<br/>kontrak antarmuka (0% I/O)?"}
    Q2 -- "Ya" --> D["src/domain/<br/>(<= 3 struct per berkas)"]
    Q2 -- "Tidak" --> Q3{"Disk, HTTP, OAuth,<br/>WAL, atau IPC macOS?"}
    Q3 -- "Ya" --> I["src/infrastructure/<br/>(mengimplementasikan port domain)"]
    Q3 -- "Tidak" --> Q4{"Alur kerja, cache,<br/>failover, atau logika swarm?"}
    Q4 -- "Ya" --> C["src/core/<br/>(berbicara lewat port domain)"]
    Q4 -- "Tidak" --> U["src/ui/ atau native/<br/>(CLI · MCP · Aplikasi Mac)"]
```

### 5 Latihan Praktik Tanpa Kunci (Verifikasi Setiap Jaminan Secara Lokal)

| # | Yang Akan Anda Buktikan | Perintah yang Dijalankan | Yang Akan Anda Lihat |
| :---: | :--- | :--- | :--- |
| **1** | **Keandalan ujung-ke-ujung luring** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: suntingan multi-langkah, pemulihan diri argumen salah, coba ulang & pembatalan |
| **2** | **Draf pensil aman & undo instan** | `heav3ns-micro demo` | Panduan interaktif penggunaan alat, `/diff`, dan pemutaran balik tanpa kunci API |
| **3** | **Kecepatan paralel 3.65× + keamanan audit** | `heav3ns-micro work-bench --items 6` | Wavefront `52 ms` vs antrean tunggu `190 ms` + pemulihan gangguan (`auditChainHealthy: true`) |
| **4** | **Kecepatan keamanan & antrean sub-mikrodetik** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` enqueue/dtk, `5.49M` op anggaran/dtk, `14,095` frame WAL CRC32 tangguh/dtk |
| **5** | **Rangkaian lengkap pengujian unit & adversarial Rust** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** mencakup setiap cincin keamanan, failover, dan pemulihan crash |

### "Tunggu — Mengapa Sistem Menghentikan Saya?" (Dekoder Pagar Pengaman yang Ramah)

| Apa yang Terjadi | Mengapa Dihentikan (Untuk Melindungi Anda) | Perbaikan 1-Langkah |
| :--- | :--- | :--- |
| **Suntingan diblokir di mode `Plan`** | `Plan` adalah mode eksplorasi ketat "Lihat, Jangan Sentuh" | Tekan `Shift+Tab` untuk beralih ke `Accept Edits` atau `Auto-Review` |
| **`.env` / `~/.ssh` / `~/.aws` diblokir** | Penjaga rahasia mencegah kredensial pribadi keluar dari mesin Anda | Periksa sendiri berkas rahasia secara lokal atau berikan data tiruan |
| **Suntingan "Stale read" ditolak** | Berkas di disk berubah sejak terakhir kali dibaca AI (anti saling timpa!) | Biarkan AI membaca ulang berkas terbaru, atau jalankan `/undo` jika tak terduga |
| **Jalur di luar proyek ditolak** | Pengurungan mencegah pelarian `../` atau symlink ke luar ruang kerja Anda | Pastikan berkas target tetap berada di dalam folder ruang kerja aktif Anda |
| **Klik layar melaporkan tidak ada perubahan** | Verifikasi ganda mendeteksi UI tidak merespons (mis. tertutup popup) | Tutup dialog yang menghalangi atau biarkan agen pulih secara bersih |

---

## 🧩 Cara Nyata Orang-Orang Mengadopsi `HEAV3NS-MICRO`

| Siapa yang Mengadopsi | Skenario Sehari-hari | Cara Terbaik Menjalankannya |
| :--- | :--- | :--- |
| **Pembuat Solo & Indie** | Membangun fitur & refaktor cepat tanpa membayar `$20+/mo` untuk pembungkus Electron | `MEOWACC-VS` Classic (`$0` di VS Code) atau CLI `heav3ns-micro` |
| **Startup & Studio Produk** | Membekali 5–15 engineer dengan kokpit natif cepat dan swarm paralel dalam satu tagihan flat | `MEOWACC` Native Mac (`$39/mo` Small Studio untuk 15 kursi) |
| **QA & Otomatisasi Desktop** | Mengotomatiskan alur browser & macOS secara andal tanpa skrip `8.5 s` yang rapuh | CUA Native Mac (penglihatan `13.45 ms`) atau `heav3ns-micro mcp` (`29` alat) |
| **Tim Berfokus Keamanan & Terisolasi** | Menjalankan model lokal (Ollama/vLLM) pada kode sensitif tanpa panggilan jaringan eksternal | `heav3ns-micro --local-only --provider ollama` |
| **Maintainer Open-Source** | Menjaga repositori besar tetap bersih, terprediksi, dan ramah bagi kontributor baru | `cargo test --lib`, `heav3ns-micro --flight` & `heav3ns-micro doctor` |
| **Integrator Alat & Editor** | Menanamkan mesin agen deterministik ber-sandbox ke dalam IDE atau pipeline CI yang ada | `heav3ns-micro mcp` (JSON-RPC 2.0) atau `heav3ns-micro stdio` |

---

## Lisensi

Dilisensikan di bawah **Apache License, Version 2.0**. Lihat [`LICENSE`](../../LICENSE) untuk ketentuan lengkap.
