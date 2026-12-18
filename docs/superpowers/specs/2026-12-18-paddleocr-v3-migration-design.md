# Migrasi Eksperimen PaddleOCR v3

## Tujuan
Menguji PaddleOCR terbaru secara terpisah untuk menghasilkan model OCR plat Indonesia yang kompatibel dengan runtime ONNX Rust, tanpa mengganggu model dan deployment produksi.

## Batasan
- Runtime produksi tetap memakai model ONNX Rust yang sekarang sampai model baru lolos benchmark.
- FastALPR tetap tersedia sebagai pembanding.
- Label training hanya berasal dari hasil verifikasi operator dan tidak boleh mengandung `?`.
- Model baru wajib dapat dimuat oleh `backend/src/lpr/recognition.rs` tanpa perubahan runtime yang merusak model lama.
- Kegagalan migrasi dicatat sebagai catatan teknis; model lama tetap menjadi rollback.

## Desain
Eksperimen memakai lingkungan training terpisah berbasis PaddleOCR upstream terbaru (seri v3.x), dengan dataset History Export ZIP yang sudah diproses oleh tooling repo. Konfigurasi dan exporter v3 disimpan terpisah dari pipeline PaddleOCR 2.7 yang saat ini stabil. Hasilnya diberi nama `rec_plat_v3.onnx` dan dictionary pasangan yang jelas.

Validasi dilakukan berlapis: konfigurasi training, training smoke test, export ONNX, pemeriksaan tensor input/output, inference di Python, inference melalui Rust/Docker, lalu benchmark crop berlabel yang sama terhadap model legacy, model terlatih lama bila tersedia, dan FastALPR.

## Kriteria berhasil
1. Notebook/skrip eksperimen bisa membuat dataset dan menjalankan smoke test training.
2. Export menghasilkan ONNX dan dictionary tanpa error.
3. Rust berhasil memuat dan menjalankan model baru.
4. Preprocessing dan decoder menghasilkan teks yang benar pada fixture uji.
5. Model baru memiliki hasil benchmark yang tidak lebih buruk secara material dan memenuhi ambang yang ditetapkan sebelum deployment.
6. Rollback ke model lama tetap dapat dilakukan.

## Kriteria gagal
Jika dependency, config, exporter, atau akurasi tidak memenuhi kriteria, tidak ada perubahan model produksi. Eksperimen dan penyebab kegagalan dicatat di dokumentasi training.

## Artefak
- Lingkungan/skrip eksperimen terpisah.
- Config dan exporter PaddleOCR v3.
- `rec_plat_v3.onnx` dan dictionary hanya sebagai artefak lokal/unduhan, bukan commit otomatis ke repo.
- Laporan benchmark dan keputusan go/no-go.
