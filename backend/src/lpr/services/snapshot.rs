use crate::models::VideoFrame;
use image::{DynamicImage, ImageBuffer, Rgb};
use std::fs;
use std::path::Path;
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};
use webp::Encoder;

pub async fn save(frame: &VideoFrame, plate: &str, snapshot_dir: &str) -> Option<String> {
    let width = frame.width;
    let height = frame.height;
    let buffer = frame.buffer.clone();
    let plate_string = plate.to_string();
    let snapshot_dir = snapshot_dir.to_string();

    tokio::task::spawn_blocking(move || {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis();

        let filepath = format!("{snapshot_dir}/{}_{}.webp", plate_string, timestamp);

        let map = buffer.map_readable().ok()?;
        let img_buf =
            ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(width, height, map.as_slice().to_vec())?;
        let dynamic_img = DynamicImage::ImageRgb8(img_buf);

        // Evidence harus cukup jelas untuk investigasi; default 70 (bisa diatur).
        // Live preview tetap memakai JPEG quality rendah di pipeline GStreamer.
        let quality = std::env::var("SNAPSHOT_QUALITY")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(70.0)
            .clamp(20.0, 95.0);

        let encoder = Encoder::from_image(&dynamic_img).ok()?;
        let encoded_webp = encoder.encode(quality);

        if let Err(e) = fs::write(&filepath, &*encoded_webp) {
            tracing::error!("[SNAPSHOT] gagal menulis {}: {}", filepath, e);
            return None;
        }

        Some(format!("{}_{}.webp", plate_string, timestamp))
    })
    .await
    .ok()
    .flatten()
}

/// Simpan crop plat (warna asli, upscale 3x, WebP kualitas tinggi) untuk verifikasi
/// manusia dan bahan dataset latih. Terpisah dari snapshot full-frame yang q5.
pub async fn save_crop(
    frame: &VideoFrame,
    bbox: (f32, f32, f32, f32),
    plate: &str,
    snapshot_dir: &str,
) -> Option<String> {
    let width = frame.width;
    let height = frame.height;
    let buffer = frame.buffer.clone();
    let plate_string = plate.to_string();
    let snapshot_dir = snapshot_dir.to_string();

    tokio::task::spawn_blocking(move || {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis();

        let (x1, y1, x2, y2) = bbox;
        let pad = crate::config::f32_var("SNAPSHOT_CROP_PADDING", 6.0);
        let cx1 = (x1 - pad).max(0.0).min(width.saturating_sub(1) as f32) as u32;
        let cy1 = (y1 - pad).max(0.0).min(height.saturating_sub(1) as f32) as u32;
        let cx2 = (x2 + pad).max(0.0).min(width.saturating_sub(1) as f32) as u32;
        let cy2 = (y2 + pad).max(0.0).min(height.saturating_sub(1) as f32) as u32;
        let cw = cx2.saturating_sub(cx1);
        let ch = cy2.saturating_sub(cy1);
        if cw == 0 || ch == 0 {
            return None;
        }

        let map = buffer.map_readable().ok()?;
        let img_buf = ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(
            width,
            height,
            map.as_slice().to_vec(),
        )?;
        let dynamic_img = DynamicImage::ImageRgb8(img_buf);

        let crop = dynamic_img
            .crop_imm(cx1, cy1, cw, ch)
            .resize(
                cw * crate::config::u32_var("SNAPSHOT_CROP_UPSCALE", 3).clamp(1, 8),
                ch * crate::config::u32_var("SNAPSHOT_CROP_UPSCALE", 3).clamp(1, 8),
                image::imageops::FilterType::Lanczos3,
            );

        let encoder = Encoder::from_image(&crop).ok()?;
        let crop_quality = crate::config::f32_var("SNAPSHOT_CROP_QUALITY", 85.0).clamp(20.0, 95.0);
        let encoded_webp = encoder.encode(crop_quality);

        let filename = format!("{}_{}_crop.webp", plate_string, timestamp);
        fs::write(format!("{snapshot_dir}/{filename}"), &*encoded_webp).ok()?;

        Some(filename)
    })
    .await
    .ok()
    .flatten()
}

/// Buat crop turunan Real-ESRGAN untuk review visual.
///
/// File crop asli tidak pernah ditimpa dan kegagalan sidecar tidak menggagalkan
/// penyimpanan event utama.
pub async fn upscale_crop(crop_path: Option<&str>, snapshot_dir: &str) -> Option<String> {
    if !crate::config::bool_var("UPSCALE_ENABLED", false) {
        return None;
    }
    upscale_crop_inner(crop_path, snapshot_dir).await
}

