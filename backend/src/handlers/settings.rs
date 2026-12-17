use axum::{extract::State, Extension, Json};

use crate::{
    error::{AppError, AppErrorResponse},
    models::{
        GateEnabledPayload, UpdateMinConfidencePayload, UpdateTrimHistoryPayload,
        UpdateTrimSnapshotsPayload, UpscaleEnabledPayload, User, WebhookEnabledPayload,
    },
    state::AppState,
};

async fn update_db_setting(
    db: &sqlx::Pool<sqlx::Sqlite>,
    key: &str,
    value: Option<String>,
) -> Result<(), AppError> {
    sqlx::query!(
        r#"
            INSERT INTO settings (key, value)
            VALUES (?, ?)
            ON CONFLICT(key)
            DO UPDATE SET value = excluded.value
        "#,
        key,
        value
    )
    .execute(db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(())
}

#[utoipa::path(
    put,
    path = "/api/settings/trim_snapshots",
    request_body = UpdateTrimSnapshotsPayload,
    responses(
        (status = 200, description = "Snapshot MB trim limit updated successfully", body = Object),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn update_trim_snapshots(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<UpdateTrimSnapshotsPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    let value_str = payload.trim_snapshots_mb.map(|v| v.to_string());

    update_db_setting(&state.db, "trim_snapshots_mb", value_str).await?;

    state.pipeline_config_tx.send_modify(|config| {
        config.trim_snapshots_mb = payload.trim_snapshots_mb;
    });

    Ok(Json(serde_json::json!({
        "status": "success",
        "trim_snapshots_mb": payload.trim_snapshots_mb
    })))
}

#[utoipa::path(
    get,
    path = "/api/settings/trim_snapshots",
    responses(
        (status = 200, description = "Current snapshot MB trim limit", body = UpdateTrimSnapshotsPayload),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn get_trim_snapshots(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<UpdateTrimSnapshotsPayload>, AppError> {
    let trim_snapshots_mb = state.pipeline_config_tx.borrow().trim_snapshots_mb;
    Ok(Json(UpdateTrimSnapshotsPayload { trim_snapshots_mb }))
}

#[utoipa::path(
    put,
    path = "/api/settings/trim_history",
    request_body = UpdateTrimHistoryPayload,
    responses(
        (status = 200, description = "History days trim limit updated successfully", body = Object),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn update_trim_history(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<UpdateTrimHistoryPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    let value_str = payload.trim_history_days.map(|v| v.to_string());

    update_db_setting(&state.db, "trim_history_days", value_str).await?;

    state.pipeline_config_tx.send_modify(|config| {
        config.trim_history_days = payload.trim_history_days;
    });

    Ok(Json(serde_json::json!({
        "status": "success",
        "trim_history_days": payload.trim_history_days
    })))
}

#[utoipa::path(
    get,
    path = "/api/settings/trim_history",
    responses(
        (status = 200, description = "Current history days trim limit", body = UpdateTrimHistoryPayload),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn get_trim_history(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<UpdateTrimHistoryPayload>, AppError> {
    let trim_history_days = state.pipeline_config_tx.borrow().trim_history_days;
    Ok(Json(UpdateTrimHistoryPayload { trim_history_days }))
}

#[utoipa::path(
    put,
    path = "/api/settings/min-confidence",
    request_body = UpdateMinConfidencePayload,
    responses(
        (status = 200, description = "Minimum confidence updated successfully", body = Object),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn update_min_confidence(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<UpdateMinConfidencePayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    let min_confidence =
        crate::validation::validate_confidence(payload.min_confidence).map_err(AppError::bad_request)?;

    update_db_setting(
        &state.db,
        "min_confidence",
        Some(min_confidence.to_string()),
    )
    .await?;

    state.pipeline_config_tx.send_modify(|config| {
        config.min_confidence = min_confidence;
    });

    Ok(Json(
        serde_json::json!({"status": "success", "min_confidence": min_confidence}),
    ))
}

#[utoipa::path(
    get,
    path = "/api/settings/min-confidence",
    responses(
        (status = 200, description = "Current processing framerate", body = UpdateMinConfidencePayload),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn get_min_confidence(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<UpdateMinConfidencePayload>, AppError> {
    let min_confidence = state.pipeline_config_tx.borrow().min_confidence;
    Ok(Json(UpdateMinConfidencePayload { min_confidence }))
}

#[utoipa::path(
    get,
    path = "/api/settings/gate",
    responses(
        (status = 200, description = "Status saklar trigger gerbang/webhook", body = GateEnabledPayload),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn get_gate_enabled(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Json<GateEnabledPayload> {
    Json(GateEnabledPayload {
        gate_enabled: state.pipeline_config_tx.borrow().gate_enabled,
    })
}

#[utoipa::path(
    put,
    path = "/api/settings/gate",
    request_body = GateEnabledPayload,
    responses(
        (status = 200, description = "Saklar diperbarui", body = Object),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Settings"
)]
pub async fn update_gate_enabled(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<GateEnabledPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    update_db_setting(&state.db, "gate_enabled", Some(payload.gate_enabled.to_string())).await?;

    state
        .pipeline_config_tx
        .send_modify(|config| config.gate_enabled = payload.gate_enabled);

    tracing::info!(
        "[GATE] trigger {}",
        if payload.gate_enabled { "diaktifkan" } else { "dimatikan" }
    );

    Ok(Json(
        serde_json::json!({"status": "success", "gate_enabled": payload.gate_enabled}),
    ))
}

#[utoipa::path(
    get,
    path = "/api/settings/webhook",
    responses(
        (status = 200, description = "Status saklar webhook", body = WebhookEnabledPayload),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn get_webhook_enabled(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Json<WebhookEnabledPayload> {
    Json(WebhookEnabledPayload {
        webhook_enabled: state.pipeline_config_tx.borrow().webhook_enabled,
    })
}

#[utoipa::path(
    put,
    path = "/api/settings/webhook",
    request_body = WebhookEnabledPayload,
    responses(
        (status = 200, description = "Saklar webhook diperbarui", body = Object),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn update_webhook_enabled(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<WebhookEnabledPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    update_db_setting(&state.db, "webhook_enabled", Some(payload.webhook_enabled.to_string())).await?;

    state
        .pipeline_config_tx
        .send_modify(|config| config.webhook_enabled = payload.webhook_enabled);

    tracing::info!(
        "[WEBHOOK] trigger {}",
        if payload.webhook_enabled { "diaktifkan" } else { "dimatikan" }
    );

    Ok(Json(
        serde_json::json!({"status": "success", "webhook_enabled": payload.webhook_enabled}),
    ))
}

#[utoipa::path(
    get,
    path = "/api/settings/upscale",
    responses(
        (status = 200, description = "Status saklar enhanced crop", body = UpscaleEnabledPayload),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn get_upscale_enabled(
    State(_state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Json<UpscaleEnabledPayload> {
    Json(UpscaleEnabledPayload {
        upscale_enabled: crate::config::bool_var("UPSCALE_ENABLED", false),
    })
}

#[utoipa::path(
    put,
    path = "/api/settings/upscale",
    request_body = UpscaleEnabledPayload,
    responses(
        (status = 200, description = "Saklar enhanced crop diperbarui", body = Object),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden (Admin only)", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Settings"
)]
pub async fn update_upscale_enabled(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<UpscaleEnabledPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    let value = payload.upscale_enabled.to_string();
    update_db_setting(&state.db, "tune.UPSCALE_ENABLED", Some(value.clone())).await?;
    crate::config::set_override("UPSCALE_ENABLED", Some(&value));
    tracing::info!(
        "[UPSCALE] enhanced crop {}",
        if payload.upscale_enabled { "diaktifkan" } else { "dimatikan" }
    );
    Ok(Json(serde_json::json!({
        "status": "success",
        "upscale_enabled": payload.upscale_enabled
    })))
}

#[cfg(test)]
mod tests {
    use crate::models::UpscaleEnabledPayload;

    #[test]
    fn upscale_payload_uses_stable_api_field_name() {
        let payload = UpscaleEnabledPayload {
            upscale_enabled: false,
        };
        let json = serde_json::to_value(payload).unwrap();
        assert_eq!(json["upscale_enabled"], false);
    }
}
