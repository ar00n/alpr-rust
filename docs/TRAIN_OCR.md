# Fine-tune OCR plat Indonesia

Tujuan: membuat model pembaca karakter (OCR recognizer) lebih akurat untuk font plat
Indonesia, memakai **data sintetis** (font plat RI) + **crop asli** hasil koreksi di
History. Ini dilakukan **di komputer lain (offline)**; container produksi tidak
melatih model sendiri.

## Kondisi sekarang

- Model: `backend/models/PP-OCRv6_small_rec_onnx.onnx` + `ppocrv6_dict.txt` (model teks
  umum PaddleOCR, belum khusus plat Indonesia).
- Baseline pada 120 sampel sintetis (font ini, augmentasi ringan): **90% teks persis benar**,
  ~98% karakter benar — kesalahannya terutama di plat kecil/blur. Data lapangan Anda
  (POS 7 MASUK) jauh lebih bervariasi, jadi gain sesungguhnya diukur ulang setelah model
  baru dipasang.
- Kamus koreksi (Settings → Pembelajaran dari Koreksi) tetap jalan dan melengkapi model baru.

## 1. Buat dataset sintetis

```bash
# dari root repo; butuh pillow + numpy
docker run --rm -v "$PWD:/app" python:3.12-slim bash -c \
  "pip install -q pillow numpy && python /app/tools/synth_ocr_dataset.py \
     --out /app/dataset_ocr --count 5000 --val 500"
```

Keluaran `dataset_ocr/`:
- `images/*.jpg` — plat 24–96 px tinggi, gaya putih/hitam/kuning, miring, blur, noise, kotor, kilau, JPEG rendah
- `rec_gt_train.txt` / `rec_gt_val.txt` — `path<TAB>teks`, mis. `images/train_000001_KB513MIO.jpg	KB 513 MIO`
- `charset.txt` — A-Z, 0-9, spasi
- `preview.png` — 12 contoh untuk dicek kasat mata

Default memakai **semua** `.ttf` di `tools/fonts/` (`INDONESIA_LICENSE_PLATE.ttf` + `FE_FONT.ttf`,
campur per gambar) supaya model mengenal variasi gaya plat; pilih tertentu dengan `--font`
(boleh diulang). Atribusi & catatan lisensi: `tools/fonts/README.txt`.

## 2. Tambahkan data asli (penting)

Sintetis saja tidak cukup (plat asli = emboss, kotor, timpa, pencahayaan aneh):

1. Dashboard → **History → Export dataset** (atau `GET /api/history/dataset`) → CSV berisi
   `file,label,plate_ocr,plate_raw` + crop plat yang sudah dikoreksi/diverifikasi.
2. Salin crop ke `dataset_ocr/images/` lalu tambahkan barisnya ke `rec_gt_train.txt`:
   `images/<namafile>	<label>` (pakai kolom `label`, abaikan yang ragu).
3. Usahakan **20–40% data asli** dari total. Dengan 166 crop lengkap saat ini, mulai dari `--synth 500 --val 100`; `--synth 3000` akan membuat porsi data asli terlalu kecil.

## 3. Latih (PaddleOCR rec)

Gunakan lingkungan training PaddleOCR/PaddleX (Linux, GPU sangat disarankan; CPU bisa
tapi lambat). Konfigurasi recognizer harus sama bentuknya dengan backend:

| Hal | Nilai |
|---|---|
| Input | `[batch, 3, 48, 320]` float, **BGR**, `(x/255 - 0.5)/0.5` |
| Output | `[batch, T, C]` logits CTC (argmax per langkah, `0` = blank) |
| Dict | `charset.txt` (36 karakter: A-Z 0-9 + spasi), `use_space_char: true` |
| max_text_length | 12 (plat terpanjang 9 + 2 spasi) |

Contoh (PaddleOCR 2.x; versi 3.x/PaddleX memakai CLI setara — sesuaikan path config):

