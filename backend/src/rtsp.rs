use futures::stream::StreamExt;
use gstreamer::prelude::*;
use gstreamer_app::AppSink;
use std::sync::{
    atomic::{AtomicU32, AtomicU64, Ordering},
    Arc,
};
use std::time::{SystemTime, UNIX_EPOCH};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};

use crate::models::{CameraConfig, Exclusions, Roi, VideoFrame};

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
        use gstreamer as gst;

        gst::init().map_err(|e| e.to_string())?;

        // Paksa TCP: default rtspsrc mencoba UDP dulu dan menunggu 5 detik sebelum
        // pindah ke TCP. Dulu timeout validasi juga 5 detik -> balapan dan sesekali
        // gagal palsu ("Could not write to resource") walau kamera sehat.
        let safe_url = url.replace('\\', "\\\\").replace('"', "\\\"");
        let pipeline = gst::parse::launch(&format!(
            "rtspsrc location=\"{}\" protocols=tcp ! fakesink sync=false",
            safe_url
        ))
        .map_err(|e| e.to_string())?
        .downcast::<gst::Pipeline>()
        .map_err(|_| "Pipeline GStreamer tidak valid".to_string())?;

        if let Err(e) = pipeline.set_state(gst::State::Playing) {
            let _ = pipeline.set_state(gst::State::Null);
            return Err(format!("Failed to connect to RTSP stream: {}", e));
        }

        let bus = pipeline
            .bus()
            .ok_or_else(|| "Bus GStreamer tidak tersedia".to_string())?;
        let deadline =
            std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs.max(1));
        let mut outcome: Result<(), String> = Err(format!(
            "Failed to connect to RTSP stream: timeout {} detik",
            timeout_secs
        ));

        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            let Some(msg) = bus.timed_pop_filtered(
                gst::ClockTime::from_nseconds(left.as_nanos() as u64),
                &[gst::MessageType::Error, gst::MessageType::StateChanged],
            ) else {
                break;
            };
            match msg.view() {
                gst::MessageView::Error(err) => {
                    outcome = Err(format!(
                        "Failed to connect to RTSP stream: {}",
                        err.error()
                    ));
                    break;
                }
                gst::MessageView::StateChanged(sc) => {
                    if sc.current() == gst::State::Playing {
                        outcome = Ok(());
                        break;
                    }
                }
                _ => {}
            }
        }

        let _ = pipeline.set_state(gst::State::Null);
        outcome
    })
    .await
    .map_err(|e| format!("Task joined failed: {}", e))?
}

/// Satu task per kamera: RTSP -> decode -> videorate -> 2 appsink.
/// Frame JPEG dikirim ke `jpeg_tx` (live view), frame RGB ke `frame_tx` (antrean
/// inferensi bersama semua kamera).
fn reconnect_delay(attempt: u32) -> Duration {
    let initial = std::env::var("RTSP_RECONNECT_INITIAL_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(1)
        .max(1);
    let max = std::env::var("RTSP_RECONNECT_MAX_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30)
        .max(initial);

    let factor = 1u64 << attempt.min(6);
    Duration::from_secs((initial.saturating_mul(factor)).min(max))
}

pub async fn start_rtsp_ingest(
    camera_id: i64,
    jpeg_tx: broadcast::Sender<Option<axum::body::Bytes>>,
    frame_tx: mpsc::Sender<(i64, Option<Roi>, Exclusions, VideoFrame)>,
    mut config_rx: watch::Receiver<CameraConfig>,
    mut shutdown_rx: broadcast::Receiver<()>,
    last_frame: Arc<AtomicU64>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    gstreamer::init()?;

    let mut attempt: u32 = 0;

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

        let safe_url = rtsp_url.replace('\\', "\\\\").replace('"', "\\\"");
        let pipeline_str = format!(
            "rtspsrc location=\"{}\" latency=100 protocols=tcp ! decodebin ! videorate name=rate_limiter drop-only=true ! tee name=t \
             t. ! queue ! videoconvert ! video/x-raw,format=RGB ! appsink name=rust_sink drop=true max-buffers=1 \
             t. ! queue ! videoconvert ! jpegenc quality=20 ! appsink name=browser_sink drop=true max-buffers=1",
            safe_url
        );

        let pipeline = match gstreamer::parse::launch(&pipeline_str) {
            Ok(p) => p.downcast::<gstreamer::Pipeline>().unwrap(),
            Err(e) => {
                let detail = e.to_string().replace(&rtsp_url, &redact_url(&rtsp_url));
                tracing::error!("[CAM {}] Failed to launch pipeline: {}. Retrying in 1s...", camera_id, detail);
                let _ = jpeg_tx.send(None);
                crate::metrics::on_error(camera_id, "gagal membuat pipeline");
                let delay = reconnect_delay(attempt);
                attempt = attempt.saturating_add(1);
                crate::metrics::on_reconnect(camera_id);
                tokio::select! {
                    _ = tokio::time::sleep(delay) => continue,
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
        let excludes = config_rx.borrow().excludes.clone();
        let excludes_cb = excludes.clone();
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
                        enqueued_at: std::time::Instant::now(),
                        captured_at: chrono::Utc::now(),
                    };

                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    last_frame_cb.store(now, Ordering::Relaxed);
                    crate::metrics::set_frame_size(camera_id, width, height);
                    crate::metrics::on_frame(camera_id);

                    // Antrean penuh = detektor masih sibuk. Frame dibuang, bukan menumpuk:
                    // frame terbaru selalu lebih berguna untuk plat yang bergerak.
                    if frame_tx_clone
                        .try_send((camera_id, roi, excludes_cb.clone(), frame))
                        .is_err()
                    {
                        crate::metrics::on_drop(camera_id);
                    }

                    Ok(gstreamer::FlowSuccess::Ok)
                })
                .build(),
        );

        if let Err(err) = pipeline.set_state(gstreamer::State::Playing) {
            tracing::error!("[CAM {}] Failed to set pipeline to Playing: {}", camera_id, err);
            crate::metrics::on_error(camera_id, &format!("set_state: {err}"));
            stop_pipeline(&pipeline, &jpeg_tx);
            let delay = reconnect_delay(attempt);
            attempt = attempt.saturating_add(1);
            crate::metrics::on_reconnect(camera_id);
            tokio::select! {
                _ = tokio::time::sleep(delay) => continue,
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
                            let message = format!("{} ({:?})", err.error(), err.debug());
                            tracing::error!("[CAM {}] GStreamer error: {}", camera_id, crate::metrics::sanitize_error(&message));
                            crate::metrics::on_error(camera_id, &message);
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

                    if config.roi != roi || config.excludes != excludes {
                        tracing::info!(
                            "[CAM {}] ROI / area dikecualikan berubah, restart pipeline",
                            camera_id
                        );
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

        // Kalau frame sempat mengalir, mulai lagi dengan backoff awal.
        let frames_fresh = crate::metrics::frame_age_secs(camera_id)
            .map(|age| age <= 5)
            .unwrap_or(false);
        if frames_fresh {
            attempt = 0;
        }
        let delay = reconnect_delay(attempt);
        attempt = attempt.saturating_add(1);
        crate::metrics::on_reconnect(camera_id);

        tokio::select! {
            _ = tokio::time::sleep(delay) => continue,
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
