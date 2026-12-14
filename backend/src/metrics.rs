//! Metrik runtime per kamera + funnel deteksi.
//!
//! Desain:
//! - counter pakai atomics (hot path tanpa lock)
//! - ring buffer (RwLock) hanya untuk sampel FPS & latency, ukuran tetap
//! - registry global berisi satu `CameraMetrics` per kamera
//!
//! Semua angka bersifat runtime (reset saat restart) — ini metrik operasional,
//! bukan data historis (itu domain tabel `plate_reads`).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

const LATENCY_SAMPLES: usize = 120;
const FPS_WINDOW_SECS: u64 = 10;

pub static FRAMES_IN: AtomicU64 = AtomicU64::new(0);
pub static FRAMES_DROPPED: AtomicU64 = AtomicU64::new(0);
pub static INFERENCES: AtomicU64 = AtomicU64::new(0);
pub static PLATES_LOGGED: AtomicU64 = AtomicU64::new(0);
pub static GATE_SKIPPED: AtomicU64 = AtomicU64::new(0);

static START: OnceLock<Instant> = OnceLock::new();

pub fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

pub fn uptime_secs() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_secs()
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Apakah error mengandung kredensial/URL rahasia? Simpan versi aman saja.
pub fn sanitize_error(message: &str) -> String {
    let mut out = String::with_capacity(message.len().min(300));
    for token in message.split_whitespace() {
        let is_rtsp = token.starts_with("rtsp://") || token.starts_with("rtsps://");
        if !is_rtsp {
            out.push_str(token);
            out.push(' ');
            continue;
        }
        // rtsp://user:pass@host/path -> rtsp://***@host/path
        match (token.find("://"), token.find('@')) {
            (Some(scheme), Some(at)) if at > scheme + 3 => {
                out.push_str(&token[..scheme + 3]);
                out.push_str("***@");
                out.push_str(&token[at + 1..]);
                out.push(' ');
            }
            _ => {
                out.push_str(token);
                out.push(' ');
            }
        }
    }
    let trimmed = out.trim();
    let mut text: String = trimmed.chars().take(300).collect();
    if trimmed.chars().count() > 300 {
        text.push('…');
    }
    text
}

#[derive(Default)]
pub struct CameraMetrics {
    // frame level
    pub frames_in: AtomicU64,
    pub frames_submitted: AtomicU64,
    pub frames_dropped: AtomicU64,
    pub frames_processed: AtomicU64,
    // plate level (funnel)
    pub candidates: AtomicU64,
    /// Kandidat yang lolos normalisasi format plat RI.
    pub normalized_ok: AtomicU64,
    pub ocr_attempted: AtomicU64,
    pub ocr_ok: AtomicU64,
    pub ocr_conf_rejected: AtomicU64,
    pub normalize_rejected: AtomicU64,
    pub vote_pending: AtomicU64,
    pub vote_confirmed: AtomicU64,
    pub duplicate_suppressed: AtomicU64,
    pub persist_ok: AtomicU64,
    pub persist_failed: AtomicU64,
    // connection health
    pub reconnects: AtomicU64,
    pub consecutive_failures: AtomicU64,
    pub fps_configured: AtomicU64,
    /// (width << 32) | height, diisi dari frame terakhir.
    pub frame_size: AtomicU64,
    // timestamps (epoch detik; 0 = belum pernah)
    pub last_frame_at: AtomicU64,
    pub last_inference_at: AtomicU64,
    pub last_plate_at: AtomicU64,
    pub last_success_at: AtomicU64,
    // rolling windows
    arrivals: RwLock<VecDeque<u64>>,
    inference_marks: RwLock<VecDeque<u64>>,
    latency_ms: RwLock<VecDeque<u32>>,
    queue_latency_ms: RwLock<VecDeque<u32>>,
    last_error: RwLock<Option<(u64, String)>>,
}

fn push_capped<T>(ring: &RwLock<VecDeque<T>>, value: T) {
    if let Ok(mut ring) = ring.write() {
        if ring.len() >= LATENCY_SAMPLES {
            ring.pop_front();
        }
        ring.push_back(value);
    }
}

pub fn on_frame(camera_id: i64) {
    let metrics = camera(camera_id);
    metrics.frames_in.fetch_add(1, Ordering::Relaxed);
    let now = now_secs();
    metrics.last_frame_at.store(now, Ordering::Relaxed);
    metrics.consecutive_failures.store(0, Ordering::Relaxed);
    push_capped(&metrics.arrivals, now);
    bump(&FRAMES_IN);
}

