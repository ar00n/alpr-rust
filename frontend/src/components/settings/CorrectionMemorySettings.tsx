import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { BrainCircuit, Loader2, Trash2 } from 'lucide-react';

import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { getErrorMessage } from '@/src/main';

interface CorrectionRow {
  raw: string;
  corrected: string;
  hits: number;
  updated_at: string;
}

const QUERY_KEY = ['plate-corrections'];

/**
 * Kamus hasil belajar dari koreksi manusia di History: bacaan OCR yang pernah
 * dikoreksi (sama persis) otomatis dibetulkan pada bacaan berikutnya.
 *
 * Sengaja HANYA per plat utuh — tidak ada generalisasi per huruf (mis. L->U)
 * karena bisa mengubah plat lain yang sebenarnya benar.
 */
export default function CorrectionMemorySettings() {
  const queryClient = useQueryClient();
  const { data, isLoading } = useQuery({
    queryKey: QUERY_KEY,
    queryFn: () => AXIOS_INSTANCE.get<CorrectionRow[]>('/api/corrections').then((r) => r.data),
  });

  const removeOne = useMutation({
    mutationFn: (raw: string) =>
      AXIOS_INSTANCE.delete(`/api/corrections/${encodeURIComponent(raw)}`),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: QUERY_KEY }),
  });

  const clearAll = useMutation({
    mutationFn: () => AXIOS_INSTANCE.post('/api/corrections/clear'),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: QUERY_KEY }),
  });

  const rows = data ?? [];

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <BrainCircuit size={18} />
          Pembelajaran dari Koreksi
        </CardTitle>
        <CardDescription>
          Setiap kali Anda menekan <b>Koreksi</b> di History, pasangan “bacaan OCR salah → plat
          benar” disimpan di sini. Hanya berlaku bila bacaan yang <b>sama persis</b> muncul lagi —
          tidak ada generalisasi per huruf, jadi plat lain tidak ikut berubah. Hapus entri bila
          koreksinya keliru.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3">
        {isLoading ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="h-4 w-4 animate-spin" /> Memuat…
          </div>
        ) : rows.length === 0 ? (
          <p className="rounded-md border border-dashed p-3 text-sm text-muted-foreground">
            Belum ada koreksi yang dipelajari. Lakukan <b>Koreksi</b> pada salah satu hasil di tab
            History, nanti pasangannya muncul di sini.
          </p>
        ) : (
          <>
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
                      disabled={removeOne.isPending}
                      onClick={() => removeOne.mutate(row.raw)}
                      title="Hapus entri ini"
                    >
                      <Trash2 size={14} />
                    </Button>
                  </div>
                </div>
              ))}
            </div>
            <div className="flex items-center justify-between gap-2">
              <p className="text-xs text-muted-foreground">
                {rows.length} entri · {rows.reduce((a, r) => a + r.hits, 0)}× membetulkan bacaan
              </p>
              <Button
                variant="outline"
                size="sm"
                className="text-destructive"
                disabled={clearAll.isPending}
                onClick={() => {
                  if (window.confirm('Hapus semua entri pembelajaran dari koreksi?')) {
                    clearAll.mutate();
                  }
                }}
              >
                Hapus semua
              </Button>
            </div>
          </>
        )}
        {(removeOne.error || clearAll.error) && (
          <p className="text-xs text-destructive">
            {getErrorMessage(removeOne.error || clearAll.error)}
          </p>
        )}
      </CardContent>
    </Card>
  );
}
