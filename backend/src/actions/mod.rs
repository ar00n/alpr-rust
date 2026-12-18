use reqwest::{Client, Method, Url};
use serde_json::Value;
use std::net::IpAddr;
use std::net::ToSocketAddrs;
use std::time::Duration;

use crate::error::AppError;

const MAX_ACTION_RESPONSE_BYTES: usize = 1024 * 1024;

fn retry_wait(status: u16, body: &str, attempt: u32) -> Duration {
    let default = Duration::from_millis(300 * u64::from(attempt));
    if status != 429 {
        return default;
    }

    // Telegram (dan beberapa provider lain) mengirim retry_after dalam detik.
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/parameters/retry_after")
                .and_then(Value::as_u64)
        })
        .map(|secs| Duration::from_secs(secs.clamp(1, 30)).max(default))
        .unwrap_or(default)
}

async fn read_response_body(response: reqwest::Response) -> Result<String, AppError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ACTION_RESPONSE_BYTES as u64)
    {
        return Err(AppError::bad_request("Action response is too large"));
    }

    let mut response = response;
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| AppError::bad_request(format!("Failed to read action response: {e}")))?
    {
        if body.len().saturating_add(chunk.len()) > MAX_ACTION_RESPONSE_BYTES {
            return Err(AppError::bad_request("Action response is too large"));
        }
        body.extend_from_slice(&chunk);
    }

    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// `WEBHOOK_ALLOW_PRIVATE=true` -> izinkan URL ke alamat lokal/privat
/// (mis. gateway WhatsApp di Docker/LAN). Default false (SSRF protection aktif).
pub fn allow_private_webhooks() -> bool {
    crate::config::bool_var("WEBHOOK_ALLOW_PRIVATE", false)
}

pub fn validate_url(url: &Url) -> Result<(), AppError> {
    let host_str = url
        .host_str()
        .ok_or_else(|| AppError::bad_request("URL missing host"))?;

    // Mode jaringan lokal: alamat privat (10.x, 172.16-31.x, 192.168.x, localhost)
    // diizinkan selama admin mengaktifkannya lewat env.
    if allow_private_webhooks() {
        return Ok(());
    }

    if host_str.eq_ignore_ascii_case("localhost") || host_str.ends_with(".localhost") {
        return Err(AppError::forbidden("Access to localhost is restricted"));
    }

    if let Ok(ip) = host_str.parse::<IpAddr>() {
        if !is_ip_allowed(ip) {
            return Err(AppError::forbidden(
                "Access to restricted network (SSRF protection)",
            ));
        }
        return Ok(());
    }

    let port = url.port_or_known_default().unwrap_or(80);
    match (host_str, port).to_socket_addrs() {
        Ok(addrs) => {
            for addr in addrs {
                if !is_ip_allowed(addr.ip()) {
                    return Err(AppError::forbidden(
                        "Access to restricted network (SSRF protection)",
                    ));
                }
            }
        }
        Err(_) => return Err(AppError::bad_request("Failed to resolve host IP")),
    }

    Ok(())
}

pub fn is_ip_allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ipv4) => {
            if ipv4.is_loopback() {
                return false;
            }
            if ipv4.is_unspecified() {
                return false;
            }
            if ipv4.is_link_local() {
                return false;
            }
            if ipv4.octets()[0] == 172 && (16..=31).contains(&ipv4.octets()[1]) {
                return false;
            }

            true
        }
        IpAddr::V6(ipv6) => {
            if ipv6.is_loopback() {
                return false;
            }
            if ipv6.is_unspecified() {
                return false;
            }

            if let [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, a, b, c, d] = ipv6.octets() {
                return is_ip_allowed(IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d)));
            }

            true
        }
    }
}

/// Data yang bisa dipakai di body template.
#[derive(Debug, Clone)]
pub struct ActionContext {
    pub plate: String,
    pub camera_id: i64,
    pub camera_name: String,
    /// Waktu kejadian (RFC3339, UTC).
    pub timestamp: String,
    pub confidence: f32,
    /// Path absolut crop plat yang sudah disimpan untuk attachment webhook.
    pub plate_crop_path: Option<String>,
}

impl ActionContext {
    /// Untuk tombol "Test" di UI.
    pub fn sample() -> Self {
        Self {
            plate: "TEST_PLATE_123".to_string(),
            camera_id: 0,
            camera_name: "TEST".to_string(),
            timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            confidence: 1.0,
            plate_crop_path: None,
        }
    }
}

/// String aman untuk disisipkan ke dalam body JSON (tanpa tanda kutip).
fn json_escape(value: &str) -> String {
    match serde_json::to_string(value) {
        Ok(quoted) if quoted.len() >= 2 => quoted[1..quoted.len() - 1].to_string(),
        _ => value.to_string(),
    }
}

