#!/usr/bin/env python3
"""Ekspor model rec PaddleOCR (hasil training) ke ONNX yang cocok dengan backend.

Dipakai di notebook Colab atau lokal (di dalam lingkungan PaddleOCR):

    python /path/export_onnx.py \
        --paddleocr-dir PaddleOCR \
        --config config.yml \
        --model out_ocr/best_accuracy \
        --infer-dir export_infer \
        --out rec_plat.onnx

Langkah: tools/export_model.py (static graph) -> paddle2onnx -> verifikasi bentuk
tensor dengan onnxruntime (jika terpasang).

Kebutuhan versi: PaddleOCR 2.7 + paddlepaddle 2.6.x butuh paddle2onnx 1.2.x
(paddle2onnx 2.x menolak paddle < 3.0). Di beberapa lingkungan, `import pyclipper`
harus terjadi SEBELUM `import paddle` (kalau tidak: zlib.error) — tambahkan
`import pyclipper` di sitecustomize.py atau jalankan lewat notebook yang sudah
menanganinya.
"""

import argparse
import os
import subprocess
import sys
from pathlib import Path


def resolve_model(path: Path) -> Path:
    """Terima path best_accuracy / best_accuracy.pdparams / latest / folder model."""
    cands = [
        path,
        Path(str(path).replace(".pdparams", "")),
        path / "best_accuracy",
        path / "best_accuracy.pdparams",
        path / "latest",
        path / "latest.pdparams",
        path / "best_model" / "model",
        path / "best_model" / "model.pdparams",
        path.with_name(path.name + ".pdparams"),
    ]
    for c in cands:
        base = Path(str(c).replace(".pdparams", ""))
        if (base.parent / (base.name + ".pdparams")).exists():
            return base
    listing = ""
    if path.exists() and path.is_dir():
        listing = " | isi folder: " + ", ".join(sorted(x.name for x in path.iterdir())[:12])
    elif path.parent.exists():
        listing = " | isi folder: " + ", ".join(sorted(x.name for x in path.parent.iterdir())[:12])
    raise SystemExit(
        f"Model hasil training tidak ditemukan di {path} (dicari juga best_accuracy/latest/"
        f"best_model).{listing} — pastikan sel training selesai minimal sampai evaluasi pertama "
        f"(best_accuracy) atau pakai /content/out_ocr/latest."
    )


def find_infer_files(d: Path) -> tuple[Path, Path]:
    for cand in [d, d / "inference"]:
        md = cand / "inference.pdmodel"
        pa = cand / "inference.pdiparams"
        if md.exists() and pa.exists():
            return md, pa
    raise SystemExit(f"inference.pdmodel/pdiparams tidak ditemukan di {d}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--paddleocr-dir", default="PaddleOCR", help="folder repo PaddleOCR (berisi tools/export_model.py)")
    ap.add_argument("--config", required=True, help="config YAML training")
    ap.add_argument("--model", required=True, help="path model hasil training, mis. out_ocr/best_accuracy")
    ap.add_argument("--infer-dir", default="export_infer", help="folder keluaran inference model")
    ap.add_argument("--out", required=True, help="file ONNX keluaran")
    ap.add_argument("--opset", type=int, default=14)
    ap.add_argument("--cpu", action="store_true", help="ekspor di CPU (default GPU kalau ada)")
    args = ap.parse_args()

    por = Path(args.paddleocr_dir).resolve()
    cfg = Path(args.config).resolve()
    model = resolve_model(Path(args.model).resolve())
    infer = Path(args.infer_dir).resolve()
    out = Path(args.out).resolve()
    print(f"[0/3] model: {model}.pdparams")

    env = os.environ.copy()
    env.setdefault("FLAGS_use_mkldnn", "0")

    print(f"[1/3] export_model -> {infer}")
    cmd = [
        sys.executable, "tools/export_model.py",
        "-c", str(cfg),
        "-o",
        f"Global.pretrained_model={model}",
        f"Global.save_inference_dir={infer}",
        f"Global.use_gpu={'False' if args.cpu else 'True'}",
    ]
    r = subprocess.run(cmd, cwd=str(por), env=env)
    if r.returncode != 0:
        raise SystemExit("export_model.py gagal")

    md, pa = find_infer_files(infer)

    print(f"[2/3] paddle2onnx -> {out}")
    # Di Windows/venv, exe paddle2onnx ada di folder Scripts bersama python (bukan PATH).
    p2o_bin = "paddle2onnx"
    sibling = Path(sys.executable).parent / ("paddle2onnx.exe" if os.name == "nt" else "paddle2onnx")
    if sibling.exists():
        p2o_bin = str(sibling)
    cmd2 = [
        p2o_bin,
        "--model_dir", str(md.parent),
        "--model_filename", md.name,
        "--params_filename", pa.name,
        "--save_file", str(out),
        "--opset_version", str(args.opset),
        "--enable_onnx_checker", "True",
    ]
    r2 = subprocess.run(cmd2, env=env)
    if r2.returncode != 0:
        raise SystemExit("paddle2onnx gagal (pastikan versi 1.2.x untuk paddle 2.6.x)")
    if not out.exists():
        raise SystemExit(f"ONNX tidak terbentuk: {out}")

    print(f"[3/3] verifikasi: {out} ({out.stat().st_size / 1e6:.1f} MB)")
    try:
        import numpy as np
        import onnxruntime as ort

        s = ort.InferenceSession(str(out), providers=["CPUExecutionProvider"])
        print("  input :", [(i.name, i.shape) for i in s.get_inputs()])
        print("  output:", [(o.name, o.shape) for o in s.get_outputs()])
        x = np.zeros((1, 3, 48, 320), dtype=np.float32)
        y = s.run(None, {s.get_inputs()[0].name: x})[0]
        print(f"  uji jalan: output {y.shape} (harus [1, T, 38] untuk A-Z 0-9 + spasi + blank)")
        if y.ndim != 3 or y.shape[0] != 1 or y.shape[2] != 38:
            print("  PERINGATAN: bentuk output tidak seperti yang diharapkan backend")
    except ImportError:
        print("  (onnxruntime tidak terpasang, verifikasi bentuk dilewati)")
    except Exception as e:  # noqa: BLE001
        print(f"  PERINGATAN verifikasi onnxruntime: {e}")

    print("selesai. Unduh file ONNX + charset_nospace.txt, lalu pasang di backend:")
    print("  PLATE_OCR_MODEL=models/<file>.onnx")
    print("  PLATE_OCR_DICT=models/<charset>.txt   (36 baris A-Z 0-9; spasi ditambahkan backend)")


if __name__ == "__main__":
    main()
