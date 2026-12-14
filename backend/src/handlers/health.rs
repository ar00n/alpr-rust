use axum::extract::State;
use axum::response::IntoResponse;
use axum::Json;

use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/health",
    responses((status = 200, description = "Status runtime ringkas")),
    tag = "Health"
)]
/// Endpoint tanpa auth untuk Docker HEALTHCHECK / monitoring.
pub async fn health(State(state): State<AppState>) -> impl IntoResponse {
    let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();

    let (total, running, stale) = state.cameras.summary().await;
    let (warn_secs, restart_secs) = thresholds();

    let cameras = state.cameras.list_statuses(warn_secs, restart_secs).await;
    let offline = cameras.iter().filter(|c| c.status == "offline").count();
    let degraded = cameras.iter().filter(|c| c.status == "degraded").count();

    let status = if !db_ok || offline > 0 {
        "degraded"
    } else if total > 0 && running == 0 {
        "degraded"
    } else if degraded > 0 {
        "degraded"
    } else {
        "ok"
    };

    let code = if status == "ok" { 200 } else { 503 };

    (
        axum::http::StatusCode::from_u16(code).unwrap(),
        Json(serde_json::json!({
            "status": status,
            "db": db_ok,
            "cameras": {
                "total": total,
                "running": running,
                "stale": stale,
                "offline": offline,
                "degraded": degraded,
                "detail": cameras,
            },
            "metrics": crate::metrics::snapshot(),
        })),
    )
}

#[utoipa::path(
    get,
    path = "/api/stats",
    responses((status = 200, description = "Counter runtime")),
    security(("bearer_auth" = [])),
    tag = "Health"
)]
pub async fn stats() -> Json<serde_json::Value> {
    Json(crate::metrics::snapshot())
}

#[utoipa::path(
    get,
    path = "/api/ready",
    responses(
        (status = 200, description = "Siap melayani"),
        (status = 503, description = "Belum siap (DB atau kamera)")
    ),
    tag = "Health"
)]
/// Readiness: dipakai Docker HEALTHCHECK. Berbeda dari /api/health yang detail.
pub async fn ready(State(state): State<AppState>) -> impl IntoResponse {
    let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();

    let (total, running, _) = state.cameras.summary().await;
    // Tanpa kamera terdaftar tetap dianggap siap (monitoring-only / baru setup).
    let cameras_ok = total == 0 || running > 0;

    let code = if db_ok && cameras_ok { 200 } else { 503 };
    (
        axum::http::StatusCode::from_u16(code).unwrap(),
        Json(serde_json::json!({ "ready": db_ok && cameras_ok, "db": db_ok, "cameras_running": running })),
    )
}

/// Ambang status kamera (detik). Bisa diatur lewat env.
pub fn thresholds() -> (u64, u64) {
    let warn = std::env::var("RTSP_STALE_WARNING_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(15);
    let restart = std::env::var("RTSP_STALE_RESTART_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30);
    (warn, restart.max(warn + 1))
}
