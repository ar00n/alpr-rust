import { useEffect, useRef, useState } from 'react';
import { Loader2, Crosshair } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { camerasApi } from '@/lib/cameras';

interface RoiPickerProps {
  cameraId: number;
  /** "x1,y1,x2,y2" persen (0-100), '' = seluruh frame */
  value: string;
  onChange: (roi: string) => void;
}

function parseRoi(value: string): [number, number, number, number] | null {
  const parts = value.split(',').map((v) => Number(v.trim()));
  if (parts.length !== 4 || parts.some((v) => Number.isNaN(v))) return null;
  return [parts[0], parts[1], parts[2], parts[3]];
}

/** Pilih area analisis dengan drag di frame kamera (pengganti ketik manual). */
export default function RoiPicker({ cameraId, value, onChange }: RoiPickerProps) {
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

  const onPointerUp = () => {
    if (!draft || !startRef.current) return;
    startRef.current = null;
    const [x1, y1, x2, y2] = draft.map((v) => Math.round(v));
    setDraft(null);
    if (x2 - x1 < 5 || y2 - y1 < 5) return; // klik kecil = abaikan
    onChange(`${x1},${y1},${x2},${y2}`);
  };

  const saved = parseRoi(value);
  const box = draft ?? saved;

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

        {src && box && (
          <div
            className="pointer-events-none absolute border-2 border-dashed border-emerald-400"
            style={{
              left: `${box[0]}%`,
              top: `${box[1]}%`,
              width: `${Math.max(0, box[2] - box[0])}%`,
              height: `${Math.max(0, box[3] - box[1])}%`,
            }}
          />
        )}
        {src && (
          <span className="pointer-events-none absolute bottom-1 left-1 rounded bg-black/60 px-1.5 py-0.5 text-[10px] text-white">
            drag untuk pilih area analisis
          </span>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-xs text-muted-foreground">
          {saved ? saved.join(', ') : 'seluruh frame'}
        </span>
        <Button type="button" variant="outline" size="sm" className="h-6 px-2 text-[11px]" onClick={loadFrame}>
          Ambil frame baru
        </Button>
        {saved && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-6 px-2 text-[11px]"
            onClick={() => onChange('')}
          >
            Reset (penuh)
          </Button>
        )}
      </div>
    </div>
  );
}
