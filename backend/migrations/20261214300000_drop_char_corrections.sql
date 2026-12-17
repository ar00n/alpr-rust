-- Batalkan pembelajaran aturan per karakter: generalisasi 1 huruf (mis. L->U)
-- berisiko mengubah plat yang sebenarnya benar. Pembelajaran koreksi kembali
-- hanya kamus per plat (exact).
DROP TABLE IF EXISTS char_corrections;
DELETE FROM settings WHERE key = 'char_corrections_backfill';
