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
3. Usahakan **20–40% data asli** dari total; jangan hanya 10 crop.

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
docker run --rm -v "$PWD:/app" -v "$PWD/..:/export" python:3.12-slim bash -c   "pip install -q pillow numpy && python /app/tools/ocr_train/build_colab_dataset.py      --out /export/dataset_ocr.zip --synth 3000 --val 300      --export-csv /export/dataset.csv --api-url http://host.docker.internal:8888 --token $TOKEN"
```

`build_colab_dataset.py` mengunduh crop asli lewat `GET /api/snapshot/{file}`, mengubah label
menjadi format berspasi (`B 7673 TDA`), dan mencampur sintetis + asli.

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
