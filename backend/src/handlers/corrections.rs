use axum::{
    extract::{Path, State},
    Extension, Json,
};
use serde::Serialize;

use crate::{
    error::{AppError, AppErrorResponse},
    models::User,
    state::AppState,
};

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CorrectionRow {
    /// Bacaan OCR yang salah (plat hasil normalisasi).
    pub raw: String,
    /// Plat benar hasil koreksi manusia.
    pub corrected: String,
    /// Berapa kali koreksi ini sudah dipakai membetulkan bacaan berikutnya.
    pub hits: i64,
    pub updated_at: String,
}

#[utoipa::path(
    get,
    path = "/api/corrections",
    responses(
        (status = 200, description = "Daftar kamus koreksi", body = [CorrectionRow]),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Corrections"
)]
pub async fn list_corrections(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Vec<CorrectionRow>>, AppError> {
    let rows = sqlx::query_as::<_, CorrectionRow>(
        "SELECT raw, corrected, hits, updated_at FROM plate_corrections \
         ORDER BY hits DESC, updated_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Json(rows))
}

#[utoipa::path(
    delete,
    path = "/api/corrections/{raw}",
    params(("raw" = String, Path, description = "Bacaan OCR salah (kunci kamus)")),
    responses(
        (status = 200, description = "Entri kamus dihapus"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Entri tidak ditemukan", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Corrections"
)]
pub async fn delete_correction(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let res = sqlx::query("DELETE FROM plate_corrections WHERE raw = ?")
        .bind(&raw)
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(AppError::not_found(format!("Koreksi {} tidak ditemukan", raw)));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

#[utoipa::path(
    post,
    path = "/api/corrections/clear",
    responses(
        (status = 200, description = "Semua entri kamus dihapus"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Corrections"
)]
pub async fn clear_corrections(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<serde_json::Value>, AppError> {
    let res = sqlx::query("DELETE FROM plate_corrections")
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    let res2 = sqlx::query("DELETE FROM char_corrections")
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Json(serde_json::json!({
        "success": true,
        "deleted": res.rows_affected() + res2.rows_affected()
    })))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CharCorrectionRow {
    /// "letter" (prefix/suffix) atau "digit" (blok angka)
    pub pos_class: String,
    pub raw_char: String,
    pub correct_char: String,
    /// Jumlah koreksi manusia yang mendukung pasangan ini.
    pub hits: i64,
    /// Total koreksi untuk (pos_class, raw_char) yang sama (semua target).
    pub total: i64,
    /// true = sudah aktif dipakai membetulkan OCR (>= 3 koreksi & dominan >= 80%).
    pub active: bool,
}

#[utoipa::path(
    get,
    path = "/api/corrections/chars",
    responses(
        (status = 200, description = "Daftar pembelajaran koreksi per karakter", body = [CharCorrectionRow]),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Corrections"
)]
pub async fn list_char_corrections(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Vec<CharCorrectionRow>>, AppError> {
    let min_hits = crate::config::u32_var("CHAR_CORRECTION_MIN_HITS", 3).max(1) as i64;
    let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT pos_class, raw_char, correct_char, hits FROM char_corrections \
         ORDER BY hits DESC, updated_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let mut totals: std::collections::HashMap<(String, String), i64> =
        std::collections::HashMap::new();
    for (pos_class, raw_char, _, hits) in &rows {
        *totals
            .entry((pos_class.clone(), raw_char.clone()))
            .or_insert(0) += *hits;
    }
    let out = rows
        .into_iter()
        .map(|(pos_class, raw_char, correct_char, hits)| {
            let total = totals
                .get(&(pos_class.clone(), raw_char.clone()))
                .copied()
                .unwrap_or(hits);
            let active = hits >= min_hits && hits * 5 >= total * 4;
            CharCorrectionRow {
                pos_class,
                raw_char,
                correct_char,
                hits,
                total,
                active,
            }
        })
        .collect();
    Ok(Json(out))
}

#[utoipa::path(
    delete,
    path = "/api/corrections/chars/{pos_class}/{raw_char}/{correct_char}",
    params(
        ("pos_class" = String, Path, description = "letter | digit"),
        ("raw_char" = String, Path, description = "Karakter hasil OCR"),
        ("correct_char" = String, Path, description = "Karakter benar")
    ),
    responses(
        (status = 200, description = "Entri dihapus"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Entri tidak ditemukan", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Corrections"
)]
pub async fn delete_char_correction(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path((pos_class, raw_char, correct_char)): Path<(String, String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    let res = sqlx::query(
        "DELETE FROM char_corrections WHERE pos_class = ? AND raw_char = ? AND correct_char = ?",
    )
    .bind(&pos_class)
    .bind(&raw_char)
    .bind(&correct_char)
    .execute(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Entri koreksi karakter tidak ditemukan"));
    }
    Ok(Json(serde_json::json!({ "success": true })))
}

/// Sekali jalan setelah migrasi: turunkan aturan karakter dari koreksi lama yang
/// sudah tersimpan di `plate_reads` (sebelum fitur pembelajaran karakter ada).
pub async fn backfill_char_corrections(db: &sqlx::Pool<sqlx::Sqlite>) -> Result<u64, AppError> {
    let done: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'char_corrections_backfill'")
            .fetch_optional(db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
    if done.is_some() {
        return Ok(0);
    }

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT plate, corrected_plate FROM plate_reads          WHERE is_correct = 0 AND corrected_plate IS NOT NULL AND plate != corrected_plate          ORDER BY id",
    )
    .fetch_all(db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let rule = crate::lpr::plate::FormatRule::from_env();
    let mut inserted = 0u64;
    for (raw, corrected) in rows {
        let mut pairs = crate::lpr::plate::extract_char_corrections(&rule, &raw, &corrected);
        pairs.sort();
        pairs.dedup();
        for (pos_class, raw_char, correct_char) in pairs {
            sqlx::query(
                "INSERT INTO char_corrections (pos_class, raw_char, correct_char, hits)                  VALUES (?, ?, ?, 1)                  ON CONFLICT(pos_class, raw_char, correct_char) DO UPDATE SET                  hits = hits + 1, updated_at = CURRENT_TIMESTAMP",
            )
            .bind(&pos_class)
            .bind(raw_char.to_string())
            .bind(correct_char.to_string())
            .execute(db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
            inserted += 1;
        }
    }
    sqlx::query("INSERT OR REPLACE INTO settings (key, value) VALUES ('char_corrections_backfill', '1')")
        .execute(db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(inserted)
}
