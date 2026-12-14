//! Supervisor stream RTSP multi-kamera.
//!
//! Satu `CameraHandle` per kamera aktif. Menghapus handle = men-drop sender
//! `watch`/`broadcast`, yang membuat task ingest kamera itu selesai sendiri.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::{broadcast, mpsc, watch, RwLock};

use crate::models::{Camera, CameraConfig, Roi, VideoFrame};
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

pub struct CameraHandle {
    config_tx: watch::Sender<CameraConfig>,
    jpeg_tx: broadcast::Sender<Option<axum::body::Bytes>>,
    /// Epoch detik frame terakhir yang berhasil diterima dari kamera.
    last_frame: Arc<AtomicU64>,
}

pub struct CameraSupervisor {
    handles: RwLock<HashMap<i64, CameraHandle>>,
    frame_tx: mpsc::Sender<(i64, Option<Roi>, VideoFrame)>,
    shutdown_tx: broadcast::Sender<()>,
    /// Untuk mendekripsi kredensial RTSP milik kamera.
    encryption_key: Vec<u8>,
}

impl CameraSupervisor {
    pub fn new(
        frame_tx: mpsc::Sender<(i64, Option<Roi>, VideoFrame)>,
        shutdown_tx: broadcast::Sender<()>,
        encryption_key: Vec<u8>,
    ) -> Self {
        Self {
            handles: RwLock::new(HashMap::new()),
            frame_tx,
            shutdown_tx,
            encryption_key,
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

        // Handle lama (kalau ada) di-drop di sini -> task lamanya berhenti.
        self.handles.write().await.insert(
            camera_id,
            CameraHandle {
                config_tx,
                jpeg_tx,
                last_frame,
            },
        );
    }

    async fn update(&self, camera: &Camera) -> bool {
        let handles = self.handles.read().await;
        match handles.get(&camera.id) {
            Some(handle) => handle
                .config_tx
                .send(CameraConfig {
                    rtsp_url: crate::camera_auth::build_url(camera, &self.encryption_key),
                    fps: camera.fps.max(1) as u32,
                    roi: roi_of(camera),
                })
                .is_ok(),
            None => false,
        }
    }

    pub async fn stop(&self, camera_id: i64) {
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

    /// Kamera aktif dengan id terkecil (dipakai `/api/stream` tanpa parameter).
    pub async fn first_running(&self) -> Option<i64> {
        self.handles.read().await.keys().min().copied()
    }

}
