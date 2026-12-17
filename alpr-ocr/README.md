# FastALPR sidecar

Service deteksi + OCR plat (MIT, ONNX) yang dipakai backend saat `LPR_ENGINE=fastalpr`.

```bash
docker build -t alpr-ocr .
docker run -p 8000:8000 alpr-ocr
curl -s http://localhost:8000/health
curl -s --data-binary @plat.jpg -H 'Content-Type: image/jpeg' http://localhost:8000/detect
curl -s --data-binary @plat.jpg -H 'Content-Type: image/webp' http://localhost:8000/upscale > plat_esrgan.webp
```

| Env | Default | Fungsi |
|---|---|---|
| `DETECTOR_MODEL` | `yolo-v9-t-384-license-plate-end2end` | model detektor |
| `OCR_MODEL` | `cct-xs-v2-global-model` | model OCR |
| `CONF_THRESH` | `0.25` | ambang deteksi |

Catatan: normalisasi format plat Indonesia tetap dilakukan di backend Rust
(`normalize_plate`), jadi output sidecar boleh berupa teks mentah.
Endpoint `/upscale` memakai Real-ESRGAN x4 untuk crop yang sudah `CONFIRMED`.
Crop asli tetap disimpan backend; hasil enhanced hanya untuk review visual.
