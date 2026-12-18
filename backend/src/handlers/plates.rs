use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    error::{AppError, AppErrorResponse},
    lpr::fastalpr::FastAlprClient,
    models::{PlateRead, User, VerificationStatus, VerifyPlatePayload},
    state::AppState,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DerivedImageResponse {
    pub filename: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DerivedImagePayload {
    pub points: Option<[[f32; 2]; 4]>,
}

#[utoipa::path(
    post,
    path = "/api/history/{id}/enhance/{mode}",
    params(
        ("id" = i64, Path, description = "History ID"),
        ("mode" = String, Path, description = "gray, rectify, atau esrgan")
    ),
    responses(
        (status = 200, description = "Derived image generated", body = DerivedImageResponse),
        (status = 400, description = "Invalid mode or image", body = AppErrorResponse),
        (status = 404, description = "History/crop not found", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "History"
)]
pub async fn enhance_history_image(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path((id, mode)): Path<(i64, String)>,
    Json(payload): Json<DerivedImagePayload>,
) -> Result<Json<DerivedImageResponse>, AppError> {
    let crop: Option<String> = sqlx::query_scalar("SELECT plate_crop FROM plate_reads WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
        .flatten();
    let crop = crop.ok_or_else(|| AppError::not_found("Crop plat tidak ditemukan"))?;
    let safe = crate::validation::validate_snapshot_filename(&crop)
        .map_err(AppError::bad_request)?;

    let filename = match mode.trim().to_ascii_lowercase().as_str() {
        "esrgan" => crate::lpr::services::snapshot::upscale_crop_on_demand(
            Some(safe),
            &state.snapshot_dir,
        )
        .await
        .ok_or_else(|| AppError::bad_request("Gagal membuat gambar ESRGAN"))?,
        "rectify" => crate::lpr::services::snapshot::rectify_crop_on_demand(
            Some(safe),
            &state.snapshot_dir,
            payload.points.as_ref(),
        )
        .await
        .ok_or_else(|| AppError::bad_request("Sudut plat tidak cukup jelas untuk diluruskan"))?,
        "gray" => {
            let (filename, encoded) = {
                let input = tokio::fs::read(PathBuf::from(&state.snapshot_dir).join(safe))
                    .await
                    .map_err(|_| AppError::not_found("File crop tidak ditemukan"))?;
                let image = image::load_from_memory(&input)
                    .map_err(|_| AppError::bad_request("Crop bukan gambar yang valid"))?;
                let gray = image::DynamicImage::ImageLuma8(image.to_luma8()).to_rgb8();
                let gray = image::DynamicImage::ImageRgb8(gray);
                let encoded = webp::Encoder::from_image(&gray)
                    .map_err(|_| AppError::bad_request("Gagal encode gambar gray"))?
                    .encode(88.0)
                    .to_vec();
                let stem = std::path::Path::new(safe)
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .ok_or_else(|| AppError::bad_request("Nama crop tidak valid"))?;
                (format!("{stem}_gray.webp"), encoded)
            };
            tokio::fs::write(PathBuf::from(&state.snapshot_dir).join(&filename), &*encoded)
                .await
                .map_err(|e| AppError::internal(e.to_string()))?;
            filename
        }
        _ => return Err(AppError::bad_request("Mode harus gray, rectify, atau esrgan")),
    };

    Ok(Json(DerivedImageResponse { filename }))
}


#[derive(Debug, Deserialize, IntoParams, ToSchema)]
#[into_params(parameter_in = Query)]
pub struct PaginationParams {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    pub plate: Option<String>,
    /// Filter kamera.
    pub camera_id: Option<i64>,
    /// Tanggal awal (YYYY-MM-DD), inklusif.
    pub from: Option<String>,
    /// Tanggal akhir (YYYY-MM-DD), inklusif.
    pub to: Option<String>,
    /// Filter status: unverified | verified | corrected | uncertain | unverifiable ('?').
    pub status: Option<String>,
    /// Hanya yang confidence-nya di bawah nilai ini (0..1, mis. 0.8 = <80%).
    pub max_confidence: Option<f32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedHistoryResponse {
    pub items: Vec<PlateRead>,
    pub page: u64,
    pub per_page: u64,
    pub total: i64,
    pub total_pages: u64,
}

#[utoipa::path(
    get,
    path = "/api/history",
    params(
        PaginationParams
    ),
    responses(
        (status = 200, description = "Paginated list of plate reads", body = PaginatedHistoryResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "History"
)]
pub async fn get_history_handler(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Query(params): Query<PaginationParams>,
) -> Result<Json<PaginatedHistoryResponse>, AppError> {
    let page = params.page.unwrap_or(1).max(1);
    let per_page = params.per_page.unwrap_or(50).clamp(1, 100);

    let offset = (page - 1)
        .checked_mul(per_page)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or_else(|| AppError::bad_request("Pagination range is too large"))?;
    let limit = per_page as i64;

    let search_pattern = params.plate.as_ref().map(|p| format!("%{p}%"));
    let from = params
        .from
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let to = params
        .to
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let status = params
        .status
        .as_deref()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| {
            matches!(
                v.as_str(),
                "unverified" | "verified" | "corrected" | "uncertain" | "unverifiable"
            )
        });
    // Terima 0..1 atau persen (mis. 80 -> 0.8); nilai <= 0 diabaikan.
    let max_conf = params
        .max_confidence
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| if v > 1.0 { v / 100.0 } else { v })
        .map(|v| v.min(1.0));

    let total: i64 = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM plate_reads
        WHERE (?1 IS NULL OR plate LIKE ?1 OR corrected_plate LIKE ?1)
          AND (?2 IS NULL OR camera_id = ?2)
          AND (?3 IS NULL OR date(timestamp) >= date(?3))
          AND (?4 IS NULL OR date(timestamp) <= date(?4))
          AND (?5 IS NULL OR (
                (?5 = 'unverified' AND is_correct IS NULL AND COALESCE(verification_status, '') <> 'UNVERIFIABLE')
             OR (?5 = 'unverifiable' AND verification_status = 'UNVERIFIABLE')
             OR (?5 = 'verified' AND (verification_status = 'VERIFIED' OR (verification_status IS NULL AND is_correct = 1)))
             OR (?5 = 'corrected' AND (verification_status = 'CORRECTED' OR (verification_status IS NULL AND is_correct = 0 AND COALESCE(corrected_plate, '') NOT LIKE '%?%')))
             OR (?5 = 'uncertain' AND (COALESCE(corrected_plate, '') LIKE '%?%' OR (verification_status IS NULL AND is_correct IS NULL AND (COALESCE(plate, '') LIKE '%?%' OR detection_status = 'UNCERTAIN'))))
          ))
          AND (?6 IS NULL OR confidence < ?6)
        "#,
    )
    .bind(&search_pattern)
    .bind(params.camera_id)
    .bind(from)
    .bind(to)
    .bind(&status)
    .bind(max_conf)
    .fetch_one(&state.db)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load history count: {e}")))?;

    let reads = sqlx::query_as::<_, PlateRead>(
        r#"
        SELECT 
            id, 
            plate, 
            confidence, 
            snapshot_image, 
            timestamp, 
            was_allowed,
            camera_id,
            plate_raw,
            plate_crop,
            plate_crop_enhanced,
            is_correct,
            corrected_plate,
            verification_status,
            verified_at,
            raw_scores,
            detection_status,
            captured_at,
            processed_at,
            created_at,
            processing_latency_ms,
            queue_latency_ms,
            engine,
            ocr_model,
            bbox,
            source_timestamp
        FROM plate_reads
        WHERE (?1 IS NULL OR plate LIKE ?1 OR corrected_plate LIKE ?1)
          AND (?4 IS NULL OR camera_id = ?4)
          AND (?5 IS NULL OR date(timestamp) >= date(?5))
          AND (?6 IS NULL OR date(timestamp) <= date(?6))
          AND (?7 IS NULL OR (
                (?7 = 'unverified' AND is_correct IS NULL AND COALESCE(verification_status, '') <> 'UNVERIFIABLE')
             OR (?7 = 'unverifiable' AND verification_status = 'UNVERIFIABLE')
             OR (?7 = 'verified' AND (verification_status = 'VERIFIED' OR (verification_status IS NULL AND is_correct = 1)))
             OR (?7 = 'corrected' AND (verification_status = 'CORRECTED' OR (verification_status IS NULL AND is_correct = 0 AND COALESCE(corrected_plate, '') NOT LIKE '%?%')))
             OR (?7 = 'uncertain' AND (COALESCE(corrected_plate, '') LIKE '%?%' OR (verification_status IS NULL AND is_correct IS NULL AND (COALESCE(plate, '') LIKE '%?%' OR detection_status = 'UNCERTAIN'))))
          ))
          AND (?8 IS NULL OR confidence < ?8)
        ORDER BY id DESC
        LIMIT ?2 OFFSET ?3
        "#,
    )
    .bind(&search_pattern)
    .bind(limit)
    .bind(offset)
    .bind(params.camera_id)
    .bind(from)
    .bind(to)
    .bind(&status)
    .bind(max_conf)
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(format!("Failed to load history: {e}")))?;

    let total_pages = (total.max(0) as u64 + per_page - 1) / per_page;

    Ok(Json(PaginatedHistoryResponse {
        items: reads,
        page,
        per_page,
        total,
        total_pages,
    }))
}

