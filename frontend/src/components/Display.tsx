import { useEffect, useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Activity, CheckCircle2, XCircle, CameraOff } from 'lucide-react';

import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { useCameras, type Camera } from '@/lib/cameras';
import type { PlateRead } from '@/lib/rust_api/schema';
import { useMjpegStream } from '@/src/hooks/useMjpegStream';
import { useAuthStore } from '@/src/store/useAuthStore';
import RoiOverlay from './RoiOverlay';

/**
 * Halaman kios untuk layar di lokasi: stream kamera + plat terakhir per kamera.
 * Buka dengan: /display?token=<jwt>  (token disimpan lalu parameter dibuang dari URL)
 */

type PlateReadEx = PlateRead & { camera_id?: number | null };

const WINDOW_MS = 10 * 60 * 1000; // hanya tampilkan 10 menit terakhir
const PER_CAMERA = 3;

function useNow(intervalMs = 1000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return now;
}

function DisplayTile({
  camera,
  plates,
  showRoi,
}: {
  camera: Camera;
  plates: PlateReadEx[];
  showRoi: boolean;
}) {
  const { imgRef, status } = useMjpegStream({
    queryParams: { camera_id: camera.id },
    queryKey: ['/api/stream', camera.id],
  });

  const frameAge = camera.last_frame_age_secs ?? null;
  const stale = camera.running && frameAge !== null && frameAge > 10;
  const online = status === 'connected' && !stale;

  return (
    <div className="flex min-h-0 flex-col gap-2 self-start">
      <div className="flex items-center justify-between gap-2">
        <h2 className="truncate text-lg font-semibold text-slate-100">{camera.name}</h2>
        <span
          className={`flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium ${
            online ? 'bg-emerald-500/15 text-emerald-400' : 'bg-red-500/15 text-red-400'
          }`}
        >
          <span
            className={`h-2 w-2 rounded-full ${online ? 'bg-emerald-400' : 'bg-red-400'}`}
          />
          {online ? 'LIVE' : camera.running ? `0 frame ${frameAge ?? '?'}s` : 'MATI'}
        </span>
      </div>

      <div className="relative aspect-video w-full overflow-hidden rounded-lg border-2 border-slate-800 bg-black">
        <img
          ref={imgRef}
          className={`h-full w-full object-contain ${status === 'connected' ? 'block' : 'hidden'}`}
          alt={`Stream ${camera.name}`}
        />
        {status !== 'connected' && (
          <div className="absolute inset-0 flex items-center justify-center gap-2 text-sm text-slate-500">
            <CameraOff size={18} /> tidak ada sinyal
          </div>
        )}
        {/* ROI opsional: aktifkan dengan /display?roi=1 (default disembunyikan) */}
        {showRoi && status === 'connected' && camera.roi && <RoiOverlay roi={camera.roi} />}
      </div>

      <div className="space-y-1.5">
        {plates.length === 0 ? (
          <p className="rounded-md border border-slate-800 px-3 py-2 text-sm text-slate-500">
            belum ada plat
          </p>
        ) : (
          plates.map((plate) => (
            <div
              key={plate.id ?? `${plate.plate}-${plate.timestamp}`}
              className="flex items-center justify-between gap-3 rounded-md border border-slate-800 bg-slate-900/60 px-3 py-2"
            >
              <span className="font-mono text-3xl font-bold tracking-wider text-white">
                {plate.plate}
              </span>
              <span className="flex items-center gap-3">
                <span className="text-sm text-slate-400">
                  {new Date(plate.timestamp).toLocaleTimeString([], {
                    hour: '2-digit',
                    minute: '2-digit',
                    second: '2-digit',
                  })}
                </span>
                <span
                  className={`flex items-center gap-1 text-xs font-semibold ${
                    plate.was_allowed ? 'text-emerald-400' : 'text-red-400'
                  }`}
                >
                  {plate.was_allowed ? <CheckCircle2 size={14} /> : <XCircle size={14} />}
                  {plate.was_allowed ? 'ALLOWED' : 'DENIED'}
                </span>
              </span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}

export default function Display() {
  const { token, setCredentials } = useAuthStore();
  const now = useNow();
  const [displayKey, setDisplayKey] = useState<string | null>(() =>
    localStorage.getItem('display_key'),
  );
  const showRoi = new URLSearchParams(window.location.search).get('roi') === '1';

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

  const enabled = (cameras ?? []).filter((c) => c.enabled);
  const columns = enabled.length <= 1 ? 1 : enabled.length <= 4 ? 2 : 3;

  return (
    <div className="flex h-screen flex-col gap-3 bg-slate-950 p-4">
      <header className="flex items-center justify-between border-b border-slate-800 pb-2">
        <h1 className="flex items-center gap-2 text-xl font-semibold text-slate-200">
          <Activity size={20} className="text-emerald-400" />
          ANPR — Monitor Lokasi
        </h1>
        <span className="font-mono text-xl text-slate-400">
          {new Date(now).toLocaleString([], {
            weekday: 'short',
            day: '2-digit',
            month: 'short',
            hour: '2-digit',
            minute: '2-digit',
            second: '2-digit',
          })}
        </span>
      </header>

      {enabled.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-slate-500">
          Belum ada kamera aktif.
        </div>
      ) : (
        <div
          className="grid min-h-0 flex-1 gap-4"
          style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
        >
          {enabled.slice(0, 6).map((camera) => (
            <DisplayTile
              key={camera.id}
              camera={camera}
              plates={byCamera.get(camera.id) ?? []}
              showRoi={showRoi}
            />
          ))}
        </div>
      )}
    </div>
  );
}
