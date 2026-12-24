<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { open } from '@tauri-apps/plugin-dialog';
  import Icon from './components/Icon.svelte';
  import FloatingOSC from './components/FloatingOSC.svelte';
  import InspectorSheet from './components/InspectorSheet.svelte';
  import CommandPalette, { type PaletteAction } from './components/CommandPalette.svelte';
  import ContextMenu, { type ContextMenuItem } from './components/ContextMenu.svelte';
  import GestureOverlay from './components/GestureOverlay.svelte';
  import LibraryHub from './components/LibraryHub.svelte';
  import * as api from './lib/api';
  import { EQ_PRESETS, formatTime, resolutionLabel } from './lib/format';
  import { formatAudioTrackLabel, formatSubTrackLabel } from './lib/audioTracks';
  import {
    ASPECT_RATIO_OPTIONS,
    FIT_MODE_OPTIONS,
    aspectRatioDisplayLabel,
    clampZoom,
    loadGestureConfig,
    pinchScaleToZoom,
    saveGestureConfig,
    zoomDisplayLabel,
  } from './lib/gestures';
  import {
    computeSubtitlePos,
    DEFAULT_SUB_POS,
    didPointerMove,
    getIdleHideDelayMs,
    type Point2D,
  } from './lib/idle';
  import type {
    AspectRatioPreset,
    EqualizerConfig,
    FitMode,
    GestureConfig,
    GestureHudState,
    HardwareCapabilities,
    HubSection,
    InspectorTab,
    LibraryItem,
    MediaSegment,
    MediaServerConfig,
    PictureConfig,
    PlaybackTelemetry,
    RemoteMediaItem,
    ShortcutPreset,
    WatchHistoryEntry,
    WatchedFolder,
  } from './lib/types';

  const defaultTelemetry: PlaybackTelemetry = {
    path: null,
    title: '',
    position: 0,
    duration: 0,
    paused: true,
    idle: true,
    buffering: false,
    eof: false,
    volume: 100,
    muted: false,
    speed: 1,
    audio_delay: 0,
    sub_delay: 0,
    sub_scale: 1,
    cache_duration: 0,
    ab_loop_a: null,
    ab_loop_b: null,
    video: {
      width: 0,
      height: 0,
      fps: 0,
      codec: '',
      pixel_format: '',
      primaries: '',
      gamma: '',
      sig_peak: 0,
      hwdec: 'videotoolbox',
      is_hdr: false,
      dv_profile: null,
      bitrate_mbps: 0,
      dropped_frames: 0,
      rotate: 0,
    },
    audio: {
      codec: '',
      channels: 0,
      channel_layout: '',
      sample_rate: 0,
      output_driver: 'coreaudio',
      spdif_mode: '',
      device: 'auto',
    },
    tracks: [],
    chapters: [],
    current_sub_id: 0,
    secondary_sub_id: 0,
    current_audio_id: 0,
    aspect_ratio: 'no',
    fit_mode: 'fit',
    video_zoom: 0,
    mpv_api_version: '2.6',
    vo_backend: 'gpu-next',
    gpu_context: 'macvk',
  };

  let telemetry = $state<PlaybackTelemetry>(defaultTelemetry);
  let capabilities = $state<HardwareCapabilities | null>(null);
  let equalizer = $state<EqualizerConfig>({
    bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    preset: 'Flat',
    enabled: true,
    voice_boost: false,
    night_mode: false,
    spatial_mode: 'off',
    spatial_intensity: 0.65,
    spatial_upmix_stereo: true,
    spatial_bass_boost: false,
  });
  let picture = $state<PictureConfig>({
    brightness: 0,
    contrast: 0,
    saturation: 0,
    gamma: 0,
    hue: 0,
    sharpen: 0,
    deinterlace: false,
    deband: false,
    auto_crop: false,
    rotate: 0,
    shader_preset: 'none',
    eco_mode: false,
    hdr_subtitle_peak: 1.0,
    sdr_to_hdr: false,
  });

  let showHub = $state(true);
  let hubSection = $state<HubSection>('all');
  let inspectorTab = $state<InspectorTab>('none');
  let paletteOpen = $state(false);
  let urlModalOpen = $state(false);
  let urlInput = $state('');
  let incognito = $state(false);
  let pipActive = $state(false);
  let isFullscreen = $state(false);
  let shortcutPreset = $state<ShortcutPreset>(
    (() => {
      if (typeof localStorage === 'undefined') return 'lumen';
      const saved = localStorage.getItem('lumen.shortcutPreset');
      return saved === 'iina' || saved === 'mpv' || saved === 'vlc' ? saved : 'lumen';
    })()
  );
  let oscPopoverOpen = $state(false);
  let hudPinned = $state(false);
  let closePopoversSignal = $state(0);
  let gestureConfig = $state<GestureConfig>(loadGestureConfig());
  let gestureHud = $state<GestureHudState | null>(null);
  let contextMenu = $state<{ x: number; y: number } | null>(null);
  let canvasEl = $state<HTMLDivElement | null>(null);
  let gestureHudTimer: ReturnType<typeof setTimeout> | null = null;
  let holdBoostTimer: ReturnType<typeof setTimeout> | null = null;
  let holdBoostActive = false;
  let savedSpeedBeforeHold = 1;
  let wheelSeekAcc = 0;
  let lastWheelSeekMs = 0;
  let lastWheelVolMs = 0;
  let pinchStartZoom = 0;
  let lastPinchSendMs = 0;
  let localVolTarget = 100;
  let pointerDrag: {
    pointerId: number;
    startX: number;
    startY: number;
    lastX: number;
    lastY: number;
    axis: 'none' | 'h' | 'v';
    didDrag: boolean;
    startVol: number;
    seekDeltaAcc: number;
    lastSeekMs: number;
    lastLevelMs: number;
  } | null = null;
  let clickPauseTimer: ReturnType<typeof setTimeout> | null = null;
  let lastPausedState = true;
  let ambientMode = $state(true);
  let hudVisible = $state(true);
  let cursorHidden = $state(false);
  let dragHover = $state(false);
  let toastMessage = $state('');
  let toastTimer: ReturnType<typeof setTimeout> | null = null;
  let hideHudTimer: ReturnType<typeof setTimeout> | null = null;
  let lastPointerPos: Point2D | null = null;
  let lastFullscreenState: boolean | null = null;
  let lastBackendHudVisible: boolean | null = null;
  let lastBackendCursorHidden: boolean | null = null;
  let lastBackendSubPos: number | null = null;
  let oscBottomClearancePx = $state(114);
  let viewportHeightPx = $state(typeof window !== 'undefined' ? window.innerHeight : 760);

  let libraryItems = $state<LibraryItem[]>([]);
  let historyEntries = $state<WatchHistoryEntry[]>([]);
  let watchedFolders = $state<WatchedFolder[]>([]);
  let mediaServers = $state<MediaServerConfig[]>([]);
  let castProfiles = $state<any[]>([]);
  let activeSegments = $state<MediaSegment[]>([]);
  let syncingLibrary = $state(false);
  let lastLibrarySyncMs = 0;
  const AUTO_LIBRARY_SYNC_COOLDOWN_MS = 60_000;

  const activeSegment = $derived(
    activeSegments.find(
      (s) => telemetry.position >= s.start_sec && telemetry.position < s.end_sec - 1.5
    ) ?? null
  );

  const hasActiveMedia = $derived(Boolean(telemetry.path));
  const isPaused = $derived(telemetry.paused);
  const targetSubPos = $derived(
    showHub || !hasActiveMedia
      ? DEFAULT_SUB_POS
      : computeSubtitlePos(oscBottomClearancePx, viewportHeightPx, hudVisible)
  );
  const isDragging = $state({ active: false });
  const idleDelayMs = $derived(
    getIdleHideDelayMs({
      showHub,
      hasActiveMedia,
      isFullscreen,
      paused: isPaused,
      inspectorOpen: inspectorTab !== 'none',
      hudPinned,
      oscPopoverOpen,
      contextMenuOpen: Boolean(contextMenu),
      paletteOpen,
      urlModalOpen,
      dragging: isDragging.active,
    })
  );

  function showToast(msg: string) {
    toastMessage = msg;
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastMessage = '';
    }, 2400);
  }

  function showGestureHud(next: GestureHudState, ttlMs = 750) {
    gestureHud = next;
    if (gestureHudTimer) clearTimeout(gestureHudTimer);
    gestureHudTimer = setTimeout(() => {
      gestureHud = null;
      gestureHudTimer = null;
    }, ttlMs);
  }

  function updateGestureConfig(next: GestureConfig) {
    gestureConfig = next;
    saveGestureConfig(next);
  }

  function applyHudVisibility(nextHud: boolean, nextCursorHidden: boolean) {
    hudVisible = nextHud;
    cursorHidden = nextCursorHidden;
    if (api.isTauriRuntime()) {
      if (lastBackendHudVisible !== nextHud) {
        lastBackendHudVisible = nextHud;
        api.setHudVisible(nextHud).catch(() => {});
      }
      if (lastBackendCursorHidden !== nextCursorHidden) {
        lastBackendCursorHidden = nextCursorHidden;
        api.setCursorHidden(nextCursorHidden).catch(() => {});
      }
    }
  }

  function currentIdleDelayMs(): number | null {
    return getIdleHideDelayMs({
      showHub,
      hasActiveMedia,
      isFullscreen,
      paused: isPaused,
      inspectorOpen: inspectorTab !== 'none',
      hudPinned,
      oscPopoverOpen,
      contextMenuOpen: Boolean(contextMenu),
      paletteOpen,
      urlModalOpen,
      dragging: isDragging.active,
    });
  }

  function clearHideTimer() {
    if (hideHudTimer) {
      clearTimeout(hideHudTimer);
      hideHudTimer = null;
    }
  }

  function scheduleHudHide() {
    clearHideTimer();
    const delay = currentIdleDelayMs();
    if (delay === null) return;
    hideHudTimer = setTimeout(() => {
      hideHudTimer = null;
      if (currentIdleDelayMs() === null) return;
      applyHudVisibility(false, isFullscreen);
    }, delay);
  }

  function wakeHud(source: 'pointer' | 'input' = 'pointer') {
    const keepCursorHidden = source === 'input' && cursorHidden && isFullscreen;
    if (!hudVisible || (!keepCursorHidden && cursorHidden)) {
      applyHudVisibility(true, keepCursorHidden);
    }
    scheduleHudHide();
  }

  function bumpHud() {
    wakeHud('pointer');
  }

  function handleWindowPointerMove(e: PointerEvent) {
    const next = { x: e.clientX, y: e.clientY };
    if (showHub || !hasActiveMedia) {
      lastPointerPos = next;
      return;
    }
    if (!didPointerMove(lastPointerPos, next)) return;
    lastPointerPos = next;
    wakeHud('pointer');
  }

  function handleWindowBlur() {
    if (hideHudTimer) {
      clearTimeout(hideHudTimer);
      hideHudTimer = null;
    }
    if (cursorHidden) {
      applyHudVisibility(hudVisible, false);
    }
  }

  // IMPORTANT: Only depend on primitive derived state (idleDelayMs, isPaused, isFullscreen, showHub, hasActiveMedia)
  // so 15 Hz `telemetry = snap` updates NEVER clear and starve hideHudTimer.
  $effect(() => {
    const paused = isPaused;
    const fs = isFullscreen;
    const inHub = showHub;
    const active = hasActiveMedia;
    const delay = idleDelayMs;

    untrack(() => {
      if (inHub || !active) {
        clearHideTimer();
        if (!hudVisible || cursorHidden) {
          applyHudVisibility(true, false);
        }
        lastPausedState = paused;
        lastFullscreenState = fs;
        return;
      }

      if (lastFullscreenState !== null && fs !== lastFullscreenState) {
        lastFullscreenState = fs;
        lastPointerPos = null;
        hudPinned = false;
        applyHudVisibility(true, false);
        scheduleHudHide();
        lastPausedState = paused;
        return;
      }
      lastFullscreenState = fs;

      if (paused !== lastPausedState) {
        lastPausedState = paused;
        if (paused) {
          applyHudVisibility(true, false);
        }
        scheduleHudHide();
      } else if (delay !== null) {
        scheduleHudHide();
      } else {
        clearHideTimer();
      }
    });
  });

  // Sync libmpv primary subtitle vertical position so subtitles sit above FloatingOSC
  // when controls are visible and return to default (100) when hidden (VLC-style).
  $effect(() => {
    const pos = targetSubPos;
    if (!api.isTauriRuntime()) return;
    if (lastBackendSubPos !== pos) {
      lastBackendSubPos = pos;
      api.setSubPos(pos).catch(() => {});
    }
  });

  async function refreshHistory() {
    if (!api.isTauriRuntime()) return;
    try {
      historyEntries = await api.queryHistory('all', undefined, 200);
    } catch {
      // ignore
    }
  }

  async function refreshLibrary() {
    if (!api.isTauriRuntime()) return;
    try {
      const info = await api.bootstrap();
      watchedFolders = info.watched_folders;
      mediaServers = info.media_servers;
      libraryItems = await api.queryLibrary('all', '');
    } catch {
      // ignore
    }
  }

  function formatSyncSummary(added: number, updated: number, removed: number, skipped: number): string {
    const parts: string[] = [];
    if (added > 0) parts.push(`+${added} added`);
    if (updated > 0) parts.push(`${updated} updated`);
    if (removed > 0) parts.push(`${removed} removed`);
    if (skipped > 0) parts.push(`${skipped} offline skipped`);
    return parts.join(', ');
  }

  async function syncLibraryFiles(options: { manual?: boolean; force?: boolean } = {}) {
    const manual = Boolean(options.manual);
    if (!api.isTauriRuntime()) {
      if (manual) showToast('Library sync requires the macOS app');
      return;
    }
    if (!manual && !options.force && Date.now() - lastLibrarySyncMs < AUTO_LIBRARY_SYNC_COOLDOWN_MS) {
      return;
    }
    if (syncingLibrary) {
      if (manual) showToast('Library sync already in progress');
      return;
    }
    syncingLibrary = true;
    try {
      const res = await api.refreshLibrary();
      if (!res.already_running) {
        lastLibrarySyncMs = Date.now();
      }
      const changed = res.added > 0 || res.updated > 0 || res.removed > 0;
      if (changed || manual) {
        await refreshLibrary();
      }
      if (manual) {
        if (res.already_running) {
          showToast('Library sync already in progress');
        } else if (res.folders_scanned === 0 && res.folders_skipped === 0) {
          showToast('No watched folders to sync');
        } else if (!changed) {
          showToast(
            res.folders_skipped > 0
              ? `Library up to date (${res.folders_skipped} offline skipped)`
              : 'Library is up to date'
          );
        } else {
          showToast(`Synced: ${formatSyncSummary(res.added, res.updated, res.removed, res.folders_skipped)}`);
        }
      } else if (res.added > 0 || res.removed > 0) {
        showToast(`Library updated: ${formatSyncSummary(res.added, res.updated, res.removed, 0)}`);
      }
    } catch (e) {
      if (manual) showToast(`Sync failed: ${e}`);
    } finally {
      syncingLibrary = false;
    }
  }

  function handleWindowFocus() {
    if (!showHub && hasActiveMedia) {
      scheduleHudHide();
    }
    // Keep library fresh on refocus when browsing Library or idle/paused.
    if (showHub || !hasActiveMedia || isPaused) {
      syncLibraryFiles();
    }
  }

  function setShortcutPreset(preset: ShortcutPreset) {
    shortcutPreset = preset;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('lumen.shortcutPreset', preset);
    }
    showToast(`Shortcuts: ${preset.toUpperCase()}`);
  }

  function isSubtitlePath(p: string): boolean {
    return /\.(srt|ass|ssa|vtt|sub|sup)$/i.test(p.trim());
  }

  async function playMediaPath(target: string) {
    if (!api.isTauriRuntime()) {
      showToast(`Preview mode: ${target}`);
      return;
    }
    try {
      const res = await api.openMedia(target);
      activeSegments = [];
      showHub = false;
      wakeHud('pointer');
      if (res.resume_sec > 5) {
        showToast(`Resumed at ${Math.floor(res.resume_sec / 60)}m ${Math.floor(res.resume_sec % 60)}s`);
      } else if (res.subtitles_loaded > 0) {
        showToast(`Loaded ${res.subtitles_loaded} subtitle${res.subtitles_loaded > 1 ? 's' : ''}`);
      }
      refreshHistory();
    } catch (e) {
      showToast(`Playback error: ${e}`);
    }
  }

  async function playRemoteMedia(serverId: string, item: RemoteMediaItem) {
    if (!api.isTauriRuntime()) return;
    try {
      const segs = await api.playRemoteItem({
        serverId,
        itemId: item.id,
        streamUrl: item.stream_url,
        resumeSec: item.resume_sec,
        title: item.title,
        seriesName: item.series_name,
        season: item.season,
        episode: item.episode,
        year: item.year,
        durationSec: item.duration_sec,
        width: item.width,
        height: item.height,
        videoCodec: item.video_codec,
        audioCodec: item.audio_codec,
      });
      activeSegments = segs;
      showHub = false;
      wakeHud('pointer');
      showToast(
        segs.length > 0
          ? `Playing ${item.title} (${segs.length} skip marker${segs.length > 1 ? 's' : ''})`
          : `Playing ${item.title}`
      );
      refreshHistory();
    } catch (e) {
      showToast(`Direct play failed: ${e}`);
    }
  }

  async function replayHistoryItem(entry: WatchHistoryEntry, startOver: boolean) {
    if (!api.isTauriRuntime()) {
      showToast(`Preview mode: ${entry.title}`);
      return;
    }
    try {
      const replayed = await api.replayHistoryEntry(entry.target_key, startOver);
      showHub = false;
      wakeHud('pointer');
      if (replayed.kind === 'remote') {
        activeSegments = replayed.result.segments;
        if (!startOver && replayed.result.resume_sec > 5) {
          showToast(
            `Resumed ${replayed.result.title} at ${Math.floor(replayed.result.resume_sec / 60)}m ${Math.floor(replayed.result.resume_sec % 60)}s`
          );
        } else {
          showToast(`Playing ${replayed.result.title}`);
        }
      } else {
        activeSegments = [];
        if (!startOver && replayed.result.resume_sec > 5) {
          showToast(
            `Resumed at ${Math.floor(replayed.result.resume_sec / 60)}m ${Math.floor(replayed.result.resume_sec % 60)}s`
          );
        }
      }
      refreshHistory();
    } catch (e) {
      showToast(`${e}`);
    }
  }

  async function openFileDialog() {
    if (!api.isTauriRuntime()) {
      showToast('Native file picker requires the macOS app');
      return;
    }
    const selected = await open({
      multiple: false,
      filters: [
        {
          name: 'Video & Disc Images',
          extensions: ['mkv', 'mp4', 'm4v', 'mov', 'avi', 'webm', 'flv', 'wmv', 'ts', 'm2ts', 'vob', 'ogv', 'iso'],
        },
      ],
    });
    if (typeof selected === 'string') {
      await playMediaPath(selected);
    }
  }

  async function submitUrl() {
    const trimmed = urlInput.trim();
    if (!trimmed) return;
    urlModalOpen = false;
    await playMediaPath(trimmed);
    urlInput = '';
  }

  async function setFullscreenSafe(target?: boolean) {
    if (!api.isTauriRuntime()) {
      try {
        const fsNow = Boolean(document.fullscreenElement);
        const next = target ?? !fsNow;
        if (next && !fsNow) {
          await document.documentElement.requestFullscreen();
        } else if (!next && fsNow) {
          await document.exitFullscreen();
        }
      } catch {
        // ignore browser fullscreen denial
      }
      return;
    }
    try {
      const current = await api.isFullscreen();
      const next = target ?? !current;
      if (next && pipActive) {
        pipActive = false;
      }
      if (next !== current) {
        await api.setFullscreen(next);
      } else {
        isFullscreen = current;
      }
    } catch (e) {
      showToast(`Full screen failed: ${e}`);
    }
  }

  async function toggleFullscreen() {
    await setFullscreenSafe();
  }

  async function togglePip() {
    if (api.isTauriRuntime()) {
      const isFs = await api.isFullscreen().catch(() => false);
      if (isFs && !pipActive) {
        await setFullscreenSafe(false);
        showToast('Exit full screen to open mini-player');
        return;
      }
      pipActive = !pipActive;
      if (pipActive) {
        inspectorTab = 'none';
        closePopoversSignal++;
      }
      try {
        await api.setPipMode(pipActive);
      } catch (e) {
        pipActive = !pipActive;
        showToast(`Mini-player failed: ${e}`);
        return;
      }
    } else {
      pipActive = !pipActive;
    }
    showToast(pipActive ? 'Mini-player enabled' : 'Mini-player closed');
  }

  function triggerClickPause() {
    if (!hasActiveMedia || inspectorTab !== 'none' || !api.isTauriRuntime()) return;
    if (clickPauseTimer) clearTimeout(clickPauseTimer);
    clickPauseTimer = setTimeout(() => {
      clickPauseTimer = null;
      api.togglePause().catch(() => {});
    }, 220);
  }

  function handleCanvasDoubleClick(e: MouseEvent) {
    if (e.button !== 0 || contextMenu) return;
    if (clickPauseTimer) {
      clearTimeout(clickPauseTimer);
      clickPauseTimer = null;
    }
    toggleFullscreen();
  }

  function applyLocalVolume(nextVol: number, showHud = true) {
    const clamped = Math.max(0, Math.min(400, Math.round(nextVol)));
    localVolTarget = clamped;
    if (showHud) {
      showGestureHud({
        icon: clamped === 0 ? 'mute' : 'volume',
        label: 'Volume',
        value: `${clamped}%`,
        progress: Math.min(100, (clamped / 100) * 100),
      });
    }
    if (api.isTauriRuntime()) {
      api.setVolume(clamped).catch(() => {});
      if (telemetry.muted && clamped > 0) {
        api.setMuted(false).catch(() => {});
      }
    }
  }

  function handleCanvasPointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    if (contextMenu) {
      contextMenu = null;
      return;
    }
    if (oscPopoverOpen) {
      closePopoversSignal++;
      return;
    }
    if (!hasActiveMedia || inspectorTab !== 'none') return;

    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture?.(e.pointerId);
    localVolTarget = telemetry.volume;
    pointerDrag = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      lastX: e.clientX,
      lastY: e.clientY,
      axis: 'none',
      didDrag: false,
      startVol: telemetry.volume,
      seekDeltaAcc: 0,
      lastSeekMs: 0,
      lastLevelMs: 0,
    };
    isDragging.active = true;

    if (gestureConfig.holdSpeedBoost && api.isTauriRuntime() && !telemetry.paused) {
      if (holdBoostTimer) clearTimeout(holdBoostTimer);
      holdBoostTimer = setTimeout(() => {
        holdBoostTimer = null;
        if (pointerDrag && !pointerDrag.didDrag) {
          holdBoostActive = true;
          savedSpeedBeforeHold = telemetry.speed;
          api.setSpeed(2.0).catch(() => {});
          showGestureHud({ icon: 'fast-forward', label: 'Hold speed', value: '2.0×' }, 5000);
        }
      }, 450);
    }
  }

  function handleCanvasPointerMove(e: PointerEvent) {
    const drag = pointerDrag;
    if (!drag || drag.pointerId !== e.pointerId) return;

    const totalDx = e.clientX - drag.startX;
    const totalDy = e.clientY - drag.startY;
    if (!drag.didDrag) {
      if (Math.hypot(totalDx, totalDy) < 8) return;
      if (holdBoostTimer) {
        clearTimeout(holdBoostTimer);
        holdBoostTimer = null;
      }
      if (!gestureConfig.dragSeekAndLevels || holdBoostActive) return;
      drag.didDrag = true;
      drag.axis = Math.abs(totalDx) >= Math.abs(totalDy) ? 'h' : 'v';
    }

    const now = performance.now();
    if (drag.axis === 'h') {
      const stepDx = e.clientX - drag.lastX;
      drag.lastX = e.clientX;
      const stepDelta = -(stepDx / Math.max(320, window.innerWidth)) * 120;
      drag.seekDeltaAcc += stepDelta;
      const signed = drag.seekDeltaAcc >= 0 ? `+${Math.round(drag.seekDeltaAcc)}s` : `${Math.round(drag.seekDeltaAcc)}s`;
      showGestureHud({
        icon: drag.seekDeltaAcc >= 0 ? 'forward' : 'rewind',
        label: 'Seek',
        value: `${signed} · ${formatTime(Math.max(0, telemetry.position + drag.seekDeltaAcc))}`,
      });
      if (api.isTauriRuntime() && now - drag.lastSeekMs >= 120 && Math.abs(stepDx) > 0) {
        drag.lastSeekMs = now;
        api.seekRelative(stepDelta).catch(() => {});
      }
    } else if (drag.axis === 'v') {
      const ratio = totalDy / Math.max(220, window.innerHeight * 0.55);
      const nextVol = drag.startVol + ratio * 200;
      if (now - drag.lastLevelMs >= 50) {
        drag.lastLevelMs = now;
        applyLocalVolume(nextVol);
      }
    }
  }

  function handleCanvasPointerUp(e: PointerEvent) {
    if (holdBoostTimer) {
      clearTimeout(holdBoostTimer);
      holdBoostTimer = null;
    }
    if (holdBoostActive) {
      holdBoostActive = false;
      if (api.isTauriRuntime()) {
        api.setSpeed(savedSpeedBeforeHold).catch(() => {});
      }
      showGestureHud({ icon: 'fast-forward', label: 'Speed', value: `${savedSpeedBeforeHold.toFixed(2).replace(/\.00$/, '')}×` }, 600);
      pointerDrag = null;
      isDragging.active = false;
      scheduleHudHide();
      return;
    }
    const drag = pointerDrag;
    pointerDrag = null;
    isDragging.active = false;
    scheduleHudHide();
    if (!drag || drag.pointerId !== e.pointerId) return;
    if (!drag.didDrag) {
      triggerClickPause();
    }
  }

  function handleCanvasContextMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (clickPauseTimer) {
      clearTimeout(clickPauseTimer);
      clickPauseTimer = null;
    }
    closePopoversSignal++;
    contextMenu = { x: e.clientX, y: e.clientY };
    bumpHud();
  }

  async function cycleAudioTrack() {
    const audioTracks = telemetry.tracks.filter((t) => t.type === 'audio');
    if (audioTracks.length === 0) {
      showToast('No audio tracks');
      return;
    }
    const curIdx = Math.max(0, audioTracks.findIndex((t) => t.selected));
    const next = audioTracks[(curIdx + 1) % audioTracks.length];
    if (!next) return;
    const info = formatAudioTrackLabel(next);
    if (api.isTauriRuntime()) {
      await api.setAudioTrack(next.id).catch(() => {});
    }
    showToast(`Audio: ${info.primary}`);
  }

  async function resetGeometry() {
    if (api.isTauriRuntime()) {
      await api.resetVideoGeometry().catch(() => {});
    }
    showGestureHud({ icon: 'ratio', label: 'Aspect & Zoom', value: 'Auto · 1.00×' }, 900);
  }

  $effect(() => {
    const el = canvasEl;
    if (!el) return;

    const onWheel = (e: WheelEvent) => {
      if (showHub || !hasActiveMedia || inspectorTab !== 'none' || paletteOpen || urlModalOpen || contextMenu) {
        return;
      }
      e.preventDefault();
      bumpHud();
      const now = performance.now();

      // Chromium/mouse Ctrl+Wheel zoom
      if (e.ctrlKey && gestureConfig.pinchZoom) {
        const next = clampZoom(telemetry.video_zoom - e.deltaY * 0.004);
        showGestureHud({ icon: 'zoom-in', label: 'Zoom', value: zoomDisplayLabel(next) });
        if (api.isTauriRuntime() && now - lastPinchSendMs >= 40) {
          lastPinchSendMs = now;
          api.setVideoZoom(next).catch(() => {});
        }
        return;
      }

      const absX = Math.abs(e.deltaX);
      const absY = Math.abs(e.deltaY);
      const isHorizontal = absX > absY * 1.25;

      if (isHorizontal && gestureConfig.scrollSeek) {
        if (now - lastWheelSeekMs > 450) wheelSeekAcc = 0;
        const dir = gestureConfig.invertScrollSeek ? 1 : -1;
        wheelSeekAcc += dir * e.deltaX * 0.08;
        showGestureHud({
          icon: wheelSeekAcc >= 0 ? 'forward' : 'rewind',
          label: 'Seek',
          value: `${wheelSeekAcc >= 0 ? '+' : ''}${Math.round(wheelSeekAcc)}s`,
        });
        if (api.isTauriRuntime() && now - lastWheelSeekMs >= 120 && Math.abs(wheelSeekAcc) >= 0.4) {
          lastWheelSeekMs = now;
          const send = wheelSeekAcc;
          wheelSeekAcc = 0;
          api.seekRelative(send).catch(() => {});
        }
      } else if (!isHorizontal && gestureConfig.scrollVolumeBrightness && absY > 0.5) {
        if (now - lastWheelVolMs > 400) localVolTarget = telemetry.volume;
        const nextVol = localVolTarget + e.deltaY * 0.25;
        if (now - lastWheelVolMs >= 45) {
          lastWheelVolMs = now;
          applyLocalVolume(nextVol);
        } else {
          localVolTarget = Math.max(0, Math.min(400, nextVol));
        }
      }
    };

    const onGestureStart = (e: Event) => {
      if (!gestureConfig.pinchZoom || showHub || !hasActiveMedia) return;
      e.preventDefault();
      wakeHud('pointer');
      pinchStartZoom = telemetry.video_zoom;
    };

    const onGestureChange = (e: Event) => {
      if (!gestureConfig.pinchZoom || showHub || !hasActiveMedia) return;
      e.preventDefault();
      wakeHud('pointer');
      const scale = (e as Event & { scale?: number }).scale ?? 1;
      const next = pinchScaleToZoom(pinchStartZoom, scale);
      showGestureHud({ icon: 'zoom-in', label: 'Zoom', value: zoomDisplayLabel(next) });
      const now = performance.now();
      if (api.isTauriRuntime() && now - lastPinchSendMs >= 40) {
        lastPinchSendMs = now;
        api.setVideoZoom(next).catch(() => {});
      }
    };

    const onGestureEnd = (e: Event) => {
      if (!gestureConfig.pinchZoom) return;
      e.preventDefault();
    };

    el.addEventListener('wheel', onWheel, { passive: false });
    el.addEventListener('gesturestart', onGestureStart, { passive: false } as AddEventListenerOptions);
    el.addEventListener('gesturechange', onGestureChange, { passive: false } as AddEventListenerOptions);
    el.addEventListener('gestureend', onGestureEnd, { passive: false } as AddEventListenerOptions);

    return () => {
      el.removeEventListener('wheel', onWheel);
      el.removeEventListener('gesturestart', onGestureStart);
      el.removeEventListener('gesturechange', onGestureChange);
      el.removeEventListener('gestureend', onGestureEnd);
    };
  });

  const contextMenuItems = $derived.by<ContextMenuItem[]>(() => {
    const audioTracks = telemetry.tracks.filter((t) => t.type === 'audio');
    const subTracks = telemetry.tracks.filter((t) => t.type === 'sub');
    const speedOpts = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];

    const audioChildren: ContextMenuItem[] =
      audioTracks.length > 0
        ? audioTracks.map((tr) => {
            const info = formatAudioTrackLabel(tr);
            return {
              id: `aud-${tr.id}`,
              label: info.primary,
              meta: [info.meta, ...info.badges].filter(Boolean).join(' · '),
              checked: tr.selected,
              action: () => {
                if (api.isTauriRuntime()) {
                  api.setAudioTrack(tr.id).then(() => showToast(`Audio: ${info.primary}`)).catch(() => {});
                }
              },
            };
          })
        : [{ id: 'aud-none', label: 'No audio tracks', disabled: true }];

    const subChildren: ContextMenuItem[] = [
      {
        id: 'sub-off',
        label: 'Off',
        checked: telemetry.current_sub_id === 0,
        action: () => api.isTauriRuntime() && api.setSubTrack(0).catch(() => {}),
      },
      ...subTracks.map((tr) => {
        const info = formatSubTrackLabel(tr);
        return {
          id: `sub-${tr.id}`,
          label: info.primary,
          meta: [info.meta, ...info.badges].filter(Boolean).join(' · '),
          checked: tr.selected,
          action: () => api.isTauriRuntime() && api.setSubTrack(tr.id).catch(() => {}),
        };
      }),
      { id: 'sub-sep', separator: true },
      {
        id: 'sub-load',
        label: 'Load subtitle file…',
        icon: 'plus',
        action: async () => {
          if (!api.isTauriRuntime()) return;
          const selected = await open({
            multiple: false,
            filters: [{ name: 'Subtitles', extensions: ['srt', 'ass', 'ssa', 'vtt', 'sub', 'sup'] }],
          });
          if (typeof selected === 'string') {
            await api.addSubtitleFile(selected).catch(() => {});
            showToast('Subtitle loaded');
          }
        },
      },
    ];

    const aspectChildren: ContextMenuItem[] = [
      ...ASPECT_RATIO_OPTIONS.map((opt) => ({
        id: `ar-${opt.id}`,
        label: opt.label,
        checked: telemetry.aspect_ratio === opt.id && telemetry.fit_mode === 'fit',
        action: () =>
          api.isTauriRuntime() &&
          api.setAspectRatio(opt.id as AspectRatioPreset).then(() => showToast(`Aspect: ${opt.label}`)).catch(() => {}),
      })),
      { id: 'ar-sep-1', separator: true },
      ...FIT_MODE_OPTIONS.map((fm) => ({
        id: `fit-${fm.id}`,
        label: fm.label,
        checked: telemetry.fit_mode === fm.id,
        action: () =>
          api.isTauriRuntime() &&
          api.setFitMode(fm.id as FitMode).then(() => showToast(`Fit: ${fm.label}`)).catch(() => {}),
      })),
      { id: 'ar-sep-2', separator: true },
      {
        id: 'ar-reset',
        label: 'Reset zoom & aspect',
        shortcut: 'R',
        meta: zoomDisplayLabel(telemetry.video_zoom),
        action: resetGeometry,
      },
    ];

    return [
      {
        id: 'play-pause',
        label: telemetry.paused ? 'Play' : 'Pause',
        icon: telemetry.paused ? 'play' : 'pause',
        shortcut: 'Space',
        disabled: !hasActiveMedia,
        action: () => api.isTauriRuntime() && api.togglePause().catch(() => {}),
      },
      {
        id: 'mute',
        label: telemetry.muted ? 'Unmute' : 'Mute',
        icon: telemetry.muted ? 'volume' : 'mute',
        shortcut: 'M',
        action: () => {
          const next = !telemetry.muted;
          if (api.isTauriRuntime()) {
            api.setMuted(next).then(() => showToast(next ? 'Muted' : 'Unmuted')).catch(() => {});
          }
        },
      },
      {
        id: 'seek-back',
        label: 'Back 10 seconds',
        icon: 'rewind',
        disabled: !hasActiveMedia,
        action: () => api.isTauriRuntime() && api.seekRelative(-10).catch(() => {}),
      },
      {
        id: 'seek-fwd',
        label: 'Forward 10 seconds',
        icon: 'forward',
        disabled: !hasActiveMedia,
        action: () => api.isTauriRuntime() && api.seekRelative(10).catch(() => {}),
      },
      { id: 'sep-1', separator: true },
      {
        id: 'audio-lang',
        label: 'Audio language',
        icon: 'languages',
        disabled: !hasActiveMedia,
        children: audioChildren,
      },
      {
        id: 'subtitles',
        label: 'Subtitles',
        icon: 'subtitles',
        disabled: !hasActiveMedia,
        children: subChildren,
      },
      {
        id: 'aspect',
        label: 'Aspect ratio',
        icon: 'ratio',
        meta:
          telemetry.fit_mode !== 'fit'
            ? telemetry.fit_mode
            : telemetry.aspect_ratio !== 'no'
              ? telemetry.aspect_ratio
              : undefined,
        disabled: !hasActiveMedia,
        children: aspectChildren,
      },
      {
        id: 'speed',
        label: 'Playback speed',
        icon: 'fast-forward',
        meta: `${Number(telemetry.speed.toFixed(2))}×`,
        disabled: !hasActiveMedia,
        children: speedOpts.map((spd) => ({
          id: `spd-${spd}`,
          label: `${spd}×`,
          checked: Math.abs(telemetry.speed - spd) < 0.01,
          action: () =>
            api.isTauriRuntime() && api.setSpeed(spd).then(() => showToast(`Speed ${spd}×`)).catch(() => {}),
        })),
      },
      {
        id: 'ab-loop',
        label: 'A–B loop',
        icon: 'repeat',
        disabled: !hasActiveMedia,
        children: [
          {
            id: 'loop-a',
            label: 'Set point A',
            shortcut: 'A',
            action: () => api.isTauriRuntime() && api.setAbLoop('a').then(() => showToast('Loop point A set')).catch(() => {}),
          },
          {
            id: 'loop-b',
            label: 'Set point B',
            shortcut: 'B',
            action: () => api.isTauriRuntime() && api.setAbLoop('b').then(() => showToast('Loop point B set')).catch(() => {}),
          },
          {
            id: 'loop-clear',
            label: 'Clear loop',
            shortcut: 'C',
            action: () => api.isTauriRuntime() && api.setAbLoop('clear').then(() => showToast('Loop cleared')).catch(() => {}),
          },
        ],
      },
      { id: 'sep-2', separator: true },
      {
        id: 'screenshot',
        label: 'Save frame as PNG',
        icon: 'photo',
        shortcut: 'S',
        disabled: !hasActiveMedia,
        action: captureFrame,
      },
      {
        id: 'pip',
        label: pipActive ? 'Close mini-player' : 'Mini-player',
        icon: 'pip',
        shortcut: '⌘⇧P',
        action: togglePip,
      },
      {
        id: 'fullscreen',
        label: isFullscreen ? 'Exit full screen' : 'Full screen',
        icon: isFullscreen ? 'exit-fullscreen' : 'fullscreen',
        shortcut: 'F',
        action: toggleFullscreen,
      },
      { id: 'sep-3', separator: true },
      {
        id: 'inspector-video',
        label: 'Video & shaders',
        icon: 'sliders',
        action: () => (inspectorTab = 'video'),
      },
      {
        id: 'inspector-audio',
        label: 'Audio & EQ',
        icon: 'audio',
        action: () => (inspectorTab = 'audio'),
      },
      {
        id: 'inspector-signal',
        label: 'Signal path',
        icon: 'signal',
        action: () => (inspectorTab = 'signal'),
      },
      { id: 'sep-4', separator: true },
      {
        id: 'open-file',
        label: 'Open video file…',
        icon: 'folder-open',
        shortcut: '⌘O',
        action: openFileDialog,
      },
      {
        id: 'open-url',
        label: 'Open stream URL…',
        icon: 'link',
        shortcut: '⌘U',
        action: () => (urlModalOpen = true),
      },
    ];
  });

  async function toggleIncognito() {
    incognito = !incognito;
    if (api.isTauriRuntime()) {
      await api.setIncognito(incognito);
    }
    showToast(incognito ? 'History paused' : 'History resumed');
  }

  async function captureFrame() {
    if (!api.isTauriRuntime()) return;
    try {
      const saved = await api.takeScreenshot(false);
      showToast(`Saved frame: ${saved.split('/').pop()}`);
    } catch (e) {
      showToast(`Save failed: ${e}`);
    }
  }

  const paletteActions = $derived<PaletteAction[]>([
    { id: 'open-file', label: 'Open video file…', group: 'Media', shortcut: '⌘O', run: openFileDialog },
    { id: 'open-url', label: 'Open stream URL…', group: 'Media', shortcut: '⌘U', run: () => (urlModalOpen = true) },
    { id: 'toggle-lib', label: showHub ? 'Return to player' : 'Open library', group: 'View', shortcut: '⌘L', run: () => (showHub = !showHub) },
    { id: 'open-history', label: 'Open watch history', group: 'View', shortcut: '⌘Y', run: () => { showHub = true; hubSection = 'history'; refreshHistory(); } },
    { id: 'pip', label: pipActive ? 'Close mini-player' : 'Open mini-player', group: 'View', shortcut: '⌘⇧P', run: togglePip },
    { id: 'fs', label: isFullscreen ? 'Exit full screen' : 'Enter full screen', group: 'View', shortcut: 'F', run: toggleFullscreen },
    { id: 'incog', label: incognito ? 'Resume watch history' : 'Pause watch history', group: 'Privacy', shortcut: '⌘⇧I', run: toggleIncognito },
    { id: 'ambient', label: ambientMode ? 'Turn off ambient light' : 'Turn on ambient light', group: 'Video', run: () => (ambientMode = !ambientMode) },
    { id: 'shader-anime', label: 'Shader: Anime crisp', group: 'Shader', run: async () => { const n = { ...picture, shader_preset: 'anime' }; picture = n; if (api.isTauriRuntime()) await api.applyPicture(n); showToast('Shader: Anime crisp'); } },
    { id: 'shader-crisp', label: 'Shader: Lumen Player crisp', group: 'Shader', run: async () => { const n = { ...picture, shader_preset: 'crisp' }; picture = n; if (api.isTauriRuntime()) await api.applyPicture(n); showToast('Shader: Lumen Player crisp'); } },
    { id: 'eq-cinema', label: 'EQ preset: Cinema', group: 'Audio', run: async () => { const n = { ...equalizer, preset: 'Cinema', bands: [...EQ_PRESETS.Cinema], enabled: true }; equalizer = n; if (api.isTauriRuntime()) await api.applyEqualizer(n); showToast('EQ: Cinema'); } },
    { id: 'eq-night', label: 'EQ preset: Night', group: 'Audio', run: async () => { const n = { ...equalizer, preset: 'Night', bands: [...EQ_PRESETS.Night], night_mode: true, enabled: true }; equalizer = n; if (api.isTauriRuntime()) await api.applyEqualizer(n); showToast('EQ: Night mode'); } },
    { id: 'spatial-cinema', label: '3D Theater: Virtual 7.1 Cinema', group: 'Audio', run: async () => { const n = { ...equalizer, spatial_mode: 'cinema' as const }; equalizer = n; if (api.isTauriRuntime()) await api.applyEqualizer(n); showToast('3D Theater: Cinema'); } },
    { id: 'spatial-off', label: '3D Theater: Off', group: 'Audio', run: async () => { const n = { ...equalizer, spatial_mode: 'off' as const }; equalizer = n; if (api.isTauriRuntime()) await api.applyEqualizer(n); showToast('3D Theater: Off'); } },
    { id: 'shot', label: 'Save frame as PNG', group: 'Tools', shortcut: 'S', run: captureFrame },
    { id: 'audio-cycle', label: 'Cycle audio language', group: 'Audio', shortcut: 'G', run: cycleAudioTrack },
    { id: 'geom-reset', label: 'Reset aspect ratio & zoom', group: 'Video', shortcut: 'R', run: resetGeometry },
    ...(['16:9', '4:3', '21:9', '2.39:1'] as AspectRatioPreset[]).map((r) => ({
      id: `aspect-${r}`,
      label: `Aspect ratio: ${aspectRatioDisplayLabel(r)}`,
      group: 'Video',
      run: () => api.isTauriRuntime() && api.setAspectRatio(r).then(() => showToast(`Aspect: ${r}`)).catch(() => {}),
    })),
    { id: 'fit-fill', label: 'Video fit: Fill (Crop)', group: 'Video', run: () => api.isTauriRuntime() && api.setFitMode('fill').then(() => showToast('Fit: Fill (Crop)')).catch(() => {}) },
    { id: 'fit-stretch', label: 'Video fit: Stretch', group: 'Video', run: () => api.isTauriRuntime() && api.setFitMode('stretch').then(() => showToast('Fit: Stretch')).catch(() => {}) },
    { id: 'cast', label: 'Open cast & phone remote', group: 'Cast', run: () => { showHub = false; inspectorTab = 'cast'; } },
    { id: 'signal', label: 'Open signal path', group: 'Video', run: () => { showHub = false; inspectorTab = 'signal'; } },
  ]);

  function handleKeydown(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement | null)?.tagName;
    const isTyping = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';

    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      paletteOpen = !paletteOpen;
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'o') {
      e.preventDefault();
      openFileDialog();
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'u') {
      e.preventDefault();
      urlModalOpen = true;
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      showHub = !showHub;
      if (showHub) {
        refreshHistory();
        syncLibraryFiles();
      }
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'y') {
      e.preventDefault();
      showHub = true;
      hubSection = 'history';
      refreshHistory();
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'p') {
      e.preventDefault();
      togglePip();
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'i') {
      e.preventDefault();
      toggleIncognito();
      return;
    }
    if (e.key === 'Escape') {
      // Prevent WebKit from routing cancelOperation: synchronously into AppKit's
      // _NSExitFullScreenTransitionController inside didReceiveSyncMessage (macOS 15 trap).
      e.preventDefault();
      if (paletteOpen) paletteOpen = false;
      else if (urlModalOpen) urlModalOpen = false;
      else if (contextMenu) contextMenu = null;
      else if (oscPopoverOpen) closePopoversSignal++;
      else if (inspectorTab !== 'none') inspectorTab = 'none';
      else if (api.isTauriRuntime()) {
        setTimeout(() => {
          api
            .isFullscreen()
            .then((isFs) => {
              if (isFs) setFullscreenSafe(false);
            })
            .catch(() => {});
        }, 0);
      } else if (document.fullscreenElement) {
        document.exitFullscreen().catch(() => {});
      }
      return;
    }
    if (isTyping || paletteOpen || urlModalOpen || showHub) return;
    wakeHud('input');
    // Do not hijack macOS/Ctrl system shortcuts (⌘C copy, ⌘M minimize, ⌘F find, ⌘Z undo, ⌘S save).
    if (e.metaKey || e.ctrlKey) return;

    if (!api.isTauriRuntime()) {
      if (e.key.toLowerCase() === 'f') toggleFullscreen();
      return;
    }
    if (e.code === 'Space') {
      e.preventDefault();
      if (hasActiveMedia) api.togglePause().catch(() => {});
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      if (!hasActiveMedia) return;
      if (e.altKey) api.frameStep(true).catch(() => {});
      else if (shortcutPreset === 'vlc') api.seekRelative(e.shiftKey ? 3 : 10).catch(() => {});
      else api.seekRelative(e.shiftKey ? 1 : 5).catch(() => {});
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      if (!hasActiveMedia) return;
      if (e.altKey) api.frameStep(false).catch(() => {});
      else if (shortcutPreset === 'vlc') api.seekRelative(e.shiftKey ? -3 : -10).catch(() => {});
      else api.seekRelative(e.shiftKey ? -1 : -5).catch(() => {});
    } else if ((shortcutPreset === 'mpv' || shortcutPreset === 'iina') && e.key === '.') {
      e.preventDefault();
      if (hasActiveMedia) api.frameStep(true).catch(() => {});
    } else if ((shortcutPreset === 'mpv' || shortcutPreset === 'iina') && e.key === ',') {
      e.preventDefault();
      if (hasActiveMedia) api.frameStep(false).catch(() => {});
    } else if (shortcutPreset === 'mpv' && e.key.toLowerCase() === 'p') {
      e.preventDefault();
      if (hasActiveMedia) api.togglePause().catch(() => {});
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      api.setVolume(Math.min(400, telemetry.volume + 5)).catch(() => {});
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      api.setVolume(Math.max(0, telemetry.volume - 5)).catch(() => {});
    } else if (e.key.toLowerCase() === 'm') {
      const next = !telemetry.muted;
      api.setMuted(next).then(() => showToast(next ? 'Muted' : 'Unmuted')).catch(() => {});
    } else if (e.key.toLowerCase() === 'f') {
      toggleFullscreen();
    } else if (e.key.toLowerCase() === 'g') {
      cycleAudioTrack();
    } else if (e.key.toLowerCase() === 'r') {
      resetGeometry();
    } else if (e.key.toLowerCase() === 's') {
      captureFrame();
    } else if (e.key === '[') {
      const next = Math.max(0.1, Number((telemetry.speed - 0.1).toFixed(2)));
      api.setSpeed(next).then(() => showToast(`Speed ${next}×`)).catch(() => {});
    } else if (e.key === ']') {
      const next = Math.min(8.0, Number((telemetry.speed + 0.1).toFixed(2)));
      api.setSpeed(next).then(() => showToast(`Speed ${next}×`)).catch(() => {});
    } else if (e.key.toLowerCase() === 'z') {
      const next = Number((telemetry.sub_delay - 0.05).toFixed(2));
      api.setSubDelay(next).then(() => showToast(`Subtitle delay ${Math.round(next * 1000)} ms`)).catch(() => {});
    } else if (e.key.toLowerCase() === 'x') {
      const next = Number((telemetry.sub_delay + 0.05).toFixed(2));
      api.setSubDelay(next).then(() => showToast(`Subtitle delay ${Math.round(next * 1000)} ms`)).catch(() => {});
    } else if (e.key.toLowerCase() === 'a') {
      api.setAbLoop('a').then((v) => v != null && showToast('Loop point A set')).catch(() => {});
    } else if (e.key.toLowerCase() === 'b') {
      api.setAbLoop('b').then((v) => v != null && showToast('Loop point B set')).catch(() => {});
    } else if (e.key.toLowerCase() === 'c') {
      api.setAbLoop('clear').then(() => showToast('Loop cleared')).catch(() => {});
    }
  }

  onMount(() => {
    let disposed = false;
    let unlistenDrop: (() => void) | null = null;
    let unlistenFs: (() => void) | null = null;
    let unlistenAudioRoute: (() => void) | null = null;
    let unlistenOpenFiles: (() => void) | null = null;
    let unlistenLibraryUpdated: (() => void) | null = null;
    const onBrowserFsChange = () => {
      if (!api.isTauriRuntime()) {
        isFullscreen = Boolean(document.fullscreenElement);
      }
    };
    document.addEventListener('fullscreenchange', onBrowserFsChange);

    if (api.isTauriRuntime()) {
      api
        .isFullscreen()
        .then((fs) => (isFullscreen = fs))
        .catch(() => {});

      api
        .subscribeFullscreen((fs) => {
          isFullscreen = fs;
          if (fs) pipActive = false;
        })
        .then((fn) => (unlistenFs = fn))
        .catch(() => {});

      api
        .subscribeAudioRouteChanged((deviceName) => {
          showToast(`Audio output changed to ${deviceName}`);
        })
        .then((fn) => (unlistenAudioRoute = fn))
        .catch(() => {});

      const handleIncomingOpenFiles = async (incoming: string[]) => {
        const subFiles = incoming.filter(isSubtitlePath);
        const mediaFile = incoming.find((p) => !isSubtitlePath(p));
        if (mediaFile) {
          await playMediaPath(mediaFile);
          for (const sub of subFiles) {
            await api.addSubtitleFile(sub).catch(() => {});
          }
          if (subFiles.length > 0) {
            showToast(`Loaded ${subFiles.length} subtitle${subFiles.length > 1 ? 's' : ''}`);
          }
        } else if (subFiles.length > 0 && hasActiveMedia) {
          let loaded = 0;
          for (const sub of subFiles) {
            try {
              await api.addSubtitleFile(sub);
              loaded += 1;
            } catch {
              // ignore individual subtitle failures
            }
          }
          if (loaded > 0) {
            const name = subFiles[0].split('/').pop() ?? 'subtitle';
            showToast(loaded === 1 ? `Loaded subtitle: ${name}` : `Loaded ${loaded} subtitles`);
          }
        }
      };

      api
        .subscribeOpenFiles(handleIncomingOpenFiles)
        .then(async (fn) => {
          if (disposed) {
            fn();
            return;
          }
          unlistenOpenFiles = fn;
          const pending = await api.takePendingOpenFiles().catch(() => []);
          if (!disposed && pending.length > 0) {
            await handleIncomingOpenFiles(pending);
          }
        })
        .catch(() => {});

      api
        .bootstrap()
        .then((info) => {
          capabilities = info.capabilities;
          incognito = info.incognito;
          equalizer = {
            ...info.equalizer,
            spatial_mode: info.equalizer.spatial_mode ?? 'off',
            spatial_intensity: info.equalizer.spatial_intensity ?? 0.65,
            spatial_upmix_stereo: info.equalizer.spatial_upmix_stereo ?? true,
            spatial_bass_boost: info.equalizer.spatial_bass_boost ?? false,
          };
          picture = info.picture;
          castProfiles = info.cast_profiles;
          watchedFolders = info.watched_folders;
          mediaServers = info.media_servers;
        })
        .catch(() => {});

      api
        .subscribeLibraryUpdated(() => {
          if (!syncingLibrary) {
            refreshLibrary();
          }
        })
        .then((fn) => {
          if (disposed) {
            fn();
            return;
          }
          unlistenLibraryUpdated = fn;
        })
        .catch(() => {});

      api.queryLibrary('all', '').then((items) => (libraryItems = items)).catch(() => {});
      refreshHistory();
      // Background sync after initial cached DB load so cold start stays instant.
      syncLibraryFiles({ force: true });

      api
        .subscribeTelemetry((snap) => {
          telemetry = snap;
        })
        .catch(() => {});

      getCurrentWindow()
        .onDragDropEvent((event) => {
          if (event.payload.type === 'enter' || event.payload.type === 'over') {
            dragHover = true;
          } else if (event.payload.type === 'leave') {
            dragHover = false;
          } else if (event.payload.type === 'drop') {
            dragHover = false;
            const dropped = event.payload.paths;
            const subFiles = dropped.filter(isSubtitlePath);
            const mediaFile = dropped.find((p) => !isSubtitlePath(p));
            if (mediaFile) {
              playMediaPath(mediaFile).then(async () => {
                for (const sub of subFiles) {
                  await api.addSubtitleFile(sub).catch(() => {});
                }
                if (subFiles.length > 0) {
                  showToast(`Loaded ${subFiles.length} subtitle${subFiles.length > 1 ? 's' : ''}`);
                }
              });
            } else if (subFiles.length > 0 && hasActiveMedia) {
              Promise.all(subFiles.map((s) => api.addSubtitleFile(s)))
                .then(() => {
                  const name = subFiles[0].split('/').pop() ?? 'subtitle';
                  showToast(
                    subFiles.length === 1
                      ? `Loaded subtitle: ${name}`
                      : `Loaded ${subFiles.length} subtitles`
                  );
                })
                .catch((err) => showToast(`Subtitle load failed: ${err}`));
            }
          }
        })
        .then((fn) => (unlistenDrop = fn))
        .catch(() => {});
    }

    return () => {
      disposed = true;
      document.removeEventListener('fullscreenchange', onBrowserFsChange);
      if (unlistenDrop) unlistenDrop();
      if (unlistenFs) unlistenFs();
      if (unlistenAudioRoute) unlistenAudioRoute();
      if (unlistenOpenFiles) unlistenOpenFiles();
      if (unlistenLibraryUpdated) unlistenLibraryUpdated();
      if (hideHudTimer) clearTimeout(hideHudTimer);
      if (toastTimer) clearTimeout(toastTimer);
      if (clickPauseTimer) clearTimeout(clickPauseTimer);
      if (gestureHudTimer) clearTimeout(gestureHudTimer);
      if (holdBoostTimer) clearTimeout(holdBoostTimer);
      if (api.isTauriRuntime() && lastBackendCursorHidden) {
        api.setCursorHidden(false).catch(() => {});
      }
    };
  });

  const streamMeta = $derived.by(() => {
    const parts: string[] = [];
    const res = resolutionLabel(telemetry.video.width, telemetry.video.height);
    if (res) {
      parts.push(res === '8K UHD' ? '8K' : res === '4K UHD' ? '4K' : res);
    }
    if (telemetry.video.dv_profile) parts.push(`DV P${telemetry.video.dv_profile}`);
    else if (telemetry.video.is_hdr) parts.push('HDR');
    parts.push(telemetry.video.hwdec && telemetry.video.hwdec !== 'no' ? 'HW' : 'SW');
    return parts.join(' · ');
  });
