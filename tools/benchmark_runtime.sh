#!/usr/bin/env bash
set -euo pipefail

HEALTH_URL="${HEALTH_URL:-http://localhost:8888/api/health}"
DURATION_SECS="${DURATION_SECS:-60}"
INTERVAL_SECS="${INTERVAL_SECS:-5}"

usage() {
  cat <<'EOF'
Usage: DURATION_SECS=60 INTERVAL_SECS=5 ./tools/benchmark_runtime.sh

Environment:
  HEALTH_URL      health endpoint (default: http://localhost:8888/api/health)
  DURATION_SECS   sampling duration, in seconds (default: 60)
  INTERVAL_SECS   delay between samples (default: 5)
EOF
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  usage
  exit 0
fi

[[ "$DURATION_SECS" =~ ^[0-9]+$ && "$DURATION_SECS" -ge 1 ]] || {
  echo "DURATION_SECS harus bilangan bulat >= 1" >&2
  exit 2
}
[[ "$INTERVAL_SECS" =~ ^[0-9]+$ && "$INTERVAL_SECS" -ge 1 ]] || {
  echo "INTERVAL_SECS harus bilangan bulat >= 1" >&2
  exit 2
}

work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

samples=$(( (DURATION_SECS + INTERVAL_SECS - 1) / INTERVAL_SECS ))
if (( samples < 1 )); then samples=1; fi

printf 'Benchmark runtime ALPR: %s\n' "$HEALTH_URL"
printf 'Durasi target: %ss | interval: %ss | sampel: %s\n' "$DURATION_SECS" "$INTERVAL_SECS" "$samples"
printf '%-8s %-8s %-8s %-8s %-8s %-8s\n' 'sample' 'healthy' 'degraded' 'drop%' 'queue95' 'infer95'

for ((i = 1; i <= samples; i++)); do
  response="$work_dir/$i.json"
  if ! curl --fail --silent --show-error --connect-timeout 5 --max-time 10 "$HEALTH_URL" -o "$response"; then
    echo "Gagal mengambil health sample #$i" >&2
    exit 1
  fi

  python - "$response" "$i" <<'PY'
import json
import sys

path, sample = sys.argv[1:]
with open(path, encoding="utf-8") as f:
    data = json.load(f)

cameras = data.get("cameras", {})
detail = cameras.get("detail", [])
metrics = data.get("metrics", {}).get("per_camera", {})
healthy = sum(1 for c in detail if c.get("status") == "healthy")
degraded = sum(1 for c in detail if c.get("status") != "healthy")
drops = [float(c.get("drop_pct", 0) or 0) for c in detail]
queue = []
infer = []
for item in metrics.values():
    queue.append(float(item.get("queue_latency_ms", {}).get("p95", 0) or 0))
    infer.append(float(item.get("latency_ms", {}).get("p95", 0) or 0))

def maximum(values):
    return max(values) if values else 0

print(f"{sample:<8} {healthy:<8} {degraded:<8} {maximum(drops):<8.2f} {maximum(queue):<8.0f} {maximum(infer):<8.0f}")
PY

  if (( i < samples )); then
    sleep "$INTERVAL_SECS"
  fi
done

python - "$work_dir" "$samples" <<'PY'
import json
import sys
from pathlib import Path

root = Path(sys.argv[1])
samples = int(sys.argv[2])
last = json.loads((root / f"{samples}.json").read_text(encoding="utf-8"))
detail = last.get("cameras", {}).get("detail", [])
metrics = last.get("metrics", {}).get("per_camera", {})

print("\nRingkasan terakhir:")
for camera in detail:
    cid = str(camera.get("id"))
    item = metrics.get(cid, {})
    queue = item.get("queue_latency_ms", {})
    infer = item.get("latency_ms", {})
    print(
        f"- {camera.get('name', cid)}: {camera.get('status', 'unknown')}, "
        f"FPS {item.get('fps_actual', 0)}, drop {camera.get('drop_pct', 0)}%, "
        f"queue p95 {queue.get('p95', 0)} ms, infer p95 {infer.get('p95', 0)} ms"
    )

if not detail:
    raise SystemExit("Tidak ada kamera pada health response")
if any(c.get("status") != "healthy" for c in detail):
    raise SystemExit("Ada kamera tidak healthy")
PY
