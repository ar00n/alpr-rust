-- Zoom kios per kamera (tiap kamera punya lokasi ROI sendiri).
ALTER TABLE cameras ADD COLUMN display_zoom BOOLEAN NOT NULL DEFAULT 0;

-- Bawa nilai setting global lama ke semua kamera yang sudah ada.
UPDATE cameras
SET display_zoom = 1
WHERE COALESCE((SELECT value FROM settings WHERE key = 'display_zoom'), '0') IN ('1', 'true');
