use axum::{
    extract::{Path, State},
    Extension, Json,
};
use reqwest::{Method, Url};
use std::net::IpAddr;

use crate::{
    actions::{execute_action, is_ip_allowed},
    crypto::encrypt_data,
    error::{AppError, AppErrorResponse},
    models::{CreateCustomAction, CustomActionResponse, TestActionResponse, User},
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
        "SELECT name, method, url, auth_type, auth_data, headers, body_template, kind          FROM custom_actions WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let Some((_name, method, url, auth_type, auth_data_raw, headers_raw, body_template, kind)) = row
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
    let headers_val = headers_raw.and_then(|h| serde_json::from_str::<serde_json::Value>(&h).ok());

    let (status, body) = execute_action(
        &url,
        &method,
        body_template.as_deref(),
        headers_val.as_ref(),
        &auth_type,
        auth_data.as_ref(),
        &crate::actions::ActionContext::sample(),
        kind.eq_ignore_ascii_case("webhook"),
    )
    .await?;

    Ok(Json(TestActionResponse { status, body }))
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
    let records: Vec<(
        i64,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        String,
        Option<i64>,
        bool,
    )> = sqlx::query_as(
        r#"
        SELECT id, name, method, url, auth_type, headers, body_template, delay_seconds, kind, camera_id, enabled
        FROM custom_actions
        ORDER BY id
        "#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    let actions: Vec<CustomActionResponse> = records
        .into_iter()
        .map(|(id, name, method, url, auth_type, headers, body_template, delay_seconds, kind, camera_id, enabled)| {
            CustomActionResponse {
                id,
                name,
                method,
                url,
                auth_type,
                headers: headers.and_then(|h| serde_json::from_str(&h).ok()),
                body_template,
                delay_seconds,
                kind,
                camera_id,
                enabled,
            }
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
