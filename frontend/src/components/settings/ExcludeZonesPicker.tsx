import { useEffect, useRef, useState } from 'react';
import { Loader2, Crosshair, X } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { camerasApi } from '@/lib/cameras';

interface ExcludeZonesPickerProps {
  cameraId: number;
  /** Kotak: "x1,y1,x2,y2;..." persen (0-100), '' = tidak ada */
  rects: string;
  /** Poligon bebas: "x1,y1;x2,y2;x3,y3|..." persen (0-100) */
  polygons: string;
  onChangeRects: (rects: string) => void;
  onChangePolygons: (polygons: string) => void;
}

const splitList = (value: string) => value.split(';').map((z) => z.trim()).filter(Boolean);
const splitPolys = (value: string) => value.split('|').map((z) => z.trim()).filter(Boolean);

/** Area yang TIDAK perlu dipindai: kotak (drag) atau poligon bebas (klik titik). */
export default function ExcludeZonesPicker({
  cameraId,
  rects,
  polygons,
  onChangeRects,
  onChangePolygons,
}: ExcludeZonesPickerProps) {
  const [src, setSrc] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [mode, setMode] = useState<'rect' | 'poly'>('rect');
  const [draftRect, setDraftRect] = useState<[number, number, number, number] | null>(null);
  const [draftPoly, setDraftPoly] = useState<[number, number][]>([]);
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

  const rectsList = splitList(rects);
  const polysList = splitPolys(polygons);

  const finishPoly = (points: [number, number][]) => {
    if (points.length < 3) return;
    const spec = points.map(([x, y]) => `${Math.round(x)},${Math.round(y)}`).join(';');
    onChangePolygons([...polysList, spec].join('|'));
    setDraftPoly([]);
  };

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!src) return;
    const p = posPct(e);
    if (mode === 'poly') {
      // klik dekat titik pertama (>=3 titik) = tutup poligon
      if (
        draftPoly.length >= 3 &&
        Math.hypot(draftPoly[0][0] - p.x, draftPoly[0][1] - p.y) <= 3
      ) {
        finishPoly(draftPoly);
        return;
      }
      setDraftPoly((prev) => [...prev, [p.x, p.y]]);
      return;
    }
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // pointer capture tidak selalu tersedia (mis. event sintetis) -> drag tetap jalan
    }
    startRef.current = p;
    setDraftRect([p.x, p.y, p.x, p.y]);
  };

  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (mode !== 'rect' || !startRef.current) return;
    const p = posPct(e);
    const s = startRef.current;
    setDraftRect([Math.min(s.x, p.x), Math.min(s.y, p.y), Math.max(s.x, p.x), Math.max(s.y, p.y)]);
  };

  const onPointerUp = () => {
    if (mode !== 'rect' || !draftRect || !startRef.current) return;
    startRef.current = null;
    const [x1, y1, x2, y2] = draftRect.map((v) => Math.round(v));
    setDraftRect(null);
    if (x2 - x1 < 3 || y2 - y1 < 3) return; // klik kecil = abaikan
    onChangeRects([...rectsList, `${x1},${y1},${x2},${y2}`].join(';'));
  };

  const parsePoly = (spec: string): [number, number][] => {
    const pts: [number, number][] = [];
    for (const pt of spec.split(';')) {
      const [x, y] = pt.split(',').map((v) => Number(v.trim()));
      if (Number.isNaN(x) || Number.isNaN(y)) continue;
      pts.push([x, y]);
    }
    return pts;
  };

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-1.5">
        <Button
          type="button"
          variant={mode === 'rect' ? 'default' : 'outline'}
          size="sm"
          className="h-6 px-2 text-[11px]"
          onClick={() => setMode('rect')}
        >
          Kotak (drag)
        </Button>
        <Button
          type="button"
          variant={mode === 'poly' ? 'default' : 'outline'}
          size="sm"
          className="h-6 px-2 text-[11px]"
          onClick={() => setMode('poly')}
        >
          Poligon bebas (klik titik)
        </Button>
        {mode === 'poly' && draftPoly.length > 0 && (
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-6 px-2 text-[11px]"
              disabled={draftPoly.length < 3}
              onClick={() => finishPoly(draftPoly)}
            >
              Selesai ({draftPoly.length} titik)
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-6 px-2 text-[11px]"
              onClick={() => setDraftPoly([])}
            >
              Batal
            </Button>
          </>
        )}
      </div>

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

        {src && rectsList.map((zone, i) => {
          const p = zone.split(',').map((v) => Number(v.trim()));
          if (p.length !== 4 || p.some((v) => Number.isNaN(v))) return null;
          return (
            <div
              key={`rect-${zone}-${i}`}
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

        {src && (draftRect || polysList.length > 0 || draftPoly.length > 0) && (
          <svg
            className="pointer-events-none absolute inset-0 h-full w-full"
            viewBox="0 0 100 100"
            preserveAspectRatio="none"
          >
            {polysList.map((spec, i) => {
              const pts = parsePoly(spec);
              if (pts.length < 3) return null;
              return (
                <polygon
                  key={`poly-${i}`}
                  points={pts.map(([x, y]) => `${x},${y}`).join(' ')}
                  fill="rgba(239,68,68,0.22)"
                  stroke="rgb(248,113,113)"
                  strokeWidth={2}
                  vectorEffect="non-scaling-stroke"
                  strokeDasharray="6 4"
                />
              );
            })}
            {draftRect && (
              <rect
                x={draftRect[0]}
                y={draftRect[1]}
                width={Math.max(0, draftRect[2] - draftRect[0])}
                height={Math.max(0, draftRect[3] - draftRect[1])}
                fill="rgba(239,68,68,0.2)"
                stroke="rgb(248,113,113)"
                strokeWidth={2}
                vectorEffect="non-scaling-stroke"
                strokeDasharray="6 4"
              />
            )}
            {draftPoly.length > 0 && (
              <>
                <polyline
                  points={draftPoly.map(([x, y]) => `${x},${y}`).join(' ')}
                  fill="none"
                  stroke="rgb(248,113,113)"
                  strokeWidth={2}
                  vectorEffect="non-scaling-stroke"
                />
                {draftPoly.map(([x, y], i) => (
                  <circle
                    key={`pt-${i}`}
                    cx={x}
                    cy={y}
                    r={i === 0 && draftPoly.length >= 3 ? 1.6 : 1}
                    fill={i === 0 && draftPoly.length >= 3 ? 'rgb(250,204,21)' : 'rgb(248,113,113)'}
                  />
                ))}
              </>
            )}
          </svg>
        )}

        {src && (
          <span className="pointer-events-none absolute bottom-1 left-1 rounded bg-black/60 px-1.5 py-0.5 text-[10px] text-white">
            {mode === 'poly'
              ? dummyPolyHint(draftPoly.length)
              : 'drag untuk menandai area yang diabaikan'}
          </span>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {rectsList.length === 0 && polysList.length === 0 && (
          <span className="text-xs text-muted-foreground">belum ada area dikecualikan</span>
        )}
        {rectsList.map((zone, i) => (
          <span
            key={`chip-rect-${zone}-${i}`}
            className="inline-flex items-center gap-1 rounded bg-red-500/15 px-1.5 py-0.5 font-mono text-[11px] text-red-600 dark:text-red-400"
          >
            kotak {i + 1}: {zone}
            <button
              type="button"
              aria-label={`Hapus kotak ${i + 1}`}
              className="hover:text-red-900"
              onClick={() => onChangeRects(rectsList.filter((_, k) => k !== i).join(';'))}
            >
              <X className="h-3 w-3" />
            </button>
          </span>
        ))}
        {polysList.map((spec, i) => (
          <span
            key={`chip-poly-${spec}-${i}`}
            className="inline-flex items-center gap-1 rounded bg-red-500/15 px-1.5 py-0.5 text-[11px] text-red-600 dark:text-red-400"
          >
            poligon {i + 1} ({parsePoly(spec).length} titik)
            <button
              type="button"
              aria-label={`Hapus poligon ${i + 1}`}
              className="hover:text-red-900"
              onClick={() => onChangePolygons(polysList.filter((_, k) => k !== i).join('|'))}
            >
              <X className="h-3 w-3" />
            </button>
          </span>
        ))}
        <Button type="button" variant="outline" size="sm" className="h-6 px-2 text-[11px]" onClick={loadFrame}>
          Ambil frame baru
        </Button>
        {(rectsList.length > 0 || polysList.length > 0) && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-6 px-2 text-[11px]"
            onClick={() => {
              onChangeRects('');
              onChangePolygons('');
            }}
          >
            Hapus semua
          </Button>
        )}
      </div>
    </div>
  );
}

function dummyPolyHint(points: number): string {
  if (points === 0) return 'klik titik-titik sudut poligon (min 3)';
  if (points < 3) return `${points} titik — tambah ${3 - points} titik lagi`;
  return 'klik titik pertama (kuning) atau "Selesai" untuk menutup poligon';
}