const BULAN_ID: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];

/// Waktu mudah dibaca: "2026-12-15T04:32:32Z" -> "15 Des 2026 11.32 WIB".
/// Zona default WIB (UTC+7); bisa diubah lewat env NOTIFY_TZ_OFFSET_HOURS / NOTIFY_TZ_LABEL.
pub fn humanize_timestamp(rfc3339: &str) -> String {
    use chrono::{Datelike, Timelike};
    let Ok(utc) = chrono::DateTime::parse_from_rfc3339(rfc3339) else {
        return rfc3339.to_string();
    };
    let offset_hours = crate::config::i64_var("NOTIFY_TZ_OFFSET_HOURS", 7);
    let label = std::env::var("NOTIFY_TZ_LABEL").unwrap_or_else(|_| "WIB".to_string());
    let Some(offset) = chrono::FixedOffset::east_opt((offset_hours * 3600) as i32) else {
        return rfc3339.to_string();
    };
    let local = utc.with_timezone(&offset);
    format!(
        "{} {} {} {:02}.{:02} {}",
        local.day(),
        BULAN_ID[(local.month() - 1) as usize],
        local.year(),
        local.hour(),
        local.minute(),
        label
    )
}

/// Ganti variabel template:
/// `${LICENCE_PLATE}`, `${CAMERA_ID}`, `${CAMERA_NAME}`, `${TIMESTAMP}`,
/// `${TIMESTAMP_LOCAL}`, `${CONFIDENCE}`, `${PLATE_CROP}`.
pub fn render_template(template: &str, ctx: &ActionContext) -> String {
    let mut out = template.to_string();
    for (token, value) in [
        ("${LICENCE_PLATE}", json_escape(&ctx.plate)),
        ("${CAMERA_ID}", ctx.camera_id.to_string()),
        ("${CAMERA_NAME}", json_escape(&ctx.camera_name)),
        ("${TIMESTAMP}", json_escape(&ctx.timestamp)),
        (
            "${TIMESTAMP_LOCAL}",
            json_escape(&humanize_timestamp(&ctx.timestamp)),
        ),
        ("${CONFIDENCE}", format!("{:.2}", ctx.confidence)),
        (
            "${PLATE_CROP}",
            json_escape(ctx.plate_crop_path.as_deref().unwrap_or("")),
        ),
    ] {
        out = out.replace(token, &value);
    }
    out
}

