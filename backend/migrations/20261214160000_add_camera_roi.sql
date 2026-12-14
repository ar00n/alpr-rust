-- Zoom digital per kamera: area yang benar-benar dianalisis (dan di-overlay di live view).
-- Format: "x1,y1,x2,y2" dalam persen (0-100) dari ukuran frame. NULL = seluruh frame.
ALTER TABLE cameras ADD COLUMN roi TEXT;
