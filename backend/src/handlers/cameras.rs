use axum::{
    extract::{Path, State},
    http::header,
    response::{IntoResponse, Response},
    Extension, Json,
};
use tokio::time::{timeout, Duration};

use crate::{
    error::{AppError, AppErrorResponse},
    models::{Camera, CameraPayload, CameraResponse, User},
    rtsp::validate_rtsp_url,
    state::AppState,
};

/// Mesin LPR per kamera: None/kosong = ikut global.
fn clean_engine(payload: &CameraPayload) -> Option<String> {
    payload
        .lpr_engine
        .as_deref()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
}

fn is_supported_engine(engine: &str) -> bool {
    matches!(engine, "rust" | "fastalpr" | "fastalpr-ocr")
}

#[cfg(test)]
mod tests {
    #[test]
    fn accepts_rust_fastalpr_and_fastalpr_ocr_engines() {
        assert!(super::is_supported_engine("rust"));
        assert!(super::is_supported_engine("fastalpr"));
        assert!(super::is_supported_engine("fastalpr-ocr"));
        assert!(!super::is_supported_engine("dual"));
    }
}

fn validate_payload(payload: &CameraPayload) -> Result<(), AppError> {
    if payload.name.trim().is_empty() {
        return Err(AppError::bad_request("Nama kamera wajib diisi"));
    }
    let (clean_url, _) = crate::camera_auth::split_credentials(payload.rtsp_url.trim());
    if !clean_url.starts_with("rtsp://") && !clean_url.starts_with("rtsps://") {
        return Err(AppError::bad_request(
            "URL kamera harus diawali rtsp:// atau rtsps://",
        ));
    }
    if !(1..=30).contains(&payload.fps) {
        return Err(AppError::bad_request("FPS kamera harus 1-30"));
    }
    if !(5..=120).contains(&payload.batch_idle_secs) {
        return Err(AppError::bad_request(
            "Jeda grouping batch harus 5-120 detik",
        ));
    }
    if let Some(roi) = payload.roi.as_deref().filter(|r| !r.trim().is_empty()) {
        if crate::models::Roi::parse(roi).is_none() {
            return Err(AppError::bad_request(
                "ROI harus 'x1,y1,x2,y2' persen (0-100), mis. 20,40,80,95",
            ));
        }
    }
    if let Some(zones) = payload.exclude_zones.as_deref().filter(|z| !z.trim().is_empty()) {
        if crate::models::Roi::parse_list(zones).is_empty() {
            return Err(AppError::bad_request(
                "Area dikecualikan harus 'x1,y1,x2,y2' persen, dipisah ';'",
            ));
        }
    }
    if let Some(engine) = clean_engine(payload) {
        if !is_supported_engine(&engine) {
            return Err(AppError::bad_request(
                "Mesin LPR harus 'rust', 'fastalpr', 'fastalpr-ocr', atau kosong = ikut global",
            ));
        }
    }
    if let Some(polys) = payload
        .exclude_polygons
        .as_deref()
        .filter(|p| !p.trim().is_empty())
    {
        if crate::models::parse_polygons(polys).is_empty() {
            return Err(AppError::bad_request(
                "Poligon dikecualikan harus 'x,y;x,y;x,y' persen (min 3 titik), poligon dipisah '|'",
            ));
        }
    }
    Ok(())
}

/// URL dibersihkan dari kredensial; kredensial dienkripsi (atau dikosongkan).
fn prepare_payload(
    payload: &CameraPayload,
    encrypted: &[u8],
) -> Result<(String, Option<String>), AppError> {
    let (url, from_url) = crate::camera_auth::split_credentials(payload.rtsp_url.trim());

    let username = payload
        .username
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .or_else(|| from_url.as_ref().map(|c| c.username.clone()));

    let password = payload
        .password
        .clone()
        .or_else(|| from_url.as_ref().map(|c| c.password.clone()))
        .unwrap_or_default();

    match username {
        Some(user) => {
            let enc = crate::camera_auth::encrypt(&user, &password, encrypted)?;
            Ok((url, Some(enc)))
        }
        None => Ok((url, None)),
    }
}