pub fn on_drop(camera_id: i64) {
    let metrics = camera(camera_id);
    metrics.frames_dropped.fetch_add(1, Ordering::Relaxed);
    bump(&FRAMES_DROPPED);
}

pub fn on_submitted(camera_id: i64) {
    camera(camera_id)
        .frames_submitted
        .fetch_add(1, Ordering::Relaxed);
}

pub fn on_processed(camera_id: i64, queue_latency_ms: u64, processing_latency_ms: u64) {
    let metrics = camera(camera_id);
    metrics.frames_processed.fetch_add(1, Ordering::Relaxed);
    metrics
        .last_inference_at
        .store(now_secs(), Ordering::Relaxed);
    push_capped(&metrics.latency_ms, processing_latency_ms.min(u32::MAX as u64) as u32);
    push_capped(
        &metrics.queue_latency_ms,
        queue_latency_ms.min(u32::MAX as u64) as u32,
    );
    push_capped(&metrics.inference_marks, now_secs());
    bump(&INFERENCES);
}

pub fn on_candidates(camera_id: i64, accepted: u64, stats: &EngineCounters) {
    let metrics = camera(camera_id);
    // Kandidat plat = kotak yang masuk ke OCR (bukan hasil akhir).
    metrics
        .candidates
        .fetch_add(stats.ocr_attempted, Ordering::Relaxed);
    metrics.normalized_ok.fetch_add(accepted, Ordering::Relaxed);
    metrics
        .ocr_attempted
        .fetch_add(stats.ocr_attempted, Ordering::Relaxed);
    metrics.ocr_ok.fetch_add(stats.ocr_ok, Ordering::Relaxed);
    metrics
        .normalize_rejected
        .fetch_add(stats.normalize_rejected, Ordering::Relaxed);
}

#[derive(Debug, Default, Clone)]
pub struct EngineCounters {
    pub ocr_attempted: u64,
    pub ocr_ok: u64,
    pub normalize_rejected: u64,
    /// Contoh teks yang ditolak normalisasi (maks 5 per frame).
    pub rejected_samples: Vec<(String, f32)>,
}

/// Penolakan terbaru supaya operator tahu APA yang ditolak, bukan hanya jumlahnya.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Rejection {
    pub at: u64,
    pub camera_id: i64,
    pub raw: String,
    pub confidence: f32,
    pub reason: String,
}

const REJECTION_CAP: usize = 50;
static REJECTIONS: OnceLock<Mutex<std::collections::VecDeque<Rejection>>> = OnceLock::new();

pub fn record_rejection(camera_id: i64, raw: &str, confidence: f32, reason: &str) {
    let list = REJECTIONS.get_or_init(|| Mutex::new(std::collections::VecDeque::new()));
    let Ok(mut list) = list.lock() else { return };
    if list.len() >= REJECTION_CAP {
        list.pop_front();
    }
    list.push_back(Rejection {
        at: now_secs(),
        camera_id,
        raw: raw.chars().take(80).collect(),
        confidence: (confidence * 1000.0).round() / 1000.0,
        reason: reason.to_string(),
    });
}

pub fn rejections_json() -> Value {
    let list = REJECTIONS.get_or_init(|| Mutex::new(std::collections::VecDeque::new()));
    let items: Vec<Rejection> = list
        .lock()
        .map(|l| l.iter().rev().cloned().collect())
        .unwrap_or_default();
    serde_json::to_value(items).unwrap_or(Value::Null)
}

pub fn on_conf_rejected(camera_id: i64) {
    camera(camera_id)
        .ocr_conf_rejected
        .fetch_add(1, Ordering::Relaxed);
}

pub fn on_vote_pending(camera_id: i64) {
    camera(camera_id)
        .vote_pending
        .fetch_add(1, Ordering::Relaxed);
}

pub fn on_vote_confirmed(camera_id: i64) {
    let metrics = camera(camera_id);
    metrics.vote_confirmed.fetch_add(1, Ordering::Relaxed);
    metrics.last_plate_at.store(now_secs(), Ordering::Relaxed);
}

pub fn on_duplicate(camera_id: i64) {
    camera(camera_id)
        .duplicate_suppressed
        .fetch_add(1, Ordering::Relaxed);
}

