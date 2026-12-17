use axum::{extract::State, Extension, Json};
use serde_json::{json, Value};

use crate::{
    error::{AppError, AppErrorResponse},
    models::User,
    state::AppState,
};

fn trainer_url() -> String {
    crate::config::get("OCR_TRAINER_URL").unwrap_or_else(|| "http://host.docker.internal:8890".to_string())
}

async fn call_trainer(method: reqwest::Method, path: &str) -> Result<Value, AppError> {
    let url = format!("{}{}", trainer_url().trim_end_matches('/'), path);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| AppError::internal(e.to_string()))?;
    let resp = client
        .request(method, &url)
        .send()
        .await
        .map_err(|e| AppError::bad_request(format!("Service trainer host tidak bisa dihubungi ({}): {e}", url)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return Err(AppError::bad_request(format!(
            "Trainer menolak permintaan ({}): {}",
            status,
            body.get("message").and_then(|v| v.as_str()).unwrap_or("")
        )));
    }
    Ok(body)
}

#[utoipa::path(
    get,
    path = "/api/ocr-train/status",
    responses(
        (status = 200, description = "Status pelatihan OCR (available=false bila service host mati)"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
pub async fn ocr_train_status(
    State(_state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Json<Value> {
    match call_trainer(reqwest::Method::GET, "/status").await {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("available".into(), json!(true));
            }
            Json(v)
        }
        Err(e) => Json(json!({
            "available": false,
            "state": "unavailable",
            "error": e.message,
            "trainer_url": trainer_url(),
        })),
    }
}

#[utoipa::path(
    post,
    path = "/api/ocr-train/start",
    responses(
        (status = 200, description = "Training dimulai/diperiksa"),
        (status = 400, description = "Service trainer host tidak tersedia / menolak", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
pub async fn ocr_train_start(
    State(_state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Value>, AppError> {
    Ok(Json(call_trainer(reqwest::Method::POST, "/start").await?))
}

#[utoipa::path(
    post,
    path = "/api/ocr-train/stop",
    responses(
        (status = 200, description = "Training dihentikan"),
        (status = 400, description = "Service trainer host tidak tersedia / menolak", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
pub async fn ocr_train_stop(
    State(_state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Value>, AppError> {
    Ok(Json(call_trainer(reqwest::Method::POST, "/stop").await?))
}

#[utoipa::path(
    post,
    path = "/api/ocr-train/export",
    responses(
        (status = 200, description = "Ekspor ONNX dimulai"),
        (status = 400, description = "Service trainer host tidak tersedia / menolak", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
pub async fn ocr_train_export(
    State(_state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Value>, AppError> {
    Ok(Json(call_trainer(reqwest::Method::POST, "/export").await?))
}
