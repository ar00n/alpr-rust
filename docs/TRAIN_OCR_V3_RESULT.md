# OCR Benchmark Result

Tanggal: 2026-12-18
Dataset: 315 crop History dengan label VERIFIED/CORRECTED tanpa `?`.

| Engine | Exact plate | Character | Mean latency | P95 latency |
|---|---:|---:|---:|---:|
| Rust legacy PP-OCRv6 | 6.98% | 47.48% | 24.09 ms | 47.38 ms |
| FastALPR `cct-xs-v2` | 29.84% | 78.63% | 6.49 ms | 8.42 ms |

## Keputusan sementara

FastALPR unggul pada dataset ini untuk akurasi dan latency. Hasil ini belum cukup untuk mengganti Rust secara otomatis karena dataset masih berasal dari crop yang sudah tersimpan dan belum mencakup semua kondisi kamera secara seimbang. PaddleOCR v3 belum masuk tabel karena model smoke test belum dilatih pada data operator.

FastALPR layak dipakai sebagai OCR utama pada kamera uji melalui mode `fastalpr-ocr`, sementara kamera lain dapat tetap memakai Rust dengan FastALPR sebagai pembanding. Setelah `rec_plat_v3.onnx` dilatih, jalankan benchmark yang sama dan tambahkan hasilnya ke tabel ini.
