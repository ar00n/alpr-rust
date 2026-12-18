# Eksperimen PaddleOCR v3

Status: eksperimen terpisah, belum untuk produksi.

## Baseline saat ini

Runtime Rust memuat model OCR ONNX melalui `backend/src/lpr/recognition.rs` dengan input `[1, 3, 48, 320]`, normalisasi kanal BGR, decoder CTC, dan dictionary terpisah. Model aktif saat eksperimen dimulai terlihat dari log backend; model lama tetap menjadi rollback.

Pipeline training stabil saat ini memakai PaddleOCR 2.7, PaddlePaddle 2.6.2, dan paddle2onnx 1.2.x. Jalur itu tidak diubah oleh eksperimen v3.

## Target eksperimen

Menguji PaddleOCR upstream v3.8 secara terpisah untuk menghasilkan `rec_plat_v3.onnx` dan dictionary pasangan. Artefak eksperimen tidak dikomit dan tidak mengganti `backend/models` produksi.

## Gate

1. Environment probe berhasil.
2. Dataset hanya memakai label operator lengkap tanpa `?`.
3. Training/export menghasilkan ONNX yang valid.
4. Input/output dan dictionary kompatibel dengan decoder Rust.
5. Rust/Docker dapat memuat kandidat.
6. Benchmark crop berlabel menunjukkan keputusan go/no-go.

Jika salah satu gate gagal, alasan dicatat dan model produksi tidak berubah.

## Hasil smoke test awal

Tanggal eksperimen: 2026-12-18.

- PaddleOCR: `3.8.0`.
- PaddlePaddle CPU: `3.3.1`.
- PaddleX: `3.8.0`.
- PaddleOCR upstream `tools/train.py --help`: berhasil.
- Training smoke test 1 epoch pada dataset sintetis kecil: berhasil.
- Export `inference.json` + `inference.pdiparams` ke ONNX dengan `paddle2onnx 2.1.0`: berhasil.
- Kontrak kandidat: input `[N, 3, 48, W]`, output `[N, T, 38]`: cocok dengan decoder CTC Rust dan dictionary 36 karakter + blank + spasi.

Model smoke test belum boleh dipakai produksi karena hanya dilatih pada dua gambar sintetis dan belum melewati benchmark crop berlabel operator. Artefak sementara dihapus dari repository; model produksi tidak berubah.

## Benchmark kandidat

Setelah memiliki CSV `image,label` dan model ONNX kandidat:

```bash
python tools/ocr_train/benchmark_ocr_candidates.py \
  --csv labeled-crops.csv \
  --model backend/models/PP-OCRv6_small_rec_onnx.onnx \
  --model /path/rec_plat_v3.onnx \
  --fastalpr-url http://alpr-ocr:8000 \
  --out ocr-benchmark.json
```

CSV hanya boleh berisi label operator lengkap tanpa `?`. Hasil mencatat exact-plate accuracy, character accuracy, mean/p95 latency, dan dapat dipakai sebagai dasar pemilihan engine.
