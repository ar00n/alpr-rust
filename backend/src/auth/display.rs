//! Display key: kredensial read-only berumur panjang untuk halaman /display.
//!
//! Bukan JWT: hanya string acak di tabel settings, hanya boleh dipakai untuk
//! GET pada endpoint baca (kamera, history, snapshot, stream, health).

use sqlx::{Pool, Sqlite};

use crate::error::AppError;

pub const KEY_SETTING: &str = "display_key";
pub const HEADER: &str = "x-display-key";

/// Prefix path yang boleh diakses dengan display key (semua hanya GET).
pub const ALLOWED_PREFIXES: &[&str] = &[
    "/api/cameras",
    "/api/history",
    "/api/snapshot",
    "/api/stream",
    "/api/health",
    "/api/display-config",
    "/api/ws",
];

pub fn generate() -> String {
    let buf: [u8; 24] = rand::random();
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn load(db: &Pool<Sqlite>) -> Result<Option<String>, AppError> {
    let key: Option<String> =
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
            .bind(KEY_SETTING)
            .fetch_optional(db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(key.filter(|k| !k.trim().is_empty()))
}

pub async fn store(db: &Pool<Sqlite>, key: &str) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO settings (key, value) VALUES (?, ?)
        ON CONFLICT(key) DO UPDATE SET value = excluded.value
        "#,
    )
    .bind(KEY_SETTING)
    .bind(key)
    .execute(db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(())
}

/// Apakah key cocok dan request-nya termasuk yang diizinkan (GET + prefix baca).
pub async fn authorize(db: &Pool<Sqlite>, provided: &str, path: &str, method_get: bool) -> bool {
    if !method_get {
        return false;
    }
    if !ALLOWED_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return false;
    }

    match load(db).await {
        Ok(Some(key)) => key == provided,
        _ => false,
    }
}
