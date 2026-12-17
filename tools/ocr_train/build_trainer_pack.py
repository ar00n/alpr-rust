#!/usr/bin/env python3
"""Bangun backend/assets/trainer_pack.zip — paket trainer OCR siap pakai di host GPU.

Isi:
  trainer_pack/README.md, trainer_server.py, export_onnx.py,
  synth_ocr_dataset.py, build_colab_dataset.py, config_ppocrv4_en_plat.yml,
  fonts/*, scripts/{setup.ps1,start_trainer.ps1,make_config.py},
  dataset_ocr.zip (opsional, bila tersedia — default D:/Downloads/dataset_ocr.zip)

Jalankan dari root repo:
    python tools/ocr_train/build_trainer_pack.py [--dataset-zip PATH] [--out PATH]
"""

import argparse
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent  # repo root
PACK = ROOT / "tools" / "ocr_train" / "pack"


def add_file(z: zipfile.ZipFile, src: Path, arc: str):
    if not src.exists():
        raise SystemExit(f"sumber tidak ada: {src}")
    z.write(src, f"trainer_pack/{arc}")
    print(f"  + {arc} ({src.stat().st_size} bytes)")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dataset-zip", default=r"D:/Downloads/dataset_ocr.zip")
    ap.add_argument("--out", default=str(ROOT / "backend" / "assets" / "trainer_pack.zip"))
    args = ap.parse_args()

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        add_file(z, PACK / "README.md", "README.md")
        add_file(z, ROOT / "tools/ocr_train/trainer_server.py", "trainer_server.py")
        add_file(z, ROOT / "tools/ocr_train/export_onnx.py", "export_onnx.py")
        add_file(z, ROOT / "tools/synth_ocr_dataset.py", "synth_ocr_dataset.py")
        add_file(z, ROOT / "tools/ocr_train/build_colab_dataset.py", "build_colab_dataset.py")
        add_file(z, ROOT / "tools/ocr_train/rec_ppocrv4_en_plat.yml", "config_ppocrv4_en_plat.yml")
        for f in sorted((ROOT / "tools/fonts").iterdir()):
            if f.is_file():
                add_file(z, f, f"fonts/{f.name}")
        for f in sorted((PACK / "scripts").iterdir()):
            if f.is_file():
                add_file(z, f, f"scripts/{f.name}")
        ds = Path(args.dataset_zip)
        if ds.exists():
            add_file(z, ds, "dataset_ocr.zip")
        else:
            print(f"  (dataset {ds} tidak ada — dilewati)")
    print(f"selesai: {out} ({out.stat().st_size / 1e6:.2f} MB)")


if __name__ == "__main__":
    main()
