/**
 * Kotak ROI (Region of Interest): area yang benar-benar dianalisis detektor.
 * Dipakai di Live View dashboard dan opsional di halaman /display.
 */
export default function RoiOverlay({ roi }: { roi: string }) {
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