pub async fn execute_action(
    action_url: &str,
    method_str: &str,
    template: Option<&str>,
    headers_val: Option<&Value>,
    auth_type: &str,
    auth_data: Option<&Value>,
    ctx: &ActionContext,
    allow_retry: bool,
) -> Result<(u16, String), AppError> {
    let url = Url::parse(action_url).map_err(|_| AppError::bad_request("Failed to parse url"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::bad_request(
            "Only HTTP and HTTPS action URLs are supported",
        ));
    }

    validate_url(&url)?;

    let method = Method::from_bytes(method_str.to_uppercase().as_bytes())
        .map_err(|_| AppError::bad_request("Invalid method type."))?;

    // Timeout wajib: tanpa ini worker bisa menggantung saat endpoint lambat.
    let timeout_secs: u64 = if allow_retry {
        crate::config::u64_var("WEBHOOK_TIMEOUT_SECS", 10)
    } else {
        crate::config::u64_var("GATE_TIMEOUT_SECS", 3)
    };
    // gate (kritis): jangan pernah retry supaya perintah buka tidak terkirim ganda.
    let retry_max: u32 = if allow_retry {
        crate::config::u32_var("WEBHOOK_RETRY_MAX", 2)
    } else {
        0
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(timeout_secs.max(1)))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::internal(format!("Failed to configure action client: {e}")))?;
    let mut request = client.request(method, url);
    let uses_plate_crop = template
        .map(|body| body.contains("${PLATE_CROP}"))
        .unwrap_or(false);

    if let Some(headers_obj) = headers_val.and_then(|v| v.as_object()) {
        for (key, value) in headers_obj {
            // Multipart menentukan Content-Type beserta boundary sendiri.
            if uses_plate_crop && key.eq_ignore_ascii_case("content-type") {
                continue;
            }
            if let Some(val_str) = value.as_str() {
                request = request.header(key, val_str);
            }
        }
    }

    if let Some(a_data) = auth_data {
        match auth_type.to_lowercase().as_str() {
            "bearer" => {
                if let Some(token) = a_data.get("token").and_then(|v| v.as_str()) {
                    request = request.bearer_auth(token);
                }
            }
            "basic" => {
                let username = a_data
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let password = a_data.get("password").and_then(|v| v.as_str());
                request = request.basic_auth(username, password);
            }
            "api_key" => {
                let key_value = a_data.get("key").and_then(|v| v.as_str()).unwrap_or("");
                let key_name = a_data
                    .get("header_name")
                    .or_else(|| a_data.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("X-API-Key");
                let placement = a_data
                    .get("placement")
                    .and_then(|v| v.as_str())
                    .unwrap_or("header");

                match placement.to_lowercase().as_str() {
                    "query" => {
                        request = request.query(&[(key_name, key_value)]);
                    }
                    _ => {
                        request = request.header(key_name, key_value);
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(body_tmpl) = template {
        let final_body = render_template(body_tmpl, ctx);

        if uses_plate_crop {
            let Some(crop_path) = ctx.plate_crop_path.as_deref() else {
                return Err(AppError::bad_request(
                    "PLATE_CROP hanya tersedia saat action dipicu oleh event kamera",
                ));
            };
            let metadata = serde_json::from_str::<Value>(&final_body).map_err(|_| {
                AppError::bad_request(
                    "Body dengan PLATE_CROP harus berupa object JSON dengan field attachment",
                )
            })?;
            let Some(fields) = metadata.as_object() else {
                return Err(AppError::bad_request(
                    "Body dengan PLATE_CROP harus berupa object JSON",
                ));
            };
            let crop_bytes = tokio::fs::read(crop_path)
                .await
                .map_err(|_| AppError::bad_request("File crop plat tidak tersedia"))?;
            let filename = std::path::Path::new(crop_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("plate-crop.webp")
                .to_string();
            let mut form = reqwest::multipart::Form::new();
            let mut attached = false;

            for (key, value) in fields {
                if value.as_str() == Some(crop_path) {
                    let part = reqwest::multipart::Part::bytes(crop_bytes.clone())
                        .file_name(filename.clone())
                        .mime_str("image/webp")
                        .map_err(|e| AppError::internal(format!("Invalid image MIME type: {e}")))?;
                    form = form.part(key.clone(), part);
                    attached = true;
                } else {
                    let text = match value {
                        Value::String(value) => value.clone(),
                        Value::Null => String::new(),
                        _ => value.to_string(),
                    };
                    form = form.text(key.clone(), text);
                }
            }

            if !attached {
                return Err(AppError::bad_request(
                    "Letakkan ${PLATE_CROP} sebagai nilai field file, misalnya \"photo\": \"${PLATE_CROP}\"",
                ));
            }
            request = request.multipart(form);
        } else {
            if serde_json::from_str::<Value>(&final_body).is_ok() {
                request = request.header("Content-Type", "application/json");
            }
            request = request.body(final_body);
        }
    }

    // Retry dengan backoff singkat: gerbang/endpoint lokal sering timeout sesaat.
    let mut attempt = 0u32;
    loop {
        let cloned = request.try_clone();
        let Some(req) = cloned else {
            // body tidak bisa dikloning (stream) -> kirim sekali saja
            let response = request
                .send()
                .await
                .map_err(|e| AppError::bad_request(format!("Action failed to execute: {}", e)))?;
            let status = response.status().as_u16();
            let body = read_response_body(response).await?;
            return Ok((status, body));
        };

        match req.send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                let body = read_response_body(response).await?;

                // Retry hanya untuk error server / rate limit.
                let retryable = status >= 500 || status == 429;
                if retryable && attempt < retry_max {
                    attempt += 1;
                    let wait = retry_wait(status, &body, attempt);
                    tracing::warn!(
                        "[ACTION] status {} -> retry {}/{} dalam {:?}: {}",
                        status,
                        attempt,
                        retry_max,
                        wait,
                        body.chars().take(200).collect::<String>()
                    );
                    tokio::time::sleep(wait).await;
                    continue;
                }

                return Ok((status, body));
            }
            Err(err) => {
                if attempt < retry_max {
                    attempt += 1;
                    let wait = Duration::from_millis(300 * u64::from(attempt));
                    tracing::warn!(
                        "[ACTION] gagal ({}), retry {}/{} dalam {:?}",
                        err,
                        attempt,
                        retry_max,
                        wait
                    );
                    tokio::time::sleep(wait).await;
                    continue;
                }
                return Err(AppError::bad_request(format!(
                    "Action failed to execute: {err}"
                )));
            }
        }
    }
}

#[cfg(test)]
mod template_tests {
    use super::*;

    #[test]
    fn renders_all_variables_and_escapes_strings() {
        let ctx = ActionContext {
            plate: "W3007CH".to_string(),
            camera_id: 4,
            camera_name: "TS3 \"MASUK\"".to_string(),
            timestamp: "2026-12-15T08:30:00Z".to_string(),
            confidence: 0.973,
            plate_crop_path: None,
        };
        let out = render_template(
            r#"{"plate":"${LICENCE_PLATE}","cam":${CAMERA_ID},"name":"${CAMERA_NAME}","at":"${TIMESTAMP}","conf":${CONFIDENCE}}"#,
            &ctx,
        );
        assert_eq!(
            out,
            r#"{"plate":"W3007CH","cam":4,"name":"TS3 \"MASUK\"","at":"2026-12-15T08:30:00Z","conf":0.97}"#
        );
        // hasil tetap JSON valid
        assert!(serde_json::from_str::<Value>(&out).is_ok());
    }

    #[test]
    fn humanizes_timestamp_to_local_indonesian() {
        assert_eq!(
            humanize_timestamp("2026-12-15T04:32:32Z"),
            "15 Des 2026 11.32 WIB"
        );
        assert_eq!(humanize_timestamp("bukan-tanggal"), "bukan-tanggal");
        let ctx = ActionContext::sample();
        let out = render_template("${TIMESTAMP_LOCAL}", &ctx);
        assert!(out.contains("WIB"), "hasil: {out}");
    }

    #[test]
    fn leaves_unknown_tokens_untouched() {
        let ctx = ActionContext::sample();
        assert_eq!(
            render_template("x ${TIDAK_ADA} y", &ctx),
            "x ${TIDAK_ADA} y"
        );
    }

    #[test]
    fn renders_plate_crop_variable_for_attachment_fields() {
        let mut ctx = ActionContext::sample();
        ctx.plate_crop_path = Some("/app/data/W3007CH_123_crop.webp".to_string());

        assert_eq!(
            render_template(r#"{"photo":"${PLATE_CROP}"}"#, &ctx),
            r#"{"photo":"/app/data/W3007CH_123_crop.webp"}"#
        );
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    fn header_end(request: &[u8]) -> Option<usize> {
        request.windows(4).position(|window| window == b"\r\n\r\n")
    }

    #[test]
    fn honors_telegram_retry_after() {
        let body = r#"{"ok":false,"error_code":429,"description":"Too Many Requests","parameters":{"retry_after":2}}"#;
        assert_eq!(retry_wait(429, body, 1), Duration::from_secs(2));
        assert_eq!(retry_wait(500, body, 2), Duration::from_millis(600));
    }

    #[tokio::test]
    async fn sends_plate_crop_as_multipart_file() {
        let _env_guard = ENV_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap();
        let previous_private_setting = std::env::var_os("WEBHOOK_ALLOW_PRIVATE");
        std::env::set_var("WEBHOOK_ALLOW_PRIVATE", "true");

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut content_length = None;

            loop {
                let mut chunk = [0u8; 4096];
                let count = stream.read(&mut chunk).await.unwrap();
                if count == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..count]);

                if let Some(end) = header_end(&request) {
                    if content_length.is_none() {
                        content_length =
                            String::from_utf8_lossy(&request[..end])
                                .lines()
                                .find_map(|line| {
                                    let (name, value) = line.split_once(':')?;
                                    name.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().ok())
                                        .flatten()
                                });
                    }
                    if content_length.is_some_and(|length| request.len() >= end + 4 + length) {
                        break;
                    }
                }
            }

            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK")
                .await
                .unwrap();
            request
        });

        let crop_path = std::env::temp_dir().join(format!(
            "alpr-action-test-{}.webp",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::write(&crop_path, b"fake-webp").await.unwrap();
        let crop_path_string = crop_path.to_string_lossy().into_owned();
        let ctx = ActionContext {
            plate: "W3007CH".to_string(),
            camera_id: 4,
            camera_name: "TS3".to_string(),
            timestamp: "2026-12-15T08:30:00Z".to_string(),
            confidence: 0.973,
            plate_crop_path: Some(crop_path_string),
        };
        let headers = serde_json::json!({"Content-Type": "application/json"});

        let result = execute_action(
            &format!("http://{address}"),
            "POST",
            Some(r#"{"chat_id":"-100123","photo":"${PLATE_CROP}","caption":"${LICENCE_PLATE}"}"#),
            Some(&headers),
            "NONE",
            None,
            &ctx,
            true,
        )
        .await
        .unwrap();

        let request = server.await.unwrap();
        tokio::fs::remove_file(&crop_path).await.unwrap();
        match previous_private_setting {
            Some(value) => std::env::set_var("WEBHOOK_ALLOW_PRIVATE", value),
            None => std::env::remove_var("WEBHOOK_ALLOW_PRIVATE"),
        }

        assert_eq!(result.0, 200);
        let request_text = String::from_utf8_lossy(&request);
        assert!(request_text.contains("multipart/form-data; boundary="));
        assert!(request_text.contains("name=\"photo\"; filename=\""));
        assert!(request_text.contains("name=\"chat_id\""));
        assert!(request_text.contains("W3007CH"));
        assert!(request
            .windows(b"fake-webp".len())
            .any(|part| part == b"fake-webp"));
    }
}
