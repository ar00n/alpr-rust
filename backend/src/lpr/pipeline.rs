use std::error::Error;

use image::{DynamicImage, GenericImageView, ImageBuffer, Rgb};

use crate::lpr::detection::{self, BoundingBox, YoloDetector};
use crate::lpr::plate::normalize_plate;
use crate::lpr::recognition::PaddleOcr;
use crate::lpr::utils;

/// Satu pembacaan plat: hasil normalisasi + teks mentah OCR + lokasi di frame.
#[derive(Debug, Clone)]
pub struct PlateCandidate {
    pub plate: String,
    pub raw: String,
    /// Probabilitas per karakter pada `raw` (untuk menandai karakter ragu).
    pub raw_scores: Vec<f32>,
    pub confidence: f32,
    pub bbox: BoundingBox,
}

pub struct LprPipeline {
    detector: YoloDetector,
    recognizer: PaddleOcr,
    /// Grid tiling (N×N) di dalam ROI. 1 = deteksi biasa (default).
    tile_grid: u32,
    tile_overlap: f32,
}

impl LprPipeline {
    pub fn new(
        yolo_model_path: &str,
        ocr_model_path: &str,
        ocr_dict_path: &str,
    ) -> Result<Self, Box<dyn Error>> {
        let detector_input = crate::config::u32_var("PLATE_DETECTOR_INPUT", 640).clamp(320, 1280);
        let detector = YoloDetector::new(yolo_model_path, detector_input)?;
        let recognizer = PaddleOcr::new(ocr_model_path, ocr_dict_path)?;

        let tile_grid: u32 = crate::config::u32_var("PLATE_TILE_GRID", 1).clamp(1, 4);
        let tile_overlap: f32 =
            crate::config::f32_var("PLATE_TILE_OVERLAP", 0.15).clamp(0.0, 0.4);

        if tile_grid > 1 {
            tracing::info!(
                "[LPR] ROI tiling aktif: {}x{} (overlap {:.0}%)",
                tile_grid,
                tile_grid,
                tile_overlap * 100.0
            );
        }

        Ok(Self {
            detector,
            recognizer,
            tile_grid,
            tile_overlap,
        })
    }

    /// Deteksi pada seluruh `img`, atau per-tile (ROI tiling) bila diaktifkan.
    /// Semua bbox dikembalikan dalam koordinat `img`.
    fn detect_any(&mut self, img: &DynamicImage) -> Result<Vec<BoundingBox>, Box<dyn Error>> {
        if self.tile_grid <= 1 {
            return self.detector.detect(img);
        }

        let (width, height) = img.dimensions();
        let rects = detection::tile_rects(width, height, self.tile_grid, self.tile_overlap);

        let mut all = Vec::new();
        for (x1, y1, x2, y2) in rects {
            let tile = img.crop_imm(x1, y1, x2 - x1, y2 - y1);
            for mut bbox in self.detector.detect(&tile)? {
                bbox.x1 += x1 as f32;
                bbox.x2 += x1 as f32;
                bbox.y1 += y1 as f32;
                bbox.y2 += y1 as f32;
                all.push(bbox);
            }
        }

        let nms_iou = crate::config::f32_var("PLATE_NMS_IOU", 0.45).clamp(0.1, 0.9);
        Ok(detection::nms(all, nms_iou))
    }

