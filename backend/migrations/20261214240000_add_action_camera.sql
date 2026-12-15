-- Webhook per kamera (per titik). NULL = berlaku untuk semua kamera.
ALTER TABLE custom_actions ADD COLUMN camera_id INTEGER REFERENCES cameras(id) ON DELETE SET NULL;
