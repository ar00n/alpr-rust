use futures::stream::StreamExt;
use gstreamer::prelude::*;
use gstreamer_app::AppSink;
use gstreamer_pbutils::Discoverer;
use std::sync::{
    atomic::{AtomicU32, AtomicU64, Ordering},
    Arc,
};
use std::time::{SystemTime, UNIX_EPOCH};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};

use crate::models::{CameraConfig, Roi, VideoFrame};

/// Sembunyikan user:password pada URL sebelum masuk log.
fn redact_url(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut parsed) => {
            if !parsed.username().is_empty() || parsed.password().is_some() {
                let _ = parsed.set_username("***");
                let _ = parsed.set_password(Some("***"));
            }
            parsed.to_string()
        }
        Err(_) => "<url tidak valid>".to_string(),
    }
}

pub async fn validate_rtsp_url(url: String, timeout_secs: u64) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        gstreamer::init().map_err(|e| e.to_string())?;

        let timeout = gstreamer::ClockTime::from_seconds(timeout_secs);
        let discoverer = Discoverer::new(timeout).map_err(|e| e.to_string())?;

        match discoverer.discover_uri(&url) {
            Ok(_info) => Ok(()),
            Err(e) => Err(format!("Failed to connect to RTSP stream: {}", e)),
        }
    })
    .await
    .map_err(|e| format!("Task joined failed: {}", e))?
}

