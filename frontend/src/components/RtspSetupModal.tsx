import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Video, Loader2, AlertCircle, CheckCircle2 } from 'lucide-react';

import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription } from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { camerasApi, cameraKeys, useCameras } from '@/lib/cameras';
import { useAuthStore } from '@/src/store/useAuthStore';
import { getErrorMessage } from '@/src/main';

/**
 * Muncul untuk admin saat belum ada kamera sama sekali.
 * Penambahan/pengubahan kamera selanjutnya lewat tab Settings.
 */
export function RtspSetupModal() {
  const { isAuthenticated, isAdmin } = useAuthStore();
  const queryClient = useQueryClient();
  const { data: cameras, isLoading } = useCameras(isAuthenticated && isAdmin);
  const [isDismissed, setIsDismissed] = useState(false);

  const [name, setName] = useState('Kamera 1');
  const [rtspUrl, setRtspUrl] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  const createMutation = useMutation({
    mutationFn: camerasApi.create,
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: cameraKeys.list });
      setSuccess('Kamera ditambahkan, stream sedang dihubungkan.');
      setRtspUrl('');
    },
    onError: (err) => setError(getErrorMessage(err)),
  });

  if (!isAuthenticated || !isAdmin || isDismissed) return null;
  if (isLoading || (cameras && cameras.length > 0)) return null;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);

    if (!rtspUrl.trim()) {
      setError('RTSP URL wajib diisi');
      return;
    }
    if (!rtspUrl.startsWith('rtsp://') && !rtspUrl.startsWith('rtsps://')) {
      setError('URL harus diawali rtsp:// atau rtsps://');
      return;
    }

    createMutation.mutate({ name: name.trim() || 'Kamera 1', rtsp_url: rtspUrl.trim(), fps: 1, enabled: true });
  };

  return (
    <Dialog open onOpenChange={(open) => !open && setIsDismissed(true)}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Tambahkan Kamera Pertama</DialogTitle>
          <DialogDescription>
            Masukkan RTSP URL kamera ANPR. Koneksi diuji dulu sebelum disimpan.
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-4">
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

          <div className="space-y-2">
            <Label htmlFor="cameraName">Nama Kamera</Label>
            <Input
              id="cameraName"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Timbangan IN"
              autoComplete="off"
            />
          </div>

          <div className="space-y-2">
            <Label htmlFor="rtspUrl">RTSP Stream URL</Label>
            <Video className="absolute left-3 top-2.5 hidden h-4 w-4" />
            <Input
              id="rtspUrl"
              value={rtspUrl}
              onChange={(e) => {
                setError(null);
                setRtspUrl(e.target.value);
              }}
              placeholder="rtsp://192.168.1.100:554/stream"
              autoComplete="off"
            />
            <p className="text-xs text-muted-foreground">
              FPS default 1 per kamera — bisa diubah di Settings.
            </p>
          </div>

          <Button type="submit" className="w-full" disabled={createMutation.isPending}>
            {createMutation.isPending ? (
              <>
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                Menguji koneksi RTSP...
              </>
            ) : (
              'Simpan & Hubungkan'
            )}
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
