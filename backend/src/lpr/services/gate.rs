use futures_util::future::join_all;
use sqlx::{Pool, Sqlite};

use crate::{
    actions::execute_action, crypto::decrypt_data, error::AppError, models::CreateCustomAction,
};

/// Jalankan aksi bertipe tertentu ("gate" atau "webhook").
///
/// - gate   : perintah buka gerbang. SEKALI kirim (tanpa retry) supaya tidak
///            terjadi perintah ganda; timeout pendek.
/// - webhook: notifikasi/integrasi. Boleh retry (5xx/429 koneksi) dan timeout normal.
pub async fn trigger_by_kind(
    conn: &Pool<Sqlite>,
    encryption_key: &Vec<u8>,
    plate: &str,
    camera_id: i64,
    confidence: f32,
    kind: &str,
) -> Result<usize, AppError> {
    let allow_retry = kind == "webhook";

    let records = sqlx::query_as::<_, (
        String, String, String, String, Option<String>, Option<String>, Option<String>, Option<i64>,
    )>(
        r#"
        SELECT name, method, url, auth_type, auth_data, headers, body_template, delay_seconds
        FROM custom_actions
        WHERE kind = ?
          AND enabled = 1
          AND (camera_id IS NULL OR camera_id = ?)
        "#,
    )
    .bind(kind)
    .bind(camera_id)
    .fetch_all(conn)
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;

    if records.is_empty() {
        return Ok(0);
    }

    // Nama kamera untuk template (mis. ${CAMERA_NAME}); fallback kalau kamera sudah dihapus.
    let camera_name: String = sqlx::query_scalar::<_, String>("SELECT name FROM cameras WHERE id = ?")
        .bind(camera_id)
        .fetch_optional(conn)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| format!("kamera {camera_id}"));

    let ctx = crate::actions::ActionContext {
        plate: plate.to_string(),
        camera_id,
        camera_name,
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        confidence,
    };

    tracing::info!(
        "[{}] {} aksi akan dijalankan untuk plat {}",
        if kind == "gate" { "GATE" } else { "WEBHOOK" },
        records.len(),
        plate
    );

    let mut actions = Vec::new();

    for rec in records {
        let (name, method, url, auth_type, auth_data_raw, headers_raw, body_template, delay_seconds) = rec;
        if let Some(delay) = delay_seconds {
            if let Err(err) = crate::validation::validate_delay(delay) {
                tracing::error!("Skipping action '{}' due to invalid delay: {}", name, err);
                continue;
            }
        }
        let headers_val = headers_raw.and_then(|h| serde_json::from_str(&h).ok());

        let decrypted_auth = match auth_data_raw.as_deref().filter(|s| !s.is_empty()) {
            Some(data) => match decrypt_data(data, encryption_key) {
                Ok(decrypted) => Some(decrypted),
                Err(err) => {
                    tracing::error!(
                        "Failed to decrypt auth_data for action '{}': {:?}",
                        name,
                        err
                    );
                    continue;
                }
            },
            None => None,
        };

        let auth_data = match decrypted_auth {
            Some(data) => match serde_json::from_str(&data) {
                Ok(parsed) => Some(parsed),
                Err(err) => {
                    tracing::error!(
                        "Failed to parse decrypted auth_data JSON for action '{}': {:?}",
                        name,
                        err
                    );
                    continue;
                }
            },
            None => None,
        };

        actions.push(CreateCustomAction {
            name: name,
            method: method,
            url: url,
            auth_type: auth_type,
            auth_data,
            headers: headers_val,
            body_template: body_template,
            delay_seconds: delay_seconds,
            kind: Some(kind.to_string()),
            camera_id: None,
        });
    }

    let futures = actions.iter().map(|action| {
        let ctx = ctx.clone();
        async move {
        if let Some(delay) = action.delay_seconds {
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(delay as u64)).await;
            }
        }

        execute_action(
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
        }
    });

    let results = join_all(futures).await;

    for (action, result) in actions.iter().zip(results) {
        match result {
            Ok((status, response_body)) => {
                tracing::debug!(
                    "Action '{}' succeeded with status {} ({} response bytes)",
                    action.name,
                    status,
                    response_body.len()
                );
            }
            Err(err) => {
                tracing::error!("Action '{}' failed: {:?}", action.name, err);
            }
        }
    }

    Ok(actions.len())
}

/// Perintah buka gerbang: hanya aksi `kind = 'gate'`, tanpa retry.
pub async fn trigger_gate(
    conn: &Pool<Sqlite>,
    encryption_key: &Vec<u8>,
    plate: &str,
    camera_id: i64,
    confidence: f32,
) -> Result<usize, AppError> {
    trigger_by_kind(conn, encryption_key, plate, camera_id, confidence, "gate").await
}

/// Notifikasi/integrasi: hanya aksi `kind = 'webhook'`, boleh retry.
pub async fn trigger_webhook(
    conn: &Pool<Sqlite>,
    encryption_key: &Vec<u8>,
    plate: &str,
    camera_id: i64,
    confidence: f32,
) -> Result<usize, AppError> {
    trigger_by_kind(conn, encryption_key, plate, camera_id, confidence, "webhook").await
}
