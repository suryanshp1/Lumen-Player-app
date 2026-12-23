export function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '00:00';
  const total = Math.floor(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '—';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(idx >= 2 ? 1 : 0)} ${units[idx]}`;
}

export function resolutionLabel(w: number, h: number): string {
  if (w >= 7000 || h >= 4000) return '8K UHD';
  if (w >= 3800 || h >= 2100) return '4K UHD';
  if (w >= 2500 || h >= 1400) return '1440p';
  if (w >= 1900 || h >= 1000) return '1080p';
  if (w >= 1200 || h >= 700) return '720p';
  if (w > 0 && h > 0) return `${w}×${h}`;
  return '';
}

export function basename(path: string): string {
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

export function posterHue(seed: string): [string, string] {
  let hash = 0;
  for (let i = 0; i < seed.length; i++) {
    hash = (hash * 31 + seed.charCodeAt(i)) | 0;
  }
  // Neutral graphite steps only: variety by value, never by hue.
  const palette: [string, string][] = [
    ['#1c1c1e', '#141415'],
    ['#202022', '#161617'],
    ['#19191a', '#121213'],
    ['#232325', '#18181a'],
  ];
  return palette[Math.abs(hash) % palette.length];
}

export function formatRelativeTime(
  unixSec: number,
  nowSec = Math.floor(Date.now() / 1000)
): string {
  const diff = Math.max(0, nowSec - unixSec);
  if (diff < 60) return 'Just now';
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 604800) return `${Math.floor(diff / 86400)}d ago`;
  return new Date(unixSec * 1000).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
  });
}

export type HistoryDateGroup = 'Today' | 'Yesterday' | 'This week' | 'Earlier';

export function historyDateGroup(unixSec: number, now = new Date()): HistoryDateGroup {
  const startOfToday =
    new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() / 1000;
  if (unixSec >= startOfToday) return 'Today';
  if (unixSec >= startOfToday - 86400) return 'Yesterday';
  if (unixSec >= startOfToday - 86400 * 6) return 'This week';
  return 'Earlier';
}

export const EQ_BAND_LABELS = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];

export const EQ_PRESETS: Record<string, number[]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  Cinema: [3.5, 2.5, 1.0, -0.5, 0, 1.0, 2.0, 1.5, 2.5, 2.0],
  Voice: [-2.0, -1.5, 0, 1.5, 3.0, 4.0, 3.5, 1.5, 0, -1.0],
  Music: [3.0, 2.0, 1.0, 0, -0.5, 0.5, 1.5, 2.5, 3.0, 2.5],
  Night: [-4.0, -2.5, -1.0, 1.0, 2.5, 3.0, 2.0, 0, -1.5, -3.0],
};
