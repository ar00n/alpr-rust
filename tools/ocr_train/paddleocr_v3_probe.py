"""Report the isolated PaddleOCR v3 environment without installing dependencies."""

from __future__ import annotations

import importlib
import platform
import sys


def _version(module_name: str) -> str:
    try:
        module = importlib.import_module(module_name)
    except Exception as exc:  # dependency may be absent or incompatible
        return f"missing ({type(exc).__name__})"
    return str(getattr(module, "__version__", "installed"))


def probe_environment() -> dict[str, str]:
    result = {
        "python": platform.python_version(),
        "platform": platform.platform(),
        "paddleocr": _version("paddleocr"),
        "paddlepaddle": _version("paddle"),
        "paddlex": _version("paddlex"),
    }
    try:
        import paddle

        result["cuda"] = str(bool(paddle.device.is_compiled_with_cuda()))
    except Exception as exc:
        result["cuda"] = f"unknown ({type(exc).__name__})"
    return result


if __name__ == "__main__":
    for key, value in probe_environment().items():
        print(f"{key}: {value}")
