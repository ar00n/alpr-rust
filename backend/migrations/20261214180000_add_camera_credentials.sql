-- Kredensial RTSP tidak lagi disimpan plaintext di rtsp_url.
-- rtsp_url hanya host/path; kredensial (JSON {"username","password"}) disimpan
-- terenkripsi AES-GCM di rtsp_auth_enc.
ALTER TABLE cameras ADD COLUMN rtsp_auth_enc TEXT;
