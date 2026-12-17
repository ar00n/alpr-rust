import { useEffect, useState } from 'react';

export interface DetectionUpdate {
  camera_id: number;
  track_id: number;
  bbox: [number, number, number, number];
  confidence: number;
  plate?: string | null;
  timestamp: string;
}

export type DetectionByCamera = Record<number, DetectionUpdate>;

const STALE_MS = 1500;

function isValidDetection(value: unknown): value is DetectionUpdate {
  if (!value || typeof value !== 'object') return false;
  const item = value as Partial<DetectionUpdate>;
  return (
    Number.isFinite(item.camera_id) &&
    Number.isFinite(item.track_id) &&
    Array.isArray(item.bbox) &&
    item.bbox.length === 4 &&
    item.bbox.every((n) => typeof n === 'number' && Number.isFinite(n)) &&
    typeof item.confidence === 'number' &&
    typeof item.timestamp === 'string'
  );
}

export function useDetectionOverlay(): DetectionByCamera {
  const [detections, setDetections] = useState<DetectionByCamera>({});

  useEffect(() => {
    const token = localStorage.getItem('token');
    const key = localStorage.getItem('display_key');
    if (!token && !key) return;

    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const credential = token
      ? `token=${encodeURIComponent(token)}`
      : `key=${encodeURIComponent(key ?? '')}`;
    const socket = new WebSocket(
      `${protocol}//${window.location.hostname}:${window.location.port}/api/ws?${credential}`,
    );

    socket.onmessage = (event) => {
      try {
        const message = JSON.parse(event.data) as { type?: string; data?: unknown };
        if (message.type !== 'detection' || !isValidDetection(message.data)) return;
        const detection = message.data;
        setDetections((current) => ({ ...current, [detection.camera_id]: detection }));
      } catch {
        // Abaikan payload WebSocket yang bukan format deteksi.
      }
    };

    const cleanup = window.setInterval(() => {
      const cutoff = Date.now() - STALE_MS;
      setDetections((current) => {
        const next: DetectionByCamera = {};
        for (const [cameraId, detection] of Object.entries(current)) {
          if (Date.parse(detection.timestamp) >= cutoff) next[Number(cameraId)] = detection;
        }
        return next;
      });
    }, 500);

    return () => {
      window.clearInterval(cleanup);
      socket.close();
    };
  }, []);

  return detections;
}
