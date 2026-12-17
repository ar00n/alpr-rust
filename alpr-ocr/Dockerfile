FROM python:3.12-slim

ENV PYTHONUNBUFFERED=1 \
    DETECTOR_MODEL=yolo-v9-t-384-license-plate-end2end \
    OCR_MODEL=cct-xs-v2-global-model \
    CONF_THRESH=0.25

WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends libglib2.0-0 libgl1 \
    && rm -rf /var/lib/apt/lists/*

COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

# Unduh model saat build -> runtime tidak butuh internet
RUN python -c "from fast_alpr import ALPR; ALPR(detector_model='yolo-v9-t-384-license-plate-end2end', ocr_model='cct-xs-v2-global-model')"

RUN mkdir -p /app/models && python -c "import urllib.request; urllib.request.urlretrieve('https://huggingface.co/qualcomm/Real-ESRGAN-x4plus/resolve/1e64a4ca8e3ba0ffa7d31aa78ac507eea02c4a06/Real-ESRGAN-x4plus.onnx?download=true', '/app/models/Real-ESRGAN-x4plus.onnx')"

COPY app.py upscale.py .

EXPOSE 8000
HEALTHCHECK --interval=30s --timeout=5s --start-period=40s --retries=3 \
    CMD python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8000/health')" || exit 1

CMD ["uvicorn", "app:app", "--host", "0.0.0.0", "--port", "8000"]
