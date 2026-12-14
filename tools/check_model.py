#!/usr/bin/env python3
"""Cek apakah file ONNX cocok dengan decoder detektor di backend.

Backend mengasumsikan model YOLO end2end (NMS di dalam model):
  input : [1,3,640,640] float32, RGB, /255
  output: [1,N,6] -> x1,y1,x2,y2,score,class   (class 0 = plat)

Jalankan sebelum menaruh model baru:

    docker run --rm -v "$PWD:/app" -v "$PWD/backend/models:/models:ro" \
      python:3.12-slim bash -c "pip install -q onnxruntime numpy && \
      python /app/tools/check_model.py /models/namafile.onnx"
"""

import sys

import onnxruntime as ort


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else "/models/number-plate-yolo26n.onnx"
    sess = ort.InferenceSession(path, providers=["CPUExecutionProvider"])

    print(f"model : {path}")
    for i in sess.get_inputs():
        print(f"  input  {i.name}: {i.shape} {i.type}")
    outs = []
    for o in sess.get_outputs():
        outs.append(o)
        print(f"  output {o.name}: {o.shape} {o.type}")

    problems = []
    if not outs:
        problems.append("tidak ada output")
    else:
        shape = outs[0].shape
        if len(shape) != 3:
            problems.append(f"output harus 3 dimensi [1,N,6], dapat {shape}")
        elif isinstance(shape[2], int) and shape[2] != 6:
            problems.append(
                f"output terakhir harus 6 (xyxy,score,class), dapat {shape[2]} "
                "-> export dengan nms=True / format end2end"
            )

    print()
    if problems:
        print("TIDAK COCOK dengan decoder backend:")
        for p in problems:
            print("  -", p)
        print("Export ulang, contoh: model.export(format='onnx', imgsz=640, nms=True)")
    else:
        print("COCOK: [1,N,6] (xyxy, score, class) seperti yang dipakai backend.")


if __name__ == "__main__":
    main()
