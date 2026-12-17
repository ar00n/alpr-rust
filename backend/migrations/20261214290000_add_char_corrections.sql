-- Kamus koreksi per karakter: hasil alignment koreksi manusia (plat salah -> benar).
-- pos_class: 'letter' (prefix/suffix) | 'digit' (blok angka). hits = berapa koreksi mendukung.
CREATE TABLE IF NOT EXISTS char_corrections (
    pos_class TEXT NOT NULL,
    raw_char TEXT NOT NULL,
    correct_char TEXT NOT NULL,
    hits INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (pos_class, raw_char, correct_char)
);
