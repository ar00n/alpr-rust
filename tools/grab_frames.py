#!/usr/bin/env python3
"""Perekam frame ber-motion-detection untuk uji ALPR.

Menonton stream MJPEG dashboard, dan hanya menyimpan frame saat ada gerakan
(truk lewat / berhenti). Hasilnya folder JPEG yang bisa langsung diumpankan ke
tools/probe_plate.py — tidak perlu menunggui monitor selama truk lewat.

Contoh:

    TOKEN=$(curl -s -X POST http://localhost:8080/api/auth/login \
      -H 'Content-Type: application/json' \
      -d '{"username":"admin","password":"admin"}' | python -c 'import sys,json;print(json.load(sys.stdin)["token"])')

    docker run --rm -v "$PWD:/app" -v "$PWD/frames:/frames" python:3.12-slim bash -c \
      "pip install -q pillow && python /app/tools/grab_frames.py \
         --camera 1 --token $TOKEN --minutes 30 --out /frames/cam1"

    # lalu uji deteksi/OCR:
    docker run --rm -v "$PWD:/app" -v "$PWD/backend/models:/models:ro" \
      -v "$PWD/frames/cam1:/frames:ro" -v "$PWD/probe_out:/out" python:3.12-slim bash -c \
      "pip install -q onnxruntime pillow numpy && python /app/tools/probe_plate.py --frames /frames"
"""

import argparse
import pathlib
import time
import urllib.request

import io

from PIL import Image, ImageChops, ImageStat

THUMB = (64, 36)  # resolusi kecil untuk deteksi gerakan


def frames_from_stream(stream, timeout_s):
    """Yield JPEG bytes lengkap dari multipart MJPEG."""
    buf = b""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        chunk = stream.read(65536)
        if not chunk:
            return
        buf += chunk
        while True:
            start = buf.find(b"\xff\xd8")
            if start < 0:
                break
            end = buf.find(b"\xff\xd9", start + 2)
            if end < 0:
                buf = buf[start:]
                break
            yield buf[start : end + 2]
            buf = buf[end + 2 :]
        if len(buf) > 8 * 1024 * 1024:  # jaga memori kalau stream rusak
            buf = b""


def thumb(jpeg_bytes):
    return Image.open(io.BytesIO(jpeg_bytes)).convert("L").resize(THUMB, Image.BILINEAR)


def motion_score(background, current):
    """Rata-rata selisih kecerahan 0-255 antar thumbnail."""
    return ImageStat.Stat(ImageChops.difference(background, current)).mean[0]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default="http://localhost:8080")
    ap.add_argument("--camera", type=int, required=True)
    auth = ap.add_mutually_exclusive_group(required=True)
    auth.add_argument("--token", help="JWT (Authorization: Bearer …)")
    auth.add_argument("--display-key", dest="display_key", help="display key kios (X-Display-Key)")
    ap.add_argument("--out", default="/frames")
    ap.add_argument("--minutes", type=float, default=30)
    ap.add_argument("--min-motion", type=float, default=4.0, help="ambang gerakan (0-255)")
    ap.add_argument("--max-saves", type=int, default=500)
    ap.add_argument("--save-every", type=int, default=1,
                    help="simpan tiap N frame saat ada gerakan (mis. 5 = 1 dari 5)")
    args = ap.parse_args()

    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    url = f"{args.url}/api/stream?camera_id={args.camera}"
    if args.display_key:
        req = urllib.request.Request(url, headers={"X-Display-Key": args.display_key})
    else:
        req = urllib.request.Request(url, headers={"Authorization": f"Bearer {args.token}"})

    saved, seen, motion_frames = 0, 0, 0
    background = None
    started = time.time()
    deadline = started + args.minutes * 60

    print(f"merekam {url} selama {args.minutes} menit (motion > {args.min_motion}) -> {out}")

    # Stream bisa putus (backend restart / kamera reconnect) -> sambung ulang
    # sampai durasi habis, tanpa kehilangan background motion.
    while time.time() < deadline and saved < args.max_saves:
        remaining = max(1.0, deadline - time.time())
        try:
            with urllib.request.urlopen(req, timeout=15) as stream:
                for jpeg in frames_from_stream(stream, remaining):
                    seen += 1
                    try:
                        small = thumb(jpeg)
                    except Exception:
                        continue

                    if background is None:
                        background = small
                        continue

                    score = motion_score(background, small)
                    if score >= args.min_motion:
                        motion_frames += 1
                        if motion_frames % args.save_every == 0 and saved < args.max_saves:
                            path = out / f"motion_{int(time.time()*1000)}_{saved:04d}.jpg"
                            path.write_bytes(jpeg)
                            saved += 1
                            print(f"  simpan {path.name} (motion {score:.1f})")
                    else:
                        # background mengikuti kondisi terkini saat sepi
                        background = Image.blend(background, small, 0.3)

                    if saved >= args.max_saves:
                        break
        except (urllib.error.URLError, OSError) as e:
            print(f"stream terputus ({e}), sambung ulang 5 detik…")
            time.sleep(5)

    took = time.time() - started
    print(f"\nselesai: {seen} frame diterima dalam {took:.0f}s, "
          f"{motion_frames} frame ber-gerakan, {saved} disimpan di {out}")
    if saved == 0:
        print("Tidak ada gerakan terdeteksi. Turunkan --min-motion (mis. 2.0) "
              "atau rekam saat jam sibuk.")


if __name__ == "__main__":
    main()
