-- Probabilitas per karakter hasil OCR (JSON array, selaras dengan plate_raw).
-- Dipakai untuk menandai karakter yang meragukan di UI.
ALTER TABLE plate_reads ADD COLUMN raw_scores TEXT;
