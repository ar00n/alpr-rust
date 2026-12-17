# AGENTS.md — panduan kerja di repo ini (alpr-rust-indonesia)

Catatan praktis untuk agent berikutnya: cara build, deploy, dan menguji di mesin ini
(Windows + Docker Desktop dengan runtime **`Kiri`**). Ditulis dari sesi panjang yang
benar-benar menjalankan stack produksi lokal.

## Fakta cepat

| Hal | Nilai |
|---|---|
| Stack | Rust/Axum (`backend/`), React+Vite (`frontend/`), FastAPI sidecar FastALPR (`alpr-ocr/`), SQLite (`tilapia_backend_data`) |
| URL dashboard | http://localhost:8888 (`.env` → `FRONTEND_PORT=8888`; nginx mem-proxy `/api/` ke `backend:3000`) |
| Container | `tilapia-backend-1`, `tilapia-frontend-1`, `tilapia-alpr-ocr-1` |
| Volume | `tilapia_backend_data` → `/app/data` (DB `anpr.db`, `models/`, `branding/`, `backups/`), `tilapia_backend_snapshots` → `/app/snapshots` |
| Git remote | `origin` = ar00n/alpr-rust (jangan disentuh), `indonesia` = baguskp/alpr-rust-indonesia; push: `git push indonesia HEAD:main`. Tidak ada git user terkonfigurasi → set `GIT_AUTHOR_NAME=baguskp GIT_AUTHOR_EMAIL=baguskp@users.noreply.github.com` (juga `GIT_COMMITTER_*`) di setiap commit |
| File rahasia | `.env` (gitignored) berisi `FRONTEND_PORT`, `WEBHOOK_ALLOW_PRIVATE=true`, `OCR_TRAINER_TOKEN`, dll |

## Build & deploy (ini yang terbukti lancar di Kiri)

Dari root repo, **Git Bash**:

```bash
# 1) build image yang berubah
docker compose build backend        # atau frontend
# 2) RE-CREATE container (bukan cuma restart) supaya image baru dipakai
docker compose up -d backend frontend
# 3) WAJIB setelah backend di-recreate: restart frontend/nginx
docker compose restart frontend      # nginx me-resolve "backend" saat start; kalau tidak, /api/* -> 502
# 4) cek
curl -s -o /dev/null -w "%{http_code}\n" http://localhost:8888/api/health   # harus 200
```

- Build normal `docker compose build …` **tidak perlu flag khusus** di Kiri; buildx/Kiri
  berjalan seperti biasa. `Dockerfile` backend multi-stage (cargo-chef) + `mirror.gcr.io`
  untuk pull base image; frontend Vite.
- **Jangan pakai `docker compose restart backend` setelah build** — itu tidak mengganti
  image. Harus `up -d backend` (recreate).
- **GPU tidak ada di dalam Docker** di mesin ini: `docker run --gpus all` / compose `gpus:`
  gagal (`Kiri does not support GPUs or other device requests`). Training OCR memakai host
  Windows (venv `D:\alpr_ocr_venv`, RTX 4060) lewat `tools/ocr_train/trainer_server.py`
  (port 8890, token `OCR_TRAINER_TOKEN`, diakses backend via `host.docker.internal:8890`).
- Kadang perintah `docker` gagal dengan `Device or resource busy` (shim Kiri sedang
  restart) → tunggu beberapa detik lalu ulangi; jangan rebuild apa pun.

### Khusus Git Bash di Windows

- Prefix `MSYS_NO_PATHCONV=1` untuk `docker run/exec/cp` yang memakai path absolut
  container (`/app/...`, `/data/...`), kalau tidak path diubah jadi `C:/Program Files/Git/...`.
- Path mount Windows ditulis `C:/Users/...` atau `"$(cygpath -w /tmp/dir)"`.

## Database & pengujian API

SQLite ada di volume; akses tanpa masuk container backend:

```bash
MSYS_NO_PATHCONV=1 docker run --rm -v tilapia_backend_data:/data:rw \
  -v "C:/path/ke/q.sql:/c.sql:ro" alpine:3 \
  sh -c "apk add -q sqlite && sqlite3 /data/anpr.db < /c.sql"
```

- Migrasi **dilekatkan di binary** (`backend/migrations/`, `sqlx::migrate!`) dan otomatis jalan
  saat backend start. Tambah file migrasi baru dengan timestamp lebih besar
  (`20261214xxxxxx_nama.sql`), **jangan pernah edit migrasi lama**; rebuild backend lalu `up -d`.
- Uji API butuh JWT admin. **Jangan menebak password admin.** Buat user admin sementara via SQL
  dengan hash bcrypt dari `python:3.12-slim` (`pip install bcrypt`, password `ujitest123`),
  login `POST /api/auth/login` → ambil `token`, lalu **hapus user uji** setelah selesai:
  ```bash
  H=$(docker run --rm python:3.12-slim bash -c "pip install -q bcrypt >/dev/null 2>&1; python -c \"import bcrypt;print(bcrypt.hashpw(b'ujitest123', bcrypt.gensalt(rounds=10)).decode())\"")
  # INSERT INTO users (username,password_hash,is_admin,must_change_password) VALUES ('uji_x','$H',1,0);
  ```
- Saat deploy ulang backend, JWT lama tetap valid (secret dari keys/).

### Unit test Rust (container sementara)

