use axum::{extract::State, Extension, Json};

use crate::{
    auth::display,
    error::{AppError, AppErrorResponse},
    models::User,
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
