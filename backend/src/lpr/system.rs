use moka::sync::Cache;
use sqlx::{Pool, Sqlite};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::JoinSet;

use crate::lpr::fastalpr::FastAlprClient;
use crate::lpr::pipeline::{LprPipeline, PlateCandidate};
use crate::lpr::services::{db, gate, snapshot};
use crate::models::{PlateEvent, PlateRead, VideoFrame};

pub fn start_lpr_system(
    mut frame_rx: mpsc::Receiver<(
        i64,
        Option<crate::models::Roi>,
        crate::models::Exclusions,
        VideoFrame,
    )>,
    plate_tx: broadcast::Sender<PlateRead>,
    db_pool: Pool<Sqlite>,
    encryption_key: Vec<u8>,
    snapshot_dir: String,
    config_rx: watch::Receiver<crate::models::PipelineConfig>,
    mut shutdown_rx: broadcast::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    let (event_tx, mut event_rx) = mpsc::channel::<PlateEvent>(100);

    // ---------------------------------------------------------
    // WORKER 1: Dedicated Inference Thread (Blocking)
    // ---------------------------------------------------------
    let mut shutdown_rx_w1 = shutdown_rx.resubscribe();
    let config_rx_w1 = config_rx.clone();
    let db_pool_corr = db_pool.clone();

    tokio::task::spawn_blocking(move || {
        // Kedua mesin disiapkan supaya bisa dipilih per kamera / dari panel Setting
        // tanpa restart: "rust" (YOLO+PaddleOCR lokal) atau "fastalpr" (sidecar Python).
        let fastalpr_url = std::env::var("FASTALPR_URL")
            .unwrap_or_else(|_| "http://alpr-ocr:8000".to_string());
        tracing::info!(
            "[LPR] mesin tersedia: rust (lokal) & fastalpr (sidecar {})",
            fastalpr_url
        );

        // Semua model bisa diganti tanpa build ulang lewat env.
        let detector_path = std::env::var("PLATE_DETECTOR_MODEL")
            .unwrap_or_else(|_| "models/number-plate-yolo26n.onnx".to_string());
        // config::get = override DB (tune.*, mis. hasil "Pasang model" di UI) -> env -> default
        let ocr_model = crate::config::get("PLATE_OCR_MODEL")
            .unwrap_or_else(|| "models/rec_plat.onnx".to_string());
        let ocr_dict = crate::config::get("PLATE_OCR_DICT")
            .unwrap_or_else(|| "models/charset_nospace.txt".to_string());
        tracing::info!(
            "[LPR] detektor: {} | OCR: {} | dict: {}",
            detector_path,
            ocr_model,
            ocr_dict
        );

        let tile_grid: u32 = crate::config::u32_var("PLATE_TILE_GRID", 1).clamp(1, 4);
        let tile_overlap: f32 =
            crate::config::f32_var("PLATE_TILE_OVERLAP", 0.15).clamp(0.0, 0.4);

        // Identitas model OCR (nama file + ukuran KB) untuk mengukur akurasi per model.
        let local_model_id = {
            let name = std::path::Path::new(&ocr_model)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| ocr_model.clone());
            let kb = std::fs::metadata(&ocr_model).map(|m| m.len() / 1024).unwrap_or(0);
            format!("rust:{name} ({kb}KB)")
        };

        let fast_client = FastAlprClient::new(fastalpr_url);
        let mut local_engine = LprPipeline::new(&detector_path, &ocr_model, &ocr_dict)
            .expect("Failed to initialize ONNX pipeline");

        // Voting multi-frame: satu plat harus terbaca identik beberapa kali sebelum
        // dianggap sah (mengurangi salah-baca yang berujung gerbang terbuka).
        // Semua jendela waktu disimpan sebagai timestamp (bukan TTL cache) supaya
        // perubahan dari panel Setting langsung berlaku tanpa restart.
        // (plat terakhir disimpan utk UNCONFIRMED per kamera, waktu simpan)
        let unconfirmed_cache: Cache<i64, (String, std::time::Instant)> = Cache::builder()
            .time_to_idle(Duration::from_secs(3600))
            .build();
        // (jumlah vote, pertama terlihat, plat terbaik, confidence terbaik)
        let votes: Cache<(i64, String), (u32, std::time::Instant, String, f32)> = Cache::builder()
            .time_to_idle(Duration::from_secs(3600))
            .build();
        let debounce_cache: Cache<(i64, String), std::time::Instant> = Cache::builder()
            .time_to_idle(Duration::from_secs(3600))
            .build();
        // Satu kendaraan lewat = satu event: plat terakhir yang dikonfirmasi per kamera.
        let pass_cache: Cache<i64, (String, std::time::Instant)> = Cache::builder()
            .time_to_idle(Duration::from_secs(3600))
            .build();

        // Kamus koreksi hasil belajar dari koreksi manusia (dimuat ulang tiap 5 dtk).
        let mut corrections: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        // Pilihan mesin LPR per kamera (None = ikut global LPR_ENGINE).
        let mut camera_engines: std::collections::HashMap<i64, Option<String>> =
            std::collections::HashMap::new();
        let mut corrections_at = std::time::Instant::now() - Duration::from_secs(60);

        let rt = tokio::runtime::Handle::current();

        loop {
            // Satu antrean untuk semua kamera: frame mana pun yang siap, diproses.
            let next = rt.block_on(async {
                tokio::select! {
                    Some(item) = frame_rx.recv() => Some(item),
                    _ = shutdown_rx_w1.recv() => None,
                }
            });

            let Some((camera_id, roi, excludes, frame)) = next else {
                break;
            };

            // Muat ulang tiap 5 dtk, atau segera bila kamera baru belum ada di cache
            // (supaya pilihan mesin LPR kamera baru langsung berlaku di frame pertama).
            if corrections_at.elapsed().as_secs() >= 5 || !camera_engines.contains_key(&camera_id) {
                corrections_at = std::time::Instant::now();
                if let Ok(rows) = rt.block_on(
                    sqlx::query_as::<_, (String, String)>(
                        "SELECT raw, corrected FROM plate_corrections",
                    )
                    .fetch_all(&db_pool_corr),
                ) {
                    corrections = rows.into_iter().collect();
                }
                if let Ok(rows) = rt.block_on(
                    sqlx::query_as::<_, (i64, Option<String>)>(
                        "SELECT id, lpr_engine FROM cameras",
                    )
                    .fetch_all(&db_pool_corr),
                ) {
                    camera_engines = rows.into_iter().collect();
                }
            }

            let queue_latency_ms = frame.enqueued_at.elapsed().as_millis() as u64;
            crate::metrics::on_submitted(camera_id);

            let Ok(map) = frame.buffer.map_readable() else {
                break;
            };

            let started = std::time::Instant::now();
            // Salin RGB lalu hitamkan area yang dikecualikan (jendela, rangka atap, dll)
            // sebelum deteksi — kedua engine melihat gambar yang sama.
            let mut rgb = map.as_slice().to_vec();
            drop(map);
            excludes.apply(&mut rgb, frame.width, frame.height);

            // Pilih mesin per frame: pilihan kamera, kalau kosong ikut setelan global.
            let global_engine =
                crate::config::get("LPR_ENGINE").unwrap_or_else(|| "rust".to_string());
            let effective_engine = camera_engines
                .get(&camera_id)
                .and_then(|v| v.clone())
                .unwrap_or(global_engine);
            let use_fast = effective_engine.trim().eq_ignore_ascii_case("fastalpr");
            let engine_name = if use_fast { "fastalpr" } else { "rust" };
            let ocr_model_id = if use_fast {
                "fastalpr:cct-xs-v2".to_string()
            } else {
                local_model_id.clone()
            };

            let results: Result<(Vec<PlateCandidate>, crate::metrics::EngineCounters), String> = if use_fast {
                    if tile_grid <= 1 {
                        let encoded = crate::lpr::fastalpr::frame_to_jpeg(
                            &rgb,
                            frame.width,
                            frame.height,
                            roi,
                            90,
                        );

                        match encoded {
                            Some((jpeg, offset)) => rt.block_on(fast_client.detect(jpeg, offset)),
                            None => Err("gagal encode frame -> JPEG".to_string()),
                        }
                    } else {
                        let tiles = crate::lpr::fastalpr::tile_jpegs(
                            &rgb,
                            frame.width,
                            frame.height,
                            roi,
                            90,
                            tile_grid,
                            tile_overlap,
                        );

                        let mut merged: std::collections::HashMap<String, PlateCandidate> =
                            std::collections::HashMap::new();
                        let mut counters = crate::metrics::EngineCounters::default();

                        for (jpeg, offset) in tiles {
                            match rt.block_on(fast_client.detect(jpeg, offset)) {
                                Ok((candidates, tile_counters)) => {
                                    counters.ocr_attempted += tile_counters.ocr_attempted;
                                    counters.ocr_ok += tile_counters.ocr_ok;
                                    counters.normalize_rejected += tile_counters.normalize_rejected;
                                    for sample in tile_counters.rejected_samples {
                                        if counters.rejected_samples.len() < 5 {
                                            counters.rejected_samples.push(sample);
                                        }
                                    }

                                    for candidate in candidates {
                                        // Gabungkan hasil antar tile: simpan skor tertinggi.
                                        merged
                                            .entry(candidate.plate.clone())
                                            .and_modify(|existing| {
                                                if candidate.confidence > existing.confidence {
                                                    *existing = candidate.clone();
                                                }
                                            })
                                            .or_insert(candidate);
                                    }
                                }
                                Err(e) => tracing::debug!("[FASTALPR] tile gagal: {}", e),
                            }
                        }

                        Ok((merged.into_values().collect(), counters))
                    }
            } else {
                local_engine
                    .recognize_plate_from_rgb(&rgb, frame.width, frame.height, roi)
                    .map_err(|e| e.to_string())
            };

            let processing_latency_ms = started.elapsed().as_millis() as u64;
            crate::metrics::on_processed(camera_id, queue_latency_ms, processing_latency_ms);

            match results {
                Ok((results, counters)) => {
                    crate::metrics::on_candidates(camera_id, results.len() as u64, &counters);
                    for (raw, conf) in &counters.rejected_samples {
                        crate::metrics::record_rejection(camera_id, raw, *conf, "format");
                    }

                    let min_width_px =
                        crate::config::f32_var("PLATE_MIN_WIDTH_PX", 0.0).max(0.0);
                    for candidate in results {
                        let bbox_w = candidate.bbox.x2 - candidate.bbox.x1;
                        if min_width_px > 0.0 && bbox_w < min_width_px {
                            crate::metrics::record_rejection(
                                camera_id,
                                &candidate.plate,
                                candidate.confidence,
                                "size",
                            );
                            tracing::debug!(
                                "[LPR] tolak plat terlalu kecil: {} (lebar {:.0}px < {:.0}px) kamera {}",
                                candidate.plate,
                                bbox_w,
                                min_width_px,
                                camera_id
                            );
                            continue;
                        }
                        let (raw_plate, confidence) = (candidate.plate, candidate.confidence);
                        // Kamus koreksi: bacaan yang pernah dikoreksi manusia langsung
                        // dibetulkan (Settings > Pembelajaran dari Koreksi).
                        let plate = match crate::lpr::plate::apply_correction(&corrections, &raw_plate) {
                            Some(fixed) => {
                                tracing::info!("[LPR] kamus koreksi: {} -> {}", raw_plate, fixed);
                                let _ = rt.block_on(
                                    sqlx::query(
                                        "UPDATE plate_corrections SET hits = hits + 1 WHERE raw = ?",
                                    )
                                    .bind(&raw_plate)
                                    .execute(&db_pool_corr),
                                );
                                fixed
                            }
                            None => raw_plate,
                        };
                        // Karakter dengan skor OCR rendah diganti '?' -> kategori ragu,
                        // panjang & posisi tetap; tidak memaksa menebak.
                        let char_uncertain = {
                            let threshold = crate::config::f32_var(
                                "PLATE_UNCERTAIN_CHAR_SCORE",
                                0.7,
                            )
                            .clamp(0.0, 0.95);
                            match crate::lpr::plate::mask_uncertain_chars(
                                &candidate.raw,
                                &candidate.raw_scores,
                                &plate,
                                threshold,
                            ) {
                                Some((masked, n)) => {
                                    tracing::debug!(
                                        "[LPR] ragu ({n} char): {plate} -> {masked} (kamera {camera_id})"
                                    );
                                    (masked, true)
                                }
                                None => (plate, false),
                            }
                        };
                        let (plate, char_uncertain) = char_uncertain;

                        if confidence < config_rx_w1.borrow().min_confidence {
                            crate::metrics::on_conf_rejected(camera_id);
                            crate::metrics::record_rejection(
                                camera_id,
                                &plate,
                                confidence,
                                "confidence",
                            );
                            tracing::debug!(
                                "⚠️ Low confidence plate read: {} ({:.2}) from camera {}",
                                plate,
                                confidence,
                                camera_id
                            );
                            continue;
                        }

                        let min_votes = crate::config::u32_var("PLATE_MIN_VOTES", 2).max(1);
                        let vote_window =
                            crate::config::u64_var("PLATE_VOTE_WINDOW_SECS", 5).max(1);
                        let debounce_secs =
                            crate::config::u64_var("PLATE_DEBOUNCE_SECS", 30).max(1);
                        let cooldown_secs =
                            crate::config::u64_var("UNCONFIRMED_COOLDOWN_SECS", 60).max(1);
                        let store_unconfirmed = crate::config::bool_var("STORE_UNCONFIRMED", false);
                        let unconfirmed_min_conf =
                            crate::config::f32_var("UNCONFIRMED_MIN_CONFIDENCE", 0.85);
                        let pass_window =
                            crate::config::u64_var("PLATE_PASS_WINDOW_SECS", 12).max(1);

                        let now_instant = std::time::Instant::now();

                        if let Some(last) = debounce_cache.get(&(camera_id, plate.clone())) {
                            if now_instant.duration_since(last).as_secs() < debounce_secs {
                                crate::metrics::on_duplicate(camera_id);
                                continue;
                            }
                        }

                        // Voting fuzzy: OCR sering berubah 1-2 huruf antar frame untuk
                        // plat yang sama (B/G, C/D, 7/4). Gabungkan kandidat mirip
                        // (jarak edit <= 2) dalam jendela vote supaya tidak tiap varian
                        // menjadi "plat baru".
                        let mut group: Option<((i64, String), u32, std::time::Instant, String, f32)> =
                            None;
                        for (k, (count, first, best_plate, best_conf)) in votes.iter() {
                            if k.0 != camera_id
                                || now_instant.duration_since(first).as_secs() >= vote_window
                            {
                                continue;
                            }
                            if plate_distance(&k.1, &plate) <= 2
                                || plate_distance(&best_plate, &plate) <= 2
                            {
                                group = Some((
                                    (*k).clone(),
                                    count,
                                    first,
                                    best_plate.clone(),
                                    best_conf,
                                ));
                                break;
                            }
                        }

                        let (key, prev_count, first_seen, prev_best_plate, prev_best_conf) =
                            match group {
                                Some((k, count, first, best_plate, best_conf)) => {
                                    (k, count, first, best_plate, best_conf)
                                }
                                None => (
                                    (camera_id, plate.clone()),
                                    0,
                                    now_instant,
                                    plate.clone(),
                                    confidence,
                                ),
                            };
                        let seen = prev_count + 1;
                        // Plat pemenang = yang confidence-nya tertinggi di kelompok ini.
                        let (best_plate, best_conf) = if confidence > prev_best_conf {
                            (plate.clone(), confidence)
                        } else {
                            (prev_best_plate, prev_best_conf)
                        };
                        votes.insert(key, (seen, first_seen, best_plate.clone(), best_conf));
                        if seen < min_votes {
                            crate::metrics::on_vote_pending(camera_id);
                            tracing::debug!(
                                "[LPR] {} vote {}/{} (kamera {})",
                                plate,
                                seen,
                                min_votes,
                                camera_id
                            );

                            // Mode monitoring: simpan kandidat single-vote sebagai
                            // UNCONFIRMED (tidak pernah dipakai untuk gate akses).
                            let cooldown_ok = match unconfirmed_cache.get(&camera_id) {
                                Some((p, at)) => {
                                    plate_distance(&p, &plate) > 2
                                        || now_instant.duration_since(at).as_secs() >= cooldown_secs
                                }
                                None => true,
                            };
                            let already_passed = pass_cache
                                .get(&camera_id)
                                .map(|(p, at)| {
                                    now_instant.duration_since(at).as_secs() < pass_window
                                        && plate_distance(&p, &plate) <= 2
                                })
                                .unwrap_or(false);

                            if store_unconfirmed
                                && seen == 1
                                && !already_passed
                                && confidence >= unconfirmed_min_conf
                                && cooldown_ok
                            {
                                unconfirmed_cache.insert(camera_id, (plate.clone(), now_instant));
                                let event = PlateEvent {
                                    camera_id,
                                    plate,
                                    raw_text: candidate.raw,
                                    raw_scores: candidate.raw_scores,
                                    confidence,
                                    bbox: (
                                        candidate.bbox.x1,
                                        candidate.bbox.y1,
                                        candidate.bbox.x2,
                                        candidate.bbox.y2,
                                    ),
                                    frame: frame.clone(),
                                    captured_at: frame.captured_at,
                                    processed_at: chrono::Utc::now(),
                                    queue_latency_ms,
                                    processing_latency_ms,
                                    engine: engine_name.to_string(),
                                    ocr_model: Some(ocr_model_id.clone()),
                                    detection_status: if char_uncertain { "UNCERTAIN" } else { "UNCONFIRMED" }.to_string(),
                                };
                                if event_tx.blocking_send(event).is_err() {
                                    break;
                                }
                            }
                            continue;
                        }

                        // Satu kendaraan lewat = satu event: varian OCR lain dari
                        // kendaraan yang sama dalam pass_window dianggap duplikat.
                        if let Some((last_plate, at)) = pass_cache.get(&camera_id) {
                            if now_instant.duration_since(at).as_secs() < pass_window
                                && plate_distance(&last_plate, &plate) <= 2
                            {
                                // Jendela geser: selama varian kendaraan yang sama masih
                                // terlihat, ulur waktunya; event baru hanya setelah
                                // kendaraan hilang dari kamera selama pass_window.
                                pass_cache.insert(camera_id, (last_plate, now_instant));
                                crate::metrics::on_duplicate(camera_id);
                                continue;
                            }
                        }
                        pass_cache.insert(camera_id, (plate.clone(), now_instant));
                        debounce_cache.insert((camera_id, plate.clone()), now_instant);
                        crate::metrics::on_vote_confirmed(camera_id);

                        let (x1, y1, x2, y2) = (
                            candidate.bbox.x1,
                            candidate.bbox.y1,
                            candidate.bbox.x2,
                            candidate.bbox.y2,
                        );

                        // plate, raw, skor, confidence, bbox & crop harus dari kandidat
                        // yang sama (frame saat ini). Sebelumnya `best_plate` dari frame
                        // lain bisa berbeda -> baris tidak sinkron (plate != raw).
                        let event = PlateEvent {
                            camera_id,
                            plate,
                            raw_text: candidate.raw,
                            raw_scores: candidate.raw_scores,
                            confidence,
                            bbox: (x1, y1, x2, y2),
                            frame: frame.clone(),
                            captured_at: frame.captured_at,
                            processed_at: chrono::Utc::now(),
                            queue_latency_ms,
                            processing_latency_ms,
                            engine: engine_name.to_string(),
                            ocr_model: Some(ocr_model_id.clone()),
                            detection_status: if char_uncertain { "UNCERTAIN" } else { "CONFIRMED" }.to_string(),
                        };

                        if event_tx.blocking_send(event).is_err() {
                            // The channel is closed, break the inner loop (outer loop will exit next iteration)
                            break;
                        }
                    }
                }
                Err(e) => {
                    crate::metrics::on_error(camera_id, &e);
                    tracing::error!("⚠️ Inference Error (camera {}): {}", camera_id, e);
                }
            }
        }
    });

    // ---------------------------------------------------------
    // WORKER 2: Business Logic Pipeline (Async)
    // ---------------------------------------------------------
    tokio::spawn(async move {
        // Track in-flight persistence and gate tasks so they aren't killed mid-flight
        let mut tasks = JoinSet::new();

        loop {
            tokio::select! {
                // Receive incoming plate events from Worker 1
                Some(event) = event_rx.recv() => {
                    let event_for_db = event.clone();
                    let db_for_db = db_pool.clone();
                    let plate_tx_clone = plate_tx.clone();
                    let snapshot_dir = snapshot_dir.clone();

                    // Branch A: Persistence Task
                    tasks.spawn(async move {
                        // UNCONFIRMED tidak menyimpan full-frame (hemat disk); crop tetap.
                        let snapshot_path = if event_for_db.detection_status == "CONFIRMED" {
                            snapshot::save(&event_for_db.frame, &event_for_db.plate, &snapshot_dir).await
                        } else {
                            None
                        };
                        let crop_path = snapshot::save_crop(
                            &event_for_db.frame,
                            event_for_db.bbox,
                            &event_for_db.plate,
                            &snapshot_dir,
                        )
                        .await;

                        let read = db::log_read(
                            &event_for_db,
                            snapshot_path,
                            crop_path,
                            &db_for_db,
                        )
                        .await;
                        crate::metrics::on_persist(event_for_db.camera_id, read.is_some());

                        if let Some(plate_read) = read {
                            let _ = plate_tx_clone.send(plate_read);
                        }

                    });

                    // Branch B: Access Control Task
                    let event_for_gate = event.clone();
                    let db_for_gate = db_pool.clone();
                    let encryption_key_clone = encryption_key.clone();
                    let gate_enabled = config_rx.borrow().gate_enabled;
                    let webhook_enabled = config_rx.borrow().webhook_enabled;

                    tasks.spawn(async move {
                        // Kandidat UNCONFIRMED tidak boleh memicu webhook maupun gate.
                        if event_for_gate.detection_status != "CONFIRMED" {
                            return;
                        }

                        // WEBHOOK: untuk SETIAP plat terkonfirmasi, tidak tergantung allow list.
                        if webhook_enabled {
                            let _ = gate::trigger_webhook(
                                &db_for_gate,
                                &encryption_key_clone,
                                &event_for_gate.plate,
                                event_for_gate.camera_id,
                                event_for_gate.confidence,
                            )
                            .await;
                        }

                        // GATE: hanya plat di allow list dan hanya jika saklar gerbang aktif.
                        if !gate_enabled {
                            crate::metrics::bump(&crate::metrics::GATE_SKIPPED);
                            tracing::info!(
                                "[GATE] dilewati untuk {} (saklar gerbang mati di Settings)",
                                event_for_gate.plate
                            );
                            return;
                        }

                        let is_allowed =
                            db::check_whitelist(&event_for_gate.plate, &db_for_gate).await;
                        if is_allowed {
                            let _ = gate::trigger_gate(
                                &db_for_gate,
                                &encryption_key_clone,
                                &event_for_gate.plate,
                                event_for_gate.camera_id,
                                event_for_gate.confidence,
                            )
                            .await;
                        }
                    });
                }

                // Stop processing new events when shutdown is initiated
                _ = shutdown_rx.recv() => {
                    break;
                }

                // Worker 1 closed event_tx channel
                else => break,
            }
        }

        // Wait for all in-flight snapshot/DB/gate tasks to finish cleanly
        if !tasks.is_empty() {
            tracing::info!("Waiting for in-flight LPR tasks to complete...");
            while let Some(res) = tasks.join_next().await {
                if let Err(e) = res {
                    tracing::error!("Error in LPR background task during shutdown: {:?}", e);
                }
            }
        }
    })
}

/// Jarak edit (Levenshtein) antar dua teks plat — dipakai untuk mengelompokkan
/// hasil OCR yang mirip (1-2 huruf berbeda) sebagai kendaraan yang sama.
fn plate_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod dedupe_tests {
    use super::plate_distance;

    #[test]
    fn distances_match_real_ocr_variants() {
        // Varian nyata dari satu truk (POS 7 MASUK, 23:33)
        assert!(plate_distance("B7673TDA", "B7673TCA") <= 2);
        assert!(plate_distance("B7673TDA", "G7673TDA") <= 2);
        assert!(plate_distance("B7673TDA", "B7473TDA") <= 2);
        assert!(plate_distance("B7673TDA", "S7673TOA") <= 2);
        // Plat berbeda tidak boleh dianggap sama
        assert!(plate_distance("B7673TDA", "L5255T") > 2);
        assert!(plate_distance("W3007CH", "B1234XYZ") > 2);
        assert_eq!(plate_distance("W3007CH", "W3007CH"), 0);
    }
}
