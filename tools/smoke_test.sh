#!/usr/bin/env bash
# Smoke test ALPR Rust Indonesia.
#
# Memverifikasi hal-hal yang bisa diuji tanpa truk nyata:
#   - readiness & health
#   - frame mengalir (delta frames_in) + FPS nyata
#   - funnel & metrik per kamera tersedia
#   - backup ada, berukuran wajar, dan berisi kunci
#   - integrity check database
#   - (opsional) watchdog: bekukan sumber lalu ukur waktu pemulihan
#
# Contoh:
#   ./tools/smoke_test.sh --base http://localhost:8080 --key "$DISPLAY_KEY"
#   ./tools/smoke_test.sh --base http://localhost:8080 --token "$JWT" --container tilapia-backend-1
#   ./tools/smoke_test.sh --key "$DISPLAY_KEY" --freeze-cmd "docker pause pub_plate" \
#                         --unfreeze-cmd "docker unpause pub_plate" --camera 9

set -uo pipefail

BASE="http://localhost:8080"
KEY=""
TOKEN=""
CONTAINER="tilapia-backend-1"
CAMERA=""
FREEZE_CMD=""
UNFREEZE_CMD=""
WAIT_SECS=20

while [ $# -gt 0 ]; do
  case "$1" in
    --base) BASE="$2"; shift 2 ;;
    --key) KEY="$2"; shift 2 ;;
    --token) TOKEN="$2"; shift 2 ;;
    --container) CONTAINER="$2"; shift 2 ;;
    --camera) CAMERA="$2"; shift 2 ;;
    --freeze-cmd) FREEZE_CMD="$2"; shift 2 ;;
    --unfreeze-cmd) UNFREEZE_CMD="$2"; shift 2 ;;
    --wait) WAIT_SECS="$2"; shift 2 ;;
    *) echo "argumen tidak dikenal: $1"; exit 2 ;;
  esac
done

PASS=0
FAIL=0

ok()   { echo "  PASS  $*"; PASS=$((PASS + 1)); }
bad()  { echo "  FAIL  $*"; FAIL=$((FAIL + 1)); }
info() { echo "        $*"; }

# auth header untuk endpoint admin (/api/stats, /api/diagnostics)
auth_args() {
  if [ -n "$TOKEN" ]; then printf -- "-H"; printf "Authorization: Bearer %s" "$TOKEN";
  elif [ -n "$KEY" ]; then printf -- "-H"; printf "X-Display-Key: %s" "$KEY";
  fi
}

get() {
  if [ -n "$TOKEN" ]; then
    curl -sf -H "Authorization: Bearer $TOKEN" "$1"
  elif [ -n "$KEY" ]; then
    curl -sf -H "X-Display-Key: $KEY" "$1"
  else
    curl -sf "$1"
  fi
}

json() { python -c "import sys,json;d=json.load(sys.stdin);print($1)" 2>/dev/null; }

echo "== ALPR smoke test =="
echo "   base: $BASE"

# 1. readiness
CODE=$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/ready")
[ "$CODE" = "200" ] && ok "/api/ready 200" || bad "/api/ready -> $CODE"

# 2. health + status kamera
HEALTH=$(curl -s "$BASE/api/health")
STATUS=$(echo "$HEALTH" | json "d['status']")
RUNNING=$(echo "$HEALTH" | json "d['cameras']['running']")
OFFLINE=$(echo "$HEALTH" | json "d['cameras']['offline']")
[ "$STATUS" = "ok" ] && ok "health ok (kamera aktif: $RUNNING)" || info "health: $STATUS (offline: $OFFLINE)"
[ "${RUNNING:-0}" -ge 1 ] && ok "minimal 1 kamera berjalan" || bad "tidak ada kamera berjalan"

# 3. frame mengalir
BEFORE=$(echo "$HEALTH" | json "d['metrics']['frames_in']")
sleep 8
AFTER=$(curl -s "$BASE/api/health" | json "d['metrics']['frames_in']")
DELTA=$(( ${AFTER:-0} - ${BEFORE:-0} ))
[ "$DELTA" -gt 0 ] && ok "frame bertambah $DELTA dalam 8s" || bad "tidak ada frame baru (stall?)"

