<script lang="ts">
  import Icon from './Icon.svelte';
  import { formatTime } from '../lib/format';
  import { formatAudioTrackLabel } from '../lib/audioTracks';
  import * as api from '../lib/api';
  import type { InspectorTab, PlaybackTelemetry } from '../lib/types';

  interface Props {
    telemetry: PlaybackTelemetry;
    visible: boolean;
    isFullscreen: boolean;
    compact?: boolean;
    activeInspector: InspectorTab;
    closePopoversSignal?: number;
    onSelectInspector: (tab: InspectorTab) => void;
    onToggleFullscreen: () => void;
    onEpisodeChanged?: () => void;
    onPopoverOpenChange?: (open: boolean) => void;
    onHudPinChange?: (pinned: boolean) => void;
    onBarClearanceChange?: (bottomPx: number) => void;
    onToast: (msg: string) => void;
  }

  let {
    telemetry,
    visible,
    isFullscreen,
    compact = false,
    activeInspector,
    closePopoversSignal = 0,
    onSelectInspector,
    onToggleFullscreen,
    onEpisodeChanged,
    onPopoverOpenChange,
    onHudPinChange,
    onBarClearanceChange,
    onToast,
  }: Props = $props();

  let hoveringBar = $state(false);
  let barHeight = $state(94);
  let hoveringTimeline = $state(false);
  let hoverPct = $state(0);
  let hoverSec = $state(0);
  let scrubbing = $state(false);
  let scrubSec = $state<number | null>(null);
  let optimisticSeekSec = $state<number | null>(null);
  let optimisticTimer: ReturnType<typeof setTimeout> | null = null;
  let lastDragSeekMs = 0;
  let previewUrl = $state<string | null>(null);
  let previewTimer: ReturnType<typeof setTimeout> | null = null;
  let previewReqSeq = 0;
  let lastPreviewBucket = -999;
  let lastMediaPath: string | null = null;
  let showVolumePopover = $state(false);
  let showSpeedPopover = $state(false);
  let showAudioPopover = $state(false);
  let lastCloseSignal = 0;
  let lastFullscreen: boolean | null = null;

  const hasMedia = $derived(Boolean(telemetry.path));
  const audioTracks = $derived(
    telemetry.tracks
      .filter((t) => t.type === 'audio')
      .map((tr) => ({ tr, info: formatAudioTrackLabel(tr) }))
  );
  const displayedPosition = $derived(scrubSec ?? optimisticSeekSec ?? telemetry.position);
  const progressPct = $derived(
    telemetry.duration > 0
      ? Math.max(0, Math.min(100, (displayedPosition / telemetry.duration) * 100))
      : 0
  );
  const cachePct = $derived(
    telemetry.duration > 0
      ? Math.max(0, Math.min(100, ((telemetry.position + Math.max(0, telemetry.cache_duration)) / telemetry.duration) * 100))
      : 0
  );
  const loopAPct = $derived(
    telemetry.duration > 0 && telemetry.ab_loop_a != null
      ? Math.max(0, Math.min(100, (telemetry.ab_loop_a / telemetry.duration) * 100))
      : null
  );
  const loopBPct = $derived(
    telemetry.duration > 0 && telemetry.ab_loop_b != null
      ? Math.max(0, Math.min(100, (telemetry.ab_loop_b / telemetry.duration) * 100))
      : null
  );
  const loopLeftPct = $derived(
    loopAPct != null && loopBPct != null ? Math.min(loopAPct, loopBPct) : null
  );
  const loopWidthPct = $derived(
    loopAPct != null && loopBPct != null ? Math.abs(loopBPct - loopAPct) : null
  );
  const hoveredChapter = $derived.by(() => {
    if (!hoveringTimeline || telemetry.chapters.length === 0) return null;
    let found = null as (typeof telemetry.chapters)[number] | null;
    for (const ch of telemetry.chapters) {
      if (ch.time <= hoverSec + 0.5) found = ch;
      else break;
    }
    return found;
  });

  const speedOptions = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

  function formatSpeed(spd: number): string {
    const clean = Number(spd.toFixed(2));
    return `${clean}×`;
  }

  $effect(() => {
    const popoverOpen = showSpeedPopover || showVolumePopover || showAudioPopover;
    onPopoverOpenChange?.(popoverOpen);
    // Only pin while actively scrubbing or using a popover — a stationary cursor
    // parked over the bar should still auto-hide after the idle timeout.
    onHudPinChange?.(scrubbing || popoverOpen);
  });

  // Report distance from bottom of viewport to top edge of bar (immune to translate-y hide animation).
  $effect(() => {
    if (barHeight > 0) {
      const bottomOffsetPx = compact ? 10 : 20;
      onBarClearanceChange?.(bottomOffsetPx + barHeight);
    }
  });

  $effect(() => {
    if (!visible) {
      hoveringBar = false;
      showSpeedPopover = false;
      showVolumePopover = false;
      showAudioPopover = false;
    }
  });

  // Reset hover pin across fullscreen Space transitions (mouseleave may not fire in WKWebView).
  $effect(() => {
    const fs = isFullscreen;
    if (lastFullscreen !== null && fs !== lastFullscreen) {
      hoveringBar = false;
      showSpeedPopover = false;
      showVolumePopover = false;
      showAudioPopover = false;
    }
    lastFullscreen = fs;
  });

  $effect(() => {
    if (closePopoversSignal !== lastCloseSignal) {
      lastCloseSignal = closePopoversSignal;
      showSpeedPopover = false;
      showVolumePopover = false;
      showAudioPopover = false;
    }
  });

  // Reset hover preview cache and scrub state when switching media files.
  $effect(() => {
    if (telemetry.path !== lastMediaPath) {
      lastMediaPath = telemetry.path;
      previewReqSeq++;
      lastPreviewBucket = -999;
      if (previewTimer) {
        clearTimeout(previewTimer);
        previewTimer = null;
      }
      if (previewUrl) {
        URL.revokeObjectURL(previewUrl);
        previewUrl = null;
      }
      scrubbing = false;
      scrubSec = null;
      optimisticSeekSec = null;
    }
  });

  $effect(() => {
    if (optimisticSeekSec != null && Math.abs(telemetry.position - optimisticSeekSec) < 2.0) {
      optimisticSeekSec = null;
      if (optimisticTimer) {
        clearTimeout(optimisticTimer);
        optimisticTimer = null;
      }
    }
  });

  $effect(() => {
    return () => {
      if (previewTimer) clearTimeout(previewTimer);
      if (optimisticTimer) clearTimeout(optimisticTimer);
      if (previewUrl) URL.revokeObjectURL(previewUrl);
    };
  });

  function pointerToSec(e: PointerEvent | MouseEvent): { pct: number; sec: number } {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const pct = rect.width > 0 ? Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width)) : 0;
    return { pct, sec: pct * telemetry.duration };
  }

  function commitOptimisticSeek(target: number) {
    optimisticSeekSec = target;
    if (optimisticTimer) clearTimeout(optimisticTimer);
    optimisticTimer = setTimeout(() => {
      optimisticSeekSec = null;
    }, 900);
  }

  function schedulePreview(sec: number) {
    if (!api.isTauriRuntime() || telemetry.duration <= 0) return;
    const bucket = Math.round(sec / 2.0);
    if (bucket === lastPreviewBucket) return;
    if (previewTimer) clearTimeout(previewTimer);
    previewTimer = setTimeout(async () => {
      const seq = ++previewReqSeq;
      try {
        const raw = await api.getPreviewFrame(bucket * 2.0);
        if (seq !== previewReqSeq || !hoveringTimeline) return;
        lastPreviewBucket = bucket;
        const blob = new Blob([raw], { type: 'image/jpeg' });
        const next = URL.createObjectURL(blob);
        if (previewUrl) URL.revokeObjectURL(previewUrl);
        previewUrl = next;
      } catch {
        // leave lastPreviewBucket unchanged so retrying this bucket later still works
      }
    }, 180);
  }

  function handleTimelinePointerDown(e: PointerEvent) {
    if (!telemetry.duration || e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    scrubbing = true;
    const { pct, sec } = pointerToSec(e);
    hoverPct = pct * 100;
    hoverSec = sec;
    scrubSec = sec;
    hoveringTimeline = true;
    lastDragSeekMs = performance.now();
    commitOptimisticSeek(sec);
    if (api.isTauriRuntime()) {
      api.seekAbsolute(sec, false).catch(() => {});
    }
  }

  function handleTimelinePointerMove(e: PointerEvent) {
    if (!telemetry.duration) return;
    const { pct, sec } = pointerToSec(e);
    hoverPct = pct * 100;
    hoverSec = sec;
    hoveringTimeline = true;
    schedulePreview(sec);

    if (scrubbing) {
      scrubSec = sec;
      const now = performance.now();
      if (api.isTauriRuntime() && now - lastDragSeekMs >= 110) {
        lastDragSeekMs = now;
        commitOptimisticSeek(sec);
        api.seekAbsolute(sec, false).catch(() => {});
      }
    }
  }

  async function handleTimelinePointerUp(e: PointerEvent) {
    if (!scrubbing) return;
    const el = e.currentTarget as HTMLElement;
    if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
    const { sec } = pointerToSec(e);
    scrubbing = false;
    scrubSec = null;
    commitOptimisticSeek(sec);
    if (api.isTauriRuntime()) {
      await api.seekAbsolute(sec, false);
    }
  }

  function handleTimelineLeave() {
    if (scrubbing) return;
    hoveringTimeline = false;
    previewReqSeq++;
    if (previewTimer) clearTimeout(previewTimer);
  }

  async function handlePlayPause() {
    if (!hasMedia || !api.isTauriRuntime()) return;
    try {
      await api.togglePause();
    } catch (e) {
      onToast(`Playback error: ${e}`);
    }
  }

  async function handleStep(fwd: boolean) {
    if (!hasMedia || !api.isTauriRuntime()) return;
    try {
      await api.frameStep(fwd);
    } catch (e) {
      onToast(`Frame step failed: ${e}`);
    }
  }

  async function handleSeekRel(delta: number) {
    if (!hasMedia || !api.isTauriRuntime()) return;
    try {
      await api.seekRelative(delta);
    } catch {
      // ignore seek errors at bounds
    }
  }

  async function handleEpisode(dir: 1 | -1) {
    if (!api.isTauriRuntime()) return;
    try {
      const next = await api.playNextEpisode(dir);
      if (next) {
        onEpisodeChanged?.();
      } else {
        onToast(dir === 1 ? 'No next episode in folder' : 'Already at first episode');
      }
    } catch (e) {
      onToast(`Episode switch failed: ${e}`);
    }
  }

  async function handleVolume(val: number) {
    if (!api.isTauriRuntime()) return;
    try {
      await api.setVolume(val);
      if (telemetry.muted && val > 0) {
        await api.setMuted(false);
      }
    } catch {
      // ignore
    }
  }

  async function handleMute() {
    if (!api.isTauriRuntime()) return;
    try {
      const next = !telemetry.muted;
      await api.setMuted(next);
      onToast(next ? 'Muted' : 'Unmuted');
    } catch {
      // ignore
    }
  }

  async function handleSpeed(spd: number) {
    showSpeedPopover = false;
    if (!api.isTauriRuntime()) return;
    try {
      await api.setSpeed(spd);
      onToast(`Speed ${formatSpeed(spd)}`);
    } catch {
      // ignore
    }
  }

  async function handleSelectAudioTrack(id: number, label: string) {
    showAudioPopover = false;
    if (!api.isTauriRuntime()) return;
    try {
      await api.setAudioTrack(id);
      onToast(`Audio: ${label}`);
    } catch (e) {
      onToast(`Audio track switch failed: ${e}`);
    }
  }

  function toggleTab(tab: InspectorTab) {
    showSpeedPopover = false;
    showVolumePopover = false;
    showAudioPopover = false;
    onSelectInspector(activeInspector === tab ? 'none' : tab);
  }
</script>

<div
  role="group"
  aria-label="Playback controls"
  bind:offsetHeight={barHeight}
  onmouseenter={() => (hoveringBar = true)}
  onmouseleave={() => (hoveringBar = false)}
  class={`fixed left-1/2 z-[52] -translate-x-1/2 transition-all ${
    visible ? 'duration-150 ease-out' : 'duration-300 ease-in'
  } ${
    compact ? 'bottom-2.5 w-[calc(100vw-20px)]' : 'bottom-5 w-[min(900px,calc(100vw-32px))]'
  } ${visible ? 'translate-y-0 opacity-100' : 'pointer-events-none translate-y-3 opacity-0'}`}
>
  <div class={`chrome rounded-2xl ${compact ? 'px-3 pb-2 pt-2' : 'px-4 pb-3 pt-2.5'}`}>
    <!-- Timeline scrubber with hover frame preview -->
    <div
      class="group relative mb-2 cursor-pointer pb-1.5 pt-2"
      role="slider"
      tabindex="0"
      aria-label="Seek timeline"
      aria-valuemin={0}
      aria-valuemax={Math.round(telemetry.duration)}
      aria-valuenow={Math.round(displayedPosition)}
      onpointerdown={handleTimelinePointerDown}
      onpointermove={handleTimelinePointerMove}
      onpointerup={handleTimelinePointerUp}
      onpointercancel={handleTimelinePointerUp}
      onmouseleave={handleTimelineLeave}
      onkeydown={(e) => {
        if (e.key === 'ArrowRight') {
          e.preventDefault();
          e.stopPropagation();
          handleSeekRel(5);
        } else if (e.key === 'ArrowLeft') {
          e.preventDefault();
          e.stopPropagation();
          handleSeekRel(-5);
        }
      }}
    >
      {#if hoveringTimeline && telemetry.duration > 0}
        <div
          class="pointer-events-none absolute bottom-full mb-3 flex -translate-x-1/2 flex-col items-center gap-1.5"
          style={`left: clamp(72px, ${hoverPct}%, calc(100% - 72px));`}
        >
          {#if previewUrl && !compact}
            <div class="overflow-hidden rounded-lg border border-line-strong bg-black shadow-xl">
              <img src={previewUrl} alt="Frame preview" class="block h-[76px] w-[136px] object-cover" />
            </div>
          {/if}
          <span class="chrome-solid font-mono-tech max-w-[220px] truncate rounded-md px-2 py-0.5 text-[11px] text-ink">
            {formatTime(hoverSec)}{hoveredChapter && !compact ? ` · ${hoveredChapter.title}` : ''}
          </span>
        </div>
      {/if}

      <div class="relative h-[4px] w-full rounded-full bg-white/15 transition-all group-hover:h-[6px]">
        <!-- Cache buffer -->
        <div
          class="absolute inset-y-0 left-0 rounded-full bg-white/20"
          style={`width: ${cachePct}%`}
        ></div>
        <!-- A-B loop range -->
        {#if loopLeftPct != null && loopWidthPct != null}
          <div
            class="absolute inset-y-0 rounded-full bg-white/40"
            style={`left: ${loopLeftPct}%; width: ${loopWidthPct}%`}
          ></div>
        {/if}
        {#if loopAPct != null}
          <div
            class="absolute -top-[3px] -bottom-[3px] w-[2px] -translate-x-1/2 rounded-full bg-ink"
            style={`left: ${loopAPct}%`}
            title="Loop point A"
          ></div>
        {/if}
        {#if loopBPct != null}
          <div
            class="absolute -top-[3px] -bottom-[3px] w-[2px] -translate-x-1/2 rounded-full bg-ink"
            style={`left: ${loopBPct}%`}
            title="Loop point B"
          ></div>
        {/if}
        <!-- Active progress (single solid accent, no gradient) -->
        <div
          class="absolute inset-y-0 left-0 rounded-full bg-accent"
          style={`width: ${progressPct}%`}
        ></div>
        <!-- Chapter marks -->
        {#each telemetry.chapters as ch}
          {#if telemetry.duration > 0}
            <div
              class="absolute bottom-0 top-0 w-[2px] bg-black/50"
              style={`left: ${(ch.time / telemetry.duration) * 100}%`}
              title={ch.title}
            ></div>
          {/if}
        {/each}
        <!-- Scrubber thumb (flat white circle, subtle shadow only) -->
        <div
          class="absolute top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white shadow-[0_1px_4px_rgba(0,0,0,0.6)] transition-transform group-hover:scale-125"
          style={`left: ${progressPct}%`}
        ></div>
      </div>
    </div>

    <!-- Control row -->
    <div class="flex items-center justify-between gap-1.5">
      <!-- Timecodes -->
      <div class={`font-mono-tech flex shrink-0 items-center gap-1.5 text-[11.5px] text-ink-3 ${compact ? 'min-w-[52px]' : 'min-w-[116px]'}`}>
        <span class="text-ink">{formatTime(displayedPosition)}</span>
        {#if !compact}
          <span>/</span>
          <span>{formatTime(telemetry.duration)}</span>
        {/if}
      </div>

      <!-- Center transport -->
      <div class="flex items-center gap-0.5">
        {#if !compact}
          <button
            type="button"
            class="icon-btn disabled:opacity-40"
            title="Previous episode"
            aria-label="Previous episode"
            disabled={!hasMedia}
            onclick={() => handleEpisode(-1)}
          >
            <Icon name="prev" size={16} />
          </button>
        {/if}
        <button
          type="button"
          class="icon-btn disabled:opacity-40"
          title="Back 10 seconds"
          aria-label="Back 10 seconds"
          disabled={!hasMedia}
          onclick={() => handleSeekRel(-10)}
        >
          <Icon name="rewind" size={16} />
        </button>
        {#if !compact}
          <button
            type="button"
            class="icon-btn hidden sm:inline-flex disabled:opacity-40"
            title="Previous frame"
            aria-label="Previous frame"
            disabled={!hasMedia}
            onclick={() => handleStep(false)}
          >
            <Icon name="step-back" size={14} />
          </button>
        {/if}
        <button
          type="button"
          class={`mx-1 flex items-center justify-center rounded-full bg-accent text-accent-ink transition-colors hover:bg-accent-hover active:scale-95 disabled:opacity-40 ${
            compact ? 'h-8 w-8' : 'h-9 w-9'
          }`}
          title={telemetry.eof ? 'Replay (Space)' : telemetry.paused ? 'Play (Space)' : 'Pause (Space)'}
          aria-label={telemetry.eof ? 'Replay' : telemetry.paused ? 'Play' : 'Pause'}
          disabled={!hasMedia}
          onclick={handlePlayPause}
        >
          <Icon name={telemetry.paused ? 'play' : 'pause'} size={compact ? 15 : 17} />
        </button>
        {#if !compact}
          <button
            type="button"
            class="icon-btn hidden sm:inline-flex disabled:opacity-40"
            title="Next frame"
            aria-label="Next frame"
            disabled={!hasMedia}
            onclick={() => handleStep(true)}
          >
            <Icon name="step-fwd" size={14} />
          </button>
        {/if}
        <button
          type="button"
          class="icon-btn disabled:opacity-40"
          title="Forward 10 seconds"
          aria-label="Forward 10 seconds"
          disabled={!hasMedia}
          onclick={() => handleSeekRel(10)}
        >
          <Icon name="forward" size={16} />
        </button>
        {#if !compact}
          <button
            type="button"
            class="icon-btn disabled:opacity-40"
            title="Next episode"
            aria-label="Next episode"
            disabled={!hasMedia}
            onclick={() => handleEpisode(1)}
          >
            <Icon name="next" size={16} />
          </button>
        {/if}
      </div>

      <!-- Right utility controls -->
      <div class="flex shrink-0 items-center gap-0.5">
        <!-- Speed picker -->
        {#if !compact}
          <div class="relative">
            <button
              type="button"
              class="btn btn-ghost font-mono-tech h-8 px-2 text-[11.5px] text-ink-2"
              title="Playback speed"
              aria-expanded={showSpeedPopover}
              onclick={() => {
                showSpeedPopover = !showSpeedPopover;
                showVolumePopover = false;
                showAudioPopover = false;
              }}
            >
              {formatSpeed(telemetry.speed)}
            </button>
            {#if showSpeedPopover}
              <div class="chrome-solid absolute bottom-full right-0 mb-3 grid w-24 grid-cols-1 gap-0.5 rounded-xl p-1">
                {#each speedOptions as spd}
                  <button
                    type="button"
                    class={`font-mono-tech rounded-lg px-2.5 py-1 text-left text-[11.5px] transition-colors ${
                      Math.abs(telemetry.speed - spd) < 0.01
                        ? 'bg-accent text-accent-ink font-medium'
                        : 'text-ink-2 hover:bg-white/10 hover:text-ink'
                    }`}
                    onclick={() => handleSpeed(spd)}
                  >
                    {spd}×
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <!-- Volume & gain popover -->
        <div class="relative">
          <button
            type="button"
            class={`icon-btn ${telemetry.muted ? 'text-accent' : ''}`}
            title={telemetry.muted ? 'Unmute / Volume' : 'Volume'}
            aria-label="Volume"
            aria-expanded={showVolumePopover}
            onclick={() => {
              showVolumePopover = !showVolumePopover;
              showSpeedPopover = false;
              showAudioPopover = false;
            }}
          >
            <Icon name={telemetry.muted || telemetry.volume === 0 ? 'mute' : 'volume'} size={16} />
          </button>
          {#if showVolumePopover}
            <div class="chrome-solid absolute bottom-full right-0 mb-3 flex w-52 flex-col gap-2.5 rounded-xl p-3">
              <div class="flex items-center justify-between text-[12px]">
                <button
                  type="button"
                  class="flex items-center gap-1.5 text-ink-2 hover:text-ink"
                  onclick={handleMute}
                >
                  <Icon name={telemetry.muted ? 'mute' : 'volume'} size={13} />
                  <span>{telemetry.muted ? 'Unmute' : 'Mute'}</span>
                </button>
                <span class={`font-mono-tech ${telemetry.volume > 100 && !telemetry.muted ? 'text-accent' : 'text-ink'}`}>
                  {telemetry.muted ? 'Muted' : `${Math.round(telemetry.volume)}%`}
                </span>
              </div>
              <input
                type="range"
                min="0"
                max="400"
                step="5"
                value={telemetry.volume}
                aria-label="Volume gain"
                class="lumen-slider w-full"
                oninput={(e) => handleVolume(Number((e.currentTarget as HTMLInputElement).value))}
              />
              <div class="font-mono-tech flex justify-between text-[10.5px] text-ink-3">
                <button type="button" class="hover:text-ink" onclick={() => handleVolume(0)}>0%</button>
                <button type="button" class="hover:text-ink" onclick={() => handleVolume(100)}>100%</button>
                <button type="button" class="hover:text-ink" onclick={() => handleVolume(400)}>400%</button>
              </div>
            </div>
          {/if}
        </div>

        {#if !compact}
          <div class="relative">
            <button
              type="button"
              class={`icon-btn disabled:opacity-40 ${showAudioPopover ? 'text-accent' : ''}`}
              title="Audio language (G)"
              aria-label="Audio language"
              aria-expanded={showAudioPopover}
              disabled={audioTracks.length === 0}
              onclick={() => {
                showAudioPopover = !showAudioPopover;
                showSpeedPopover = false;
                showVolumePopover = false;
              }}
            >
              <Icon name="languages" size={16} />
            </button>
            {#if showAudioPopover}
              <div class="chrome-solid absolute bottom-full right-0 mb-3 max-h-72 w-64 overflow-y-auto rounded-xl p-1">
                <div class="label px-2.5 pb-1 pt-1">Audio language</div>
                {#each audioTracks as { tr, info } (tr.id)}
                  <button
                    type="button"
                    class={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] transition-colors ${
                      tr.selected
                        ? 'bg-accent/15 text-ink font-medium'
                        : 'text-ink-2 hover:bg-white/10 hover:text-ink'
                    }`}
                    onclick={() => handleSelectAudioTrack(tr.id, info.primary)}
                  >
                    <span class="flex min-w-0 items-center gap-2">
                      <span class="flex w-3.5 shrink-0 items-center justify-center">
                        {#if tr.selected}
                          <Icon name="check" size={12} class="text-accent" />
                        {/if}
                      </span>
                      <span class="min-w-0">
                        <span class="block truncate">{info.primary}</span>
                        {#if info.badges.length > 0}
                          <span class="block text-[10px] text-ink-3">{info.badges.join(' · ')}</span>
                        {/if}
                      </span>
                    </span>
                    {#if info.meta}
                      <span class="shrink-0 font-mono-tech text-[10.5px] text-ink-3">{info.meta}</span>
                    {/if}
                  </button>
                {/each}
              </div>
            {/if}
          </div>

          <button
            type="button"
            class="icon-btn"
            aria-pressed={activeInspector === 'subtitles'}
            title="Subtitles"
            aria-label="Subtitles"
            onclick={() => toggleTab('subtitles')}
          >
            <Icon name="subtitles" size={16} />
          </button>

          <button
            type="button"
            class="icon-btn"
            aria-pressed={activeInspector === 'audio'}
            title="Audio & EQ"
            aria-label="Audio & EQ"
            onclick={() => toggleTab('audio')}
          >
            <Icon name="audio" size={16} />
          </button>

          <button
            type="button"
            class="icon-btn"
            aria-pressed={activeInspector === 'video'}
            title="Video & shaders"
            aria-label="Video & shaders"
            onclick={() => toggleTab('video')}
          >
            <Icon name="sliders" size={16} />
          </button>

          <button
            type="button"
            class="icon-btn hidden md:inline-flex"
            aria-pressed={activeInspector === 'cast'}
            title="Cast & remote"
            aria-label="Cast & remote"
            onclick={() => toggleTab('cast')}
          >
            <Icon name="cast" size={16} />
          </button>
        {/if}

        <button
          type="button"
          class="icon-btn"
          aria-pressed={isFullscreen}
          title={isFullscreen ? 'Exit full screen (F)' : 'Full screen (F)'}
          aria-label={isFullscreen ? 'Exit full screen' : 'Full screen'}
          onclick={onToggleFullscreen}
        >
          <Icon name={isFullscreen ? 'exit-fullscreen' : 'fullscreen'} size={15} />
        </button>
      </div>
    </div>
  </div>
</div>
