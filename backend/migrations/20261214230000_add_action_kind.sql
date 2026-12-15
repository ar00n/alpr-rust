-- Pisahkan aksi kritis (buka gerbang) dari notifikasi/webhook.
-- Nilai lama dianggap 'gate' agar perilaku deployment existing tidak berubah.
ALTER TABLE custom_actions ADD COLUMN kind TEXT NOT NULL DEFAULT 'gate';
