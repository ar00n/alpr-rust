-- Mesin LPR per kamera: NULL = ikut setelan global (LPR_ENGINE), atau 'rust' / 'fastalpr'.
ALTER TABLE cameras ADD COLUMN lpr_engine TEXT;