```bash
python tools/train.py -c configs/rec/PP-OCRv6/PP-OCRv6_rec_small.yml \
  -o Global.character_dict_path=dataset_ocr/charset.txt \
     Global.use_space_char=True \
     Global.max_text_length=12 \
     Train.dataset.data_dir=dataset_ocr \
     Train.dataset.label_file_list=dataset_ocr/rec_gt_train.txt \
     Eval.dataset.data_dir=dataset_ocr \
     Eval.dataset.label_file_list=dataset_ocr/rec_gt_val.txt \
     Global.epoch_num=30 \
     Global.pretrained_model=<path ke weight pra-latih PP-OCRv6 small rec> \
     Global.save_model_dir=out/rec
```

Catatan: weight pra-latih harus model **rec** dengan arsitektur yang sama (ONNX yang ada di
repo tidak bisa langsung di-fine-tune — perlu `.pdparams` asli dari PaddleOCR).


## Jalur yang sudah diuji di mesin ini (CPU)

Terverifikasi jalan di Docker `python:3.10-slim`, tanpa GPU:

```bash
pip install paddlepaddle==2.6.2 "numpy==1.26.4" requests visualdl   opencv-python-headless shapely scikit-image imgaug pyclipper lmdb tqdm rapidfuzz pyyaml attrdict3
git clone --depth 1 --branch release/2.7 https://github.com/PaddlePaddle/PaddleOCR.git
# unduh bobot pra-latih rec Inggris (head CTC 97 kelas; otomatis di-skip saat dict beda)
curl -LO https://paddleocr.bj.bcebos.com/PP-OCRv4/english/en_PP-OCRv4_rec_train.tar
tar -xf en_PP-OCRv4_rec_train.tar
# config contoh: tools/ocr_train/rec_ppocrv4_en_plat.yml (karakter A-Z 0-9, use_space_char)
cd PaddleOCR && python tools/train.py -c ../tools/ocr_train/rec_ppocrv4_en_plat.yml
```

`dataset_ocr/charset_nospace.txt` = 36 baris A-Z 0-9 (spasi ditambahkan otomatis oleh
`use_space_char: True`; jangan masukkan baris spasi ke dict).

Catatan performa terukur (CPU 16 thread, RTX tidak dipakai dari Docker "Kiri"):
- 400 gambar sintetis, PP-OCRv4 rec SVTR_LCNet (MultiHead CTC+NRTR): **±8 menit/epoch**
  (±0,85 gambar/detik) — 2.000 gambar x 10 epoch ≈ 6–7 jam.
- Di GPU (RTX 4060 host / Colab T4): perkiraan 20–40x lebih cepat — disarankan untuk
  training sesungguhnya.


## Jalur Colab T4 (disarankan — GPU gratis)

1. **Buat zip dataset** (sintetis + crop asli dari History):

```bash
# ambil CSV Export dataset dari dashboard (perlu JWT admin):
curl -s http://localhost:8888/api/history/dataset -H "Authorization: Bearer $TOKEN" -o dataset.csv
# lalu:
docker run --rm -v "$PWD:/app" -v "$PWD/..:/export" python:3.12-slim bash -c   "pip install -q pillow numpy && python /app/tools/ocr_train/build_colab_dataset.py      --out /export/dataset_ocr.zip --synth 500 --val 100      --export-csv /export/dataset.csv --api-url http://host.docker.internal:8888 --token $TOKEN"
```

`build_colab_dataset.py` mengunduh crop asli lewat `GET /api/snapshot/{file}`, mengubah label
menjadi format berspasi (`B 7673 TDA`), mencampur sintetis + asli, dan memisahkan crop asli
berdasarkan label plat agar plat yang sama tidak masuk train dan validation sekaligus.

2. **Buka `tools/ocr_train/colab_train_ocr.ipynb` di Google Colab** (unggah file notebook ke
   Colab atau buka lewat GitHub), pilih **Runtime → Change runtime type → T4 GPU**, lalu
   jalankan semua sel. Notebook akan: install PaddleOCR 2.7 + paddlepaddle-gpu 2.6.2 +
   paddle2onnx 1.2.11, unduh bobot `en_PP-OCRv4_rec`, training (±15–40 menit), ekspor ONNX
   via `export_onnx.py` (input `[1,3,48,320]`, output CTC `[1,T,38]`), mengevaluasi di val,
   dan mengunduh `rec_plat_export.zip` (`rec_plat.onnx` + `charset_nospace.txt`).

