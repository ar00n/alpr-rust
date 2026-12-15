import { useEffect, useRef, useState } from 'react';
import { Loader2, Crosshair, X } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { camerasApi } from '@/lib/cameras';

interface ExcludeZonesPickerProps {
  cameraId: number;
  /** "x1,y1,x2,y2;x1,y1,x2,y2" persen (0-100), '' = tanpa area dikecualikan */
  value: string;
  onChange: (zones: string) => void;
}

/** Area yang TIDAK perlu dipindai (jendela, rangka atap, spanduk, dll). */
export default function ExcludeZonesPicker({ cameraId, value, onChange }: ExcludeZonesPickerProps) {
  const [src, setSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [draft, setDraft] = useState<[number, number, number, number] | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const startRef = useRef<{ x: number; y: number } | null>(null);

  const loadFrame = () => {
    setLoading(true);
    setError(null);
    camerasApi
      .frame(cameraId)
      .then((blob) => {
        const url = URL.createObjectURL(blob);
        setSrc((old) => {
          if (old) URL.revokeObjectURL(old);
          return url;
        });
      })
      .catch(() => setError('Frame kamera belum tersedia (stream mati?)'))
      .finally(() => setLoading(false));
  };

  useEffect(() => {
    loadFrame();
    return () => {
      setSrc((old) => {
        if (old) URL.revokeObjectURL(old);
        return null;
      });
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cameraId]);

  const posPct = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = boxRef.current!.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / rect.width) * 100;
    const y = ((e.clientY - rect.top) / rect.height) * 100;
    return { x: Math.min(100, Math.max(0, x)), y: Math.min(100, Math.max(0, y)) };
  };

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!src) return;
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // pointer capture tidak selalu tersedia (mis. event sintetis) -> drag tetap jalan
    }
    const p = posPct(e);
    startRef.current = p;
    setDraft([p.x, p.y, p.x, p.y]);
  };

  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!startRef.current) return;
    const p = posPct(e);
    const s = startRef.current;
    setDraft([Math.min(s.x, p.x), Math.min(s.y, p.y), Math.max(s.x, p.x), Math.max(s.y, p.y)]);
  };

  const zones = value
    .split(';')
    .map((z) => z.trim())
    .filter(Boolean);

  const removeZone = (idx: number) => {
    onChange(zones.filter((_, i) => i !== idx).join(';'));
  };

  const onPointerUp = () => {
    if (!draft || !startRef.current) return;
    startRef.current = null;
    const [x1, y1, x2, y2] = draft.map((v) => Math.round(v));
    setDraft(null);
    if (x2 - x1 < 3 || y2 - y1 < 3) return; // klik kecil = abaikan
    onChange([...zones, `${x1},${y1},${x2},${y2}`].join(';'));
  };

  return (
    <div className="space-y-2">
      <div
        ref={boxRef}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        className="relative w-full overflow-hidden rounded-md border bg-slate-900 select-none touch-none"
        style={{ cursor: src ? 'crosshair' : 'default' }}
      >
        {src ? (
          <img src={src} alt="Frame kamera" className="block w-full" draggable={false} />
        ) : (
          <div className="flex aspect-video items-center justify-center gap-2 text-xs text-slate-400">
            {loading ? <Loader2 className="h-4 w-4 animate-spin" /> : <Crosshair className="h-4 w-4" />}
            {error ?? (loading ? 'Mengambil frame…' : 'Belum ada frame')}
          </div>
        )}

        {src &&
          zones.map((zone, i) => {
            const p = zone.split(',').map((v) => Number(v.trim()));
            if (p.length !== 4 || p.some((v) => Number.isNaN(v))) return null;
            return (
              <div
                key={`${zone}-${i}`}
                className="pointer-events-none absolute border-2 border-dashed border-red-400 bg-red-500/20"
                style={{
                  left: `${p[0]}%`,
                  top: `${p[1]}%`,
                  width: `${Math.max(0, p[2] - p[0])}%`,
                  height: `${Math.max(0, p[3] - p[1])}%`,
                }}
              >
                <span className="absolute left-0 top-0 rounded-br bg-red-500/80 px-1 text-[10px] font-medium text-white">
                  {i + 1}
                </span>
              </div>
            );
          })}

        {src && draft && (
          <div
            className="pointer-events-none absolute border-2 border-dashed border-red-400 bg-red-500/20"
            style={{
              left: `${draft[0]}%`,
              top: `${draft[1]}%`,
              width: `${Math.max(0, draft[2] - draft[0])}%`,
              height: `${Math.max(0, draft[3] - draft[1])}%`,
            }}
          />
        )}
        {src && (
          <span className="pointer-events-none absolute bottom-1 left-1 rounded bg-black/60 px-1.5 py-0.5 text-[10px] text-white">
            drag untuk menandai area yang diabaikan
          </span>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {zones.length > 0 ? (
          zones.map((zone, i) => (
            <span
              key={`${zone}-${i}`}
              className="inline-flex items-center gap-1 rounded bg-red-500/15 px-1.5 py-0.5 font-mono text-[11px] text-red-600 dark:text-red-400"
            >
              {zone}
              <button
                type="button"
                aria-label={`Hapus area ${i + 1}`}
                className="hover:text-red-900"
                onClick={() => removeZone(i)}
              >
                <X className="h-3 w-3" />
              </button>
            </span>
          ))
        ) : (
          <span className="text-xs text-muted-foreground">belum ada area dikecualikan</span>
        )}
        <Button type="button" variant="outline" size="sm" className="h-6 px-2 text-[11px]" onClick={loadFrame}>
          Ambil frame baru
        </Button>
        {zones.length > 0 && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-6 px-2 text-[11px]"
            onClick={() => onChange('')}
          >
            Hapus semua
          </Button>
        )}
      </div>
    </div>
  );
}
