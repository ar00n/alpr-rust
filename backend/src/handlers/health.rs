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

    let status = if !db_ok {
        "degraded"
    } else if total > 0 && running == 0 {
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
            "cameras": { "total": total, "running": running, "stale": stale },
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
