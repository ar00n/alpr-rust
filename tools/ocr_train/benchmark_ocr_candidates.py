"""Benchmark OCR candidates on one labeled crop set.

CSV columns: image,label. Labels must be complete operator-verified plates.
The ONNX path uses the same [N,3,48,320] BGR preprocessing and CTC decoder
contract as the Rust recognizer. FastALPR is optional via --fastalpr-url.
"""

from __future__ import annotations

import argparse
import csv
import json
import statistics
import time
import urllib.request
from pathlib import Path
from typing import Any

import cv2
import numpy as np


def load_rows(csv_path: str) -> list[tuple[Path, str]]:
    rows: list[tuple[Path, str]] = []
    with open(csv_path, newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle):
            image = Path(row["image"])
            if not image.is_absolute():
                image = Path(csv_path).parent / image
            label = row["label"].strip().upper().replace(" ", "")
            if "?" in label or not label:
                continue
            rows.append((image, label))
    return rows


def make_input(image: np.ndarray) -> np.ndarray:
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2RGB)
    resized = cv2.resize(gray, (320, 48), interpolation=cv2.INTER_LINEAR)
    # Rust's DynamicImage pixels are RGB, then assigned into BGR model channels.
    bgr = resized[:, :, ::-1].astype(np.float32) / 255.0
    return ((bgr - 0.5) / 0.5).transpose(2, 0, 1)[None, ...]


def load_onnx(path: str) -> tuple[Any, list[str]]:
    import onnxruntime as ort

    session = ort.InferenceSession(path, providers=["CPUExecutionProvider"])
    dictionary = Path(path).with_name("charset_nospace.txt")
    chars = [line.rstrip("\r\n") for line in dictionary.read_text(encoding="utf-8").splitlines()]
    return session, ["blank", *chars, " "]


def predict_onnx(session: Any, vocab: list[str], image: np.ndarray) -> str:
    output = session.run(None, {session.get_inputs()[0].name: make_input(image)})[0][0]
    indices = np.argmax(output, axis=1)
    result: list[str] = []
    previous = -1
    for index in indices:
        index = int(index)
        if index != 0 and index != previous and index < len(vocab):
            result.append(vocab[index])
        previous = index
    return "".join(result).replace(" ", "")


def score(predictions: list[tuple[str, str, float]]) -> dict[str, float]:
    exact = sum(pred == truth for pred, truth, _ in predictions)
    chars = sum(min(len(pred), len(truth)) for pred, truth, _ in predictions)
    correct_chars = sum(a == b for pred, truth, _ in predictions for a, b in zip(pred, truth))
    return {
        "samples": float(len(predictions)),
        "exact_accuracy": exact / len(predictions) if predictions else 0.0,
        "character_accuracy": correct_chars / chars if chars else 0.0,
        "mean_latency_ms": statistics.mean(item[2] for item in predictions) if predictions else 0.0,
        "p95_latency_ms": (
            float(np.percentile([item[2] for item in predictions], 95)) if predictions else 0.0
        ),
    }


def benchmark_onnx(model: str, rows: list[tuple[Path, str]]) -> dict[str, Any]:
    session, vocab = load_onnx(model)
    predictions = []
    for image_path, truth in rows:
        image = cv2.imread(str(image_path))
        if image is None:
            continue
        started = time.perf_counter()
        predicted = predict_onnx(session, vocab, image)
        predictions.append((predicted, truth, (time.perf_counter() - started) * 1000))
    return score(predictions)


def benchmark_fastalpr(url: str, rows: list[tuple[Path, str]]) -> dict[str, float]:
    predictions = []
    for image_path, truth in rows:
        image = cv2.imread(str(image_path))
        if image is None:
            continue
        ok, encoded = cv2.imencode(".jpg", image, [cv2.IMWRITE_JPEG_QUALITY, 90])
        if not ok:
            continue
        started = time.perf_counter()
        request = urllib.request.Request(
            url.rstrip("/") + "/recognize",
            data=encoded.tobytes(),
            headers={"content-type": "image/jpeg"},
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=15) as response:
            payload = json.loads(response.read())
        predictions.append((str(payload.get("text", "")).replace(" ", ""), truth, (time.perf_counter() - started) * 1000))
    return score(predictions)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--csv", required=True, help="CSV with image,label columns")
    parser.add_argument("--model", action="append", help="ONNX model path; repeatable")
    parser.add_argument("--fastalpr-url", help="Optional FastALPR sidecar URL")
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    if not args.model and not args.fastalpr_url:
        parser.error("provide --model and/or --fastalpr-url")

    rows = load_rows(args.csv)
    result = {Path(model).name: benchmark_onnx(model, rows) for model in args.model or []}
    if args.fastalpr_url:
        result["fastalpr"] = benchmark_fastalpr(args.fastalpr_url, rows)
    Path(args.out).write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
