import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Activity, CheckCircle2, XCircle, CameraOff } from 'lucide-react';

import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { useCameras, type Camera } from '@/lib/cameras';
import type { PlateRead } from '@/lib/rust_api/schema';
import { useMjpegStream } from '@/src/hooks/useMjpegStream';
import { useAuthStore } from '@/src/store/useAuthStore';
import { useBranding } from '@/lib/branding';
import RoiOverlay from './RoiOverlay';
import ScanOverlay from './scan-overlay';
import { useDetectionOverlay, type DetectionUpdate } from '@/src/hooks/useDetectionOverlay';

/**
 * Halaman kios untuk layar di lokasi: stream kamera + plat terakhir per kamera.
 * Buka dengan: /display?token=<jwt>  (token disimpan lalu parameter dibuang dari URL)
 */

type PlateReadEx = PlateRead & { camera_id?: number | null };

const WINDOW_MS = 10 * 60 * 1000; // hanya tampilkan 10 menit terakhir
const PER_CAMERA = 3;
const VIDEO_AR = 16 / 9;

function useNow(intervalMs = 1000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return now;
}

/**
 * Style untuk "zoom digital" ke area ROI.
 *
 * Gambar diperbesar seragam (lebar = k x kontainer, tinggi auto mengikuti rasio
 * 16:9 sehingga skalanya seragam), lalu digeser dengan `transform` yang persennya
 * relatif terhadap ukuran elemen itu sendiri — bukan kontainer — supaya offset
 * horizontal & vertikal punya basis yang sama.
 *
 * Ini hanya pembesaran visual: detail piksel tidak bertambah.
 */
function zoomStyle(roi: string): React.CSSProperties | null {
  const parts = roi.split(',').map((v) => Number(v.trim()));
  if (parts.length !== 4 || parts.some((v) => Number.isNaN(v))) return null;

  const [x1, y1, x2, y2] = parts;
  const w = Math.max(1, x2 - x1);
  const h = Math.max(1, y2 - y1);
  const k = 100 / Math.max(w, h); // faktor skala (1 = tanpa zoom)
  const cx = (x1 + w / 2) / 100; // pusat ROI (fraksi 0-1)
  const cy = (y1 + h / 2) / 100;

  return {
    position: 'absolute',
    top: 0,
    left: 0,
    width: `${k * 100}%`,
    height: 'auto',
    // Tailwind preflight memberi `img { max-width: 100% }` -> harus dilepas saat zoom
    maxWidth: 'none',
    maxHeight: 'none',
    transform: `translate(${100 * (0.5 / k - cx)}%, ${100 * (0.5 / k - cy)}%)`,
  };
}

/** "3.1" — faktor pembesaran untuk label. */
function zoomFactor(roi: string): string {
  const parts = roi.split(',').map((v) => Number(v.trim()));
  if (parts.length !== 4 || parts.some((v) => Number.isNaN(v))) return '1';
  const w = Math.max(1, parts[2] - parts[0]);
  const h = Math.max(1, parts[3] - parts[1]);
  return (100 / Math.max(w, h)).toFixed(1);
}

/**
 * Pilih jumlah kolom x baris yang membuat video 16:9 paling besar untuk N kamera
 * pada area dengan rasio lebar/tinggi `areaAr` (kios 16:9, 4:3, dsb).
 */
function bestGrid(n: number, areaAr: number): { cols: number; rows: number } {
  let cols = 1;
  let rows = Math.max(1, n);
  let bestScore = -1;
  for (let c = 1; c <= Math.max(1, n); c++) {
    const r = Math.ceil(n / c);
    const cw = areaAr / c;
    const ch = 1 / r;
    const vw = Math.min(cw, ch * VIDEO_AR);
    const score = vw * (vw / VIDEO_AR);
    if (score > bestScore + 1e-9) {
      bestScore = score;
      cols = c;
      rows = r;
    }
  }
  return { cols, rows };
}

/** Tinggi pita plat di bawah video (px) — dipakai di hitungan lebar video (cqh). */
const PLATES_STRIP_PX = 44;
const VIDEO_WIDTH_CSS = `min(100cqw, calc((100cqh - ${PLATES_STRIP_PX}px) * 16 / 9))`;

