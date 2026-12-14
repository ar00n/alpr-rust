import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { MonitorPlay, Loader2, Copy, RefreshCw, Trash2 } from 'lucide-react';

import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';

const QUERY_KEY = ['display-key'];
const CONFIG_KEY = ['display-config'];

/** Key read-only untuk halaman kios /display (tanpa akun, tanpa expiry otomatis). */
export default function DisplayKeySettings() {
  const queryClient = useQueryClient();
  const [copied, setCopied] = useState(false);

  const { data, isLoading } = useQuery({
    queryKey: QUERY_KEY,
    queryFn: () =>
      AXIOS_INSTANCE.get<{ display_key: string | null }>('/api/settings/display-key').then(
        (r) => r.data,
      ),
  });

  const rotate = useMutation({
    mutationFn: () =>
      AXIOS_INSTANCE.post<{ display_key: string }>('/api/settings/display-key').then((r) => r.data),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: QUERY_KEY }),
  });

  const revoke = useMutation({
    mutationFn: () => AXIOS_INSTANCE.delete('/api/settings/display-key').then((r) => r.data),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: QUERY_KEY }),
  });

  const { data: config } = useQuery({
    queryKey: CONFIG_KEY,
    queryFn: () =>
      AXIOS_INSTANCE.get<{ zoom: boolean; show_roi: boolean }>('/api/display-config').then(
        (r) => r.data,
      ),
  });

  const saveConfig = useMutation({
    mutationFn: (payload: { zoom: boolean; show_roi: boolean }) =>
      AXIOS_INSTANCE.put('/api/settings/display-config', payload).then((r) => r.data),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: CONFIG_KEY }),
  });

  const key = data?.display_key ?? null;
  const url = key ? `${window.location.origin}/display?key=${key}` : '';

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  return (
    <Card className="w-full min-w-full h-fit">
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <MonitorPlay size={18} />
          Display (Kios)
        </CardTitle>
        <CardDescription>
          Key read-only untuk layar di lokasi: hanya bisa melihat kamera, plat, dan video — tidak
          bisa mengubah apa pun.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3">
        {isLoading ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="h-4 w-4 animate-spin" /> Memuat…
          </div>
        ) : key ? (
          <>
            <code className="block break-all rounded bg-muted px-2 py-1.5 text-xs">{url}</code>
            <div className="flex flex-wrap gap-2">
              <Button type="button" variant="outline" size="sm" className="gap-2" onClick={copy}>
                <Copy size={14} />
                {copied ? 'Tersalin' : 'Copy URL'}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-2"
                disabled={rotate.isPending}
                onClick={() => rotate.mutate()}
              >
                <RefreshCw size={14} /> Rotate (key lama mati)
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-2 text-destructive"
                disabled={revoke.isPending}
                onClick={() => revoke.mutate()}
              >
                <Trash2 size={14} /> Cabut
              </Button>
            </div>
          </>
        ) : (
          <Button type="button" className="gap-2" disabled={rotate.isPending} onClick={() => rotate.mutate()}>
            {rotate.isPending ? <Loader2 className="h-4 w-4 animate-spin" /> : <MonitorPlay size={16} />}
            Buat display key
          </Button>
        )}
        <div className="space-y-2 rounded-md border p-3">
          <p className="text-sm font-medium">Mode tampilan</p>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={Boolean(config?.zoom)}
              disabled={!config || saveConfig.isPending}
              onChange={(e) => saveConfig.mutate({ zoom: e.target.checked, show_roi: Boolean(config?.show_roi) })}
            />
            <span>
              <span className="font-medium">Zoom ke area ROI</span>
              <span className="block text-xs text-muted-foreground">
                Layar menampilkan area ROI saja (diperbesar). Tanpa ini, seluruh frame ditampilkan.
              </span>
            </span>
          </label>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={Boolean(config?.show_roi)}
              disabled={!config || saveConfig.isPending}
              onChange={(e) => saveConfig.mutate({ zoom: Boolean(config?.zoom), show_roi: e.target.checked })}
            />
            <span>
              <span className="font-medium">Tampilkan kotak ROI</span>
              <span className="block text-xs text-muted-foreground">
                Garis putus-putus area analisis di atas video (tidak berguna saat zoom aktif).
              </span>
            </span>
          </label>
        </div>

        <p className="text-xs text-muted-foreground">
          Key ini tidak punya masa berlaku otomatis — cabut/rotate kalau layar dipindah atau
          perangkatnya hilang.
        </p>
      </CardContent>
    </Card>
  );
}
