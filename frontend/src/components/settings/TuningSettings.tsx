import { useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Loader2, Save, SlidersHorizontal, AlertTriangle } from 'lucide-react';

import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Slider } from '@/components/ui/slider';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';

type Tuning = {
  PLATE_DETECTOR_CONF: number;
  PLATE_MIN_VOTES: number;
  PLATE_VOTE_WINDOW_SECS: number;
  PLATE_DEBOUNCE_SECS: number;
  PLATE_PASS_WINDOW_SECS: number;
  PLATE_MIN_LEN: number;
  PLATE_MIN_WIDTH_PX: number;
  PLATE_UNCERTAIN_CHAR_SCORE: number;
  UNCONFIRMED_MIN_CONFIDENCE: number;
  STORE_UNCONFIRMED: boolean;
  PLATE_REQUIRE_DIGITS: boolean;
  SECOND_OPINION_ENABLED: boolean;
};

const QUERY_KEY = ['tuning'];

const toNum = (v: number | readonly number[]) => (typeof v === 'number' ? v : v[0]);

function Row({
  label,
  hint,
  value,
  display,
  min,
  max,
  step,
  onCommit,
}: {
  label: string;
  hint: string;
  value: number;
  display: string;
  min: number;
  max: number;
  step: number;
  onCommit: (value: number) => void;
}) {
  const [local, setLocal] = useState(value);

  useEffect(() => setLocal(value), [value]);

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between">
        <Label>{label}</Label>
        <span className="font-mono rounded bg-muted px-2 py-0.5 text-sm">{display}</span>
      </div>
      <Slider
        value={[local]}
        onValueChange={(v) => setLocal(toNum(v))}
        onValueCommitted={(v) => onCommit(toNum(v))}
        min={min}
        max={max}
        step={step}
        className="w-full"
      />
      <p className="text-xs text-muted-foreground">{hint}</p>
    </div>
  );
}

