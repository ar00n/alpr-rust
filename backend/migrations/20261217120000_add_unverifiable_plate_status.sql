ALTER TABLE plate_reads ADD COLUMN verification_status TEXT;

-- Backfill keputusan verifikasi yang sudah ada; baris NULL tetap menunggu review.
UPDATE plate_reads
SET verification_status = CASE
    WHEN is_correct = 1 THEN 'VERIFIED'
    WHEN is_correct = 0 AND COALESCE(corrected_plate, '') LIKE '%?%' THEN NULL
    WHEN is_correct = 0 THEN 'CORRECTED'
    ELSE NULL
END
WHERE verification_status IS NULL;

CREATE INDEX IF NOT EXISTS idx_plate_reads_verification_status
    ON plate_reads (verification_status);
