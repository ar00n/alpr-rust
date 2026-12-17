import { useState, useEffect } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
import { Label } from '@/components/ui/label';
import { Slider } from '@/components/ui/slider';
import {
  useGetMinConfidence,
  useUpdateMinConfidence,
  getGetMinConfidenceQueryKey
} from '@/lib/rust_api/schema';

const getNumericValue = (val: number | readonly number[]): number => {
  return typeof val === 'number' ? val : val[0];
};

export default function EngineSettings() {
  const queryClient = useQueryClient();
  
  // Saklar trigger gerbang/webhook (darurat)
  const gateQuery = useQuery({
    queryKey: ['gate-enabled'],
    queryFn: () =>
      AXIOS_INSTANCE.get<{ gate_enabled: boolean }>('/api/settings/gate').then((r) => r.data),
  });
  const gateMutation = useMutation({
    mutationFn: (gate_enabled: boolean) =>
      AXIOS_INSTANCE.put('/api/settings/gate', { gate_enabled }).then((r) => r.data),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['gate-enabled'] }),
  });
  const gateEnabled = gateQuery.data?.gate_enabled ?? true;

  // Saklar webhook/notifikasi (terpisah dari gerbang)
  const webhookQuery = useQuery({
    queryKey: ['webhook-enabled'],
    queryFn: () =>
      AXIOS_INSTANCE.get<{ webhook_enabled: boolean }>('/api/settings/webhook').then((r) => r.data),
  });
  const webhookMutation = useMutation({
    mutationFn: (webhook_enabled: boolean) =>
      AXIOS_INSTANCE.put('/api/settings/webhook', { webhook_enabled }).then((r) => r.data),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['webhook-enabled'] }),
  });
  const webhookEnabled = webhookQuery.data?.webhook_enabled ?? true;

  // Saklar gambar turunan Real-ESRGAN (original tetap disimpan).
  const upscaleQuery = useQuery({
    queryKey: ['upscale-enabled'],
    queryFn: () =>
      AXIOS_INSTANCE.get<{ upscale_enabled: boolean }>('/api/settings/upscale').then((r) => r.data),
  });
  const upscaleMutation = useMutation({
    mutationFn: (upscale_enabled: boolean) =>
      AXIOS_INSTANCE.put('/api/settings/upscale', { upscale_enabled }).then((r) => r.data),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['upscale-enabled'] }),
  });
  const upscaleEnabled = upscaleQuery.data?.upscale_enabled ?? true;

  // Min Confidence State & Hooks
  const { data: confidenceData, isLoading: isLoadingConfidence } = useGetMinConfidence();
  const updateConfidenceMutation = useUpdateMinConfidence();
  const [minConfidence, setMinConfidence] = useState<number>(0.5);

  useEffect(() => {
    // Note: adjust 'min_confidence' if your generated API uses camelCase (e.g. 'minConfidence')
    if (confidenceData?.min_confidence !== undefined) {
      setMinConfidence(confidenceData.min_confidence);
    }
  }, [confidenceData?.min_confidence]);

  const handleConfidenceCommit = (val: number | readonly number[]) => {
    // Slider gives us 0-100, we convert it back to 0-1 for the API mutation
    const newConfidence = getNumericValue(val) / 100;
    updateConfidenceMutation.mutate(
      { data: { min_confidence: newConfidence } }, 
      {
        onSuccess: () => {
          queryClient.invalidateQueries({ queryKey: getGetMinConfidenceQueryKey() });
        },
      }
    );
  };

  return (
    <Card className="w-full min-w-full h-fit">
      <CardHeader>
        <CardTitle>Processing Engine</CardTitle>
        <CardDescription>Configure computational resources.</CardDescription>
      </CardHeader>
      <CardContent className="space-y-8">

        {/* Saklar webhook & gerbang (dipisah) */}
        <div className="space-y-3 rounded-md border p-3">
          <label className="flex items-start gap-2.5 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={webhookEnabled}
              disabled={webhookQuery.isLoading || webhookMutation.isPending}
              onChange={(e) => webhookMutation.mutate(e.target.checked)}
            />
            <span>
              <span className="font-medium">Kirim webhook / notifikasi</span>
              <span className="block text-xs text-muted-foreground">
                Untuk setiap plat yang terdeteksi, data dikirim ke aplikasi lain (aksi berjenis
                “webhook”). Tidak tergantung daftar izin.
              </span>
            </span>
          </label>

          <label className="flex items-start gap-2.5 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={gateEnabled}
              disabled={gateQuery.isLoading || gateMutation.isPending}
              onChange={(e) => gateMutation.mutate(e.target.checked)}
            />
            <span>
              <span className="font-medium">Buka gerbang otomatis</span>
              <span className="block text-xs text-muted-foreground">
                Hanya untuk plat yang ada di daftar izin, dan hanya aksi berjenis “gerbang”.
                Biarkan mati kalau belum dipakai.
              </span>
            </span>
          </label>

          <label className="flex items-start gap-2.5 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4"
              checked={upscaleEnabled}
              disabled={upscaleQuery.isLoading || upscaleMutation.isPending}
              onChange={(e) => upscaleMutation.mutate(e.target.checked)}
            />
            <span>
              <span className="font-medium">Simpan gambar enhanced (ESRGAN)</span>
              <span className="block text-xs text-muted-foreground">
                Membuat crop 4× untuk bantuan visual. Original dan crop asli tetap disimpan;
                enhanced bukan bukti asli.
              </span>
            </span>
          </label>
        </div>

        
        {/* Min Confidence Setting */}
        <div className="space-y-4">
          <div className="flex items-center justify-between">
            <Label>Minimum Confidence</Label>
            <span className="font-mono bg-slate-100 px-2 py-1 rounded text-sm">
              {isLoadingConfidence ? '...' : `${Math.round(minConfidence * 100)}%`}
            </span>
          </div>
          <Slider 
            value={[minConfidence * 100]} 
            onValueChange={(val) => setMinConfidence(getNumericValue(val) / 100)}
            onValueCommitted={handleConfidenceCommit}
            max={100} 
            min={0}
            step={1} 
            disabled={isLoadingConfidence || updateConfidenceMutation.isPending}
            className="w-full" 
          />
          <p className="text-xs text-muted-foreground">
            Higher confidence reduces false positives but might miss some harder-to-spot detections.
          </p>
        </div>

      </CardContent>
    </Card>
  );
}
