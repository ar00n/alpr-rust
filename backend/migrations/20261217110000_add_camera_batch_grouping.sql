ALTER TABLE cameras ADD COLUMN batch_enabled BOOLEAN NOT NULL DEFAULT 0;
ALTER TABLE cameras ADD COLUMN batch_idle_secs INTEGER NOT NULL DEFAULT 20;

-- Kamera TS1 OUT adalah kasus yang memerlukan penggabungan kandidat OCR.
UPDATE cameras SET batch_enabled = 1 WHERE name = 'TS1 OUT';
