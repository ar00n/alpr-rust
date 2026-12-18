import { useEffect, useMemo, useState } from 'react';
import { Loader2, Check, X, PencilLine, RotateCcw, Bot, WandSparkles } from 'lucide-react';

import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { Input } from '@/components/ui/input';
import { useGetSnapshot } from '@/lib/rust_api/schema';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { getErrorMessage } from '@/src/main';
import { replaceCorrectionChar } from '@/lib/plate-correction-utils';
import PerspectiveCropEditor, { type PerspectivePoint } from './PerspectiveCropEditor';

export interface CorrectablePlate {
  id?: number | null;
  plate: string;
  confidence?: number;
  plate_raw?: string | null;
  raw_scores?: string | null;
  plate_crop?: string | null;
  snapshot_image?: string | null;
}

/** Split layout RI (prefix huruf, blok angka, suffix huruf) — sama dengan backend. */
function layoutOf(text: string): { p: number; d: number; s: number } | null {
  for (let p = 1; p <= 2; p++) {
    for (let d = 1; d <= 4; d++) {
      const s = text.length - p - d;
      if (s < 1 || s > 3) continue;
      let ok = true;
      for (let i = 0; i < text.length; i++) {
        const c = text[i];
        if (c === '?') continue;
        const isLetter = i < p || i >= p + d;
        if (!isLetter && i === p && c === '0') {
          ok = false; // angka tengah tidak boleh diawali 0
          break;
        }
        if (isLetter ? !/[A-Z]/.test(c) : !/[0-9]/.test(c)) {
          ok = false;
          break;
        }
      }
      if (ok) return { p, d, s };
    }
  }
  return null;
}

function formatSpaced(chars: string[]): { text: string; layout: ReturnType<typeof layoutOf> } {
  const joined = chars.join('');
  const layout = layoutOf(joined);
  if (!layout) return { text: joined, layout: null };
  const { p, d, s } = layout;
  return {
    text: `${joined.slice(0, p)} ${joined.slice(p, p + d)} ${joined.slice(p + d, p + d + s)}`,
    layout,
  };
}

/** Ambil skor per karakter dari raw_scores (selaras dengan plate_raw alfanumerik). */
function parseRawScores(plate: CorrectablePlate): number[] {
  let scores: number[] = [];
  try {
    const parsed = JSON.parse(plate.raw_scores ?? '[]');
    if (Array.isArray(parsed)) scores = parsed.map(Number);
  } catch {
    scores = [];
  }
  const rawChars = (plate.plate_raw ?? '')
    .split('')
    .filter((c) => /[A-Za-z0-9]/.test(c));
  if (rawChars.length !== scores.length) return [];
  const norm = plate.plate.split('');
  if (rawChars.length !== norm.length) return [];
  if (rawChars.some((c, i) => c.toUpperCase() !== norm[i])) return [];
  return scores;
}