async fn to_response(state: &AppState, camera: Camera) -> CameraResponse {
    let running = state.cameras.running(camera.id).await;
    let age = state.cameras.last_frame_age(camera.id).await;
    let (warn, restart) = crate::handlers::health::thresholds();
    let metrics = crate::metrics::camera(camera.id);
    let status = crate::metrics::camera_status(&metrics, running, age, warn, restart);

    CameraResponse {
        running,
        status: status.to_string(),
        last_frame_age_secs: age,
        camera,
    }
}

#[utoipa::path(
    get,
    path = "/api/cameras",
    responses(
        (status = 200, description = "Daftar kamera", body = [CameraResponse]),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Cameras"
)]
pub async fn list_cameras(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
) -> Result<Json<Vec<CameraResponse>>, AppError> {
    let cameras = sqlx::query_as::<_, Camera>(
        "SELECT id, name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs FROM cameras ORDER BY id",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let mut out = Vec::with_capacity(cameras.len());
    for camera in cameras {
        out.push(to_response(&state, camera).await);
    }

    // URL RTSP sering menyimpan user:password kamera -> jangan bocor ke non-admin.
    if !user.is_admin {
        for camera in &mut out {
            camera.camera.rtsp_url = String::new();
        }
    }

    Ok(Json(out))
}

#[utoipa::path(
    post,
    path = "/api/cameras",
    request_body = CameraPayload,
    responses(
        (status = 200, description = "Kamera dibuat", body = CameraResponse),
        (status = 400, description = "Payload tidak valid atau stream tidak bisa dihubungi", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Cameras"
)]
pub async fn create_camera(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<CameraPayload>,
) -> Result<Json<CameraResponse>, AppError> {
    validate_payload(&payload)?;

    let (clean_url, auth_enc) = prepare_payload(&payload, &state.encryption_key)?;

    // Uji koneksi HARUS memakai URL lengkap dengan kredensial; tanpa itu kamera
    // membalas 401 dan simpan ikut gagal walau konfigurasi benar.
    let test_url = match payload
        .username
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some(user) => crate::camera_auth::compose_url(
            &clean_url,
            user,
            payload.password.as_deref().unwrap_or_default(),
        ),
        None => {
            let (_, from_url) = crate::camera_auth::split_credentials(payload.rtsp_url.trim());
            match from_url {
                Some(creds) => crate::camera_auth::compose_url(&clean_url, &creds.username, &creds.password),
                None => clean_url.clone(),
            }
        }
    };

    validate_rtsp_url(test_url, 8)
        .await
        .map_err(|e| AppError::bad_request(format!("Uji koneksi RTSP gagal: {e}")))?;

    let camera = sqlx::query_as::<_, Camera>(
        r#"
        INSERT INTO cameras (name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        RETURNING id, name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs
        "#,
    )
    .bind(payload.name.trim())
    .bind(&clean_url)
    .bind(payload.fps as i64)
    .bind(payload.enabled)
    .bind(&payload.roi)
    .bind(&payload.exclude_zones)
    .bind(&payload.exclude_polygons)
    .bind(clean_engine(&payload))
    .bind(&auth_enc)
    .bind(payload.display_zoom)
    .bind(payload.batch_enabled)
    .bind(payload.batch_idle_secs as i64)
    .fetch_one(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    state.cameras.sync(&camera).await;
    tracing::info!("[CAM {}] ditambahkan: {}", camera.id, camera.name);

    Ok(Json(to_response(&state, camera).await))
}

#[utoipa::path(
    put,
    path = "/api/cameras/{id}",
    params(("id" = i64, Path, description = "Camera id")),
    request_body = CameraPayload,
    responses(
        (status = 200, description = "Kamera diperbarui", body = CameraResponse),
        (status = 400, description = "Payload tidak valid atau stream tidak bisa dihubungi", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 404, description = "Kamera tidak ditemukan", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Cameras"
)]
pub async fn update_camera(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
    Json(payload): Json<CameraPayload>,
) -> Result<Json<CameraResponse>, AppError> {
    validate_payload(&payload)?;

    // Kredensial lama dipakai bila form tidak mengirim ulang (mis. hanya ubah ROI).
    let existing: Option<Camera> = sqlx::query_as::<_, Camera>(
        "SELECT id, name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs FROM cameras WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let existing = existing.ok_or_else(|| AppError::not_found(format!("Kamera {} tidak ditemukan", id)))?;

    let (clean_url, auth_enc) = prepare_payload(&payload, &state.encryption_key)?;

    // Uji koneksi memakai kredensial dari payload, atau dari yang tersimpan.
    let creds_from_payload = payload
        .username
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|user| (user.to_string(), payload.password.clone().unwrap_or_default()));

    let creds = creds_from_payload.or_else(|| {
        crate::camera_auth::stored_credentials(
            existing.rtsp_auth_enc.as_deref(),
            &state.encryption_key,
        )
    });

    let test_url = match creds {
        Some((user, pass)) => crate::camera_auth::compose_url(&clean_url, &user, &pass),
        None => clean_url.clone(),
    };

    validate_rtsp_url(test_url, 8)
        .await
        .map_err(|e| AppError::bad_request(format!("Uji koneksi RTSP gagal: {e}")))?;

    // Kalau form tidak mengirim kredensial baru, pertahankan yang lama.
    let auth_enc = if auth_enc.is_none() {
        existing.rtsp_auth_enc.clone()
    } else {
        auth_enc
    };

    let camera = sqlx::query_as::<_, Camera>(
        r#"
        UPDATE cameras
        SET name = ?, rtsp_url = ?, fps = ?, enabled = ?, roi = ?, exclude_zones = ?, exclude_polygons = ?, lpr_engine = ?, rtsp_auth_enc = ?, display_zoom = ?, batch_enabled = ?, batch_idle_secs = ?
        WHERE id = ?
        RETURNING id, name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs
        "#,
    )
    .bind(payload.name.trim())
    .bind(&clean_url)
    .bind(payload.fps as i64)
    .bind(payload.enabled)
    .bind(&payload.roi)
    .bind(&payload.exclude_zones)
    .bind(&payload.exclude_polygons)
    .bind(clean_engine(&payload))
    .bind(&auth_enc)
    .bind(payload.display_zoom)
    .bind(payload.batch_enabled)
    .bind(payload.batch_idle_secs as i64)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
    .ok_or_else(|| AppError::not_found(format!("Kamera {} tidak ditemukan", id)))?;

    state.cameras.sync(&camera).await;

    Ok(Json(to_response(&state, camera).await))
}

#[utoipa::path(
    delete,
    path = "/api/cameras/{id}",
    params(("id" = i64, Path, description = "Camera id")),
    responses(
        (status = 200, description = "Kamera dihapus"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 404, description = "Kamera tidak ditemukan", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Cameras"
)]
pub async fn delete_camera(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Riwayat (plate_reads) tetap disimpan; hanya tautan kameranya dilepas supaya
    // DELETE tidak gagal karena foreign key.
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    sqlx::query("UPDATE plate_reads SET camera_id = NULL WHERE camera_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    let deleted = sqlx::query("DELETE FROM cameras WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    if deleted.rows_affected() == 0 {
        tx.rollback().await.ok();
        return Err(AppError::not_found(format!("Kamera {} tidak ditemukan", id)));
    }
    tx.commit()
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    state.cameras.stop(id).await;
    tracing::info!("[CAM {}] dihapus", id);

    Ok(Json(serde_json::json!({ "status": "success" })))
}

#[utoipa::path(
    get,
    path = "/api/cameras/{id}/frame",
    params(("id" = i64, Path, description = "Camera id")),
    responses(
        (status = 200, description = "Satu frame JPEG terakhir", content_type = "image/jpeg"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Kamera tidak aktif / tidak mengirim frame", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Cameras"
)]
/// Ambil satu frame untuk pemilih ROI di UI (drag area analisis).
pub async fn get_camera_frame(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let mut rx = state
        .cameras
        .stream(id)
        .await
        .ok_or_else(|| AppError::not_found(format!("Kamera {} tidak aktif", id)))?;

    let frame = timeout(Duration::from_secs(5), async {
        loop {
            match rx.recv().await {
                Ok(Some(bytes)) => return Some(bytes),
                Ok(None) => return None,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| AppError::not_found("Kamera tidak mengirim frame".to_string()))?;

    Ok(([(header::CONTENT_TYPE, "image/jpeg")], frame).into_response())
}
