# 🚘 ALPR Rust — Indonesia

Sistem Automatic License Plate Recognition (ALPR) untuk **plat nomor Indonesia**, dengan
backend Rust berperforma tinggi (ONNX Runtime + GStreamer) dan dashboard React.
Mendukung **banyak kamera RTSP sekaligus** (4–6), zoom digital per kamera (ROI), dan
halaman kios untuk layar di lokasi.

Repo ini adalah fork dari [ar00n/alpr-rust](https://github.com/ar00n/alpr-rust) yang
ditambah dukungan plat Indonesia, multi-kamera, hardening keamanan, dan alur verifikasi
manusia → dataset latih.

![Rust](https://img.shields.io/badge/rust-%23000000.svg?style=for-the-badge&logo=rust&logoColor=white)
![React](https://img.shields.io/badge/react-%2320232a.svg?style=for-the-badge&logo=react&logoColor=%2361DAFB)
![Docker](https://img.shields.io/badge/docker-%230db7ed.svg?style=for-the-badge&logo=docker&logoColor=white)
![ONNX](https://img.shields.io/badge/ONNX-%23005CED.svg?style=for-the-badge&logo=onnx&logoColor=white)

---

## ✨ Yang membedakan fork ini

### Kecocokan plat Indonesia
- Normalisasi pola RI `1–2 huruf + 1–4 angka + 1–3 huruf` (3–9 karakter), dengan koreksi
  karakter yang sering tertukar: `0↔O`, `1↔I`, `8↔B`, `2↔Z`, `6↔G`, `5↔S`.
- Tiga skema warna plat ditangani otomatis: **hitam di atas kuning** (niaga),
  **hitam di atas putih** (dinas/listrik), **putih di atas hitam** (pribadi) —
  yang terakhir di-invert sebelum masuk model OCR.
- Allow list dan hasil OCR memakai **bentuk kanonik yang sama**, jadi `B 1234 XYZ`,
  `b-1234-xyz`, dan `B1234XYZ` dianggap plat yang sama.
- Template plat UK/EU bawaan proyek asal dihapus karena merusak plat RI
  (`D 12 AB` → `D-I--48`).

### Multi-kamera (4–6 RTSP)
- Tabel `cameras`: satu baris per kamera (nama, URL, FPS, enabled, ROI).
- Satu task ingest GStreamer per kamera, **satu worker inferensi** dengan antrean gabungan.
- Semua pembacaan menyimpan `camera_id`; History, Live View, dan `/display` menampilkan
  asal kamera.
- **Voting multi-frame**: plat harus terbaca identik beberapa kali (`PLATE_MIN_VOTES`,
  default 2 dalam 5 detik) sebelum dicatat — mengurangi gerbang terbuka karena salah baca.
- **ROI / zoom digital** per kamera: hanya area yang dipilih yang dianalisis (plat dapat
  1.7–2.5× piksel lebih banyak di input 640, gangguan di luar area dibuang).
  Dipilih dengan drag langsung di frame kamera (Settings → Kamera → Edit).
- **Area dikecualikan (exclude zones)**: beberapa **kotak** atau **poligon bebas**
  per kamera yang **dihitamkan sebelum deteksi** — jendela, rangka atap, spanduk, atau
  bagian yang memicu deteksi palsu. Di Settings → Kamera → Edit: pilih mode
  **Kotak (drag)** atau **Poligon bebas (klik titik sudut, min 3, klik titik pertama
  atau “Selesai” untuk menutup)**; bentuk digambar merah di frame.
  Format manual: kotak `kiri,atas,kanan,bawah` persen dipisah `;`
  (mis. `10,5,35,30;40,4,60,18`); poligon `x,y;x,y;x,y` dipisah `|`.
  Bentuk boleh berada di dalam atau di luar ROI. Di Live View dan `/display` semua
  bentuk digambar sebagai **satu siluet merah gabungan** bertanda “abaikan” (bentuk yang
  berpotongan tidak menampilkan garis dalam); di editor tetap per bentuk agar bisa
  dihapus satu per satu. Perubahan berlaku setelah stream kamera restart (±1–2 detik).
  Kotak ROI & area dikecualikan bisa **disembunyikan tanpa mematikan fungsinya**:
  Live View → tombol **Sembunyikan/Tampilkan area** (tersimpan per browser);
  layar kios → Settings → Layar Kios → “Tampilkan kotak area di layar kios”
  (atau `?roi=0/1` di URL).

### Layar kios `/display`
- Halaman layar penuh: stream semua kamera + 3 plat terakhir per kamera
  (ALLOWED/DENIED), jam berjalan, refresh 3 detik.
- Diakses tanpa akun memakai **display key** read-only (`/display?key=…`):
  hanya boleh `GET` pada kamera, history, snapshot, stream, health.
  Key bisa di-rotate/dicabut kapan saja dari Settings.

### Human-in-the-loop → dataset latih
- Setiap pembacaan menyimpan **crop plat kualitas tinggi** dan **teks OCR mentah**
  beserta **probabilitas per karakter** (karakter ragu ditandai merah di UI).
- Tombol **Benar / Koreksi** per pembacaan di History (plat koreksi otomatis
  dinormalisasi ke bentuk kanonik).
- **Export dataset CSV** (`file,label,plate_ocr,plate_raw`) dari baris yang sudah
  diverifikasi → siap dipakai retrain model OCR.

### Webhook vs Gerbang

Aksi HTTP (`Actions`) punya **jenis**:

| Jenis | Kapan dipanggil | Retry | Timeout |
|---|---|---|---|
| `webhook` | setiap plat **CONFIRMED** (tidak tergantung allow list), bila saklar webhook ON | ya (5xx/429) | `WEBHOOK_TIMEOUT_SECS` (10 s) |
| `gate` | hanya plat di **allow list** + saklar gerbang ON | **tidak** (perintah buka tidak boleh ganda) | `GATE_TIMEOUT_SECS` (3 s) |

Keduanya saklar terpisah di Settings → Processing Engine. Aksi lama (tanpa `kind`) dianggap `gate`.

**Per kamera:** setiap action punya pilihan **"Berlaku untuk kamera"** (semua kamera, atau satu
kamera tertentu). Action dengan kamera terpilih hanya dipanggil untuk event dari kamera itu —
jadi tiap titik bisa punya endpoint webhook yang berbeda. Kalau kamera dihapus, action kembali
berlaku untuk semua kamera (`ON DELETE SET NULL`).

Variabel yang bisa dipakai di **Body Template**: `${LICENCE_PLATE}`, `${CAMERA_ID}`,
`${CAMERA_NAME}`, `${TIMESTAMP}` (RFC3339 UTC), `${TIMESTAMP_LOCAL}` (mudah dibaca, mis. `15 Des 2026 11.32 WIB`), `${CONFIDENCE}` (0–1, 2 desimal).
Zona `${TIMESTAMP_LOCAL}` default WIB (UTC+7); ubah lewat env `NOTIFY_TZ_OFFSET_HOURS` (mis. 8) dan `NOTIFY_TZ_LABEL` (mis. `WITA`).
Semua disisipkan dengan aman untuk JSON (tanda kutip di nama kamera di-escape).
Tombol **Test** memakai `${CAMERA_NAME}=TEST`, `${CAMERA_ID}=0`.

Action yang sudah tersimpan bisa diubah lewat tombol **Edit** (PUT `/api/custom-actions/{id}`);
kredensial (token/password/API key) tidak pernah ditampilkan — biarkan kosong untuk
mempertahankan yang lama.

### Mode gelap

Tombol **Gelap / Terang** di header dashboard (di sebelah Logout) mengganti tema terang/gelap.
Pilihan disimpan di browser (localStorage), jadi tiap operator bisa berbeda; default tetap terang.
Layar kios `/display` mengikuti pilihan browser yang sama.

### Branding (judul, subjudul, logo)

Admin dapat mengubah **Settings → Tampilan / Branding**: judul (maks 60), subjudul (maks 90),
dan logo (PNG/JPEG/WebP, maks 512 KB, disimpan di `data/branding/`). Berlaku untuk header
dashboard, judul tab browser, dan layar kios. Tanpa logo → ikon bawaan.

Endpoint: `GET /api/branding` & `GET /api/branding/logo` (publik), `PUT /api/settings/branding`,
`POST /api/settings/branding/logo` (body = bytes gambar, header Content-Type),
`DELETE /api/settings/branding/logo` (admin). SVG sengaja ditolak (alasan keamanan).

### Observability
- **Tab Diagnostics** (admin): status per kamera (`healthy/degraded/offline/disabled/starting`),
  FPS konfigurasi/nyata/inferensi, drop %, latency rata-rata & P95, queue latency,
  frame/plat terakhir, jumlah reconnect, error terakhir (kredensial diredaksi),
  funnel deteksi 14 tahap, CPU/RAM/disk, ukuran DB & snapshot, uptime.
- `GET /api/health` (publik) dan `GET /api/stats` (admin) memberi data yang sama dalam JSON.
- **Watchdog RTSP**: kamera yang frame-nya basi direstart otomatis dengan exponential
  backoff, tanpa mengganggu kamera lain.

### Keamanan & operasional
- Rate limit login (5 percobaan / 5 menit per username).
- **Paksa ganti password default**: selama akun masih memakai `admin`/`admin`,
  hanya request `GET` yang diizinkan (dashboard terbaca, tidak bisa mengubah data).
- Kredensial RTSP **tidak disimpan plaintext**: URL disimpan tanpa user/password,
  kredensial dienkripsi AES-GCM.
- CORS tidak lagi wildcard (`CORS_ALLOWED_ORIGINS` opsional), kredensial diredaksi di log.
- `/api/health` (untuk Docker HEALTHCHECK), `/api/stats` (metrik frame/inferensi),
  watchdog umur frame (badge “0 frame Xs”), backup SQLite harian, retensi
  snapshot/history dijalankan periodik.

---

## 🧠 Model

| File | Keterangan |
|---|---|
| `backend/models/number-plate-yolo26n.onnx` | Detektor bounding box plat (YOLO, output `[1,N,6]`) |
| `backend/models/PP-OCRv6_small_rec_onnx.onnx` | PaddleOCR v6 small (recognition) |
| `backend/models/ppocrv6_dict.txt` | Kamus karakter OCR |

Semua model bisa diganti **tanpa build ulang** lewat env:

```env
PLATE_DETECTOR_MODEL=models/number-plate-yolo26n.onnx
PLATE_OCR_MODEL=models/PP-OCRv6_small_rec_onnx.onnx
PLATE_OCR_DICT=models/ppocrv6_dict.txt
```

### Pilihan engine LPR

| Engine | Cara | Kelebihan |
|---|---|---|
| `rust` (default) | YOLO + PaddleOCR di dalam backend | tanpa container tambahan, hemat RAM |
| `fastalpr` | sidecar Python/ONNX ([FastALPR](https://github.com/ankandrew/fast-alpr), MIT) di `alpr-ocr/` | deteksi + OCR plat lebih akurat pada plat yang terlihat; backend kirim JPEG per frame |

Aktifkan sidecar:

```bash
# .env
LPR_ENGINE=fastalpr

> Mesin LPR bisa dipilih tanpa restart: **Settings → Deteksi → Mesin pembaca plat**
> (default global) dan **Settings → Kamera → Edit → Mesin LPR kamera ini** (per kamera,
> kosong = ikut global). `LPR_ENGINE` di env hanya default awal.
FASTALPR_URL=http://alpr-ocr:8000
```

```bash
docker compose up -d --build          # build lokal (dev)
# atau, memakai image dari GHCR:
docker compose -f docker-compose.prod.yml up -d
```

Workflow GitHub Actions membangun **tiga** image saat push ke `main`:
`ghcr.io/<owner>/alpr-rust-indonesia/{backend,frontend,alpr-ocr}`. Watchtower pada
compose prod akan memperbarui ketiganya (bukan image upstream).

Jika Actions tidak tersedia (mis. masalah billing GitHub) atau ingin publish lebih cepat
dari mesin lokal:

```bash
GHCR_TOKEN=<PAT scope write:packages> ./tools/publish_images.sh
./tools/publish_images.sh --build-only    # hanya build, tanpa push
```

Script tersebut membangun dan mendorong tiga image dengan tag yang sama seperti workflow.

Normalisasi format plat Indonesia tetap di backend Rust, jadi teks mentah dari
sidecar tetap melewati `normalize_plate` sebelum disimpan.

---

## 🚀 Menjalankan (Docker, build lokal)

```bash
git clone https://github.com/baguskp/alpr-rust-indonesia.git
cd alpr-rust-indonesia

# build image lokal (backend + frontend)
docker compose build
docker compose up -d
```

| Akses | URL |
|---|---|
| Dashboard | `http://localhost:8080` |
| Layar kios | `http://localhost:8080/display?key=<display-key>` |
| Swagger | `http://localhost:3000/swagger-ui` — perlu mengekspos port `3000` di compose (`ports: - "3000:3000"`); nginx hanya mem-proxy `/api/*` |
| Health | `http://localhost:8080/api/health` |

Instalasi pertama: password admin awal dibuat acak dan dicetak sekali di log backend
(`docker compose logs backend | grep "password acak"`), atau set `INITIAL_ADMIN_PASSWORD`
sebelum start pertama. Login `admin` + password itu → **wajib ganti password** sebelum bisa
mengubah setting → tambahkan kamera (Settings → Kamera) → buat display key bila perlu.

### Environment penting

| Variabel | Default | Fungsi |
|---|---|---|
| `DATABASE_URL` | `sqlite:///app/data/anpr.db?mode=rwc` | Lokasi SQLite |
| `SNAPSHOT_DIR` | `/app/snapshots` | Snapshot full-frame + crop plat |
| `BACKUP_DIR` | `/app/data/backups` | Backup harian (7 terakhir) |
| `ENABLE_CUDA` / `ENABLE_OPENVINO` | `false` | Akselerasi inferensi |
| `PLATE_MIN_VOTES` | `2` | Jumlah bacaan identik sebelum dicatat |
| `PLATE_VOTE_WINDOW_SECS` | `5` | Jendela waktu voting |
| `CORS_ALLOWED_ORIGINS` | (kosong) | Daftar origin dipisah koma; kosong = hanya same-origin |
| `PLATE_DETECTOR_MODEL` / `PLATE_OCR_MODEL` / `PLATE_OCR_DICT` | lihat tabel model | Ganti model tanpa build |
| `ENCRYPTION_KEY` | (file di `data/keys/`) | Kunci AES-256 (Base64) untuk kredensial RTSP & secret action |
| `RTSP_STALE_WARNING_SECS` | `15` | Umur frame yang dianggap lambat (status `degraded`) |
| `RTSP_STALE_RESTART_SECS` | `30` | Umur frame yang memicu restart pipeline oleh watchdog |
| `RTSP_RECONNECT_INITIAL_SECS` / `RTSP_RECONNECT_MAX_SECS` | `1` / `30` | Backoff reconnect GStreamer |
| `PLATE_MIN_VOTES` / `PLATE_VOTE_WINDOW_SECS` | `2` / `5` | Voting sebelum event CONFIRMED |
| `STORE_UNCONFIRMED` | `0` | `1` = simpan kandidat single-vote sebagai UNCONFIRMED (monitoring) |
| `UNCONFIRMED_MIN_CONFIDENCE` | `0.85` | Ambang confidence kandidat UNCONFIRMED |
| `UNCONFIRMED_RETENTION_HOURS` | `24` | Retensi khusus UNCONFIRMED |
| `SNAPSHOT_QUALITY` | `70` | Kualitas WebP snapshot full-frame (evidence) |
| `UPSCALE_ENABLED` | `true` (Compose) | Buat crop turunan enhanced setelah event CONFIRMED |
| `UPSCALE_URL` / `UPSCALE_TIMEOUT_SECS` | `http://alpr-ocr:8000/upscale` / `30` | Sidecar Real-ESRGAN dan batas waktu proses |
| `UPSCALE_MIN_CONFIDENCE` | `0.85` | Confidence minimum untuk membuat crop enhanced |
| `PLATE_DETECTOR_CONF` | `0.45` | Ambang skor detektor; turunkan (mis. 0.2) untuk plat kecil — pakai ROI ketat agar FP tidak naik |
| `PLATE_TILE_GRID` | `1` | `2`+ = deteksi per-tile N×N di dalam ROI (plat kecil dapat lebih banyak piksel). Biaya: N² inferensi per frame. **Belum terbukti lebih baik dari ROI ketat pada uji sintetis** — aktifkan hanya setelah diukur dengan frame nyata |
| `PLATE_TILE_OVERLAP` | `0.15` | Overlap antar tile (fraksi 0–0.4) |

Sebagian besar parameter ini juga bisa diubah dari **Settings → Pengaturan Deteksi** (slider/toggle
dalam bahasa sederhana, tersimpan di DB, berlaku langsung tanpa restart): kepekaan deteksi, jumlah
bacaan yang harus sama, jendela waktu, jeda catat ulang, simpan bacaan ragu, dan validasi format RI.
Env di bawah tetap didukung sebagai nilai default/awal:

| Grup | Env |
|---|---|
| Format plat (`lpr/plate.rs`) | `PLATE_MIN_LEN=3`, `PLATE_MAX_LEN=9`, `PLATE_PREFIX_MAX=2`, `PLATE_DIGITS_MAX=4`, `PLATE_SUFFIX_MAX=3`, `PLATE_MAX_REPAIRS=-1` (auto), `PLATE_REQUIRE_DIGITS=true` |
| Kontras & polaritas OCR | `PLATE_INVERT_MEDIAN=128`, `PLATE_STRETCH_LO_PCT=2`, `PLATE_STRETCH_HI_PCT=98` |
| Crop & sharpen OCR | `PLATE_CROP_PADDING=3`, `PLATE_CROP_UPSCALE=3`, `PLATE_SHARPEN_SIGMA=2.0`, `PLATE_SHARPEN_THRESHOLD=20` |
| Detektor | `PLATE_DETECTOR_INPUT=640`, `PLATE_DETECTOR_PAD=114`, `PLATE_NMS_IOU=0.45` |
| Jendela waktu | `PLATE_DEBOUNCE_SECS=30`, `UNCONFIRMED_COOLDOWN_SECS=60`, `TRIM_INTERVAL_SECS=300`, `BACKUP_INTERVAL_SECS=86400`, `BACKUP_KEEP=7`, `WATCHDOG_TICK_SECS=5` |
| Auth | `LOGIN_MAX_ATTEMPTS=5`, `LOGIN_WINDOW_SECS=300`, `JWT_TTL_DAYS=7`, `INITIAL_ADMIN_PASSWORD` (opsional, hanya saat DB kosong) |
| CORS | `CORS_ALLOWED_ORIGINS` (opsional, pisah koma; default tolak lintas-origin) |
| Evidence | `SNAPSHOT_CROP_PADDING=6`, `SNAPSHOT_CROP_UPSCALE=3`, `SNAPSHOT_CROP_QUALITY=85`, `ESRGAN_OUTPUT_QUALITY=95` |

⚠️ `PLATE_REQUIRE_DIGITS=false` atau `PLATE_MAX_REPAIRS > 1` membuat teks OSD/acak lebih mudah lolos
sebagai plat — hanya untuk eksperimen.
| `WEBHOOK_TIMEOUT_SECS` / `WEBHOOK_RETRY_MAX` | `10` / `2` | Timeout & retry HTTP action |
| `WEBHOOK_ALLOW_PRIVATE` | `false` | `true` = izinkan webhook ke alamat lokal/privat (Docker 172.x, 192.168.x, localhost). Perlu untuk gateway WhatsApp di Docker/LAN |
| `INITIAL_ADMIN_PASSWORD` | (acak) | Password admin awal saat DB kosong; kosong = dibuat acak & dicetak sekali di log |
| `CORS_ALLOWED_ORIGINS` | (kosong) | Daftar origin lintas-domain yang diizinkan, pisah koma; kosong = tolak lintas-origin |

> ⚠️ Simpan `data/keys/encryption_key.txt` bersama backup DB. Tanpa kunci itu,
> kredensial kamera tidak bisa didekripsi dan harus diisi ulang.

---

## ⚙️ Cara kerja singkat

```
RTSP per kamera → GStreamer (videorate = fps kamera)
    ├─ JPEG  → /api/stream?camera_id=N  (live view + /display)
    └─ frame → antrean bersama → YOLO 640 → crop ROI → enhance (grayscale,
               invert bila plat gelap, percentile stretch) → PP-OCR
               → normalisasi plat RI → voting → simpan (DB + snapshot + crop)
               → crop CONFIRMED → Real-ESRGAN x4 (asinkron, visual saja)
    → cek allow list → (opsional) HTTP action / gerbang
```

---

## 🔌 Endpoint utama

| Method | Path | Keterangan |
|---|---|---|
| `POST` | `/api/auth/login` | Login (rate limited) |
| `GET` | `/api/cameras` | Daftar kamera + status + umur frame |
| `POST/PUT/DELETE` | `/api/cameras[/{id}]` | CRUD kamera (admin), uji koneksi RTSP |
| `GET` | `/api/cameras/{id}/frame` | Satu frame untuk pemilih ROI |
| `GET` | `/api/stream?camera_id=N` | Stream MJPEG |
| `GET` | `/api/history` | Riwayat (filter: `camera_id`, `from`, `to`, `plate`) |
| `PATCH` | `/api/history/{id}/verify` | Verifikasi benar/koreksi |
| `GET` | `/api/history/dataset` | Export CSV dataset terverifikasi |
| `GET/POST/DELETE` | `/api/settings/display-key` | Kelola display key (admin) |
| `GET/PUT` | `/api/settings/gate` | Saklar darurat trigger gerbang/webhook |
| `GET` | `/api/health`, `/api/stats` | Status & metrik |

---

## 💾 Backup & Restore

Backup otomatis berjalan saat start lalu setiap 24 jam ke `BACKUP_DIR` (`/app/data/backups`):

- dibuat dengan `VACUUM INTO` (konsisten walau DB aktif), fallback ke `wal_checkpoint + copy`;
- disertai `PRAGMA integrity_check` yang hasilnya dilog;
- folder `keys/` (Ed25519 + `encryption_key.txt`, permission `600`) ikut disalin —
  **tanpa file ini kredensial RTSP tidak bisa didekripsi**;
- disimpan 7 file terakhir, yang lebih lama dihapus otomatis.

Restore (hentikan backend dulu agar tidak ada penulis aktif):

```bash
docker compose stop backend
docker run --rm -v tilapia_backend_data:/data   -v /path/backup:/backup alpine:3   sh -c "cp /backup/anpr-YYYYMMDD-HHMMSS.db /data/anpr.db && cp -r /backup/keys /data/"
docker compose start backend
```

Retensi: `trim_history` hanya menghapus `CONFIRMED`/`UNCONFIRMED`; baris `VERIFIED`/
`CORRECTED` (dataset bukti) **tidak pernah** dihapus otomatis, dan snapshot/crop miliknya
dilindungi dari pembersihan berbasis batas ukuran.

## 🔐 Konfigurasi keamanan

| Area | Perilaku |
|---|---|
| Akun awal | DB kosong → password acak (dicetak di log sekali) atau `INITIAL_ADMIN_PASSWORD`; `admin`/`admin` lama tetap dipaksa ganti (semua non-GET diblokir). **Ganti segera.** |
| Login | bcrypt (cost default), JWT EdDSA berlaku 1 minggu, rate limit 5 percobaan / 5 menit per username |
| Display key | read-only, hanya `GET /api/cameras`, `/api/history`, `/api/snapshot`, `/api/stream`, `/api/health`, `/api/display-config`; bisa di-rotate/cabut dari Settings |
| Kredensial RTSP | dienkripsi AES-256-GCM di DB, diredaksi di log & respons API; `encryption_key.txt` wajib ikut backup |
| Webhook | hanya `http/https`, host di-resolve dan IP privat/loopback ditolak (SSRF), timeout 10 s, retry 2× untuk 5xx/429 |
| Gate | saklar **"Buka gerbang otomatis"** (`gate_enabled`), hanya untuk aksi berjenis “gerbang”. Default matikan bila belum dipakai |
| Webhook | saklar **"Kirim webhook / notifikasi"** (`webhook_enabled`), terpisah dari gerbang; dipanggil untuk setiap plat terkonfirmasi |
| CORS | default menolak lintas-origin; set `CORS_ALLOWED_ORIGINS` bila perlu |

**Jangan** mengekspos ke internet: port backend `3000` (API admin + Swagger), file `data/anpr.db`,
dan folder `data/keys/`. Yang perlu dibuka hanya frontend (nginx) — atau gunakan Cloudflare Tunnel
seperti pada `docker-compose.prod.yml`.

## 🧰 Troubleshooting

| Gejala | Periksa |
|---|---|
| Kamera badge `offline` / `0 frame` | Diagnostics → kolom *Error terakhir*; cek sumber RTSP hidup (`tools/probe_plate.py` tidak relevan di sini) |
| Stream membeku tapi task hidup | log `frame basi … restart pipeline`; turunkan `RTSP_STALE_RESTART_SECS` bila ingin lebih agresif |
| Tidak ada plat tercatat padahal truk lewat | Diagnostics → funnel: `plate_candidates` 0 = detektor tidak melihat plat (ukuran/posisi kamera, ROI); `normalization_rejected` tinggi = teks OCR tidak berbentuk plat RI |
| `frames_dropped` naik | engine lebih lambat dari FPS kamera; turunkan FPS kamera atau pakai ROI lebih kecil |
| Backend hidup tapi tidak siap | `GET /api/ready` → 503 berarti DB atau tidak ada kamera berjalan |
| Sidecar FastALPR mati | backend tetap jalan, error tercatat; `docker start alpr-ocr` |
| Disk penuh | `[SNAPSHOT] gagal menulis` di log; turunkan `SNAPSHOT_QUALITY` atau batas snapshot |

Panduan uji lapangan lengkap: [`docs/FIELD_TEST.md`](./docs/FIELD_TEST.md).

## 📏 Batasan yang perlu diketahui

Sistem ini **tidak bisa membaca plat yang tidak terekam dengan ukuran layak**.
Dari pengukuran pada kamera uji:

| Kebutuhan | Nilai |
|---|---|
| Lebar plat di frame asli | **≥ 120 px** (ideal 180–250 px) |
| Tinggi karakter | ≥ 25 px |
| Plat | harus **utuh di dalam frame** dan di dalam ROI |
| FPS | 1–2 per kamera cukup untuk 4–6 kamera di CPU |

Kamera yang dipasang jauh/menghadap ke bawah (plat < 40 px atau terpotong) akan
menghasilkan **0 deteksi** — itu masalah optik, bukan software. Naikkan zoom optik,
dekatkan/geser kamera, atau pakai sub-stream khusus ANPR.

Detektor bawaan juga belum dilatih khusus plat Indonesia: pada uji lapangan model ini
masih bisa salah menganggap kerucut lalu lintas sebagai plat. Untuk produksi,
fine-tune dengan gambar dari kamera sendiri (lihat `tools/`).

---

## 🛠 Tools verifikasi & dataset

| Tool | Fungsi |
|---|---|
| `tools/grab_frames.py` | Rekam frame ber-motion-detection dari stream (bahan uji/dataset) |
| `tools/probe_plate.py` | Ukur: adakah plat terdeteksi + hasil OCR pada frame asli |
| `tools/check_model.py` | Validasi file ONNX cocok dengan decoder backend (`[1,N,6]`) |
| `tools/prepare_dataset.py` | Susun struktur dataset YOLO (label kosong = hard negative) |
| `tools/train_plate.py` | Fine-tune YOLO + export ONNX (`nms=True`) |
| `tools/synth_ocr_dataset.py` | Generator dataset OCR sintetis plat RI (font di `tools/fonts/`) — lihat `docs/TRAIN_OCR.md` |
| `tools/ocr_train/` | Notebook Colab T4 (`colab_train_ocr.ipynb`), `build_colab_dataset.py` (gabung sintetis + crop asli), `export_onnx.py` (export ONNX terverifikasi) |
| `tools/benchmark_runtime.sh` | Sampling berulang health/latency/drop untuk menentukan bottleneck sebelum upgrade hardware |

Contoh menjalankan probe:

```bash
docker run --rm -v "$PWD:/app" -v "$PWD/backend/models:/models:ro" \
  -v "/path/ke/frames:/frames:ro" -v "$PWD/probe_out:/out" python:3.12-slim bash -c \
  "pip install -q onnxruntime pillow numpy && python /app/tools/probe_plate.py --frames /frames"
```

Benchmark runtime sebelum mengganti hardware:

```bash
DURATION_SECS=60 INTERVAL_SECS=5 ./tools/benchmark_runtime.sh
```

Benchmark ini mengukur kesehatan kamera, drop frame, antrean inferensi, dan p95
latency. Ia tidak mengukur akurasi OCR terhadap ground truth.

---

## 📖 Dokumentasi lain

- [Backend (`backend/README.md`)](./backend/README.md) — build native, GStreamer, migrasi, API
- [Frontend (`frontend/README.md`)](./frontend/README.md) — Vite, komponen, skrip

## 📄 Lisensi

**Kode proyek ini: GNU AGPL-3.0** (lihat [`LICENSE`](./LICENSE)). Ini sama dengan lisensi
proyek asal [ar00n/alpr-rust](https://github.com/ar00n/alpr-rust) yang menjadi dasar fork ini.

Konsekuensi praktis AGPL: jika Anda menjalankan layanan ini dan membukanya untuk pihak lain
lewat jaringan, Anda wajib menyediakan source code versi yang Anda jalankan (termasuk
modifikasi). Untuk pemakaian internal tertutup, kewajiban distribusi tidak berlaku — namun
tetap konsultasikan dengan pihak legal Anda sebelum distribusi komersial.

### Komponen & model pihak ketiga

| Komponen | Lisensi | Catatan |
|---|---|---|
| [alpr-rust](https://github.com/ar00n/alpr-rust) (dasar fork) | AGPL-3.0 | atribusi wajib |
| [FastALPR](https://github.com/ankandrew/fast-alpr) + modelnya | MIT | sidecar opsional (`alpr-ocr/`) |
| PaddleOCR `PP-OCRv6_small_rec` | Apache-2.0 (upstream PaddleOCR) | bobot model disertakan di repo |
| `number-plate-yolo26n.onnx` | **perlu verifikasi** | asal bobot tidak terdokumentasi di repo asal |
| Font `DejaVuSans.ttf` | Bitstream Vera / DejaVu (bebas) | dipakai untuk anotasi |

> ⚠️ Bobot model tidak memiliki metadata lisensi di repo ini. Sebelum distribusi komersial,
> verifikasi asal-usul `number-plate-yolo26n.onnx` dan bobot OCR.

### Atribusi
Dibangun di atas [ar00n/alpr-rust](https://github.com/ar00n/alpr-rust). Terima kasih kepada
penulis aslinya.
