//! Helper pembacaan konfigurasi dari environment dengan nilai default.
//!
//! Semua parameter yang sebelumnya hardcoded kini bisa ditimpa lewat env tanpa
//! mengubah perilaku default. Nilai dibaca per panggilan (bukan cache) supaya
//! perubahan env di test/benchmark langsung terlihat; biayanya kecil karena
//! hanya dipanggil di luar inner loop berat.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

static OVERRIDES: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

fn overrides() -> &'static RwLock<HashMap<String, String>> {
    OVERRIDES.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Nilai dari DB (diatur lewat panel Setting), lalu env, lalu None.
pub fn get(name: &str) -> Option<String> {
    if let Ok(map) = overrides().read() {
        if let Some(value) = map.get(name) {
            return Some(value.clone());
        }
    }
    std::env::var(name).ok()
}

/// Terapkan override runtime (tanpa restart). `None` = hapus override.
pub fn set_override(name: &str, value: Option<&str>) {
    let mut map = overrides().write().unwrap_or_else(|e| e.into_inner());
    match value {
        Some(v) => {
            map.insert(name.to_string(), v.to_string());
        }
        None => {
            map.remove(name);
        }
    }
}

/// Muat semua override tersimpan (setting berawalan `tune.`).
pub async fn load_overrides(db: &sqlx::Pool<sqlx::Sqlite>) -> Result<usize, sqlx::Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM settings WHERE key LIKE 'tune.%'")
            .fetch_all(db)
            .await?;

    let mut map = overrides().write().unwrap_or_else(|e| e.into_inner());
    for (key, value) in &rows {
        if let Some(name) = key.strip_prefix("tune.") {
            map.insert(name.to_string(), value.clone());
        }
    }
    Ok(rows.len())
}

pub fn u32_var(name: &str, default: u32) -> u32 {
    get(name)
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(default)
}

pub fn u64_var(name: &str, default: u64) -> u64 {
    get(name)
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

pub fn i64_var(name: &str, default: i64) -> i64 {
    get(name)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(default)
}

pub fn usize_var(name: &str, default: usize) -> usize {
    get(name)
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(default)
}

pub fn f32_var(name: &str, default: f32) -> f32 {
    get(name)
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

pub fn bool_var(name: &str, default: bool) -> bool {
    match get(name) {
        Some(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        None => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_default_when_missing_or_invalid() {
        assert_eq!(u32_var("ALPR_TEST_MISSING_VAR", 7), 7);
        std::env::set_var("ALPR_TEST_BAD_VAR", "bukan-angka");
        assert_eq!(u32_var("ALPR_TEST_BAD_VAR", 9), 9);
        std::env::set_var("ALPR_TEST_GOOD_VAR", "12");
        assert_eq!(u32_var("ALPR_TEST_GOOD_VAR", 9), 12);
        std::env::set_var("ALPR_TEST_BOOL_VAR", "true");
        assert!(bool_var("ALPR_TEST_BOOL_VAR", false));
        std::env::set_var("ALPR_TEST_FLOAT_VAR", "nan");
        assert_eq!(f32_var("ALPR_TEST_FLOAT_VAR", 0.5), 0.5);
    }
}
