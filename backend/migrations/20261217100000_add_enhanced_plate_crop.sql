-- Derived Real-ESRGAN crop for visual review. The original plate_crop remains
-- the source image and is never replaced by the enhanced derivative.
ALTER TABLE plate_reads ADD COLUMN plate_crop_enhanced TEXT;
