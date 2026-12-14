-- P1 §6: integritas waktu (semua UTC; tampilan yang mengubah ke lokal)
-- P1 §7: lifecycle status terpisah dari status akses (was_allowed)
ALTER TABLE plate_reads ADD COLUMN captured_at DATETIME;      -- frame diterima server
ALTER TABLE plate_reads ADD COLUMN processed_at DATETIME;     -- inferensi selesai
ALTER TABLE plate_reads ADD COLUMN created_at DATETIME;       -- event tersimpan
ALTER TABLE plate_reads ADD COLUMN processing_latency_ms INTEGER;
ALTER TABLE plate_reads ADD COLUMN queue_latency_ms INTEGER;
ALTER TABLE plate_reads ADD COLUMN engine TEXT;               -- rust | fastalpr
ALTER TABLE plate_reads ADD COLUMN bbox TEXT;                 -- "x1,y1,x2,y2" koordinat frame penuh
ALTER TABLE plate_reads ADD COLUMN detection_status TEXT NOT NULL DEFAULT 'CONFIRMED';
ALTER TABLE plate_reads ADD COLUMN source_timestamp TEXT;     -- timestamp OSD kamera (bila terbaca)

-- Backfill non-destruktif: created_at dari timestamp lama, status dari verifikasi yang ada.
UPDATE plate_reads SET created_at = timestamp WHERE created_at IS NULL;
UPDATE plate_reads SET detection_status = 'VERIFIED'  WHERE is_correct = 1 AND detection_status = 'CONFIRMED';
UPDATE plate_reads SET detection_status = 'CORRECTED' WHERE is_correct = 0 AND detection_status = 'CONFIRMED';

CREATE INDEX IF NOT EXISTS idx_plate_reads_status ON plate_reads (detection_status);
