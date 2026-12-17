import { useState, useEffect } from 'react';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Button } from '@/components/ui/button';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { Badge } from '@/components/ui/badge';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import {
  Archive,
  Search,
  Loader2,
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  RotateCw,
  AlertCircle,
} from 'lucide-react';
import type { PlateRead } from '@/lib/rust_api/schema';
import { useGetSnapshot } from '@/lib/rust_api/schema';
import { useCameras } from '@/lib/cameras';
import PlateCorrectDialog from './PlateCorrectDialog';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { Check, X, Download, CheckCircle2, XCircle } from 'lucide-react';

type PlateReadWithCamera = PlateRead & {
  camera_id?: number | null;
  plate_raw?: string | null;
  plate_crop?: string | null;
  plate_crop_enhanced?: string | null;
  is_correct?: boolean | null;
  corrected_plate?: string | null;
  verification_status?: string | null;
  raw_scores?: string | null;
};

/** Tampilkan teks OCR mentah; karakter dengan probabilitas rendah ditandai merah. */
function RawText({ raw, scoresJson }: { raw: string; scoresJson?: string | null }) {
  let scores: number[] = [];
  try {
    const parsed = JSON.parse(scoresJson ?? '[]');
    if (Array.isArray(parsed)) scores = parsed.map(Number);
  } catch {
    scores = [];
  }

  return (
    <span className="block font-sans text-[10px] font-normal text-muted-foreground">
      raw:{' '}
      {raw.split('').map((char, i) => {
        const score = scores[i];
        const doubtful = typeof score === 'number' && score < 0.7;
        return (
          <span
            key={`${char}-${i}`}
            className={doubtful ? 'font-semibold text-destructive' : undefined}
            title={typeof score === 'number' ? `${(score * 100).toFixed(0)}%` : undefined}
          >
            {char}
          </span>
        );
      })}
    </span>
  );
}

async function verifyPlate(id: number, correct: boolean, corrected?: string) {
  await AXIOS_INSTANCE.patch(`/api/history/${id}/verify`, {
    correct,
    corrected_plate: corrected ?? null,
  });
}

function useSnapshot(snapshotImage: string) {
  const { data: image, isLoading } = useGetSnapshot(snapshotImage);
  return { image, isLoading };
}

