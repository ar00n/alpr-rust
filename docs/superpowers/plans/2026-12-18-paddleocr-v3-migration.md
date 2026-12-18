# PaddleOCR v3 Experimental Migration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Validate PaddleOCR v3 as an isolated training/export path for an Indonesian plate OCR ONNX model without changing production until it passes runtime and accuracy gates.

**Architecture:** Keep the current PaddleOCR 2.7/Paddle 2.6.2 path intact. Add a separate v3 experiment entry point and artifact naming, reuse the verified History ZIP dataset builder, and validate the exported ONNX through the existing Rust recognizer and Docker build before any model selection change.

**Tech Stack:** PaddleOCR 3.8, PaddleX/PaddlePaddle compatible with upstream requirements, Python 3.11/3.12 experiment environment, ONNX, Rust `ort`, Python dataset tooling, Docker.

**Spec:** `docs/superpowers/specs/2026-12-18-paddleocr-v3-migration-design.md`

## Global Constraints

- Production model and runtime remain unchanged until all gates pass.
- Verified operator labels only; `?` labels are excluded.
- The Rust OCR decoder and preprocessing must be tested against the exported model.
- Every generated model must have a matching dictionary and explicit model ID.
- No credentials, runtime database, or generated model artifacts are committed.
- Failed experiments must leave a written reason and preserve rollback.

---

### Task 1: Record the current baseline

**Files:**
- Create: `docs/TRAIN_OCR_V3_EXPERIMENT.md`
- Read: `docs/TRAIN_OCR.md`, `tools/ocr_train/build_colab_dataset.py`, `backend/src/lpr/recognition.rs`

- [ ] **Step 1: Record current production baseline**

Document the currently active model path from backend logs/config, model input shape, channel order, normalization, alphabet/dictionary, and the exact Rust inference command/container build used as the baseline.

- [ ] **Step 2: Record the comparison protocol**

Document the crop fixture format, operator-truth source, character accuracy, full-plate accuracy, invalid-output rate, and per-crop latency metrics.

- [ ] **Step 3: Verify no runtime model is changed**

Run:

```bash
git diff -- backend/models docs/TRAIN_OCR.md tools/ocr_train
```

Expected: no production model or existing training path is changed by this task.

- [ ] **Step 4: Commit**

```bash
git add docs/TRAIN_OCR_V3_EXPERIMENT.md
git commit -m "docs: define PaddleOCR v3 experiment baseline"
```

### Task 2: Add an isolated PaddleOCR v3 environment probe

**Files:**
- Create: `tools/ocr_train/paddleocr_v3_probe.py`
- Modify: `docs/TRAIN_OCR_V3_EXPERIMENT.md`
- Test: `tools/ocr_train/test_paddleocr_v3_probe.py`

**Interfaces:**
- `probe_environment() -> dict[str, str]`
- The probe reports Python, PaddleOCR, PaddleX, PaddlePaddle, and CUDA availability without importing the production backend.

- [ ] **Step 1: Write the failing test**

```python
def test_probe_reports_required_keys():
    from paddleocr_v3_probe import probe_environment

    result = probe_environment()
    assert "python" in result
    assert "paddleocr" in result
    assert "paddlepaddle" in result
```

- [ ] **Step 2: Run the test in the experiment environment**

Run:

```bash
python -m pytest tools/ocr_train/test_paddleocr_v3_probe.py -q
```

Expected: FAIL until the probe module exists.

- [ ] **Step 3: Implement the probe**

Use guarded imports and return `missing` rather than installing packages or changing the host environment. Keep dependency installation in the Colab/experiment setup cell.

- [ ] **Step 4: Run the test again**

Expected: PASS in the v3 environment; a controlled `missing` result is acceptable on the host without PaddleOCR installed.

- [ ] **Step 5: Commit**

```bash
git add tools/ocr_train/paddleocr_v3_probe.py tools/ocr_train/test_paddleocr_v3_probe.py docs/TRAIN_OCR_V3_EXPERIMENT.md
git commit -m "feat: add isolated PaddleOCR v3 environment probe"
```

### Task 3: Add the v3 dataset/config experiment entry point

**Files:**
- Create: `tools/ocr_train/rec_ppocr_v3_en_plat.yml`
- Create: `tools/ocr_train/run_paddleocr_v3_experiment.py`
- Modify: `docs/TRAIN_OCR_V3_EXPERIMENT.md`
- Test: `tools/ocr_train/test_paddleocr_v3_experiment.py`

**Interfaces:**
- `validate_dataset_labels(path: str) -> tuple[int, list[str]]`
- `build_v3_config(dataset_dir: str, output_dir: str) -> str`
- `validate_dataset_labels` rejects labels containing `?`, empty labels, and labels outside the Indonesian plate pattern.

- [ ] **Step 1: Write failing label-validation tests**

```python
def test_rejects_question_mark_labels(tmp_path):
    labels = tmp_path / "labels.txt"
    labels.write_text("images/a.webp\tB123?XYZ\n", encoding="utf-8")

    from run_paddleocr_v3_experiment import validate_dataset_labels

    count, errors = validate_dataset_labels(str(labels))
    assert count == 0
    assert errors
```

- [ ] **Step 2: Run the focused test**

Expected: FAIL until the experiment helper exists.

- [ ] **Step 3: Implement the validator and config builder**

