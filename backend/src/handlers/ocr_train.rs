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

fn trainer_token() -> Option<String> {
    crate::config::get("OCR_TRAINER_TOKEN")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

async fn call_trainer(method: reqwest::Method, path: &str) -> Result<Value, AppError> {
    let url = format!("{}{}", trainer_url().trim_end_matches('/'), path);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| AppError::internal(e.to_string()))?;
    let mut req = client.request(method, &url);
    if let Some(t) = trainer_token() {
        req = req.header("X-Trainer-Token", t);
    }
    let resp = req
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
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Json<Value> {
    let installed: Option<String> = sqlx::query_scalar(
        "SELECT value FROM settings WHERE key = 'tune.PLATE_OCR_MODEL'",
    )
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    match call_trainer(reqwest::Method::GET, "/status").await {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("available".into(), json!(true));
                obj.insert("installed".into(), json!(installed.is_some()));
                obj.insert("installed_model".into(), json!(installed));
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

async fn schedule_restart() {
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        tracing::info!("[OCR-TRAIN] restart backend untuk memuat model OCR yang dipasang");
        std::process::exit(0);
    });
}

#[utoipa::path(
    post,
    path = "/api/ocr-train/install",
    responses(
        (status = 200, description = "Model ONNX + dict diunduh dari trainer host, disimpan di data/models, lalu backend restart otomatis"),
        (status = 400, description = "Service trainer host tidak tersedia / gagal unduh model", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
/// Pasang model hasil latihan ke backend tanpa langkah manual (copy + env + restart).
pub async fn ocr_train_install(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Value>, AppError> {
    let base = trainer_url();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::internal(e.to_string()))?;

    let tok = trainer_token();
    let mut req_onnx = client.get(format!("{}/model/onnx", base.trim_end_matches('/')));
    if let Some(t) = tok.clone() {
        req_onnx = req_onnx.header("X-Trainer-Token", t);
    }
    let onnx = req_onnx
        .send()
        .await
        .map_err(|e| AppError::bad_request(format!("Gagal menghubungi trainer host: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::bad_request(format!("Trainer menolak unduh ONNX: {e}")))?
        .bytes()
        .await
        .map_err(|e| AppError::bad_request(format!("Gagal baca ONNX: {e}")))?;

    let mut req_dict = client.get(format!("{}/model/dict", base.trim_end_matches('/')));
    if let Some(t) = tok {
        req_dict = req_dict.header("X-Trainer-Token", t);
    }
    let dict = req_dict
        .send()
        .await
        .map_err(|e| AppError::bad_request(format!("Gagal menghubungi trainer host: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::bad_request(format!("Trainer menolak unduh dict: {e}")))?
        .bytes()
        .await
        .map_err(|e| AppError::bad_request(format!("Gagal baca dict: {e}")))?;

    if onnx.len() < 1_000_000 {
        return Err(AppError::bad_request(format!(
            "File ONNX terlalu kecil/ belum siap ({} bytes). Selesaikan training/ekspor dulu.",
            onnx.len()
        )));
    }

    save_and_activate(&state, &onnx, &dict).await
}

async fn save_and_activate(
    state: &AppState,
    onnx: &[u8],
    dict: &[u8],
) -> Result<Json<Value>, AppError> {
    if onnx.len() < 1_000_000 {
        return Err(AppError::bad_request(format!(
            "File ONNX terlalu kecil ({} bytes) — bukan model yang valid",
            onnx.len()
        )));
    }
    let dict_text = String::from_utf8_lossy(dict);
    let dict_lines: Vec<&str> = dict_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if dict_lines.len() < 30
        || dict_lines.len() > 64
        || dict_lines
            .iter()
            .any(|l| l.chars().count() != 1 || !l.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(AppError::bad_request(format!(
            "Kamus (dict) tidak valid: harus 30-64 baris, satu karakter alfanumerik per baris (sekarang {} baris)",
            dict_lines.len()
        )));
    }

    let model_dir = std::path::Path::new("/app/data/models");
    tokio::fs::create_dir_all(model_dir)
        .await
        .map_err(|e| AppError::internal(format!("Gagal buat folder model: {e}")))?;
    let onnx_path = model_dir.join("rec_plat.onnx");
    let dict_path = model_dir.join("charset_nospace.txt");
    tokio::fs::write(&onnx_path, onnx)
        .await
        .map_err(|e| AppError::internal(format!("Gagal simpan ONNX: {e}")))?;
    tokio::fs::write(&dict_path, dict)
        .await
        .map_err(|e| AppError::internal(format!("Gagal simpan dict: {e}")))?;

    for (key, value) in [
        ("tune.PLATE_OCR_MODEL", onnx_path.to_string_lossy().to_string()),
        ("tune.PLATE_OCR_DICT", dict_path.to_string_lossy().to_string()),
    ] {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?)              ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(&value)
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    }
    crate::config::set_override("PLATE_OCR_MODEL", Some(&onnx_path.to_string_lossy()));
    crate::config::set_override("PLATE_OCR_DICT", Some(&dict_path.to_string_lossy()));
    tracing::info!(
        "[OCR-TRAIN] model baru dipasang: {} ({} KB) + dict {} baris",
        onnx_path.display(),
        onnx.len() / 1024,
        dict_lines.len()
    );
    schedule_restart().await;
    Ok(Json(json!({
        "ok": true,
        "message": "Model terpasang. Backend restart otomatis (~5-10 detik) untuk memuat model baru.",
        "model_path": onnx_path.to_string_lossy(),
        "dict_path": dict_path.to_string_lossy(),
        "restarting": true
    })))
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct UploadModelPayload {
    /// Isi file .onnx di-encode base64 (maks ~25 MB).
    pub onnx_base64: String,
    /// Isi file kamus (charset_nospace.txt): satu karakter per baris.
    pub dict: String,
}

#[utoipa::path(
    post,
    path = "/api/ocr-train/upload-model",
    request_body = UploadModelPayload,
    responses(
        (status = 200, description = "Model ONNX + dict dari komputer pengguna terpasang; backend restart otomatis"),
        (status = 400, description = "File tidak valid (ONNX terlalu kecil / dict salah)", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
/// Pasang model hasil training yang diunggah langsung dari browser (untuk deployment
/// cloud / tanpa service trainer di host).
pub async fn ocr_train_upload_model(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<UploadModelPayload>,
) -> Result<Json<Value>, AppError> {
    use base64::Engine;
    let onnx = base64::engine::general_purpose::STANDARD
        .decode(payload.onnx_base64.trim())
        .map_err(|_| AppError::bad_request("File ONNX (base64) tidak valid"))?;
    save_and_activate(&state, &onnx, payload.dict.as_bytes()).await
}

#[utoipa::path(
    post,
    path = "/api/ocr-train/uninstall",
    responses(
        (status = 200, description = "Kembali ke model default (env/bawaan); backend restart otomatis"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "OCR Training"
)]
/// Rollback: hapus override model kustom (tune.PLATE_OCR_*) lalu restart.
pub async fn ocr_train_uninstall(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Value>, AppError> {
    sqlx::query("DELETE FROM settings WHERE key IN ('tune.PLATE_OCR_MODEL', 'tune.PLATE_OCR_DICT')")
        .execute(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    crate::config::set_override("PLATE_OCR_MODEL", None);
    crate::config::set_override("PLATE_OCR_DICT", None);
    tracing::info!("[OCR-TRAIN] rollback ke model OCR default");
    schedule_restart().await;
    Ok(Json(json!({
        "ok": true,
        "message": "Kembali ke model default. Backend restart otomatis (~5-10 detik).",
        "restarting": true
    })))
}
