import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Camera, Loader2, Trash2, Plus, AlertCircle, CheckCircle2, Video } from 'lucide-react';

import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Badge } from '@/components/ui/badge';
import { camerasApi, cameraKeys, useCameras, type Camera as CameraModel } from '@/lib/cameras';
import RoiPicker from './RoiPicker';
import ExcludeZonesPicker from './ExcludeZonesPicker';
import { getErrorMessage } from '@/src/main';

const emptyForm = {
  name: '',
  rtsp_url: '',
  fps: 1,
  enabled: true,
  roi: '',
  exclude_zones: '',
  exclude_polygons: '',
  lpr_engine: '',
  display_zoom: false,
  batch_enabled: false,
  batch_idle_secs: 20,
};

const ROI_PRESETS: { label: string; value: string }[] = [
  { label: 'Penuh', value: '' },
  { label: 'Tengah 2×', value: '25,25,75,75' },
  { label: 'Jalur bawah', value: '20,45,80,95' },
  { label: 'Kiri', value: '0,20,60,95' },
  { label: 'Kanan', value: '40,20,100,95' },
];

export default function CamerasSettings() {
  const queryClient = useQueryClient();
  const { data: cameras, isLoading } = useCameras();

  const [editingId, setEditingId] = useState<number | null>(null);
  const [form, setForm] = useState({ ...emptyForm });
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  const savedCamera = editingId === null ? null : cameras?.find((c) => c.id === editingId);
  const isDirty =
    savedCamera !== null &&
    savedCamera !== undefined &&
    (form.name !== savedCamera.name ||
      form.rtsp_url !== savedCamera.rtsp_url ||
      form.fps !== savedCamera.fps ||
      form.enabled !== savedCamera.enabled ||
      form.roi !== (savedCamera.roi ?? '') ||
      form.exclude_zones !== (savedCamera.exclude_zones ?? '') ||
      form.exclude_polygons !== (savedCamera.exclude_polygons ?? '') ||
      form.lpr_engine !== (savedCamera.lpr_engine ?? '') ||
      form.display_zoom !== Boolean(savedCamera.display_zoom) ||
      form.batch_enabled !== Boolean(savedCamera.batch_enabled) ||
      form.batch_idle_secs !== (savedCamera.batch_idle_secs ?? 20));

  const invalidate = () => queryClient.invalidateQueries({ queryKey: cameraKeys.list });

  const saveMutation = useMutation({
    mutationFn: () =>
      editingId === null
        ? camerasApi.create(form)
        : camerasApi.update(editingId, form),
    onSuccess: () => {
      invalidate();
      setSuccess(editingId === null ? 'Kamera ditambahkan.' : 'Kamera diperbarui.');
      setEditingId(null);
      setForm({ ...emptyForm });
    },
    onError: (err) => setError(getErrorMessage(err)),
  });

  const deleteMutation = useMutation({
    mutationFn: (id: number) => camerasApi.remove(id),
    onSuccess: () => {
      invalidate();
      setSuccess('Kamera dihapus.');
    },
    onError: (err) => setError(getErrorMessage(err)),
  });

  const startEdit = (camera: CameraModel) => {
    setEditingId(camera.id);
    setForm({
      name: camera.name,
      rtsp_url: camera.rtsp_url,
      fps: camera.fps,
      enabled: camera.enabled,
      roi: camera.roi ?? '',
      exclude_zones: camera.exclude_zones ?? '',
      exclude_polygons: camera.exclude_polygons ?? '',
      lpr_engine: camera.lpr_engine ?? '',
      display_zoom: Boolean(camera.display_zoom),
      batch_enabled: Boolean(camera.batch_enabled),
      batch_idle_secs: camera.batch_idle_secs ?? 20,
    });
    setError(null);
    setSuccess(null);
  };

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);

    if (!form.name.trim()) {
      setError('Nama kamera wajib diisi');
      return;
    }
    if (!form.rtsp_url.startsWith('rtsp://') && !form.rtsp_url.startsWith('rtsps://')) {
      setError('URL harus diawali rtsp:// atau rtsps://');
      return;
    }
    saveMutation.mutate();
  };

  return (
    <Card className="w-full min-w-full h-fit">
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <Camera size={18} />
          Kamera (RTSP)
        </CardTitle>
        <CardDescription>
          Satu baris per kamera. FPS 1 per kamera cukup untuk 4–6 stream di CPU.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-5">
        {error && (
          <div className="flex items-start gap-2.5 rounded-md border border-destructive/50 bg-destructive/10 p-3 text-xs text-destructive">
            <AlertCircle className="h-4 w-4 shrink-0 mt-0.5" />
            <p className="opacity-90">{error}</p>
          </div>
        )}
        {success && (
          <div className="flex items-start gap-2.5 rounded-md border border-emerald-500/50 bg-emerald-500/10 p-3 text-xs text-emerald-600 dark:text-emerald-400">
            <CheckCircle2 className="h-4 w-4 shrink-0 mt-0.5" />
            <p className="opacity-90">{success}</p>
          </div>
        )}
        {isDirty && (
          <div className="flex items-start gap-2.5 rounded-md border border-amber-500/50 bg-amber-500/10 p-3 text-xs text-amber-700 dark:text-amber-400">
            <AlertCircle className="h-4 w-4 shrink-0 mt-0.5" />
            <p className="opacity-90">
              Ada perubahan yang <b>belum disimpan</b>. Tekan <b>Simpan Perubahan</b> di bagian
              bawah form agar nilai baru tersimpan dan dipakai pipeline.
            </p>
          </div>
        )}

        <div className="space-y-2">
          {isLoading ? (
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" /> Memuat kamera...
            </div>
          ) : cameras && cameras.length > 0 ? (
            cameras.map((camera) => (
              <div
                key={camera.id}
                className="flex flex-col gap-2 rounded-md border p-3 text-sm sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="min-w-0">
                  <p className="flex flex-wrap items-center gap-2 font-medium">
                    <span className="break-words">{camera.name}</span>
                    <Badge variant={camera.running ? 'default' : 'secondary'} className="text-[10px]">
                      {camera.running ? 'Aktif' : 'Mati'}
                    </Badge>
                    <Badge variant="outline" className="text-[10px]">
                      {camera.fps} fps
                    </Badge>
                    {camera.roi && (
                      <Badge variant="outline" className="text-[10px]">
                        ROI {camera.roi}
                      </Badge>
                    )}
                    {camera.display_zoom && (
                      <Badge variant="secondary" className="text-[10px]">
                        zoom kios
                      </Badge>
                    )}
                    {camera.lpr_engine && (
                      <Badge variant="outline" className="text-[10px]">
                        LPR: {camera.lpr_engine}
                      </Badge>
                    )}
                    {camera.batch_enabled && (
                      <Badge variant="secondary" className="text-[10px]">
                        batch {camera.batch_idle_secs}s
                      </Badge>
                    )}
                  </p>
                  <p className="break-all text-xs text-muted-foreground">{camera.rtsp_url}</p>
                </div>
                <div className="flex shrink-0 gap-2">
                  <Button variant="outline" size="sm" onClick={() => startEdit(camera)}>
                    Edit
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    className="text-destructive"
                    disabled={deleteMutation.isPending}
                    onClick={() => deleteMutation.mutate(camera.id)}
                  >
                    <Trash2 size={14} />
                  </Button>
                </div>
              </div>
            ))
          ) : (
            <p className="text-sm text-muted-foreground">Belum ada kamera.</p>
          )}
        </div>

        <form onSubmit={submit} className="space-y-3 border-t pt-4">
          <p className="text-sm font-medium">
            {editingId === null ? 'Tambah kamera' : `Ubah kamera #${editingId}`}
          </p>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="space-y-1.5">
              <Label htmlFor="camName">Nama</Label>
              <Input
                id="camName"
                value={form.name}
                placeholder="Timbangan OUT"
                autoComplete="off"
                onChange={(e) => setForm({ ...form, name: e.target.value })}
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="camFps">FPS (1–30)</Label>
              <Input
                id="camFps"
                type="number"
                min={1}
                max={30}
                value={form.fps}
                onChange={(e) => setForm({ ...form, fps: Number(e.target.value) || 1 })}
              />
              {savedCamera && (
                <p className="text-xs text-muted-foreground">
                  Tersimpan di server: <b>{savedCamera.fps} fps</b>. Isian form baru aktif setelah{' '}
                  <b>Simpan Perubahan</b>.
                </p>
              )}
            </div>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="camUrl">RTSP URL</Label>
            <div className="relative">
              <Video className="absolute left-3 top-2.5 h-4 w-4 text-muted-foreground" />
              <Input
                id="camUrl"
                className="pl-9"
                value={form.rtsp_url}
                placeholder="rtsp://192.168.1.100:554/stream"
                autoComplete="off"
                onChange={(e) => setForm({ ...form, rtsp_url: e.target.value })}
              />
            </div>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="camRoi">ROI (Region of Interest) — area yang dianalisis</Label>
            {editingId !== null && (
              <RoiPicker
                cameraId={editingId}
                value={form.roi}
                onChange={(roi) => setForm({ ...form, roi })}
              />
            )}
            <Input
              id="camRoi"
              value={form.roi}
              placeholder="kosong = seluruh frame · format: kiri,atas,kanan,bawah (persen), mis. 20,45,80,95"
              autoComplete="off"
              onChange={(e) => setForm({ ...form, roi: e.target.value })}
            />
            <div className="flex flex-wrap gap-1.5">
              {ROI_PRESETS.map((preset) => (
                <Button
                  key={preset.label}
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-6 px-2 text-[11px]"
                  onClick={() => setForm({ ...form, roi: preset.value })}
                >
                  {preset.label}
                </Button>
              ))}
            </div>
            <ul className="list-disc space-y-0.5 pl-4 text-xs text-muted-foreground">
              <li>
                Hanya isi kotak yang dikirim ke detektor. <b>Di luar kotak diabaikan</b> — tidak
                dideteksi dan tidak dicatat di History.
              </li>
              <li>
                Efeknya <i>zoom digital</i>: plat dapat ±1.7–2.5× piksel lebih banyak di input
                model, dan gangguan luar area (kerucut, jendela, spanduk) tidak ikut dinilai.
              </li>
              <li>
                Tidak menambah detail/ketajaman — plat tetap harus <b>utuh di dalam kotak</b> dan
                minimal ±25 px tinggi.
              </li>
              <li>Kosongkan (tombol “Reset (penuh)”) untuk menganalisis seluruh frame.</li>
            </ul>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="camExclude">Area dikecualikan — bagian yang tidak perlu dipindai</Label>
            {editingId !== null && (
              <ExcludeZonesPicker
                cameraId={editingId}
                rects={form.exclude_zones}
                polygons={form.exclude_polygons}
                onChangeRects={(exclude_zones) => setForm({ ...form, exclude_zones })}
                onChangePolygons={(exclude_polygons) => setForm({ ...form, exclude_polygons })}
              />
            )}
            <Input
              id="camExclude"
              value={form.exclude_zones}
              placeholder="kosong = tidak ada · format: kiri,atas,kanan,bawah dipisah ; mis. 10,5,35,30;40,4,60,18"
              autoComplete="off"
              onChange={(e) => setForm({ ...form, exclude_zones: e.target.value })}
            />
            <Input
              id="camExcludePoly"
              value={form.exclude_polygons}
              placeholder="poligon bebas (opsional) · format: x,y;x,y;x,y antar titik, poligon dipisah |"
              autoComplete="off"
              onChange={(e) => setForm({ ...form, exclude_polygons: e.target.value })}
            />
            <ul className="list-disc space-y-0.5 pl-4 text-xs text-muted-foreground">
              <li>
                <b>Kotak</b> (drag) atau <b>poligon bebas</b> (klik titik sudut satu per satu,
                minimal 3 titik) — bagian di dalamnya <b>dihitamkan sebelum deteksi</b>: jendela,
                rangka atap, spanduk, atau bayangan yang sering memicu deteksi palsu.
              </li>
              <li>
                Boleh banyak bentuk dan boleh berada di luar ROI. Kalau ROI juga diisi, ROI tetap
                yang menentukan area yang dianalisis; area dikecualikan mengurangi bagian di
                dalamnya.
              </li>
              <li>Disarankan menyisakan ruang 1–2% di tepi plat agar plat tidak ikut terpotong.</li>
            </ul>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="camEngine">Mesin LPR kamera ini</Label>
            <select
              id="camEngine"
              value={form.lpr_engine}
              onChange={(e) => setForm({ ...form, lpr_engine: e.target.value })}
              className="flex h-10 w-full items-center rounded-md border border-input bg-background px-3 py-2 text-sm"
            >
              <option value="">Ikut setelan global (Settings → Deteksi)</option>
              <option value="rust">Rust lokal (YOLO + PaddleOCR)</option>
              <option value="fastalpr">FastALPR penuh (deteksi + OCR)</option>
              <option value="fastalpr-ocr">FastALPR OCR (deteksi Rust)</option>
            </select>
            <p className="text-xs text-muted-foreground">
              Bisa beda per kamera. Mode FastALPR OCR memakai deteksi Rust lalu mengirim crop plat ke
              FastALPR. Berlaku otomatis dalam ±5 detik.
            </p>
          </div>

          <label className="flex items-start gap-2 text-sm text-muted-foreground">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={form.display_zoom}
              onChange={(e) => setForm({ ...form, display_zoom: e.target.checked })}
            />
            <span>
              <span className="font-medium text-foreground">Zoom area ROI di layar kios</span>
              <span className="block text-xs">
                Layar <code>/display</code> hanya menampilkan area ROI kamera ini (diperbesar).
                Tiap kamera bisa berbeda.
              </span>
            </span>
          </label>

          <div className="space-y-2 rounded-md border p-3">
            <label className="flex items-start gap-2 text-sm text-muted-foreground">
              <input
                type="checkbox"
                className="mt-0.5 h-4 w-4"
                checked={form.batch_enabled}
                onChange={(e) => setForm({ ...form, batch_enabled: e.target.checked })}
              />
              <span>
                <span className="font-medium text-foreground">
                  Gabungkan bacaan menjadi satu transaksi
                </span>
                <span className="block text-xs">
                  Kandidat OCR yang berubah-ubah tetapi berada di posisi kendaraan yang sama
                  dikumpulkan dulu. Hasil yang tidak stabil ditandai <b>UNCERTAIN</b> dan tidak
                  memicu gerbang/notifikasi.
                </span>
              </span>
            </label>
            {form.batch_enabled && (
              <div className="space-y-1.5 pl-6">
                <Label htmlFor="camBatchIdle">Jeda selesai batch (detik)</Label>
                <Input
                  id="camBatchIdle"
                  type="number"
                  min={5}
                  max={120}
                  value={form.batch_idle_secs}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      batch_idle_secs: Math.min(120, Math.max(5, Number(e.target.value) || 20)),
                    })
                  }
                />
                <p className="text-xs text-muted-foreground">
                  Batch ditutup setelah tidak ada kandidat baru selama waktu ini. Disarankan 15–30
                  detik untuk kamera kendaraan yang berhenti.
                </p>
              </div>
            )}
          </div>

          <label className="flex items-center gap-2 text-sm text-muted-foreground">
            <input
              type="checkbox"
              checked={form.enabled}
              onChange={(e) => setForm({ ...form, enabled: e.target.checked })}
              className="h-4 w-4"
            />
            Aktifkan stream (inferensi hanya jalan untuk kamera aktif)
          </label>

          <div className="flex gap-2">
            <Button type="submit" className="gap-2" disabled={saveMutation.isPending}>
              {saveMutation.isPending ? (
                <Loader2 className="h-4 w-4 animate-spin" />
              ) : (
                <Plus size={16} />
              )}
              {editingId === null ? 'Tambah & Uji Koneksi' : 'Simpan Perubahan'}
            </Button>
            {editingId !== null && (
              <Button
                type="button"
                variant="ghost"
                onClick={() => {
                  setEditingId(null);
                  setForm({ ...emptyForm });
                }}
              >
                Batal
              </Button>
            )}
          </div>
        </form>
      </CardContent>
    </Card>
  );
}
