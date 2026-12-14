# Field Test & Benchmark (P2 §13)

Panduan menjalankan uji lapangan dan menghitung angka penerimaan. Tidak ada perubahan kode
yang diperlukan; semua data diambil dari API, database, dan metrik Diagnostics.

## 1. Definisi metrik

| Metrik | Cara menghitung | Sumber |
|---|---|---|
| **Vehicle capture rate** | `kendaraan dengan ≥1 event / total kendaraan ground truth` | `plate_reads` (status apa pun) vs catatan manual |
| **Exact plate match** | `event plate == plat ground truth / event yang platnya layak dibaca` | `plate_reads.plate` + `is_correct` |
| **Duplicate rate** | `baris berlebih untuk kendaraan yang sama / total baris` | hitung per (camera, plat, window 5 menit) |
| **False positive rate** | `event yang tidak cocok dengan kendaraan mana pun / total event` | verifikasi manual (tombol Koreksi) |
| **Frame drop** | `frames_dropped / frames_in` per kamera | Diagnostics / `/api/stats` |
| **Recovery time** | waktu dari koneksi kembali sampai `fps_actual > 0` | Diagnostics + log watchdog |
| **Inference latency** | avg & P95 dari ring buffer | Diagnostics |

## 2. Ground truth

1. Catat kendaraan yang lewat secara manual (jam, plat, arah) atau ambil rekaman CCTV.
2. Isi tabel: `waktu | plat | arah (IN/OUT) | layak dibaca? (ya/tidak)`.
3. "Layak dibaca" = plat terlihat ≥ 120 px lebar pada frame kamera (cek dengan
   `tools/probe_plate.py`), bukan penilaian mata pada layar.

Minimal **100 kendaraan** per target evaluasi.

## 3. Skenario wajib

| # | Skenario | Cara | Bukti yang dikumpulkan |
|---|---|---|---|
| S1 | 1 kamera | jalankan 30 menit | `frames_in`, `drop_pct`, jumlah event |
| S2 | 2 kamera | tambah kamera kedua | metrik per kamera terpisah |
| S3 | 4 kamera | ulangi | CPU%, RAM, drop, latency |
| S4 | 6 kamera | ulangi | idem + catat apakah frame dibuang |
| S5 | Kendaraan bersamaan | ≥2 kamera melihat kendaraan pada saat sama | event tidak tertukar kamera |
| S6 | Kamera terputus | cabut kabel / matikan sumber RTSP | `status=offline`, `reconnects` naik, kamera lain `healthy` |
| S7 | Kamera tersambung kembali | nyalakan sumber | pulih ≤ 30 s (smoke test `--freeze-cmd`) |
| S8 | Stream membeku | pause sumber (`docker pause`) | watchdog restart, backoff 8→16→32 s |
| S9 | Inferensi lambat | set FPS kamera tinggi | `frames_dropped` naik, `fps_inference` < `fps_actual` |
| S10 | Sidecar FastALPR mati | `docker stop alpr-ocr` saat `LPR_ENGINE=fastalpr` | backend tetap hidup; error tercatat; pulih saat sidecar hidup |
| S11 | Restart aplikasi | `docker compose restart backend` | kamera start ulang, tidak ada baris ganda |
| S12 | Backup & restore | lihat README bagian Backup & Restore | integrity ok, event lama utuh |
| S13 | Disk penuh | isi volume sampai penuh (hati-hati) | error tercatat, aplikasi tidak crash |
| S14 | Siang & malam | rekam dua sesi | capture rate per kondisi |
| S15 | Diam & bergerak | kendaraan berhenti vs lewat | pengaruh voting (2 bacaan/5 s) |
| S16 | Variasi format plat | kuning, putih, hitam, 1 baris | `normalization_rejected` & exact match |

## 4. Target penerimaan awal

| Parameter | Target |
|---|---|
| Sampel uji | ≥ 100 kendaraan |
| Vehicle capture rate | ≥ 95% |
| Exact plate recognition (plat layak baca) | ≥ 90% |
| Duplicate event rate | ≤ 2% |
| False positive event rate | ≤ 1% |
| Frame drop per kamera | ≤ 10% |
| Recovery setelah koneksi kembali | ≤ 30 detik |
| Operasi kontinu | 72 jam |
| Backup & restore | berhasil |
| Verifikasi manual | berhasil |
| Isolasi kegagalan kamera | berhasil |

Angka ini target evaluasi, bukan jaminan. Sesuaikan dengan hardware & kondisi kamera.

## 5. Perintah bantu

```bash
# smoke test cepat (readiness, frame flow, metrik, backup, watchdog opsional)
./tools/smoke_test.sh --token "$JWT"
./tools/smoke_test.sh --key "$DISPLAY_KEY" --camera 9 \
  --freeze-cmd "docker pause pub_plate" --unfreeze-cmd "docker unpause pub_plate"

# ukur apakah plat benar-benar terlihat (per frame)
docker run --rm -v "$PWD:/app" -v "$PWD/backend/models:/models:ro" \
  -v "/path/frames:/frames:ro" -v "$PWD/probe_out:/out" python:3.12-slim bash -c \
  "pip install -q onnxruntime pillow numpy && python /app/tools/probe_plate.py --frames /frames"

# rekam frame ber-gerakan sebagai bahan uji/anotasi
docker run --rm --network "$(docker inspect -f '{{range $k,$v := .NetworkSettings.Networks}}{{$k}}{{end}}' tilapia-frontend-1)" \
  -v "$PWD:/app" -v "$PWD/frames:/frames" python:3.12-slim bash -c \
  "pip install -q pillow && python /app/tools/grab_frames.py --url http://frontend \
     --camera 4 --display-key \"$DISPLAY_KEY\" --minutes 60 --out /frames/cam4"

# dataset: frame yang sudah diverifikasi (VERIFIED/CORRECTED) -> CSV
curl -s "$BASE/api/history/dataset" -H "Authorization: Bearer $JWT" > dataset.csv
```

## 6. Pelaporan

Untuk setiap sesi, simpan:

1. Screenshot tab **Diagnostics** (status, FPS, drop, latency, funnel).
2. `dataset.csv` (baris terverifikasi) + `plate_reads` mentah.
3. Catatan ground truth manual.
4. Log backend saat insiden (`docker logs` dengan rotasi 10 MB × 3).

Tulis hasil sebagai tabel: metrik, target, hasil aktual, kesimpulan (lulus/tidak + alasan).
