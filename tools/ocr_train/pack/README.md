# Paket Trainer OCR (alpr-rust-indonesia)

Paket mandiri untuk melatih ulang model OCR di PC ber-GPU (Windows), lalu
memasangnya ke backend lewat dashboard (Settings → Pelatihan Model OCR).

## Isi
- `trainer_server.py`, `export_onnx.py` — service trainer (port 8890) + ekspor ONNX
- `synth_ocr_dataset.py`, `build_colab_dataset.py` — generator dataset & penggabung crop asli
- `fonts/` — 2 font plat (Indonesia License Plate + FE_FONT)
- `config_ppocrv4_en_plat.yml` — template config PaddleOCR
- `scripts/setup.ps1` — buat venv Python, install PaddlePaddle GPU + CUDA/cuDNN via pip,
  unduh PaddleOCR 2.7 + bobot pra-latih, siapkan dataset & config (sekali jalan)
- `scripts/start_trainer.ps1` — jalankan service trainer
- `scripts/make_config.py` — pembuat config_gpu.yml sesuai folder kerja

## Prasyarat
Windows 10/11 + GPU NVIDIA (driver terpasang), Python 3.12, Git, internet.

## Langkah

1. Ekstrak zip, mis. ke `D:\alpr_ocr_pack`.
2. Siapkan lingkungan + data (PowerShell, sekali saja; ±5–10 menit, unduh ±1 GB):
   ```powershell
   cd D:\alpr_ocr_pack
   powershell -ExecutionPolicy Bypass -File .\scripts\setup.ps1 `
     -WorkDir D:\alpr_ocr_work -VenvDir D:\alpr_ocr_venv `
     -DatasetZip D:\Downloads\dataset_ocr.zip
   ```
   `-DatasetZip` opsional; tanpa itu script membuat dataset sintetis 500 gambar sebagai contoh.
3. Jalankan trainer (token harus SAMA dengan `OCR_TRAINER_TOKEN` di `.env` server):
   ```powershell
   $env:OCR_TRAINER_TOKEN = "token-dari-env-server"
   powershell -ExecutionPolicy Bypass -File .\scripts\start_trainer.ps1 -WorkDir D:\alpr_ocr_work -VenvDir D:\alpr_ocr_venv
   ```
4. Buka dashboard → **Settings → Pelatihan Model OCR**:
   - tombol **Mulai latih** (pantau epoch/akurasi/log),
   - setelah selesai otomatis ekspor `rec_plat.onnx`,
   - tombol **Pasang model ini** (backend copy + restart otomatis).
   Trainer di PC lain? Atur di backend: `OCR_TRAINER_URL=http://<IP-PC-GPU>:8890`
   dan `OCR_TRAINER_TOKEN` yang sama.

## Autostart (opsional, Windows Task Scheduler)
```powershell
schtasks /Create /SC ONLOGON /TN "ALPR-OCR-Trainer" /RL LIMITED /TR ^
 "powershell -ExecutionPolicy Bypass -WindowStyle Hidden -File D:\alpr_ocr_pack\scripts\start_trainer.ps1"
```
(atur dulu variabel lingkungan `OCR_TRAINER_TOKEN` permanen via System Properties).

## Catatan
- GPU tidak bisa dipakai dari Docker (runtime di mesin ini); karena itu trainer
  berjalan di host dan dihubungi backend lewat HTTP.
- Dataset asli: ambil dari Dashboard → History → Export dataset/atau
  `tools/ocr_train/build_colab_dataset.py` (sintetis + crop asli terverifikasi).
- Lisensi font: lihat `fonts/README.txt`.
