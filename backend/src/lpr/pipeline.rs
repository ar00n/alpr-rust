use std::error::Error;

use image::{DynamicImage, ImageBuffer, Rgb};

use crate::lpr::detection::{BoundingBox, YoloDetector};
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
}

impl LprPipeline {
    pub fn new(
        yolo_model_path: &str,
        ocr_model_path: &str,
        ocr_dict_path: &str,
    ) -> Result<Self, Box<dyn Error>> {
        let detector = YoloDetector::new(yolo_model_path, 640)?;
        let recognizer = PaddleOcr::new(ocr_model_path, ocr_dict_path)?;
        Ok(Self {
            detector,
            recognizer,
        })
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

        let bboxes = self.detector.detect(&img)?;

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
                            tracing::debug!("[LPR] OCR ditolak (bukan pola plat RI): {:?}", text)
                        }
                    }
                }
            }
        }

        Ok((results, counters))
    }
}
