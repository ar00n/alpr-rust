-- Kamus koreksi: hasil koreksi manusia dipakai membetulkan bacaan OCR berikutnya.
CREATE TABLE IF NOT EXISTS plate_corrections (
    raw TEXT PRIMARY KEY,
    corrected TEXT NOT NULL,
    hits INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
