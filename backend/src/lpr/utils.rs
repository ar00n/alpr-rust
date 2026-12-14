use image::{
    imageops::{resize, unsharpen, FilterType},
    DynamicImage, GenericImageView, ImageBuffer, Luma,
};
use ort::ep::{self, ExecutionProviderDispatch};

use crate::lpr::detection::BoundingBox;
use crate::lpr::plate;

/// Crop plat -> grayscale ternormalisasi, siap masuk OCR.
///
/// Polaritas dinormalisasi di sini supaya ketiga skema plat RI masuk ke model OCR
/// sebagai teks gelap di background terang:
///   hitam di atas kuning, hitam di atas putih, putih di atas hitam (di-invert).
pub fn prepare_ocr_crop(img: &DynamicImage, bbox: &BoundingBox) -> Option<DynamicImage> {
    let (orig_width, orig_height) = img.dimensions();
    let rx1 = (bbox.x1.round() as u32).clamp(0, orig_width.saturating_sub(1));
    let ry1 = (bbox.y1.round() as u32).clamp(0, orig_height.saturating_sub(1));
    let rx2 = (bbox.x2.round() as u32).clamp(0, orig_width.saturating_sub(1));
    let ry2 = (bbox.y2.round() as u32).clamp(0, orig_height.saturating_sub(1));

    // Padding kecil saja: plat RI punya border sendiri, padding besar menyeret
    // bemper/jalan masuk crop dan merusak rasio tinggi huruf.
    let padding = crate::config::u32_var("PLATE_CROP_PADDING", 3);
    let pad_x1 = rx1
        .saturating_sub(padding)
        .clamp(0, orig_width.saturating_sub(1));
    let pad_y1 = ry1
        .saturating_sub(padding)
        .clamp(0, orig_height.saturating_sub(1));
    let pad_x2 = (rx2 + padding).clamp(0, orig_width.saturating_sub(1));
    let pad_y2 = (ry2 + padding).clamp(0, orig_height.saturating_sub(1));

    let crop_width = pad_x2.saturating_sub(pad_x1);
    let crop_height = pad_y2.saturating_sub(pad_y1);

    if crop_width == 0 || crop_height == 0 {
        return None;
    }

    let cropped = img
        .crop_imm(pad_x1, pad_y1, crop_width, crop_height)
        .to_rgb8();
    let upscale = crate::config::u32_var("PLATE_CROP_UPSCALE", 3).clamp(1, 8);
    let upscaled = resize(
        &cropped,
        crop_width * upscale,
        crop_height * upscale,
        FilterType::Lanczos3,
    );

    let luma = DynamicImage::ImageRgb8(upscaled).to_luma8();
    let mut hist = [0u32; 256];
    for pixel in luma.pixels() {
        hist[pixel[0] as usize] += 1;
    }

    let lut = plate::luma_lut(&hist);
    let mapped: Vec<u8> = luma.pixels().map(|p| lut[p[0] as usize]).collect();
    let normalized =
        ImageBuffer::<Luma<u8>, Vec<u8>>::from_raw(luma.width(), luma.height(), mapped)?;

    let sharpen_sigma = crate::config::f32_var("PLATE_SHARPEN_SIGMA", 2.0);
    let sharpen_threshold = crate::config::i64_var("PLATE_SHARPEN_THRESHOLD", 20) as i32;
    let sharpened = unsharpen(&normalized, sharpen_sigma, sharpen_threshold);

    Some(DynamicImage::ImageRgb8(
        DynamicImage::ImageLuma8(sharpened).to_rgb8(),
    ))
}

pub fn get_onnx_providers() -> Vec<ExecutionProviderDispatch> {
    let mut providers = Vec::new();

    let enable_openvino = std::env::var("ENABLE_OPENVINO")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if enable_openvino {
        providers.push(ep::OpenVINO::default().build());
    }

    let enable_cuda = std::env::var("ENABLE_CUDA")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if enable_cuda {
        providers.push(ep::CUDA::default().build());
    }

    return providers;
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn plate_image(bg: [u8; 3], fg: [u8; 3]) -> DynamicImage {
        // Plat sintetis 120x40 dengan "karakter" bergaris vertikal.
        let mut img = RgbImage::from_pixel(120, 40, Rgb(bg));
        for x in 20..100u32 {
            for y in 10..30u32 {
                if (x / 8) % 2 == 0 {
                    img.put_pixel(x, y, Rgb(fg));
                }
            }
        }
        DynamicImage::ImageRgb8(img)
    }

    fn bbox() -> BoundingBox {
        BoundingBox {
            x1: 20.0,
            y1: 8.0,
            x2: 100.0,
            y2: 32.0,
            score: 0.9,
            class_id: 0,
        }
    }

    /// Setelah normalisasi, background plat harus selalu terang dan teks gelap,
    /// apa pun skema warnanya (hitam/kuning, hitam/putih, putih/hitam).
    fn assert_dark_text_on_light_bg(bg: [u8; 3], fg: [u8; 3]) {
        let out = prepare_ocr_crop(&plate_image(bg, fg), &bbox()).expect("crop harus jadi");
        let luma = out.to_luma8();
        let corner = luma.get_pixel(3, 3)[0];
        let darkest = luma.pixels().map(|p| p[0]).min().unwrap();
        assert!(
            corner > 180,
            "background plat harus terang setelah normalisasi, dapat {corner} (bg={bg:?})"
        );
        assert!(
            darkest < 80,
            "teks plat harus gelap setelah normalisasi, dapat {darkest} (fg={fg:?})"
        );
    }

    #[test]
    fn normalizes_black_plate_white_text() {
        assert_dark_text_on_light_bg([18, 18, 18], [240, 240, 240]);
    }

    #[test]
    fn normalizes_yellow_plate_black_text() {
        assert_dark_text_on_light_bg([250, 200, 0], [10, 10, 10]);
    }

    #[test]
    fn normalizes_white_plate_black_text() {
        assert_dark_text_on_light_bg([240, 240, 240], [15, 15, 15]);
    }
}
