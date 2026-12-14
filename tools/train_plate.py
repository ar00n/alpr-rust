#!/usr/bin/env python3
"""Fine-tune detektor plat dari checkpoint YOLO lalu export ONNX end2end.

Butuh ultralytics (pip install ultralytics). Contoh:

    python tools/train_plate.py --data dataset/data.yaml --epochs 50 --imgsz 640

Output:
  runs/detect/train*/weights/best.pt
  <best>.onnx  (imgsz 640, nms=True -> output [1,N,6], cocok dengan backend)

Setelah itu:
  python tools/check_model.py <best.onnx>
  taruh best.onnx di backend/models/, lalu set env PLATE_DETECTOR_MODEL
"""

import argparse
from pathlib import Path


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", required=True)
    ap.add_argument("--model", default="yolo11n.pt", help="checkpoint awal")
    ap.add_argument("--epochs", type=int, default=50)
    ap.add_argument("--imgsz", type=int, default=640)
    ap.add_argument("--batch", type=int, default=8)
    ap.add_argument("--device", default="cpu", help="cpu | 0 (gpu)")
    args = ap.parse_args()

    from ultralytics import YOLO  # import di dalam supaya --help tetap jalan

    model = YOLO(args.model)
    result = model.train(
        data=args.data,
        epochs=args.epochs,
        imgsz=args.imgsz,
        batch=args.batch,
        device=args.device,
        project="runs/detect",
        exist_ok=True,
        patience=20,
    )

    best = Path(result.save_dir) / "weights" / "best.pt"
    print(f"best.pt: {best}")

    # nms=True wajib: backend membaca output end2end [1,N,6]
    onnx_path = YOLO(str(best)).export(format="onnx", imgsz=args.imgsz, nms=True, opset=12)
    print(f"onnx  : {onnx_path}")
    print("Langkah berikutnya:")
    print(f"  python tools/check_model.py {onnx_path}")
    print("  cp <onnx> backend/models/plat-id.onnx")
    print("  set env PLATE_DETECTOR_MODEL=models/plat-id.onnx lalu restart container")


if __name__ == "__main__":
    main()