export default function PlateCorrectDialog({
  plate,
  open,
  onOpenChange,
  onDone,
}: {
  plate: CorrectablePlate | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onDone?: () => void;
}) {
  const [chars, setChars] = useState<string[]>([]);
  const [busy, setBusy] = useState<'correct' | 'verify' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [secondOpinion, setSecondOpinion] = useState<{
    model: string;
    suggestions: { plate: string; raw: string; confidence: number }[];
  } | null>(null);
  const [secondOpinionLoading, setSecondOpinionLoading] = useState(false);
  const [secondOpinionError, setSecondOpinionError] = useState<string | null>(null);
  const [derivedImage, setDerivedImage] = useState<{ mode: 'gray' | 'rectify' | 'esrgan'; url: string } | null>(null);
  const [derivedBusy, setDerivedBusy] = useState<'gray' | 'rectify' | 'esrgan' | null>(null);
  const [manualEditor, setManualEditor] = useState(false);

  useEffect(() => {
    if (!open || !plate) return;
    const initial = (plate.plate || '')
      .toUpperCase()
      .replace(/[^A-Z0-9?]/g, '')
      .split('');
    setChars(initial);
    setError(null);
    setBusy(null);
    setDerivedBusy(null);
    setManualEditor(false);
    setDerivedImage((previous) => {
      if (previous) URL.revokeObjectURL(previous.url);
      return null;
    });
  }, [open, plate?.id, plate?.plate]);

  const generateDerivedImage = async (
    mode: 'gray' | 'rectify' | 'esrgan',
    points?: PerspectivePoint[],
  ) => {
    if (!plate?.id) return;
    setDerivedBusy(mode);
    setError(null);
    try {
      const result = await AXIOS_INSTANCE.post<{ filename: string }>(
        `/api/history/${plate.id}/enhance/${mode}`,
        { points: points?.length === 4 ? points : undefined },
      );
      const image = await AXIOS_INSTANCE.get<Blob>(
        `/api/snapshot/${encodeURIComponent(result.data.filename)}`,
        { responseType: 'blob' },
      );
      const url = URL.createObjectURL(image.data);
      setDerivedImage((previous) => {
        if (previous) URL.revokeObjectURL(previous.url);
        return { mode, url };
      });
    } catch (err) {
      setError(getErrorMessage(err) || 'Gagal membuat gambar bantuan');
    } finally {
      setDerivedBusy(null);
    }
  };

  useEffect(() => {
    if (!open || !plate?.id || !plate.plate_crop) {
      setSecondOpinion(null);
      setSecondOpinionError(null);
      return;
    }

    let cancelled = false;
    setSecondOpinion(null);
    setSecondOpinionError(null);
    setSecondOpinionLoading(true);
    AXIOS_INSTANCE.post<{
      model: string;
      suggestions: { plate: string; raw: string; confidence: number }[];
    }>(`/api/history/${plate.id}/second-opinion`)
      .then((response) => {
        if (!cancelled) setSecondOpinion(response.data);
      })
      .catch((err) => {
        if (!cancelled) setSecondOpinionError(getErrorMessage(err) || 'Saran model tidak tersedia');
      })
      .finally(() => {
        if (!cancelled) setSecondOpinionLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [open, plate?.id, plate?.plate_crop]);

  const snapshotName = plate?.plate_crop || plate?.snapshot_image || '';
  const { data: image, isLoading: imageLoading } = useGetSnapshot(snapshotName);
  const [imageUrl, setImageUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!image) {
      setImageUrl(null);
      return;
    }
    const url = URL.createObjectURL(image);
    setImageUrl(url);
    return () => URL.revokeObjectURL(url);
  }, [image]);

  const scores = useMemo(() => (plate ? parseRawScores(plate) : []), [plate]);
  const original = useMemo(
    () =>
      (plate?.plate ?? '')
        .toUpperCase()
        .replace(/[^A-Z0-9?]/g, '')
        .split(''),
    [plate],
  );

  const { text: spaced, layout } = useMemo(() => formatSpaced(chars), [chars]);
  const valid = Boolean(layout) && chars.some((c) => c !== '?');

  const setCharAt = (i: number, value: string) => {
    setChars((prev) => replaceCorrectionChar(prev, i, value));
  };

  const onTextChange = (value: string) => {
    setChars(value.toUpperCase().replace(/[^A-Z0-9?]/g, '').split(''));
  };

  const save = async (mode: 'correct' | 'verify') => {
    if (!plate?.id) return;
    setError(null);
    if (mode === 'correct' && !valid) {
      setError(
        "Plat harus berbentuk: 1–2 huruf + 1–4 angka + 1–3 huruf (boleh '?' untuk yang tidak yakin)",
      );
      return;
    }
    setBusy(mode);
    try {
      await AXIOS_INSTANCE.patch(`/api/history/${plate.id}/verify`, {
        correct: mode === 'verify',
        corrected_plate: mode === 'correct' ? spaced : null,
      });
      onDone?.();
      onOpenChange(false);
    } catch (err) {
      setError(getErrorMessage(err) || 'Gagal menyimpan koreksi');
    } finally {
      setBusy(null);
    }
  };

  const tileClass = (i: number) => {
    const edited = chars[i] !== original[i] || chars.length !== original.length;
    if (edited) return 'border-amber-500 bg-amber-500/10';
    const sc = scores[i];
    if (typeof sc === 'number' && sc < 0.7) return 'border-red-400/80 bg-red-500/10';
    if (typeof sc === 'number' && sc < 0.85) return 'border-orange-400/60 bg-orange-500/5';
    return 'border-border';
  };

  const tile = (i: number) => (
    <div key={`tile-${i}`} className="flex flex-col items-center gap-0.5">
      <Input
        value={chars[i] ?? ''}
        onChange={(e) => setCharAt(i, e.target.value)}
        maxLength={1}
        aria-label={`Karakter ke-${i + 1}`}
        title={
          typeof scores[i] === 'number'
            ? `OCR yakin ${(scores[i] * 100).toFixed(0)}%`
            : undefined
        }
        className={`h-12 w-9 px-0 text-center font-mono text-2xl font-bold uppercase ${tileClass(i)}`}
      />
      {typeof scores[i] === 'number' && (
        <span
          className={`text-[9px] leading-none ${
            scores[i] < 0.7 ? 'text-destructive' : 'text-muted-foreground'
          }`}
        >
          {(scores[i] * 100).toFixed(0)}%
        </span>
      )}
    </div>
  );

  const group = (from: number, to: number) => (
    <div className="flex items-end gap-1" key={`grp-${from}-${to}`}>
      {chars.slice(from, to).map((_, k) => tile(from + k))}
    </div>
  );

  const tiles = layout
    ? [
        group(0, layout.p),
        group(layout.p, layout.p + layout.d),
        group(layout.p + layout.d, chars.length),
      ]
    : [group(0, chars.length)];

  return (
    <Dialog open={open} onOpenChange={(v) => !busy && onOpenChange(v)}>
      <DialogContent className="sm:max-w-xl max-h-[92vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <PencilLine className="h-4 w-4" /> Koreksi plat
          </DialogTitle>
          <DialogDescription>
            Periksa gambar plat, betulkan per bagian (huruf kiri / angka tengah / huruf kanan).
            Setiap koreksi juga dipakai untuk belajar OCR berikutnya.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-3">
          <div className="space-y-2">
            <div className="flex min-h-24 items-center justify-center overflow-hidden rounded-lg border bg-slate-950 p-2">
              {imageUrl ? (
                <img
                  src={imageUrl}
                  alt="Crop plat asli"
                  className="max-h-44 w-auto max-w-full rounded object-contain"
                />
              ) : (
                <span className="text-xs text-slate-500">
                  {imageLoading || snapshotName ? 'Memuat gambar…' : 'Tidak ada gambar crop'}
                </span>
              )}
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 gap-1 text-xs"
                disabled={!plate?.id || derivedBusy !== null}
                onClick={() => generateDerivedImage('gray')}
              >
                {derivedBusy === 'gray' ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <WandSparkles className="h-3.5 w-3.5" />}
                Gray / bersihkan
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 gap-1 text-xs"
                disabled={!plate?.id || derivedBusy !== null}
                onClick={() => generateDerivedImage('esrgan')}
              >
                {derivedBusy === 'esrgan' ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <WandSparkles className="h-3.5 w-3.5" />}
                ESRGAN / perjelas
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 gap-1 text-xs"
                disabled={!plate?.id || derivedBusy !== null}
                onClick={() => generateDerivedImage('rectify')}
              >
                {derivedBusy === 'rectify' && !manualEditor ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <WandSparkles className="h-3.5 w-3.5" />}
                Otomatis flatkan
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 gap-1 text-xs"
                disabled={!plate?.id || derivedBusy !== null}
                onClick={() => setManualEditor(true)}
              >
                <WandSparkles className="h-3.5 w-3.5" />
                Atur 4 titik
              </Button>
            </div>
            {manualEditor && imageUrl && (
              <PerspectiveCropEditor
                imageUrl={imageUrl}
                busy={derivedBusy === 'rectify'}
                onCancel={() => setManualEditor(false)}
                onApply={(points) => {
                  generateDerivedImage('rectify', points).then(() => setManualEditor(false));
                }}
              />
            )}
            {derivedImage && (
              <div className="rounded-lg border border-cyan-500/30 bg-cyan-500/5 p-2">
                <p className="mb-1 text-[11px] text-muted-foreground">
                  Preview bantuan — gambar asli tetap di atas
                </p>
                <img
                  src={derivedImage.url}
                  alt={
                    derivedImage.mode === 'gray'
                      ? 'Crop gray bersih'
                      : derivedImage.mode === 'rectify'
                        ? 'Crop perspektif diluruskan'
                        : 'Crop ESRGAN'
                  }
                  className="max-h-52 w-auto max-w-full rounded object-contain"
                />
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <span>
              OCR:{' '}
              <span className="font-mono font-semibold text-foreground">
                {plate?.plate_raw || plate?.plate}
              </span>
            </span>
            {typeof plate?.confidence === 'number' && (
              <Badge variant="secondary" className="text-[10px]">
                yakin {(plate.confidence * 100).toFixed(0)}%
              </Badge>
            )}
            <span className="text-[11px]">huruf/angka merah = OCR kurang yakin</span>
          </div>

          <div className="rounded-lg border border-cyan-500/30 bg-cyan-500/5 p-3">
            <div className="flex items-center gap-2 text-xs font-semibold text-cyan-700 dark:text-cyan-300">
              <Bot className="h-4 w-4" /> Saran model lain (FastALPR)
            </div>
            {secondOpinionLoading ? (
              <p className="mt-2 flex items-center gap-2 text-xs text-muted-foreground">
                <Loader2 className="h-3.5 w-3.5 animate-spin" /> Memeriksa crop dengan model pembanding…
              </p>
            ) : secondOpinionError ? (
              <p className="mt-2 text-xs text-muted-foreground">{secondOpinionError}</p>
            ) : secondOpinion?.suggestions.length ? (
              <div className="mt-2 space-y-2">
                {secondOpinion.suggestions.slice(0, 2).map((suggestion, index) => (
                  <div key={`${suggestion.plate}-${index}`} className="flex flex-wrap items-center justify-between gap-2 rounded border bg-background/70 px-2 py-1.5">
                    <span className="font-mono text-sm font-bold">{suggestion.plate}</span>
                    <span className="text-[11px] text-muted-foreground">
                      {(suggestion.confidence * 100).toFixed(0)}%
                    </span>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-8 px-2 text-[11px]"
                      onClick={() => onTextChange(suggestion.plate)}
                    >
                      Gunakan saran
                    </Button>
                  </div>
                ))}
                <p className="text-[11px] text-muted-foreground">Saran tidak disimpan otomatis. Periksa kembali sebelum menyimpan.</p>
              </div>
            ) : (
              <p className="mt-2 text-xs text-muted-foreground">Model pembanding tidak menemukan plat.</p>
            )}
          </div>

          <div className="space-y-1.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-xs font-medium text-muted-foreground">Per bagian (klik & ubah)</p>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="h-8 gap-1 px-2 text-xs"
                onClick={() => setChars(original)}
                disabled={busy !== null}
                title="Kembalikan hasil OCR awal"
              >
                <RotateCcw className="h-3.5 w-3.5" /> Kembalikan OCR
              </Button>
            </div>
            <div className="flex flex-wrap items-end gap-3 rounded-lg border bg-muted/30 p-3">
              {chars.length === 0 ? (
                <span className="text-xs text-muted-foreground">(kosong)</span>
              ) : (
                tiles
              )}
            </div>
          </div>

          <div className="space-y-1.5">
            <p className="text-xs font-medium text-muted-foreground">
              Teks lengkap (bisa juga diketik / untuk menambah–menghapus karakter)
            </p>
            <Input
              value={chars.join('')}
              onChange={(e) => onTextChange(e.target.value)}
              placeholder="mis. B1234XYZ atau B299?SGW"
              className="font-mono uppercase"
              autoComplete="off"
              spellCheck={false}
            />
            <p className="text-[11px] text-muted-foreground">
              Mengosongkan kotak per bagian menjadi <code className="rounded bg-muted px-1">?</code> agar jumlah posisi tetap. Untuk menambah atau menghapus posisi, ubah Teks lengkap. Pakai <code className="rounded bg-muted px-1">?</code> untuk huruf/angka yang tidak
              yakin (mis. <span className="font-mono">L 809? UCE</span>). Koreksi berpola{' '}
              <code className="rounded bg-muted px-1">?</code> tetap disimpan &amp; dilindungi dari
              pembersihan, tetapi tidak dipakai untuk kamus belajar OCR / dataset latih.
            </p>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3">
            <div>
              <p className="text-[11px] text-muted-foreground">Hasil tersimpan sebagai</p>
              <p className="font-mono text-2xl font-bold tracking-wider">{spaced || '—'}</p>
            </div>
            {!valid && chars.length > 0 && (
              <p className="text-xs text-destructive">
                Harus berbentuk 1–2 huruf + 1–4 angka + 1–3 huruf (angka tengah tidak diawali
                0; boleh '?' untuk yang tidak yakin)
              </p>
            )}
          </div>

          {error && <p className="text-xs text-destructive">{error}</p>}
        </div>

        <DialogFooter className="gap-2">
          <Button
            type="button"
            variant="ghost"
            disabled={busy !== null}
            onClick={() => onOpenChange(false)}
          >
            Batal
          </Button>
          <Button
            type="button"
            variant="outline"
            className="gap-1 text-emerald-600"
            disabled={busy !== null}
            onClick={() => save('verify')}
            title="Plat OCR sudah benar, tidak perlu koreksi"
          >
            {busy === 'verify' ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <Check className="h-4 w-4" />
            )}
            Tandai Benar
          </Button>
          <Button
            type="button"
            className="gap-1"
            disabled={busy !== null || !valid}
            onClick={() => save('correct')}
          >
            {busy === 'correct' ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <X className="h-4 w-4" />
            )}
            Simpan Koreksi
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