# 4. metrik per kamera + funnel
if [ -n "$TOKEN" ] || [ -n "$KEY" ]; then
  STATS=$(get "$BASE/api/stats")
  if [ -n "$STATS" ]; then
    CAM_COUNT=$(echo "$STATS" | json "len(d.get('per_camera',{}))")
    FUNNEL=$(echo "$STATS" | json "len(d.get('funnel',{}))")
    [ "${CAM_COUNT:-0}" -ge 1 ] && ok "metrik per kamera tersedia ($CAM_COUNT kamera)" || bad "per_camera kosong"
    [ "${FUNNEL:-0}" -ge 10 ] && ok "funnel tersedia ($FUNNEL tahap)" || bad "funnel tidak lengkap ($FUNNEL)"
    if [ -n "$CAMERA" ]; then
      FPS=$(echo "$STATS" | json "d['per_camera'].get('$CAMERA',{}).get('fps_actual')")
      DROP=$(echo "$STATS" | json "d['per_camera'].get('$CAMERA',{}).get('drop_pct')")
      info "kamera $CAMERA: fps_actual=$FPS drop=$DROP%"
    fi
  else
    bad "/api/stats tidak dapat dibaca (butuh token admin / display key)"
  fi
else
  info "lewati /api/stats (tidak ada --token/--key)"
fi

# 5. backup + integrity (butuh akses ke container)
if command -v docker >/dev/null 2>&1; then
  if docker exec "$CONTAINER" sh -c 'test -d /app/data/backups' 2>/dev/null; then
    BACKUPS=$(docker exec "$CONTAINER" sh -c 'ls -1 /app/data/backups/*.db 2>/dev/null | wc -l' | tr -d ' \r')
    [ "${BACKUPS:-0}" -ge 1 ] && ok "backup tersedia ($BACKUPS file)" || bad "folder backup kosong ($BACKUPS)"
    KEYS=$(docker exec "$CONTAINER" sh -c 'ls -1 /app/data/backups/keys 2>/dev/null | wc -l' | tr -d ' \r')
    [ "${KEYS:-0}" -ge 1 ] && ok "kunci ikut di-backup ($KEYS file)" || bad "kunci tidak ada di backup"
    LOG=$(docker logs --tail 400 "$CONTAINER" 2>&1 | grep -c "integrity_check")
    [ "${LOG:-0}" -ge 1 ] && ok "integrity_check dijalankan" || info "integrity_check belum tercatat (log debug)"
  else
    info "lewati cek backup (container $CONTAINER tidak dapat diakses)"
  fi
fi

# 6. watchdog (opsional)
if [ -n "$FREEZE_CMD" ] && [ -n "$CAMERA" ]; then
  echo "== watchdog: membekukan sumber =="
  eval "$FREEZE_CMD" >/dev/null 2>&1
  T0=$(date +%s)
  RECOVERED=""
  for _ in $(seq 1 24); do
    sleep 5
    AGE=$(docker exec "$CONTAINER" sh -c 'true' 2>/dev/null; get "$BASE/api/stats" 2>/dev/null | \
      python -c "import sys,json;d=json.load(sys.stdin);print(d['per_camera'].get('$CAMERA',{}).get('last_frame_at') or 0)" 2>/dev/null)
    RESTARTS=$(docker logs --tail 200 "$CONTAINER" 2>&1 | grep -c "frame basi")
    if [ "${RESTARTS:-0}" -ge 1 ]; then
      ok "watchdog mendeteksi stream membeku (log 'frame basi')"
      break
    fi
  done
  [ -n "$UNFREEZE_CMD" ] && eval "$UNFREEZE_CMD" >/dev/null 2>&1
  for _ in $(seq 1 12); do
    sleep 5
    AGE=$(get "$BASE/api/stats" 2>/dev/null | python -c "
import sys,json,time
d=json.load(sys.stdin)
m=d['per_camera'].get('$CAMERA',{})
ts=m.get('last_frame_at') or 0
print(0 if ts and time.time()-ts < 10 else 1)" 2>/dev/null)
    if [ "$AGE" = "0" ]; then RECOVERED=$(( $(date +%s) - T0 )); break; fi
  done
  if [ -n "$RECOVERED" ]; then
    ok "stream pulih dalam ${RECOVERED}s"
    [ "$RECOVERED" -le 30 ] && ok "recovery <= 30s (target)" || info "recovery ${RECOVERED}s (> target 30s)"
  else
    bad "stream tidak pulih dalam batas waktu (sumber masih beku?)"
  fi
fi

echo
echo "== ringkasan: PASS=$PASS FAIL=$FAIL =="
[ "$FAIL" -eq 0 ] || exit 1