pub fn on_persist(camera_id: i64, ok: bool) {
    let metrics = camera(camera_id);
    if ok {
        metrics.persist_ok.fetch_add(1, Ordering::Relaxed);
        metrics.last_success_at.store(now_secs(), Ordering::Relaxed);
        bump(&PLATES_LOGGED);
    } else {
        metrics.persist_failed.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn on_reconnect(camera_id: i64) {
    camera(camera_id)
        .reconnects
        .fetch_add(1, Ordering::Relaxed);
}

pub fn on_error(camera_id: i64, message: &str) {
    let metrics = camera(camera_id);
    metrics.consecutive_failures.fetch_add(1, Ordering::Relaxed);

    // Guard diikat ke variabel supaya urutan drop aman (guard sebelum Arc).
    let sanitized = sanitize_error(message);
    let guard = metrics.last_error.write();
    if let Ok(mut slot) = guard {
        *slot = Some((now_secs(), sanitized));
    }
}

pub fn set_frame_size(camera_id: i64, width: u32, height: u32) {
    camera(camera_id)
        .frame_size
        .store(((width as u64) << 32) | height as u64, Ordering::Relaxed);
}

pub fn set_fps(camera_id: i64, fps: u64) {
    camera(camera_id)
        .fps_configured
        .store(fps.max(1), Ordering::Relaxed);
}

// ---------------------------------------------------------------- registry

static REGISTRY: OnceLock<RwLock<HashMap<i64, Arc<CameraMetrics>>>> = OnceLock::new();

fn registry() -> &'static RwLock<HashMap<i64, Arc<CameraMetrics>>> {
    REGISTRY.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Ambil (atau buat) metrik untuk satu kamera.
pub fn camera(camera_id: i64) -> Arc<CameraMetrics> {
    if let Some(existing) = registry()
        .read()
        .ok()
        .and_then(|map| map.get(&camera_id).cloned())
    {
        return existing;
    }

    let mut map = registry().write().expect("metrics registry poisoned");
    map.entry(camera_id)
        .or_insert_with(|| Arc::new(CameraMetrics::default()))
        .clone()
}

pub fn forget(camera_id: i64) {
    if let Ok(mut map) = registry().write() {
        map.remove(&camera_id);
    }
}

fn rate_per_sec(ring: &RwLock<VecDeque<u64>>, window_secs: u64) -> f64 {
    let Ok(ring) = ring.read() else { return 0.0 };
    let Some(&last) = ring.back() else { return 0.0 };
    let cutoff = last.saturating_sub(window_secs);
    let count = ring.iter().filter(|&&ts| ts >= cutoff).count() as f64;
    let span = window_secs.min(last.saturating_sub(ring.front().copied().unwrap_or(last)).max(1)) as f64;
    if count == 0.0 {
        0.0
    } else {
        count / span
    }
}

fn latency_stats(ring: &RwLock<VecDeque<u32>>) -> (f64, u64, u32) {
    let Ok(ring) = ring.read() else {
        return (0.0, 0, 0);
    };
    if ring.is_empty() {
        return (0.0, 0, 0);
    }
    let sum: u64 = ring.iter().map(|&v| v as u64).sum();
    let mut sorted: Vec<u32> = ring.iter().copied().collect();
    sorted.sort_unstable();
    let idx = ((sorted.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    (sum as f64 / sorted.len() as f64, sorted[idx] as u64, *sorted.last().unwrap())
}

/// Status operasional kamera. Tidak pernah "healthy" hanya karena handle ada.
pub fn camera_status(
    metrics: &CameraMetrics,
    running: bool,
    frame_age_secs: Option<u64>,
    warn_secs: u64,
    restart_secs: u64,
) -> &'static str {
    if !running {
        return "disabled";
    }
    let frames = metrics.frames_in.load(Ordering::Relaxed);
    let Some(age) = frame_age_secs else {
        return "starting";
    };
    if frames == 0 {
        // Belum pernah ada frame: masih start / lambat, atau memang gagal terus.
        let failures = metrics.consecutive_failures.load(Ordering::Relaxed);
        if age > restart_secs || (failures > 0 && age > warn_secs) {
            return "offline";
        }
        return if age > warn_secs { "degraded" } else { "starting" };
    }
    if age > restart_secs {
        return "offline";
    }
    if age > warn_secs {
        return "degraded";
    }

    let dropped = metrics.frames_dropped.load(Ordering::Relaxed);
    let total = frames.max(1);
    if dropped * 100 / total > 10 {
        return "degraded";
    }
    if metrics.consecutive_failures.load(Ordering::Relaxed) > 0 {
        return "degraded";
    }

    "healthy"
}

pub fn camera_json(id: i64, metrics: &CameraMetrics) -> Value {
    let frames_in = metrics.frames_in.load(Ordering::Relaxed);
    let dropped = metrics.frames_dropped.load(Ordering::Relaxed);
    let (avg_ms, p95_ms, max_ms) = latency_stats(&metrics.latency_ms);
    let (queue_avg, queue_p95, queue_max) = latency_stats(&metrics.queue_latency_ms);
    let size = metrics.frame_size.load(Ordering::Relaxed);
    let (frame_width, frame_height) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);

    let last_error = metrics
        .last_error
        .read()
        .ok()
        .and_then(|slot| slot.clone())
        .map(|(ts, message)| json!({ "at": ts, "message": message }));

    json!({
        "camera_id": id,
        "fps_configured": metrics.fps_configured.load(Ordering::Relaxed),
        "frame_width": frame_width,
        "frame_height": frame_height,
        "fps_actual": round2(rate_per_sec(&metrics.arrivals, FPS_WINDOW_SECS)),
        "fps_inference": round2(rate_per_sec(&metrics.inference_marks, FPS_WINDOW_SECS)),
        "frames_in": frames_in,
        "frames_submitted": metrics.frames_submitted.load(Ordering::Relaxed),
        "frames_processed": metrics.frames_processed.load(Ordering::Relaxed),
        "frames_dropped": dropped,
        "drop_pct": round2(if frames_in == 0 { 0.0 } else { dropped as f64 * 100.0 / frames_in as f64 }),
        "candidates": metrics.candidates.load(Ordering::Relaxed),
        "normalized_ok": metrics.normalized_ok.load(Ordering::Relaxed),
        "ocr_attempted": metrics.ocr_attempted.load(Ordering::Relaxed),
        "ocr_ok": metrics.ocr_ok.load(Ordering::Relaxed),
        "ocr_conf_rejected": metrics.ocr_conf_rejected.load(Ordering::Relaxed),
        "normalize_rejected": metrics.normalize_rejected.load(Ordering::Relaxed),
        "vote_pending": metrics.vote_pending.load(Ordering::Relaxed),
        "vote_confirmed": metrics.vote_confirmed.load(Ordering::Relaxed),
        "duplicate_suppressed": metrics.duplicate_suppressed.load(Ordering::Relaxed),
        "persist_ok": metrics.persist_ok.load(Ordering::Relaxed),
        "persist_failed": metrics.persist_failed.load(Ordering::Relaxed),
        "reconnects": metrics.reconnects.load(Ordering::Relaxed),
        "consecutive_failures": metrics.consecutive_failures.load(Ordering::Relaxed),
        "latency_ms": { "avg": round2(avg_ms), "p95": p95_ms, "max": max_ms },
        "queue_latency_ms": { "avg": round2(queue_avg), "p95": queue_p95, "max": queue_max },
        "last_frame_at": opt_ts(metrics.last_frame_at.load(Ordering::Relaxed)),
        "last_inference_at": opt_ts(metrics.last_inference_at.load(Ordering::Relaxed)),
        "last_plate_at": opt_ts(metrics.last_plate_at.load(Ordering::Relaxed)),
        "last_success_at": opt_ts(metrics.last_success_at.load(Ordering::Relaxed)),
        "last_error": last_error,
    })
}

fn opt_ts(value: u64) -> Value {
    if value == 0 {
        Value::Null
    } else {
        json!(value)
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Funnel agregat (frame-level dan plate-level dipisah).
pub fn funnel_json() -> Value {
    let cameras: Vec<Arc<CameraMetrics>> = registry()
        .read()
        .map(|map| map.values().cloned().collect())
        .unwrap_or_default();

    let sum = |f: fn(&CameraMetrics) -> u64| cameras.iter().map(|m| f(m)).sum::<u64>();

    json!({
        // frame level
        "frames_received": sum(|m| m.frames_in.load(Ordering::Relaxed)),
        "frames_submitted": sum(|m| m.frames_submitted.load(Ordering::Relaxed)),
        "frames_dropped": sum(|m| m.frames_dropped.load(Ordering::Relaxed)),
        "frames_processed": sum(|m| m.frames_processed.load(Ordering::Relaxed)),
        // plate level
        "plate_candidates": sum(|m| m.candidates.load(Ordering::Relaxed)),
        "normalized_ok": sum(|m| m.normalized_ok.load(Ordering::Relaxed)),
        "ocr_attempted": sum(|m| m.ocr_attempted.load(Ordering::Relaxed)),
        "ocr_successful": sum(|m| m.ocr_ok.load(Ordering::Relaxed)),
        "ocr_confidence_rejected": sum(|m| m.ocr_conf_rejected.load(Ordering::Relaxed)),
        "normalization_rejected": sum(|m| m.normalize_rejected.load(Ordering::Relaxed)),
        "voting_pending": sum(|m| m.vote_pending.load(Ordering::Relaxed)),
        "voting_confirmed": sum(|m| m.vote_confirmed.load(Ordering::Relaxed)),
        "duplicate_suppressed": sum(|m| m.duplicate_suppressed.load(Ordering::Relaxed)),
        "events_persisted": sum(|m| m.persist_ok.load(Ordering::Relaxed)),
        "events_failed": sum(|m| m.persist_failed.load(Ordering::Relaxed)),
    })
}

pub fn snapshot() -> Value {
    // Field lama dipertahankan supaya integrasi/monitoring existing tidak pecah.
    json!({
        "frames_in": FRAMES_IN.load(Ordering::Relaxed),
        "frames_dropped": FRAMES_DROPPED.load(Ordering::Relaxed),
        "inferences": INFERENCES.load(Ordering::Relaxed),
        "plates_logged": PLATES_LOGGED.load(Ordering::Relaxed),
        "gate_skipped": GATE_SKIPPED.load(Ordering::Relaxed),
        "uptime_secs": uptime_secs(),
        "funnel": funnel_json(),
        "per_camera": per_camera_json(),
    })
}

pub fn per_camera_json() -> Value {
    let cameras: Vec<(i64, Arc<CameraMetrics>)> = registry()
        .read()
        .map(|map| map.iter().map(|(id, m)| (*id, m.clone())).collect())
        .unwrap_or_default();

    let mut out = serde_json::Map::new();
    for (id, metrics) in cameras {
        out.insert(id.to_string(), camera_json(id, &metrics));
    }
    Value::Object(out)
}

/// Umur frame terakhir untuk metrik satu kamera (detik).
pub fn frame_age_secs(camera_id: i64) -> Option<u64> {
    let metrics = camera(camera_id);
    let last = metrics.last_frame_at.load(Ordering::Relaxed);
    if last == 0 {
        None
    } else {
        Some(now_secs().saturating_sub(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_rtsp_credentials() {
        let raw = "gst error rtsp://user:secret@10.0.0.1:554/path failed";
        let clean = sanitize_error(raw);
        assert!(!clean.contains("secret"));
        assert!(clean.contains("rtsp://***@10.0.0.1:554/path"));
    }

    #[test]
    fn keeps_camera_counters_separate() {
        let a = camera(9101);
        let b = camera(9102);
        a.frames_in.fetch_add(3, Ordering::Relaxed);
        b.frames_in.fetch_add(1, Ordering::Relaxed);
        assert_eq!(a.frames_in.load(Ordering::Relaxed), 3);
        assert_eq!(b.frames_in.load(Ordering::Relaxed), 1);
        forget(9101);
        forget(9102);
    }

    #[test]
    fn status_never_healthy_without_frames() {
        let metrics = CameraMetrics::default();
        assert_eq!(camera_status(&metrics, true, None, 15, 30), "starting");
        assert_eq!(camera_status(&metrics, true, Some(40), 15, 30), "offline");
        assert_eq!(camera_status(&metrics, true, Some(20), 15, 30), "degraded");
        assert_eq!(camera_status(&metrics, false, Some(0), 15, 30), "disabled");
        metrics.frames_in.fetch_add(10, Ordering::Relaxed);
        assert_eq!(camera_status(&metrics, true, Some(1), 15, 30), "healthy");
    }

    #[test]
    fn p95_from_ring() {
        let metrics = CameraMetrics::default();
        for value in 1..=100u32 {
            push_capped(&metrics.latency_ms, value);
        }
        let (avg, p95, max) = latency_stats(&metrics.latency_ms);
        assert!(avg > 0.0);
        assert_eq!(p95, 95);
        assert_eq!(max, 100);
    }
}
