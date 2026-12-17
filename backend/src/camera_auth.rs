//! Penanganan kredensial RTSP: strip dari URL, enkripsi di DB, rakit kembali saat dipakai.

use sqlx::{Pool, Sqlite};

use crate::{crypto, error::AppError, models::Camera};

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

/// Pisahkan `rtsp://user:pass@host/path` menjadi (url tanpa kredensial, kredensial).
pub fn split_credentials(url: &str) -> (String, Option<Credentials>) {
    let Some(scheme_end) = url.find("://") else {
        return (url.to_string(), None);
    };
    let after_scheme = scheme_end + 3;
    let Some(at) = url[after_scheme..].find('@') else {
        return (url.to_string(), None);
    };
    let at = after_scheme + at;

    let userinfo = &url[after_scheme..at];
    let (username, password) = match userinfo.split_once(':') {
        Some((u, p)) => (u.to_string(), p.to_string()),
        None => (userinfo.to_string(), String::new()),
    };

    let clean = format!("{}{}", &url[..after_scheme], &url[at + 1..]);
    let creds = Credentials { username, password };
    (clean, Some(creds))
}

/// Enkripsi kredensial untuk disimpan.
pub fn encrypt(username: &str, password: &str, key: &[u8]) -> Result<String, AppError> {
    let creds = Credentials {
        username: username.to_string(),
        password: password.to_string(),
    };
    let json = serde_json::to_string(&creds)
        .map_err(|e| AppError::internal(format!("gagal serialisasi kredensial: {e}")))?;
    crypto::encrypt_data(&json, key)
}

/// Rakit URL dengan kredensial eksplisit (dipakai untuk uji koneksi).
pub fn compose_url(clean_url: &str, username: &str, password: &str) -> String {
    let Some(scheme_end) = clean_url.find("://") else {
        return clean_url.to_string();
    };
    let auth = if password.is_empty() {
        username.to_string()
    } else {
        format!("{username}:{password}")
    };
    format!(
        "{}{}@{}",
        &clean_url[..scheme_end + 3],
        auth,
        &clean_url[scheme_end + 3..]
    )
}

/// Kredensial tersimpan (didekripsi) dari satu kamera.
pub fn stored_credentials(encrypted: Option<&str>, key: &[u8]) -> Option<(String, String)> {
    let enc = encrypted.filter(|v| !v.is_empty())?;
    let json = crypto::decrypt_data(enc, key).ok()?;
    let creds: Credentials = serde_json::from_str(&json).ok()?;
    Some((creds.username, creds.password))
}

/// Rakit URL siap pakai untuk pipeline (dengan kredensial kalau ada).
pub fn build_url(camera: &Camera, key: &[u8]) -> String {
    let Some(enc) = camera.rtsp_auth_enc.as_deref().filter(|v| !v.is_empty()) else {
        return camera.rtsp_url.clone();
    };

    let Ok(json) = crypto::decrypt_data(enc, key) else {
        tracing::error!("[CAM {}] gagal dekripsi kredensial RTSP", camera.id);
        return camera.rtsp_url.clone();
    };
    let Ok(creds) = serde_json::from_str::<Credentials>(&json) else {
        return camera.rtsp_url.clone();
    };

    let Some(scheme_end) = camera.rtsp_url.find("://") else {
        return camera.rtsp_url.clone();
    };
    let after_scheme = scheme_end + 3;
    let auth = if creds.password.is_empty() {
        creds.username.clone()
    } else {
        format!("{}:{}", creds.username, creds.password)
    };

    format!(
        "{}{}@{}",
        &camera.rtsp_url[..after_scheme],
        auth,
        &camera.rtsp_url[after_scheme..]
    )
}

/// Migrasi sekali jalan: URL lama yang masih memuat kredensial plaintext dipindahkan
/// ke kolom terenkripsi.
pub async fn migrate_plaintext(db: &Pool<Sqlite>, key: &[u8]) -> Result<(), AppError> {
    let cameras: Vec<Camera> = sqlx::query_as::<_, Camera>(
        "SELECT id, name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs FROM cameras",
    )
    .fetch_all(db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    for camera in cameras {
        if camera.rtsp_auth_enc.is_some() {
            continue;
        }
        let (clean, Some(creds)) = split_credentials(&camera.rtsp_url) else {
            continue;
        };

        let enc = encrypt(&creds.username, &creds.password, key)?;
        sqlx::query("UPDATE cameras SET rtsp_url = ?, rtsp_auth_enc = ? WHERE id = ?")
            .bind(&clean)
            .bind(&enc)
            .bind(camera.id)
            .execute(db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;

        tracing::info!(
            "[CAM {}] kredensial RTSP dipindah dari URL ke kolom terenkripsi",
            camera.id
        );
    }

    Ok(())
}