Reuse the existing History ZIP dataset output. Do not duplicate dataset splitting logic. Keep the v3 config in a new file and use a model/dictionary output name distinct from `rec_plat.onnx`.

- [ ] **Step 4: Run the focused test and a real History ZIP fixture**

Expected: PASS, with a report of accepted and rejected labels.

- [ ] **Step 5: Commit**

```bash
git add tools/ocr_train/rec_ppocr_v3_en_plat.yml tools/ocr_train/run_paddleocr_v3_experiment.py tools/ocr_train/test_paddleocr_v3_experiment.py docs/TRAIN_OCR_V3_EXPERIMENT.md
git commit -m "feat: add isolated PaddleOCR v3 plate training entry point"
```

### Task 4: Add v3 export and ONNX contract validation

**Files:**
- Create: `tools/ocr_train/export_paddleocr_v3_onnx.py`
- Create: `tools/ocr_train/test_paddleocr_v3_onnx.py`
- Modify: `docs/TRAIN_OCR_V3_EXPERIMENT.md`

**Interfaces:**
- `inspect_onnx(path: str) -> dict[str, object]`
- `validate_onnx_contract(path: str, dictionary_path: str) -> None`

- [ ] **Step 1: Write failing contract tests**

```python
def test_rejects_missing_dictionary(tmp_path):
    model = tmp_path / "rec_plat_v3.onnx"
    model.write_bytes(b"not an onnx model")

    from export_paddleocr_v3_onnx import validate_onnx_contract

    try:
        validate_onnx_contract(str(model), str(tmp_path / "missing.txt"))
    except ValueError:
        return
    raise AssertionError("expected invalid artifact to be rejected")
```

- [ ] **Step 2: Run the test and verify the expected failure**

Expected: FAIL until the validator exists.

- [ ] **Step 3: Implement export wrapper and contract checks**

The checks must report model input dimensions, output dimensions, vocabulary size, dictionary length, and whether the output is compatible with the existing Rust CTC decoder. Do not replace the existing exporter.

- [ ] **Step 4: Run against a real exported artifact**

Expected: PASS only when the model and dictionary agree and the output shape is supported.

- [ ] **Step 5: Commit**

```bash
git add tools/ocr_train/export_paddleocr_v3_onnx.py tools/ocr_train/test_paddleocr_v3_onnx.py docs/TRAIN_OCR_V3_EXPERIMENT.md
git commit -m "feat: validate PaddleOCR v3 ONNX contract"
```

### Task 5: Add Rust/Docker smoke validation for the candidate model

**Files:**
- Create: `tools/ocr_train/validate_candidate_model.py`
- Modify: `docs/TRAIN_OCR_V3_EXPERIMENT.md`
- Do not modify: production model selection/config

- [ ] **Step 1: Run Python ONNX inference on fixed crops**

Record decoded text, confidence, and latency for the v3 candidate.

- [ ] **Step 2: Build the backend image with the candidate mounted or copied only in the experiment workspace**

Run:

```bash
docker compose build backend
```

Expected: build succeeds without changing the production volume or selected model.

- [ ] **Step 3: Run Rust inference smoke test**

Use the existing probe tooling and candidate model/dictionary paths. Confirm the Rust output is non-empty and the process remains healthy.

- [ ] **Step 4: Record failures without changing production**

Write the exact error, model shape, preprocessing difference, or exporter incompatibility to `docs/TRAIN_OCR_V3_EXPERIMENT.md`.

- [ ] **Step 5: Commit**

```bash
git add tools/ocr_train/validate_candidate_model.py docs/TRAIN_OCR_V3_EXPERIMENT.md
git commit -m "test: validate candidate PaddleOCR v3 model in Rust path"
```

### Task 6: Benchmark and make the go/no-go decision

**Files:**
- Create: `tools/ocr_train/benchmark_ocr_candidates.py`
- Create: `docs/TRAIN_OCR_V3_RESULT.md`
- Modify: `docs/TRAIN_OCR_V3_EXPERIMENT.md`

- [ ] **Step 1: Run the same labeled crop set through all candidates**

Compare the active legacy model, candidate v3 model, and FastALPR OCR using identical images.

- [ ] **Step 2: Calculate acceptance metrics**

Report full-plate exact accuracy, per-character accuracy, invalid format rate, unknown-character rate, p50 latency, p95 latency, and sample count.

- [ ] **Step 3: Apply the deployment gate**

Deploy the candidate only if it loads in Rust and is at least as accurate as the current model on the labeled set without unacceptable p95 latency. Otherwise leave production unchanged.

- [ ] **Step 4: If passed, install as selectable model**

Use the existing OCR model installation/selection workflow and keep the legacy model selectable for rollback. Do not overwrite the legacy artifact.

- [ ] **Step 5: Build and verify production containers**

Run:

```bash
docker compose build backend frontend
docker compose up -d backend frontend
curl -f http://localhost:8888/api/health
```

Expected: HTTP 200, all cameras healthy, and model ID visible in diagnostics/history.

- [ ] **Step 6: If failed, document and stop**

Record the reason in `docs/TRAIN_OCR_V3_RESULT.md`; do not deploy the candidate.

- [ ] **Step 7: Commit the decision record**

```bash
git add tools/ocr_train/benchmark_ocr_candidates.py docs/TRAIN_OCR_V3_RESULT.md docs/TRAIN_OCR_V3_EXPERIMENT.md
git commit -m "docs: record PaddleOCR v3 benchmark decision"
```
