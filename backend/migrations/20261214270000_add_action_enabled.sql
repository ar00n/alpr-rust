-- Saklar jeda per action: 0 = tidak dijalankan sampai diaktifkan lagi.
ALTER TABLE custom_actions ADD COLUMN enabled BOOLEAN NOT NULL DEFAULT 1;
