# ALPR Runtime Optimization Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add repeatable runtime measurement without changing the proven ALPR behavior.

**Architecture:** A standalone POSIX shell benchmark polls the existing public health endpoint, extracts safe operational metrics with Python, and returns a useful exit status. No backend inference path is modified.

**Tech Stack:** Bash, curl, Python 3, existing Rust/Axum health endpoint.

**Spec:** `docs/superpowers/specs/2026-12-15-alpr-runtime-optimization-design.md`

## Global Constraints

- Do not expose RTSP credentials or full RTSP URLs.
- Preserve existing API compatibility and inference behavior.
- Do not change model, thresholds, FPS, or hardware acceleration defaults in this change.
- Verify with fresh commands before claiming completion.

---

### Task 1: Add the repeatable runtime benchmark

**Files:**
- Create: `tools/benchmark_runtime.sh`
- Modify: `README.md`

**Interfaces:**
- Consumes: `HEALTH_URL` (default `http://localhost:8888/api/health`), `DURATION_SECS` (default `60`), and `INTERVAL_SECS` (default `5`).
- Produces: stdout summary with sample count, camera health, drop percentage, queue p95, inference p95, and exit code 0 only when samples are valid and cameras remain healthy.

- [ ] **Step 1: Write the failing self-check**

Run the not-yet-created script with `--help` and confirm the command fails because the file does not exist.

- [ ] **Step 2: Implement the smallest script**

Use `curl --fail --silent --show-error` and a Python parser. Keep only the fields needed for the report; never print URLs or credentials. Validate positive duration/interval and ensure at least one sample is collected.

- [ ] **Step 3: Add usage documentation**

Document short and full benchmark commands in `README.md`, including that it measures runtime capacity and does not measure OCR ground-truth accuracy.

- [ ] **Step 4: Verify the script**

Run shell syntax validation, `--help`, a short benchmark, and three repeated short benchmarks against the running service.

- [ ] **Step 5: Commit only this task**

Stage the new benchmark, README section, and the approved design/plan documents without staging unrelated pre-existing changes.

### Task 2: Runtime verification checkpoint

**Files:**
- No production source changes.

- [ ] **Step 1: Run Docker backend build**

Build the backend image to validate the existing Rust source in the supported Linux toolchain.

- [ ] **Step 2: Re-check health after repeated benchmarks**

Confirm all cameras are healthy, frame drops remain acceptable, and the API remains responsive.

- [ ] **Step 3: Report whether hardware replacement is justified**

Use measured p95 queue/inference latency and drop percentage; do not infer a hardware need from OCR rejection counts alone.
