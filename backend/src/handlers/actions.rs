use axum::{
    extract::{Path, State},
    Extension, Json,
};
use reqwest::{Method, Url};
use std::net::IpAddr;

use crate::{
    actions::{execute_action, is_ip_allowed, ActionContext},
    crypto::encrypt_data,
    error::{AppError, AppErrorResponse},
    lpr::services::gate::record_action_result,
    models::{
        CreateCustomAction, CustomActionResponse, TestActionHistoryItem, TestActionHistoryPayload,
        TestActionHistoryResponse, TestActionResponse, User,
    },
    state::AppState,
};

#[utoipa::path(
    post,
    path = "/api/custom-actions",
    request_body = CreateCustomAction,
    responses(
        (status = 200, description = "Custom action created successfully", body = CustomActionResponse),
        (status = 400, description = "Invalid input", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
pub async fn add_custom_action(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Json(payload): Json<CreateCustomAction>,
) -> Result<Json<CustomActionResponse>, AppError> {
    let url = Url::parse(&payload.url).map_err(|_| AppError::bad_request("Invalid URL format"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::bad_request(
            "Only HTTP and HTTPS action URLs are supported",
        ));
    }

    if !crate::actions::allow_private_webhooks() {
        if let Some(host_str) = url.host_str() {
            if let Ok(ip) = host_str.parse::<IpAddr>() {
                if !is_ip_allowed(ip) {
                    return Err(AppError::forbidden(
                        "URL points to a restricted IP address. Untuk gateway di jaringan lokal, set WEBHOOK_ALLOW_PRIVATE=true di .env lalu restart backend.",
                    ));
                }
            }
        }
    }

    Method::from_bytes(payload.method.to_uppercase().as_bytes())
        .map_err(|_| AppError::bad_request("Invalid HTTP method"))?;

    let kind = payload
        .kind
        .as_deref()
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| !k.is_empty())
        .unwrap_or_else(|| "gate".to_string());
    if kind != "gate" && kind != "webhook" {
        return Err(AppError::bad_request("kind harus 'gate' atau 'webhook'"));
    }

    // --- ENCRYPTION ---
    // Convert and encrypt auth_data if it is provided
    let auth_data_str = match payload.auth_data.as_ref() {
        Some(v) => {
            let json_str = v.to_string();
            let encrypted = encrypt_data(&json_str, &state.encryption_key)?;
            Some(encrypted)
        }
        None => None,
    };

    let headers_str = payload.headers.as_ref().map(|v| v.to_string());

    let delay = crate::validation::validate_delay(payload.delay_seconds.unwrap_or(0))
        .map_err(AppError::bad_request)?;

    let action_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO custom_actions (
            name, method, url, auth_type, auth_data, headers, body_template, delay_seconds, kind, camera_id
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        RETURNING id
        "#,
    )
    .bind(&payload.name)
    .bind(&payload.method)
    .bind(&payload.url)
    .bind(&payload.auth_type)
    .bind(&auth_data_str)
    .bind(&headers_str)
    .bind(&payload.body_template)
    .bind(delay)
    .bind(&kind)
    .bind(payload.camera_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(Json(CustomActionResponse {
        id: action_id,
        name: payload.name,
        method: payload.method,
        url: payload.url,
        auth_type: payload.auth_type,
        headers: payload.headers,
        body_template: payload.body_template,
        delay_seconds: Some(delay),
        kind,
        camera_id: payload.camera_id,
        enabled: true,
        last_status: None,
        last_ok: None,
        last_error: None,
        last_response: None,
        last_run_at: None,
    }))
}

#[utoipa::path(
    post,
    path = "/api/custom-actions/test",
    request_body = CreateCustomAction,
    responses(
        (status = 200, description = "Action executed successfully", body = TestActionResponse),
        (status = 400, description = "Invalid input or Execution failed", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
pub async fn test_custom_action(
    Extension(_user): Extension<User>,
    Json(payload): Json<CreateCustomAction>,
) -> Result<Json<TestActionResponse>, AppError> {
    // Support sleeping on tests too so users know it works
    let delay = crate::validation::validate_delay(payload.delay_seconds.unwrap_or(0))
        .map_err(AppError::bad_request)?;
    if delay > 0 {
        tokio::time::sleep(std::time::Duration::from_secs(delay as u64)).await;
    }

    let (status, body) = execute_action(
        &payload.url,
        &payload.method,
        payload.body_template.as_deref(),
        payload.headers.as_ref(),
        &payload.auth_type,
        payload.auth_data.as_ref(),
        &crate::actions::ActionContext::sample(),
        payload
            .kind
            .as_deref()
            .map(|k| k.eq_ignore_ascii_case("webhook"))
            .unwrap_or(false),
    )
    .await?;

    Ok(Json(TestActionResponse { status, body }))
}

struct SavedAction {
    name: String,
    method: String,
    url: String,
    auth_type: String,
    auth_data: Option<serde_json::Value>,
    headers: Option<serde_json::Value>,
    body_template: Option<String>,
    kind: String,
}

async fn load_saved_action(state: &AppState, id: i64) -> Result<SavedAction, AppError> {
    let row: Option<(
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    )> = sqlx::query_as(
        "SELECT name, method, url, auth_type, auth_data, headers, body_template, kind FROM custom_actions WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let Some((name, method, url, auth_type, auth_data_raw, headers_raw, body_template, kind)) = row
    else {
        return Err(AppError::not_found(format!("Action {} tidak ditemukan", id)));
    };

    let auth_data = match auth_data_raw.as_deref().filter(|s| !s.is_empty()) {
        Some(data) => {
            let decrypted = crate::crypto::decrypt_data(data, &state.encryption_key)?;
            Some(
                serde_json::from_str::<serde_json::Value>(&decrypted)
                    .map_err(|e| AppError::internal(e.to_string()))?,
            )
        }
        None => None,
    };
    let headers = headers_raw.and_then(|h| serde_json::from_str::<serde_json::Value>(&h).ok());

    Ok(SavedAction {
        name,
        method,
        url,
        auth_type,
        auth_data,
        headers,
        body_template,
        kind,
    })
}

#[utoipa::path(
    post,
    path = "/api/custom-actions/{id}/test",
    params(("id" = i64, Path, description = "Action id")),
    responses(
        (status = 200, description = "Action executed successfully", body = TestActionResponse),
        (status = 400, description = "Execution failed", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Action not found", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
/// Test action yang SUDAH tersimpan, memakai kredensial aslinya (auth_data di dekripsi di sini).
pub async fn test_saved_action(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<TestActionResponse>, AppError> {
    let action = load_saved_action(&state, id).await?;

    let (status, body) = execute_action(
        &action.url,
        &action.method,
        action.body_template.as_deref(),
        action.headers.as_ref(),
        &action.auth_type,
        action.auth_data.as_ref(),
        &ActionContext::sample(),
        action.kind.eq_ignore_ascii_case("webhook"),
    )
    .await?;

    Ok(Json(TestActionResponse { status, body }))
}

#[utoipa::path(
    post,
    path = "/api/custom-actions/{id}/test-history",
    params(("id" = i64, Path, description = "Action id")),
    request_body = TestActionHistoryPayload,
    responses(
        (status = 200, description = "History replay results", body = TestActionHistoryResponse),
        (status = 400, description = "Invalid input", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Action not found", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
/// Uji action memakai crop asli dari N history terakhir (default 3).
/// Berguna untuk action yang memakai `${PLATE_CROP}`, karena Test biasa
/// tidak memiliki file crop kamera.
pub async fn test_saved_action_history(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
    Json(payload): Json<TestActionHistoryPayload>,
) -> Result<Json<TestActionHistoryResponse>, AppError> {
    let limit = payload.limit.unwrap_or(3).clamp(1, 10);
    let action = load_saved_action(&state, id).await?;

    let rows: Vec<(
        i64,
        String,
        Option<i64>,
        f64,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
        Option<String>,
    )> = sqlx::query_as(
        r#"
        SELECT pr.id, pr.plate, pr.camera_id, pr.confidence, pr.plate_crop, pr.timestamp, c.name
        FROM plate_reads pr
        LEFT JOIN cameras c ON c.id = pr.camera_id
        WHERE pr.plate_crop IS NOT NULL
          AND TRIM(pr.plate_crop) <> ''
        ORDER BY pr.id DESC
        LIMIT ?
        "#,
    )
    .bind(i64::from(limit))
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    if rows.is_empty() {
        return Err(AppError::bad_request(
            "Belum ada history dengan crop plat untuk diuji",
        ));
    }

    let total = rows.len();
    let allow_retry = action.kind.eq_ignore_ascii_case("webhook");
    let is_telegram = action.url.contains("api.telegram.org");
    let mut results = Vec::with_capacity(total);

    for (index, (plate_read_id, plate, camera_id, confidence, crop, timestamp, camera_name)) in
        rows.into_iter().enumerate()
    {
        let crop_path = crop.as_deref().map(|name| {
            let filename = std::path::Path::new(name)
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or(name);
            std::path::Path::new(&state.snapshot_dir)
                .join(filename)
                .to_string_lossy()
                .into_owned()
        });
        let ctx = ActionContext {
            plate: plate.clone(),
            camera_id: camera_id.unwrap_or(0),
            camera_name: camera_name
                .unwrap_or_else(|| format!("kamera {}", camera_id.unwrap_or(0))),
            timestamp: timestamp.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            confidence: confidence as f32,
            plate_crop_path: crop_path,
        };

        match execute_action(
            &action.url,
            &action.method,
            action.body_template.as_deref(),
            action.headers.as_ref(),
            &action.auth_type,
            action.auth_data.as_ref(),
            &ctx,
            allow_retry,
        )
        .await
        {
            Ok((status, body)) => {
                let ok = (200..300).contains(&status);
                let error = (!ok).then(|| format!("HTTP {status}"));
                if ok {
                    tracing::info!(
                        "[ACTION TEST] '{}' plat {} sukses HTTP {}",
                        action.name,
                        plate,
                        status
                    );
                } else {
                    tracing::warn!(
                        "[ACTION TEST] '{}' plat {} gagal HTTP {}: {}",
                        action.name,
                        plate,
                        status,
                        body.chars().take(500).collect::<String>()
                    );
                }
                record_action_result(
                    &state.db,
                    id,
                    Some(status),
                    ok,
                    error.as_deref(),
                    Some(&body),
                )
                .await;
                results.push(TestActionHistoryItem {
                    plate_read_id,
                    plate,
                    camera_id,
                    status: Some(status),
                    ok,
                    body,
                    error,
                });
            }
            Err(err) => {
                let message = err.message.to_string();
                tracing::warn!(
                    "[ACTION TEST] '{}' plat {} error: {}",
                    action.name,
                    plate,
                    message
                );
                record_action_result(&state.db, id, None, false, Some(&message), None).await;
                results.push(TestActionHistoryItem {
                    plate_read_id,
                    plate,
                    camera_id,
                    status: None,
                    ok: false,
                    body: String::new(),
                    error: Some(message),
                });
            }
        }

        // Beri jarak untuk Telegram (batas ±1 pesan/detik per chat).
        if index + 1 < total && is_telegram {
            tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        }
    }

    Ok(Json(TestActionHistoryResponse { results }))
}

#[utoipa::path(
    get,
    path = "/api/custom-actions",
    responses(
        (status = 200, description = "Retrieved list of custom actions", body = [CustomActionResponse]),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
pub async fn get_custom_actions(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
) -> Result<Json<Vec<CustomActionResponse>>, AppError> {
    #[derive(sqlx::FromRow)]
    struct CustomActionRow {
        id: i64,
        name: String,
        method: String,
        url: String,
        auth_type: String,
        headers: Option<String>,
        body_template: Option<String>,
        delay_seconds: Option<i64>,
        kind: String,
        camera_id: Option<i64>,
        enabled: bool,
        last_status: Option<i64>,
        last_ok: Option<i64>,
        last_error: Option<String>,
        last_response: Option<String>,
        last_run_at: Option<String>,
    }

    let records: Vec<CustomActionRow> = sqlx::query_as(
        r#"
        SELECT id, name, method, url, auth_type, headers, body_template, delay_seconds, kind, camera_id, enabled,
               last_status, last_ok, last_error, last_response, last_run_at
        FROM custom_actions
        ORDER BY id
        "#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let actions: Vec<CustomActionResponse> = records
        .into_iter()
        .map(|row| CustomActionResponse {
            id: row.id,
            name: row.name,
            method: row.method,
            url: row.url,
            auth_type: row.auth_type,
            headers: row
                .headers
                .and_then(|h| serde_json::from_str(&h).ok()),
            body_template: row.body_template,
            delay_seconds: row.delay_seconds,
            kind: row.kind,
            camera_id: row.camera_id,
            enabled: row.enabled,
            last_status: row.last_status,
            last_ok: row.last_ok.map(|value| value != 0),
            last_error: row.last_error,
            last_response: row.last_response,
            last_run_at: row.last_run_at,
        })
        .collect();

    Ok(Json(actions))
}

#[utoipa::path(
    delete,
    path = "/api/custom-actions/{id}",
    params(
        ("id" = i64, Path, description = "Custom Action ID")
    ),
    responses(
        (status = 200, description = "Custom action deleted successfully"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 500, description = "Database error", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
pub async fn delete_custom_action(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, AppError> {
    sqlx::query!("DELETE FROM custom_actions WHERE id = ?", id)
        .execute(&state.db)
        .await?;

    Ok(Json(
        serde_json::json!({ "success": true, "message": "Action deleted" }),
    ))
}

#[utoipa::path(
    put,
    path = "/api/custom-actions/{id}",
    params(("id" = i64, Path, description = "Custom Action ID")),
    request_body = CreateCustomAction,
    responses(
        (status = 200, description = "Action diperbarui", body = CustomActionResponse),
        (status = 400, description = "Input tidak valid", body = AppErrorResponse),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 403, description = "Forbidden", body = AppErrorResponse),
        (status = 404, description = "Action tidak ditemukan", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
/// Perbarui action yang sudah ada. `auth_data` kosong = kredensial lama dipertahankan.
pub async fn update_custom_action(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
    Json(payload): Json<CreateCustomAction>,
) -> Result<Json<CustomActionResponse>, AppError> {
    let url = Url::parse(&payload.url).map_err(|_| AppError::bad_request("Invalid URL format"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::bad_request(
            "Only HTTP and HTTPS action URLs are supported",
        ));
    }

    if !crate::actions::allow_private_webhooks() {
        if let Some(host_str) = url.host_str() {
            if let Ok(ip) = host_str.parse::<IpAddr>() {
                if !is_ip_allowed(ip) {
                    return Err(AppError::forbidden(
                        "URL points to a restricted IP address. Untuk gateway di jaringan lokal, set WEBHOOK_ALLOW_PRIVATE=true di .env lalu restart backend.",
                    ));
                }
            }
        }
    }

    Method::from_bytes(payload.method.to_uppercase().as_bytes())
        .map_err(|_| AppError::bad_request("Invalid HTTP method"))?;

    let kind = payload
        .kind
        .as_deref()
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| !k.is_empty())
        .unwrap_or_else(|| "gate".to_string());
    if kind != "gate" && kind != "webhook" {
        return Err(AppError::bad_request("kind harus 'gate' atau 'webhook'"));
    }

    // Kredensial: kalau tidak dikirim, pakai yang tersimpan.
    let new_auth = match payload.auth_data.as_ref() {
        Some(v) if !v.is_null() => Some(encrypt_data(&v.to_string(), &state.encryption_key)?),
        _ => None,
    };

    let headers_str = payload.headers.as_ref().map(|v| v.to_string());
    let delay = crate::validation::validate_delay(payload.delay_seconds.unwrap_or(0))
        .map_err(AppError::bad_request)?;

    let updated = sqlx::query_as::<_, (
        i64, String, String, String, String, Option<String>, bool,
    )>(
        r#"
        UPDATE custom_actions
        SET name = ?, method = ?, url = ?, auth_type = ?,
            auth_data = COALESCE(?, auth_data),
            headers = ?, body_template = ?, delay_seconds = ?, kind = ?, camera_id = ?
        WHERE id = ?
        RETURNING id, name, method, url, auth_type, headers, enabled
        "#,
    )
    .bind(&payload.name)
    .bind(&payload.method)
    .bind(&payload.url)
    .bind(&payload.auth_type)
    .bind(&new_auth)
    .bind(&headers_str)
    .bind(&payload.body_template)
    .bind(delay)
    .bind(&kind)
    .bind(payload.camera_id)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
    .ok_or_else(|| AppError::not_found("Custom action tidak ditemukan"))?;

    let (id, name, method, url, auth_type, headers, enabled) = updated;

    Ok(Json(CustomActionResponse {
        id,
        name,
        method,
        url,
        auth_type,
        headers: headers.and_then(|h| serde_json::from_str(&h).ok()),
        body_template: payload.body_template,
        delay_seconds: Some(delay),
        kind,
        camera_id: payload.camera_id,
        enabled,
        last_status: None,
        last_ok: None,
        last_error: None,
        last_response: None,
        last_run_at: None,
    }))
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct SetActionEnabledPayload {
    pub enabled: bool,
}

#[utoipa::path(
    post,
    path = "/api/custom-actions/{id}/enabled",
    params(("id" = i64, Path, description = "Custom Action ID")),
    request_body = SetActionEnabledPayload,
    responses(
        (status = 200, description = "Saklar jeda action diubah"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse),
        (status = 404, description = "Action tidak ditemukan", body = AppErrorResponse)
    ),
    security(("bearer_auth" = [])),
    tag = "Custom Actions"
)]
/// Aktifkan / jeda (pause) satu action tanpa mengubah isinya.
pub async fn set_custom_action_enabled(
    State(state): State<AppState>,
    Extension(_user): Extension<User>,
    Path(id): Path<i64>,
    Json(payload): Json<SetActionEnabledPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    let updated: Option<i64> = sqlx::query_scalar(
        "UPDATE custom_actions SET enabled = ? WHERE id = ? RETURNING id",
    )
    .bind(payload.enabled)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    if updated.is_none() {
        return Err(AppError::not_found(format!("Action {} tidak ditemukan", id)));
    }
    Ok(Json(serde_json::json!({ "id": id, "enabled": payload.enabled })))
}
