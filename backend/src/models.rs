use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,    // Username
    pub iat: usize,     // Issued at timestamp
    pub exp: usize,     // Expiration timestamp
    pub is_admin: bool, // Admin flag
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct PlateRead {
    pub id: Option<i64>,
    pub plate: String,
    pub confidence: f64,
    pub snapshot_image: Option<String>,
    pub was_allowed: bool,
    pub timestamp: DateTime<Utc>,
    pub camera_id: Option<i64>,
    /// Teks OCR mentah sebelum normalisasi.
    pub plate_raw: Option<String>,
    /// Probabilitas per karakter untuk `plate_raw` (JSON array).
    pub raw_scores: Option<String>,
    /// File crop plat (kualitas tinggi) untuk verifikasi/dataset.
    pub plate_crop: Option<String>,
    /// NULL = belum diverifikasi, 1 = benar, 0 = salah.
    pub is_correct: Option<bool>,
    /// Plat yang seharusnya (dipakai saat is_correct = 0).
    pub corrected_plate: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    /// CONFIRMED | VERIFIED | CORRECTED | REJECTED | UNCONFIRMED
    pub detection_status: String,
    pub captured_at: Option<DateTime<Utc>>,
    pub processed_at: Option<DateTime<Utc>>,
    pub created_at: Option<DateTime<Utc>>,
    pub processing_latency_ms: Option<i64>,
    pub queue_latency_ms: Option<i64>,
    pub engine: Option<String>,
    pub bbox: Option<String>,
    pub source_timestamp: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct VerifyPlatePayload {
    /// true = plat terbaca benar, false = salah (isi corrected_plate).
    pub correct: bool,
    #[schema(example = "B1234XYZ")]
    pub corrected_plate: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Camera {
    pub id: i64,
    pub name: String,
    pub rtsp_url: String,
    pub fps: i64,
    pub enabled: bool,
    /// Area analisis "x1,y1,x2,y2" persen (0-100). None = seluruh frame.
    pub roi: Option<String>,
    /// Kredensial RTSP terenkripsi (JSON {"username","password"}). Tidak dikirim ke klien.
    #[serde(skip)]
    pub rtsp_auth_enc: Option<String>,
    /// Tampilkan area ROI saja (zoom) untuk kamera ini di layar kios.
    pub display_zoom: bool,
}

/// Area analisis dalam fraksi 0..1 dari ukuran frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl Roi {
    /// Parse "x1,y1,x2,y2" persen. Nilai tidak wajar -> None (dianggap tanpa ROI).
    pub fn parse(spec: &str) -> Option<Roi> {
        let parts: Vec<f32> = spec
            .split(',')
            .map(|p| p.trim().parse::<f32>())
            .collect::<Result<_, _>>()
            .ok()?;
        if parts.len() != 4 {
            return None;
        }

        let roi = Roi {
            x1: parts[0] / 100.0,
            y1: parts[1] / 100.0,
            x2: parts[2] / 100.0,
            y2: parts[3] / 100.0,
        };

        let valid = roi.x1 >= 0.0
            && roi.y1 >= 0.0
            && roi.x2 <= 1.0
            && roi.y2 <= 1.0
            && roi.x2 > roi.x1
            && roi.y2 > roi.y1;
        if valid {
            Some(roi)
        } else {
            None
        }
    }

    /// Kotak piksel (x, y, w, h) di dalam frame.
    pub fn to_pixels(&self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let x = (self.x1 * width as f32).round().max(0.0) as u32;
        let y = (self.y1 * height as f32).round().max(0.0) as u32;
        let x2 = (self.x2 * width as f32).round().min(width as f32) as u32;
        let y2 = (self.y2 * height as f32).round().min(height as f32) as u32;
        (x, y, x2.saturating_sub(x), y2.saturating_sub(y))
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CameraResponse {
    #[serde(flatten)]
    pub camera: Camera,
    /// True kalau ingest stream sedang berjalan di proses ini.
    pub running: bool,
    /// Umur frame terakhir (detik). None kalau kamera tidak berjalan.
    pub last_frame_age_secs: Option<u64>,
    /// healthy | degraded | offline | disabled | starting
    pub status: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CameraPayload {
    pub name: String,
    pub rtsp_url: String,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// "x1,y1,x2,y2" persen. Kosong/null = seluruh frame.
    #[serde(default)]
    pub roi: Option<String>,
    /// Kredensial RTSP (dienkripsi sebelum disimpan). Kosong = tanpa kredensial.
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    /// Zoom area ROI kamera ini di layar kios.
    #[serde(default)]
    pub display_zoom: bool,
}

fn default_fps() -> u32 {
    1
}

/// Konfigurasi runtime satu kamera (dikirim ke task ingest lewat watch channel).
#[derive(Clone, Debug)]
pub struct CameraConfig {
    pub rtsp_url: String,
    pub fps: u32,
    pub roi: Option<Roi>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize, Clone, utoipa::ToSchema)]
pub struct AllowListEntry {
    pub plate: String,
    pub expiry_date: Option<DateTime<Utc>>,
    pub name: Option<String>,
    pub metadata: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct User {
    pub id: Option<i64>,
    pub username: String,
    pub password_hash: String,
    pub is_admin: bool,
    #[serde(default)]
    pub must_change_password: bool,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateUserPayload {
    pub username: String,
    pub password: String,
    pub is_admin: bool,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ChangePasswordPayload {
    pub new_password: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct UserResponse {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
}

#[derive(Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateTrimSnapshotsPayload {
    pub trim_snapshots_mb: Option<u64>,
}

#[derive(Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateTrimHistoryPayload {
    pub trim_history_days: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize, utoipa::ToSchema)]
pub struct UpdateMinConfidencePayload {
    pub min_confidence: f32,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GateEnabledPayload {
    pub gate_enabled: bool,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WebhookEnabledPayload {
    pub webhook_enabled: bool,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UserLoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct LoginResponse {
    pub token: String,
    /// True kalau akun masih memakai password default (hanya GET yang diizinkan).
    pub must_change_password: bool,
}

#[derive(Clone, Debug)]
pub struct VideoFrame {
    pub buffer: gstreamer::Buffer,
    pub width: u32,
    pub height: u32,
    /// Kapan frame diterima dari GStreamer (dipakai untuk queue_latency_ms).
    pub enqueued_at: std::time::Instant,
    /// Waktu dinding (UTC) saat frame diterima server.
    pub captured_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct PipelineConfig {
    pub trim_snapshots_mb: Option<u64>,
    pub trim_history_days: Option<u64>,
    pub min_confidence: f32,
    /// Saklar gerbang (buka palang). Hanya untuk aksi kind = "gate".
    pub gate_enabled: bool,
    /// Saklar webhook/notifikasi (kind = "webhook"), terpisah dari gerbang.
    pub webhook_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct PlateEvent {
    pub camera_id: i64,
    pub plate: String,
    pub raw_text: String,
    pub raw_scores: Vec<f32>,
    pub confidence: f32,
    pub bbox: (f32, f32, f32, f32),
    pub frame: VideoFrame,
    /// Waktu frame diterima server (UTC).
    pub captured_at: DateTime<Utc>,
    /// Waktu inferensi selesai (UTC).
    pub processed_at: DateTime<Utc>,
    pub queue_latency_ms: u64,
    pub processing_latency_ms: u64,
    /// "rust" atau "fastalpr".
    pub engine: String,
    /// CONFIRMED (lolos voting) atau UNCONFIRMED (kandidat single-vote, monitoring).
    pub detection_status: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateCustomAction {
    pub name: String,
    #[schema(example = "POST")]
    pub method: String,
    #[schema(example = "http://192.168.1.10/open-gate")]
    pub url: String,
    #[schema(example = "BASIC")]
    pub auth_type: String,
    /// Sensitive credentials (e.g., {"username": "admin", "password": "123"})
    pub auth_data: Option<serde_json::Value>,
    /// Optional custom headers
    pub headers: Option<serde_json::Value>,
    #[schema(example = "{\"plate\": \"${LICENCE_PLATE}\"}")]
    pub body_template: Option<String>,
    pub delay_seconds: Option<i64>,
    /// "gate" (buka gerbang, kritis) atau "webhook" (notifikasi/integrasi).
    /// Kosong = "gate" (perilaku lama).
    #[serde(default)]
    pub kind: Option<String>,
    /// Batasi ke satu kamera (per titik). Kosong = semua kamera.
    #[serde(default)]
    pub camera_id: Option<i64>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CustomActionResponse {
    pub id: i64,
    pub name: String,
    pub method: String,
    pub url: String,
    pub auth_type: String,
    // Note: auth_data is intentionally omitted for security!
    pub headers: Option<serde_json::Value>,
    pub body_template: Option<String>,
    pub delay_seconds: Option<i64>,
    /// "gate" atau "webhook"
    pub kind: String,
    /// Kamera yang memicu action ini (None = semua kamera).
    pub camera_id: Option<i64>,
}

#[derive(Serialize, Deserialize, utoipa::ToSchema)]
pub struct TestActionResponse {
    pub status: u16,
    pub body: String,
}

#[cfg(test)]
mod roi_tests {
    use super::Roi;

    #[test]
    fn parses_percent_roi() {
        let roi = Roi::parse("25,50,75,100").expect("harus valid");
        assert!((roi.x1 - 0.25).abs() < 1e-6);
        assert!((roi.y2 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_invalid_roi() {
        assert!(Roi::parse("").is_none());
        assert!(Roi::parse("10,10").is_none());
        assert!(Roi::parse("80,10,20,50").is_none()); // x2 <= x1
        assert!(Roi::parse("0,0,120,50").is_none()); // di luar frame
        assert!(Roi::parse("a,b,c,d").is_none());
    }

    #[test]
    fn converts_to_pixels() {
        let roi = Roi::parse("25,50,75,100").unwrap();
        assert_eq!(roi.to_pixels(1920, 1080), (480, 540, 960, 540));
    }
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DisplayConfig {
    /// Tampilkan kotak ROI di atas video (zoom diatur per kamera).
    pub show_roi: bool,
}
