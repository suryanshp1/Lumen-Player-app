import type { AspectRatioPreset, FitMode, GestureConfig } from './types';

const STORAGE_KEY = 'lumen.gestureConfig';

export const DEFAULT_GESTURE_CONFIG: GestureConfig = {
  scrollVolumeBrightness: true,
  scrollSeek: true,
  dragSeekAndLevels: true,
  pinchZoom: true,
  holdSpeedBoost: true,
  invertScrollSeek: false,
};

export function loadGestureConfig(): GestureConfig {
  if (typeof localStorage === 'undefined') return { ...DEFAULT_GESTURE_CONFIG };
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_GESTURE_CONFIG };
    const parsed = JSON.parse(raw) as Partial<GestureConfig>;
    return { ...DEFAULT_GESTURE_CONFIG, ...parsed };
  } catch {
    return { ...DEFAULT_GESTURE_CONFIG };
  }
}

export function saveGestureConfig(cfg: GestureConfig): void {
  if (typeof localStorage === 'undefined') return;
  localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
}

export const ASPECT_RATIO_OPTIONS: { id: AspectRatioPreset; label: string }[] = [
  { id: 'no', label: 'Auto (Source)' },
  { id: '16:9', label: '16:9' },
  { id: '16:10', label: '16:10' },
  { id: '4:3', label: '4:3' },
  { id: '21:9', label: '21:9' },
  { id: '2.35:1', label: '2.35:1' },
  { id: '2.39:1', label: '2.39:1' },
  { id: '1.85:1', label: '1.85:1' },
  { id: '1:1', label: '1:1' },
  { id: '9:16', label: '9:16' },
];

export const FIT_MODE_OPTIONS: { id: FitMode; label: string }[] = [
  { id: 'fit', label: 'Fit' },
  { id: 'fill', label: 'Fill (Crop)' },
  { id: 'stretch', label: 'Stretch' },
];

export function aspectRatioDisplayLabel(ratio: AspectRatioPreset): string {
  return ASPECT_RATIO_OPTIONS.find((o) => o.id === ratio)?.label ?? 'Auto (Source)';
}

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 0;
  return Math.max(-1.0, Math.min(2.0, zoom));
}

export function pinchScaleToZoom(startZoom: number, scale: number): number {
  if (!Number.isFinite(scale) || scale <= 0) return clampZoom(startZoom);
  // libmpv video-zoom is logarithmic base-2: zoom + 1 doubles rendered size.
  return clampZoom(startZoom + Math.log2(scale));
}

export function zoomDisplayLabel(zoom: number): string {
  return `${Math.pow(2, zoom).toFixed(2)}×`;
}