/// Buat ESRGAN atas permintaan operator, tanpa bergantung pada toggle otomatis.
pub async fn upscale_crop_on_demand(crop_path: Option<&str>, snapshot_dir: &str) -> Option<String> {
    upscale_crop_inner(crop_path, snapshot_dir).await
}

async fn upscale_crop_inner(crop_path: Option<&str>, snapshot_dir: &str) -> Option<String> {
    let crop_name = crop_path?;
    let source_name = Path::new(crop_name).file_name()?.to_str()?;
    let input = tokio::fs::read(Path::new(snapshot_dir).join(source_name))
        .await
        .ok()?;
    if input.is_empty() || input.len() > 8 * 1024 * 1024 {
        tracing::warn!("[UPSCALE] crop diabaikan karena ukuran tidak valid");
        return None;
    }

    let url = std::env::var("UPSCALE_URL")
        .unwrap_or_else(|_| "http://alpr-ocr:8000/upscale".to_string());
    let timeout_secs = crate::config::u64_var("UPSCALE_TIMEOUT_SECS", 30).clamp(1, 120);
    let response = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        reqwest::Client::new()
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "image/webp")
            .body(input)
            .send(),
    )
    .await
    .ok()?
    .ok()?;

    if !response.status().is_success() {
        tracing::debug!("[UPSCALE] sidecar mengembalikan {}", response.status());
        return None;
    }
    if response.content_length().unwrap_or(0) > 12 * 1024 * 1024 {
        tracing::warn!("[UPSCALE] respons sidecar terlalu besar");
        return None;
    }
    let output = response.bytes().await.ok()?;
    if output.is_empty() || output.len() > 12 * 1024 * 1024 {
        return None;
    }

    let stem = Path::new(source_name).file_stem()?.to_str()?;
    let enhanced_name = format!("{stem}_esrgan.webp");
    tokio::fs::write(Path::new(snapshot_dir).join(&enhanced_name), &output)
        .await
        .ok()?;
    Some(enhanced_name)
}

/// Buat crop turunan dengan perspective correction untuk review operator.
pub async fn rectify_crop_on_demand(
    crop_path: Option<&str>,
    snapshot_dir: &str,
    points: Option<&[[f32; 2]; 4]>,
) -> Option<String> {
    let crop_name = crop_path?;
    let source_name = Path::new(crop_name).file_name()?.to_str()?;
    let input = tokio::fs::read(Path::new(snapshot_dir).join(source_name)).await.ok()?;
    if input.is_empty() || input.len() > 8 * 1024 * 1024 {
        return None;
    }

    let url = std::env::var("RECTIFY_URL")
        .unwrap_or_else(|_| "http://alpr-ocr:8000/rectify".to_string());
    let client = reqwest::Client::new();
    let mut request = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "image/webp")
        .body(input);
    if let Some(points) = points {
        request = request.header("x-rectify-points", serde_json::to_string(points).ok()?);
    }
    let response = tokio::time::timeout(Duration::from_secs(15), request.send())
    .await
    .ok()?
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let output = response.bytes().await.ok()?;
    if output.is_empty() || output.len() > 8 * 1024 * 1024 {
        return None;
    }

    let stem = Path::new(source_name).file_stem()?.to_str()?;
    let filename = format!("{stem}_rectified.webp");
    tokio::fs::write(Path::new(snapshot_dir).join(&filename), &output)
        .await
        .ok()?;
    Some(filename)
}

/// Hapus file tertua sampai batas ukuran terpenuhi, kecuali `protected`
/// (snapshot/crop milik deteksi terverifikasi yang masih dibutuhkan untuk dataset).
pub async fn trim_protecting(snapshot_dir: &str, max_mb: u64, protected: Vec<String>) {
    if max_mb == 0 {
        return; // Guard to avoid wiping out the whole directory if set to 0.
    }

    let snapshot_dir = snapshot_dir.to_string();

    tokio::task::spawn_blocking(move || {
        let limit_bytes = max_mb * 1024 * 1024;
        let Ok(entries) = fs::read_dir(&snapshot_dir) else {
            return;
        };

        let mut files = Vec::new();
        let mut total_size = 0;

        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let size = meta.len();
                    total_size += size;

                    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    files.push((entry.path(), size, modified));
                }
            }
        }

        if total_size <= limit_bytes {
            return;
        }

        files.sort_unstable_by_key(|&(_, _, modified)| modified);

        for (path, size, _) in files {
            if total_size <= limit_bytes {
                break;
            }
            let keep = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| protected.iter().any(|p| p == name))
                .unwrap_or(false);
            if keep {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                total_size = total_size.saturating_sub(size);
            }
        }
    })
    .await
    .ok();
}
