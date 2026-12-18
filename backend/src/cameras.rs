//! Supervisor stream RTSP multi-kamera.
//!
//! Satu `CameraHandle` per kamera aktif. Menghapus handle = men-drop sender
//! `watch`/`broadcast`, yang membuat task ingest kamera itu selesai sendiri.
//! Watchdog memantau umur frame dan merestart pipeline kamera yang membeku
//! (dengan exponential backoff) tanpa mengganggu kamera lain.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::{broadcast, mpsc, watch, RwLock};

use crate::models::{Camera, CameraConfig, Exclusions, Roi, VideoFrame};
use crate::rtsp::start_rtsp_ingest;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn roi_of(camera: &Camera) -> Option<Roi> {
    camera.roi.as_deref().and_then(Roi::parse)
}

fn excludes_of(camera: &Camera) -> Exclusions {
    Exclusions::from_camera(camera)
}

pub struct CameraHandle {
    config_tx: watch::Sender<CameraConfig>,
    jpeg_tx: broadcast::Sender<Option<axum::body::Bytes>>,
    /// Epoch detik frame terakhir yang berhasil diterima dari kamera.
    last_frame: Arc<AtomicU64>,
    /// Konfigurasi terakhir (dipakai watchdog untuk restart).
    camera: Camera,
}

#[derive(Debug, Clone, Serialize)]
pub struct CameraStatus {
    pub id: i64,
    pub name: String,
    pub status: &'static str,
    pub frame_age_secs: Option<u64>,
    pub reconnects: u64,
    pub drop_pct: f64,
}

#[derive(Default)]
struct BackoffState {
    next_restart: Option<Instant>,
    delay_secs: u64,
    /// Kapan terakhir kali watchdog merestart kamera ini (epoch detik).
    restarted_at: u64,
}

pub struct CameraSupervisor {
    handles: RwLock<HashMap<i64, CameraHandle>>,
    frame_tx: mpsc::Sender<(i64, Option<Roi>, Exclusions, VideoFrame)>,
    shutdown_tx: broadcast::Sender<()>,
    /// Untuk mendekripsi kredensial RTSP milik kamera.
    encryption_key: Vec<u8>,
    backoff: RwLock<HashMap<i64, BackoffState>>,
}

impl CameraSupervisor {
    pub fn new(
        frame_tx: mpsc::Sender<(i64, Option<Roi>, Exclusions, VideoFrame)>,
        shutdown_tx: broadcast::Sender<()>,
        encryption_key: Vec<u8>,
    ) -> Self {
        Self {
            handles: RwLock::new(HashMap::new()),
            frame_tx,
            shutdown_tx,
            encryption_key,
            backoff: RwLock::new(HashMap::new()),
        }
    }

    /// Selaraskan runtime dengan isi DB: aktif -> start/update, non-aktif -> stop.
    pub async fn sync(&self, camera: &Camera) {
        if !camera.enabled {
            self.stop(camera.id).await;
            return;
        }
        if !self.update(camera).await {
            self.start(camera).await;
        }
    }

    async fn start(&self, camera: &Camera) {
        let (config_tx, config_rx) = watch::channel(CameraConfig {
            rtsp_url: crate::camera_auth::build_url(camera, &self.encryption_key),
            fps: camera.fps.max(1) as u32,
            roi: roi_of(camera),
            excludes: excludes_of(camera),
        });
        let (jpeg_tx, _) = broadcast::channel::<Option<axum::body::Bytes>>(8);

        let camera_id = camera.id;
        let jpeg_tx_task = jpeg_tx.clone();
        let frame_tx = self.frame_tx.clone();
        let shutdown_rx = self.shutdown_tx.subscribe();
        let last_frame = Arc::new(AtomicU64::new(now_secs()));

        let last_frame_task = last_frame.clone();
        tokio::spawn(async move {
            if let Err(e) = start_rtsp_ingest(
                camera_id,
                jpeg_tx_task,
                frame_tx,
                config_rx,
                shutdown_rx,
                last_frame_task,
            )
            .await
            {
                tracing::error!("[CAM {}] ingest error: {:?}", camera_id, e);
            }
        });

        crate::metrics::set_fps(camera_id, camera.fps.max(1) as u64);

        // Handle lama (kalau ada) di-drop di sini -> task lamanya berhenti.
        self.handles.write().await.insert(
            camera_id,
            CameraHandle {
                config_tx,
                jpeg_tx,
                last_frame,
                camera: camera.clone(),
            },
        );
    }

