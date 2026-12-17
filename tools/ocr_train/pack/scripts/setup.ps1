param(
  [string]$WorkDir = "D:\alpr_ocr_work",
  [string]$VenvDir = "D:\alpr_ocr_venv",
  [string]$DatasetZip = ""
)
$ErrorActionPreference = "Stop"
$PackDir = Split-Path -Parent $PSScriptRoot
Write-Host "== 1/6 venv =="
New-Item -ItemType Directory -Force $WorkDir | Out-Null
if (-not (Test-Path "$VenvDir\Scripts\python.exe")) {
  $base = Get-Command python -ErrorAction SilentlyContinue
  if (-not $base) { throw "Python tidak ditemukan di PATH (butuh Python 3.12)" }
  python -m venv $VenvDir
}
$py = "$VenvDir\Scripts\python.exe"

Write-Host "== 2/6 paket Python =="
& $py -m pip install -q --upgrade pip setuptools
& $py -m pip install -q "numpy==1.26.4" requests visualdl imgaug pyclipper lmdb rapidfuzz shapely scikit-image pyyaml attrdict3 onnxruntime pillow tqdm "paddle2onnx==1.3.1"
& $py -m pip install -q paddlepaddle-gpu==2.6.2.post120 --index-url https://www.paddlepaddle.org.cn/packages/stable/cu120/
& $py -m pip install -q nvidia-cuda-runtime-cu12==12.0.146 nvidia-cublas-cu12==12.0.2.224 nvidia-cufft-cu12==11.0.1.95 nvidia-curand-cu12==10.3.1.124 nvidia-cusolver-cu12==11.4.3.1 nvidia-cusparse-cu12==12.0.1.140 nvidia-cuda-nvrtc-cu12==12.0.140 nvidia-cudnn-cu12==8.9.7.29

Write-Host "== 3/6 DLL CUDA/cuDNN (sitecustomize) =="
$site = & $py -c "import site; print(site.getsitepackages()[0])"
$sc = @'
import os, pathlib
if os.name == "nt":
    try:
        import pyclipper
    except Exception:
        pass
    try:
        base = pathlib.Path(__file__).resolve().parent / "nvidia"
        for bin_dir in base.glob("*/bin"):
            try:
                os.add_dll_directory(str(bin_dir))
            except Exception:
                pass
            os.environ["PATH"] = str(bin_dir) + os.pathsep + os.environ.get("PATH", "")
    except Exception:
        pass
'@
Set-Content -Path "$site\sitecustomize.py" -Value $sc -Encoding UTF8
& $py -c "import paddle; print('paddle', paddle.__version__, 'cuda', paddle.device.is_compiled_with_cuda())"

Write-Host "== 4/6 dataset =="
if (-not $DatasetZip -and (Test-Path "$PackDir\dataset_ocr.zip")) { $DatasetZip = "$PackDir\dataset_ocr.zip" }
if ($DatasetZip -and (Test-Path $DatasetZip)) {
  Expand-Archive -Path $DatasetZip -DestinationPath "$WorkDir\dataset_ocr" -Force
} elseif (-not (Test-Path "$WorkDir\dataset_ocr\rec_gt_train.txt")) {
  Write-Host "dataset_ocr belum ada; membuat 500 gambar sintetis contoh..."
  & $py "$PackDir\synth_ocr_dataset.py" --out "$WorkDir\dataset_ocr" --count 500 --val 50 | Out-Null
}

Write-Host "== 5/6 PaddleOCR 2.7 + bobot pra-latih =="
if (-not (Test-Path "$WorkDir\PaddleOCR\tools\train.py")) {
  git clone --depth 1 --branch release/2.7 https://github.com/PaddlePaddle/PaddleOCR.git "$WorkDir\PaddleOCR"
}
if (-not (Test-Path "$WorkDir\en_PP-OCRv4_rec_train\best_accuracy.pdparams")) {
  $tar = "$WorkDir\en_rec.tar"
  Invoke-WebRequest -Uri "https://paddleocr.bj.bcebos.com/PP-OCRv4/english/en_PP-OCRv4_rec_train.tar" -OutFile $tar
  tar -xf $tar -C $WorkDir
  Remove-Item $tar -Force
}

Write-Host "== 6/6 config_gpu.yml =="
& $py "$PSScriptRoot\make_config.py" $WorkDir "$PackDir\config_ppocrv4_en_plat.yml" "$WorkDir\config_gpu.yml"
Write-Host ""
Write-Host "SELESAI. Jalankan: `$env:OCR_TRAINER_TOKEN='...'; .\scripts\start_trainer.ps1 -WorkDir $WorkDir -VenvDir $VenvDir"