function VerifyCell({
  plate,
  onDone,
}: {
  plate: PlateReadWithCamera;
  onDone?: () => void;
}) {
  const verified = plate.is_correct !== null && plate.is_correct !== undefined;
  const [busy, setBusy] = useState(false);
  const [correctOpen, setCorrectOpen] = useState(false);

  if (verified || plate.verification_status?.toUpperCase() === 'UNVERIFIABLE') {
    return (
      <div className="flex flex-wrap items-center gap-2">
        <span
          className={`flex items-center gap-1.5 text-xs font-medium ${
            plate.verification_status?.toUpperCase() === 'UNVERIFIABLE'
              ? 'text-muted-foreground'
              : plate.is_correct
                ? 'text-emerald-600 dark:text-emerald-400'
                : 'text-destructive'
          }`}
          title={plate.corrected_plate ? `Seharusnya: ${plate.corrected_plate}` : undefined}
        >
          {plate.verification_status?.toUpperCase() === 'UNVERIFIABLE' ? (
            <Archive size={14} />
          ) : plate.is_correct ? (
            <CheckCircle2 size={14} />
          ) : (
            <XCircle size={14} />
          )}
          {plate.verification_status?.toUpperCase() === 'UNVERIFIABLE'
            ? 'Tidak dapat diverifikasi'
            : plate.is_correct
              ? 'benar'
              : plate.corrected_plate ?? 'salah'}
        </span>
        <Button
          variant="outline"
          size="sm"
          className="h-8 px-2 text-[11px]"
          onClick={() => setCorrectOpen(true)}
        >
          Koreksi ulang
        </Button>
        <PlateCorrectDialog
          plate={plate}
          open={correctOpen}
          onOpenChange={setCorrectOpen}
          onDone={onDone}
        />
      </div>
    );
  }

  const markCorrect = async () => {
    setBusy(true);
    try {
      await verifyPlate(plate.id as number, true);
      onDone?.();
    } finally {
      setBusy(false);
    }
  };

  const markUnverifiable = async () => {
    setBusy(true);
    try {
      await AXIOS_INSTANCE.patch(`/api/history/${plate.id}/verify`, {
        correct: false,
        corrected_plate: null,
        verification_status: 'unverifiable',
      });
      onDone?.();
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="flex items-center gap-1">
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1 px-2 text-[11px] text-emerald-600"
          disabled={busy}
          onClick={markCorrect}
        >
          <Check size={12} /> Benar
        </Button>
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1 px-2 text-[11px] text-destructive"
          disabled={busy}
          onClick={() => setCorrectOpen(true)}
        >
          <X size={12} /> Koreksi
        </Button>
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1 px-2 text-[11px] text-muted-foreground"
          disabled={busy}
          onClick={markUnverifiable}
          title="Simpan, tetapi keluarkan dari daftar yang menunggu verifikasi"
        >
          <Archive size={12} /> Tidak dapat diverifikasi
        </Button>
      </div>
      <PlateCorrectDialog
        plate={plate}
        open={correctOpen}
        onOpenChange={setCorrectOpen}
        onDone={onDone}
      />
    </>
  );
}

function SnapshotImage({ snapshotImage }: { snapshotImage?: string | null }) {
  const { image, isLoading } = useSnapshot(snapshotImage ?? '');
  const [imageUrl, setImageUrl] = useState<string | null>(null);
  const [previewOpen, setPreviewOpen] = useState(false);

  useEffect(() => {
    if (!image) {
      setImageUrl(null);
      return;
    }

    const url = URL.createObjectURL(image);
    setImageUrl(url);

    return () => {
      URL.revokeObjectURL(url);
    };
  }, [image]);

  const placeholderClasses =
    'h-16 w-24 sm:h-20 sm:w-36 bg-slate-100 rounded border flex items-center justify-center text-xs text-slate-400 shrink-0';

  if (!snapshotImage) {
    return <div className={placeholderClasses}>No Image</div>;
  }

  if (isLoading) {
    return (
      <div className={placeholderClasses}>
        <Loader2 className="h-4 w-4 animate-spin text-slate-400" />
      </div>
    );
  }

  if (!imageUrl) {
    return <div className={placeholderClasses}>No Image</div>;
  }

  return (
    <>
      <button
        type="button"
        className="group relative block h-16 w-24 shrink-0 overflow-hidden rounded border shadow-sm outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 sm:h-20 sm:w-36"
        onClick={(e) => {
          e.stopPropagation();
          setPreviewOpen(true);
        }}
        aria-label="Perbesar foto kendaraan"
      >
        <img
          src={imageUrl}
          alt="Car snapshot"
          className="h-full w-full object-cover transition-transform duration-200 group-hover:scale-[1.03] group-focus-visible:scale-[1.03]"
        />
        <span className="pointer-events-none absolute inset-x-1 bottom-1 rounded bg-black/65 px-1.5 py-0.5 text-[10px] font-medium text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
          Perbesar
        </span>
      </button>

      <Dialog open={previewOpen} onOpenChange={setPreviewOpen}>
        <DialogContent className="max-h-[calc(100vh-2rem)] max-w-[calc(100%-1rem)] gap-2 overflow-hidden border-white/10 bg-black/95 p-2 text-white sm:max-w-5xl sm:p-3">
          <DialogHeader className="sr-only">
            <DialogTitle>Foto kendaraan</DialogTitle>
            <DialogDescription>Pratinjau foto kendaraan dari History.</DialogDescription>
          </DialogHeader>
          <div className="flex max-h-[calc(100vh-5rem)] min-h-24 items-center justify-center overflow-hidden rounded-lg bg-black/40">
            <img
              src={imageUrl}
              alt="Foto kendaraan diperbesar"
              className="max-h-[calc(100vh-5rem)] w-full object-contain"
            />
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}

interface HistoryProps {
  cameraFilter?: string;
  onCameraFilterChange?: (value: string) => void;
  statusFilter?: string;
  onStatusFilterChange?: (value: string) => void;
  maxConfidence?: string;
  onMaxConfidenceChange?: (value: string) => void;
  dateFrom?: string;
  dateTo?: string;
  onDateFromChange?: (value: string) => void;
  onDateToChange?: (value: string) => void;
  plates: PlateRead[];
  page: number;
  totalPages: number;
  total: number;
  perPage: number;
  search: string;
  onSearchChange: (newSearch: string) => void;
  onPageChange: (newPage: number) => void;
  isLoading?: boolean;
  isError?: boolean;
  onReload?: () => void;
}

export default function History({
  cameraFilter = '',
  onCameraFilterChange,
  statusFilter = '',
  onStatusFilterChange,
  maxConfidence = '',
  onMaxConfidenceChange,
  dateFrom = '',
  dateTo = '',
  onDateFromChange,
  onDateToChange,
  plates,
  page,
  totalPages,
  total,
  perPage,
  search,
  onSearchChange,
  onPageChange,
  isLoading = false,
  isError = false,
  onReload,
}: HistoryProps) {
  const [searchInput, setSearchInput] = useState(search);
  const [zipBusy, setZipBusy] = useState(false);
  const [zipError, setZipError] = useState<string | null>(null);

  const exportZip = async () => {
    setZipBusy(true);
    setZipError(null);
    try {
      const params = new URLSearchParams();
      if (cameraFilter) params.set('camera_id', cameraFilter);
      if (dateFrom) params.set('from', dateFrom);
      if (dateTo) params.set('to', dateTo);
      if (search) params.set('plate', search);
      if (statusFilter) params.set('status', statusFilter);
      if (maxConfidence !== '' && !Number.isNaN(Number(maxConfidence))) {
        params.set('max_confidence', String(Number(maxConfidence) / 100));
      }
      const token = localStorage.getItem('token');
      const r = await fetch(`/api/history/dataset-zip?${params.toString()}`, {
        headers: token ? { Authorization: `Bearer ${token}` } : {},
      });
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      const blob = await r.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'plate-dataset.zip';
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setZipError(e instanceof Error ? e.message : 'Gagal export ZIP');
    } finally {
      setZipBusy(false);
    }
  };
  const { data: cameras } = useCameras();
  const cameraName = (cameraId?: number | null) =>
    cameras?.find((c) => c.id === cameraId)?.name ?? '-';

  useEffect(() => {
    const timer = setTimeout(() => {
      if (searchInput !== search) {
        onSearchChange(searchInput);
      }
    }, 300);

    return () => clearTimeout(timer);
  }, [searchInput, search, onSearchChange]);

  const showingStart = total === 0 ? 0 : (page - 1) * perPage + 1;
  const showingEnd = Math.min(page * perPage, total);

  return (
    <Card>
      <CardHeader className="flex flex-col sm:flex-row sm:items-center justify-between gap-4 pb-6 space-y-0">
        <CardTitle>Scan History</CardTitle>
        <div className="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:flex-wrap sm:items-center sm:justify-end">
          <Button
            variant="outline"
            size="sm"
            className="gap-2"
            onClick={() => {
              const token = localStorage.getItem('token');
              fetch('/api/history/dataset', {
                headers: token ? { Authorization: `Bearer ${token}` } : {},
              })
                .then((r) => r.blob())
                .then((blob) => {
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement('a');
                  a.href = url;
                  a.download = 'plate-dataset.csv';
                  a.click();
                  URL.revokeObjectURL(url);
                });
            }}
          >
            <Download className="h-4 w-4" />
            Export CSV
          </Button>
          <Button
            variant="outline"
            size="sm"
            className="gap-2"
            disabled={zipBusy}
            onClick={exportZip}
            title="ZIP: CSV + semua gambar crop, mengikuti filter yang aktif"
          >
            {zipBusy ? <Loader2 className="h-4 w-4 animate-spin" /> : <Download className="h-4 w-4" />}
            Export ZIP (CSV+gambar)
          </Button>
          <select
            value={cameraFilter}
            onChange={(e) => onCameraFilterChange?.(e.target.value)}
            className="h-9 rounded-md border border-input bg-transparent px-2 text-sm"
          >
            <option value="">Semua kamera</option>
            {(cameras ?? []).map((c) => (
              <option key={c.id} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </select>
          <select
            value={statusFilter}
            onChange={(e) => onStatusFilterChange?.(e.target.value)}
            className="h-9 rounded-md border border-input bg-transparent px-2 text-sm"
            title="Filter status verifikasi"
          >
            <option value="">Semua status</option>
            <option value="unverified">Belum diverifikasi</option>
            <option value="verified">Sudah benar</option>
            <option value="corrected">Sudah dikoreksi</option>
            <option value="uncertain">Masih ragu (?)</option>
            <option value="unverifiable">Tidak dapat diverifikasi</option>
          </select>
          <div className="relative">
            <Input
              type="number"
              min={0}
              max={100}
              step={5}
              value={maxConfidence}
              onChange={(e) => onMaxConfidenceChange?.(e.target.value)}
              placeholder="Conf < %"
              className="h-9 w-32"
              title="Tampilkan yang confidence-nya di bawah angka ini (%)"
            />
            <span className="pointer-events-none absolute right-2 top-2.5 text-xs text-muted-foreground">
              %
            </span>
          </div>
          <Input
            type="date"
            value={dateFrom}
            onChange={(e) => onDateFromChange?.(e.target.value)}
            className="w-full sm:w-36"
            title="Dari tanggal"
          />
          <Input
            type="date"
            value={dateTo}
            onChange={(e) => onDateToChange?.(e.target.value)}
            className="w-full sm:w-36"
            title="Sampai tanggal"
          />
          <div className="relative w-full sm:w-56">
          <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-muted-foreground" />
          <Input
            placeholder="Search license plate..."
            className="pl-9"
            value={searchInput}
            onChange={(e) => setSearchInput(e.target.value)}
          />
          </div>
        </div>
      </CardHeader>
      <CardContent className="space-y-4">
        {zipError && <p className="text-xs text-destructive">Export ZIP gagal: {zipError}</p>}
        {/* Mobile View: Stacked List */}
        <div className="space-y-3 md:hidden">
          {isError ? (
            <div className="text-center p-6 border rounded-lg text-muted-foreground">
              <div className="flex flex-col items-center justify-center gap-2">
                <div className="flex items-center gap-2 text-destructive font-medium">
                  <AlertCircle className="h-5 w-5" />
                  <span>Failed to load history data.</span>
                </div>
                {onReload && (
                  <Button variant="outline" size="sm" onClick={() => onReload()} className="gap-2 mt-1">
                    <RotateCw className="h-4 w-4" />
                    Reload
                  </Button>
                )}
              </div>
            </div>
          ) : isLoading ? (
            <div className="text-center p-6 border rounded-lg text-muted-foreground flex items-center justify-center gap-2">
              <Loader2 className="h-4 w-4 animate-spin text-primary" />
              Loading page data...
            </div>
          ) : plates.length > 0 ? (
            plates.map((p) => (
              <div key={p.id} className="flex flex-col items-stretch gap-3 rounded-lg border bg-card p-3 shadow-sm sm:flex-row sm:items-center">
                <SnapshotImage
                  snapshotImage={
                    (p as PlateReadWithCamera).plate_crop_enhanced ??
                    (p as PlateReadWithCamera).plate_crop ??
                    p.snapshot_image
                  }
                />
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex items-start justify-between gap-2">
                    <span className="truncate font-mono text-base font-bold">{p.plate}</span>
                    <Badge variant={p.confidence >= 0.9 ? 'default' : 'secondary'} className="shrink-0 text-xs">
                      {(p.confidence * 100).toFixed(1)}%
                    </Badge>
                  </div>
                  <p className="text-xs text-muted-foreground">
                    {(p as PlateReadWithCamera).camera_id
                      ? `${cameraName((p as PlateReadWithCamera).camera_id)} · `
                      : ''}
                    {new Date(p.timestamp).toLocaleString()}
                  </p>
                  <div className="pt-1">
                    <VerifyCell plate={p as PlateReadWithCamera} onDone={onReload} />
                  </div>
                </div>
              </div>
            ))
          ) : (
            <div className="text-center p-6 border rounded-lg text-muted-foreground text-sm">
              No results found.
            </div>
          )}
        </div>

        {/* Desktop View: Table */}
        <div className="hidden md:block rounded-md border overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Snapshot</TableHead>
                <TableHead>Plate Number</TableHead>
                <TableHead>Camera</TableHead>
                <TableHead>Confidence</TableHead>
                <TableHead>Timestamp</TableHead>
                <TableHead>Verifikasi</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {isError ? (
                <TableRow>
                  <TableCell colSpan={6} className="text-center h-32 text-muted-foreground">
                    <div className="flex flex-col items-center justify-center gap-2">
                      <div className="flex items-center gap-2 text-destructive font-medium">
                        <AlertCircle className="h-5 w-5" />
                        <span>Failed to load history data.</span>
                      </div>
                      {onReload && (
                        <Button variant="outline" size="sm" onClick={() => onReload()} className="gap-2 mt-1">
                          <RotateCw className="h-4 w-4" />
                          Reload
                        </Button>
                      )}
                    </div>
                  </TableCell>
                </TableRow>
              ) : isLoading ? (
                <TableRow>
                  <TableCell colSpan={6} className="text-center h-24 text-muted-foreground">
                    <div className="flex items-center justify-center gap-2">
                      <Loader2 className="h-4 w-4 animate-spin text-primary" />
                      Loading page data...
                    </div>
                  </TableCell>
                </TableRow>
              ) : plates.length > 0 ? (
                plates.map((p) => (
                  <TableRow key={p.id}>
                    <TableCell>
                      <SnapshotImage
                   snapshotImage={
                     (p as PlateReadWithCamera).plate_crop_enhanced ??
                     (p as PlateReadWithCamera).plate_crop ??
                     p.snapshot_image
                  }
                />
                    </TableCell>
                    <TableCell
                      className="font-mono text-lg font-bold"
                      title={
                        (p as PlateReadWithCamera).plate_raw &&
                        (p as PlateReadWithCamera).plate_raw !== p.plate
                          ? `OCR mentah: ${(p as PlateReadWithCamera).plate_raw}`
                          : undefined
                      }
                    >
                      {p.plate}
                      {(p as PlateReadWithCamera).plate_raw &&
                        (p as PlateReadWithCamera).plate_raw !== p.plate && (
                          <RawText
                            raw={(p as PlateReadWithCamera).plate_raw as string}
                            scoresJson={(p as PlateReadWithCamera).raw_scores}
                          />
                        )}
                    </TableCell>
                    <TableCell className="text-muted-foreground">
                      {cameraName((p as PlateReadWithCamera).camera_id)}
                    </TableCell>
                    <TableCell>
                      <Badge variant={p.confidence >= 0.9 ? 'default' : 'secondary'}>
                        {(p.confidence * 100).toFixed(1)}%
                      </Badge>
                    </TableCell>
                    <TableCell className="text-muted-foreground">
                      {new Date(p.timestamp).toLocaleString()}
                    </TableCell>
                    <TableCell>
                      <VerifyCell plate={p as PlateReadWithCamera} onDone={onReload} />
                    </TableCell>
                  </TableRow>
                ))
              ) : (
                <TableRow>
                  <TableCell colSpan={6} className="text-center h-24 text-muted-foreground">
                    No results found.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </div>

        {/* Pagination Controls */}
        <div className="flex flex-col sm:flex-row items-center justify-between gap-3 pt-2">
          <div className="text-xs sm:text-sm text-muted-foreground text-center sm:text-left">
            Showing {showingStart} to {showingEnd} of {total} entries
          </div>
          <div className="flex items-center space-x-1 sm:space-x-2">
            <Button
              variant="outline"
              size="sm"
              className="h-8 w-8 p-0 sm:h-9 sm:w-auto sm:px-3"
              onClick={() => onPageChange(1)}
              disabled={page <= 1 || isLoading || isError}
              title="First Page"
            >
              <ChevronsLeft className="h-4 w-4" />
            </Button>
            <Button
              variant="outline"
              size="sm"
              className="h-8 w-8 p-0 sm:h-9 sm:w-auto sm:px-3"
              onClick={() => onPageChange(page - 1)}
              disabled={page <= 1 || isLoading || isError}
              title="Previous Page"
            >
              <ChevronLeft className="h-4 w-4" />
            </Button>
            <span className="text-xs sm:text-sm font-medium px-1 sm:px-2 whitespace-nowrap">
              Page {page} of {totalPages || 1}
            </span>
            <Button
              variant="outline"
              size="sm"
              className="h-8 w-8 p-0 sm:h-9 sm:w-auto sm:px-3"
              onClick={() => onPageChange(page + 1)}
              disabled={page >= totalPages || isLoading || isError}
              title="Next Page"
            >
              <ChevronRight className="h-4 w-4" />
            </Button>
            <Button
              variant="outline"
              size="sm"
              className="h-8 w-8 p-0 sm:h-9 sm:w-auto sm:px-3"
              onClick={() => onPageChange(totalPages)}
              disabled={page >= totalPages || isLoading || isError}
              title="Last Page"
            >
              <ChevronsRight className="h-4 w-4" />
            </Button>
          </div>
        </div>
      </CardContent>
    </Card>
  );
}
