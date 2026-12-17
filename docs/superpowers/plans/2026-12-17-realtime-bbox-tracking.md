# Realtime Bounding Box Tracking Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Stream normalized tracked plate boxes to both operator views without changing ALPR decisions.

**Architecture:** Add a pure Rust IoU tracker per camera in the inference worker, publish presentation-only detection updates on a dedicated broadcast channel, and extend the existing authenticated WebSocket with a second receiver. React stores the latest box per camera and renders it over each MJPEG/WebP tile.

**Tech Stack:** Rust, Axum WebSocket, Tokio broadcast, React/TypeScript, CSS.

**Spec:** `docs/superpowers/specs/2026-12-17-realtime-bbox-tracking-design.md`

## Global Constraints

- Preserve the existing `PlateRead` WebSocket JSON shape.
- Never use tracker output for voting, persistence, webhook, or gate decisions.
- Normalize bbox to percentages before crossing the API boundary.
- Ignore malformed frontend messages and expire stale boxes.
- Do not expose RTSP credentials.

---

### Task 1: Implement and test IoU tracker

**Files:**
- Create: `backend/src/lpr/tracker.rs`
- Modify: `backend/src/lpr/mod.rs`
- Test: `backend/src/lpr/tracker.rs` unit tests

- [ ] Write failing tests for matching, new tracks, and expiry.
- [ ] Run the focused Rust tests and observe the expected missing implementation failure.
- [ ] Implement greedy IoU matching with a stable ID, configurable internal constants, and short missed-frame expiry.
- [ ] Re-run focused tests and then all backend tests in the supported Docker toolchain.

### Task 2: Publish realtime detection messages

**Files:**
- Modify: `backend/src/models.rs`, `backend/src/state.rs`, `backend/src/main.rs`, `backend/src/lpr/system.rs`

- [ ] Add a serializable detection payload containing camera ID, track ID, normalized bbox, confidence, optional plate, and timestamp.
- [ ] Create a bounded `broadcast::Sender<DetectionUpdate>` and pass it to the LPR worker/state.
- [ ] Publish recognized candidate boxes after size filtering; keep existing voting/persistence paths unchanged.
- [ ] Keep messages presentation-only and non-blocking.

### Task 3: Extend authenticated WebSocket

**Files:**
- Modify: `backend/src/handlers/ws.rs`

- [ ] Subscribe to both plate and detection channels.
- [ ] Send detection messages as `{ "type": "detection", "data": ... }` while sending existing plate reads unchanged.
- [ ] Handle closed/lagged broadcast receivers without crashing the connection.

### Task 4: Render tracked boxes in both views

**Files:**
- Modify: `frontend/src/components/LiveView.tsx`, `frontend/src/components/Display.tsx`, `frontend/src/components/scan-overlay.tsx`
- Create: `frontend/src/hooks/useDetectionOverlay.ts`
- Test: `frontend/lib/detection-overlay.test.ts`

- [ ] Add a small WebSocket hook that merges detection updates by camera ID and removes stale boxes.
- [ ] Write failing pure helper tests for malformed payload and expiry behavior.
- [ ] Implement the helper/hook and pass the current box to both tile components.
- [ ] Render a positioned bbox with track label/confidence and retain scan beam/flash.
- [ ] Ignore malformed or unknown WebSocket messages.

### Task 5: Verification and deployment

- [ ] Run focused Rust and frontend tests.
- [ ] Build backend and frontend Docker images.
- [ ] Restart frontend/backend only after successful builds.
- [ ] Check health, camera status, and WebSocket/API reachability.
- [ ] Run the existing runtime benchmark and confirm no frame drops/regression.
- [ ] Commit only tracker feature files, preserving unrelated working-tree changes.