</script>

<svelte:window
  onkeydown={handleKeydown}
  onpointermove={handleWindowPointerMove}
  onpointerdown={() => !showHub && hasActiveMedia && wakeHud('pointer')}
  onwheel={() => !showHub && hasActiveMedia && wakeHud('pointer')}
  onfocusin={() => !showHub && hasActiveMedia && wakeHud('input')}
  onfocus={handleWindowFocus}
  onblur={handleWindowBlur}
  onresize={() => (viewportHeightPx = window.innerHeight)}
/>

<!-- Root transparent shell so the native CAMetalLayer video surface shows through -->
<div
  class={`relative h-screen w-screen overflow-hidden bg-transparent ${
    !showHub && hasActiveMedia && isFullscreen && cursorHidden ? 'cursor-hidden' : ''
  }`}
>
  {#if !showHub && hasActiveMedia && ambientMode}
    <div
      class={`ambient-halo fixed inset-0 z-10 transition-opacity ${
        isFullscreen && !hudVisible ? 'opacity-0 duration-300' : 'opacity-100 duration-200'
      }`}
    ></div>
  {/if}

  <!-- Top drag/titlebar overlay (leaves space for macOS traffic lights when windowed) -->
  <header
    data-tauri-drag-region
    class={`fixed inset-x-0 top-0 z-50 flex h-11 items-center justify-between px-4 transition-all ${
      showHub || hudVisible || !hasActiveMedia
        ? 'opacity-100 duration-150 ease-out'
        : 'pointer-events-none opacity-0 duration-300 ease-in'
    } ${isFullscreen ? 'pl-4' : 'pl-[78px]'}`}
  >
    <div data-tauri-drag-region class="flex min-w-0 items-center gap-2">
      {#if !showHub}
        <button
          type="button"
          class="chrome flex h-7 items-center gap-1.5 rounded-lg px-2.5 text-[12px] font-medium text-ink-2 transition-colors hover:text-ink"
          onclick={() => {
            showHub = true;
            refreshHistory();
            syncLibraryFiles();
          }}
          title="Open library (⌘L)"
        >
          <Icon name="library" size={13} />
          Library
        </button>

        {#if telemetry.title}
          <div
            data-tauri-drag-region
            class="chrome max-w-[360px] truncate rounded-lg px-3 py-1 text-[12px] font-medium text-ink"
          >
            {telemetry.title}
          </div>
        {/if}
      {/if}
    </div>

    <div class="flex items-center gap-1.5">
      {#if !showHub && hasActiveMedia}
        <button
          type="button"
          class="chrome tabular flex h-7 items-center rounded-lg px-2.5 text-[11.5px] font-medium text-ink-2 transition-colors hover:text-ink"
          onclick={() => (inspectorTab = inspectorTab === 'signal' ? 'none' : 'signal')}
          title="Signal path"
        >
          {streamMeta}
        </button>
      {/if}

      {#if !showHub}
        <button
          type="button"
          class="chrome flex h-7 w-7 items-center justify-center rounded-lg transition-colors {incognito
            ? 'text-accent'
            : 'text-ink-2 hover:text-ink'}"
          aria-pressed={incognito}
          onclick={toggleIncognito}
          title={incognito ? 'Resume history (⌘⇧I)' : 'Pause history (⌘⇧I)'}
          aria-label="Pause history"
        >
          <Icon name="incognito" size={14} />
        </button>

        <button
          type="button"
          class="chrome flex h-7 w-7 items-center justify-center rounded-lg transition-colors {pipActive
            ? 'text-accent'
            : 'text-ink-2 hover:text-ink'}"
          aria-pressed={pipActive}
          onclick={togglePip}
          title="Mini-player (⌘⇧P)"
          aria-label="Mini-player"
        >
          <Icon name="pip" size={14} />
        </button>

        <button
          type="button"
          class="chrome flex h-7 w-7 items-center justify-center rounded-lg text-ink-2 transition-colors hover:text-ink"
          onclick={() => (paletteOpen = true)}
          title="Commands (⌘K)"
          aria-label="Commands"
        >
          <Icon name="command" size={14} />
        </button>
      {:else}
        <button
          type="button"
          class="icon-btn h-7 w-7"
          aria-pressed={incognito}
          onclick={toggleIncognito}
          title={incognito ? 'Resume history (⌘⇧I)' : 'Pause history (⌘⇧I)'}
          aria-label="Pause history"
        >
          <Icon name="incognito" size={14} />
        </button>
      {/if}
    </div>
  </header>

  <!-- Video canvas click/double-click/gesture/context-menu target -->
  {#if !showHub}
    <div
      bind:this={canvasEl}
      class="fixed inset-0 z-0"
      role="presentation"
      ondblclick={handleCanvasDoubleClick}
      onpointerdown={handleCanvasPointerDown}
      onpointermove={handleCanvasPointerMove}
      onpointerup={handleCanvasPointerUp}
      onpointercancel={handleCanvasPointerUp}
      oncontextmenu={handleCanvasContextMenu}
    ></div>

    <GestureOverlay state={gestureHud} />

    {#if contextMenu}
      <ContextMenu
        x={contextMenu.x}
        y={contextMenu.y}
        items={contextMenuItems}
        onClose={() => (contextMenu = null)}
      />
    {/if}

    {#if hasActiveMedia && telemetry.buffering}
      <div class="pointer-events-none fixed left-1/2 top-1/2 z-40 -translate-x-1/2 -translate-y-1/2">
        <div class="chrome-solid flex items-center gap-2 rounded-full px-4 py-2 text-[12.5px] font-medium text-ink">
          <span class="h-3.5 w-3.5 animate-spin rounded-full border-2 border-white/25 border-t-accent"></span>
          Buffering…
        </div>
      </div>
    {/if}

    {#if activeSegment}
      <button
        type="button"
        class={`chrome fixed bottom-28 right-6 z-40 rounded-lg px-3.5 py-2 text-[12.5px] font-medium text-ink transition-all hover:border-line-strong ${
          hudVisible || !isFullscreen
            ? 'opacity-100 duration-150'
            : 'pointer-events-none opacity-0 duration-300'
        }`}
        onclick={() =>
          api.isTauriRuntime() && activeSegment && api.seekAbsolute(activeSegment.end_sec, false)}
      >
        Skip {activeSegment.segment_type}
      </button>
    {/if}

    <FloatingOSC
      {telemetry}
      {isFullscreen}
      compact={pipActive}
      visible={hudVisible || !hasActiveMedia}
      activeInspector={inspectorTab}
      {closePopoversSignal}
      onSelectInspector={(t) => {
        inspectorTab = t;
        bumpHud();
      }}
      onToggleFullscreen={toggleFullscreen}
      onEpisodeChanged={() => {
        activeSegments = [];
        bumpHud();
      }}
      onPopoverOpenChange={(open) => (oscPopoverOpen = open)}
      onHudPinChange={(pinned) => (hudPinned = pinned)}
      onBarClearanceChange={(px) => (oscBottomClearancePx = px)}
      onToast={showToast}
    />

    <InspectorSheet
      tab={inspectorTab}
      {telemetry}
      {capabilities}
      {equalizer}
      {picture}
      {ambientMode}
      onClose={() => (inspectorTab = 'none')}
      onSelectTab={(t) => (inspectorTab = t)}
      onEqualizerChange={(next) => (equalizer = next)}
      onPictureChange={(next) => (picture = next)}
      onAmbientToggle={(v) => (ambientMode = v)}
      onToast={showToast}
    />
  {/if}

  <!-- Library Hub -->
  {#if showHub}
    <LibraryHub
      section={hubSection}
      {libraryItems}
      {historyEntries}
      {watchedFolders}
      {mediaServers}
      {castProfiles}
      {capabilities}
      {incognito}
      {shortcutPreset}
      {gestureConfig}
      hasActivePlayback={hasActiveMedia}
      {syncingLibrary}
      onSelectSection={(s) => (hubSection = s)}
      onShortcutPresetChange={setShortcutPreset}
      onGestureConfigChange={updateGestureConfig}
      onPlayMedia={playMediaPath}
      onPlayRemote={playRemoteMedia}
      onReplayHistory={replayHistoryItem}
      onOpenFile={openFileDialog}
      onOpenUrl={() => (urlModalOpen = true)}
      onOpenPalette={() => (paletteOpen = true)}
      onReturnToPlayer={() => (showHub = false)}
      onLibraryChanged={refreshLibrary}
      onRefreshLibrary={() => syncLibraryFiles({ manual: true })}
      onHistoryChanged={refreshHistory}
      onServersChanged={(list) => (mediaServers = list)}
      onToast={showToast}
    />
  {/if}

  <!-- Command Palette (⌘K) -->
  <CommandPalette
    open={paletteOpen}
    actions={paletteActions}
    {libraryItems}
    {historyEntries}
    onClose={() => (paletteOpen = false)}
    onPlayItem={playMediaPath}
    onReplayHistory={replayHistoryItem}
  />

  <!-- Open Stream URL dialog (⌘U) -->
  {#if urlModalOpen}
    <div
      class="fixed inset-0 z-[75] flex items-center justify-center bg-black/55 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="Open stream URL"
      tabindex="-1"
      onclick={(e) => {
        if (e.target === e.currentTarget) urlModalOpen = false;
      }}
      onkeydown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          urlModalOpen = false;
        }
      }}
    >
      <div class="chrome-solid w-[min(460px,calc(100vw-32px))] space-y-4 rounded-2xl p-5">
        <div class="flex items-center justify-between">
          <h3 class="ts-title text-[16px] text-ink">Open stream URL</h3>
          <button
            type="button"
            class="icon-btn h-7 w-7"
            aria-label="Close"
            onclick={() => (urlModalOpen = false)}
          >
            <Icon name="x" size={15} />
          </button>
        </div>
        <input
          bind:value={urlInput}
          placeholder="https://… (.m3u8, .mpd, RTSP, SMB, WebDAV)"
          class="field font-mono-tech h-9"
          onkeydown={(e) => e.key === 'Enter' && submitUrl()}
        />
        <div class="flex justify-end gap-2">
          <button type="button" class="btn btn-quiet" onclick={() => (urlModalOpen = false)}>
            Cancel
          </button>
          <button type="button" class="btn btn-primary" onclick={submitUrl}>
            Play
          </button>
        </div>
      </div>
    </div>
  {/if}

  <!-- Drag & drop overlay -->
  {#if dragHover}
    <div class="fixed inset-0 z-[80] flex items-center justify-center bg-black/70 backdrop-blur-sm">
      <div class="rounded-2xl border border-dashed border-accent px-12 py-10 text-center">
        <div class="ts-title text-[20px] text-ink">Drop to play or add subtitles</div>
        <div class="mt-1.5 text-[12.5px] text-ink-3">MKV, MP4, MOV, WebM, AVI, ISO, or SRT/ASS/VTT</div>
      </div>
    </div>
  {/if}

  <!-- Toast -->
  {#if toastMessage}
    <div class="pointer-events-none fixed left-1/2 top-14 z-[85] -translate-x-1/2">
      <div class="chrome-solid rounded-lg px-3.5 py-1.5 text-[12.5px] font-medium text-ink">
        {toastMessage}
      </div>
    </div>
  {/if}
</div>
