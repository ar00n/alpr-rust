import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { BrainCircuit, Loader2, Trash2 } from 'lucide-react';

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { getErrorMessage } from '@/src/main';

interface CorrectionRow {
  raw: string;
  corrected: string;
  hits: number;
  updated_at: string;
}

interface CharCorrectionRow {
  pos_class: string; // 'letter' | 'digit'
  raw_char: string;
  correct_char: string;
  hits: number;
  total: number;
  active: boolean;
}

const PLATE_KEY = ['plate-corrections'];
const CHAR_KEY = ['char-corrections'];

/**
 * Kamus hasil belajar dari koreksi manusia di History:
 * 1) per plat (bacaan sama persis -> plat benar)
 * 2) per karakter (mis. huruf H sering sebenarnya W) — aktif setelah >= 3 koreksi
 *    dan dominan >= 80%.
 */
export default function CorrectionMemorySettings() {
  const queryClient = useQueryClient();

  const { data: plates, isLoading } = useQuery({
    queryKey: PLATE_KEY,
    queryFn: () => AXIOS_INSTANCE.get<CorrectionRow[]>('/api/corrections').then((r) => r.data),
  });
  const { data: chars, isLoading: isLoadingChars } = useQuery({
    queryKey: CHAR_KEY,
    queryFn: () =>
      AXIOS_INSTANCE.get<CharCorrectionRow[]>('/api/corrections/chars').then((r) => r.data),
  });

  const invalidate = () => {
    queryClient.invalidateQueries({ queryKey: PLATE_KEY });
    queryClient.invalidateQueries({ queryKey: CHAR_KEY });
  };

  const removePlate = useMutation({
    mutationFn: (raw: string) =>
      AXIOS_INSTANCE.delete(`/api/corrections/${encodeURIComponent(raw)}`),
    onSuccess: invalidate,
  });

  const removeChar = useMutation({
    mutationFn: (row: CharCorrectionRow) =>
      AXIOS_INSTANCE.delete(
        `/api/corrections/chars/${encodeURIComponent(row.pos_class)}/${encodeURIComponent(
          row.raw_char,
        )}/${encodeURIComponent(row.correct_char)}`,
      ),
    onSuccess: invalidate,
  });

  const clearAll = useMutation({
    mutationFn: () => AXIOS_INSTANCE.post('/api/corrections/clear'),
    onSuccess: invalidate,
  });

  const rows = plates ?? [];
  const charRows = chars ?? [];
  const activeChars = charRows.filter((r) => r.active).length;

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <BrainCircuit size={18} />
          Pembelajaran dari Koreksi
        </CardTitle>
        <CardDescription>
          Setiap kali Anda menekan <b>Koreksi</b> di History, sistem belajar dari kesalahan OCR:
          (1) <b>per plat</b> — bacaan yang sama persis berikutnya langsung dibetulkan;
          (2) <b>per karakter</b> — huruf/angka yang sering salah di posisi yang sama (mis. huruf{' '}
          <code>H</code> sebenarnya <code>W</code>) otomatis dipakai setelah terbukti ≥3× dan
          dominan (≥80%). Hapus entri bila koreksinya keliru.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-5">
        {/* --- per karakter --- */}
        <div className="space-y-2">
          <p className="text-sm font-medium">
            Per karakter{' '}
            <span className="text-xs font-normal text-muted-foreground">
              ({activeChars} aktif, {charRows.length - activeChars} kandidat)
            </span>
          </p>
          {isLoadingChars ? (
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" /> Memuat…
            </div>
          ) : charRows.length === 0 ? (
            <p className="rounded-md border border-dashed p-3 text-xs text-muted-foreground">
              Belum ada pembelajaran karakter. Koreksi beberapa plat di History (mis. ubah{' '}
              <code>L 8556 BCE</code> menjadi <code>L 8556 UCE</code>) — pasangan huruf/angka akan
              terakumulasi di sini.
            </p>
          ) : (
            <div className="space-y-1.5">
              {charRows.map((row) => (
                <div
                  key={`${row.pos_class}-${row.raw_char}-${row.correct_char}`}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2 text-sm"
                >
                  <div className="flex items-center gap-2">
                    <span className="rounded bg-muted px-1.5 py-0.5 text-[10px] uppercase text-muted-foreground">
                      {row.pos_class === 'letter' ? 'huruf' : 'angka'}
                    </span>
                    <span className="font-mono text-base font-semibold">{row.raw_char}</span>
                    <span className="text-muted-foreground">→</span>
                    <span className="font-mono text-base font-semibold">{row.correct_char}</span>
                    <Badge
                      variant="outline"
                      className={`border-transparent text-[10px] ${
                        row.active
                          ? 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400'
                          : 'bg-amber-500/15 text-amber-600 dark:text-amber-400'
                      }`}
                    >
                      {row.active ? 'aktif' : 'kandidat'}
                    </Badge>
                  </div>
                  <div className="flex items-center gap-3 text-xs text-muted-foreground">
                    <span title="Jumlah koreksi yang mendukung pasangan ini">
                      {row.hits}/{row.total} koreksi
                    </span>
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2 text-destructive"
                      disabled={removeChar.isPending}
                      onClick={() => removeChar.mutate(row)}
                      title="Hapus aturan ini"
                    >
                      <Trash2 size={14} />
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* --- per plat --- */}
        <div className="space-y-2">
          <p className="text-sm font-medium">
            Per plat (sama persis){' '}
            <span className="text-xs font-normal text-muted-foreground">({rows.length} entri)</span>
          </p>
          {isLoading ? (
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" /> Memuat…
            </div>
          ) : rows.length === 0 ? (
            <p className="rounded-md border border-dashed p-3 text-xs text-muted-foreground">
              Belum ada entri per plat.
            </p>
          ) : (
            <div className="space-y-1.5">
              {rows.map((row) => (
                <div
                  key={row.raw}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2 text-sm"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="font-mono text-muted-foreground line-through">{row.raw}</span>
                    <span className="text-muted-foreground">→</span>
                    <span className="font-mono font-semibold">{row.corrected}</span>
                  </div>
                  <div className="flex items-center gap-3 text-xs text-muted-foreground">
                    <span title="Berapa kali koreksi ini dipakai">{row.hits}× dipakai</span>
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2 text-destructive"
                      disabled={removePlate.isPending}
                      onClick={() => removePlate.mutate(row.raw)}
                      title="Hapus entri ini"
                    >
                      <Trash2 size={14} />
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {(rows.length > 0 || charRows.length > 0) && (
          <div className="flex items-center justify-end">
            <Button
              variant="outline"
              size="sm"
              className="text-destructive"
              disabled={clearAll.isPending}
              onClick={() => {
                if (window.confirm('Hapus semua pembelajaran dari koreksi (plat & karakter)?')) {
                  clearAll.mutate();
                }
              }}
            >
              Hapus semua
            </Button>
          </div>
        )}

        {(removePlate.error || removeChar.error || clearAll.error) && (
          <p className="text-xs text-destructive">
            {getErrorMessage(removePlate.error || removeChar.error || clearAll.error)}
          </p>
        )}
      </CardContent>
    </Card>
  );
}