3. **Pasang di backend**: taruh kedua file di `backend/models/`, set
   `PLATE_OCR_MODEL=models/rec_plat.onnx` dan `PLATE_OCR_DICT=models/charset_nospace.txt`
   di `.env`, restart backend. Rollback: kembalikan env ke model lama.

Catatan penting:
- `paddle2onnx` harus versi **1.2.x** untuk paddle 2.6.x (versi 2.x menolak paddle < 3.0).
- Di sebagian lingkungan `import pyclipper` harus sebelum `import paddle` (kalau tidak
  muncul `zlib.error`); notebook sudah menulis `sitecustomize.py` untuk itu.
- Ekspor sudah diuji lokal: menghasilkan ONNX ±7,6 MB, input dinamis `[?,3,48,?]`,
  output `[1,?,38]` (37 karakter + blank), cocok dengan `recognition.rs` (vocab = blank +
  36 baris dict + spasi).


## Jalur GPU Host (RTX 4060 Windows) — teruji

Di mesin ini training dijalankan di **host Windows** (Docker tidak mendapat GPU karena runtime Kiri).

1. Venv: `python -m venv D:lpr_ocr_venv`, lalu:
   ```powershell
   pip install "numpy==1.26.4" requests visualdl imgaug pyclipper lmdb rapidfuzz shapely scikit-image pyyaml attrdict3 onnxruntime pillow setuptools tqdm "paddle2onnx==1.3.1"
   pip install paddlepaddle-gpu==2.6.2.post120 --index-url https://www.paddlepaddle.org.cn/packages/stable/cu120/
   pip install nvidia-cuda-runtime-cu12==12.0.146 nvidia-cublas-cu12==12.0.2.224 nvidia-cufft-cu12==11.0.1.95 nvidia-curand-cu12==10.3.1.124 nvidia-cusolver-cu12==11.4.3.1 nvidia-cusparse-cu12==12.0.1.140 nvidia-cuda-nvrtc-cu12==12.0.140 nvidia-cudnn-cu12==8.9.7.29
   ```
   Tambahkan `sitecustomize.py` di `venv/Lib/site-packages` yang memanggil `os.add_dll_directory` untuk semua `nvidia/*/bin` (DLL CUDA/cuDNN).
2. PaddleOCR `release/2.7` + dataset (`build_colab_dataset.py`) + `en_PP-OCRv4_rec_train` di `D:/alpr_ocr_work`; config `config_gpu.yml` (batch 24 agar muat 8 GB VRAM).
3. Pantau & kendalikan dari UI: jalankan di host
   `D:lpr_ocr_venv\Scripts\python.exe tools/ocr_train/trainer_server.py --workdir D:/alpr_ocr_work --no-autostart`
   (port 8890; backend meneruskan lewat `OCR_TRAINER_URL`, default `http://host.docker.internal:8890`).
   Lalu buka **Settings → Pelatihan Model OCR** (status, progres epoch, akurasi, log, Mulai/Hentikan/Ekspor ONNX).
4. Setelah selesai, `trainer_server` otomatis mengekspor `D:/alpr_ocr_work/rec_plat.onnx` (atau tekan "Ekspor ONNX").
   Pasang: salin ke `backend/models/` + `charset_nospace.txt`, set `PLATE_OCR_MODEL` / `PLATE_OCR_DICT`.

## 4. Ekspor ke ONNX & uji

- Konversi model terbaik ke ONNX dengan bentuk input tetap `[1,3,48,320]` dan output
  `[1,T,C]` (mis. `paddle2onnx` atau skrip export PaddleOCR). Pastikan preprocessing
  sama seperti di atas (BGR, lihat `backend/src/lpr/recognition.rs`).
- Uji cepat di dataset validasi:

```bash
docker run --rm -v "$PWD:/app" -v "$PWD/backend/models:/models:ro" python:3.12-slim \
  bash -c "pip install -q onnxruntime pillow numpy && python /app/tools/probe_plate.py --frames /frames"
```

- Bandingkan akurasi dengan model lama sebelum dipasang.

## 5. Pasang di backend

