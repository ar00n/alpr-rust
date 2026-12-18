#!/usr/bin/env python3
"""Siapkan zip dataset OCR (sintetis + crop asli terverifikasi) untuk dilatih di
Google Colab (lihat tools/ocr_train/colab_train_ocr.ipynb).

Contoh (dari root repo, butuh pillow+numpy; bisa lewat docker):

    docker run --rm -v "$PWD:/app" -v "$PWD/../export:/export" python:3.12-slim bash -c \
      "pip install -q pillow numpy && python /app/tools/ocr_train/build_colab_dataset.py \
         --out /app/dataset_ocr.zip --synth 500 --val 100 \
         --api-url http://host.docker.internal:8888 \
         --token $(cat /tmp/jwt.txt) --export-csv /export/dataset.csv"

Cara dapat --export-csv: Dashboard -> History -> Export dataset (perlu login admin):
    curl -s "$API/api/history/dataset" -H "Authorization: Bearer $TOKEN" -o dataset.csv
Crop-nya diunduh otomatis lewat GET /api/snapshot/{file} (butuh token yang sama),
atau pakai --crops-dir kalau file crop sudah ada di lokal.

Keluaran zip:
    images/*.jpg, rec_gt_train.txt, rec_gt_val.txt, charset.txt, charset_nospace.txt
"""

import argparse
import csv
import io
import random
import re
import sys
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import synth_ocr_dataset as S  # noqa: E402
from split_dataset import split_real_rows

LAYOUT_RE = re.compile(r"^([A-Z]{1,2})(\d{1,4})([A-Z]{1,3})$")


def spaced_plate(label: str) -> str:
    """'B7673TDA' -> 'B 7673 TDA' supaya sama gaya dengan data sintetis/OCR mentah."""
    p = label.strip().upper().replace(" ", "")
    m = LAYOUT_RE.match(p)
    if not m:
        return label.strip()
    return f"{m.group(1)} {m.group(2)} {m.group(3)}"


