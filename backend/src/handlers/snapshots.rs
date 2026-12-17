use axum::{
    extract::{Path, State},
    http::header,
    response::{IntoResponse, Response},
    Extension,
};
use std::path::PathBuf;
use tokio::fs;

use crate::{
    error::{AppError, AppErrorResponse},
    models::User,
    state::AppState,
};

#[utoipa::path(
    get,
    path = "/api/snapshot/{id}",
    params(
        ("id" = String, Path, description = "Snapshot file ID or filename")
    ),
    responses(
        (status = 200, description = "Snapshot image", content_type = "image/png"),
        (status = 400, description = "Invalid image ID", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Snapshot not found", body = AppErrorResponse),
        (status = 500, description = "Failed to read file", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "History"
)]
pub async fn get_snapshot(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let safe_filename = crate::validation::validate_snapshot_filename(&id)
        .map_err(AppError::bad_request)?;
    let filepath = PathBuf::from(&state.snapshot_dir).join(safe_filename);

    if !filepath.exists() {
        return Err(AppError::not_found("File not found"));
    }

    let image_bytes = fs::read(&filepath).await.map_err(|_| {
        AppError::internal(format!("Failed to read file at {}", filepath.display()))
    })?;

    let content_type = "image/webp";

    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        image_bytes,
    )
        .into_response())
}
