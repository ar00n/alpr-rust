import { useState, useRef } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Loader2, Save, Image as ImageIcon, Trash2, Palette } from 'lucide-react';

import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { brandingKeys, DEFAULT_BRANDING, useBranding, type Branding } from '@/lib/branding';

/** Judul, subjudul, dan logo yang tampil di header, halaman login, dan layar kios. */
export default function BrandingSettings() {
  const queryClient = useQueryClient();
  const { branding, isLoading } = useBranding();
  const fileRef = useRef<HTMLInputElement>(null);

  const [title, setTitle] = useState<string | null>(null);
  const [subtitle, setSubtitle] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const currentTitle = title ?? branding.title;
  const currentSubtitle = subtitle ?? branding.subtitle;

  const apply = (data: Branding) => {
    queryClient.setQueryData(brandingKeys.current, data);
  };

  const saveText = useMutation({
    mutationFn: (payload: { title: string; subtitle: string }) =>
      AXIOS_INSTANCE.put<Branding>('/api/settings/branding', payload).then((r) => r.data),
    onSuccess: (data) => {
      apply(data);
      setTitle(null);
      setSubtitle(null);
      setError(null);
      setMessage('Judul & subjudul disimpan.');
    },
    onError: (err: any) => {
      setMessage(null);
      setError(err?.response?.data?.error ?? 'Gagal menyimpan');
    },
  });

  const uploadLogo = useMutation({
    mutationFn: (file: File) =>
      AXIOS_INSTANCE.post<Branding>('/api/settings/branding/logo', file, {
        headers: { 'Content-Type': file.type },
      }).then((r) => r.data),
    onSuccess: (data) => {
      apply(data);
      setError(null);
      setMessage('Logo disimpan.');
    },
    onError: (err: any) => {
      setMessage(null);
      setError(err?.response?.data?.error ?? 'Gagal mengunggah logo');
    },
  });

  const removeLogo = useMutation({
    mutationFn: () =>
      AXIOS_INSTANCE.delete<Branding>('/api/settings/branding/logo').then((r) => r.data),
    onSuccess: (data) => {
      apply(data);
      setError(null);
      setMessage('Logo dihapus, kembali ke ikon bawaan.');
    },
  });

  const onPickFile = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (file) uploadLogo.mutate(file);
    e.target.value = '';
  };

  return (
    <Card className="w-full min-w-full h-fit">
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <Palette size={18} />
          Tampilan / Branding
        </CardTitle>
        <CardDescription>
          Judul, subjudul, dan logo untuk header dashboard, halaman login, dan layar kios.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-5">
        {error && (
          <div className="rounded-md border border-destructive/50 bg-destructive/10 p-3 text-xs text-destructive">
            {error}
          </div>
        )}
        {message && (
          <div className="rounded-md border border-emerald-500/50 bg-emerald-500/10 p-3 text-xs text-emerald-600 dark:text-emerald-400">
            {message}
          </div>
        )}

        <div className="space-y-3">
          <div className="space-y-1.5">
            <Label htmlFor="brandTitle">Judul</Label>
            <Input
              id="brandTitle"
              value={currentTitle}
              maxLength={60}
              disabled={isLoading}
              onChange={(e) => setTitle(e.target.value)}
              placeholder={DEFAULT_BRANDING.title}
            />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="brandSubtitle">Subjudul</Label>
            <Input
              id="brandSubtitle"
              value={currentSubtitle}
              maxLength={90}
              disabled={isLoading}
              onChange={(e) => setSubtitle(e.target.value)}
              placeholder={DEFAULT_BRANDING.subtitle}
            />
          </div>
          <Button
            type="button"
            className="gap-2"
            disabled={saveText.isPending || isLoading}
            onClick={() => saveText.mutate({ title: currentTitle, subtitle: currentSubtitle })}
          >
            {saveText.isPending ? <Loader2 className="h-4 w-4 animate-spin" /> : <Save size={16} />}
            Simpan judul
          </Button>
        </div>

        <div className="space-y-2 rounded-md border p-3">
          <p className="text-sm font-medium">Logo</p>
          <div className="flex items-center gap-3">
            <div className="flex h-12 w-12 items-center justify-center overflow-hidden rounded-lg border bg-muted/40">
              {branding.logo_url ? (
                <img src={branding.logo_url} alt="Logo" className="h-full w-full object-contain" />
              ) : (
                <ImageIcon className="h-5 w-5 text-muted-foreground" />
              )}
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-2"
                disabled={uploadLogo.isPending}
                onClick={() => fileRef.current?.click()}
              >
                {uploadLogo.isPending ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : (
                  <ImageIcon size={14} />
                )}
                Pilih gambar
              </Button>
              {branding.logo_url && (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="gap-2 text-destructive"
                  disabled={removeLogo.isPending}
                  onClick={() => removeLogo.mutate()}
                >
                  <Trash2 size={14} /> Hapus logo
                </Button>
              )}
            </div>
            <input
              ref={fileRef}
              type="file"
              accept="image/png,image/jpeg,image/webp"
              className="hidden"
              onChange={onPickFile}
            />
          </div>
          <p className="text-xs text-muted-foreground">
            PNG, JPEG, atau WebP, maksimal 512 KB. SVG tidak didukung (alasan keamanan). Tanpa
            logo, dashboard memakai ikon bawaan.
          </p>
        </div>
      </CardContent>
    </Card>
  );
}