function DisplayTile({
  camera,
  plates,
  showRoi,
  zoom,
  liveDetection,
}: {
  camera: Camera;
  plates: PlateReadEx[];
  showRoi: boolean;
  zoom: boolean;
  liveDetection?: DetectionUpdate;
}) {
  const { imgRef, status } = useMjpegStream({
    queryParams: { camera_id: camera.id },
    queryKey: ['/api/stream', camera.id],
  });

  const frameAge = camera.last_frame_age_secs ?? null;
  const stale = camera.running && frameAge !== null && frameAge > 10;
  const online = status === 'connected' && !stale;

  return (
    <div
      className="flex h-full min-h-0 flex-col items-center justify-center gap-1.5"
      style={{ containerType: 'size' } as React.CSSProperties}
    >
      {/* Wadah video selalu 16:9 supaya overlay ROI/area tepat; ukurannya
          mengikuti sel grid lewat container query (cqw/cqh). */}
      <div
        className={`relative aspect-video overflow-hidden rounded-xl border bg-black shadow-lg ${
          zoom && camera.roi ? 'border-emerald-500/40 p-1.5' : 'border-slate-800'
        }`}
        style={{ width: VIDEO_WIDTH_CSS }}
      >
        <div
          className={
            zoom && camera.roi
              ? 'relative h-full w-full overflow-hidden rounded-lg bg-slate-950'
              : 'relative h-full w-full overflow-hidden'
          }
        >
          <img
            ref={imgRef}
            className={`object-contain ${zoom && camera.roi ? '' : 'h-full w-full'} ${
              status === 'connected' ? 'block' : 'hidden'
            }`}
            style={(zoom && camera.roi ? zoomStyle(camera.roi) : null) ?? undefined}
            alt={`Stream ${camera.name}`}
          />
        </div>

        {/* Status di kanan-atas, nama kamera di kiri-bawah (menghindari OSD jam kamera) */}
        <span
          className={`pointer-events-none absolute right-2 top-2 flex shrink-0 items-center gap-1.5 rounded-full px-2 py-0.5 text-[10px] font-semibold backdrop-blur-sm sm:text-[11px] ${
            online ? 'bg-emerald-500/20 text-emerald-300' : 'bg-red-500/20 text-red-300'
          }`}
        >
          <span
            className={`h-1.5 w-1.5 rounded-full ${online ? 'bg-emerald-400' : 'bg-red-400'}`}
          />
          {online ? 'LIVE' : camera.running ? `0 frame ${frameAge ?? '?'}s` : 'MATI'}
        </span>
        <div className="pointer-events-none absolute inset-x-0 bottom-0 flex items-end bg-gradient-to-t from-black/75 via-black/25 to-transparent p-2">
          <span className="truncate rounded-md bg-black/50 px-2 py-0.5 text-xs font-semibold tracking-wide text-white backdrop-blur-sm sm:text-sm">
            {camera.name}
          </span>
        </div>

        {status !== 'connected' && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-slate-950/80 text-sm text-slate-400">
            <CameraOff size={20} />
            tidak ada sinyal
          </div>
        )}

        {/* ROI opsional: aktifkan dengan /display?roi=1 (default disembunyikan) */}
        {showRoi &&
          !zoom &&
          status === 'connected' &&
          (camera.roi || camera.exclude_zones || camera.exclude_polygons) && (
            <RoiOverlay
              roi={camera.roi}
              excludeZones={camera.exclude_zones}
              excludePolygons={camera.exclude_polygons}
            />
          )}

        {status === 'connected' && (
          <ScanOverlay
            roi={camera.roi}
            detectionKey={
              plates[0]
                ? `${plates[0].timestamp}|${plates[0].id ?? plates[0].plate}`
                : null
            }
            plate={liveDetection?.plate ?? plates[0]?.plate}
            bbox={liveDetection?.bbox}
            trackId={liveDetection?.track_id}
          />
        )}

        {zoom && camera.roi && status === 'connected' && (
          <span className="pointer-events-none absolute bottom-2 right-2 rounded bg-black/70 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
            zoom ×{zoomFactor(camera.roi)} · ROI {camera.roi}
          </span>
        )}
      </div>

      {/* Pita plat terakhir: tinggi tetap supaya semua ubin sejajar */}
      <div
        className="flex items-stretch gap-1.5 overflow-hidden"
        style={{ width: VIDEO_WIDTH_CSS, height: PLATES_STRIP_PX }}
      >
        {plates.length === 0 ? (
          <div className="flex flex-1 items-center justify-center rounded-lg border border-slate-800/60 text-[11px] text-slate-600">
            belum ada plat
          </div>
        ) : (
          plates.map((plate) => (
            <div
              key={plate.id ?? `${plate.plate}-${plate.timestamp}`}
              className={`flex min-w-0 flex-1 flex-col justify-center rounded-lg border bg-slate-900/70 px-2 py-0.5 ${
                plate.was_allowed ? 'border-emerald-500/40' : 'border-slate-800'
              }`}
              title={plate.was_allowed ? 'Ada di daftar izin' : 'Tidak ada di daftar izin'}
            >
              <div className="flex items-center justify-between gap-1">
                <span className="truncate font-mono text-sm font-bold leading-tight tracking-wider text-white sm:text-base">
                  {plate.plate}
                </span>
                {plate.was_allowed ? (
                  <CheckCircle2 size={12} className="shrink-0 text-emerald-400" />
                ) : (
                  <XCircle size={12} className="shrink-0 text-slate-500" />
                )}
              </div>
              <div className="flex items-center justify-between gap-1 text-[10px] leading-tight">
                <span className="text-slate-500">
                  {new Date(plate.timestamp).toLocaleTimeString([], {
                    hour: '2-digit',
                    minute: '2-digit',
                    second: '2-digit',
                  })}
                </span>
                <span
                  className={`truncate font-semibold ${
                    plate.was_allowed ? 'text-emerald-400' : 'text-slate-500'
                  }`}
                >
                  {plate.was_allowed ? 'TERDAFTAR' : 'BELUM TERDAFTAR'}
                </span>
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}

export default function Display() {
  const { token, setCredentials } = useAuthStore();
  const { branding: displayBranding } = useBranding();
  const now = useNow();
  const [displayKey, setDisplayKey] = useState<string | null>(() =>
    localStorage.getItem('display_key'),
  );
  // Mode tampilan: dari URL (?roi=1/?zoom=1) menimpa setting server.
  const params = new URLSearchParams(window.location.search);
  const roiParam = params.get('roi');
  const zoomParam = params.get('zoom');

  const { data: displayConfig } = useQuery({
    queryKey: ['display-config'],
    enabled: Boolean(token) || Boolean(displayKey),
    staleTime: 30_000,
    queryFn: () =>
      AXIOS_INSTANCE.get<{ show_roi: boolean }>('/api/display-config').then(
        (r) => r.data,
      ),
  });

  const showRoi = roiParam === '1' || (roiParam === null && Boolean(displayConfig?.show_roi));
  // Zoom diatur per kamera; ?zoom=1 memaksa zoom untuk semua (debug).
  const forceZoom = zoomParam === '1';

  // Kios bisa dibuka dengan display key (read-only, tanpa akun):
  //   /display?key=xxxx   atau   /display?token=<JWT>
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const fromUrl = params.get('token');
    const keyFromUrl = params.get('key');

    if (fromUrl) {
      setCredentials(fromUrl);
      params.delete('token');
    }
    if (keyFromUrl) {
      localStorage.setItem('display_key', keyFromUrl);
      setDisplayKey(keyFromUrl);
      params.delete('key');
    }
    if (fromUrl || keyFromUrl) {
      const qs = params.toString();
      window.history.replaceState({}, '', window.location.pathname + (qs ? `?${qs}` : ''));
    }
  }, [setCredentials]);

  const hasAccess = Boolean(token) || Boolean(displayKey);

  const { data: cameras } = useCameras(hasAccess);

  const { data: history } = useQuery({
    queryKey: ['display-detections'],
    enabled: hasAccess,
    refetchInterval: 3000,
    queryFn: () =>
      AXIOS_INSTANCE.get<{ items: PlateReadEx[] }>('/api/history', {
        params: { page: 1, per_page: 100 },
      }).then((r) => r.data.items),
  });

  const liveDetections = useDetectionOverlay();
  const byCamera = useMemo(() => {
    const map = new Map<number, PlateReadEx[]>();
    for (const plate of history ?? []) {
      if (!plate.camera_id) continue;
      if (now - new Date(plate.timestamp).getTime() > WINDOW_MS) continue;
      const list = map.get(plate.camera_id) ?? [];
      if (list.length < PER_CAMERA) list.push(plate);
      map.set(plate.camera_id, list);
    }
    return map;
  }, [history, now]);

  if (!hasAccess) {
    return (
      <div className="flex h-screen flex-col items-center justify-center gap-3 bg-slate-950 text-slate-300">
        <Activity size={28} />
        <p className="text-lg font-medium">Display butuh akses</p>
        <p className="text-sm text-slate-500">
          Buka: <code className="text-slate-300">/display?key=&lt;display-key&gt;</code> — buat key-nya
          di Settings → Display (Kios).
        </p>
      </div>
    );
  }

  const enabled = (cameras ?? []).filter((c) => c.enabled).slice(0, 6);
  const gridRef = useRef<HTMLDivElement>(null);
  const [areaAr, setAreaAr] = useState(() => window.innerWidth / Math.max(1, window.innerHeight));

  // Ukuran area grid (bukan window) -> pilih susunan kolom x baris terbaik.
  useLayoutEffect(() => {
    const el = gridRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) setAreaAr(r.width / r.height);
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [enabled.length]);

  const { cols, rows } = bestGrid(Math.max(1, enabled.length), areaAr);

  const onlineCount = enabled.filter((c) => {
    const age = c.last_frame_age_secs;
    return c.running && (age == null || age <= 10);
  }).length;

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-slate-950 text-slate-200">
      <header className="flex shrink-0 items-center justify-between gap-4 border-b border-slate-800/80 bg-slate-950/90 px-4 py-2">
        <h1 className="flex min-w-0 items-center gap-2.5 text-lg font-semibold tracking-tight text-slate-100">
          {displayBranding.logo_url ? (
            <img src={displayBranding.logo_url} alt="Logo" className="h-6 w-6 shrink-0 object-contain" />
          ) : (
            <Activity size={20} className="shrink-0 text-emerald-400" />
          )}
          <span className="truncate">{displayBranding.title} — Monitor Lokasi</span>
          {enabled.length > 0 && (
            <span
              className={`ml-2 shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                onlineCount === enabled.length
                  ? 'bg-emerald-500/15 text-emerald-400'
                  : 'bg-amber-500/15 text-amber-400'
              }`}
            >
              {onlineCount}/{enabled.length} kamera
            </span>
          )}
        </h1>
        <div className="flex shrink-0 items-baseline gap-3">
          <span className="hidden text-xs text-slate-500 sm:inline">
            {new Date(now).toLocaleDateString('id-ID', {
              weekday: 'short',
              day: '2-digit',
              month: 'short',
              year: 'numeric',
            })}
          </span>
          <span className="font-mono text-xl font-medium tabular-nums tracking-wide text-slate-200">
            {new Date(now).toLocaleTimeString('id-ID', {
              hour: '2-digit',
              minute: '2-digit',
              second: '2-digit',
            })}
          </span>
        </div>
      </header>

      {enabled.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-slate-500">
          Belum ada kamera aktif.
        </div>
      ) : (
        <div
          ref={gridRef}
          className="flex min-h-0 flex-1 flex-wrap content-center justify-center gap-3 overflow-hidden p-3"
        >
          {enabled.map((camera) => (
            <div
              key={camera.id}
              className="min-h-0 min-w-0"
              style={{
                width: `calc((100% - ${(cols - 1) * 12}px) / ${cols})`,
                height: `calc((100% - ${(rows - 1) * 12}px) / ${rows})`,
              }}
            >
              <DisplayTile
                camera={camera}
                plates={byCamera.get(camera.id) ?? []}
                showRoi={showRoi}
                zoom={forceZoom || Boolean(camera.display_zoom)}
                liveDetection={liveDetections[camera.id]}
              />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
