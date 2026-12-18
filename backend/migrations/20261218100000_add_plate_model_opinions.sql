CREATE TABLE plate_model_opinions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    plate_read_id INTEGER NOT NULL REFERENCES plate_reads(id) ON DELETE CASCADE,
    model TEXT NOT NULL,
    plate TEXT,
    raw TEXT,
    confidence REAL,
    comparison_status TEXT NOT NULL,
    error TEXT,
    created_at DATETIME DEFAULT CURRENT_TIMESTAMP NOT NULL,
    UNIQUE (plate_read_id, model)
);

CREATE INDEX idx_plate_model_opinions_read ON plate_model_opinions(plate_read_id);
