# ALPR Runtime Optimization Design

## Goal
Measure the existing ALPR pipeline repeatedly and expose enough runtime evidence to decide whether software tuning or hardware replacement is justified.

## Scope
- Add a repeatable local benchmark for `/api/health`.
- Preserve current detection, OCR, camera, queue, and webhook behavior.
- Do not change model, camera FPS, thresholds, or hardware acceleration defaults without benchmark evidence.

## Current baseline
The running service currently reports five healthy cameras, zero dropped frames, near-zero queue latency, and approximately 55 ms inference latency in the observed sample. This means the first improvement should be measurement, not speculative tuning.

## Acceptance criteria
- Benchmark samples health metrics for a configurable duration and interval.
- It reports per-camera FPS, drop percentage, queue p95, inference p95, and status.
- It exits non-zero when the API is unreachable or a camera is unhealthy, unless explicitly requested otherwise.
- It does not print credentials or full RTSP URLs.
- Existing application behavior remains unchanged.

## Verification
- Shell syntax check.
- Run a short benchmark against the running dashboard several times.
- Run backend formatting/check/build through Docker because the host Windows linker is not usable in this workspace.
- Re-check `/api/health` after the benchmark and confirm cameras remain healthy.
