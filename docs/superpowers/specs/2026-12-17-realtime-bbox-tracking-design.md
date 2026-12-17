# Realtime Bounding Box Tracking Design

## Goal
Show a live bounding box that follows recognized plate detections in Live View and Display without changing OCR voting or gate decisions.

## Design
The Rust inference worker publishes lightweight per-frame recognized-plate detections through a dedicated broadcast channel. A small IoU tracker assigns stable track IDs per camera, matches boxes across frames, and expires unmatched tracks quickly. The existing plate-event WebSocket stream remains compatible; detection messages use a separate `type: detection` envelope on the same authenticated WebSocket.

Bounding boxes are normalized to percentages at publish time, so frontend overlays work across camera resolutions. Confirmed history events continue to drive the existing detection flash; realtime detection messages drive the moving box.

## Safety
- Tracker is presentation-only and never controls OCR voting, persistence, webhook, or gate behavior.
- Messages are bounded by broadcast capacity; stale visual updates may be dropped without affecting ALPR decisions.
- Frontend ignores malformed/unknown messages and clears stale boxes after a short timeout.
- Existing plate WebSocket payload shape remains unchanged.

## Acceptance criteria
- Backend tracker has unit tests for match, new track, and expiry.
- WebSocket sends detection messages with camera ID, track ID, normalized bbox, confidence, and optional plate text.
- Live View and Display render the latest bbox per camera and retain scan animation.
- Frontend build and backend Docker build pass.
- Existing health endpoint reports healthy cameras after deployment.