/// Satu task per kamera: RTSP -> decode -> videorate -> 2 appsink.
/// Frame JPEG dikirim ke `jpeg_tx` (live view), frame RGB ke `frame_tx` (antrean
/// inferensi bersama semua kamera).
pub async fn start_rtsp_ingest(
    camera_id: i64,
    jpeg_tx: broadcast::Sender<Option<axum::body::Bytes>>,
    frame_tx: mpsc::Sender<(i64, Option<Roi>, VideoFrame)>,
    mut config_rx: watch::Receiver<CameraConfig>,
    mut shutdown_rx: broadcast::Receiver<()>,
    last_frame: Arc<AtomicU64>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    gstreamer::init()?;

    loop {
        let (rtsp_url, fps) = {
            let config = config_rx.borrow();
            (config.rtsp_url.clone(), config.fps)
        };

        tracing::info!(
            "[CAM {}] Starting GStreamer pipeline for {}",
            camera_id,
            redact_url(&rtsp_url)
        );

        let current_fps = Arc::new(AtomicU32::new(fps));

        let pipeline_str = format!(
            "rtspsrc location={} latency=100 ! decodebin ! videorate name=rate_limiter drop-only=true ! tee name=t \
             t. ! queue ! videoconvert ! video/x-raw,format=RGB ! appsink name=rust_sink drop=true max-buffers=1 \
             t. ! queue ! videoconvert ! jpegenc quality=20 ! appsink name=browser_sink drop=true max-buffers=1",
            rtsp_url
        );

        let pipeline = match gstreamer::parse::launch(&pipeline_str) {
            Ok(p) => p.downcast::<gstreamer::Pipeline>().unwrap(),
            Err(e) => {
                tracing::error!("[CAM {}] Failed to launch pipeline: {}. Retrying in 1s...", camera_id, e);
                let _ = jpeg_tx.send(None);
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => continue,
                    _ = shutdown_rx.recv() => return Ok(()),
                }
            }
        };

        let rate_limiter = pipeline.by_name("rate_limiter").unwrap();
        rate_limiter.set_property("max-rate", current_fps.load(Ordering::Relaxed).max(1) as i32);

        let browser_sink = pipeline.by_name("browser_sink").unwrap();
        let browser_appsink = browser_sink.downcast::<AppSink>().unwrap();

        let jpeg_tx_clone = jpeg_tx.clone();
        let fps_browser = current_fps.clone();

        browser_appsink.set_callbacks(
            gstreamer_app::AppSinkCallbacks::builder()
                .new_sample(move |appsink| {
                    let sample = appsink
                        .pull_sample()
                        .map_err(|_| gstreamer::FlowError::Eos)?;

                    if fps_browser.load(Ordering::Relaxed) == 0 {
                        return Ok(gstreamer::FlowSuccess::Ok);
                    }

                    let buffer = sample.buffer().ok_or(gstreamer::FlowError::Error)?;
                    let map = buffer
                        .map_readable()
                        .map_err(|_| gstreamer::FlowError::Error)?;

                    let bytes = axum::body::Bytes::copy_from_slice(map.as_slice());
                    let _ = jpeg_tx_clone.send(Some(bytes));

                    Ok(gstreamer::FlowSuccess::Ok)
                })
                .build(),
        );

        let rust_sink = pipeline.by_name("rust_sink").unwrap();
        let rust_appsink = rust_sink.downcast::<AppSink>().unwrap();

        let fps_rust = current_fps.clone();
        let frame_tx_clone = frame_tx.clone();
        let roi = config_rx.borrow().roi;
        let last_frame_cb = last_frame.clone();

        let mut cached_caps: Option<(gstreamer::Caps, u32, u32)> = None;

        rust_appsink.set_callbacks(
            gstreamer_app::AppSinkCallbacks::builder()
                .new_sample(move |appsink| {
                    let sample = appsink
                        .pull_sample()
                        .map_err(|_| gstreamer::FlowError::Eos)?;

                    if fps_rust.load(Ordering::Relaxed) == 0 {
                        return Ok(gstreamer::FlowSuccess::Ok);
                    }

                    let caps = sample.caps().ok_or(gstreamer::FlowError::Error)?;

                    let (width, height) = if let Some((ref c, w, h)) = cached_caps {
                        if c.as_ref() == caps {
                            (w, h)
                        } else {
                            let s = caps.structure(0).ok_or(gstreamer::FlowError::Error)?;
                            let w = s
                                .get::<i32>("width")
                                .map_err(|_| gstreamer::FlowError::Error)?
                                as u32;
                            let h = s
                                .get::<i32>("height")
                                .map_err(|_| gstreamer::FlowError::Error)?
                                as u32;
                            cached_caps = Some((caps.to_owned(), w, h));
                            (w, h)
                        }
                    } else {
                        let s = caps.structure(0).ok_or(gstreamer::FlowError::Error)?;
                        let w = s
                            .get::<i32>("width")
                            .map_err(|_| gstreamer::FlowError::Error)?
                            as u32;
                        let h = s
                            .get::<i32>("height")
                            .map_err(|_| gstreamer::FlowError::Error)?
                            as u32;
                        cached_caps = Some((caps.to_owned(), w, h));
                        (w, h)
                    };

                    let buffer = sample.buffer().ok_or(gstreamer::FlowError::Error)?;

                    let frame = VideoFrame {
                        buffer: buffer.to_owned(),
                        width,
                        height,
                    };

                    crate::metrics::bump(&crate::metrics::FRAMES_IN);
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    last_frame_cb.store(now, Ordering::Relaxed);

                    // Antrean penuh = detektor masih sibuk. Frame dibuang, bukan menumpuk:
                    // frame terbaru selalu lebih berguna untuk plat yang bergerak.
                    if frame_tx_clone.try_send((camera_id, roi, frame)).is_err() {
                        crate::metrics::bump(&crate::metrics::FRAMES_DROPPED);
                    }

                    Ok(gstreamer::FlowSuccess::Ok)
                })
                .build(),
        );

        if let Err(err) = pipeline.set_state(gstreamer::State::Playing) {
            tracing::error!("[CAM {}] Failed to set pipeline to Playing: {}. Retrying...", camera_id, err);
            stop_pipeline(&pipeline, &jpeg_tx);
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => continue,
                _ = shutdown_rx.recv() => return Ok(()),
            }
        }

        let bus = pipeline.bus().unwrap();
        let mut bus_stream = bus.stream();

        loop {
            tokio::select! {
                msg = bus_stream.next() => {
                    let Some(msg) = msg else { break };
                    match msg.view() {
                        gstreamer::MessageView::Error(err) => {
                            tracing::error!("[CAM {}] GStreamer error: {} ({:?})", camera_id, err.error(), err.debug());
                            break;
                        }
                        gstreamer::MessageView::Eos(..) => {
                            tracing::info!("[CAM {}] GStreamer End of Stream", camera_id);
                            break;
                        }
                        _ => (),
                    }
                }

                res = config_rx.changed() => {
                    if res.is_err() {
                        // Sender di-drop (kamera dihapus/di-nonaktifkan): hentikan task.
                        stop_pipeline(&pipeline, &jpeg_tx);
                        return Ok(());
                    }

                    let config = config_rx.borrow();

                    if config.rtsp_url != rtsp_url {
                        tracing::info!("[CAM {}] RTSP URL changed. Restarting pipeline...", camera_id);
                        break;
                    }

                    if config.fps != current_fps.load(Ordering::Relaxed) {
                        tracing::info!("[CAM {}] Updating FPS limit to {}", camera_id, config.fps);
                        rate_limiter.set_property("max-rate", config.fps.max(1) as i32);
                        current_fps.store(config.fps, Ordering::Relaxed);
                    }

                    if config.roi != roi {
                        tracing::info!("[CAM {}] ROI berubah, restart pipeline", camera_id);
                        break;
                    }
                }

                _ = shutdown_rx.recv() => {
                    tracing::info!("[CAM {}] Shutdown signal received. Stopping pipeline...", camera_id);
                    let _ = jpeg_tx.send(None);
                    stop_pipeline(&pipeline, &jpeg_tx);
                    return Ok(());
                }
            }
        }

        tracing::warn!("[CAM {}] Stream ended/failed or config changed. Cleaning up...", camera_id);
        stop_pipeline(&pipeline, &jpeg_tx);

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(1)) => continue,
            _ = shutdown_rx.recv() => return Ok(()),
        }
    }
}

fn stop_pipeline(
    pipeline: &gstreamer::Pipeline,
    jpeg_tx: &broadcast::Sender<Option<axum::body::Bytes>>,
) {
    if let Some(browser_sink) = pipeline.by_name("browser_sink") {
        if let Ok(browser_appsink) = browser_sink.downcast::<AppSink>() {
            browser_appsink.set_callbacks(gstreamer_app::AppSinkCallbacks::builder().build());
        }
    }
    if let Some(rust_sink) = pipeline.by_name("rust_sink") {
        if let Ok(rust_appsink) = rust_sink.downcast::<AppSink>() {
            rust_appsink.set_callbacks(gstreamer_app::AppSinkCallbacks::builder().build());
        }
    }

    let _ = pipeline.set_state(gstreamer::State::Null);
    let _ = jpeg_tx.send(None);
}
