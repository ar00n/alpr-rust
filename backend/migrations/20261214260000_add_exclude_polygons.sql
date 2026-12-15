-- Poligon bebas yang diabaikan (bentuk bebas, bukan kotak).
-- Format: "x1,y1;x2,y2;x3,y3|x1,y1;..." persen (0-100), poligon dipisah '|'.
ALTER TABLE cameras ADD COLUMN exclude_polygons TEXT;
