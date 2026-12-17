use std::time::Duration;

use axum::Json;
use axum::extract::State;

use crate::state::AppState;

/// Baca /proc/stat -> (busy, total) jiffies CPU.
fn cpu_sample() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let line = stat.lines().find(|l| l.starts_with("cpu "))?;
    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse().ok())
        .collect();
    if values.len() < 4 {
        return None;
    }

    let total: u64 = values.iter().sum();
    let idle = values[3] + values.get(4).copied().unwrap_or(0);
    Some((total.saturating_sub(idle), total))
}

fn cores() -> Option<usize> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    Some(
        stat.lines()
            .filter(|l| l.starts_with("cpu") && !l.starts_with("cpu "))
            .count(),
    )
}

fn loadavg() -> Option<(f64, f64, f64)> {
    let raw = std::fs::read_to_string("/proc/loadavg").ok()?;
    let mut parts = raw.split_whitespace();
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

fn memory() -> Option<(u64, u64)> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let read = |key: &str| -> Option<u64> {
        info.lines()
            .find(|l| l.starts_with(key))?
            .split_whitespace()
            .nth(1)?
            .parse::<u64>()
            .ok()
    };
    let total_kb = read("MemTotal:")?;
    let available_kb = read("MemAvailable:")?;
    Some((total_kb / 1024, available_kb / 1024))
}

fn process_rss_mb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = status
        .lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some(kb / 1024)
}

fn dir_size_bytes(path: &str) -> (u64, u64) {
    fn walk(dir: &std::path::Path, total: &mut u64, files: &mut u64) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                walk(&entry.path(), total, files);
            } else {
                *total += meta.len();
                *files += 1;
            }
        }
    }

    let mut total = 0;
    let mut files = 0;
    walk(std::path::Path::new(path), &mut total, &mut files);
    (total, files)
}

fn db_bytes() -> u64 {
    let url = std::env::var("DATABASE_URL").unwrap_or_default();
    let path = url
        .trim_start_matches("sqlite://")
        .split('?')
        .next()
        .unwrap_or_default()
        .to_string();
    if path.is_empty() {
        return 0;
    }

    ["", "-wal", "-shm"]
        .iter()
        .filter_map(|suffix| std::fs::metadata(format!("{path}{suffix}")).ok())
        .map(|meta| meta.len())
        .sum()
}

fn disk_usage(path: &str) -> Option<(u64, u64, u64)> {
    // `df -k` tersedia di image runtime (coreutils); tanpa dependency tambahan.
    let output = std::process::Command::new("df")
        .arg("-k")
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().nth(1)?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    if fields.len() < 4 {
        return None;
    }

    let kb = |value: &str| value.parse::<u64>().ok().map(|v| v / 1024);
    Some((kb(fields[1])?, kb(fields[2])?, kb(fields[3])?))
}

