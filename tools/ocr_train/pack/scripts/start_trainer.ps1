param(
  [string]$WorkDir = "D:\alpr_ocr_work",
  [string]$VenvDir = "D:\alpr_ocr_venv",
  [string]$Token = $env:OCR_TRAINER_TOKEN
)
$PackDir = Split-Path -Parent $PSScriptRoot
$py = "$VenvDir\Scripts\python.exe"
if (-not (Test-Path $py)) { throw "Venv belum ada di $VenvDir - jalankan scripts\setup.ps1 dulu" }
if (-not $Token) { Write-Warning "OCR_TRAINER_TOKEN kosong: service trainer TANPA auth (hanya aman untuk localhost)" }
$args = @("$PackDir\trainer_server.py", "-
