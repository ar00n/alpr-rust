import { useQuery } from '@tanstack/react-query';
import { AlertTriangle, Activity, RefreshCw, Server, HardDrive, Cpu, Camera } from 'lucide-react';

import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';

interface CameraStatus {
  id: number;
  name: string;
  status: string;
  frame_age_secs: number | null;
  reconnects: number;
  drop_pct: number;
}

interface CameraMetrics {
  frame_width: number;
  frame_height: number;
  fps_configured: number;
  fps_actual: number;
  fps_inference: number;
  frames_in: number;
  frames_processed: number;
  frames_dropped: number;
  drop_pct: number;
  candidates: number;
  ocr_attempted: number;
  ocr_ok: number;
  ocr_conf_rejected: number;
  normalize_rejected: number;
  vote_pending: number;
  vote_confirmed: number;
  duplicate_suppressed: number;
  persist_ok: number;
  persist_failed: number;
  reconnects: number;
  latency_ms: { avg: number; p95: number; max: number };
  queue_latency_ms: { avg: number; p95: number; max: number };
  last_frame_at: number | null;
  last_inference_at: number | null;
  last_plate_at: number | null;
  last_error: { at: number; message: string } | null;
}

interface Rejection {
  at: number;
  camera_id: number;
  raw: string;
  confidence: number;
  reason: string;
}

interface DiagnosticsResponse {
  status: string;
  uptime_secs: number;
  cpu: { percent: number | null; cores: number | null; load: Record<string, number> | null };
  memory: { total_mb: number | null; available_mb: number | null; process_rss_mb: number | null };
  disk: { total_mb: number; used_mb: number; free_mb: number; used_pct: number } | null;
  storage: { db_bytes: number; snapshot_bytes: number; snapshot_files: number; snapshot_dir: string };
  cameras: CameraStatus[];
  funnel: Record<string, number>;
  rejections: Rejection[];
  per_camera: Record<string, CameraMetrics>;
}

const STATUS_STYLE: Record<string, string> = {
  healthy: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400',
  degraded: 'bg-amber-500/15 text-amber-600 dark:text-amber-400',
  offline: 'bg-red-500/15 text-red-600 dark:text-red-400',
  disabled: 'bg-slate-500/15 text-slate-500',
  starting: 'bg-sky-500/15 text-sky-600 dark:text-sky-400',
};

function fmtMb(mb: number | null | undefined): string {
  if (mb === null || mb === undefined) return '—';
  return mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${mb} MB`;
}

function fmtBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${(bytes / 1024).toFixed(0)} KB`;
}

