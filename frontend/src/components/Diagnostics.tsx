import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { AlertTriangle, Activity, RefreshCw, Server, HardDrive, Cpu, Camera, ChevronDown } from 'lucide-react';

import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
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

interface AccuracyDaily {
  date: string;
  engine: string;
  camera_id: number | null;
  total: number;
  verified: number;
  corrected: number;
  uncertain: number;
  unverified: number;
}

interface AccuracyModel {
  model: string;
  labeled: number;
  verified: number;
  corrected: number;
  uncertain: number;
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
  accuracy_daily?: AccuracyDaily[];
  accuracy_models?: AccuracyModel[];
}

const STATUS_STYLE: Record<string, string> = {
  healthy: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400',
  degraded: 'bg-amber-500/15 text-amber-600 dark:text-amber-400',
  offline: 'bg-red-500/15 text-red-600 dark:text-red-400',
  disabled: 'bg-muted text-muted-foreground',
  starting: 'bg-sky-500/15 text-sky-600 dark:text-sky-400',
};

const STATUS_LABEL: Record<string, string> = {
  healthy: 'Sehat',
  degraded: 'Terganggu',
  offline: 'Terputus',
  disabled: 'Nonaktif',
  starting: 'Memulai',
};

const FUNNEL_FRAME: { key: string; label: string }[] = [
  { key: 'frames_received', label: 'Frame diterima' },
  { key: 'frames_submitted', label: 'Masuk inferensi' },
  { key: 'frames_dropped', label: 'Dibuang (antrean penuh)' },
  { key: 'frames_processed', label: 'Selesai diproses' },
];

const FUNNEL_PLATE: { key: string; label: string }[] = [
  { key: 'plate_candidates', label: 'Kandidat plat' },
  { key: 'ocr_attempted', label: 'OCR dicoba' },
  { key: 'ocr_successful', label: 'OCR berhasil' },
  { key: 'ocr_confidence_rejected', label: 'Ditolak (confidence rendah)' },
  { key: 'normalization_rejected', label: 'Ditolak (bukan pola plat RI)' },
  { key: 'normalized_ok', label: 'Lolos normalisasi' },
  { key: 'voting_pending', label: 'Menunggu voting' },
  { key: 'voting_confirmed', label: 'Voting terkonfirmasi' },
  { key: 'duplicate_suppressed', label: 'Duplikat ditekan' },
  { key: 'events_persisted', label: 'Tersimpan ke DB' },
  { key: 'events_failed', label: 'Gagal disimpan' },
];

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

function pct(part: number, total: number): string {
  if (!total || total <= 0) return '—';
  const v = (part / total) * 100;
  if (v === 0) return '0%';
  if (v < 0.1) return '<0,1%';
  return `${v.toFixed(v < 10 ? 1 : 0).replace('.', ',')}%`;
}

