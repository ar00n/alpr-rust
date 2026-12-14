-- Jejak audit & bahan dataset:
--   plate_raw  : teks OCR mentah sebelum normalisasi (untuk diagnosa salah baca)
--   plate_crop : file crop plat (kualitas tinggi) untuk verifikasi manusia / dataset latih
ALTER TABLE plate_reads ADD COLUMN plate_raw TEXT;
ALTER TABLE plate_reads ADD COLUMN plate_crop TEXT;
