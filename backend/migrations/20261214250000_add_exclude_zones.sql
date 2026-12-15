-- Area yang tidak perlu dipindai (mis. jendela, rangka atap).
-- Format: "x1,y1,x2,y2;x1,y1,x2,y2" persen (0-100). NULL/kosong = tanpa pengecualian.
ALTER TABLE cameras ADD COLUMN exclude_zones TEXT;
