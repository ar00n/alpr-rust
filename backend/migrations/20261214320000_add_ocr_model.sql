-- Identitas model OCR yang dipakai saat baris dibaca (untuk analisis akurasi per model).
ALTER TABLE plate_reads ADD COLUMN ocr_model TEXT;
