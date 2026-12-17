import { useEffect, useMemo, useState } from 'react';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Camera, AlertCircle, Loader2, RefreshCw, CheckCircle2, Maximize2, Minimize2, Eye, EyeOff } from 'lucide-react';
import type { PlateRead } from '@/lib/rust_api/schema';
import { useMjpegStream } from '@/src/hooks/useMjpegStream';
import { useCameras, type Camera as CameraModel } from '@/lib/cameras';
import RoiOverlay from './RoiOverlay';
import ScanOverlay from './scan-overlay';
import { useDetectionOverlay, type DetectionUpdate } from '@/src/hooks/useDetectionOverlay';

type PlateReadEx = PlateRead & { camera_id?: number | null };

interface LiveViewProps {
  recentPlates: PlateRead[];
  isLoading?: boolean;
  isError?: boolean;
  onReload?: () => void;
}

function CameraTile({
  camera,
  maximized = false,
  showOverlay = true,
  onToggleMaximize,
  latestDetection,
  liveDetection,
}: {
  camera: CameraModel;
  maximized?: boolean;
  showOverlay?: boolean;
  onToggleMaximize?: () => void;
  latestDetection?: PlateReadEx;
  liveDetection?: DetectionUpdate;
}) {
  const frameAge = camera.last_frame_age_secs ?? null;
  const staleFrames = camera.running && frameAge !== null && frameAge > 10;

  const { imgRef, status, reconnect } = useMjpegStream({
    queryParams: { camera_id: camera.id },
    queryKey: ['/api/stream', camera.id],
  });

  return (
    <Card className={maximized ? 'flex h-full flex-col' : ''}>
      <CardHeader className="pb-3">
        <CardTitle className="flex items-center justify-between gap-2 text-base">
          <span className="flex items-center gap-2 truncate">
            <Camera size={18} className="shrink-0" />
            <span className="truncate">{camera.name}</span>
          </span>
          <span className="flex shrink-0 items-center gap-2">
            <Badge
              variant={!camera.running ? 'secondary' : staleFrames ? 'destructive' : 'default'}
              className="text-xs"
              title={
                frameAge === null ? 'Kamera tidak berjalan' : `Frame terakhir ${frameAge} detik lalu`
              }
            >
              {!camera.running ? 'Mati' : staleFrames ? `0 frame ${frameAge}s` : 'Aktif'}
            </Badge>
            {onToggleMaximize && (
              <Button
                variant="ghost"
                size="sm"
                className="h-7 w-7 p-0"
                title={maximized ? 'Perkecil (Esc)' : 'Perbesar (klik dua kali)'}
                onClick={onToggleMaximize}
              >
                {maximized ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
              </Button>
            )}
          </span>
        </CardTitle>
      </CardHeader>
      <CardContent className={maximized ? 'flex min-h-0 flex-1 flex-col pb-3' : ''}>
        <div className={maximized ? 'flex min-h-0 flex-1 items-center justify-center' : ''}>
          {/* Wadah selalu 16:9 (termasuk saat maximize) supaya overlay % ROI / area
              dikecualikan tepat menempel di atas gambar, tanpa letterbox. */}
          <div
            onDoubleClick={onToggleMaximize}
            style={maximized ? { width: 'min(100%, calc((100vh - 7.5rem) * 16 / 9))' } : undefined}
            className={`relative w-full aspect-video bg-slate-900 rounded-lg overflow-hidden flex items-center justify-center border-4 border-slate-800 ${
              onToggleMaximize ? 'cursor-zoom-in' : ''
            }`}
          >
          <img
            ref={imgRef}
            className={`w-full h-full object-cover ${
              status !== 'connected' ? 'hidden' : 'block'
            }`}
            alt={`Live stream ${camera.name}`}
          />

          {(status === 'idle' || status === 'reconnecting') && (
            <div className="absolute inset-0 bg-slate-900/80 flex flex-col items-center justify-center gap-2 text-slate-300 backdrop-blur-xs">
              <Loader2 size={28} className="animate-spin text-white" />
              <p className="text-xs font-medium">
                {status === 'reconnecting' ? 'Reconnecting...' : 'Connecting...'}
              </p>
            </div>
          )}

          {status === 'failed' && (
            <div className="absolute inset-0 bg-slate-900/90 flex flex-col items-center justify-center gap-2 text-red-400">
              <AlertCircle size={28} />
              <p className="text-xs font-medium">Stream gagal</p>
              <Button
                variant="outline"
                size="sm"
                onClick={reconnect}
                className="gap-2 text-slate-200 border-slate-700 bg-slate-800 hover:bg-slate-700 hover:text-white"
              >
                <RefreshCw size={12} />
                Retry
              </Button>
            </div>
          )}

          {showOverlay &&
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
                latestDetection
                  ? `${latestDetection.timestamp}|${latestDetection.id ?? latestDetection.plate}`
                  : null
              }
              plate={liveDetection?.plate ?? latestDetection?.plate}
              bbox={liveDetection?.bbox}
              trackId={liveDetection?.track_id}
            />
          )}

          {status === 'connected' && (
            <div className="absolute top-3 right-3 flex items-center gap-2 pointer-events-none">
              <span className="relative flex h-3 w-3">
                <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-red-400 opacity-75" />
                <span className="relative inline-flex rounded-full h-3 w-3 bg-red-500" />
              </span>
              <span className="text-white text-[10px] font-medium uppercase tracking-wider bg-black/50 px-2 py-1 rounded backdrop-blur-sm">
                Live
              </span>
            </div>
          )}
          </div>
        </div>
      </CardContent>
    </Card>
  );
}

