//! Klien untuk sidecar FastALPR (Python, ONNX) yang dipilih lewat `LPR_ENGINE=fastalpr`.
//!
//! Backend mengirim satu frame (sudah dipotong ROI) sebagai JPEG, lalu menerima
//! daftar plat. Normalisasi format Indonesia tetap dilakukan di sini.

use std::time::Duration;

use serde::Deserialize;

use crate::lpr::detection::BoundingBox;
use crate::lpr::pipeline::PlateCandidate;
use crate::models::Roi;

#[derive(Deserialize)]
struct DetectResponse {
    plates: Vec<DetectedPlate>,
}

#[derive(Deserialize)]
struct RecognizeResponse {
    text: String,
    confidence: f32,
    #[serde(default)]
    char_confidence: Vec<f32>,
}

#[derive(Deserialize)]
struct DetectedPlate {
    text: String,
    confidence: f32,
    #[serde(default)]
    detection: f32,
    bbox: [f32; 4],
}

pub struct FastAlprClient {
    url: String,
    client: reqwest::Client,
}

impl FastAlprClient {
    pub fn new(url: String) -> Self {
        Self {
            url,
            client: reqwest::Client::new(),
        }
    }

    pub async fn recognize(&self, jpeg: Vec<u8>) -> Result<Option<PlateCandidate>, String> {
        let raw = self
            .client
            .post(format!("{}/recognize", self.url.trim_end_matches('/')))
            .header("content-type", "image/jpeg")
            .timeout(Duration::from_secs(5))
            .body(jpeg)
            .send()
            .await
            .map_err(|e| format!("sidecar: {e}"))?
            .error_for_status()
            .map_err(|e| format!("sidecar status: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("sidecar body: {e}"))?;

        let response: RecognizeResponse =
            serde_json::from_slice(&raw).map_err(|e| format!("sidecar json: {e}"))?;
        if response.text.trim().is_empty() {
            return Ok(None);
        }

        let Some(normalized) = crate::lpr::plate::normalize_plate(&response.text) else {
            return Ok(None);
        };
        let raw_scores = if response.char_confidence.len() == response.text.chars().count() {
            response.char_confidence.clone()
        } else {
            vec![response.confidence; response.text.chars().count()]
        };

        Ok(Some(PlateCandidate {
            plate: normalized,
            raw_scores,
            raw: response.text,
            confidence: response.confidence,
            bbox: BoundingBox {
                x1: 0.0,
                y1: 0.0,
                x2: 0.0,
                y2: 0.0,
                score: response.confidence,
                class_id: 0,
            },
        }))
    }

    /// `offset` = posisi crop ROI di frame penuh, supaya bbox bisa dikembalikan.
    pub async fn detect(
        &self,
        jpeg: Vec<u8>,
        offset: (f32, f32),
    ) -> Result<(Vec<PlateCandidate>, crate::metrics::EngineCounters), String> {
        let raw = self
            .client
            .post(format!("{}/detect", self.url.trim_end_matches('/')))
            .header("content-type", "image/jpeg")
            .timeout(Duration::from_secs(5))
            .body(jpeg)
            .send()
            .await
            .map_err(|e| format!("sidecar: {e}"))?
            .error_for_status()
            .map_err(|e| format!("sidecar status: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("sidecar body: {e}"))?;

        let response: DetectResponse =
            serde_json::from_slice(&raw).map_err(|e| format!("sidecar json: {e}"))?;

        let (ox, oy) = offset;
        let mut out = Vec::new();
        let mut counters = crate::metrics::EngineCounters::default();

        for plate in response.plates {
            counters.ocr_attempted += 1;
            // Teks dari sidecar masih mentah; hanya yang berbentuk plat RI dipakai.
            let Some(normalized) = crate::lpr::plate::normalize_plate(&plate.text) else {
                counters.normalize_rejected += 1;
                if counters.rejected_samples.len() < 5 {
                    counters.rejected_samples.push((plate.text.clone(), plate.confidence));
                }
                tracing::debug!("[FASTALPR] ditolak (bukan plat RI): {:?}", plate.text);
                continue;
            };
            counters.ocr_ok += 1;

            let score = if plate.confidence > 0.0 {
                plate.confidence
            } else {
                plate.detection
            };

            out.push(PlateCandidate {
                plate: normalized,
                raw_scores: vec![score; plate.text.chars().count()],
                raw: plate.text,
                confidence: score,
                bbox: BoundingBox {
                    x1: plate.bbox[0] + ox,
                    y1: plate.bbox[1] + oy,
                    x2: plate.bbox[2] + ox,
                    y2: plate.bbox[3] + oy,
                    score: plate.detection,
                    class_id: 0,
                },
            });
        }

        Ok((out, counters))
    }
}

pub fn image_to_jpeg(image: &image::DynamicImage, quality: u8) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality);
    encoder.encode_image(image).ok()?;
    Some(jpeg)
}

/// Frame RGB -> daftar JPEG per tile (ROI dulu, lalu grid tile di dalamnya).
/// Dipakai jalur FastALPR saat `PLATE_TILE_GRID > 1`.
pub fn tile_jpegs(
    frame: &[u8],
    width: u32,
    height: u32,
    roi: Option<Roi>,
    quality: u8,
    grid: u32,
    overlap: f32,
) -> Vec<(Vec<u8>, (f32, f32))> {
    let Some(img) = image::RgbImage::from_raw(width, height, frame.to_vec()) else {
        return Vec::new();
    };
    let dynamic = image::DynamicImage::ImageRgb8(img);

    let (roi_img, roi_offset) = match roi {
        Some(roi) => {
            let (x, y, w, h) = roi.to_pixels(width, height);
            if w == 0 || h == 0 {
                (dynamic, (0.0, 0.0))
            } else {
                (dynamic.crop_imm(x, y, w, h), (x as f32, y as f32))
            }
        }
        None => (dynamic, (0.0, 0.0)),
    };

    let (w, h) = (roi_img.width(), roi_img.height());
    let mut out = Vec::new();
    for (x1, y1, x2, y2) in crate::lpr::detection::tile_rects(w, h, grid, overlap) {
        let tile = roi_img.crop_imm(x1, y1, x2 - x1, y2 - y1);
        let mut jpeg = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality);
        if encoder.encode_image(&tile).is_ok() {
            out.push((jpeg, (roi_offset.0 + x1 as f32, roi_offset.1 + y1 as f32)));
        }
    }
    out
}

/// Frame RGB mentah -> JPEG (dipotong ROI bila ada). Mengembalikan juga offset crop.
pub fn frame_to_jpeg(
    frame: &[u8],
    width: u32,
    height: u32,
    roi: Option<Roi>,
    quality: u8,
) -> Option<(Vec<u8>, (f32, f32))> {
    let img = image::RgbImage::from_raw(width, height, frame.to_vec())?;
    let dynamic = image::DynamicImage::ImageRgb8(img);

    let (dynamic, offset) = match roi {
        Some(roi) => {
            let (x, y, w, h) = roi.to_pixels(width, height);
            if w == 0 || h == 0 {
                (dynamic, (0.0, 0.0))
            } else {
                (dynamic.crop_imm(x, y, w, h), (x as f32, y as f32))
            }
        }
        None => (dynamic, (0.0, 0.0)),
    };

    let mut jpeg = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality);
    encoder.encode_image(&dynamic).ok()?;

    Some((jpeg, offset))
}
