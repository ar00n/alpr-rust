use futures_util::future::join_all;
use sqlx::{Pool, Sqlite};

use crate::{actions::execute_action, crypto::decrypt_data, error::AppError};

fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_string()
    } else {
        format!("{}...", value.chars().take(max).collect::<String>())
    }
}

/// Simpan hasil eksekusi terakhir ke baris action supaya UI bisa menampilkan
/// status/error code dari provider (mis. Telegram `error_code` dan `description`).
pub async fn record_action_result(
    conn: &Pool<Sqlite>,
    action_id: i64,
    status: Option<u16>,
    ok: bool,
    error: Option<&str>,
    response_body: Option<&str>,
) {
    let status = status.map(i64::from);
    let ok_flag = if ok { 1i64 } else { 0i64 };
    let error = error.map(|value| truncate_chars(value, 2000));
    let response = response_body.map(|value| truncate_chars(value, 4000));
    let run_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

    if let Err(err) = sqlx::query(
        r#"
        UPDATE custom_actions
        SET last_status = ?, last_ok = ?, last_error = ?, last_response = ?, last_run_at = ?
        WHERE id = ?
        "#,
    )
    .bind(status)
    .bind(ok_flag)
    .bind(error)
    .bind(response)
    .bind(run_at)
    .bind(action_id)
    .execute(conn)
    .await
    {
        tracing::warn!(
            "Gagal menyimpan hasil terakhir action {}: {}",
            action_id,
            err
        );
    }
}

struct ActionRecord {
    id: i64,
    name: String,
    method: String,
    url: String,
    auth_type: String,
    auth_data: Option<serde_json::Value>,
    headers: Option<serde_json::Value>,
    body_template: Option<String>,
    delay_seconds: Option<i64>,
}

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
    plate_crop_path: Option<&str>,
    snapshot_dir: &str,
    kind: &str,
) -> Result<usize, AppError> {
    let allow_retry = kind == "webhook";

    let records: Vec<(
        i64,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
    )> = sqlx::query_as(
        r#"
        SELECT id, name, method, url, auth_type, auth_data, headers, body_template, delay_seconds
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
    let camera_name: String =
        sqlx::query_scalar::<_, String>("SELECT name FROM cameras WHERE id = ?")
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
        plate_crop_path: plate_crop_path.map(|path| {
            std::path::Path::new(snapshot_dir)
                .join(path)
                .to_string_lossy()
                .into_owned()
        }),
    };

    tracing::info!(
        "[{}] {} aksi akan dijalankan untuk plat {}",
        if kind == "gate" { "GATE" } else { "WEBHOOK" },
        records.len(),
        plate
    );

    let mut actions = Vec::new();

    for rec in records {
        let (
            id,
            name,
            method,
            url,
            auth_type,
            auth_data_raw,
            headers_raw,
            body_template,
            delay_seconds,
        ) = rec;
        if let Some(delay) = delay_seconds {
            if let Err(err) = crate::validation::validate_delay(delay) {
                tracing::error!("Skipping action '{}' due to invalid delay: {}", name, err);
                let message = format!("Delay tidak valid: {err}");
                record_action_result(conn, id, None, false, Some(&message), None).await;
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
                    let message = format!("Gagal mendekripsi kredensial: {err:?}");
                    record_action_result(conn, id, None, false, Some(&message), None).await;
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
                    let message = format!("Kredensial JSON tidak valid: {err}");
                    record_action_result(conn, id, None, false, Some(&message), None).await;
                    continue;
                }
            },
            None => None,
        };

        actions.push(ActionRecord {
            id,
            name,
            method,
            url,
            auth_type,
            auth_data,
            headers: headers_val,
            body_template,
            delay_seconds,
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
                let ok = (200..300).contains(&status);
                if ok {
                    tracing::info!(
                        "Action '{}' sukses HTTP {} ({} byte)",
                        action.name,
                        status,
                        response_body.len()
                    );
                } else {
                    tracing::warn!(
                        "Action '{}' gagal HTTP {}: {}",
                        action.name,
                        status,
                        truncate_chars(&response_body, 500)
                    );
                }
                let error = (!ok).then(|| format!("HTTP {status}"));
                record_action_result(
                    conn,
                    action.id,
                    Some(status),
                    ok,
                    error.as_deref(),
                    Some(&response_body),
                )
                .await;
            }
            Err(err) => {
                tracing::error!("Action '{}' failed: {}", action.name, err.message);
                let message = err.message.to_string();
                record_action_result(conn, action.id, None, false, Some(&message), None).await;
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
    trigger_by_kind(
        conn,
        encryption_key,
        plate,
        camera_id,
        confidence,
        None,
        "",
        "gate",
    )
    .await
}

/// Notifikasi/integrasi: hanya aksi `kind = 'webhook'`, boleh retry.
pub async fn trigger_webhook(
    conn: &Pool<Sqlite>,
    encryption_key: &Vec<u8>,
    plate: &str,
    camera_id: i64,
    confidence: f32,
    plate_crop_path: Option<&str>,
    snapshot_dir: &str,
) -> Result<usize, AppError> {
    trigger_by_kind(
        conn,
        encryption_key,
        plate,
        camera_id,
        confidence,
        plate_crop_path,
        snapshot_dir,
        "webhook",
    )
    .await
}