export default function LiveView({ recentPlates, isLoading, isError, onReload }: LiveViewProps) {
  const { data: cameras, isLoading: isLoadingCameras } = useCameras();
  const [focusedId, setFocusedId] = useState<number | null>(null);
  // Tampilan kotak ROI / area dikecualikan hanya preferensi visual per browser
  // (fungsinya tetap jalan: crop ROI & masking tetap aktif walau kotak disembunyikan).
  const [showOverlay, setShowOverlay] = useState(
    () => localStorage.getItem('alpr.show_overlays') !== '0',
  );
  const toggleOverlay = () => {
    setShowOverlay((v) => {
      localStorage.setItem('alpr.show_overlays', v ? '0' : '1');
      return !v;
    });
  };

  const focusedCamera = cameras?.find((c) => c.id === focusedId) ?? null;
  const liveDetections = useDetectionOverlay();
  const latestByCamera = useMemo(() => {
    const map = new Map<number, PlateReadEx>();
    for (const plate of recentPlates as PlateReadEx[]) {
      if (plate.camera_id == null || map.has(plate.camera_id)) continue;
      map.set(plate.camera_id, plate);
    }
    return map;
  }, [recentPlates]);

  // Esc untuk keluar dari mode besar (seperti NVR)
  useEffect(() => {
    if (!focusedCamera) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setFocusedId(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [focusedCamera]);

  const cameraName = (cameraId?: number | null) =>
    cameras?.find((c) => c.id === cameraId)?.name ?? '—';

  return (
    <div className="grid grid-cols-1 xl:grid-cols-3 gap-6">
      <div className="xl:col-span-2 space-y-4">
        <div className="flex justify-end">
          <Button
            variant="outline"
            size="sm"
            className="gap-2"
            onClick={toggleOverlay}
            title={
              showOverlay
                ? 'Sembunyikan kotak ROI & area dikecualikan di gambar (aturan tetap aktif)'
                : 'Tampilkan kotak ROI & area dikecualikan di gambar'
            }
          >
            {showOverlay ? <EyeOff size={14} /> : <Eye size={14} />}
            {showOverlay ? 'Sembunyikan area' : 'Tampilkan area'}
          </Button>
        </div>
        {isLoadingCameras ? (
          <Card>
            <CardContent className="flex items-center justify-center gap-2 py-16 text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" />
              Memuat daftar kamera...
            </CardContent>
          </Card>
        ) : focusedCamera ? (
          <div className="fixed inset-0 z-50 flex flex-col gap-2 bg-black/95 p-3">
            <CameraTile
              camera={focusedCamera}
              maximized
              showOverlay={showOverlay}
              latestDetection={latestByCamera.get(focusedCamera.id)}
              liveDetection={liveDetections[focusedCamera.id]}
              onToggleMaximize={() => setFocusedId(null)}
            />
            <p className="text-center text-xs text-slate-400">
              Klik dua kali pada video atau tekan Esc untuk kembali ke grid
            </p>
          </div>
        ) : cameras && cameras.length > 0 ? (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            {cameras
              .filter((c) => c.enabled)
              .map((camera) => (
                <CameraTile
                  key={camera.id}
                  camera={camera}
                  showOverlay={showOverlay}
                  latestDetection={latestByCamera.get(camera.id)}
                  liveDetection={liveDetections[camera.id]}
                  onToggleMaximize={() => setFocusedId(camera.id)}
                />
              ))}
          </div>
        ) : (
          <Card>
            <CardContent className="flex flex-col items-center justify-center gap-2 py-16 text-center text-muted-foreground">
              <Camera size={28} />
              <p className="text-sm font-medium">Belum ada kamera terdaftar</p>
              <p className="text-xs">Tambahkan RTSP URL kamera di tab Settings.</p>
            </CardContent>
          </Card>
        )}
      </div>

      <Card className="h-fit">
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <Loader2 className={`h-5 w-5 ${isLoading ? 'animate-spin' : 'hidden'}`} />
            Recent Detections
          </CardTitle>
        </CardHeader>
        <CardContent>
          {isError ? (
            <div className="flex flex-col items-center justify-center py-12 text-center text-muted-foreground gap-3">
              <div className="flex items-center gap-2 text-destructive font-medium">
                <AlertCircle className="h-5 w-5" />
                <span>Failed to load recent detections</span>
              </div>
              {onReload && (
                <Button variant="outline" size="sm" onClick={() => onReload()} className="gap-2">
                  <RefreshCw className="h-4 w-4" />
                  Reload
                </Button>
              )}
            </div>
          ) : isLoading ? (
            <div className="flex items-center justify-center py-12 text-muted-foreground gap-2">
              <Loader2 className="h-5 w-5 animate-spin text-primary" />
              <span>Loading detections...</span>
            </div>
          ) : recentPlates.length > 0 ? (
            <div className="space-y-2">
              {recentPlates.map((plate) => {
                const camera = plate as PlateRead & { camera_id?: number | null };
                return (
                  <div
                    key={plate.id ?? `${plate.plate}-${plate.timestamp}`}
                    className="flex items-center justify-between gap-2 rounded-md border p-2.5"
                  >
                    <div className="min-w-0">
                      <p className="font-mono font-bold truncate">{plate.plate}</p>
                      <p className="text-[11px] text-muted-foreground truncate">
                        {cameraName(camera.camera_id)} ·{' '}
                        {new Date(plate.timestamp).toLocaleTimeString([], {
                          hour: '2-digit',
                          minute: '2-digit',
                          second: '2-digit',
                        })}
                      </p>
                    </div>
                    <div className="flex flex-col items-end gap-1 shrink-0">
                      <span
                        title={
                          plate.was_allowed
                            ? 'Ada di daftar izin (allow list)'
                            : 'Tidak ada di daftar izin (allow list)'
                        }
                        className={
                          plate.was_allowed
                            ? 'flex items-center gap-1 text-[11px] font-medium text-emerald-600 dark:text-emerald-400'
                            : 'flex items-center gap-1 text-[11px] font-medium text-muted-foreground'
                        }
                      >
                        {plate.was_allowed ? (
                          <CheckCircle2 size={12} />
                        ) : (
                          <span className="h-2 w-2 rounded-full bg-muted-foreground/50" />
                        )}
                        {plate.was_allowed ? 'Terdaftar' : 'Belum terdaftar'}
                      </span>
                      <Badge
                        variant={plate.confidence >= 0.9 ? 'secondary' : 'outline'}
                        className="text-[10px]"
                      >
                        {(plate.confidence * 100).toFixed(0)}%
                      </Badge>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div className="text-center py-12 text-muted-foreground text-sm">
              No recent detections.
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
