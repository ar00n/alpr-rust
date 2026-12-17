use crate::models::{PlateEvent, PlateRead};
use sqlx::{Pool, Sqlite};

pub async fn log_read(
    event: &PlateEvent,
    snapshot_path: Option<String>,
    crop_path: Option<String>,
    enhanced_crop_path: Option<String>,
    db: &Pool<Sqlite>,
) -> Option<PlateRead> {
    let result = sqlx::query_as::<_, PlateRead>(
        r#"
        INSERT INTO plate_reads
            (plate, confidence, snapshot_image, camera_id, plate_raw, plate_crop, plate_crop_enhanced, raw_scores, was_allowed,
             captured_at, processed_at, created_at, processing_latency_ms, queue_latency_ms,
             engine, ocr_model, bbox, detection_status)
        WITH input(plate, confidence, snapshot_image, camera_id, plate_raw, plate_crop, plate_crop_enhanced, raw_scores,
                   captured_at, processed_at, created_at, processing_latency_ms, queue_latency_ms,
                   engine, ocr_model, bbox, detection_status) AS (
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        )
        SELECT 
            plate, 
            confidence, 
            snapshot_image,
            camera_id,
            plate_raw,
            plate_crop,
            plate_crop_enhanced,
            raw_scores,
            EXISTS (
                SELECT 1 
                FROM allow_list 
                WHERE allow_list.plate = input.plate 
                AND enabled = 1
                AND (expiry_date IS NULL OR expiry_date > CURRENT_TIMESTAMP)
            ) AS was_allowed,
            captured_at,
            processed_at,
            created_at,
            processing_latency_ms,
            queue_latency_ms,
            engine,
            ocr_model,
            bbox,
            detection_status
        FROM input
        RETURNING id, plate, confidence, snapshot_image, timestamp, was_allowed, camera_id,
                  plate_raw, plate_crop, plate_crop_enhanced, is_correct, corrected_plate, verification_status, verified_at, raw_scores,
                  detection_status, captured_at, processed_at, created_at,
                  processing_latency_ms, queue_latency_ms, engine, ocr_model, bbox, source_timestamp;
        "#,
    )
    .bind(&event.plate)
    .bind(event.confidence as f64)
    .bind(snapshot_path)
    .bind(event.camera_id)
    .bind(&event.raw_text)
    .bind(crop_path)
    .bind(enhanced_crop_path)
    .bind(serde_json::to_string(&event.raw_scores).unwrap_or_else(|_| "[]".to_string()))
    .bind(event.captured_at.to_rfc3339())
    .bind(event.processed_at.to_rfc3339())
    .bind(chrono::Utc::now().to_rfc3339())
    .bind(event.processing_latency_ms as i64)
    .bind(event.queue_latency_ms as i64)
    .bind(&event.engine)
    .bind(&event.ocr_model)
    .bind(format!(
        "{},{},{},{}",
        event.bbox.0, event.bbox.1, event.bbox.2, event.bbox.3
    ))
    .bind(&event.detection_status)
    .fetch_one(db)
    .await;

    match result {
        Ok(read) => {
            tracing::debug!(
                "[DB] Logged plate to history: {} (ID: {:?})",
                read.plate,
                read.id
            );
            Some(read)
        }
        Err(e) => {
            tracing::error!("[DB] Failed to insert plate read: {:?}", e);
            None
        }
    }
}

pub async fn check_whitelist(plate: &str, db: &Pool<Sqlite>) -> bool {
    let result = sqlx::query_scalar!(
        r#"
        SELECT 1 FROM allow_list 
        WHERE plate = ?
            AND enabled = 1
            AND (expiry_date IS NULL OR expiry_date > CURRENT_TIMESTAMP)
        "#,
        plate
    )
    .fetch_optional(db)
    .await;

    let is_allowed = result.unwrap_or(None).is_some();
    tracing::debug!("[ACCESS] Plate {} whitelist status: {}", plate, is_allowed);
    is_allowed
}

/// Nama file yang dilindungi dari pembersihan (deteksi terverifikasi = dataset).
pub async fn protected_files(db: &Pool<Sqlite>) -> Vec<String> {
    let rows: Vec<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT plate_crop, plate_crop_enhanced, snapshot_image FROM plate_reads          WHERE detection_status IN ('VERIFIED', 'CORRECTED')",
    )
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.into_iter()
        .flat_map(|(crop, enhanced, snapshot)| [crop, enhanced, snapshot])
        .flatten()
        .collect()
}

pub async fn trim_history(days: u64, db: &Pool<Sqlite>, snapshot_dir: &str) {
    if days == 0 {
        return;
    }

    // Retensi hanya untuk deteksi yang belum diverifikasi. VERIFIED/CORRECTED
    // adalah dataset bukti — tidak boleh ikut terhapus.
    let modifier = format!("-{days} days");
    let result: Result<Vec<(Option<String>, Option<String>, Option<String>)>, _> = sqlx::query_as(
        r#"
        DELETE FROM plate_reads
        WHERE timestamp < datetime('now', ?1)
          AND detection_status IN ('CONFIRMED', 'UNCONFIRMED')
            RETURNING snapshot_image, plate_crop, plate_crop_enhanced
        "#,
    )
    .bind(modifier)
    .fetch_all(db)
    .await;

    match result {
        Ok(deleted_rows) => {
            if !deleted_rows.is_empty() {
                tracing::debug!(
                    "[DB] Trimmed {} old plate read(s) from history.",
                    deleted_rows.len()
                );
                for (snapshot, crop, enhanced) in deleted_rows {
                    for name in [snapshot, crop, enhanced].into_iter().flatten() {
                        let filepath = format!("{snapshot_dir}/{name}");
                        if let Err(e) = tokio::fs::remove_file(&filepath).await {
                            tracing::debug!(
                                "[DB] snapshot lama tidak terhapus {}: {}",
                                filepath,
                                e
                            );
                        }
                    }
                }
            }
        }
        Err(e) => {
            tracing::error!("[DB] Failed to trim history: {:?}", e);
        }
    }
}

/// Retensi khusus kandidat UNCONFIRMED (jam). Dipakai saat mode monitoring aktif.
pub async fn trim_unconfirmed(hours: u64, db: &Pool<Sqlite>, snapshot_dir: &str) {
    if hours == 0 {
        return;
    }

    let modifier = format!("-{hours} hours");
    let result: Result<Vec<(Option<String>, Option<String>, Option<String>)>, _> = sqlx::query_as(
        r#"
        DELETE FROM plate_reads
        WHERE detection_status = 'UNCONFIRMED'
          AND timestamp < datetime('now', ?1)
            RETURNING snapshot_image, plate_crop, plate_crop_enhanced
        "#,
    )
    .bind(modifier)
    .fetch_all(db)
    .await;

    match result {
        Ok(rows) => {
            for (snapshot, crop, enhanced) in rows {
                for name in [snapshot, crop, enhanced].into_iter().flatten() {
                    let _ = tokio::fs::remove_file(format!("{snapshot_dir}/{name}")).await;
                }
            }
        }
        Err(e) => tracing::error!("[DB] Failed to trim unconfirmed: {:?}", e),
    }
}
