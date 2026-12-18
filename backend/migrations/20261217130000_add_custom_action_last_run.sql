ALTER TABLE custom_actions ADD COLUMN last_status INTEGER;
ALTER TABLE custom_actions ADD COLUMN last_ok INTEGER;
ALTER TABLE custom_actions ADD COLUMN last_error TEXT;
ALTER TABLE custom_actions ADD COLUMN last_response TEXT;
ALTER TABLE custom_actions ADD COLUMN last_run_at DATETIME;