function fmtAgo(epoch: number | null): string {
  if (!epoch) return '—';
  const secs = Math.max(0, Math.floor(Date.now() / 1000) - epoch);
  if (secs < 60) return `${secs}s lalu`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m lalu`;
  return `${Math.floor(secs / 3600)}j lalu`;
}

function fmtUptime(secs: number): string {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  return [d ? `${d}h` : null, h ? `${h}j` : null, `${m}m`].filter(Boolean).join(' ');
}

function StatCard({
  icon,
  label,
  value,
  hint,
}: {
  icon: React.ReactNode;
  label: string;
  value: string;
  hint?: string;
}) {
  return (
    <div className="rounded-lg border p-3">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        {icon}
        {label}
      </div>
      <p className="mt-1 text-lg font-semibold">{value}</p>
      {hint && <p className="text-[11px] text-muted-foreground">{hint}</p>}
    </div>
  );
}

const FUNNEL_ROWS: { key: string; label: string; level: 'frame' | 'plate' }[] = [
  { key: 'frames_received', label: 'Frame diterima', level: 'frame' },
  { key: 'frames_submitted', label: 'Frame masuk inferensi', level: 'frame' },
  { key: 'frames_dropped', label: 'Frame dibuang (antrean penuh)', level: 'frame' },
  { key: 'frames_processed', label: 'Frame selesai diproses', level: 'frame' },
  { key: 'plate_candidates', label: 'Kandidat plat', level: 'plate' },
  { key: 'ocr_attempted', label: 'OCR dicoba', level: 'plate' },
  { key: 'ocr_successful', label: 'OCR berhasil', level: 'plate' },
  { key: 'ocr_confidence_rejected', label: 'Ditolak (confidence)', level: 'plate' },
  { key: 'normalization_rejected', label: 'Ditolak (format plat)', level: 'plate' },
  { key: 'normalized_ok', label: 'Lolos normalisasi (plat valid)', level: 'plate' },
  { key: 'voting_pending', label: 'Menunggu voting', level: 'plate' },
  { key: 'voting_confirmed', label: 'Voting terkonfirmasi', level: 'plate' },
  { key: 'duplicate_suppressed', label: 'Duplikat ditekan', level: 'plate' },
  { key: 'events_persisted', label: 'Tersimpan ke DB', level: 'plate' },
  { key: 'events_failed', label: 'Gagal disimpan', level: 'plate' },
];

export default function Diagnostics() {
  const { data, isFetching, refetch, dataUpdatedAt } = useQuery({
    queryKey: ['diagnostics'],
    queryFn: () => AXIOS_INSTANCE.get<DiagnosticsResponse>('/api/diagnostics').then((r) => r.data),
    refetchInterval: 3000,
  });

  const funnelMax = Math.max(1, ...Object.values(data?.funnel ?? { frames_received: 1 }));

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader className="flex flex-row items-center justify-between gap-3 space-y-0">
          <div>
            <CardTitle className="flex items-center gap-2">
              <Activity size={18} />
              System Health
              <Badge className={STATUS_STYLE[data?.status === 'ok' ? 'healthy' : 'degraded']}>
                {data?.status ?? '…'}
              </Badge>
            </CardTitle>
            <p className="mt-1 text-xs text-muted-foreground">
              Uptime {data ? fmtUptime(data.uptime_secs) : '—'} · diperbarui{' '}
              {dataUpdatedAt ? new Date(dataUpdatedAt).toLocaleTimeString() : '—'}
            </p>
          </div>
          <Button variant="outline" size="sm" className="gap-2" onClick={() => refetch()}>
            <RefreshCw size={14} className={isFetching ? 'animate-spin' : ''} />
            Refresh
          </Button>
        </CardHeader>
        <CardContent className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <StatCard
            icon={<Cpu size={14} />}
            label="CPU"
            value={data?.cpu.percent !== null && data?.cpu.percent !== undefined ? `${data.cpu.percent}%` : '—'}
            hint={data?.cpu.cores ? `${data.cpu.cores} core` : undefined}
          />
          <StatCard
            icon={<Server size={14} />}
            label="Memori proses"
            value={fmtMb(data?.memory.process_rss_mb)}
            hint={
              data?.memory.available_mb ? `tersedia ${fmtMb(data.memory.available_mb)}` : undefined
            }
          />
          <StatCard
            icon={<HardDrive size={14} />}
            label="Disk"
            value={data?.disk ? `${data.disk.used_pct}%` : '—'}
            hint={data?.disk ? `${fmtMb(data.disk.free_mb)} bebas` : undefined}
          />
          <StatCard
            icon={<Camera size={14} />}
            label="Storage"
            value={data ? fmtBytes(data.storage.db_bytes) : '—'}
            hint={
              data
                ? `DB · snapshot ${fmtBytes(data.storage.snapshot_bytes)} (${data.storage.snapshot_files} file)`
                : undefined
            }
          />
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <Camera size={16} /> Kamera
          </CardTitle>
        </CardHeader>
        <CardContent className="overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Kamera</TableHead>
                <TableHead>Status</TableHead>
                <TableHead>Resolusi</TableHead>
                <TableHead>FPS (set / nyata / inferensi)</TableHead>
                <TableHead>Drop</TableHead>
                <TableHead>Latency avg / p95</TableHead>
                <TableHead>Queue avg / p95</TableHead>
                <TableHead>Frame terakhir</TableHead>
                <TableHead>Plat terakhir</TableHead>
                <TableHead>Reconnect</TableHead>
                <TableHead>Error terakhir</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {(data?.cameras ?? []).map((camera) => {
                const metrics = data?.per_camera[String(camera.id)];
                return (
                  <TableRow key={camera.id}>
                    <TableCell className="font-medium">{camera.name}</TableCell>
                    <TableCell>
                      <span
                        className={`rounded px-2 py-0.5 text-[11px] font-medium ${
                          STATUS_STYLE[camera.status] ?? ''
                        }`}
                      >
                        {camera.status}
                      </span>
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      {metrics && metrics.frame_width
                        ? `${metrics.frame_width}×${metrics.frame_height}`
                        : '—'}
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      {metrics
                        ? `${metrics.fps_configured} / ${metrics.fps_actual} / ${metrics.fps_inference}`
                        : '—'}
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      {camera.drop_pct}%
                      <span className="ml-1 text-muted-foreground">
                        ({metrics?.frames_dropped ?? 0}/{metrics?.frames_in ?? 0})
                      </span>
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      {metrics ? `${metrics.latency_ms.avg} / ${metrics.latency_ms.p95} ms` : '—'}
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      {metrics
                        ? `${metrics.queue_latency_ms.avg} / ${metrics.queue_latency_ms.p95} ms`
                        : '—'}
                    </TableCell>
                    <TableCell className="text-xs">{fmtAgo(metrics?.last_frame_at ?? null)}</TableCell>
                    <TableCell className="text-xs">{fmtAgo(metrics?.last_plate_at ?? null)}</TableCell>
                    <TableCell className="font-mono text-xs">{camera.reconnects}</TableCell>
                    <TableCell
                      className="max-w-[220px] truncate text-xs text-destructive"
                      title={metrics?.last_error?.message}
                    >
                      {metrics?.last_error ? metrics.last_error.message : '—'}
                    </TableCell>
                  </TableRow>
                );
              })}
              {(data?.cameras.length ?? 0) === 0 && (
                <TableRow>
                  <TableCell colSpan={11} className="h-20 text-center text-muted-foreground">
                    Belum ada kamera berjalan.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <AlertTriangle size={16} /> Penolakan Terakhir
            <span className="text-xs font-normal text-muted-foreground">
              (50 terakhir — apa yang dibaca OCR dan kenapa ditolak)
            </span>
          </CardTitle>
        </CardHeader>
        <CardContent className="overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Waktu</TableHead>
                <TableHead>Kamera</TableHead>
                <TableHead>Teks OCR mentah</TableHead>
                <TableHead>Confidence</TableHead>
                <TableHead>Alasan ditolak</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {(data?.rejections ?? []).map((r, idx) => (
                <TableRow key={`${r.at}-${idx}`}>
                  <TableCell className="font-mono text-xs">{fmtAgo(r.at)}</TableCell>
                  <TableCell className="text-xs">
                    {data?.cameras.find((c) => c.id === r.camera_id)?.name ??
                      `kamera ${r.camera_id}`}
                  </TableCell>
                  <TableCell className="font-mono text-xs">{r.raw || '(kosong)'}</TableCell>
                  <TableCell className="font-mono text-xs">
                    {(r.confidence * 100).toFixed(0)}%
                  </TableCell>
                  <TableCell className="text-xs">
                    {r.reason === 'format' ? (
                      <span className="text-amber-600 dark:text-amber-400">
                        bukan pola plat RI
                      </span>
                    ) : (
                      <span className="text-red-600 dark:text-red-400">
                        di bawah min_confidence
                      </span>
                    )}
                  </TableCell>
                </TableRow>
              ))}
              {(data?.rejections?.length ?? 0) === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="h-16 text-center text-muted-foreground">
                    Belum ada penolakan sejak restart.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <AlertTriangle size={16} /> Detection Funnel
          </CardTitle>
        </CardHeader>
        <CardContent className="space-y-1.5">
          {FUNNEL_ROWS.map((row) => {
            const value = data?.funnel[row.key] ?? 0;
            const width = Math.max(1, Math.round((value / funnelMax) * 100));
            return (
              <div key={row.key} className="flex items-center gap-3">
                <span className="w-56 shrink-0 text-xs text-muted-foreground">
                  <span
                    className={`mr-1.5 rounded px-1 text-[10px] ${
                      row.level === 'frame'
                        ? 'bg-slate-500/15 text-slate-500'
                        : 'bg-sky-500/15 text-sky-600 dark:text-sky-400'
                    }`}
                  >
                    {row.level}
                  </span>
                  {row.label}
                </span>
                <div className="h-3 flex-1 overflow-hidden rounded bg-muted">
                  <div
                    className={`h-full ${
                      row.key === 'frames_dropped' || row.key === 'events_failed'
                        ? 'bg-red-400'
                        : row.level === 'frame'
                          ? 'bg-slate-400'
                          : 'bg-sky-400'
                    }`}
                    style={{ width: `${width}%` }}
                  />
                </div>
                <span className="w-14 text-right font-mono text-xs">{value}</span>
              </div>
            );
          })}
        </CardContent>
      </Card>
    </div>
  );
}
