use fast_image_resize as fr;
use image::{DynamicImage, GenericImageView, Rgb, RgbImage};
use ndarray::{Array, Axis, Ix3};
use ort::{
    inputs,
    session::{builder::GraphOptimizationLevel, Session},
    sys::OrtLoggingLevel,
    value::Tensor,
};
use std::error::Error;

use crate::lpr::utils::get_onnx_providers;

#[derive(Debug, Clone)]
pub struct BoundingBox {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
    pub class_id: usize,
}

/// Kotak (x, y, w, h) untuk tiap tile pada grid N×N dengan overlap (fraksi).
/// Dipakai oleh pipeline Rust maupun jalur FastALPR.
pub fn tile_rects(width: u32, height: u32, grid: u32, overlap: f32) -> Vec<(u32, u32, u32, u32)> {
    if grid <= 1 || width < 64 || height < 64 {
        return vec![(0, 0, width, height)];
    }

    let grid = grid.min(4);
    let tw = width as f32 / grid as f32;
    let th = height as f32 / grid as f32;
    let ov_x = tw * overlap.clamp(0.0, 0.4);
    let ov_y = th * overlap.clamp(0.0, 0.4);

    let mut rects = Vec::with_capacity((grid * grid) as usize);
    for gy in 0..grid {
        for gx in 0..grid {
            let x1 = ((gx as f32 * tw) - ov_x).max(0.0) as u32;
            let y1 = ((gy as f32 * th) - ov_y).max(0.0) as u32;
            let x2 = (((gx + 1) as f32 * tw) + ov_x).min(width as f32) as u32;
            let y2 = (((gy + 1) as f32 * th) + ov_y).min(height as f32) as u32;
            if x2 > x1 && y2 > y1 {
                rects.push((x1, y1, x2, y2));
            }
        }
    }
    rects
}

