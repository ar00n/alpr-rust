CREATE TABLE IF NOT EXISTS cameras (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    rtsp_url TEXT NOT NULL,
    fps INTEGER NOT NULL DEFAULT 1,
    enabled BOOLEAN NOT NULL DEFAULT 1
);

ALTER TABLE plate_reads ADD COLUMN camera_id INTEGER REFERENCES cameras(id);

CREATE INDEX IF NOT EXISTS idx_plate_reads_camera ON plate_reads (camera_id);

-- Kamera pertama dari setting global lama, supaya deployment yang sudah jalan tidak
-- kehilangan URL-nya setelah upgrade.
INSERT INTO cameras (name, rtsp_url, fps)
SELECT
    'Kamera 1',
    (SELECT value FROM settings WHERE key = 'rtsp_url'),
    COALESCE(
        (SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'processing_framerate'),
        1
    )
WHERE (SELECT value FROM settings WHERE key = 'rtsp_url') IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM cameras);
