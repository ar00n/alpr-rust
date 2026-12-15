import pathlib

def patch(path, pairs):
    p = pathlib.Path(path); s = p.read_text(encoding="utf-8")
    for old, new in pairs:
        assert old in s, f"tidak ketemu di {path}: {old[:80]!r}"
        s = s.replace(old, new, 1)
    p.write_text(s, encoding="utf-8"); print("ok", path)

# 0. migrasi
mig = pathlib.Path("backend/migrations/20261214250000_add_exclude_zones.sql")
mig.write_text(
    "-- Area yang tidak perlu dipindai (mis. jendela, rangka atap).\n"
    "-- Format: \"x1,y1,x2,y2;x1,y1,x2,y2\" persen (0-100). NULL/kosong = tanpa pengecualian.\n"
    "ALTER TABLE cameras ADD COLUMN exclude_zones TEXT;\n",
    encoding="utf-8",
)
print("ok migrasi")

# 1. models.rs
patch("backend/src/models.rs", [
  ("""    /// Area analisis "x1,y1,x2,y2" persen (0-100). None = seluruh frame.
    pub roi: Option<String>,""",
   """    /// Area analisis "x1,y1,x2,y2" persen (0-100). None = seluruh frame.
    pub roi: Option<String>,
    /// Area yang diabaikan (dihitamkan sebelum deteksi): "x1,y1,x2,y2;..." persen.
    pub exclude_zones: Option<String>,"""),
  ("""    /// Kotak piksel (x, y, w, h) di dalam frame.""",
   """    /// Parse daftar area dipisah ';' ("x1,y1,x2,y2;x1,y1,x2,y2"). Entri tidak valid diabaikan.
    pub fn parse_list(spec: &str) -> Vec<Roi> {
        spec.split(';').filter_map(Roi::parse).collect()
    }

    /// Kotak piksel (x, y, w, h) di dalam frame."""),
  ("""#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CameraResponse {""",
   """/// Hitamkan area yang dikecualikan pada buffer RGB (3 byte/piksel) sebelum deteksi.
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

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CameraResponse {"""),
  ("""    /// "x1,y1,x2,y2" persen. Kosong/null = seluruh frame.
    #[serde(default)]
    pub roi: Option<String>,""",
   """    /// "x1,y1,x2,y2" persen. Kosong/null = seluruh frame.
    #[serde(default)]
    pub roi: Option<String>,
    /// Area yang diabaikan: "x1,y1,x2,y2;x1,y1,x2,y2" persen. Kosong/null = tidak ada.
    #[serde(default)]
    pub exclude_zones: Option<String>,"""),
  ("""pub struct CameraConfig {
    pub rtsp_url: String,
    pub fps: u32,
    pub roi: Option<Roi>,
}""",
   """pub struct CameraConfig {
    pub rtsp_url: String,
    pub fps: u32,
    pub roi: Option<Roi>,
    pub excludes: Vec<Roi>,
}"""),
])