    async fn update(&self, camera: &Camera) -> bool {
        let mut handles = self.handles.write().await;
        let Some(handle) = handles.get_mut(&camera.id) else {
            return false;
        };

        let sent = handle
            .config_tx
            .send(CameraConfig {
                rtsp_url: crate::camera_auth::build_url(camera, &self.encryption_key),
                fps: camera.fps.max(1) as u32,
                roi: roi_of(camera),
                excludes: excludes_of(camera),
            })
            .is_ok();

        if sent {
            // Simpan salinan konfigurasi terbaru: watchdog restart dan status
            // kamera harus memakai FPS/ROI/nama yang baru, bukan nilai saat start.
            handle.camera = camera.clone();
            crate::metrics::set_fps(camera.id, camera.fps.max(1) as u64);
        }

        sent
    }

    /// Hentikan ingest satu kamera (dan lupakan state backoff-nya).
    pub async fn stop(&self, camera_id: i64) {
        self.drop_handle(camera_id).await;
        self.backoff.write().await.remove(&camera_id);
        crate::metrics::forget(camera_id);
    }

    /// Hentikan handle tanpa menyentuh metrik/backoff (dipakai restart watchdog).
    async fn drop_handle(&self, camera_id: i64) {
        self.handles.write().await.remove(&camera_id);
    }

    pub async fn running(&self, camera_id: i64) -> bool {
        self.handles.read().await.contains_key(&camera_id)
    }

    pub async fn stream(
        &self,
        camera_id: i64,
    ) -> Option<broadcast::Receiver<Option<axum::body::Bytes>>> {
        self.handles
            .read()
            .await
            .get(&camera_id)
            .map(|h| h.jpeg_tx.subscribe())
    }

    /// Umur frame terakhir (detik). None kalau kamera tidak berjalan.
    pub async fn last_frame_age(&self, camera_id: i64) -> Option<u64> {
        self.handles
            .read()
            .await
            .get(&camera_id)
            .map(|h| now_secs().saturating_sub(h.last_frame.load(Ordering::Relaxed)))
    }

    /// (total kamera berjalan, yang masih berjalan, yang frame-nya basi >30 detik)
    pub async fn summary(&self) -> (usize, usize, usize) {
        let handles = self.handles.read().await;
        let stale = handles
            .values()
            .filter(|h| now_secs().saturating_sub(h.last_frame.load(Ordering::Relaxed)) > 30)
            .count();
        (handles.len(), handles.len(), stale)
    }

    /// Status operasional tiap kamera — bukan hanya "handle masih ada".
    pub async fn list_statuses(&self, warn_secs: u64, restart_secs: u64) -> Vec<CameraStatus> {
        let handles = self.handles.read().await;
        let now = now_secs();

        handles
            .iter()
            .map(|(id, handle)| {
                let age = Some(now.saturating_sub(handle.last_frame.load(Ordering::Relaxed)));
                let metrics = crate::metrics::camera(*id);
                let status =
                    crate::metrics::camera_status(&metrics, true, age, warn_secs, restart_secs);
                let frames = metrics.frames_in.load(Ordering::Relaxed).max(1);
                let dropped = metrics.frames_dropped.load(Ordering::Relaxed);

                CameraStatus {
                    id: *id,
                    name: handle.camera.name.clone(),
                    status,
                    frame_age_secs: age,
                    reconnects: metrics.reconnects.load(Ordering::Relaxed),
                    drop_pct: (dropped as f64 * 100.0 / frames as f64 * 100.0).round() / 100.0,
                }
            })
            .collect()
    }

