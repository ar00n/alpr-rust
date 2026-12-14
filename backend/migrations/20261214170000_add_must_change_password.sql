-- Tandai akun yang masih memakai password default; semua request non-GET diblokir
-- sampai password diganti.
ALTER TABLE users ADD COLUMN must_change_password BOOLEAN NOT NULL DEFAULT 0;