# 2. handlers/cameras.rs
patch("backend/src/handlers/cameras.rs", [
  ("""    if let Some(roi) = payload.roi.as_deref().filter(|r| !r.trim().is_empty()) {
        if crate::models::Roi::parse(roi).is_none() {
            return Err(AppError::bad_request(
                "ROI harus 'x1,y1,x2,y2' persen (0-100), mis. 20,40,80,95",
            ));
        }
    }
    Ok(())""",
   """    if let Some(roi) = payload.roi.as_deref().filter(|r| !r.trim().is_empty()) {
        if crate::models::Roi::parse(roi).is_none() {
            return Err(AppError::bad_request(
                "ROI harus 'x1,y1,x2,y2' persen (0-100), mis. 20,40,80,95",
            ));
        }
    }
    if let Some(zones) = payload.exclude_zones.as_deref().filter(|z| !z.trim().is_empty()) {
        if crate::models::Roi::parse_list(zones).is_empty() {
            return Err(AppError::bad_request(
                "Area dikecualikan harus 'x1,y1,x2,y2' persen, dipisah ';'",
            ));
        }
    }
    Ok(())"""),
  ("""        "SELECT id, name, rtsp_url, fps, enabled, roi, rtsp_auth_enc, display_zoom FROM cameras ORDER BY id",""",
   """        "SELECT id, name, rtsp_url, fps, enabled, roi, exclude_zones, rtsp_auth_enc, display_zoom FROM cameras ORDER BY id","""),
  ("""        INSERT INTO cameras (name, rtsp_url, fps, enabled, roi, rtsp_auth_enc, display_zoom)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        RETURNING id, name, rtsp_url, fps, enabled, roi, rtsp_auth_enc, display_zoom
        "#,
    )
    .bind(payload.name.trim())
    .bind(&clean_url)
    .bind(payload.fps as i64)
    .bind(payload.enabled)
    .bind(&payload.roi)
    .bind(&auth_enc)""",
   """        INSERT INTO cameras (name, rtsp_url, fps, enabled, roi, exclude_zones, rtsp_auth_enc, display_zoom)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        RETURNING id, name, rtsp_url, fps, enabled, roi, exclude_zones, rtsp_auth_enc, display_zoom
        "#,
    )
    .bind(payload.name.trim())
    .bind(&clean_url)
    .bind(payload.fps as i64)
    .bind(payload.enabled)
    .bind(&payload.roi)
    .bind(&payload.exclude_zones)
    .bind(&auth_enc)"""),
  ("""        "SELECT id, name, rtsp_url, fps, enabled, roi, rtsp_auth_enc, display_zoom FROM cameras WHERE id = ?",""",
   """        "SELECT id, name, rtsp_url, fps, enabled, roi, exclude_zones, rtsp_auth_enc, display_zoom FROM cameras WHERE id = ?","""),
  ("""        SET name = ?, rtsp_url = ?, fps = ?, enabled = ?, roi = ?, rtsp_auth_enc = ?, display_zoom = ?
        WHERE id = ?
        RETURNING id, name, rtsp_url, fps, enabled, roi, rtsp_auth_enc, display_zoom
        "#,
    )
    .bind(payload.name.trim())
    .bind(&clean_url)
    .bind(payload.fps as i64)
    .bind(payload.enabled)
    .bind(&payload.roi)
    .bind(&auth_enc)""",
   """        SET name = ?, rtsp_url = ?, fps = ?, enabled = ?, roi = ?, exclude_zones = ?, rtsp_auth_enc = ?, display_zoom = ?
        WHERE id = ?
        RETURNING id, name, rtsp_url, fps, enabled, roi, exclude_zones, rtsp_auth_enc, display_zoom
        "#,
    )
    .bind(payload.name.trim())
    .bind(&clean_url)
    .bind(payload.fps as i64)
    .bind(payload.enabled)
    .bind(&payload.roi)
    .bind(&payload.exclude_zones)
    .bind(&auth_enc)"""),
])

# 3. cameras.rs
patch("backend/src/cameras.rs", [
  ("""fn roi_of(camera: &Camera) -> Option<Roi> {
    camera.roi.as_deref().and_then(Roi::parse)
}""",
   """fn roi_of(camera: &Camera) -> Option<Roi> {
    camera.roi.as_deref().and_then(Roi::parse)
}

fn excludes_of(camera: &Camera) -> Vec<Roi> {
    camera
        .exclude_zones
        .as_deref()
        .map(Roi::parse_list)
        .unwrap_or_default()
}"""),
  ("""    frame_tx: mpsc::Sender<(i64, Option<Roi>, VideoFrame)>,""",
   """    frame_tx: mpsc::Sender<(i64, Option<Roi>, Vec<Roi>, VideoFrame)>,"""),
  ("""        frame_tx: mpsc::Sender<(i64, Option<Roi>, VideoFrame)>,""",
   """        frame_tx: mpsc::Sender<(i64, Option<Roi>, Vec<Roi>, VideoFrame)>,"""),
  ("""            fps: camera.fps.max(1) as u32,
            roi: roi_of(camera),
        });""",
   """            fps: camera.fps.max(1) as u32,
            roi: roi_of(camera),
            excludes: excludes_of(camera),
        });"""),
  ("""                    fps: camera.fps.max(1) as u32,
                    roi: roi_of(camera),
                })""",
   """                    fps: camera.fps.max(1) as u32,
                    roi: roi_of(camera),
                    excludes: excludes_of(camera),
                })"""),
])

# 4. rtsp.rs
patch("backend/src/rtsp.rs", [
  ("""    frame_tx: mpsc::Sender<(i64, Option<Roi>, VideoFrame)>,""",
   """    frame_tx: mpsc::Sender<(i64, Option<Roi>, Vec<Roi>, VideoFrame)>,"""),
  ("""        let roi = config_rx.borrow().roi;
        let last_frame_cb = last_frame.clone();""",
   """        let roi = config_rx.borrow().roi;
        let excludes = config_rx.borrow().excludes.clone();
        let excludes_cb = excludes.clone();
        let last_frame_cb = last_frame.clone();"""),
  ("""                    if frame_tx_clone.try_send((camera_id, roi, frame)).is_err() {""",
   """                    if frame_tx_clone
                        .try_send((camera_id, roi, excludes_cb.clone(), frame))
                        .is_err()
                    {"""),
  ("""                    if config.roi != roi {
                        tracing::info!("[CAM {}] ROI berubah, restart pipeline", camera_id);
                        break;
                    }""",
   """                    if config.roi != roi || config.excludes != excludes {
                        tracing::info!(
                            "[CAM {}] ROI / area dikecualikan berubah, restart pipeline",
                            camera_id
                        );
                        break;
                    }"""),
])

