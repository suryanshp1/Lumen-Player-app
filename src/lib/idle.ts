export const IDLE_HIDE_MS = {
  windowedPlaying: 1800,
  fullscreenPlaying: 2500,
  fullscreenPaused: 3000,
} as const;

export const POINTER_WAKE_DELTA_PX = 3;

export interface IdleContext {
  showHub: boolean;
  hasActiveMedia: boolean;
  isFullscreen: boolean;
  paused: boolean;
  inspectorOpen: boolean;
  hudPinned: boolean;
  oscPopoverOpen: boolean;
  contextMenuOpen: boolean;
  paletteOpen: boolean;
  urlModalOpen: boolean;
  dragging: boolean;
}

export interface Point2D {
  x: number;
  y: number;
}

/**
 * Returns the idle delay (ms) before hiding HUD chrome and cursor, or `null`
 * if controls must stay pinned visible in the current state.
 */
export function getIdleHideDelayMs(ctx: IdleContext): number | null {
  if (ctx.showHub || !ctx.hasActiveMedia) return null;
  if (ctx.inspectorOpen || ctx.hudPinned || ctx.oscPopoverOpen) return null;
  if (ctx.contextMenuOpen || ctx.paletteOpen || ctx.urlModalOpen || ctx.dragging) return null;

  if (ctx.isFullscreen) {
    return ctx.paused ? IDLE_HIDE_MS.fullscreenPaused : IDLE_HIDE_MS.fullscreenPlaying;
  }
  return ctx.paused ? null : IDLE_HIDE_MS.windowedPlaying;
}

/**
 * Filters out synthetic 0px pointermove/mousemove events emitted by WKWebView
 * during CSS transitions, layout shifts, or macOS Space animations.
 */
export function didPointerMove(
  prev: Point2D | null,
  next: Point2D,
  minDeltaPx = POINTER_WAKE_DELTA_PX
): boolean {
  if (!prev) return true;
  return Math.hypot(next.x - prev.x, next.y - prev.y) >= minDeltaPx;
}

export const DEFAULT_SUB_POS = 100;
export const SUB_OSC_GAP_PX = 18;

/**
 * Computes mpv's `sub-pos` (0..100, percentage of window height from top) so
 * bottom subtitles float cleanly above the visible FloatingOSC bar and drop
 * back to mpv's default bottom position (100) when the bar hides.
 */
export function computeSubtitlePos(
  oscBottomClearancePx: number,
  viewportHeightPx: number,
  oscVisible: boolean,
  gapPx = SUB_OSC_GAP_PX
): number {
  if (!oscVisible || viewportHeightPx <= 0 || oscBottomClearancePx <= 0) {
    return DEFAULT_SUB_POS;
  }
  const clearancePct = ((oscBottomClearancePx + gapPx) / viewportHeightPx) * 100;
  return Math.max(50, Math.min(98, Math.floor(DEFAULT_SUB_POS - clearancePct)));
}