function StatusBadge({ status }: { status: string }) {
  return (
    <Badge
      variant="outline"
      className={`border-transparent text-xs font-medium ${
        STATUS_STYLE[status] ?? 'bg-muted text-muted-foreground'
      }`}
    >
      {STATUS_LABEL[status] ?? status}
    </Badge>
  );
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

function Field({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div>
      <p className="text-[11px] text-muted-foreground">{label}</p>
      <p className="font-mono text-xs">{value}</p>
    </div>
  );
}

export default function Diagnostics() {
  const [showFunnel, setShowFunnel] = useState(false);
  const { data, isFetching, refetch, dataUpdatedAt } = useQuery({
    queryKey: ['diagnostics'],
    queryFn: () => AXIOS_INSTANCE.get<DiagnosticsResponse>('/api/diagnostics').then((r) => r.data),
    refetchInterval: 3000,
  });

  const accModels = data?.accuracy_models ?? [];
  const accByDate = (() => {
    const map = new Map<string, { total: number; verified: number; corrected: number; uncertain: number; unverified: number }>();
    for (const row of data?.accuracy_daily ?? []) {
      const cur =
        map.get(row.date) ??
        { total: 0, verified: 0, corrected: 0, uncertain: 0, unverified: 0 };
      cur.total += row.total;
      cur.verified += row.verified;
      cur.corrected += row.corrected;
      cur.uncertain += row.uncertain;
      cur.unverified += row.unverified;
      map.set(row.date, cur);
    }
    return [...map.entries()].sort((a, b) => (a[0] < b[0] ? 1 : -1)).slice(0, 10);
  })();
  const correctionPct = (verified: number, corrected: number) => {
    const labeled = verified + corrected;
    if (labeled === 0) return '—';
    return `${Math.round((corrected / labeled) * 100)}%`;
  };

  const funnel = data?.funnel ?? {};
  const framesProcessed = funnel.frames_processed ?? 0;
  const candidates = funnel.plate_candidates ?? 0;
  const persisted = funnel.events_persisted ?? 0;

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader className="flex flex-col gap-3 space-y-0 sm:flex-row sm:items-center sm:justify-between">
          <div className="min-w-0">
            <CardTitle className="flex flex-wrap items-center gap-2 text-base">
              <Activity className="w-4 h-4 text-primary" />
              Kesehatan Sistem
              <StatusBadge status={data?.status === 'ok' ? 'healthy' : 'degraded'} />
            </CardTitle>
            <CardDescription className="mt-1">
              Aktif {data ? fmtUptime(data.uptime_secs) : '—'} · diperbarui{' '}
              {dataUpdatedAt ? new Date(dataUpdatedAt).toLocaleTimeString('id-ID') : '—'}
            </CardDescription>
          </div>
          <Button variant="outline" size="sm" className="gap-2" onClick={() => refetch()}>
            <RefreshCw size={14} className={isFetching ? 'animate-spin' : ''} />
            Muat ulang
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
            label="Penyimpanan"
            value={data ? fmtBytes(data.storage.db_bytes) : '—'}
            hint={
              data
                ? `DB · snapshot ${fmtBytes(data.storage.snapshot_bytes)} (${data.storage.snapshot_files} file)`
                : undefined
            }
          />
        </CardContent>
      </Card>

      <div className="space-y-3">
        <div>
          <h2 className="flex items-center gap-2 text-base font-medium">
            <Camera className="w-4 h-4 text-primary" />
            Kamera
          </h2>
          <p className="text-xs text-muted-foreground">
            Kondisi tiap titik kamera: fps, keterlambatan, dan error terakhir.
          </p>
        </div>
        <div className="grid gap-4 md:grid-cols-2">
          {(data?.cameras ?? []).map((camera) => {
            const m = data?.per_camera[String(camera.id)];
            return (
              <Card key={camera.id}>
                <CardHeader className="flex flex-row items-center justify-between gap-2 space-y-0 pb-3">
                  <CardTitle className="text-sm font-medium">{camera.name}</CardTitle>
                  <StatusBadge status={camera.status} />
                </CardHeader>
                <CardContent className="space-y-3">
                  <div className="grid grid-cols-2 gap-x-4 gap-y-3 sm:grid-cols-3">
                    <Field
                      label="Resolusi"
                      value={m && m.frame_width ? `${m.frame_width}×${m.frame_height}` : '—'}
                    />
                    <Field
                      label="FPS (set / nyata / inferensi)"
                      value={m ? `${m.fps_configured} / ${m.fps_actual} / ${m.fps_inference}` : '—'}
                    />
                    <Field
                      label="Frame masuk"
                      value={m ? `${m.frames_processed} / ${m.frames_in}` : '—'}
                    />
                    <Field
                      label="Drop"
                      value={
                        <>
                          {camera.drop_pct}%{' '}
                          <span className="font-sans text-muted-foreground">
                            ({m?.frames_dropped ?? 0}/{m?.frames_in ?? 0})
                          </span>
                        </>
                      }
                    />
                    <Field
                      label="Latency (rata / p95)"
                      value={m ? `${m.latency_ms.avg} / ${m.latency_ms.p95} ms` : '—'}
                    />
                    <Field
                      label="Antrean (rata / p95)"
                      value={m ? `${m.queue_latency_ms.avg} / ${m.queue_latency_ms.p95} ms` : '—'}
                    />
                    <Field label="Frame terakhir" value={fmtAgo(m?.last_frame_at ?? null)} />
                    <Field label="Plat terakhir" value={fmtAgo(m?.last_plate_at ?? null)} />
                    <Field label="Reconnect" value={camera.reconnects} />
                  </div>
                  {m?.last_error && (
                    <p className="truncate text-xs text-destructive" title={m.last_error.message}>
                      Error terakhir: {m.last_error.message}
                    </p>
                  )}
                </CardContent>
              </Card>
            );
          })}
          {(data?.cameras.length ?? 0) === 0 && (
            <p className="text-sm text-muted-foreground">Belum ada kamera berjalan.</p>
          )}
        </div>
      </div>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base font-medium">
            <Activity className="w-4 h-4 text-primary" />
            Akurasi Pembacaan
            <span className="text-xs font-normal text-muted-foreground">
              dari hasil verifikasi manusia (History) — makin kecil % perlu koreksi makin baik
            </span>
          </CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div>
            <p className="mb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground">
              Per model OCR / engine (30 hari)
            </p>
            {accModels.length === 0 ? (
              <p className="text-sm text-muted-foreground">
                Belum ada data terverifikasi. Lakukan Benar/Koreksi di History.
              </p>
            ) : (
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Model</TableHead>
                    <TableHead className="text-right">Dinilai</TableHead>
                    <TableHead className="text-right">Benar</TableHead>
                    <TableHead className="text-right">Dikoreksi</TableHead>
                    <TableHead className="text-right">Ragu (?)</TableHead>
                    <TableHead className="text-right">% perlu koreksi</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {accModels.map((m) => (
                    <TableRow key={m.model}>
                      <TableCell className="font-mono text-xs">{m.model}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{m.labeled}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{m.verified}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{m.corrected}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{m.uncertain}</TableCell>
                      <TableCell className="text-right font-mono text-xs font-semibold">
                        {correctionPct(m.verified, m.corrected)}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </div>
          <div>
            <p className="mb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground">
              Per hari (10 hari terakhir)
            </p>
            {accByDate.length === 0 ? (
              <p className="text-sm text-muted-foreground">Belum ada data 14 hari terakhir.</p>
            ) : (
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Tanggal</TableHead>
                    <TableHead className="text-right">Total</TableHead>
                    <TableHead className="text-right">Benar</TableHead>
                    <TableHead className="text-right">Dikoreksi</TableHead>
                    <TableHead className="text-right">Ragu (?)</TableHead>
                    <TableHead className="text-right">Belum div.</TableHead>
                    <TableHead className="text-right">% perlu koreksi</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {accByDate.map(([date, v]) => (
                    <TableRow key={date}>
                      <TableCell className="font-mono text-xs">{date}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{v.total}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{v.verified}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{v.corrected}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{v.uncertain}</TableCell>
                      <TableCell className="text-right font-mono text-xs">{v.unverified}</TableCell>
                      <TableCell className="text-right font-mono text-xs font-semibold">
                        {correctionPct(v.verified, v.corrected)}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader
          className="cursor-pointer select-none"
          onClick={() => setShowFunnel(!showFunnel)}
        >
          <div className="flex items-start justify-between gap-2">
            <div className="min-w-0">
              <CardTitle className="flex items-center gap-2 text-base font-medium">
                <Activity className="w-4 h-4 text-primary" />
                Alur Deteksi
              </CardTitle>
              <CardDescription className="mt-1">
                dari frame kamera sampai plat tersimpan (sejak restart)
              </CardDescription>
            </div>
            <ChevronDown
              className={`mt-0.5 w-4 h-4 shrink-0 text-muted-foreground transition-transform ${
                showFunnel ? 'rotate-180' : ''
              }`}
            />
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-3 gap-3">
            <div className="rounded-lg border p-2.5 sm:p-3">
              <p className="text-[11px] text-muted-foreground sm:text-xs">Frame diproses</p>
              <p className="mt-1 text-xl font-semibold sm:text-2xl">{framesProcessed}</p>
            </div>
            <div className="rounded-lg border p-2.5 sm:p-3">
              <p className="text-[11px] text-muted-foreground sm:text-xs">Kandidat plat</p>
              <p className="mt-1 text-xl font-semibold sm:text-2xl">{candidates}</p>
              <p className="text-[10px] text-muted-foreground sm:text-[11px]">
                {pct(candidates, framesProcessed)} dari frame
              </p>
            </div>
            <div className="rounded-lg border p-2.5 sm:p-3">
              <p className="text-[11px] text-muted-foreground sm:text-xs">Plat tersimpan</p>
              <p className="mt-1 text-xl font-semibold sm:text-2xl">{persisted}</p>
              <p className="text-[10px] text-muted-foreground sm:text-[11px]">
                {pct(persisted, candidates)} dari kandidat
              </p>
            </div>
          </div>

          {showFunnel && (
            <div className="grid gap-6 md:grid-cols-2">
              <div>
                <p className="mb-2 text-xs font-medium text-muted-foreground uppercase tracking-wide">
                  Tahap frame
                </p>
                <div className="space-y-2">
                  {FUNNEL_FRAME.map((row) => (
                    <div key={row.key} className="flex items-baseline gap-3 text-xs">
                      <span className="flex-1 text-muted-foreground">{row.label}</span>
                      <span className="font-mono">{funnel[row.key] ?? 0}</span>
                      <span className="w-12 text-right font-mono text-muted-foreground">
                        {pct(funnel[row.key] ?? 0, funnel.frames_received ?? 0)}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
              <div>
                <p className="mb-2 text-xs font-medium text-muted-foreground uppercase tracking-wide">
                  Tahap plat
                </p>
                <div className="space-y-2">
                  {FUNNEL_PLATE.map((row) => (
                    <div key={row.key} className="flex items-baseline gap-3 text-xs">
                      <span className="flex-1 text-muted-foreground">{row.label}</span>
                      <span className="font-mono">{funnel[row.key] ?? 0}</span>
                      <span className="w-12 text-right font-mono text-muted-foreground">
                        {pct(funnel[row.key] ?? 0, candidates)}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base font-medium">
            <AlertTriangle className="w-4 h-4 text-primary" />
            Penolakan Terakhir
            <span className="text-xs font-normal text-muted-foreground">
              50 terakhir — apa yang dibaca OCR dan kenapa ditolak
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
                    <Badge
                      variant="outline"
                      className={`border-transparent ${
                        r.reason === 'format'
                          ? 'bg-amber-500/15 text-amber-600 dark:text-amber-400'
                          : 'bg-red-500/15 text-red-600 dark:text-red-400'
                      }`}
                    >
                      {r.reason === 'format'
                        ? 'bukan pola plat RI'
                        : r.reason === 'size'
                          ? 'plat terlalu kecil (px)'
                          : 'confidence rendah'}
                    </Badge>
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
    </div>
  );
}