def fetch(url: str, token: str | None) -> bytes:
    req = urllib.request.Request(url)
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=30) as r:
        return r.read()


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True, help="file zip keluaran, mis. dataset_ocr.zip")
    ap.add_argument("--synth", type=int, default=3000, help="jumlah gambar sintetis train")
    ap.add_argument("--val", type=int, default=300, help="jumlah gambar sintetis validasi")
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--font", action="append", help="font (boleh diulang); default semua .ttf di tools/fonts/")
    ap.add_argument("--export-csv", help="CSV dari History -> Export dataset")
    ap.add_argument("--crops-dir", help="folder berisi file crop (alternatif unduh via API)")
    ap.add_argument("--api-url", default="http://localhost:8888", help="basis URL backend (untuk unduh crop)")
    ap.add_argument("--token", default="", help="JWT admin untuk /api/snapshot/{file}")
    ap.add_argument("--real-val-frac", type=float, default=0.2, help="porsi crop asli untuk validasi; split per label plat")
    ap.add_argument("--min-real-train-frac", type=float, default=0.2, help="peringatkan bila porsi crop asli di train di bawah nilai ini")
    args = ap.parse_args()

    rng = random.Random(args.seed)
    fonts = args.font or sorted(
        str(f) for f in (Path(__file__).resolve().parent.parent / "fonts").glob("*.ttf")
    )
    if not fonts:
        raise SystemExit("Font tidak ditemukan di tools/fonts/")
    out = Path(args.out)
    tmp = out.parent / (out.stem + "_build")
    img_dir = tmp / "images"
    if tmp.exists():
        import shutil
        shutil.rmtree(tmp)
    img_dir.mkdir(parents=True)

    train_lines: list[str] = []
    val_lines: list[str] = []

    # 1) sintetis
    def make_synth(split: str, idx: int) -> str:
        text = S.random_plate(rng)
        h = int(rng.triangular(24, 96, 46))
        im = S.render_plate(text, rng.choice(fonts), rng, h)
        im = S.augment(im, rng)
        name = f"{split}_{idx:06d}.jpg"
        im.save(img_dir / name, "JPEG", quality=rng.randint(40, 92))
        return f"images/{name}\t{text}"

    for i in range(args.synth):
        train_lines.append(make_synth("train", i))
    for i in range(args.val):
        val_lines.append(make_synth("val", i))

    # 2) crop asli terverifikasi (dari Export dataset)
    n_real = n_real_train = 0
    skipped = 0
    if args.export_csv:
        rows = list(csv.DictReader(open(args.export_csv, encoding="utf-8")))
        real_rows = []
        cache: dict[str, Path] = {}
        for row in rows:
            fname = (row.get("file") or "").strip()
            label = (row.get("label") or "").strip()
            if not fname or not label:
                skipped += 1
                continue
            # file bisa berupa path penuh atau nama file saja
            base = Path(fname).name
            local = None
            if args.crops_dir:
                for cand in [Path(args.crops_dir) / base, Path(args.crops_dir) / fname]:
                    if cand.exists():
                        local = cand
                        break
            if local is None:
                if base in cache:
                    local = cache[base]
                else:
                    url = args.api_url.rstrip("/") + "/api/snapshot/" + urllib.parse.quote(base)
                    try:
                        data = fetch(url, args.token or None)
                        local = tmp / ("_dl_" + base)
                        local.write_bytes(data)
                        cache[base] = local
                    except Exception as e:  # noqa: BLE001
                        print(f"  lewati {base}: gagal unduh ({e})")
                        skipped += 1
                        continue
            try:
                im = Image.open(local).convert("RGB")
            except Exception as e:  # noqa: BLE001
                print(f"  lewati {base}: bukan gambar ({e})")
                skipped += 1
                continue
            real_rows.append((im, spaced_plate(label)))

        real_train, real_val = split_real_rows(real_rows, rng, args.real_val_frac)
        for i, (im, label) in enumerate(real_val):
            name = f"real_{i:05d}.jpg"
            im.save(img_dir / name, "JPEG", quality=90)
            val_lines.append(f"images/{name}\t{label}")
        for i, (im, label) in enumerate(real_train, start=len(real_val)):
            name = f"real_{i:05d}.jpg"
            im.save(img_dir / name, "JPEG", quality=90)
            train_lines.append(f"images/{name}\t{label}")
        n_real = len(real_train) + len(real_val)
        n_real_train = len(real_train)

    (tmp / "rec_gt_train.txt").write_text("\n".join(train_lines) + "\n", encoding="utf-8")
    (tmp / "rec_gt_val.txt").write_text("\n".join(val_lines) + "\n", encoding="utf-8")
    charset_chars = S.LETTERS + S.DIGITS
    (tmp / "charset.txt").write_text("\n".join(list(charset_chars + " ")) + "\n", encoding="utf-8")
    (tmp / "charset_nospace.txt").write_text("\n".join(list(charset_chars)) + "\n", encoding="utf-8")

    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for f in sorted(tmp.rglob("*")):
            if f.is_file() and not f.name.startswith("_dl_"):
                z.write(f, f.relative_to(tmp))

    print(f"selesai: {out} ({out.stat().st_size / 1e6:.1f} MB)")
    print(f"  sintetis: {args.synth} train + {args.val} val")
    print(f"  asli    : {n_real} ({n_real_train} train, {n_real - n_real_train} val), dilewati {skipped}")
    print(f"  total   : train {len(train_lines)} baris, val {len(val_lines)} baris")
    real_train_frac = n_real_train / max(1, len(train_lines))
    if args.export_csv and real_train_frac < args.min_real_train_frac:
        print(
            f"  PERINGATAN: data asli train hanya {real_train_frac:.1%}; "
            f"target minimal {args.min_real_train_frac:.1%}. Kurangi --synth atau tambah crop asli."
        )


if __name__ == "__main__":
    main()