/// Verifikasi manusia: plat benar / salah, plat yang seharusnya, atau tidak dapat diverifikasi.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SecondOpinionSuggestion {
    pub plate: String,
    pub raw: String,
    pub confidence: f32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SecondOpinionResponse {
    pub model: String,
    pub suggestions: Vec<SecondOpinionSuggestion>,
}

#[utoipa::path(
    post,
    path = "/api/history/{id}/second-opinion",
    params(("id" = i64, Path, description = "ID pembacaan history")),
    responses(
        (status = 200, description = "Saran model pembanding", body = SecondOpinionResponse),
        (status = 404, description = "Crop tidak tersedia", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "History"
)]
pub async fn second_opinion(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<SecondOpinionResponse>, AppError> {
    let crop: Option<String> = sqlx::query_scalar("SELECT plate_crop FROM plate_reads WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
        .flatten();

    let crop = crop
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| AppError::not_found("Crop plat belum tersedia"))?;
    let filename = crate::validation::validate_snapshot_filename(&crop)
        .map_err(|message| AppError::bad_request(message))?;
    let path = std::path::Path::new(&state.snapshot_dir).join(filename);
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| AppError::not_found("File crop plat tidak ditemukan"))?;

    let url = std::env::var("FASTALPR_URL")
        .unwrap_or_else(|_| "http://alpr-ocr:8000".to_string());
    let client = FastAlprClient::new(url);
    let candidate = client
        .recognize(bytes)
        .await
        .map_err(|e| AppError::bad_request(format!("Model pembanding tidak tersedia: {e}")))?;

    Ok(Json(SecondOpinionResponse {
        model: "FastALPR".to_string(),
        suggestions: candidate
            .into_iter()
            .map(|candidate| SecondOpinionSuggestion {
                plate: candidate.plate,
                raw: candidate.raw,
                confidence: candidate.confidence,
            })
            .collect(),
    }))
}

