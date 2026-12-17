"""CPU Real-ESRGAN inference for evidence crops.

The original crop is always kept by the backend. This module only creates a
derived image for display/review; it must never be used as the source of truth
for OCR or audit decisions.
"""

import os
import threading

import cv2
import numpy as np
import onnxruntime as ort

MAX_INPUT_BYTES = 8 * 1024 * 1024
MODEL_INPUT_SIZE = int(os.getenv("ESRGAN_INPUT_SIZE", "128"))
MODEL_PATH = os.getenv("ESRGAN_MODEL", "/app/models/Real-ESRGAN-x4plus.onnx")
OUTPUT_QUALITY = int(os.getenv("ESRGAN_OUTPUT_QUALITY", "95"))


def validate_image_bytes(data: bytes) -> None:
    if not data:
        raise ValueError("empty image")
    if len(data) > MAX_INPUT_BYTES:
        raise ValueError("image too large")


def pad_to_square(image: np.ndarray) -> tuple[np.ndarray, tuple[int, int]]:
    height, width = image.shape[:2]
    side = max(height, width)
    top = (side - height) // 2
    left = (side - width) // 2
    padded = np.zeros((side, side, image.shape[2]), dtype=image.dtype)
    padded[top : top + height, left : left + width] = image
    return padded, (left, top)


def crop_model_output(
    output: np.ndarray,
    *,
    original_width: int,
    original_height: int,
    padded_width: int,
    padded_height: int,
    left: int,
    top: int,
) -> np.ndarray:
    """Remove the square padding using the actual model output scale."""
    scale_x = output.shape[1] / padded_width
    scale_y = output.shape[0] / padded_height
    x = round(left * scale_x)
    y = round(top * scale_y)
    width = round(original_width * scale_x)
    height = round(original_height * scale_y)
    return output[y : y + height, x : x + width]


class RealEsrgan:
    def __init__(self, model_path: str = MODEL_PATH):
        options = ort.SessionOptions()
        options.intra_op_num_threads = max(
            1, int(os.getenv("ESRGAN_THREADS", str(min(os.cpu_count() or 2, 4))))
        )
        options.inter_op_num_threads = 1
        self.session = ort.InferenceSession(
            model_path,
            sess_options=options,
            providers=["CPUExecutionProvider"],
        )
        self.input_name = self.session.get_inputs()[0].name

    def enhance(self, image: np.ndarray) -> np.ndarray:
        original_height, original_width = image.shape[:2]
        padded, (left, top) = pad_to_square(image)
        model_input = cv2.resize(
            cv2.cvtColor(padded, cv2.COLOR_BGR2RGB),
            (MODEL_INPUT_SIZE, MODEL_INPUT_SIZE),
            interpolation=cv2.INTER_AREA,
        )
        tensor = (model_input.astype(np.float32) / 255.0).transpose(2, 0, 1)[None, ...]
        output = self.session.run(None, {self.input_name: tensor})[0]
        output = np.asarray(output)
        if output.ndim != 4 or output.shape[0] != 1:
            raise ValueError(f"unexpected ESRGAN output shape: {output.shape}")

        output = output[0].transpose(1, 2, 0)
        if output.min() < -0.05:
            output = (output + 1.0) / 2.0
        output = np.clip(output, 0.0, 1.0)
        output = (output * 255.0).round().astype(np.uint8)
        output = cv2.cvtColor(output, cv2.COLOR_RGB2BGR)

        return crop_model_output(
            output,
            original_width=original_width,
            original_height=original_height,
            padded_width=padded.shape[1],
            padded_height=padded.shape[0],
            left=left,
            top=top,
        )

    def enhance_bytes(self, data: bytes) -> bytes:
        validate_image_bytes(data)
        image = cv2.imdecode(np.frombuffer(data, dtype=np.uint8), cv2.IMREAD_COLOR)
        if image is None:
            raise ValueError("invalid image")
        enhanced = self.enhance(image)
        ok, encoded = cv2.imencode(
            ".webp",
            enhanced,
            [cv2.IMWRITE_WEBP_QUALITY, max(50, min(100, OUTPUT_QUALITY))],
        )
        if not ok:
            raise ValueError("failed to encode enhanced image")
        return encoded.tobytes()


_upscaler: RealEsrgan | None = None
_upscaler_lock = threading.Lock()


def get_upscaler() -> RealEsrgan:
    global _upscaler
    if _upscaler is None:
        with _upscaler_lock:
            if _upscaler is None:
                _upscaler = RealEsrgan()
    return _upscaler