# 5. main.rs channel type
patch("backend/src/main.rs", [
  ("""    let (frame_tx, frame_rx) = mpsc::channel::<(i64, Option<crate::models::Roi>, VideoFrame)>(8);""",
   """    let (frame_tx, frame_rx) =
        mpsc::channel::<(i64, Option<crate::models::Roi>, Vec<crate::models::Roi>, VideoFrame)>(8);"""),
])

# 6. system.rs
patch("backend/src/lpr/system.rs", [
  ("""    mut frame_rx: mpsc::Receiver<(i64, Option<crate::models::Roi>, VideoFrame)>,""",
   """    mut frame_rx: mpsc::Receiver<(
        i64,
        Option<crate::models::Roi>,
        Vec<crate::models::Roi>,
        VideoFrame,
    )>,"""),
  ("""            let Some((camera_id, roi, frame)) = next else {
                break;
            };""",
   """            let Some((camera_id, roi, excludes, frame)) = next else {
                break;
            };"""),
  ("""            let started = std::time::Instant::now();
            let results: Result<(Vec<PlateCandidate>, crate::metrics::EngineCounters), String> =
                match &mut engine {
                Engine::Local(pipeline) => {
                    let out = pipeline
                        .recognize_plate_from_rgb(
                            map.as_slice(),
                            frame.width,
                            frame.height,
                            roi,
                        )
                        .map_err(|e| e.to_string());
                    // Lepas buffer sebelum frame dikirim lewat channel
                    drop(map);
                    out
                }
                Engine::Fast(client) => {
                    if tile_grid <= 1 {
                        let encoded = crate::lpr::fastalpr::frame_to_jpeg(
                            map.as_slice(),
                            frame.width,
                            frame.height,
                            roi,
                            90,
                        );
                        drop(map); // lepas buffer sebelum menunggu HTTP

                        match encoded {""",
   """            let started = std::time::Instant::now();
            // Salin RGB lalu hitamkan area yang dikecualikan (jendela, rangka atap, dll)
            // sebelum deteksi — kedua engine melihat gambar yang sama.
            let mut rgb = map.as_slice().to_vec();
            drop(map);
            crate::models::mask_excludes(&mut rgb, frame.width, frame.height, &excludes);

            let results: Result<(Vec<PlateCandidate>, crate::metrics::EngineCounters), String> =
                match &mut engine {
                Engine::Local(pipeline) => {
                    let out = pipeline
                        .recognize_plate_from_rgb(&rgb, frame.width, frame.height, roi)
                        .map_err(|e| e.to_string());
                    out
                }
                Engine::Fast(client) => {
                    if tile_grid <= 1 {
                        let encoded = crate::lpr::fastalpr::frame_to_jpeg(
                            &rgb,
                            frame.width,
                            frame.height,
                            roi,
                            90,
                        );

                        match encoded {"""),
  ("""                        let tiles = crate::lpr::fastalpr::tile_jpegs(
                            map.as_slice(),
                            frame.width,
                            frame.height,
                            roi,
                            90,
                            tile_grid,
                            tile_overlap,
                        );
                        drop(map);""",
   """                        let tiles = crate::lpr::fastalpr::tile_jpegs(
                            &rgb,
                            frame.width,
                            frame.height,
                            roi,
                            90,
                            tile_grid,
                            tile_overlap,
                        );"""),
])

# 7. tests
patch("backend/src/models.rs", [
  ("""    #[test]
    fn roi_pixels() {""",
   """    #[test]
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
        // piksel (0,0) tidak kena
        assert_eq!(&rgb[0..3], &[200, 200, 200]);
        // piksel (2,0) kena (x=2, baris 0)
        let idx = 2 * 3;
        assert_eq!(&rgb[idx..idx + 3], &[0, 0, 0]);
        // piksel (2,1) baris bawah tidak kena
        let idx_row1 = (4 * 3) + 2 * 3;
        assert_eq!(&rgb[idx_row1..idx_row1 + 3], &[200, 200, 200]);
    }

    #[test]
    fn roi_pixels() {"""),
])
print("semua patch backend ok")