#[utoipa::path(
    patch,
    path = "/api/history/{id}/verify",
    params(("id" = i64, Path, description = "Id pembacaan plat")),
    request_body = VerifyPlatePayload,
    responses(
        (status = 200, description = "Hasil verifikasi tersimpan", body = PlateRead),
        (status = 400, description = "Payload tidak valid", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Data tidak ditemukan", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "History"
)]
pub async fn verify_plate(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
    Json(payload): Json<VerifyPlatePayload>,
) -> Result<Json<PlateRead>, AppError> {
    let requested_status = match payload.verification_status.as_deref() {
        None => None,
        Some(value) => Some(
            VerificationStatus::parse(value)
                .ok_or_else(|| AppError::bad_request("Status verifikasi tidak valid"))?,
        ),
    };

    if requested_status == Some(VerificationStatus::Unverifiable) {
        sqlx::query(
            "UPDATE plate_reads
             SET is_correct = NULL,
                 corrected_plate = NULL,
                 verification_status = ?,
                 verified_at = CURRENT_TIMESTAMP
             WHERE id = ?",
        )
        .bind(VerificationStatus::Unverifiable.as_db_value())
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    } else {
        let corrected = match payload.correct {
            true => None,
            false => {
                let raw = payload
                    .corrected_plate
                    .as_deref()
                    .ok_or_else(|| AppError::bad_request("Isi plat yang benar untuk koreksi"))?;
                // '?' harus lewat jalur pola; normalize_plate biasa akan membuang '?'.
                let normalized = if raw.contains('?') {
                    crate::lpr::plate::normalize_plate_pattern(raw)
                } else {
                    crate::lpr::plate::normalize_plate(raw)
                }
                .ok_or_else(|| {
                    AppError::bad_request(
                        "Plat koreksi tidak berbentuk plat RI (boleh pakai '?' untuk huruf/angka yang tidak yakin)",
                    )
                })?;
                Some(normalized)
            }
        };

        let status = if payload.correct {
            VerificationStatus::Verified
        } else {
            VerificationStatus::Corrected
        };

        // Pembelajaran dari koreksi: simpan pasangan (bacaan OCR salah -> plat benar)
        // supaya bacaan berikutnya langsung dibetulkan; atau hapus entri bila plat
        // dinyatakan sudah benar.
        if let Some(corrected_plate) = &corrected {
            if let Some(raw_plate) =
                sqlx::query_scalar::<_, String>("SELECT plate FROM plate_reads WHERE id = ?")
                    .bind(id)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|e| AppError::internal(e.to_string()))?
            {
                // Pola dengan '?' tidak dipakai untuk kamus belajar OCR (belum lengkap).
                if !corrected_plate.contains('?')
                    && !raw_plate.contains('?')
                    && &raw_plate != corrected_plate
                {
                    sqlx::query(
                        "INSERT INTO plate_corrections (raw, corrected, hits) VALUES (?, ?, 0) \
                         ON CONFLICT(raw) DO UPDATE SET corrected = excluded.corrected, \
                         updated_at = CURRENT_TIMESTAMP",
                    )
                    .bind(&raw_plate)
                    .bind(corrected_plate)
                    .execute(&state.db)
                    .await
                    .map_err(|e| AppError::internal(e.to_string()))?;
                }
            }
        } else {
            sqlx::query(
                "DELETE FROM plate_corrections WHERE raw = (SELECT plate FROM plate_reads WHERE id = ?)",
            )
            .bind(id)
            .execute(&state.db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
        }

        sqlx::query(
            "UPDATE plate_reads
             SET is_correct = ?,
                 corrected_plate = ?,
                 verification_status = ?,
                 verified_at = CURRENT_TIMESTAMP,
                 detection_status = ?
             WHERE id = ?",
        )
        .bind(payload.correct)
        .bind(&corrected)
        .bind(status.as_db_value())
        .bind(status.as_db_value())
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    }

    let read = sqlx::query_as::<_, PlateRead>(
        r#"
        SELECT id, plate, confidence, snapshot_image, timestamp, was_allowed, camera_id,
               plate_raw, plate_crop, plate_crop_enhanced, is_correct, corrected_plate, verification_status, verified_at, raw_scores,
               detection_status, captured_at, processed_at, created_at,
               processing_latency_ms, queue_latency_ms, engine, ocr_model, bbox, source_timestamp
        FROM plate_reads WHERE id = ?
        "#,
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
    .ok_or_else(|| AppError::not_found("Data tidak ditemukan"))?;

    Ok(Json(read))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DatasetParams {
    pub camera_id: Option<i64>,
    pub limit: Option<u32>,
}

#[utoipa::path(
    get,
    path = "/api/history/dataset",
    params(DatasetParams),
    responses(
        (status = 200, description = "CSV dataset (hanya baris terverifikasi)", content_type = "text/csv"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "History"
)]
/// Export dataset untuk retrain OCR: file crop + label terverifikasi manusia.
pub async fn export_dataset(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Query(params): Query<DatasetParams>,
) -> Result<Response, AppError> {
    let limit = params.limit.unwrap_or(2000).clamp(1, 10_000) as i64;

    let rows: Vec<(
        String,
        Option<String>,
        Option<String>,
        Option<bool>,
        Option<String>,
    )> = sqlx::query_as(
        r#"
            SELECT plate, plate_raw, corrected_plate, is_correct, plate_crop
            FROM plate_reads
            WHERE plate_crop IS NOT NULL
              AND is_correct IS NOT NULL
              AND (?1 IS NULL OR camera_id = ?1)
            ORDER BY id DESC
            LIMIT ?2
            "#,
    )
    .bind(params.camera_id)
    .bind(limit)
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let mut csv = String::from(
        "file,label,plate_ocr,plate_raw
",
    );
    let mut exported = 0usize;

    for (plate, raw, corrected, is_correct, crop) in rows {
        let Some(crop) = crop else { continue };
        let Some(is_correct) = is_correct else {
            continue;
        };

        // Label: plat apa adanya kalau benar, atau plat koreksi kalau salah.
        let label = if is_correct {
            plate.clone()
        } else {
            match corrected {
                Some(c) => c,
                None => continue,
            }
        };
        // Label dengan '?' (tidak yakin) tidak boleh masuk dataset latih.
        if label.contains('?') {
            continue;
        }

        csv.push_str(&format!(
            "{},{},{},{}
",
            crop,
            label,
            plate,
            raw.unwrap_or_default()
        ));
        exported += 1;
    }

    tracing::info!("[DATASET] export {} baris terverifikasi", exported);

    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"plate-dataset.csv\"",
            ),
        ],
        csv,
    )
        .into_response())
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DatasetZipParams {
    pub camera_id: Option<i64>,
    /// Tanggal awal (YYYY-MM-DD), inklusif.
    pub from: Option<String>,
    /// Tanggal akhir (YYYY-MM-DD), inklusif.
    pub to: Option<String>,
    /// Cari plat (LIKE).
    pub plate: Option<String>,
    /// Filter status: verified | corrected | uncertain (opsional).
    pub status: Option<String>,
    /// Hanya yang confidence < nilai ini (0..1 atau persen).
    pub max_confidence: Option<f32>,
    pub limit: Option<u32>,
}

