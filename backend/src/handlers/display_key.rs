use axum::{extract::State, Extension, Json};

use crate::{
    auth::display,
    error::{AppError, AppErrorResponse},
    models::{DisplayConfig, User},
    state::AppState,
};

#[utoipa::path(
    get,
    path = "/api/settings/display-key",
    responses(
        (status = 200, description = "Display key aktif (null kalau belum dibuat)"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn get_display_key(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<serde_json::Value>, AppError> {
    Ok(Json(serde_json::json!({
        "display_key": display::load(&state.db).await?,
    })))
}

#[utoipa::path(
    post,
    path = "/api/settings/display-key",
    responses(
        (status = 200, description = "Display key baru dibuat (key lama otomatis tidak berlaku)"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn create_display_key(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<serde_json::Value>, AppError> {
    let key = display::generate();
    display::store(&state.db, &key).await?;
    tracing::info!("[DISPLAY] key baru dibuat (key lama dicabut)");

    Ok(Json(serde_json::json!({ "display_key": key })))
}

#[utoipa::path(
    delete,
    path = "/api/settings/display-key",
    responses(
        (status = 200, description = "Display key dicabut"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn delete_display_key(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<serde_json::Value>, AppError> {
    display::store(&state.db, "").await?;
    tracing::info!("[DISPLAY] key dicabut");

    Ok(Json(serde_json::json!({ "status": "revoked" })))
}

const ZOOM_KEY: &str = "display_zoom";
const ROI_KEY: &str = "display_roi";

async fn load_flag(state: &AppState, key: &str) -> bool {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

async fn store_flag(state: &AppState, key: &str, value: bool) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(if value { "1" } else { "0" })
    .execute(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/display-config",
    responses(
        (status = 200, description = "Mode tampilan layar kios", body = DisplayConfig),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Display"
)]
/// Dibaca halaman kios (boleh memakai display key).
pub async fn get_display_config(
    State(state): State<AppState>,
) -> Result<Json<DisplayConfig>, AppError> {
    Ok(Json(DisplayConfig {
        zoom: load_flag(&state, ZOOM_KEY).await,
        show_roi: load_flag(&state, ROI_KEY).await,
    }))
}

#[utoipa::path(
    put,
    path = "/api/settings/display-config",
    request_body = DisplayConfig,
    responses(
        (status = 200, description = "Mode tampilan disimpan", body = DisplayConfig),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Display"
)]
pub async fn update_display_config(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<DisplayConfig>,
) -> Result<Json<DisplayConfig>, AppError> {
    store_flag(&state, ZOOM_KEY, payload.zoom).await?;
    store_flag(&state, ROI_KEY, payload.show_roi).await?;

    Ok(Json(payload))
}
