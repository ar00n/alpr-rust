#!/usr/bin/env python3
"""Service kecil di HOST (Windows/Linux ber-GPU) untuk memantau & mengendalikan
pelatihan OCR PaddleOCR dari UI dashboard alpr-rust.

Kenapa terpisah dari backend? Backend berjalan di Docker yang tidak mendapat GPU
(runtime Docker di mesin ini tidak mendukung GPU); training memakai venv Python
host (paddlepaddle-gpu + CUDA). Service ini dihubungi backend lewat HTTP.

Contoh (Windows, venv yang sudah berisi paddlepaddle-gpu):

    D:\\alpr_ocr_venv\\Scripts\\python.exe tools\\ocr_train\\trainer_server.py \\
        --workdir D:/alpr_ocr_work --port 8890

Endpoint (JSON):
    GET  /status   -> {state, epoch, epoch_total, step, acc, best_acc, loss, eta,
                       log_tail, model_ready, ...}
    POST /start    -> mulai training (log di-reset)
    POST /stop     -> hentikan training
    POST /export   -> ekspor checkpoint terbaik ke ONNX (tanpa training)
    GET  /model/onnx, /model/dict -> unduh hasil (rec_plat.onnx / charset_nospace.txt)

Setelah training selesai, service otomatis mengekspor ONNX ke <workdir>/rec_plat.onnx.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ARGS = None
LOCK = threading.Lock()
PROC: subprocess.Popen | None = None
STATE = {"state": "idle", "error": None, "started": None, "finished": None}
EXPORT_LOG: list[str] = []
MODEL_PATH: str | None = None

EPOCH_RE = re.compile(
    r"epoch:\s*\[(\d+)/(\d+)\],\s*global_step:\s*(\d+).*?"
    r"acc:\s*([0-9.]+).*?loss:\s*([0-9.]+).*?ips:\s*([0-9.]+)\s*samples/s,\s*eta:\s*([0-9:]+)"
)
CUR_RE = re.compile(r"cur metric,\s*acc:\s*([0-9.]+)")
BEST_RE = re.compile(r"best metric,\s*acc:\s*([0-9.]+).*?best_epoch:\s*(\d+)")


def parse_log() -> dict:
    out = {
        "epoch": None,
        "epoch_total": None,
        "step": None,
        "acc": None,
        "best_acc": None,
        "best_epoch": None,
        "loss": None,
        "ips": None,
        "eta": None,
        "log_tail": [],
    }
    log_path = Path(ARGS.log)
    if not log_path.exists():
        return out
    try:
        text = log_path.read_text(encoding="utf-8", errors="replace")[-60000:]
    except Exception:
        return out
    lines = text.replace("\r", "\n").split("\n")
    for ln in lines:
        m = EPOCH_RE.search(ln)
        if m:
            out["epoch"] = int(m.group(1))
            out["epoch_total"] = int(m.group(2))
            out["step"] = int(m.group(3))
            out["acc"] = float(m.group(4))
            out["loss"] = float(m.group(5))
            out["ips"] = float(m.group(6))
            out["eta"] = m.group(7)
        mc = CUR_RE.search(ln)
        if mc:
            out["acc"] = float(mc.group(1))
        mb = BEST_RE.search(ln)
        if mb:
            out["best_acc"] = float(mb.group(1))
            out["best_epoch"] = int(mb.group(2))
    clean = [ln.strip() for ln in lines if ln.strip() and "it/s]" not in ln and "?it/s" not in ln]
    out["log_tail"] = clean[-12:]
    return out


def model_ready() -> bool:
    p = Path(ARGS.out_onnx)
    return p.exists() and p.stat().st_size > 1_000_000


def pick_model() -> str | None:
    out_dir = Path(ARGS.workdir) / "out_ocr"
    for cand in [out_dir / "best_accuracy.pdparams", out_dir / "latest.pdparams"]:
        if cand.exists():
            return str(cand).replace(".pdparams", "")
    return None


def run_export(model_base: str | None = None) -> tuple[bool, str]:
    """Jalankan export_onnx.py (best/latest -> ONNX). Return (ok, pesan)."""
    model = model_base or pick_model()
    if not model:
        return False, "checkpoint model (best_accuracy/latest) belum ada di out_ocr"
    infer_dir = str(Path(ARGS.workdir) / "export_infer")
    cmd = [
        sys.executable,
        ARGS.export_script,
        "--paddleocr-dir", ARGS.paddleocr_dir,
        "--config", ARGS.config,
        "--model", model,
        "--infer-dir", infer_dir,
        "--out", ARGS.out_onnx,
    ]
    EXPORT_LOG.clear()
    EXPORT_LOG.append(" ".join(cmd))
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=1200)
        tail = (r.stdout + "\n" + r.stderr)[-2000:]
        EXPORT_LOG.append(tail)
        if r.returncode != 0:
            # coba ulang di CPU bila ekspor GPU bermasalah
            cmd2 = cmd + ["--cpu"]
            EXPORT_LOG.append("retry --cpu: " + " ".join(cmd2))
            r2 = subprocess.run(cmd2, capture_output=True, text=True, timeout=1800)
            EXPORT_LOG.append((r2.stdout + "\n" + r2.stderr)[-2000:])
            if r2.returncode != 0:
                return False, "export gagal: " + ((r2.stderr or r2.stdout)[-400:])
        return model_ready(), ("ONNX siap: " + ARGS.out_onnx if model_ready() else "ONNX tidak terbentuk")
    except Exception as e:  # noqa: BLE001
        return False, f"export error: {e}"


def watch_training(proc: subprocess.Popen):
    code = proc.wait()
    with LOCK:
        global PROC
        if PROC is proc:
            PROC = None
        STATE["finished"] = time.time()
        if code == 0:
            STATE["state"] = "exporting"
        else:
            STATE["state"] = "error"
            STATE["error"] = f"training berhenti dengan kode {code} (lihat log)"
    if code == 0:
        ok, msg = run_export()
        with LOCK:
            STATE["state"] = "done" if ok else "error"
            STATE["error"] = None if ok else msg


def start_training() -> tuple[int, dict]:
    global PROC
    with LOCK:
        if PROC is not None and PROC.poll() is None:
            return 200, {"ok": False, "message": "training sedang berjalan"}
        log_path = Path(ARGS.log)
        log_path.parent.mkdir(parents=True, exist_ok=True)
        log_path.write_text("", encoding="utf-8")
        env = os.environ.copy()
        env.setdefault("FLAGS_fraction_of_gpu_memory_to_use", "0.85")
        env.setdefault("OMP_NUM_THREADS", "4")
        cmd = [sys.executable, "tools/train.py", "-c", ARGS.config]
        try:
            with open(log_path, "w", encoding="utf-8") as f:
                PROC = subprocess.Popen(
                    cmd, cwd=ARGS.paddleocr_dir, stdout=f, stderr=subprocess.STDOUT, env=env
                )
        except Exception as e:  # noqa: BLE001
            STATE.update({"state": "error", "error": f"gagal mulai: {e}"})
            return 500, {"ok": False, "message": str(e)}
        STATE.update({"state": "running", "error": None, "started": time.time(), "finished": None})
        threading.Thread(target=watch_training, args=(PROC,), daemon=True).start()
        return 200, {"ok": True, "message": "training dimulai"}


def stop_training() -> tuple[int, dict]:
    global PROC
    with LOCK:
        if PROC is None or PROC.poll() is not None:
            return 200, {"ok": False, "message": "tidak ada training berjalan"}
        try:
            PROC.terminate()
            try:
                PROC.wait(timeout=8)
            except subprocess.TimeoutExpired:
                PROC.kill()
        except Exception as e:  # noqa: BLE001
            return 500, {"ok": False, "message": str(e)}
        STATE.update({"state": "idle", "error": "dihentikan manual", "finished": time.time()})
        PROC = None
        return 200, {"ok": True, "message": "training dihentikan"}


def status() -> dict:
    with LOCK:
        running = PROC is not None and PROC.poll() is None
        st = dict(STATE)
        if running:
            st["state"] = "running"
    # Dukung training yang dijalankan di luar service ini (mis. dari terminal):
    # log masih aktif ditulis -> anggap berjalan; model ONNX sudah ada -> selesai.
    if st.get("state") in ("idle", None):
        try:
            mtime = Path(ARGS.log).stat().st_mtime
            if time.time() - mtime < 25:
                st["state"] = "running"
            elif model_ready():
                st["state"] = "done"
        except Exception:
            if model_ready():
                st["state"] = "done"
    out = parse_log()
    out.update(
        {
            "state": st.get("state", "idle"),
            "error": st.get("error"),
            "started": st.get("started"),
            "finished": st.get("finished"),
            "model_ready": model_ready(),
            "onnx_path": ARGS.out_onnx if model_ready() else None,
            "workdir": ARGS.workdir,
            "export_log": "\n".join(EXPORT_LOG)[-1500:],
        }
    )
    return out


class Handler(BaseHTTPRequestHandler):
    def _allowed(self) -> bool:
        token = getattr(ARGS, "token", None)
        if not token:
            return True
        if self.headers.get("X-Trainer-Token") == token:
            return True
        self._send(401, {"error": "token trainer salah / tidak ada (header X-Trainer-Token)"})
        return False

    def _send(self, code: int, obj: dict):
        body = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _file(self, path: Path, ctype: str):
        if not path.exists():
            self._send(404, {"error": "file tidak ada"})
            return
        data = path.read_bytes()
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):  # noqa: N802
        if not self._allowed():
            return
        if self.path.startswith("/status"):
            self._send(200, status())
        elif self.path.startswith("/model/onnx"):
            self._file(Path(ARGS.out_onnx), "application/octet-stream")
        elif self.path.startswith("/model/dict"):
            self._file(Path(ARGS.dict), "text/plain")
        else:
            self._send(404, {"error": "not found"})

    def do_POST(self):  # noqa: N802
        if not self._allowed():
            return
        n = int(self.headers.get("content-length", 0) or 0)
        if n:
            self.rfile.read(n)
        if self.path.startswith("/start"):
            code, obj = start_training()
            obj["status"] = status()
            self._send(code, obj)
        elif self.path.startswith("/stop"):
            code, obj = stop_training()
            obj["status"] = status()
            self._send(code, obj)
        elif self.path.startswith("/export"):
            def bg():
                with LOCK:
                    STATE["state"] = "exporting"
                ok, msg = run_export()
                with LOCK:
                    STATE["state"] = "done" if ok else "error"
                    STATE["error"] = None if ok else msg
            threading.Thread(target=bg, daemon=True).start()
            self._send(200, {"ok": True, "message": "ekspor dimulai"})
        else:
            self._send(404, {"error": "not found"})

    def log_message(self, *a):
        pass


def main():
    global ARGS
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--port", type=int, default=8890)
    ap.add_argument("--host", default="0.0.0.0")
    ap.add_argument("--workdir", default="D:/alpr_ocr_work")
    ap.add_argument("--paddleocr-dir", default=None)
    ap.add_argument("--config", default=None)
    ap.add_argument("--log", default=None)
    ap.add_argument("--out-onnx", default=None)
    ap.add_argument("--dict", default=None)
    ap.add_argument("--export-script", default=str(Path(__file__).resolve().parent / "export_onnx.py"))
    ap.add_argument("--no-autostart", action="store_true")
    ap.add_argument("--token", default=os.environ.get("OCR_TRAINER_TOKEN", ""),
                    help="wajibkan header X-Trainer-Token (kosong = tanpa auth, hanya untuk localhost)")
    ARGS = ap.parse_args()
    wd = Path(ARGS.workdir)
    ARGS.paddleocr_dir = ARGS.paddleocr_dir or str(wd / "PaddleOCR")
    ARGS.config = ARGS.config or str(wd / "config_gpu.yml")
    ARGS.log = ARGS.log or str(wd / "train_gpu.log")
    ARGS.out_onnx = ARGS.out_onnx or str(wd / "rec_plat.onnx")
    ARGS.dict = ARGS.dict or str(wd / "dataset_ocr" / "charset_nospace.txt")

    print(f"trainer server di http://{ARGS.host}:{ARGS.port} | workdir={ARGS.workdir} | auth={'token' if ARGS.token else 'TIDAK ADA'}", flush=True)
    if not ARGS.no_autostart and not model_ready():
        code, obj = start_training()
        print("autostart:", obj.get("message"), flush=True)
    ThreadingHTTPServer((ARGS.host, ARGS.port), Handler).serve_forever()


if __name__ == "__main__":
    main()
