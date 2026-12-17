mod actions;
mod auth;
mod camera_auth;
mod cameras;
mod config;
mod crypto;
mod db;
mod error;
mod handlers;
mod lpr;
mod metrics;
mod models;
mod zip_util;
mod openapi;
mod router;
mod rtsp;
mod shutdown;
mod state;
mod validation;

use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, watch};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

use crate::{
    auth::jwt::setup_jwt,
    cameras::CameraSupervisor,
    crypto::get_or_create_key,
    lpr::system::start_lpr_system,
    models::{Camera, PipelineConfig, PlateRead, VideoFrame},
    state::AppState,
};

/// Simpan hanya `keep` file backup terbaru.
fn prune_backups(dir: &str, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((e.path(), meta.modified().ok()?))
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|(_, modified)| *modified);
    for (path, _) in files.iter().take(files.len() - keep) {
        let _ = std::fs::remove_file(path);
    }
}

/// Salin semua file dalam direktori (rekursif, satu level subdir) — dipakai backup.
fn copy_dir_files(src: &str, dst: &std::path::Path) {
    let src_path = std::path::Path::new(src);
    if !src_path.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(dst);
    let Ok(entries) = std::fs::read_dir(src_path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(name) = path.file_name() {
            let _ = std::fs::copy(&path, dst.join(name));
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv::dotenv().ok();

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("alpr_backend=info,ort=warn"));
    tracing_subscriber::registry()
        .with(fmt::layer())
        .with(env_filter)
        .init();

    let db = db::init_db().await?;
    match config::load_overrides(&db).await {
        Ok(count) if count > 0 => tracing::info!("⚙️  {} pengaturan lanjutan dimuat dari DB", count),
        Ok(_) => {}
        Err(e) => tracing::warn!("Gagal memuat pengaturan lanjutan: {}", e),
    }
    let snapshot_dir = std::env::var("SNAPSHOT_DIR").unwrap_or_else(|_| "snapshots".to_string());
    std::fs::create_dir_all(&snapshot_dir).unwrap();

    let (plate_tx, _) = broadcast::channel::<PlateRead>(100);
    let (detection_tx, _) = broadcast::channel::<crate::models::DetectionUpdate>(256);
    // Antrean frame gabungan semua kamera untuk worker inferensi tunggal.
    let (frame_tx, frame_rx) = mpsc::channel::<(
        i64,
        Option<crate::models::Roi>,
        crate::models::Exclusions,
        VideoFrame,
    )>(8);
    let (shutdown_tx, _) = broadcast::channel::<()>(1);

    let trim_snapshots_mb: Option<u64> =
        sqlx::query_scalar!("SELECT value FROM settings WHERE key = 'trim_snapshots_mb'")
            .fetch_optional(&db)
            .await?
            .map(|v| v.parse::<u64>().unwrap_or(0));

    let trim_history_days: Option<u64> =
        sqlx::query_scalar!("SELECT value FROM settings WHERE key = 'trim_history_days'")
            .fetch_optional(&db)
            .await?
            .map(|v| v.parse::<u64>().unwrap_or(0));

    let gate_enabled: bool =
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'gate_enabled'")
            .fetch_optional(&db)
            .await?
            .map(|v| v == "true" || v == "1")
            .unwrap_or(true);

    let webhook_enabled: bool =
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'webhook_enabled'")
            .fetch_optional(&db)
            .await?
            .map(|v| v == "true" || v == "1")
            .unwrap_or(true);

    let min_confidence: f32 =
        sqlx::query_scalar!("SELECT value FROM settings WHERE key = 'min_confidence'")
            .fetch_optional(&db)
            .await?
            .and_then(|v| v.parse::<f32>().ok())
            .and_then(|v| validation::validate_confidence(v).ok())
            .unwrap_or(0.6);

    let (pipeline_config_tx, pipeline_config_rx) =
        watch::channel::<PipelineConfig>(PipelineConfig {
            trim_snapshots_mb,
            trim_history_days,
            min_confidence,
            gate_enabled,
            webhook_enabled,
        });

    let encryption_key = get_or_create_key().unwrap();
    if let Err(e) = camera_auth::migrate_plaintext(&db, &encryption_key).await {
        tracing::error!("[CAM] migrasi kredensial RTSP gagal: {:?}", e);
    }

    let cameras = Arc::new(CameraSupervisor::new(
        frame_tx,
        shutdown_tx.clone(),
        encryption_key.clone(),
    ));

    let db_cameras = sqlx::query_as::<_, Camera>(
        "SELECT id, name, rtsp_url, fps, enabled, roi, exclude_zones, exclude_polygons, lpr_engine, rtsp_auth_enc, display_zoom, batch_enabled, batch_idle_secs FROM cameras ORDER BY id",
    )
    .fetch_all(&db)
    .await?;

    for camera in &db_cameras {
        cameras.sync(camera).await;
    }
    cameras.spawn_watchdog(shutdown_tx.clone());
    tracing::info!(
        "📷 {} kamera terdaftar, {} aktif",
        db_cameras.len(),
        db_cameras.iter().filter(|c| c.enabled).count()
    );

    let lpr_handle = start_lpr_system(
        frame_rx,
        plate_tx.clone(),
        detection_tx.clone(),
        db.clone(),
        encryption_key.clone(),
        snapshot_dir.clone(),
        pipeline_config_rx,
        shutdown_tx.subscribe(),
    );

    // Housekeeping periodik: retensi history + batas ukuran snapshot, keluar dari
    // jalur insert supaya tidak menahan penyimpanan setiap plat.
    {
        let trim_db = db.clone();
        let trim_dir = snapshot_dir.clone();
        // Retensi kandidat UNCONFIRMED (hanya relevan saat STORE_UNCONFIRMED aktif).
        let unconfirmed_hours: Option<u64> = std::env::var("UNCONFIRMED_RETENTION_HOURS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .or(Some(24));
        let trim_cfg = pipeline_config_tx.subscribe();
        tokio::spawn(async move {
            let trim_secs = crate::config::u64_var("TRIM_INTERVAL_SECS", 300).max(10);
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(trim_secs));
            ticker.tick().await; // tick pertama langsung
            loop {
                ticker.tick().await;
                let (mb, days) = {
                    let cfg = trim_cfg.borrow();
                    (cfg.trim_snapshots_mb, cfg.trim_history_days)
                };
                if let Some(days) = days {
                    crate::lpr::services::db::trim_history(days, &trim_db, &trim_dir).await;
                }
                if let Some(hours) = unconfirmed_hours {
                    crate::lpr::services::db::trim_unconfirmed(hours, &trim_db, &trim_dir).await;
                }
                if let Some(mb) = mb {
                    // Snapshot/crop milik deteksi terverifikasi tidak boleh terhapus.
                    let protected =
                        crate::lpr::services::db::protected_files(&trim_db).await;
                    crate::lpr::services::snapshot::trim_protecting(&trim_dir, mb, protected).await;
                }
            }
        });
    }

    // Backup SQLite harian: checkpoint WAL lalu salin file DB, simpan 7 terakhir.
    if let Ok(backup_dir) = std::env::var("BACKUP_DIR") {
        let backup_db = db.clone();
        tokio::spawn(async move {
            let _ = std::fs::create_dir_all(&backup_dir);
            let db_path = std::env::var("DATABASE_URL")
                .unwrap_or_default()
                .trim_start_matches("sqlite://")
                .split('?')
                .next()
                .unwrap_or_default()
                .to_string();

            let backup_secs = crate::config::u64_var("BACKUP_INTERVAL_SECS", 86_400).max(60);
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(backup_secs));
            loop {
                ticker.tick().await;

                if db_path.is_empty() {
                    tracing::warn!("[BACKUP] DATABASE_URL tidak dikenali, backup dilewati");
                    break;
                }

                let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
                let target = format!("{backup_dir}/anpr-{stamp}.db");

                // Cara 1 (disarankan): VACUUM INTO — snapshot konsisten walau DB aktif.
                let vacuum = sqlx::query("VACUUM INTO ?1")
                    .bind(&target)
                    .execute(&backup_db)
                    .await;

                if let Err(err) = vacuum {
                    tracing::warn!(
                        "[BACKUP] VACUUM INTO gagal ({}), fallback ke checkpoint + copy",
                        err
                    );
                    let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                        .execute(&backup_db)
                        .await;
                    if let Err(e) = std::fs::copy(&db_path, &target) {
                        tracing::error!("[BACKUP] gagal menyalin DB: {}", e);
                    }
                }

                match std::fs::metadata(&target) {
                    Ok(meta) => tracing::info!("[BACKUP] {} ({} KB)", target, meta.len() / 1024),
                    Err(e) => tracing::error!("[BACKUP] hasil backup tidak ditemukan: {}", e),
                }

                // Cek integritas database aktif (dan laporkan bila rusak).
                match sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
                    .fetch_one(&backup_db)
                    .await
                {
                    Ok(result) if result == "ok" => tracing::debug!("[BACKUP] integrity_check: ok"),
                    Ok(result) => tracing::error!("[BACKUP] integrity_check: {}", result),
                    Err(e) => tracing::error!("[BACKUP] integrity_check gagal dijalankan: {}", e),
                }

                // Kunci enkripsi wajib ikut backup, kalau tidak kredensial kamera
                // tidak bisa didekripsi saat restore.
                let key_dir = std::path::Path::new(&backup_dir).join("keys");
                let _ = std::fs::create_dir_all(&key_dir);
                for (env, default) in [
                    ("PRIV_KEY_PATH", "data/keys/ed_private.pem"),
                    ("PUB_KEY_PATH", "data/keys/ed_public.pem"),
                ] {
                    let source = std::env::var(env).unwrap_or_else(|_| default.to_string());
                    if let Some(name) = std::path::Path::new(&source).file_name() {
                        let _ = std::fs::copy(&source, key_dir.join(name));
                    }
                }
                let enc_key = "data/keys/encryption_key.txt";
                if std::path::Path::new(enc_key).exists() {
                    let _ = std::fs::copy(enc_key, key_dir.join("encryption_key.txt"));
                }

                // Model OCR kustom + logo branding ikut backup (tidak ada di DB).
                let models_src = std::env::var("MODELS_DIR")
                    .unwrap_or_else(|_| "data/models".to_string());
                copy_dir_files(&models_src, &std::path::Path::new(&backup_dir).join("models"));
                let branding_src = std::env::var("BRANDING_DIR")
                    .unwrap_or_else(|_| "data/branding".to_string());
                copy_dir_files(&branding_src, &std::path::Path::new(&backup_dir).join("branding"));

                prune_backups(&backup_dir, crate::config::usize_var("BACKUP_KEEP", 7).max(1));
            }
        });
    }

    let state = AppState {
        db: db.clone(),
        plate_tx,
        detection_tx,
        pipeline_config_tx,
        cameras: cameras.clone(),
        login_attempts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        jwt: setup_jwt(),
        encryption_key,
        snapshot_dir: snapshot_dir.clone(),
    };

    let app = router::build_router(state);

    let server_addr = std::env::var("SERVER_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
    let listener = tokio::net::TcpListener::bind(&server_addr).await?;
    tracing::info!("🚀 Backend running on http://{}", server_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown::shutdown_signal(shutdown_tx.clone()))
        .await?;

    tracing::info!("Cleaning up active background channels and DB connections...");
    let _ = shutdown_tx.send(());
    let _ = lpr_handle.await;
    db.close().await;
    tracing::info!("👋 Shutdown complete. Goodbye!");

    Ok(())
}
