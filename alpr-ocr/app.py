"""Sidecar FastALPR: deteksi + OCR plat lewat HTTP, dipakai backend Rust
saat LPR_ENGINE=fastalpr.

  POST /detect  body = JPEG bytes  -> {"plates":[{text, confidence, bbox, detection}]}
  GET  /health                     -> {"status":"ok", ...}

Model diunduh saat build image (lihat Dockerfile) supaya runtime tidak butuh internet.
"""

import os

import cv2
import numpy as np
from fast_alpr import ALPR
from fastapi import FastAPI, HTTPException, Request, Response

from upscale import MAX_INPUT_BYTES, get_upscaler, validate_image_bytes

DETECTOR_MODEL = os.getenv("DETECTOR_MODEL", "yolo-v9-t-384-license-plate-end2end")
OCR_MODEL = os.getenv("OCR_MODEL", "cct-xs-v2-global-model")
CONF_THRESH = float(os.getenv("CONF_THRESH", "0.25"))

alpr = ALPR(
    detector_model=DETECTOR_MODEL,
    detector_conf_thresh=CONF_THRESH,
    ocr_model=OCR_MODEL,
)

app = FastAPI(title="fastalpr-sidecar")


def _mean_confidence(value) -> float:
    if value is None:
        return 0.0
    if isinstance(value, (list, tuple, np.ndarray)):
        return float(np.mean(value)) if len(value) else 0.0
    return float(value)


@app.get("/health")
def health():
    return {"status": "ok", "detector": DETECTOR_MODEL, "ocr": OCR_MODEL, "conf": CONF_THRESH}


@app.get("/upscale/health")
def upscale_health():
    return {"status": "ok", "model": os.path.basename(os.getenv("ESRGAN_MODEL", ""))}


@app.post("/detect")
async def detect(request: Request):
    data = await request.body()
    if not data:
        return {"plates": []}

    img = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
    if img is None:
        return {"plates": []}

    plates = []
    for result in alpr.predict(img):
        box = result.detection.bounding_box
        plates.append(
            {
                "text": result.ocr.text if result.ocr else "",
                "confidence": _mean_confidence(result.ocr.confidence if result.ocr else None),
                "detection": float(result.detection.confidence),
                "bbox": [float(box.x1), float(box.y1), float(box.x2), float(box.y2)],
            }
        )

    return {"plates": plates}


@app.post("/upscale")
async def upscale(request: Request):
    data = await request.body()
    if not data or len(data) > MAX_INPUT_BYTES:
        raise HTTPException(status_code=413, detail="Image is empty or too large")
    try:
        output = get_upscaler().enhance_bytes(data)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except Exception as exc:
        raise HTTPException(status_code=503, detail="Upscaler unavailable") from exc
    return Response(content=output, media_type="image/webp")