pub fn iou(a: &BoundingBox, b: &BoundingBox) -> f32 {
    let x1 = a.x1.max(b.x1);
    let y1 = a.y1.max(b.y1);
    let x2 = a.x2.min(b.x2);
    let y2 = a.y2.min(b.y2);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let area_a = (a.x2 - a.x1).max(0.0) * (a.y2 - a.y1).max(0.0);
    let area_b = (b.x2 - b.x1).max(0.0) * (b.y2 - b.y1).max(0.0);
    let union = area_a + area_b - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Non-maximum suppression untuk menggabungkan hasil dari beberapa tile.
pub fn nms(mut boxes: Vec<BoundingBox>, threshold: f32) -> Vec<BoundingBox> {
    boxes.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    let mut keep: Vec<BoundingBox> = Vec::new();
    for candidate in boxes {
        if keep
            .iter()
            .all(|k| k.class_id != candidate.class_id || iou(&candidate, k) <= threshold)
        {
            keep.push(candidate);
        }
    }
    keep
}

pub struct YoloDetector {
    session: Session,
    input_size: u32,
}

impl YoloDetector {
    pub fn new(model_path: &str, input_size: u32) -> Result<Self, Box<dyn Error>> {
        let session = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::All)?
            .with_execution_providers(get_onnx_providers())?
            .with_log_verbosity(OrtLoggingLevel::ORT_LOGGING_LEVEL_WARNING as i32)?
            .commit_from_file(model_path)?;
        Ok(Self {
            session,
            input_size,
        })
    }

    pub fn detect(&mut self, img: &DynamicImage) -> Result<Vec<BoundingBox>, Box<dyn Error>> {
        let (orig_width, orig_height) = img.dimensions();
        let rgb_img = img.to_rgb8(); // YOLO requires RGB

        let scale = (self.input_size as f32 / orig_width as f32)
            .min(self.input_size as f32 / orig_height as f32);
        let new_w = (orig_width as f32 * scale).round() as u32;
        let new_h = (orig_height as f32 * scale).round() as u32;
        let pad_w = (self.input_size - new_w) / 2;
        let pad_h = (self.input_size - new_h) / 2;

        let src_image = fr::images::Image::from_vec_u8(
            orig_width,
            orig_height,
            rgb_img.into_raw(),
            fr::PixelType::U8x3,
        )
        .map_err(|_| "Failed to create source image")?;

        let mut dst_image = fr::images::Image::new(new_w, new_h, fr::PixelType::U8x3);

        let mut resizer = fr::Resizer::new();
        resizer
            .resize(&src_image, &mut dst_image, &fr::ResizeOptions::default())
            .map_err(|_| "Resize failed")?;

        let pad_value = crate::config::u32_var("PLATE_DETECTOR_PAD", 114).min(255) as u8;
        let mut padded_img =
            RgbImage::from_pixel(self.input_size, self.input_size, Rgb([pad_value; 3]));
        let resized_bytes = dst_image.buffer();
        let padded_bytes = padded_img.as_mut();

        for y in 0..new_h {
            let src_offset = (y * new_w * 3) as usize;
            let dst_offset = ((y + pad_h) * self.input_size * 3 + pad_w * 3) as usize;
            let row_bytes = (new_w * 3) as usize;

            padded_bytes[dst_offset..dst_offset + row_bytes]
                .copy_from_slice(&resized_bytes[src_offset..src_offset + row_bytes]);
        }

        let img_data = padded_img.into_raw();
        let chw_array = Array::from_shape_vec(
            (self.input_size as usize, self.input_size as usize, 3),
            img_data,
        )?
        .permuted_axes([2, 0, 1]);

        let input_tensor = chw_array.mapv(|p| p as f32 / 255.0).insert_axis(Axis(0));

        let mut raw_boxes = Vec::new();
        // Default 0.45: plat RI (terutama truk, kecil di frame) sering < 0.8, tapi
        // masih terverifikasi validasi format setelah OCR. Bisa diturunkan lewat env
        // untuk kamera dengan plat kecil (risiko false positive naik — pakai ROI ketat).
        let confidence_threshold: f32 =
            crate::config::f32_var("PLATE_DETECTOR_CONF", 0.45).clamp(0.05, 0.95);
        let iou_threshold = crate::config::f32_var("PLATE_NMS_IOU", 0.45).clamp(0.1, 0.9);

        {
            let outputs = self
                .session
                .run(inputs!["images" => Tensor::from_array(input_tensor)?])?;
            let output_view = outputs["output0"]
                .try_extract_array::<f32>()?
                .into_dimensionality::<Ix3>()?;

            let max_det = output_view.shape()[1];
            let num_elements = output_view.shape()[2];

            for i in 0..max_det {
                if num_elements < 6 {
                    continue;
                }

                let score = output_view[[0, i, 4]];
                let class_id = output_view[[0, i, 5]] as usize;

                if score > confidence_threshold && class_id == 0 {
                    let x1 = output_view[[0, i, 0]];
                    let y1 = output_view[[0, i, 1]];
                    let x2 = output_view[[0, i, 2]];
                    let y2 = output_view[[0, i, 3]];

                    let orig_x1 = ((x1 - pad_w as f32) / scale)
                        .max(0.0)
                        .min(orig_width as f32);
                    let orig_y1 = ((y1 - pad_h as f32) / scale)
                        .max(0.0)
                        .min(orig_height as f32);
                    let orig_x2 = ((x2 - pad_w as f32) / scale)
                        .max(0.0)
                        .min(orig_width as f32);
                    let orig_y2 = ((y2 - pad_h as f32) / scale)
                        .max(0.0)
                        .min(orig_height as f32);

                    raw_boxes.push(BoundingBox {
                        x1: orig_x1,
                        y1: orig_y1,
                        x2: orig_x2,
                        y2: orig_y2,
                        score,
                        class_id,
                    });
                }
            }
        }

        Ok(self.apply_nms(raw_boxes, iou_threshold))
    }

    fn apply_nms(&self, mut boxes: Vec<BoundingBox>, iou_threshold: f32) -> Vec<BoundingBox> {
        boxes.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
        let mut keep: Vec<BoundingBox> = Vec::new();

        for current_box in boxes {
            let mut discard = false;
            for kept_box in &keep {
                if kept_box.class_id == current_box.class_id
                    && self.calculate_iou(&current_box, kept_box) > iou_threshold
                {
                    discard = true;
                    break;
                }
            }
            if !discard {
                keep.push(current_box);
            }
        }
        keep
    }

    fn calculate_iou(&self, box1: &BoundingBox, box2: &BoundingBox) -> f32 {
        let x1 = box1.x1.max(box2.x1);
        let y1 = box1.y1.max(box2.y1);
        let x2 = box1.x2.min(box2.x2);
        let y2 = box1.y2.min(box2.y2);

        let intersection = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
        let area1 = (box1.x2 - box1.x1) * (box1.y2 - box1.y1);
        let area2 = (box2.x2 - box2.x1) * (box2.y2 - box2.y1);

        if area1 + area2 - intersection == 0.0 {
            return 0.0;
        }
        intersection / (area1 + area2 - intersection)
    }
}

#[cfg(test)]
mod tiling_tests {
    use super::*;

    fn bbox(x1: f32, y1: f32, x2: f32, y2: f32, score: f32) -> BoundingBox {
        BoundingBox { x1, y1, x2, y2, score, class_id: 0 }
    }

    #[test]
    fn grid_1_returns_full_frame() {
        assert_eq!(tile_rects(1920, 1080, 1, 0.15), vec![(0, 0, 1920, 1080)]);
    }

    #[test]
    fn grid_2_covers_whole_area_with_overlap() {
        let rects = tile_rects(1920, 1080, 2, 0.15);
        assert_eq!(rects.len(), 4);
        // tile pertama & terakhir tetap dalam batas frame
        assert_eq!(rects[0].0, 0);
        assert_eq!(rects[0].1, 0);
        assert_eq!(rects.last().unwrap().2, 1920);
        assert_eq!(rects.last().unwrap().3, 1080);
        // ukuran tile lebih besar dari setengah karena overlap
        assert!(rects[0].2 > 960);
    }

    #[test]
    fn nms_merges_duplicate_detections_from_adjacent_tiles() {
        let boxes = vec![
            bbox(100.0, 100.0, 180.0, 120.0, 0.8),
            bbox(104.0, 101.0, 182.0, 121.0, 0.7), // duplikat tile sebelah
            bbox(500.0, 300.0, 580.0, 320.0, 0.6), // objek lain
        ];
        let merged = nms(boxes, 0.45);
        assert_eq!(merged.len(), 2);
        assert!((merged[0].score - 0.8).abs() < 1e-6);
    }
}