#[utoipa::path(
    get,
    path = "/api/history/dataset-zip",
    params(DatasetZipParams),
    responses(
        (status = 200, description = "ZIP dataset: dataset.csv + images/* (crop plat terverifikasi, tanpa '?')", content_type = "application/zip"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "History"
)]
/// Export dataset latih sebagai ZIP (CSV + gambar crop) mengikuti filter History.
pub async fn export_dataset_zip(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Query(params): Query<DatasetZipParams>,
) -> Result<Response, AppError> {
    let limit = params.limit.unwrap_or(2000).clamp(1, 5000) as i64;
    let search_pattern = params.plate.as_ref().map(|p| format!("%{}%", p.trim()));
    let from = params
        .from
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let to = params
        .to
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let status = params
        .status
        .as_deref()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| matches!(v.as_str(), "verified" | "corrected" | "uncertain"));
    let max_conf = params
        .max_confidence
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| if v > 1.0 { v / 100.0 } else { v })
        .map(|v| v.min(1.0));

    let rows: Vec<(String, Option<String>, Option<String>, Option<bool>, Option<String>, Option<String>)> =
        sqlx::query_as(
            r#"
            SELECT plate, plate_raw, corrected_plate, is_correct, plate_crop, ocr_model
            FROM plate_reads
            WHERE plate_crop IS NOT NULL
              AND is_correct IS NOT NULL
              AND (?1 IS NULL OR camera_id = ?1)
              AND (?2 IS NULL OR date(timestamp) >= date(?2))
              AND (?3 IS NULL OR date(timestamp) <= date(?3))
              AND (?4 IS NULL OR plate LIKE ?4 OR corrected_plate LIKE ?4)
              AND (?5 IS NULL OR confidence < ?5)
              AND (?6 IS NULL OR (
                    (?6 = 'verified' AND (verification_status = 'VERIFIED' OR (verification_status IS NULL AND is_correct = 1)))
                 OR (?6 = 'corrected' AND (verification_status = 'CORRECTED' OR (verification_status IS NULL AND is_correct = 0 AND COALESCE(corrected_plate, '') NOT LIKE '%?%')))
                 OR (?6 = 'uncertain' AND (COALESCE(corrected_plate, '') LIKE '%?%' OR (verification_status IS NULL AND is_correct IS NULL AND (COALESCE(plate, '') LIKE '%?%' OR detection_status = 'UNCERTAIN'))))
              ))
            ORDER BY id DESC
            LIMIT ?7
            "#,
        )
        .bind(params.camera_id)
        .bind(from)
        .bind(to)
        .bind(&search_pattern)
        .bind(max_conf)
        .bind(&status)
        .bind(limit)
        .fetch_all(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let snapshot_dir = state.snapshot_dir.clone();
    let mut zip = crate::zip_util::ZipStore::new();
    let mut csv = String::from("file,label,plate_ocr,plate_raw,ocr_model,verification\n");
    let mut exported = 0usize;
    let mut skipped = 0usize;

    for (plate, raw, corrected, is_correct, crop, model) in rows {
        let Some(crop) = crop else { continue };
        let Some(is_correct) = is_correct else {
            continue;
        };
        let label = if is_correct {
            plate.clone()
        } else {
            match corrected {
                Some(c) => c,
                None => continue,
            }
        };
        if label.contains('?') {
            continue;
        }
        let base = std::path::Path::new(&crop)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| crop.clone());
        let path = std::path::Path::new(&snapshot_dir).join(&base);
        let Ok(bytes) = std::fs::read(&path) else {
            skipped += 1;
            continue;
        };
        let raw_s = raw.unwrap_or_default().replace('"', "\"\"");
        csv.push_str(&format!(
            "images/{},{},{},{},{},{}\n",
            base,
            label,
            plate,
            raw_s,
            model.unwrap_or_default(),
            if is_correct { "verified" } else { "corrected" }
        ));
        zip.add(&format!("images/{base}"), &bytes);
        exported += 1;
    }
    zip.add("dataset.csv", csv.as_bytes());
    zip.add(
        "README.txt",
        b"Dataset OCR plat (crop + label terverifikasi).\n\
          Isi: dataset.csv (file,label,plate_ocr,plate_raw,ocr_model,verification) + images/.\n\
          Pakai dengan tools/ocr_train/build_colab_dataset.py:\n\
          python build_colab_dataset.py --out dataset_ocr.zip --synth 3000 --val 300 \\\n\
            --export-csv dataset.csv --crops-dir images\n\
          Label berpola '?' tidak disertakan. File yang hilang di server dilewati.\n",
    );
    let bytes = zip.finish();
    tracing::info!(
        "[DATASET] export zip: {} gambar ({} dilewati karena file crop hilang)",
        exported,
        skipped
    );
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "application/zip".parse().unwrap(),
    );
    headers.insert(
        axum::http::header::CONTENT_DISPOSITION,
        "attachment; filename=\"plate-dataset.zip\""
            .parse()
            .unwrap(),
    );
    Ok((headers, bytes).into_response())
}
