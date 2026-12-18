import { useQuery } from '@tanstack/react-query';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';

/** Baris API /api/cameras (belum ada di client orval yang di-generate). */
export interface Camera {
  id: number;
  name: string;
  rtsp_url: string;
  fps: number;
  enabled: boolean;
  running: boolean;
  /** "x1,y1,x2,y2" persen (0-100). null = seluruh frame. */
  roi?: string | null;
  /** Area yang diabaikan (kotak): "x1,y1,x2,y2;..." persen. null = tidak ada. */
  exclude_zones?: string | null;
  /** Area yang diabaikan (poligon bebas): "x,y;x,y;x,y|..." persen. null = tidak ada. */
  exclude_polygons?: string | null;
  /** Mesin LPR: "rust" | "fastalpr" | "fastalpr-ocr" | null = ikut global. */
  lpr_engine?: string | null;
  /** Umur frame terakhir (detik). null kalau kamera tidak berjalan. */
  last_frame_age_secs?: number | null;
  /** Tampilkan zoom area ROI kamera ini di layar kios. */
  display_zoom?: boolean;
  /** Gabungkan kandidat OCR menjadi satu transaksi final per kendaraan. */
  batch_enabled: boolean;
  /** Jeda tanpa kandidat sebelum batch ditutup (detik). */
  batch_idle_secs: number;
}

export interface CameraPayload {
  name: string;
  rtsp_url: string;
  fps: number;
  enabled: boolean;
  roi?: string | null;
  exclude_zones?: string | null;
  exclude_polygons?: string | null;
  lpr_engine?: string | null;
  display_zoom?: boolean;
  batch_enabled?: boolean;
  batch_idle_secs?: number;
}

export const camerasApi = {
  list: () => AXIOS_INSTANCE.get<Camera[]>('/api/cameras').then((r) => r.data),
  create: (payload: CameraPayload) =>
    AXIOS_INSTANCE.post<Camera>('/api/cameras', payload).then((r) => r.data),
  update: (id: number, payload: CameraPayload) =>
    AXIOS_INSTANCE.put<Camera>(`/api/cameras/${id}`, payload).then((r) => r.data),
  remove: (id: number) => AXIOS_INSTANCE.delete(`/api/cameras/${id}`).then((r) => r.data),
  /** Satu frame JPEG terakhir, untuk pemilih ROI. */
  frame: (id: number) =>
    AXIOS_INSTANCE.get(`/api/cameras/${id}/frame`, { responseType: 'blob' }).then(
      (r) => r.data as Blob,
    ),
};

export const cameraKeys = {
  list: ['cameras'] as const,
};

export function useCameras(enabled = true) {
  return useQuery({
    queryKey: cameraKeys.list,
    queryFn: camerasApi.list,
    enabled,
    refetchInterval: 15_000,
  });
}
