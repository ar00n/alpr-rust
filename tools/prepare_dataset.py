#!/usr/bin/env python3
"""Siapkan dataset YOLO dari frame kamera (untuk fine-tune detektor plat).

Frame diambil dengan tools/grab_frames.py. Script ini membuat struktur:

    dataset/
      images/train/*.jpg   labels/train/*.txt
      images/val/*.jpg     labels/val/*.txt
      data.yaml

Label dibuat KOSONG dulu (frame tanpa plat = hard negative, ini yang mengajari
model bahwa kerucut/jendela/spanduk bukan plat). Isi label plat dengan anotasi
manual (labelImg / CVAT / Roboflow), format YOLO: `0 xc yc w h` (0-1).

Contoh:

    python tools/prepare_dataset.py --frames "C:/Users/IT SPV/alpr-frames/cam4" \
        --out dataset --val-frac 0.2
"""

import argparse
import random
import shutil
from pathlib import Path

IMG_EXT = {".jpg", ".jpeg", ".png"}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--frames", required=True, help="folder hasil grab_frames.py")
    ap.add_argument("--out", default="dataset")
    ap.add_argument("--val-frac", type=float, default=0.2)
    ap.add_argument("--seed", type=int, default=42)
    args = ap.parse_args()

    src = Path(args.frames)
    files = sorted(p for p in src.iterdir() if p.suffix.lower() in IMG_EXT)
    if not files:
        raise SystemExit(f"tidak ada gambar di {src}")

    random.Random(args.seed).shuffle(files)
    n_val = max(1, int(len(files) * args.val_frac)) if len(files) > 4 else 0

    out = Path(args.out)
    for split, items in (("train", files[n_val:]), ("val", files[:n_val])):
        if not items:
            continue
        (out / "images" / split).mkdir(parents=True, exist_ok=True)
        (out / "labels" / split).mkdir(parents=True, exist_ok=True)
        for f in items:
            shutil.copy2(f, out / "images" / split / f.name)
            # label kosong = hard negative (tidak ada plat di frame ini)
            (out / "labels" / split / f"{f.stem}.txt").write_text("", encoding="utf-8")

    (out / "data.yaml").write_text(
        f"path: {out.resolve().as_posix()}\n"
        "train: images/train\n"
        "val: images/val\n"
        "names:\n  0: plat\n",
        encoding="utf-8",
    )

    print(f"{len(files)} frame -> {out} (val {n_val}, train {len(files) - n_val})")
    print("Semua label masih kosong (hard negatives).")
    print("Berikutnya:")
    print(f"  1. anotasi plat di {out}/images/train & val (labelImg/CVAT) -> simpan .txt YOLO")
    print(f"  2. train: python tools/train_plate.py --data {out}/data.yaml --epochs 50")
    print("  3. cek hasil: python tools/check_model.py <hasil .onnx>")


if __name__ == "__main__":
    main()
