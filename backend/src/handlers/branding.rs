use std::path::PathBuf;

use axum::{
    body::Bytes,
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, AppErrorResponse},
    models::User,
    state::AppState,
};

const DEFAULT_TITLE: &str = "ANPR Dashboard";
const DEFAULT_SUBTITLE: &str = "Live Traffic & Access Control";
const KEY_TITLE: &str = "brand_title";
const KEY_SUBTITLE: &str = "brand_subtitle";
const KEY_LOGO_VER: &str = "brand_logo_ver";
const MAX_TITLE: usize = 60;
const MAX_SUBTITLE: usize = 90;
const MAX_LOGO_BYTES: usize = 512 * 1024;

fn branding_dir() -> PathBuf {
    PathBuf::from(
        std::env::var("BRANDING_DIR").unwrap_or_else(|_| "data/branding".to_string()),
    )
}

async fn read_setting(state: &AppState, key: &str) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

async fn write_setting(state: &AppState, key: &str, value: Option<&str>) -> Result<(), AppError> {
    match value {
        Some(v) => {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .bind(key)
            .bind(v)
            .execute(&state.db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
        }
        None => {
            sqlx::query("DELETE FROM settings WHERE key = ?")
                .bind(key)
                .execute(&state.db)
                .await
                .map_err(|e| AppError::internal(e.to_string()))?;
        }
    }
    Ok(())
}

fn existing_logo() -> Option<PathBuf> {
    let dir = branding_dir();
    for ext in ["png", "jpg", "webp"] {
        let path = dir.join(format!("logo.{ext}"));
        if path.exists() {
            return Some(path);
        }
    }
    None
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Branding {
    pub title: String,
    pub subtitle: String,
    /// URL logo (relatif), null = pakai ikon bawaan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct BrandingPayload {
    pub title: String,
    pub subtitle: String,
}

async fn current_branding(state: &AppState) -> Branding {
    let title = read_setting(state, KEY_TITLE)
        .await
        .unwrap_or_else(|| DEFAULT_TITLE.to_string());
    let subtitle = read_setting(state, KEY_SUBTITLE)
        .await
        .unwrap_or_else(|| DEFAULT_SUBTITLE.to_string());

    let logo_url = if existing_logo().is_some() {
        let ver = read_setting(state, KEY_LOGO_VER).await.unwrap_or_else(|| "0".into());
        Some(format!("/api/branding/logo?v={ver}"))
    } else {
        None
    };

    Branding {
        title,
        subtitle,
        logo_url,
    }
}

#[utoipa::path(
    get,
    path = "/api/branding",
    responses((status = 200, description = "Judul, subjudul, dan URL logo", body = Branding)),
    tag = "Branding"
)]
/// Publik: dipakai halaman login, header dashboard, dan layar kios.
pub async fn get_branding(State(state): State<AppState>) -> Json<Branding> {
    Json(current_branding(&state).await)
}

#[utoipa::path(
    put,
    path = "/api/settings/branding",
    request_body = BrandingPayload,
    responses(
        (status = 200, description = "Branding disimpan", body = Branding),
        (status = 400, description = "Input tidak valid", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Branding"
)]
pub async fn update_branding(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<BrandingPayload>,
) -> Result<Json<Branding>, AppError> {
    let title = payload.title.trim();
    let subtitle = payload.subtitle.trim();

    if title.is_empty() {
        return Err(AppError::bad_request("Judul tidak boleh kosong"));
    }
    if title.chars().count() > MAX_TITLE {
        return Err(AppError::bad_request(format!(
            "Judul maksimal {MAX_TITLE} karakter"
        )));
    }
    if subtitle.chars().count() > MAX_SUBTITLE {
        return Err(AppError::bad_request(format!(
            "Subjudul maksimal {MAX_SUBTITLE} karakter"
        )));
    }

    write_setting(&state, KEY_TITLE, Some(title)).await?;
    write_setting(
        &state,
        KEY_SUBTITLE,
        if subtitle.is_empty() { None } else { Some(subtitle) },
    )
    .await?;

    tracing::info!("[BRANDING] judul/subjudul diperbarui oleh admin");
    Ok(Json(current_branding(&state).await))
}

#[utoipa::path(
    post,
    path = "/api/settings/branding/logo",
    request_body(content = Vec<u8>, content_type = "image/*"),
    responses(
        (status = 200, description = "Logo disimpan", body = Branding),
        (status = 400, description = "File tidak valid", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Branding"
)]
/// Upload logo (body = bytes gambar PNG/JPEG/WebP, maks 512 KB). SVG ditolak.
pub async fn upload_logo(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    headers: axum::http::HeaderMap,
    bytes: Bytes,
) -> Result<Json<Branding>, AppError> {
    if bytes.is_empty() {
        return Err(AppError::bad_request("File logo kosong"));
    }
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(AppError::bad_request(format!(
            "Logo maksimal {} KB",
            MAX_LOGO_BYTES / 1024
        )));
    }

    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let ext = match mime.as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        _ => {
            return Err(AppError::bad_request(
                "Format logo harus PNG, JPEG, atau WebP",
            ))
        }
    };

    let dir = branding_dir();
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(e.to_string()))?;

    // Hapus logo lama (ekstensi bisa berbeda), lalu tulis yang baru.
    for old in ["png", "jpg", "webp"] {
        let _ = std::fs::remove_file(dir.join(format!("logo.{old}")));
    }
    let path = dir.join(format!("logo.{ext}"));
    std::fs::write(&path, &bytes).map_err(|e| AppError::internal(e.to_string()))?;

    let ver = chrono::Utc::now().timestamp().to_string();
    write_setting(&state, KEY_LOGO_VER, Some(&ver)).await?;

    tracing::info!("[BRANDING] logo diperbarui ({} KB, {})", bytes.len() / 1024, mime);
    Ok(Json(current_branding(&state).await))
}

#[utoipa::path(
    delete,
    path = "/api/settings/branding/logo",
    responses(
        (status = 200, description = "Logo dihapus (kembali ke ikon bawaan)", body = Branding),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Branding"
)]
pub async fn delete_logo(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Branding>, AppError> {
    let dir = branding_dir();
    for ext in ["png", "jpg", "webp"] {
        let _ = std::fs::remove_file(dir.join(format!("logo.{ext}")));
    }
    write_setting(&state, KEY_LOGO_VER, None).await?;

    tracing::info!("[BRANDING] logo dihapus");
    Ok(Json(current_branding(&state).await))
}

#[utoipa::path(
    get,
    path = "/api/branding/logo",
    responses(
        (status = 200, description = "File logo", content_type = "image/*"),
        (status = 404, description = "Belum ada logo")
    ),
    tag = "Branding"
)]
pub async fn get_logo() -> Response {
    let Some(path) = existing_logo() else {
        return (StatusCode::NOT_FOUND, "no logo").into_response();
    };

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_string();
    let content_type = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    };

    match std::fs::read(&path) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, content_type.to_string()),
                (header::CACHE_CONTROL, "public, max-age=3600".to_string()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "no logo").into_response(),
    }
}
