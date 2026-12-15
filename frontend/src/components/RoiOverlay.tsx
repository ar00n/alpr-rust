import { useMemo } from 'react';

/**
 * Overlay area kamera: ROI (hijau) + area dikecualikan (merah).
 * Area dikecualikan digambar sebagai SATU siluet gabungan (union) supaya
 * kotak/poligon yang berpotongan tidak menampilkan garis dalam.
 */
type Point = [number, number];

function parseZone(zone: string): Point[] | null {
  const parts = zone.split(',').map((v) => Number(v.trim()));
  if (parts.length !== 4 || parts.some((v) => Number.isNaN(v))) return null;
  const [x1, y1, x2, y2] = parts;
  if (x2 <= x1 || y2 <= y1) return null;
  return [
    [x1, y1],
    [x2, y1],
    [x2, y2],
    [x1, y2],
  ];
}

function parsePoly(spec: string): Point[] {
  const pts: Point[] = [];
  for (const pt of spec.split(';')) {
    const [x, y] = pt.split(',').map((v) => Number(v.trim()));
    if (Number.isNaN(x) || Number.isNaN(y)) continue;
    pts.push([x, y]);
  }
  return pts;
}

/** Arahkan semua bentuk ke CCW supaya fill-rule "nonzero" = union (bukan XOR). */
function ccw(pts: Point[]): Point[] {
  let area = 0;
  for (let i = 0; i < pts.length; i++) {
    const [x1, y1] = pts[i];
    const [x2, y2] = pts[(i + 1) % pts.length];
    area += x1 * y2 - x2 * y1;
  }
  return area < 0 ? [...pts].reverse() : pts;
}

function inside(x: number, y: number, pts: Point[]): boolean {
  let hit = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [xi, yi] = pts[i];
    const [xj, yj] = pts[j];
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/**
 * Garis tepi gabungan (union) dari beberapa bentuk, dihitung di grid 0.5%.
 * Hasilnya path SVG berisi segmen-segmen pendek di tepi luar saja.
 */
function unionOutline(shapes: Point[][]): string {
  if (shapes.length === 0) return '';
  const STEP = 0.5;
  const nx = Math.round(100 / STEP);
  const ny = nx;
  const mask = new Uint8Array(nx * ny);
  for (const pts of shapes) {
    const xs = pts.map((p) => p[0]);
    const ys = pts.map((p) => p[1]);
    const x0 = Math.max(0, Math.floor(Math.min(...xs) / STEP) - 1);
    const x1 = Math.min(nx - 1, Math.ceil(Math.max(...xs) / STEP) + 1);
    const y0 = Math.max(0, Math.floor(Math.min(...ys) / STEP) - 1);
    const y1 = Math.min(ny - 1, Math.ceil(Math.max(...ys) / STEP) + 1);
    for (let gy = y0; gy <= y1; gy++) {
      for (let gx = x0; gx <= x1; gx++) {
        if (mask[gy * nx + gx]) continue;
        const cx = (gx + 0.5) * STEP;
        const cy = (gy + 0.5) * STEP;
        if (inside(cx, cy, pts)) mask[gy * nx + gx] = 1;
      }
    }
  }
  const at = (gx: number, gy: number) =>
    gx >= 0 && gy >= 0 && gx < nx && gy < ny ? mask[gy * nx + gx] : 0;
  const seg: string[] = [];
  for (let gy = 0; gy < ny; gy++) {
    for (let gx = 0; gx < nx; gx++) {
      if (!mask[gy * nx + gx]) continue;
      const x0 = gx * STEP;
      const x1 = (gx + 1) * STEP;
      const y0 = gy * STEP;
      const y1 = (gy + 1) * STEP;
      if (!at(gx, gy - 1)) seg.push(`M${x0} ${y0}L${x1} ${y0}`);
      if (!at(gx, gy + 1)) seg.push(`M${x0} ${y1}L${x1} ${y1}`);
      if (!at(gx - 1, gy)) seg.push(`M${x0} ${y0}L${x0} ${y1}`);
      if (!at(gx + 1, gy)) seg.push(`M${x1} ${y0}L${x1} ${y1}`);
    }
  }
  return seg.join('');
}

export default function RoiOverlay({
  roi,
  excludeZones,
  excludePolygons,
}: {
  roi?: string | null;
  excludeZones?: string | null;
  excludePolygons?: string | null;
}) {
  const zones = (excludeZones ?? '')
    .split(';')
    .map((z) => z.trim())
    .map(parseZone)
    .filter((z): z is Point[] => z !== null);
  const polygons = (excludePolygons ?? '')
    .split('|')
    .map((p) => p.trim())
    .filter(Boolean)
    .map(parsePoly)
    .filter((p) => p.length >= 3);

  const key = `${excludeZones ?? ''}|${excludePolygons ?? ''}`;
  const { fillPath, outline, labelAt } = useMemo(() => {
    const shapes = [...zones, ...polygons].map(ccw);
    const fillPath = shapes
      .map(
        (pts) =>
          `M${pts.map(([x, y]) => `${x} ${y}`).join('L')}Z`,
      )
      .join('');
    const labelAt = shapes.length
      ? shapes
          .flat()
          .reduce(
            (acc, [x, y]) => [Math.min(acc[0], x), Math.min(acc[1], y)] as Point,
            [100, 100] as Point,
          )
      : null;
    return { fillPath, outline: unionOutline(shapes), labelAt };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return (
    <>
      {fillPath && (
        <svg
          className="pointer-events-none absolute inset-0 h-full w-full"
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
        >
          <title>Area dikecualikan: diabaikan detektor (tidak dipindai).</title>
          <path d={fillPath} fill="rgb(239,68,68)" fillOpacity={0.18} fillRule="nonzero" />
          <path
            d={outline}
            fill="none"
            stroke="rgb(248,113,113)"
            strokeOpacity={0.75}
            strokeWidth={2}
            vectorEffect="non-scaling-stroke"
            strokeDasharray="6 4"
          />
        </svg>
      )}
      {labelAt && (
        <span
          className="pointer-events-none absolute rounded bg-red-500/80 px-1 text-[10px] font-medium text-white"
          style={{ left: `${labelAt[0]}%`, top: `${labelAt[1]}%` }}
        >
          abaikan
        </span>
      )}
      {roi ? <RoiBox roi={roi} /> : null}
    </>
  );
}

function RoiBox({ roi }: { roi: string }) {
  const parts = roi.split(',').map((v) => Number(v.trim()));
  if (parts.length !== 4 || parts.some((v) => Number.isNaN(v))) return null;
  const [x1, y1, x2, y2] = parts;

  return (
    <div
      className="pointer-events-none absolute inset-0"
      title="ROI (Region of Interest): hanya area ini yang dianalisis detektor. Di luar kotak tidak dideteksi."
    >
      <div
        className="absolute border-2 border-dashed border-emerald-400/80"
        style={{
          left: `${x1}%`,
          top: `${y1}%`,
          width: `${Math.max(0, x2 - x1)}%`,
          height: `${Math.max(0, y2 - y1)}%`,
        }}
      />
      <span
        className="absolute rounded bg-emerald-500/80 px-1 text-[10px] font-medium text-black"
        style={{ left: `${x1}%`, top: `${Math.max(0, y1 - 4)}%` }}
      >
        ROI<span className="ml-1 font-normal opacity-80">· area analisis</span>
      </span>
    </div>
  );
}
