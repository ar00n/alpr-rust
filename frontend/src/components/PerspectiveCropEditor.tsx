import { useState } from 'react';
import { Button } from '@/components/ui/button';

export type PerspectivePoint = [number, number];

export default function PerspectiveCropEditor({
  imageUrl,
  busy,
  onApply,
  onCancel,
}: {
  imageUrl: string;
  busy: boolean;
  onApply: (points: PerspectivePoint[]) => void;
  onCancel: () => void;
}) {
  const [points, setPoints] = useState<PerspectivePoint[]>([
    [5, 8],
    [95, 8],
    [95, 92],
    [5, 92],
  ]);
  const [dragging, setDragging] = useState<number | null>(null);

  const move = (event: React.PointerEvent<HTMLDivElement>) => {
    if (dragging === null) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const point: PerspectivePoint = [
      Math.max(0, Math.min(100, ((event.clientX - rect.left) / rect.width) * 100)),
      Math.max(0, Math.min(100, ((event.clientY - rect.top) / rect.height) * 100)),
    ];
    setPoints((previous) => previous.map((item, index) => (index === dragging ? point : item)));
  };

  return (
    <div className="space-y-2 rounded-lg border border-cyan-500/40 bg-cyan-500/5 p-2">
      <p className="text-[11px] text-muted-foreground">
        Geser 4 titik ke sudut plat: kiri atas, kanan atas, kanan bawah, kiri bawah.
      </p>
      <div
        className="relative mx-auto w-fit max-w-full touch-none select-none overflow-hidden rounded bg-slate-950"
        onPointerMove={move}
        onPointerUp={() => setDragging(null)}
        onPointerLeave={() => setDragging(null)}
      >
        <img src={imageUrl} alt="Atur sudut plat" className="block max-h-64 w-auto max-w-full" />
        <svg className="absolute inset-0 h-full w-full" viewBox="0 0 100 100" preserveAspectRatio="none">
          <polygon points={points.map(([x, y]) => `${x},${y}`).join(' ')} fill="rgba(34,211,238,.16)" stroke="#22d3ee" strokeWidth="0.8" />
          {points.map(([x, y], index) => (
            <circle
              key={index}
              cx={x}
              cy={y}
              r="2.4"
              fill="#f8fafc"
              stroke="#0891b2"
              strokeWidth="0.8"
              onPointerDown={(event) => {
                event.currentTarget.setPointerCapture(event.pointerId);
                setDragging(index);
              }}
            />
          ))}
        </svg>
      </div>
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" className="h-8 text-xs" onClick={onCancel} disabled={busy}>
          Batal
        </Button>
        <Button type="button" size="sm" className="h-8 text-xs" onClick={() => onApply(points)} disabled={busy}>
          {busy ? 'Memproses…' : 'Flatkan perspektif'}
        </Button>
      </div>
    </div>
  );
}
