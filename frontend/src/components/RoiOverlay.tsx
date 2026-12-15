/**
 * Kotak ROI (Region of Interest): area yang benar-benar dianalisis detektor.
 * Dipakai di Live View dashboard dan opsional di halaman /display.
 */
function parseZone(zone: string): [number, number, number, number] | null {
  const parts = zone.split(',').map((v) => Number(v.trim()));
  if (parts.length !== 4 || parts.some((v) => Number.isNaN(v))) return null;
  return [parts[0], parts[1], parts[2], parts[3]];
}

export default function RoiOverlay({
  roi,
  excludeZones,
}: {
  roi?: string | null;
  excludeZones?: string | null;
}) {
  const zones = (excludeZones ?? '')
    .split(';')
    .map((z) => z.trim())
    .map(parseZone)
    .filter((z): z is [number, number, number, number] => z !== null);

  return (
    <>
      {zones.map(([x1, y1, x2, y2], i) => (
        <div
          key={`${x1}-${y1}-${i}`}
          className="pointer-events-none absolute inset-0"
          title="Area dikecualikan: diabaikan detektor (tidak dipindai)."
        >
          <div
            className="absolute border-2 border-dashed border-red-400/70 bg-red-500/15"
            style={{
              left: `${x1}%`,
              top: `${y1}%`,
              width: `${Math.max(0, x2 - x1)}%`,
              height: `${Math.max(0, y2 - y1)}%`,
            }}
          />
          <span
            className="absolute rounded bg-red-500/80 px-1 text-[10px] font-medium text-white"
            style={{ left: `${x1}%`, top: `${y1}%` }}
          >
            abaikan
          </span>
        </div>
      ))}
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
