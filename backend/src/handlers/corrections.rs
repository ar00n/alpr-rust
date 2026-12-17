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
    Ok(Json(serde_json::json!({ "success": true, "deleted": res.rows_affected() })))
}