    /// Deteksi plat dan siapkan crop OCR tanpa menjalankan OCR lokal.
    pub fn detect_plate_crops_from_rgb(
        &mut self,
        frame: &[u8],
        width: u32,
        height: u32,
        roi: Option<crate::models::Roi>,
    ) -> Result<Vec<(BoundingBox, DynamicImage)>, Box<dyn Error>> {
        let expected_len = (width as usize) * (height as usize) * 3;
        if frame.len() != expected_len {
            return Err("buffer length mismatch".into());
        }

        let img_buf: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_raw(width, height, frame.to_vec()).ok_or("failed to construct image buffer from raw frame")?;
        let img = DynamicImage::ImageRgb8(img_buf);
        let (offset_x, offset_y, img) = match roi {
            Some(roi) => {
                let (x, y, w, h) = roi.to_pixels(width, height);
                if w == 0 || h == 0 {
                    (0.0, 0.0, img)
                } else {
                    (x as f32, y as f32, img.crop_imm(x, y, w, h))
                }
            }
            None => (0.0, 0.0, img),
        };

        let mut crops = Vec::new();
        for raw_bbox in self.detect_any(&img)? {
            let bbox = BoundingBox {
                x1: raw_bbox.x1 + offset_x,
                y1: raw_bbox.y1 + offset_y,
                x2: raw_bbox.x2 + offset_x,
                y2: raw_bbox.y2 + offset_y,
                score: raw_bbox.score,
                class_id: raw_bbox.class_id,
            };
            if let Some(crop) = utils::prepare_ocr_crop(&img, &raw_bbox) {
                crops.push((bbox, crop));
            }
        }
        Ok(crops)
    }

    /// Mengembalikan kandidat plat + counter funnel engine (OCR/penolakan normalisasi).
    pub fn recognize_plate_from_rgb(
        &mut self,
        frame: &[u8],
        width: u32,
        height: u32,
        roi: Option<crate::models::Roi>,
    ) -> Result<(Vec<PlateCandidate>, crate::metrics::EngineCounters), Box<dyn Error>> {
        let expected_len = (width as usize) * (height as usize) * 3;
        if frame.len() != expected_len {
            return Err("buffer length mismatch".into());
        }

        let img_buf: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_raw(width, height, frame.to_vec())
                .ok_or("failed to construct image buffer from raw frame")?;

        let img = DynamicImage::ImageRgb8(img_buf);

        // Zoom digital: hanya area ROI yang dianalisis. Ini menaikkan piksel plat di
        // input 640 (crop jauh lebih padat) dan membuang gangguan di luar area.
        // Tidak menambah informasi baru: plat yang < ambang tetap tidak terbaca.
        let (offset_x, offset_y, img) = match roi {
            Some(roi) => {
                let (x, y, w, h) = roi.to_pixels(width, height);
                if w == 0 || h == 0 {
                    (0.0, 0.0, img)
                } else {
                    (x as f32, y as f32, img.crop_imm(x, y, w, h))
                }
            }
            None => (0.0, 0.0, img),
        };

        let bboxes = self.detect_any(&img)?;

        let mut results = Vec::new();
        let mut counters = crate::metrics::EngineCounters::default();

        for raw_bbox in &bboxes {
            // bbox dari gambar yang sudah di-crop -> kembalikan ke koordinat frame penuh
            let bbox = &BoundingBox {
                x1: raw_bbox.x1 + offset_x,
                y1: raw_bbox.y1 + offset_y,
                x2: raw_bbox.x2 + offset_x,
                y2: raw_bbox.y2 + offset_y,
                score: raw_bbox.score,
                class_id: raw_bbox.class_id,
            };
            if let Some(processed_crop) = utils::prepare_ocr_crop(&img, raw_bbox) {
                counters.ocr_attempted += 1;
                if let Ok((text, scores)) = self.recognizer.recognize(&processed_crop) {
                    counters.ocr_ok += 1;
                    let confidence = if scores.is_empty() {
                        0.0
                    } else {
                        scores.iter().sum::<f32>() / scores.len() as f32
                    };
                    match normalize_plate(&text) {
                        Some(cleaned) => {
                            results.push(PlateCandidate {
                                plate: cleaned,
                                raw: text.clone(),
                                raw_scores: scores.clone(),
                                confidence,
                                bbox: bbox.clone(),
                            });
                        }
                        None => {
                            counters.normalize_rejected += 1;
                            if counters.rejected_samples.len() < 5 {
                                counters.rejected_samples.push((text.clone(), confidence));
                            }
                            tracing::debug!("[LPR] OCR ditolak (bukan pola plat RI): {:?}", text)
                        }
                    }
                }
            }
        }

        Ok((results, counters))
    }
}
