import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { GraduationCap, Loader2, Play, Square, PackageCheck, AlertTriangle, Upload, RotateCcw, Download } from 'lucide-react';

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { getErrorMessage } from '@/src/main';

interface TrainStatus {
  available?: boolean;
  state: string; // idle | running | exporting | done | error | unavailable
  epoch?: number | null;
  epoch_total?: number | null;
  step?: number | null;
  acc?: number | null;
  best_acc?: number | null;
  best_epoch?: number | null;
  loss?: number | null;
  ips?: number | null;
  eta?: string | null;
  error?: string | null;
  log_tail?: string[];
  model_ready?: boolean;
  installed?: boolean;
  installed_model?: string | null;
  onnx_path?: string | null;
  export_log?: string;
  trainer_url?: string;
  workdir?: string;
}

const QUERY_KEY = ['ocr-train-status'];
const MODELS_KEY = ['ocr-models'];

interface ModelItem {
  id: string;
  label: string;
  model: string;
  active: boolean;
  onnx_bytes: number;
  dict_ok: boolean;
}

const STATE_LABEL: Record<string, { text: string; cls: string }> = {
  running: { text: 'Berjalan', cls: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400' },
  exporting: { text: 'Mengekspor ONNX', cls: 'bg-sky-500/15 text-sky-600 dark:text-sky-400' },
  done: { text: 'Selesai', cls: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400' },
  error: { text: 'Gagal', cls: 'bg-red-500/15 text-red-600 dark:text-red-400' },
  idle: { text: 'Tidak berjalan', cls: 'bg-muted text-muted-foreground' },
};

const fmtPct = (v?: number | null) =>
  v === null || v === undefined ? '—' : `${(v * 100).toFixed(1)}%`;
const fmtNum = (v?: number | null, digits = 3) =>
  v === null || v === undefined ? '—' : v.toFixed(digits);

export default function OcrTrainingSettings() {
  const queryClient = useQueryClient();
  const { data, isLoading } = useQuery({
    queryKey: QUERY_KEY,
    queryFn: () => AXIOS_INSTANCE.get<TrainStatus>('/api/ocr-train/status').then((r) => r.data),
    refetchInterval: 2000,
    meta: { suppressToast: true },
  });

  const { data: modelsData } = useQuery({
    queryKey: MODELS_KEY,
    queryFn: () =>
      AXIOS_INSTANCE.get<{ active_model: string; items: ModelItem[] }>('/api/ocr-train/models').then(
        (r) => r.data,
      ),
    refetchInterval: 5000,
    meta: { suppressToast: true },
  });

  const invalidate = () => {
    queryClient.invalidateQueries({ queryKey: QUERY_KEY });
    queryClient.invalidateQueries({ queryKey: MODELS_KEY });
  };

  const selectModel = useMutation({
    mutationFn: (id: string) =>
      AXIOS_INSTANCE.post<{ message?: string }>('/api/ocr-train/models/select', { id }).then(
        (r) => r.data,
      ),
    onSuccess: () => setTimeout(invalidate, 9000),
  });

  const downloadModel = async (id: string, kind: 'onnx' | 'dict', filename: string) => {
    const res = await AXIOS_INSTANCE.get(`/api/ocr-train/models/${id}/${kind}`, {
      responseType: 'blob',
    });
    const url = URL.createObjectURL(res.data as Blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
  };

  const start = useMutation({
    mutationFn: () => AXIOS_INSTANCE.post('/api/ocr-train/start'),
    onSettled: invalidate,
  });
  const stop = useMutation({
    mutationFn: () => AXIOS_INSTANCE.post('/api/ocr-train/stop'),
    onSettled: invalidate,
  });
  const exportOnnx = useMutation({
    mutationFn: () => AXIOS_INSTANCE.post('/api/ocr-train/export'),
    onSettled: invalidate,
  });
  const install = useMutation({
    mutationFn: () =>
      AXIOS_INSTANCE.post<{ message?: string }>('/api/ocr-train/install').then((r) => r.data),
    // backend restart otomatis (~5-10 dtk) setelah model dipasang
    onSuccess: () => setTimeout(invalidate, 9000),
  });
  const uninstall = useMutation({
    mutationFn: () =>
      AXIOS_INSTANCE.post<{ message?: string }>('/api/ocr-train/uninstall').then((r) => r.data),
    onSuccess: () => setTimeout(invalidate, 9000),
  });

  // Unggah model dari komputer pengguna (untuk cloud / tanpa trainer host)
  const [packBusy, setPackBusy] = useState(false);
  const [packError, setPackError] = useState<string | null>(null);
  const downloadTrainerPack = async () => {
    setPackBusy(true);
    setPackError(null);
    try {
      const res = await AXIOS_INSTANCE.get('/api/ocr-train/trainer-pack', { responseType: 'blob' });
      const url = URL.createObjectURL(res.data as Blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'trainer_pack.zip';
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setPackError(getErrorMessage(e));
    } finally {
      setPackBusy(false);
    }
  };

  const [onnxFile, setOnnxFile] = useState<File | null>(null);
  const [dictFile, setDictFile] = useState<File | null>(null);
  const upload = useMutation({
    mutationFn: async () => {
      if (!onnxFile || !dictFile) throw new Error('Pilih file model .onnx dan file dict (.txt) dulu');
      const onnx_base64 = await new Promise<string>((resolve, reject) => {
        const rd = new FileReader();
        rd.onload = () => resolve(String(rd.result).split(',')[1] ?? '');
        rd.onerror = () => reject(rd.error);
        rd.readAsDataURL(onnxFile);
      });
      const dict = await dictFile.text();
      return AXIOS_INSTANCE.post<{ message?: string }>('/api/ocr-train/upload-model', {
        onnx_base64,
        dict,
      }).then((r) => r.data);
    },
    onSuccess: () => setTimeout(invalidate, 9000),
  });

  const state = data?.state ?? 'idle';
  const running = state === 'running';
  const exporting = state === 'exporting';
  const busy = running || exporting;
  const badge = STATE_LABEL[state] ?? STATE_LABEL.idle;
  const pct =
    data?.epoch_total && data.epoch_total > 0
      ? Math.min(100, Math.round(((data.epoch ?? 0) / data.epoch_total) * 100))
      : 0;
  const actionError =
    start.error || stop.error || exportOnnx.error || install.error || uninstall.error;

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <GraduationCap size={18} />
          Pelatihan Model OCR
          {data?.available && (
            <Badge variant="outline" className={`border-transparent ${badge.cls}`}>
              {badge.text}
            </Badge>
          )}
        </CardTitle>
        <CardDescription>
          Latih ulang pembaca karakter (PaddleOCR) memakai GPU host dari dataset campuran
          (sintetis 2 font + crop asli terverifikasi). Training berjalan di service host
          terpisah; halaman ini memantau progres real-time, bisa mulai/hentikan, ekspor ONNX,
          dan <b>memasang model hasil latihan ke backend dengan satu tombol</b>.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-4">
        {/* Paket trainer siap pakai (server + setup GPU + dataset contoh) */}
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border p-3 text-xs">
          <span className="text-muted-foreground">
            Butuh trainer di PC lain / install ulang? <b className="text-foreground">Paket trainer (.zip)</b>{' '}
            berisi service trainer, skrip setup (venv + Paddle GPU + CUDA/cuDNN), 2 font plat, dan
            dataset contoh — tinggal ekstrak &amp; jalankan <code>scripts\setup.ps1</code>.
          </span>
          <Button
            size="sm"
            variant="outline"
            className="gap-1.5 shrink-0"
            disabled={packBusy}
            onClick={downloadTrainerPack}
          >
            {packBusy ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <Download className="h-4 w-4" />
            )}
            Unduh trainer_pack.zip
          </Button>
        </div>
        {packError && <p className="text-xs text-destructive">{packError}</p>}

        {isLoading ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="h-4 w-4 animate-spin" /> Memeriksa service trainer…
          </div>
        ) : !data?.available ? (
          <div className="space-y-2 rounded-md border border-dashed p-3 text-xs text-muted-foreground">
            <p>
              Service trainer di host belum aktif{data?.trainer_url ? ` (${data.trainer_url})` : ''}.
              Jalankan di terminal host (PowerShell/CMD), lalu halaman ini tersambung otomatis:
            </p>
            <pre className="overflow-x-auto rounded bg-muted p-2 text-[11px] text-foreground">
              D:\alpr_ocr_venv\Scripts\python.exe tools\ocr_train\trainer_server.py --workdir
              D:/alpr_ocr_work --no-autostart
            </pre>
            {data?.error && <p className="text-[11px] text-destructive">{data.error}</p>}
          </div>
        ) : (
          <>
            {/* progres */}
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-xs">
                <span className="font-medium">
                  {exporting
                    ? 'Mengekspor model ke ONNX…'
                    : running
                      ? `Epoch ${data.epoch ?? 0}/${data.epoch_total ?? 0} · step ${data.step ?? 0}`
                      : state === 'done'
                        ? 'Selesai'
                        : state === 'error'
                          ? 'Gagal'
                          : 'Belum berjalan'}
                </span>
                <span className="text-muted-foreground">{busy ? `${pct}%` : ''}</span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded bg-muted">
                <div
                  className={`h-full transition-all ${
                    state === 'error' ? 'bg-destructive' : 'bg-primary'
                  }`}
                  style={{ width: `${state === 'done' ? 100 : pct}%` }}
                />
              </div>
            </div>

            <div className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-3 lg:grid-cols-6">
              <div className="rounded-md border p-2">
                <p className="text-[11px] text-muted-foreground">Akurasi batch</p>
                <p className="font-mono font-semibold">{fmtPct(data.acc)}</p>
              </div>
              <div className="rounded-md border p-2">
                <p className="text-[11px] text-muted-foreground">Terbaik (val)</p>
                <p className="font-mono font-semibold">
                  {fmtPct(data.best_acc)}
                  {data.best_epoch ? (
                    <span className="ml-1 text-[10px] font-normal text-muted-foreground">
                      ep {data.best_epoch}
                    </span>
                  ) : null}
                </p>
              </div>
              <div className="rounded-md border p-2">
                <p className="text-[11px] text-muted-foreground">Loss</p>
                <p className="font-mono font-semibold">{fmtNum(data.loss)}</p>
              </div>
              <div className="rounded-md border p-2">
                <p className="text-[11px] text-muted-foreground">Kecepatan</p>
                <p className="font-mono font-semibold">
                  {data.ips ? `${data.ips.toFixed(0)} gbr/dtk` : '—'}
                </p>
              </div>
              <div className="rounded-md border p-2">
                <p className="text-[11px] text-muted-foreground">ETA</p>
                <p className="font-mono font-semibold">{data.eta ?? '—'}</p>
              </div>
              <div className="rounded-md border p-2">
                <p className="text-[11px] text-muted-foreground">Model ONNX</p>
                <p className="font-mono font-semibold">
                  {data.model_ready ? 'siap ✅' : 'belum'}
                </p>
              </div>
            </div>

            {data.error && (
              <div className="flex items-start gap-2 rounded-md border border-destructive/50 bg-destructive/10 p-2 text-xs text-destructive">
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                <span>{data.error}</span>
              </div>
            )}

            {data.installed && (
              <div className="space-y-2 rounded-md border border-sky-500/40 bg-sky-500/10 p-3 text-xs text-sky-700 dark:text-sky-300">
                <p className="font-medium">
                  Model kustom sedang aktif: <code>{data.installed_model}</code>
                </p>
                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    className="gap-1.5"
                    disabled={uninstall.isPending}
                    onClick={() => {
                      if (window.confirm('Kembalikan ke model OCR default (bawaan)? Backend akan restart.')) {
                        uninstall.mutate();
                      }
                    }}
                  >
                    {uninstall.isPending ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <RotateCcw className="h-4 w-4" />
                    )}
                    Kembalikan ke model default
                  </Button>
                  <span className="text-sky-700/80 dark:text-sky-300/80">
                    Model ini dipakai semua kamera ber-engine Rust setelah restart.
                  </span>
                </div>
              </div>
            )}

            {state === 'done' && data.model_ready && (
              <div className="space-y-2 rounded-md border border-emerald-500/40 bg-emerald-500/10 p-3 text-xs text-emerald-700 dark:text-emerald-300">
                <p className="font-medium">
                  Model ONNX siap: <code>{data.onnx_path}</code>
                </p>
                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    size="sm"
                    className="gap-1.5"
                    disabled={install.isPending || data.installed}
                    onClick={() => {
                      if (
                        window.confirm(
                          'Pasang model ini ke backend? File ONNX + dict disalin otomatis ke data/models, setelan disimpan, lalu backend restart (~5-10 dtk).',
                        )
                      ) {
                        install.mutate();
                      }
                    }}
                  >
                    {install.isPending ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <Upload className="h-4 w-4" />
                    )}
                    {data.installed ? 'Sudah terpasang' : 'Pasang model ini'}
                  </Button>
                  <span className="text-emerald-700/80 dark:text-emerald-300/80">
                    Sekali klik: salin ke <code>/app/data/models</code>, simpan setelan
                    <code> PLATE_OCR_MODEL/DICT</code>, restart otomatis — tidak perlu perintah Docker.
                  </span>
                </div>
                {install.data?.message && (
                  <p className="text-emerald-700/90 dark:text-emerald-300/90">
                    {install.data.message}
                  </p>
                )}
              </div>
            )}

            <div className="flex flex-wrap items-center gap-2">
              <Button
                size="sm"
                className="gap-1.5"
                disabled={busy || start.isPending}
                onClick={() => {
                  if (data.model_ready && !window.confirm('Latih ulang dari awal? Model ONNX sekarang akan ditimpa setelah selesai.')) {
                    return;
                  }
                  start.mutate();
                }}
              >
                {start.isPending ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : (
                  <Play className="h-4 w-4" />
                )}
                Mulai latih
              </Button>
              <Button
                size="sm"
                variant="outline"
                className="gap-1.5 text-destructive"
                disabled={!running || stop.isPending}
                onClick={() => stop.mutate()}
              >
                <Square className="h-4 w-4" /> Hentikan
              </Button>
              <Button
                size="sm"
                variant="outline"
                className="gap-1.5"
                disabled={busy || exportOnnx.isPending}
                onClick={() => exportOnnx.mutate()}
                title="Ekspor checkpoint terbaik ke ONNX tanpa training"
              >
                {exportOnnx.isPending ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : (
                  <PackageCheck className="h-4 w-4" />
                )}
                Ekspor ONNX
              </Button>
              {data.workdir && (
                <span className="ml-auto text-[11px] text-muted-foreground">
                  workdir: <code>{data.workdir}</code>
                </span>
              )}
            </div>

            {actionError && (
              <p className="text-xs text-destructive">{getErrorMessage(actionError)}</p>
            )}

            {data.log_tail && data.log_tail.length > 0 && (
              <div className="space-y-1">
                <p className="text-[11px] font-medium text-muted-foreground">Log terakhir</p>
                <pre className="max-h-44 overflow-auto rounded-md bg-slate-950 p-2 text-[10px] leading-relaxed text-slate-300">
                  {data.log_tail.join('\n')}
                </pre>
              </div>
            )}
          </>
        )}

        {/* Daftar model tersedia: pilih / unduh */}
        <div className="space-y-2 rounded-md border p-3">
          <p className="text-sm font-medium">Model OCR tersedia</p>
          <p className="text-xs text-muted-foreground">
            Model yang dibundel di image Docker (model latihan Indonesia & model lama) serta model
            unggahan. Bisa diunduh (.onnx + dict) atau dipilih untuk dipakai — backend restart
            otomatis ±5–10 detik.
          </p>
          <div className="space-y-1.5">
            {(modelsData?.items ?? []).map((m) => (
              <div
                key={m.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2 text-xs"
              >
                <div className="min-w-0">
                  <p className="flex flex-wrap items-center gap-2 font-medium">
                    {m.label}
                    {m.active && (
                      <Badge
                        variant="outline"
                        className="border-transparent bg-emerald-500/15 text-[10px] text-emerald-600 dark:text-emerald-400"
                      >
                        aktif
                      </Badge>
                    )}
                  </p>
                  <p className="text-[11px] text-muted-foreground">
                    <code>{m.model}</code> · {(m.onnx_bytes / 1e6).toFixed(1)} MB
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                  <Button
                    size="sm"
                    variant="outline"
                    className="h-7 px-2 text-[11px]"
                    disabled={m.onnx_bytes === 0}
                    onClick={() => downloadModel(m.id, 'onnx', m.model.split('/').pop() || 'model.onnx')}
                  >
                    Unduh ONNX
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    className="h-7 px-2 text-[11px]"
                    disabled={!m.dict_ok}
                    onClick={() => downloadModel(m.id, 'dict', 'charset_nospace.txt')}
                  >
                    Unduh dict
                  </Button>
                  {!m.active && (
                    <Button
                      size="sm"
                      className="h-7 px-2 text-[11px]"
                      disabled={selectModel.isPending}
                      onClick={() => {
                        if (
                          window.confirm(
                            `Pakai "${m.label}"? Backend akan restart otomatis (~5-10 dtk).`,
                          )
                        ) {
                          selectModel.mutate(m.id);
                        }
                      }}
                    >
                      Pakai model ini
                    </Button>
                  )}
                </div>
              </div>
            ))}
          </div>
          {selectModel.data?.message && (
            <p className="text-xs text-emerald-600 dark:text-emerald-400">
              {selectModel.data.message}
            </p>
          )}
          {selectModel.error && (
            <p className="text-xs text-destructive">{getErrorMessage(selectModel.error)}</p>
          )}
        </div>

        {/* Unggah model dari komputer ini — selalu tersedia (termasuk saat trainer host mati / cloud) */}
        <div className="space-y-2 rounded-md border p-3">
          <p className="text-sm font-medium">Unggah model dari komputer ini (.onnx + dict)</p>
          <p className="text-xs text-muted-foreground">
            Jalur alternatif bila <b>service trainer host tidak dipakai</b> (mis. dashboard di
            cloud/VPS, atau hasil training dari komputer lain): pilih file{' '}
            <code>rec_plat.onnx</code> dan <code>charset_nospace.txt</code>. Backend menyimpan ke{' '}
            <code>/app/data/models</code>, menyimpan setelan, lalu restart otomatis.
          </p>
          <div className="flex flex-col gap-2 sm:flex-row">
            <label className="flex flex-1 items-center gap-2 rounded-md border px-2 py-1.5 text-xs">
              <span className="w-10 shrink-0 text-muted-foreground">Model</span>
              <input
                type="file"
                accept=".onnx"
                onChange={(e) => setOnnxFile(e.target.files?.[0] ?? null)}
                className="w-full text-xs"
              />
            </label>
            <label className="flex flex-1 items-center gap-2 rounded-md border px-2 py-1.5 text-xs">
              <span className="w-10 shrink-0 text-muted-foreground">Dict</span>
              <input
                type="file"
                accept=".txt"
                onChange={(e) => setDictFile(e.target.files?.[0] ?? null)}
                className="w-full text-xs"
              />
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              className="gap-1.5"
              disabled={!onnxFile || !dictFile || upload.isPending}
              onClick={() => {
                if (
                  window.confirm(
                    'Unggah & pasang model ini ke backend? Backend akan restart otomatis (~5-10 detik).',
                  )
                ) {
                  upload.mutate();
                }
              }}
            >
              {upload.isPending ? (
                <Loader2 className="h-4 w-4 animate-spin" />
              ) : (
                <Upload className="h-4 w-4" />
              )}
              Unggah &amp; pasang model
            </Button>
            {upload.data?.message && (
              <span className="text-xs text-emerald-600 dark:text-emerald-400">{upload.data.message}</span>
            )}
            {upload.error && (
              <span className="text-xs text-destructive">{getErrorMessage(upload.error)}</span>
            )}
          </div>
        </div>
      </CardContent>
    </Card>
  );
}
