-- Verifikasi manusia atas pembacaan plat (fondasi dataset latih).
--   is_correct      : NULL = belum diverifikasi, 1 = plat benar, 0 = salah
--   corrected_plate : plat yang seharusnya (kanonik), diisi saat is_correct = 0
--   verified_at     : kapan diverifikasi (audit)
ALTER TABLE plate_reads ADD COLUMN is_correct BOOLEAN;
ALTER TABLE plate_reads ADD COLUMN corrected_plate TEXT;
ALTER TABLE plate_reads ADD COLUMN verified_at DATETIME;

CREATE INDEX IF NOT EXISTS idx_plate_reads_verified ON plate_reads (is_correct);