1. Taruh model baru di `backend/models/` (mis. `PP-OCRv6_small_rec_indonesia.onnx`) +
   dict `charset.txt` sebagai `backend/models/ppocr_id_dict.txt`.
2. Set env di `.env` / `docker-compose.yml`:
   ```
   PLATE_OCR_MODEL=models/PP-OCRv6_small_rec_indonesia.onnx
   PLATE_OCR_DICT=models/ppocr_id_dict.txt
   ```
   (atau timpa file lama `PP-OCRv6_small_rec_onnx.onnx` + `ppocrv6_dict.txt`).
3. `docker compose restart backend`, lalu pantau **Diagnostics → Alur Deteksi**
   (`normalization_rejected`, `plate_candidates`) dan hasil History beberapa hari.
4. Rollback: kembalikan env ke model lama — tidak ada migrasi data.

### Keamanan & akses dari PC lain

- `trainer_server.py` sebaiknya dijalankan dengan token: `--token <acak>` (atau env
  `OCR_TRAINER_TOKEN`); backend mengirim header `X-Trainer-Token` dari env
  `OCR_TRAINER_TOKEN` (sudah didukung di `docker-compose.yml`). Tanpa token, siapa pun di
  LAN bisa memulai/menghentikan training.
- Dashboard boleh dibuka dari PC lain (`http://<IP-server>:8888`) atau di belakang tunnel:
  browser hanya bicara ke backend; backend yang menghubungi trainer di host.
- Bila backend dipindah ke cloud/VPS tanpa GPU host: pakai tombol **"Unggah model dari
  komputer ini"** di Settings → Pelatihan Model OCR (unggah `rec_plat.onnx` +
  `charset_nospace.txt`), atau arahkan `OCR_TRAINER_URL` ke trainer di PC GPU lain.

### Model dibundel di image + unduh/pilih dari UI

`rec_plat.onnx` + `charset_nospace.txt` ikut dibundel di `backend/models/` dan menjadi
default (`PLATE_OCR_MODEL=models/rec_plat.onnx`). Di **Settings → Pelatihan Model OCR →
Model OCR tersedia**: daftar model (rec_plat, legacy PP-OCRv6, unggahan) dengan tombol
**Unduh ONNX / Unduh dict** dan **Pakai model ini** (rollback = pilih legacy; backend restart
otomatis). Endpoint: `GET /api/ocr-train/models`, `GET /api/ocr-train/models/{id}/{onnx|dict}`,
`POST /api/ocr-train/models/select`.

### Paket trainer (.zip) siap pakai

Dibundel di image (`/app/assets/trainer_pack.zip`) dan bisa diunduh dari **Settings →
Pelatihan Model OCR → "Unduh trainer_pack.zip"** (atau `GET /api/ocr-train/trainer-pack`,
butuh login admin; salinan lokal: `D:\Downloads	rainer_pack.zip`). Isinya: service
trainer, skrip `scripts/setup.ps1` (venv + Paddle GPU + CUDA/cuDNN via pip + PaddleOCR +
bobot pra-latih + config), `scripts/start_trainer.ps1`, 2 font plat, template config, dan
`dataset_ocr.zip`. Bangun ulang dengan `python tools/ocr_train/build_trainer_pack.py`.

### Export dataset cepat (ZIP) & metrik akurasi

- **History → Export ZIP (CSV+gambar)** mengunduh `plate-dataset.zip` berisi `dataset.csv`
  + `images/` mengikuti filter aktif (kamera, tanggal, status, Confidence < X, cari plat).
  Label `?` tidak disertakan; endpoint `GET /api/history/dataset-zip`.
  Pakai: `python build_colab_dataset.py --out dataset_ocr.zip --synth 500 --val 100 --export-csv dataset.csv --crops-dir images`.
- **Diagnostics → Akurasi Pembacaan**: % perlu koreksi per model OCR/engine (30 hari) dan per
  hari (10 hari terakhir), dari verifikasi History. Kolom `plate_reads.ocr_model` menyimpan
  identitas model saat baris dibaca (mulai migrasi `20261214320000`).
- Backup harian (`data/backups`) kini ikut menyalin `models/` (model OCR kustom) dan `branding/` (logo).