/** Pengaturan perilaku deteksi dalam bahasa awam (tanpa istilah teknis). */
export default function TuningSettings() {
  const queryClient = useQueryClient();

  const { data, isLoading } = useQuery({
    queryKey: QUERY_KEY,
    queryFn: () => AXIOS_INSTANCE.get<Tuning>('/api/settings/tuning').then((r) => r.data),
  });

  const save = useMutation({
    mutationFn: (patch: Partial<Tuning>) =>
      AXIOS_INSTANCE.put<Tuning>('/api/settings/tuning', patch).then((r) => r.data),
    onSuccess: (updated) => queryClient.setQueryData(QUERY_KEY, updated),
  });

  const set = (patch: Partial<Tuning>) => save.mutate(patch);

  // Setelan global mesin LPR (bisa ditimpa per kamera di Settings > Kamera)
  const { data: engineData } = useQuery({
    queryKey: ['lpr-engine'],
    queryFn: () =>
      AXIOS_INSTANCE.get<{ engine: string }>('/api/settings/lpr-engine').then((r) => r.data),
  });
  const saveEngine = useMutation({
    mutationFn: (engine: string) =>
      AXIOS_INSTANCE.put<{ engine: string }>('/api/settings/lpr-engine', { engine }).then(
        (r) => r.data,
      ),
    onSuccess: (res) => queryClient.setQueryData(['lpr-engine'], res),
  });

  if (isLoading || !data) {
    return (
      <Card className="w-full min-w-full h-fit">
        <CardContent className="flex items-center gap-2 py-8 text-sm text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" /> Memuat pengaturan deteksi…
        </CardContent>
      </Card>
    );
  }

  return (
    <Card className="w-full min-w-full h-fit">
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <SlidersHorizontal size={18} />
          Pengaturan Deteksi
          {save.isPending && <Loader2 className="h-4 w-4 animate-spin text-muted-foreground" />}
          {save.isSuccess && !save.isPending && <Save size={14} className="text-emerald-500" />}
        </CardTitle>
        <CardDescription>
          Perubahan langsung berlaku, tanpa restart. Nilai awal sudah disetel untuk kondisi normal.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-7">
        <div className="space-y-2 rounded-md border p-3">
          <Label htmlFor="lprEngineGlobal">Mesin pembaca plat (LPR) — default semua kamera</Label>
          <select
            id="lprEngineGlobal"
            value={engineData?.engine ?? 'rust'}
            disabled={!engineData || saveEngine.isPending}
            onChange={(e) => saveEngine.mutate(e.target.value)}
            className="flex h-10 w-full items-center rounded-md border border-input bg-background px-3 py-2 text-sm"
          >
            <option value="rust">Rust lokal (YOLO + PaddleOCR)</option>
            <option value="fastalpr">FastALPR penuh (deteksi + OCR)</option>
            <option value="fastalpr-ocr">FastALPR OCR (deteksi Rust)</option>
          </select>
          <p className="text-xs text-muted-foreground">
            Berlaku langsung (tanpa restart) untuk kamera yang tidak punya pilihan mesin sendiri
            (Settings → Kamera → Edit → “Mesin LPR kamera ini”). Uji A/B: FastALPR terbaca lebih
            baik pada beberapa crop nyata (mis. angka 4), tetapi belum diuji untuk semua kamera.
          </p>
        </div>

        <Row
          label="Panjang minimal plat"
          display={`${data.PLATE_MIN_LEN} karakter`}
          value={data.PLATE_MIN_LEN}
          min={3}
          max={8}
          step={1}
          hint="Bacaan yang lebih pendek dari ini ditolak (mengurangi bacaan terpotong seperti 'K1L' atau 'W5T'). Plat RI normalnya 5–8 karakter; 3 = izinkan plat pendek yang sah (mis. D 1 A)."
          onCommit={(v) => set({ PLATE_MIN_LEN: v })}
        />

        <Row
          label="Lebar minimal plat di frame (piksel)"
          display={`${data.PLATE_MIN_WIDTH_PX} px`}
          value={data.PLATE_MIN_WIDTH_PX}
          min={0}
          max={200}
          step={5}
          hint="Deteksi plat yang lebih sempit dari ini ditolak sebelum OCR (mengurangi bacaan ngawur dari plat kecil/blur). 0 = tanpa batas. Untuk 1080p disarankan 60–80 px; plat nyaman dibaca ±100–120 px."
          onCommit={(v) => set({ PLATE_MIN_WIDTH_PX: v })}
        />

        <Row
          label="Tandai '?' bila karakter kurang yakin"
          display={
            data.PLATE_UNCERTAIN_CHAR_SCORE > 0
              ? `di bawah ${Math.round(data.PLATE_UNCERTAIN_CHAR_SCORE * 100)}%`
              : 'nonaktif'
          }
          value={data.PLATE_UNCERTAIN_CHAR_SCORE}
          min={0}
          max={0.95}
          step={0.05}
          hint="Huruf/angka dengan keyakinan OCR di bawah ini diganti '?' (jumlah & posisi karakter tetap) dan masuk kategori 'Masih ragu (?)' di History untuk dikoreksi. 0 = nonaktif. Hanya berlaku untuk engine Rust (FastALPR tidak memberi skor per karakter)."
          onCommit={(v) => set({ PLATE_UNCERTAIN_CHAR_SCORE: v })}
        />

        <Row
          label="Kepekaan mendeteksi plat"
          display={`${Math.round(data.PLATE_DETECTOR_CONF * 100)}%`}
          value={data.PLATE_DETECTOR_CONF}
          min={0.05}
          max={0.95}
          step={0.05}
          hint="Turunkan bila plat truk sering tidak tertangkap. Naikkan bila banyak kotak yang sebenarnya bukan plat (mis. kerucut, tulisan papan)."
          onCommit={(v) => set({ PLATE_DETECTOR_CONF: v })}
        />

        <Row
          label="Plat harus terbaca sama minimal"
          display={`${data.PLATE_MIN_VOTES} kali`}
          value={data.PLATE_MIN_VOTES}
          min={1}
          max={5}
          step={1}
          hint="Makin banyak, makin yakin platnya benar — tapi kendaraan yang lewat terlalu cepat bisa tidak tercatat."
          onCommit={(v) => set({ PLATE_MIN_VOTES: v })}
        />

        <Row
          label="Batas waktu mengumpulkan bacaan"
          display={`${data.PLATE_VOTE_WINDOW_SECS} detik`}
          value={data.PLATE_VOTE_WINDOW_SECS}
          min={2}
          max={30}
          step={1}
          hint="Berapa lama sistem menunggu bacaan ulang yang sama sebelum menyerah. Perpanjang bila kendaraan berhenti sebentar."
          onCommit={(v) => set({ PLATE_VOTE_WINDOW_SECS: v })}
        />

        <Row
          label="Jeda sebelum plat yang sama dicatat lagi"
          display={`${data.PLATE_DEBOUNCE_SECS} detik`}
          value={data.PLATE_DEBOUNCE_SECS}
          min={5}
          max={300}
          step={5}
          hint="Mencegah satu kendaraan tercatat berkali-kali. Perpanjang bila kendaraan antre lama di depan kamera."
          onCommit={(v) => set({ PLATE_DEBOUNCE_SECS: v })}
        />

        <Row
          label="Satu kendaraan = satu catatan (gabung bacaan mirip)"
          display={`${data.PLATE_PASS_WINDOW_SECS} detik`}
          value={data.PLATE_PASS_WINDOW_SECS}
          min={3}
          max={60}
          step={1}
          hint="Dalam rentang ini, bacaan plat yang mirip (beda 1–2 huruf, mis. B7673TDA vs G7673TDA) dianggap kendaraan yang sama sehingga tidak tercatat berulang. Perpanjang bila satu truk masih tercatat 2–3 kali."
          onCommit={(v) => set({ PLATE_PASS_WINDOW_SECS: v })}
        />

        <div className="space-y-3 rounded-md border p-3">
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={data.STORE_UNCONFIRMED}
              onChange={(e) => set({ STORE_UNCONFIRMED: e.target.checked })}
            />
            <span>
              <span className="font-medium">Simpan bacaan yang belum yakin</span>
              <span className="block text-xs text-muted-foreground">
                Untuk pemantauan: bacaan satu kali tetap disimpan sebagai “belum terverifikasi”.
                Bacaan ini <b>tidak</b> akan membuka gerbang.
              </span>
            </span>
          </label>

          {data.STORE_UNCONFIRMED && (
            <Row
              label="Keyakinan minimal untuk bacaan ragu"
              display={`${Math.round(data.UNCONFIRMED_MIN_CONFIDENCE * 100)}%`}
              value={data.UNCONFIRMED_MIN_CONFIDENCE}
              min={0.5}
              max={0.99}
              step={0.01}
              hint="Hanya bacaan dengan keyakinan di atas angka ini yang disimpan."
              onCommit={(v) => set({ UNCONFIRMED_MIN_CONFIDENCE: v })}
            />
          )}
        </div>

        <label className="flex items-start gap-2 rounded-md border border-cyan-500/30 bg-cyan-500/5 p-3 text-sm">
          <input
            type="checkbox"
            className="mt-0.5 h-4 w-4"
            checked={data.SECOND_OPINION_ENABLED}
            onChange={(e) => set({ SECOND_OPINION_ENABLED: e.target.checked })}
          />
          <span>
            <span className="font-medium">Second opinion FastALPR setelah crop stabil</span>
            <span className="block text-xs text-muted-foreground">
              Rust tetap membaca setiap frame. FastALPR hanya dipanggil setelah event plat stabil,
              secara async dan maksimal 2 proses bersamaan. Hasilnya disimpan sebagai pembanding,
              tanpa memengaruhi gerbang atau webhook.
            </span>
          </span>
        </label>

        <label className="flex items-start gap-2 text-sm">
          <input
            type="checkbox"
            className="mt-0.5 h-4 w-4"
            checked={data.PLATE_REQUIRE_DIGITS}
            onChange={(e) => set({ PLATE_REQUIRE_DIGITS: e.target.checked })}
          />
          <span>
            <span className="font-medium">Wajib berbentuk plat Indonesia</span>
            <span className="block text-xs text-muted-foreground">
              Menolak hasil yang bukan pola plat (huruf–angka–huruf). Biarkan aktif; mematikan ini
              membuat tulisan papan/spanduk bisa tercatat sebagai plat.
            </span>
          </span>
        </label>

        {save.isError && (
          <div className="flex items-start gap-2 rounded-md border border-destructive/50 bg-destructive/10 p-3 text-xs text-destructive">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            <span>Gagal menyimpan: {(save.error as any)?.response?.data?.error ?? 'coba lagi'}</span>
          </div>
        )}
      </CardContent>
    </Card>
  );
}