    /// Satu iterasi watchdog: restart pipeline kamera yang frame-nya basi.
    /// Exponential backoff per kamera, jadi tidak ada restart loop.
    pub async fn watchdog_once(&self, warn_secs: u64, restart_secs: u64) -> Vec<i64> {
        let candidates: Vec<(i64, Camera, u64)> = {
            let handles = self.handles.read().await;
            let now = now_secs();
            handles
                .iter()
                .map(|(id, handle)| {
                    let age = now.saturating_sub(handle.last_frame.load(Ordering::Relaxed));
                    (*id, handle.camera.clone(), age)
                })
                .filter(|(_, camera, age)| camera.enabled && *age > restart_secs)
                .collect()
        };

        let mut restarted = Vec::new();

        for (id, camera, age) in candidates {
            let delay_secs = {
                let mut backoff = self.backoff.write().await;
                let state = backoff.entry(id).or_default();
                let now = Instant::now();

                if let Some(next) = state.next_restart {
                    if now < next {
                        continue;
                    }
                }

                state.delay_secs = if state.delay_secs == 0 {
                    restart_secs.clamp(5, 30)
                } else {
                    (state.delay_secs * 2).min(300)
                };
                state.next_restart = Some(now + Duration::from_secs(state.delay_secs));
                state.restarted_at = now_secs();
                state.delay_secs
            };

            tracing::warn!(
                "[CAM {}] frame basi {}s (batas {}s) -> restart pipeline (backoff {}s)",
                id,
                age,
                restart_secs,
                delay_secs
            );

            crate::metrics::on_reconnect(id);
            self.drop_handle(id).await;
            self.start(&camera).await;
            restarted.push(id);
        }

        // Reset backoff HANYA kalau kamera benar-benar mengirim frame setelah
        // restart terakhir — supaya backoff tidak ter-reset oleh start yang baru.
        {
            let handles = self.handles.read().await;
            let now = now_secs();
            let mut backoff = self.backoff.write().await;

            for (id, handle) in handles.iter() {
                let age = now.saturating_sub(handle.last_frame.load(Ordering::Relaxed));
                let Some(state) = backoff.get(id) else { continue };
                let last_frame_at = crate::metrics::camera(*id)
                    .last_frame_at
                    .load(Ordering::Relaxed);

                if age <= warn_secs && last_frame_at >= state.restarted_at {
                    backoff.remove(id);
                }
            }
        }

        restarted
    }

    /// Jalankan watchdog berkala sampai proses berhenti.
    pub fn spawn_watchdog(self: &Arc<Self>, shutdown_tx: broadcast::Sender<()>) {
        let supervisor = self.clone();
        let mut shutdown_rx = shutdown_tx.subscribe();

        tokio::spawn(async move {
            let (warn_secs, restart_secs) = crate::handlers::health::thresholds();
            let tick_secs = crate::config::u64_var("WATCHDOG_TICK_SECS", 5).max(1);
            let mut ticker = tokio::time::interval(Duration::from_secs(tick_secs));
            ticker.tick().await; // buang tick pertama

            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        let restarted = supervisor.watchdog_once(warn_secs, restart_secs).await;
                        if !restarted.is_empty() {
                            tracing::warn!("[WATCHDOG] kamera direstart: {:?}", restarted);
                        }
                    }
                    _ = shutdown_rx.recv() => return,
                }
            }
        });
    }

    /// Kamera aktif dengan id terkecil (dipakai `/api/stream` tanpa parameter).
    pub async fn first_running(&self) -> Option<i64> {
        self.handles.read().await.keys().min().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_camera(id: i64, name: &str, fps: i64) -> Camera {
        Camera {
            id,
            name: name.to_string(),
            rtsp_url: "rtsp://example/stream".to_string(),
            fps,
            enabled: true,
            roi: Some("10,10,90,90".to_string()),
            exclude_zones: None,
            exclude_polygons: None,
            lpr_engine: Some("fastalpr".to_string()),
            rtsp_auth_enc: None,
            display_zoom: false,
            batch_enabled: false,
            batch_idle_secs: 20,
        }
    }

    #[tokio::test]
    async fn update_replaces_cached_camera_and_fps_metric() {
        let id = 987_654;
        crate::metrics::forget(id);
        let (frame_tx, _) = mpsc::channel(1);
        let (shutdown_tx, _) = broadcast::channel(1);
        let supervisor = CameraSupervisor::new(frame_tx, shutdown_tx, Vec::new());

        let old = sample_camera(id, "Lama", 10);
        let (config_tx, config_rx) = watch::channel(CameraConfig {
            rtsp_url: old.rtsp_url.clone(),
            fps: 10,
            roi: roi_of(&old),
            excludes: excludes_of(&old),
        });
        let (jpeg_tx, _) = broadcast::channel(1);
        supervisor.handles.write().await.insert(
            id,
            CameraHandle {
                config_tx,
                jpeg_tx,
                last_frame: Arc::new(AtomicU64::new(0)),
                camera: old,
            },
        );

        let updated = sample_camera(id, "Baru", 2);
        assert!(supervisor.update(&updated).await);

        let config = config_rx.borrow();
        assert_eq!(config.fps, 2);
        let handles = supervisor.handles.read().await;
        let handle = handles.get(&id).unwrap();
        assert_eq!(handle.camera.name, "Baru");
        assert_eq!(handle.camera.fps, 2);
        drop(handles);
        assert_eq!(
            crate::metrics::camera(id)
                .fps_configured
                .load(Ordering::Relaxed),
            2
        );
        crate::metrics::forget(id);
    }
}
