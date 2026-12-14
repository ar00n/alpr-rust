#!/usr/bin/env python3
"""Probe deteksi + OCR plat pada frame asli kamera (tanpa menjalankan backend).

Dipakai untuk menjawab satu pertanyaan: "apakah model BENAR-BENAR melihat plat di
POV kamera ini?" Jalankan setiap kali kamera dipindah/di-zoom.

Contoh (dari root repo):

    # 1. ambil frame dari stream dashboard
    TOKEN=... ; curl -s --max-time 20 \
      "http://localhost:8080/api/stream?camera_id=1" -H "Authorization: Bearer $TOKEN" > raw.bin

    # 2. pecah multipart jadi JPEG (python lokal atau pakai tools/split_mjpeg.py)

    # 3. jalankan probe
    docker run --rm -v "$PWD:/app" \
      -v "$PWD/backend/models:/models:ro" \
      -v "/path/ke/frames:/frames:ro" -v "$PWD/probe_out:/out" \
      python:3.12-slim bash -c \
      "pip install -q onnxruntime pillow numpy && python /app/tools/probe_plate.py --frames /frames"

Keluaran: per frame, jumlah kandidat plat, skor tertinggi, ukuran plat (px), dan
hasil OCR. Ambang yang dipakai backend saat ini: detektor 0.45, OCR 0.6.
"""

import argparse
import pathlib

import numpy as np
import onnxruntime as ort
from PIL import Image, ImageFilter, ImageOps

MODELS = "/models"
DETECTOR = "number-plate-yolo26n.onnx"
RECOGNIZER = "PP-OCRv6_small_rec_onnx.onnx"
DICT = "ppocrv6_dict.txt"


def load_sessions():
    det = ort.InferenceSession(f"{MODELS}/{DETECTOR}", providers=["CPUExecutionProvider"])
    rec = ort.InferenceSession(f"{MODELS}/{RECOGNIZER}", providers=["CPUExecutionProvider"])
    lines = [l.rstrip("\n") for l in open(f"{MODELS}/{DICT}", encoding="utf-8")]
    vocab = ["blank"] + lines + [" "]  # index 0 = CTC blank
    return det, rec, vocab


def letterbox(img, size=640, pad=114):
    w, h = img.size
    scale = min(size / w, size / h)
    nw, nh = round(w * scale), round(h * scale)
    canvas = Image.new("RGB", (size, size), (pad, pad, pad))
    canvas.paste(img.resize((nw, nh), Image.BILINEAR), ((size - nw) // 2, (size - nh) // 2))
    return canvas, scale, (size - nw) // 2, (size - nh) // 2


def detect(det, img, min_score):
    canvas, scale, px, py = letterbox(img)
    tensor = np.asarray(canvas, dtype=np.float32).transpose(2, 0, 1)[None] / 255.0
    out = det.run(None, {det.get_inputs()[0].name: tensor})[0][0]

    boxes = []
    for row in out:
        if len(row) < 6:
            continue
        score, cls = float(row[4]), int(row[5])
        if cls != 0 or score < min_score:
            continue
        boxes.append(
            (
                score,
                max(0.0, (row[0] - px) / scale),
                max(0.0, (row[1] - py) / scale),
                min(float(img.size[0]), (row[2] - px) / scale),
                min(float(img.size[1]), (row[3] - py) / scale),
            )
        )
    boxes.sort(key=lambda b: -b[0])
    return boxes


def prepare_crop(img, box, pad=3):
    x1, y1, x2, y2 = box
    crop = img.crop(
        (int(max(0, x1 - pad)), int(max(0, y1 - pad)), int(x2 + pad), int(y2 + pad))
    )
    crop = crop.resize((crop.width * 3, crop.height * 3), Image.LANCZOS)
    gray = crop.convert("L")
    # Samakan dengan backend: plat gelap (putih di atas hitam) di-invert.
    if np.median(np.asarray(gray)) < 128:
        gray = ImageOps.invert(gray)
    return gray.filter(ImageFilter.UnsharpMask(radius=2, percent=200, threshold=20))


def recognize(rec, vocab, gray, target_h=48, max_w=320):
    w, h = gray.size
    nw = max(1, min(max_w, int(np.ceil(target_h * w / h))))
    resized = np.asarray(gray.resize((nw, target_h), Image.BILINEAR), dtype=np.float32) / 255.0
    normalized = (resized - 0.5) / 0.5

    tensor = np.zeros((1, 3, target_h, max_w), dtype=np.float32)
    for c in range(3):  # grayscale -> 3 channel (PaddleOCR memakai BGR, isi sama)
        tensor[0, c, :, :nw] = normalized

    out = rec.run(None, {rec.get_inputs()[0].name: tensor})[0][0]
    prev, text, confs = -1, "", []
    for t in range(out.shape[0]):
        idx, score = int(np.argmax(out[t])), float(np.max(out[t]))
        if idx != 0 and idx != prev and idx < len(vocab):
            text += vocab[idx]
            confs.append(score)
        prev = idx
    return text, (sum(confs) / len(confs) if confs else 0.0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--frames", default="/frames", help="file gambar atau direktori")
    ap.add_argument("--out", default="/out", help="direktori simpan crop plat")
    ap.add_argument("--min-score", type=float, default=0.05)
    ap.add_argument("--report-score", type=float, default=0.30, help="ambang 'kandidat serius'")
    args = ap.parse_args()

    out_dir = pathlib.Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    src = pathlib.Path(args.frames)
    files = [src] if src.is_file() else sorted(
        p for p in src.iterdir() if p.suffix.lower() in {".jpg", ".jpeg", ".png"}
    )
    if not files:
        print(f"tidak ada gambar di {src}")
        return

    det, rec, vocab = load_sessions()
    good = 0
    for path in files:
        img = Image.open(path).convert("RGB")
        boxes = detect(det, img, args.min_score)
        if not boxes:
            continue
        score, x1, y1, x2, y2 = boxes[0]
        w, h = int(x2 - x1), int(y2 - y1)
        if score < args.report_score:
            continue
        good += 1
        print(f"{path.name}: {len(boxes)} kandidat, terbaik score={score:.3f} plat={w}x{h}px")
        if w < 20:
            print("    (terlalu kecil untuk OCR)")
            continue
        crop = prepare_crop(img, (x1, y1, x2, y2))
        crop.save(out_dir / f"plat_{path.stem}.png")
        text, conf = recognize(rec, vocab, crop)
        verdict = "LULUS" if conf >= 0.6 else "di bawah ambang OCR"
        print(f"    OCR: {text!r} conf={conf:.3f} -> {verdict}")

    print(f"\n{len(files)} frame diuji, {good} frame punya kandidat score>={args.report_score}")
    if good == 0:
        print("Detektor tidak melihat plat di POV ini: perbaiki framing/zoom kamera dulu.")


if __name__ == "__main__":
    main()
