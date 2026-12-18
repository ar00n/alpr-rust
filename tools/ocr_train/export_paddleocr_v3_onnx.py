"""Export PaddleOCR v3 static inference artifacts to ONNX and validate them."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path


def resolve_model(path: str) -> Path:
    candidate = Path(path)
    for item in (candidate, candidate / "latest", candidate / "best_accuracy"):
        base = Path(str(item).removesuffix(".pdparams"))
        if base.with_suffix(".pdparams").is_file():
            return base
    raise ValueError(f"training checkpoint not found under {candidate}")


def find_infer_files(directory: str) -> tuple[Path, Path]:
    root = Path(directory)
    for model_name in ("inference.json", "inference.pdmodel"):
        model = root / model_name
        params = root / "inference.pdiparams"
        if model.is_file() and params.is_file():
            return model, params
    raise ValueError("Paddle inference artifact must contain inference.json/inference.pdiparams")


def inspect_onnx(path: str) -> dict[str, object]:
    try:
        import onnxruntime as ort
    except ImportError as exc:
        raise RuntimeError("onnxruntime is required for ONNX inspection") from exc

    session = ort.InferenceSession(path, providers=["CPUExecutionProvider"])
    return {
        "inputs": [(item.name, item.shape, item.type) for item in session.get_inputs()],
        "outputs": [(item.name, item.shape, item.type) for item in session.get_outputs()],
    }


def validate_onnx_contract(path: str, dictionary_path: str) -> None:
    model = Path(path)
    dictionary = Path(dictionary_path)
    if not model.is_file() or model.stat().st_size < 1024:
        raise ValueError("ONNX model is missing or too small")
    if not dictionary.is_file():
        raise ValueError("dictionary is missing")
    characters = [line.rstrip("\r\n") for line in dictionary.read_text(encoding="utf-8").splitlines()]
    if not characters or any(len(character) != 1 for character in characters):
        raise ValueError("dictionary must contain one character per line")

    info = inspect_onnx(str(model))
    if len(info["inputs"]) != 1 or len(info["outputs"]) < 1:
        raise ValueError("expected one input and at least one output")
    shape = info["outputs"][0][1]
    if len(shape) != 3:
        raise ValueError(f"expected CTC output [N,T,C], got {shape}")
    class_count = shape[2]
    if isinstance(class_count, int) and class_count not in {
        len(characters) + 2,
        len(characters) + 1,
        len(characters),
    }:
        raise ValueError(f"dictionary/model vocabulary mismatch: {len(characters)} vs {class_count}")


def export_to_onnx(
    paddleocr_dir: str,
    config: str,
    model: str,
    infer_dir: str,
    output: str,
    opset: int = 14,
) -> dict[str, object]:
    root = Path(paddleocr_dir).resolve()
    checkpoint = resolve_model(model)
    inference_dir = Path(infer_dir).resolve()
    output_path = Path(output).resolve()
    subprocess.run(
        [
            sys.executable,
            "tools/export_model.py",
            "-c",
            str(Path(config).resolve()),
            "-o",
            f"Global.pretrained_model={checkpoint}",
            f"Global.save_inference_dir={inference_dir}",
            "Global.use_gpu=False",
        ],
        cwd=root,
        check=True,
    )
    model_file, params_file = find_infer_files(str(inference_dir))
    subprocess.run(
        [
            "paddle2onnx",
            "--model_dir",
            str(model_file.parent),
            "--model_filename",
            model_file.name,
            "--params_filename",
            params_file.name,
            "--save_file",
            str(output_path),
            "--opset_version",
            str(opset),
            "--enable_onnx_checker",
            "True",
        ],
        check=True,
    )
    validate_onnx_contract(str(output_path), str(Path(config).parent / "charset_nospace.txt"))
    return inspect_onnx(str(output_path))


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--paddleocr-dir", required=True)
    parser.add_argument("--config", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--infer-dir", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    print(export_to_onnx(args.paddleocr_dir, args.config, args.model, args.infer_dir, args.out))
