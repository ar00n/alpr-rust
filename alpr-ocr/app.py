"""Sidecar FastALPR: deteksi + OCR plat lewat HTTP, dipakai backend Rust
saat LPR_ENGINE=fastalpr.

  POST /detect  body = JPEG bytes  -> {"plates":[{text, confidence, bbox, detection}]}
  GET  /health                     -> {"status":"ok", ...}

Model diunduh saat build image (lihat Dockerfile) supaya runtime tidak butuh internet.
"""

import json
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


@app.post("/recognize")
async def recognize(request: Request):
    data = await request.body()
    if not data:
        return {"text": "", "confidence": 0.0, "char_confidence": []}

    img = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
    if img is None:
        return {"text": "", "confidence": 0.0, "char_confidence": []}

    result = alpr.ocr.predict(img)
    if result is None:
        return {"text": "", "confidence": 0.0, "char_confidence": []}

    raw_confidence = result.confidence
    char_confidence = (
        [float(value) for value in raw_confidence]
        if isinstance(raw_confidence, (list, tuple, np.ndarray))
        else []
    )
    return {
        "text": result.text or "",
        "confidence": _mean_confidence(raw_confidence),
        "char_confidence": char_confidence,
    }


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


@app.post("/rectify")
async def rectify(request: Request):
    data = await request.body()
    if not data or len(data) > MAX_INPUT_BYTES:
        raise HTTPException(status_code=413, detail="Image is empty or too large")

    img = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
    if img is None:
        raise HTTPException(status_code=400, detail="Invalid image")

    gray = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY)
    image_area = img.shape[0] * img.shape[1]
    candidate = None
    candidate_area = 0.0
    manual_header = request.headers.get("x-rectify-points")
    if manual_header:
        try:
            points = np.array(json.loads(manual_header), dtype=np.float32)
            if points.shape != (4, 2):
                raise ValueError
            if np.max(points) <= 100.0:
                points[:, 0] *= img.shape[1] / 100.0
                points[:, 1] *= img.shape[0] / 100.0
            candidate = points
            candidate_area = image_area
        except (ValueError, TypeError, json.JSONDecodeError) as exc:
            raise HTTPException(status_code=400, detail="Invalid rectification points") from exc

    hsv = cv2.cvtColor(img, cv2.COLOR_BGR2HSV)
    yellow = cv2.inRange(hsv, np.array([10, 45, 60]), np.array([45, 255, 255]))
    yellow = cv2.morphologyEx(yellow, cv2.MORPH_CLOSE, np.ones((5, 5), np.uint8))
    color_contours, _ = cv2.findContours(yellow, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    for contour in color_contours:
        area = cv2.contourArea(contour)
        if area < image_area * 0.12 or area <= candidate_area:
            continue
        rect = cv2.minAreaRect(contour)
        width, height = rect[1]
        if min(width, height) == 0 or max(width, height) / min(width, height) < 1.5:
            continue
        candidate = cv2.boxPoints(rect).astype(np.float32)
        candidate_area = area

    edges = cv2.Canny(cv2.GaussianBlur(gray, (5, 5), 0), 50, 150)
    contours, _ = cv2.findContours(edges, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    for contour in contours:
        area = cv2.contourArea(contour)
        if area < image_area * 0.12 or area <= candidate_area:
            continue
        perimeter = cv2.arcLength(contour, True)
        polygon = cv2.approxPolyDP(contour, 0.04 * perimeter, True)
        if len(polygon) != 4:
            continue
        x, y, width, height = cv2.boundingRect(polygon)
        if height == 0 or width / height < 1.5:
            continue
        candidate = polygon.reshape(4, 2).astype(np.float32)
        candidate_area = area

    if candidate is None:
        for result in alpr.predict(img):
            box = result.detection.bounding_box
            x1, y1, x2, y2 = map(float, (box.x1, box.y1, box.x2, box.y2))
            candidate = np.array([[x1, y1], [x2, y1], [x2, y2], [x1, y2]], dtype=np.float32)
            break

    if candidate is None:
        for contour in sorted(contours, key=cv2.contourArea, reverse=True):
            area = cv2.contourArea(contour)
            if area < image_area * 0.08:
                continue
            rect = cv2.minAreaRect(contour)
            width, height = rect[1]
            if min(width, height) == 0 or max(width, height) / min(width, height) < 1.5:
                continue
            candidate = cv2.boxPoints(rect).astype(np.float32)
            break

    if candidate is None:
        raise HTTPException(status_code=422, detail="Plate quadrilateral not found")

    if manual_header:
        center = candidate.mean(axis=0)
        candidate = center + (candidate - center) * 1.06
        candidate[:, 0] = np.clip(candidate[:, 0], 0, img.shape[1] - 1)
        candidate[:, 1] = np.clip(candidate[:, 1], 0, img.shape[0] - 1)

    ordered = np.zeros((4, 2), dtype=np.float32)
    sums = candidate.sum(axis=1)
    diffs = np.diff(candidate, axis=1).reshape(-1)
    ordered[0] = candidate[np.argmin(sums)]
    ordered[2] = candidate[np.argmax(sums)]
    ordered[1] = candidate[np.argmin(diffs)]
    ordered[3] = candidate[np.argmax(diffs)]

    width = int(max(np.linalg.norm(ordered[1] - ordered[0]), np.linalg.norm(ordered[2] - ordered[3])))
    height = int(max(np.linalg.norm(ordered[3] - ordered[0]), np.linalg.norm(ordered[2] - ordered[1])))
    width = max(width, 64)
    height = max(height, 24)
    target = np.array([[0, 0], [width - 1, 0], [width - 1, height - 1], [0, height - 1]], dtype=np.float32)
    warped = cv2.warpPerspective(img, cv2.getPerspectiveTransform(ordered, target), (width, height))
    ok, encoded = cv2.imencode(".webp", warped, [cv2.IMWRITE_WEBP_QUALITY, 90])
    if not ok:
        raise HTTPException(status_code=503, detail="Failed to encode rectified image")
    return Response(content=encoded.tobytes(), media_type="image/webp")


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
