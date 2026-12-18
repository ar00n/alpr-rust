use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,    // Username
    pub iat: usize,     // Issued at timestamp
    pub exp: usize,     // Expiration timestamp
    pub is_admin: bool, // Admin flag
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum VerificationStatus {
    Verified,
    Corrected,
    Unverifiable,
}

impl VerificationStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "verified" => Some(Self::Verified),
            "corrected" => Some(Self::Corrected),
            "unverifiable" => Some(Self::Unverifiable),
            _ => None,
        }
    }

    pub const fn as_db_value(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Corrected => "CORRECTED",
            Self::Unverifiable => "UNVERIFIABLE",
        }
    }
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
    /// File crop hasil Real-ESRGAN untuk visualisasi; bukan sumber bukti asli.
    pub plate_crop_enhanced: Option<String>,
    /// NULL = belum diverifikasi, 1 = benar, 0 = salah.
    pub is_correct: Option<bool>,
    /// Plat yang seharusnya (dipakai saat is_correct = 0).
    pub corrected_plate: Option<String>,
    /// Status verifikasi manusia: VERIFIED | CORRECTED | UNVERIFIABLE.
    pub verification_status: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    /// CONFIRMED | UNCERTAIN | VERIFIED | CORRECTED | REJECTED | UNCONFIRMED
    pub detection_status: String,
    pub captured_at: Option<DateTime<Utc>>,
    pub processed_at: Option<DateTime<Utc>>,
    pub created_at: Option<DateTime<Utc>>,
    pub processing_latency_ms: Option<i64>,
    pub queue_latency_ms: Option<i64>,
    pub engine: Option<String>,
    /// Model OCR saat baris dibaca (null untuk data lama).
    pub ocr_model: Option<String>,
    pub bbox: Option<String>,
    pub source_timestamp: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DetectionUpdate {
    pub camera_id: i64,
    pub track_id: u64,
    /// Koordinat bbox dalam persen: x1, y1, x2, y2.
    pub bbox: [f32; 4],
    pub confidence: f32,
    pub plate: Option<String>,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct VerifyPlatePayload {
    /// true = plat terbaca benar, false = salah (isi corrected_plate).
    pub correct: bool,
    #[schema(example = "B1234XYZ")]
    pub corrected_plate: Option<String>,
    /// Setel "unverifiable" bila foto terlalu blur untuk dinilai.
    pub verification_status: Option<String>,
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
    /// Area yang diabaikan (kotak): "x1,y1,x2,y2;..." persen.
    pub exclude_zones: Option<String>,
    /// Area yang diabaikan (poligon bebas): "x1,y1;x2,y2;x3,y3|..." persen.
    pub exclude_polygons: Option<String>,
    /// Mesin LPR kamera ini: "rust" | "fastalpr" | "fastalpr-ocr" | None (ikut setelan global).
    pub lpr_engine: Option<String>,
    /// Kredensial RTSP terenkripsi (JSON {"username","password"}). Tidak dikirim ke klien.
    #[serde(skip)]
    pub rtsp_auth_enc: Option<String>,
    /// Tampilkan area ROI saja (zoom) untuk kamera ini di layar kios.
    pub display_zoom: bool,
    /// Gabungkan kandidat OCR menjadi satu transaksi final per kendaraan.
    pub batch_enabled: bool,
    /// Jeda tanpa kandidat sebelum batch ditutup (detik).
    pub batch_idle_secs: i64,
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
        if valid { Some(roi) } else { None }
    }

    /// Parse daftar area dipisah ';' ("x1,y1,x2,y2;x1,y1,x2,y2"). Entri tidak valid diabaikan.
    pub fn parse_list(spec: &str) -> Vec<Roi> {
        spec.split(';').filter_map(Roi::parse).collect()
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

/// Hitamkan area yang dikecualikan pada buffer RGB (3 byte/piksel) sebelum deteksi.
/// Zone dalam koordinat frame penuh (fraksi 0..1).
pub fn mask_excludes(rgb: &mut [u8], width: u32, height: u32, excludes: &[Roi]) {
    for zone in excludes {
        let (x, y, w, h) = zone.to_pixels(width, height);
        if w == 0 || h == 0 {
            continue;
        }
        for row in y..y.saturating_add(h).min(height) {
            let start = ((row * width + x) * 3) as usize;
            let end = start + (w * 3) as usize;
            if end <= rgb.len() {
                rgb[start..end].fill(0);
            }
        }
    }
}

/// Poligon bebas dalam fraksi 0..1 (titik-titik sudut, urut mengelilingi).
pub type Poly = Vec<(f32, f32)>;

/// Parse poligon bebas: "x1,y1;x2,y2;x3,y3|x1,y1;..." persen (0-100).
/// Poligon yang titiknya <3 atau koordinatnya tidak valid diabaikan.
pub fn parse_polygons(spec: &str) -> Vec<Poly> {
    spec.split('|')
        .filter_map(|poly| {
            let pts: Vec<(f32, f32)> = poly
                .split(';')
                .filter_map(|pt| {
                    let mut it = pt.split(',');
                    let x: f32 = it.next()?.trim().parse().ok()?;
                    let y: f32 = it.next()?.trim().parse().ok()?;
                    if it.next().is_some() {
                        return None;
                    }
                    if !(0.0..=100.0).contains(&x) || !(0.0..=100.0).contains(&y) {
                        return None;
                    }
                    Some((x / 100.0, y / 100.0))
                })
                .collect();
            if pts.len() >= 3 && pts.len() <= 64 {
                Some(pts)
            } else {
                None
            }
        })
        .collect()
}

/// Hitamkan poligon (aturan even-odd, scanline per baris) pada buffer RGB.
pub fn mask_polygons(rgb: &mut [u8], width: u32, height: u32, polygons: &[Poly]) {
    let w = width as f32;
    let h = height as f32;
    for poly in polygons {
        if poly.len() < 3 {
            continue;
        }
        let min_y = poly
            .iter()
            .map(|p| p.1)
            .fold(f32::MAX, f32::min)
            .clamp(0.0, 1.0);
        let max_y = poly
            .iter()
            .map(|p| p.1)
            .fold(f32::MIN, f32::max)
            .clamp(0.0, 1.0);
        let row_start = (min_y * h).floor() as u32;
        let row_end = ((max_y * h).ceil() as u32).min(height);
        for row in row_start..row_end {
            let yc = (row as f32 + 0.5) / h;
            let mut xs: Vec<f32> = Vec::new();
            for i in 0..poly.len() {
                let (x1, y1) = poly[i];
                let (x2, y2) = poly[(i + 1) % poly.len()];
                if (y1 <= yc && y2 > yc) || (y2 <= yc && y1 > yc) {
                    let t = (yc - y1) / (y2 - y1);
                    xs.push(x1 + t * (x2 - x1));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mut k = 0;
            while k + 1 < xs.len() {
                let start = ((xs[k] * w).round().max(0.0) as u32).min(width);
                let end = ((xs[k + 1] * w).round().max(0.0) as u32).min(width);
                if end > start {
                    let a = ((row * width + start) * 3) as usize;
                    let b = ((row * width + end) * 3) as usize;
                    if b <= rgb.len() {
                        rgb[a..b].fill(0);
                    }
                }
                k += 2;
            }
        }
    }
}

/// Semua area yang diabaikan untuk satu kamera: kotak + poligon bebas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exclusions {
    pub rects: Vec<Roi>,
    pub polygons: Vec<Poly>,
}

impl Exclusions {
    pub fn from_camera(camera: &Camera) -> Self {
        Self {
            rects: camera
                .exclude_zones
                .as_deref()
                .map(Roi::parse_list)
                .unwrap_or_default(),
            polygons: camera
                .exclude_polygons
                .as_deref()
                .map(parse_polygons)
                .unwrap_or_default(),
        }
    }

    /// Hitamkan semua area yang diabaikan pada buffer RGB.
    pub fn apply(&self, rgb: &mut [u8], width: u32, height: u32) {
        mask_excludes(rgb, width, height, &self.rects);
        mask_polygons(rgb, width, height, &self.polygons);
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
    /// Area yang diabaikan (kotak): "x1,y1,x2,y2;x1,y1,x2,y2" persen. Kosong/null = tidak ada.
    #[serde(default)]
    pub exclude_zones: Option<String>,
    /// Area yang diabaikan (poligon bebas): "x1,y1;x2,y2;x3,y3|..." persen.
    #[serde(default)]
    pub exclude_polygons: Option<String>,
    /// Mesin LPR: "rust" | "fastalpr" | "fastalpr-ocr" | null/kosong = ikut setelan global.
    #[serde(default)]
    pub lpr_engine: Option<String>,
    /// Kredensial RTSP (dienkripsi sebelum disimpan). Kosong = tanpa kredensial.
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    /// Zoom area ROI kamera ini di layar kios.
    #[serde(default)]
    pub display_zoom: bool,
    /// Gabungkan kandidat OCR menjadi satu transaksi final per kendaraan.
    #[serde(default)]
    pub batch_enabled: bool,
    /// Jeda tanpa kandidat sebelum batch ditutup (5-120 detik).
    #[serde(default = "default_batch_idle_secs")]
    pub batch_idle_secs: u32,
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
    pub excludes: Exclusions,
}

fn default_true() -> bool {
    true
}

fn default_batch_idle_secs() -> u32 {
    20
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

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpscaleEnabledPayload {
    pub upscale_enabled: bool,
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
    /// Identitas model OCR (mis. "rust:rec_plat.onnx (7444KB)" / "fastalpr").
    pub ocr_model: Option<String>,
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
    /// false = dijeda (tidak dijalankan saat ada event).
    pub enabled: bool,
    /// Hasil eksekusi terakhir (otomatis atau replay history).
    pub last_status: Option<i64>,
    pub last_ok: Option<bool>,
    pub last_error: Option<String>,
    pub last_response: Option<String>,
    pub last_run_at: Option<String>,
}

#[derive(Serialize, Deserialize, utoipa::ToSchema)]
pub struct TestActionResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct TestActionHistoryPayload {
    /// Jumlah history terbaru yang diuji (default 3, maks 10).
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct TestActionHistoryItem {
    pub plate_read_id: i64,
    pub plate: String,
    pub camera_id: Option<i64>,
    pub status: Option<u16>,
    pub ok: bool,
    pub body: String,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct TestActionHistoryResponse {
    pub results: Vec<TestActionHistoryItem>,
}

#[cfg(test)]
mod roi_tests {
    use super::{Exclusions, Roi, mask_excludes, mask_polygons, parse_polygons};

    #[test]
    fn parse_polygons_skips_invalid() {
        let polys = parse_polygons("10,10;50,10;50,50|1,1;2,2|a,b;c,d;e,f");
        assert_eq!(polys.len(), 1);
        assert_eq!(polys[0].len(), 3);
        assert!(parse_polygons("").is_empty());
    }

    #[test]
    fn mask_polygon_fills_triangle_inside_only() {
        // 4x4 piksel; segitiga menutupi separuh atas: (0,0)-(100,0)-(0,100)
        let mut rgb = vec![200u8; 4 * 4 * 3];
        let poly = parse_polygons("0,0;100,0;0,100");
        mask_polygons(&mut rgb, 4, 4, &poly);
        let px = |x: u32, y: u32| {
            let i = ((y * 4 + x) * 3) as usize;
            rgb[i]
        };
        assert_eq!(px(0, 0), 0); // sudut siku-siku -> kena
        assert_eq!(px(1, 1), 0); // pusat (0.375;0.375): 0.75 < 1 -> di dalam
        assert_eq!(px(3, 0), 0); // tepi atas -> kena
        assert_eq!(px(2, 2), 200); // pusat (0.625;0.625): 1.25 > 1 -> di luar
        assert_eq!(px(3, 3), 200); // sudut kanan bawah -> di luar
        // Exclusions.apply menjalankan kotak + poligon sekaligus
        let ex = Exclusions {
            rects: vec![Roi::parse("75,75,100,100").unwrap()],
            polygons: poly,
        };
        let mut rgb = vec![200u8; 4 * 4 * 3];
        ex.apply(&mut rgb, 4, 4);
        let i = ((3 * 4 + 3) * 3) as usize;
        assert_eq!(&rgb[i..i + 3], &[0, 0, 0]);
    }

    #[test]
    fn parse_exclude_list() {
        let list = Roi::parse_list("10,20,30,40; 50,60,70,80 ;salah;");
        assert_eq!(list.len(), 2);
        assert!((list[1].x1 - 0.5).abs() < 1e-6);
        assert!(Roi::parse_list("").is_empty());
    }

    #[test]
    fn mask_fills_excluded_area_only() {
        // 4x2 piksel, RGB
        let mut rgb = vec![200u8; 4 * 2 * 3];
        let zone = Roi::parse("50,0,100,50").unwrap(); // 2 kolom kanan, baris atas
        mask_excludes(&mut rgb, 4, 2, &[zone]);
        assert_eq!(&rgb[0..3], &[200, 200, 200]); // (0,0) tidak kena
        let idx = 2 * 3; // (2,0) kena
        assert_eq!(&rgb[idx..idx + 3], &[0, 0, 0]);
        let idx_row1 = (4 * 3) + 2 * 3; // (2,1) baris bawah tidak kena
        assert_eq!(&rgb[idx_row1..idx_row1 + 3], &[200, 200, 200]);
    }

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

#[cfg(test)]
mod verification_tests {
    use super::VerificationStatus;

    #[test]
    fn parses_unverifiable_status_without_treating_it_as_corrected() {
        assert_eq!(
            VerificationStatus::parse("unverifiable"),
            Some(VerificationStatus::Unverifiable)
        );
        assert_ne!(VerificationStatus::Unverifiable.as_db_value(), "CORRECTED");
    }
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DisplayConfig {
    /// Tampilkan kotak ROI di atas video (zoom diatur per kamera).
    pub show_roi: bool,
}