#[utoipa::path(
    get,
    path = "/api/diagnostics",
    responses(
        (status = 200, description = "Diagnostik sistem & pipeline"),
        (status = 401, description = "Unauthorized")
    ),
    security(("bearer_auth" = [])),
    tag = "Health"
)]
pub async fn diagnostics(State(state): State<AppState>) -> Json<serde_json::Value> {
    let (warn_secs, restart_secs) = crate::handlers::health::thresholds();
    let cameras = state.cameras.list_statuses(warn_secs, restart_secs).await;

    // CPU: dua sampel dengan jeda singkat.
    let first = cpu_sample();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let second = cpu_sample();
    let cpu_percent = match (first, second) {
        (Some((busy1, total1)), Some((busy2, total2))) => {
            let d_total = total2.saturating_sub(total1);
            let d_busy = busy2.saturating_sub(busy1);
            if d_total == 0 {
                None
            } else {
                Some((d_busy as f64 * 100.0 / d_total as f64 * 10.0).round() / 10.0)
            }
        }
        _ => None,
    };

    let snapshot_dir = std::env::var("SNAPSHOT_DIR").unwrap_or_else(|_| "snapshots".to_string());
    let snapshot_path = snapshot_dir.clone();
    let (snapshot_bytes, snapshot_files) =
        tokio::task::spawn_blocking(move || dir_size_bytes(&snapshot_path))
            .await
            .unwrap_or((0, 0));

    let disk_root = std::env::var("DATA_DIR_PATH").unwrap_or_else(|_| "/app".to_string());

    // Ringkasan akurasi: 14 hari terakhir (per tanggal/engine/kamera) dan per model OCR (30 hari).
    let daily: Vec<(String, String, Option<i64>, i64, i64, i64, i64, i64)> = sqlx::query_as(
        r#"
        SELECT date(timestamp) AS d,
               COALESCE(engine, '?') AS eng,
               camera_id,
               COUNT(*) AS total,
               COALESCE(SUM(CASE WHEN is_correct = 1 THEN 1 ELSE 0 END), 0) AS verified,
               COALESCE(SUM(CASE WHEN is_correct = 0 AND COALESCE(corrected_plate, '') NOT LIKE '%?%' THEN 1 ELSE 0 END), 0) AS corrected,
               COALESCE(SUM(CASE WHEN detection_status = 'UNCERTAIN' OR corrected_plate LIKE '%?%' THEN 1 ELSE 0 END), 0) AS uncertain,
               COALESCE(SUM(CASE WHEN is_correct IS NULL AND COALESCE(verification_status, '') <> 'UNVERIFIABLE' THEN 1 ELSE 0 END), 0) AS unverified
        FROM plate_reads
        WHERE timestamp >= datetime('now', '-14 day')
        GROUP BY d, eng, camera_id
        ORDER BY d DESC, eng, camera_id
        LIMIT 300
        "#,
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let by_model: Vec<(String, i64, i64, i64, i64)> = sqlx::query_as(
        r#"
        SELECT COALESCE(ocr_model, engine, '?') AS m,
               COUNT(*) AS labeled,
               COALESCE(SUM(CASE WHEN is_correct = 1 THEN 1 ELSE 0 END), 0) AS verified,
               COALESCE(SUM(CASE WHEN is_correct = 0 AND COALESCE(corrected_plate, '') NOT LIKE '%?%' THEN 1 ELSE 0 END), 0) AS corrected,
               COALESCE(SUM(CASE WHEN detection_status = 'UNCERTAIN' OR corrected_plate LIKE '%?%' THEN 1 ELSE 0 END), 0) AS uncertain
        FROM plate_reads
        WHERE is_correct IS NOT NULL AND timestamp >= datetime('now', '-30 day')
        GROUP BY m
        ORDER BY labeled DESC
        LIMIT 20
        "#,
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let accuracy_daily: Vec<serde_json::Value> = daily
        .into_iter()
        .map(
            |(date, engine, camera_id, total, verified, corrected, uncertain, unverified)| {
                serde_json::json!({
                    "date": date,
                    "engine": engine,
                    "camera_id": camera_id,
                    "total": total,
                    "verified": verified,
                    "corrected": corrected,
                    "uncertain": uncertain,
                    "unverified": unverified,
                })
            },
        )
        .collect();
    let accuracy_models: Vec<serde_json::Value> = by_model
        .into_iter()
        .map(|(model, labeled, verified, corrected, uncertain)| {
            serde_json::json!({
                "model": model,
                "labeled": labeled,
                "verified": verified,
                "corrected": corrected,
                "uncertain": uncertain,
            })
        })
        .collect();

    Json(serde_json::json!({
        "status": if cameras.iter().any(|c| c.status == "offline") { "degraded" } else { "ok" },
        "uptime_secs": crate::metrics::uptime_secs(),
        "cpu": {
            "percent": cpu_percent,
            "cores": cores(),
            "load": loadavg().map(|(a, b, c)| serde_json::json!({"1m": a, "5m": b, "15m": c})),
        },
        "memory": {
            "total_mb": memory().map(|(t, _)| t),
            "available_mb": memory().map(|(_, a)| a),
            "process_rss_mb": process_rss_mb(),
        },
        "disk": disk_usage(&disk_root).map(|(total, used, free)| serde_json::json!({
            "total_mb": total, "used_mb": used, "free_mb": free,
            "used_pct": if total == 0 { 0.0 } else { (used as f64 * 100.0 / total as f64 * 10.0).round() / 10.0 },
        })),
        "storage": {
            "db_bytes": db_bytes(),
            "snapshot_bytes": snapshot_bytes,
            "snapshot_files": snapshot_files,
            "snapshot_dir": snapshot_dir,
        },
        "cameras": cameras,
        "funnel": crate::metrics::funnel_json(),
        "rejections": crate::metrics::rejections_json(),
        "per_camera": crate::metrics::per_camera_json(),
        "accuracy_daily": accuracy_daily,
        "accuracy_models": accuracy_models,
    }))
}