```bash
MSYS_NO_PATHCONV=1 docker run --rm --name alpr_test \
  -v "C:/Users/IT SPV/orca/workspaces/alpr-rust/tilapia/backend:/app:rw" -w /app \
  rust:1.97-slim-trixie bash -lc 'export PATH=/usr/local/cargo/bin:$PATH && \
  apt-get update -qq && apt-get install -y -qq --no-install-recommends build-essential cmake clang \
  pkg-config curl ca-certificates libssl-dev libsqlite3-dev libglib2.0-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libgstreamer-plugins-bad1.0-dev >/dev/null && \
  SQLX_OFFLINE=true cargo test --locked'
# lalu: docker rm -f alpr_test bila tersisa (target/ di backend/ dibuat, sudah di .gitignore)
```

### Uji kamera sintetis (tanpa kamera fisik)

Resep yang dipakai berulang (jangan kirim notifikasi asli!):

1. **Jeda dulu semua action**: `UPDATE custom_actions SET enabled=0;` (atau via API
   `/api/custom-actions/{id}/enabled`). Lupa ini = WhatsApp/Telegram user terkirim.
2. Stream: `docker run -d --name mediamtx --network alpr_cam bluenviron/mediamtx:latest`,
   connect ke network frontend (`tilapia_default`), lalu publisher ffmpeg dari gambar
   `/img/frame_70px.png` (plat `W8770KE`) via `linuxserver/ffmpeg` ke
   `rtsp://mediamtx:8554/cam`.
3. Buat kamera lewat API (`rtsp_url: rtsp://mediamtx:8554/cam`, ROI `70,30,100,85`,
   fps 2, `lpr_engine` opsional), tunggu ±20–25 dtk, cek `plate_reads`.
4. **Bersihkan dengan urutan benar**: hapus baris `plate_reads` **dalam transaksi yang sama**
   sebelum/sesudah? `DELETE /api/cameras/{id}` melepas `plate_reads.camera_id` jadi NULL
   (FK), jadi `DELETE FROM plate_reads WHERE camera_id=<id>` **harus sebelum** hapus kamera,
   atau hapus berdasarkan `plate` setelahnya. Hapus juga mapping `plate_corrections` uji,
   hidupkan lagi action (`enabled=1`), hapus `mediamtx`/`pub_cam`/network `alpr_cam`, hapus user uji.

### Jebakan lain yang sudah ditemui

- **Nginx `client_max_body_size`**: upload model OCR base64 (~10 MB) butuh `30m`
  (sudah diset di `frontend/nginx.conf`); tanpa itu 413.
- **`host.docker.internal`** bisa diakses dari container backend (dipakai trainer host 8890);
  firewall Windows tidak memblokir. Service trainer bind `0.0.0.0:8890` dengan token
  (`--token` / `OCR_TRAINER_TOKEN`, header `X-Trainer-Token`).
- **Restart otomatis backend**: endpoint `/api/ocr-train/install|uninstall|models/select`
  memanggil `std::process::exit(0)` setelah 1,5 dtk; Docker `restart: unless-stopped`
  menyalakan lagi. Setelah itu nginx tetap oke karena IP container tidak berubah (beda
  dengan recreate).
- **Kamera dihapus** → `plate_reads.camera_id = NULL` (riwayat tetap ada). Jangan
  `DELETE FROM plate_reads WHERE camera_id IS NULL` tanpa cek: bisa menghapus riwayat
  nyata dari kamera yang pernah dihapus (dan pernah menimpa data uji saat lupa urutan).
- Model OCR: default dibundel `backend/models/rec_plat.onnx` (+ `charset_nospace.txt`);
  legacy `PP-OCRv6_small_rec_onnx.onnx`. Pilihan aktif di `settings` key
  `tune.PLATE_OCR_MODEL`/`tune.PLATE_OCR_DICT` (menang atas env/default).
  Engine per kamera: `cameras.lpr_engine` (NULL = global `tune.LPR_ENGINE`).
- Metadata penolakan di Diagnostics berupa ring 50 entri in-memory (hilang saat restart;
  entri lama muncul dengan alasan dari ambang waktu kejadian).

## Struktur singkat yang sering disentuh

- `backend/src/config.rs` — override `tune.*` dari DB → env → default (live via `set_override`).
- `backend/src/lpr/system.rs` — worker inferensi: pilih engine per kamera, voting fuzzy,
  dedupe per pass (`PLATE_PASS_WINDOW_SECS`), masking `?` (`PLATE_UNCERTAIN_CHAR_SCORE`),
  filter lebar minimal (`PLATE_MIN_WIDTH_PX`), kamus koreksi per plat.
- `backend/src/lpr/plate.rs` — normalisasi plat RI (layout 1-2 huruf + 1-4 angka + 1-3 huruf,
  angka tidak diawali 0), `normalize_plate_pattern` untuk `?`, `mask_uncertain_chars`.
- `backend/src/handlers/ocr_train.rs` + `tools/ocr_train/trainer_server.py` — training host
  GPU, pasang/unggah model, daftar model.
- `frontend/src/components/Diagnostics.tsx` (akurasi & funnel), `History.tsx` (filter, koreksi,
  export ZIP), `settings/` (submenu Settings).
- `tools/ocr_train/` — notebook Colab, `export_onnx.py`, `build_colab_dataset.py`,
  `build_trainer_pack.py` (zip → `backend/assets/trainer_pack.zip`), `pack/` sumber skrip.
- `docs/TRAIN_OCR.md`, `README.md` — detail fitur & env.
