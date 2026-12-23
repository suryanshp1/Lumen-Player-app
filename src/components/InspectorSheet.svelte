<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import Icon from './Icon.svelte';
  import * as api from '../lib/api';
  import { EQ_BAND_LABELS, EQ_PRESETS, resolutionLabel } from '../lib/format';
  import { formatAudioTrackLabel, formatSubTrackLabel } from '../lib/audioTracks';
  import {
    ASPECT_RATIO_OPTIONS,
    FIT_MODE_OPTIONS,
    zoomDisplayLabel,
  } from '../lib/gestures';
  import type {
    AspectRatioPreset,
    CastServerInfo,
    DiscoveredCastDevice,
    EqualizerConfig,
    FitMode,
    HardwareCapabilities,
    InspectorTab,
    PictureConfig,
    PlaybackTelemetry,
    SpatialMode,
    SubtitleSearchResult,
  } from '../lib/types';

  interface Props {
    tab: InspectorTab;
    telemetry: PlaybackTelemetry;
    capabilities: HardwareCapabilities | null;
    equalizer: EqualizerConfig;
    picture: PictureConfig;
    ambientMode: boolean;
    onClose: () => void;
    onSelectTab: (t: InspectorTab) => void;
    onEqualizerChange: (next: EqualizerConfig) => void;
    onPictureChange: (next: PictureConfig) => void;
    onAmbientToggle: (enabled: boolean) => void;
    onToast: (msg: string) => void;
  }

  let {
    tab,
    telemetry,
    capabilities,
    equalizer,
    picture,
    ambientMode,
    onClose,
    onSelectTab,
    onEqualizerChange,
    onPictureChange,
    onAmbientToggle,
    onToast,
  }: Props = $props();

  let castDevices = $state<DiscoveredCastDevice[]>([]);
  let scanningCast = $state(false);
  let castServer = $state<CastServerInfo | null>(null);
  let castRetryTimer: ReturnType<typeof setTimeout> | null = null;
  let eqApplyTimer: ReturnType<typeof setTimeout> | null = null;
  let ocrText = $state('');
  let ocrBusy = $state(false);
  let audioDriver = $state('coreaudio');
  let passthrough = $state(false);
  let osdbHasKey = $state(false);
  let editingOsdbKey = $state(false);
  let osdbKeyInput = $state('');
  let osdbQuery = $state('');
  let osdbLang = $state('en');
  let osdbResults = $state<SubtitleSearchResult[]>([]);
  let osdbBusy = $state(false);
  let osdbDownloadingId = $state<number | null>(null);

  const audioTracks = $derived(
    telemetry.tracks
      .filter((t) => t.type === 'audio')
      .map((tr) => ({ tr, info: formatAudioTrackLabel(tr) }))
  );
  const subTracks = $derived(
    telemetry.tracks
      .filter((t) => t.type === 'sub')
      .map((tr) => ({ tr, info: formatSubTrackLabel(tr) }))
  );

  const eqSvgPath = $derived.by(() => {
    const pts = equalizer.bands.map((g, i) => {
      const x = 14 + (i / 9) * 292;
      const y = 44 - (g / 12) * 32;
      return `${i === 0 ? 'M' : 'L'} ${x.toFixed(1)} ${y.toFixed(1)}`;
    });
    return pts.join(' ');
  });

  const tabTitles: Record<Exclude<InspectorTab, 'none'>, string> = {
    signal: 'Signal path',
    audio: 'Audio & EQ',
    video: 'Video & shaders',
    subtitles: 'Subtitles',
    cast: 'Cast & remote',
  };

  $effect(() => {
    if (tab === 'audio') {
      if (telemetry.audio.output_driver) {
        audioDriver = telemetry.audio.output_driver;
      }
      passthrough = Boolean(telemetry.audio.spdif_mode);
    }
    if (tab === 'cast' && api.isTauriRuntime() && !castServer) {
      const fetchCast = () => {
        api
          .getCastServerInfo()
          .then((s) => {
            castServer = s;
            if (castRetryTimer) {
              clearTimeout(castRetryTimer);
              castRetryTimer = null;
            }
          })
          .catch(() => {
            if (tab === 'cast' && !castServer) {
              if (castRetryTimer) clearTimeout(castRetryTimer);
              castRetryTimer = setTimeout(fetchCast, 1500);
            }
          });
      };
      fetchCast();
    }
    if (tab === 'subtitles' && api.isTauriRuntime()) {
      api.hasOpenSubtitlesKey().then((v) => (osdbHasKey = v)).catch(() => {});
    }
    return () => {
      if (castRetryTimer) {
        clearTimeout(castRetryTimer);
        castRetryTimer = null;
      }
    };
  });

  $effect(() => {
    return () => {
      if (eqApplyTimer) clearTimeout(eqApplyTimer);
      if (castRetryTimer) clearTimeout(castRetryTimer);
    };
  });

  async function saveOsdbKey() {
    if (!api.isTauriRuntime() || !osdbKeyInput.trim()) return;
    osdbHasKey = await api.saveOpenSubtitlesKey(osdbKeyInput.trim());
    osdbKeyInput = '';
    editingOsdbKey = false;
    onToast('API key saved');
  }

  async function searchOsdb() {
    if (!api.isTauriRuntime()) return;
    osdbBusy = true;
    try {
      osdbResults = await api.searchOpenSubtitles(osdbQuery.trim() || undefined, osdbLang);
      if (osdbResults.length === 0) onToast('No matching subtitles found');
    } catch (e) {
      onToast(`${e}`);
    } finally {
      osdbBusy = false;
    }
  }

  async function downloadOsdbSub(fileId: number) {
    if (!api.isTauriRuntime()) return;
    osdbDownloadingId = fileId;
    try {
      const saved = await api.downloadAndLoadSubtitle(fileId);
      onToast(`Loaded ${saved.split('/').pop()}`);
    } catch (e) {
      onToast(`Download failed: ${e}`);
    } finally {
      osdbDownloadingId = null;
    }
  }

  async function applyPreset(name: string) {
    if (eqApplyTimer) {
      clearTimeout(eqApplyTimer);
      eqApplyTimer = null;
    }
    const bands = EQ_PRESETS[name] ?? EQ_PRESETS.Flat;
    const next: EqualizerConfig = { ...equalizer, preset: name, bands: [...bands], enabled: true };
    onEqualizerChange(next);
    if (api.isTauriRuntime()) await api.applyEqualizer(next);
    onToast(`EQ: ${name}`);
  }

  function updateBand(idx: number, val: number) {
    const bands = [...equalizer.bands];
    bands[idx] = val;
    const next: EqualizerConfig = { ...equalizer, bands, preset: 'Custom', enabled: true };
    onEqualizerChange(next);
    if (api.isTauriRuntime()) {
      if (eqApplyTimer) clearTimeout(eqApplyTimer);
      eqApplyTimer = setTimeout(() => {
        api.applyEqualizer(next).catch(() => {});
      }, 45);
    }
  }

  async function toggleAudioFlag(
    key: 'voice_boost' | 'night_mode' | 'enabled' | 'spatial_upmix_stereo' | 'spatial_bass_boost'
  ) {
    if (eqApplyTimer) {
      clearTimeout(eqApplyTimer);
      eqApplyTimer = null;
    }
    const next: EqualizerConfig = { ...equalizer, [key]: !equalizer[key] };
    onEqualizerChange(next);
    if (api.isTauriRuntime()) await api.applyEqualizer(next);
  }

  async function setSpatialMode(mode: SpatialMode) {
    if (eqApplyTimer) {
      clearTimeout(eqApplyTimer);
      eqApplyTimer = null;
    }
    const next: EqualizerConfig = { ...equalizer, spatial_mode: mode };
    onEqualizerChange(next);
    if (api.isTauriRuntime()) await api.applyEqualizer(next);
    const labels: Record<SpatialMode, string> = {
      off: '3D Theater: Off',
      studio: '3D Theater: Studio',
      cinema: '3D Theater: Cinema',
      speakers_wide: '3D Theater: Speakers',
    };
    onToast(labels[mode]);
  }

  function updateSpatialIntensity(val: number) {
    const next: EqualizerConfig = { ...equalizer, spatial_intensity: val };
    onEqualizerChange(next);
    if (api.isTauriRuntime()) {
      if (eqApplyTimer) clearTimeout(eqApplyTimer);
      eqApplyTimer = setTimeout(() => {
        api.applyEqualizer(next).catch(() => {});
      }, 45);
    }
  }

  async function updateAudioOutput(driver: string, pt: boolean) {
    audioDriver = driver;
    passthrough = pt;
    if (api.isTauriRuntime()) {
      await api.setAudioOutputMode(driver, pt);
      onToast(pt ? `Bitstream: ${driver}` : `Audio output: ${driver}`);
    }
  }

  async function updatePic<K extends keyof PictureConfig>(key: K, val: PictureConfig[K]) {
    const next: PictureConfig = { ...picture, [key]: val };
    onPictureChange(next);
    if (api.isTauriRuntime()) await api.applyPicture(next);
  }

  async function resetPic() {
    const next: PictureConfig = {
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
    };
    onPictureChange(next);
    if (api.isTauriRuntime()) await api.applyPicture(next);
    onToast('Picture reset');
  }

  async function loadExternalSub() {
    if (!api.isTauriRuntime()) return;
    const selected = await open({
      multiple: false,
      filters: [{ name: 'Subtitles', extensions: ['srt', 'ass', 'ssa', 'vtt', 'sub', 'sup'] }],
    });
    if (typeof selected === 'string') {
      await api.addSubtitleFile(selected);
      onToast('Subtitle loaded');
    }
  }

  async function runScanCast() {
    if (!api.isTauriRuntime()) return;
    scanningCast = true;
    try {
      castDevices = await api.discoverCastDevices();
      if (castDevices.length === 0) onToast('No DLNA devices found on your network');
    } finally {
      scanningCast = false;
    }
  }

  async function runOcr() {
    if (!api.isTauriRuntime()) return;
    ocrBusy = true;
    try {
      const txt = await api.ocrCurrentFrame();
      ocrText = txt || 'No text detected on current frame.';
    } catch {
      ocrText = 'Play a video frame first to read text.';
    } finally {
      ocrBusy = false;
    }
  }
</script>

{#if tab !== 'none'}
  <aside
    class="chrome-solid fixed bottom-[120px] right-4 top-14 z-50 flex w-[348px] max-w-[calc(100vw-32px)] flex-col overflow-hidden rounded-2xl"
    aria-label="Inspector"
  >
    <!-- Header + segmented tabs -->
    <div class="border-b border-line px-4 pb-3 pt-3.5">
      <div class="mb-3 flex items-center justify-between">
        <span class="ts-title text-[15px] text-ink">{tabTitles[tab]}</span>
        <button type="button" class="icon-btn h-7 w-7" aria-label="Close" onclick={onClose}>
          <Icon name="x" size={15} />
        </button>
      </div>
      <div class="segmented" role="tablist">
        {#each ['signal', 'audio', 'video', 'subtitles', 'cast'] as InspectorTab[] as t}
          <button
            type="button"
            role="tab"
            aria-selected={tab === t}
            class="capitalize"
            onclick={() => onSelectTab(t)}
          >
            {t === 'subtitles' ? 'Subs' : t}
          </button>
        {/each}
      </div>
    </div>

    <!-- Scrollable body -->
    <div class="flex-1 space-y-5 overflow-y-auto px-4 py-4 text-[12.5px]">
      {#if tab === 'signal'}
        <div class="grid grid-cols-2 gap-2.5">
          <div class="rounded-lg border border-line bg-white/[0.03] p-3">
            <div class="label mb-1">Video</div>
            <div class="tabular text-[14px] font-semibold text-ink">
              {resolutionLabel(telemetry.video.width, telemetry.video.height) || 'Idle'}
            </div>
            <div class="tabular mt-0.5 text-[11.5px] text-ink-3">
              {telemetry.video.codec || '—'} · {telemetry.video.fps ? telemetry.video.fps.toFixed(2) + ' fps' : '—'}
            </div>
          </div>
          <div class="rounded-lg border border-line bg-white/[0.03] p-3">
            <div class="label mb-1">Decoder</div>
            <div class="tabular text-[14px] font-semibold {telemetry.video.hwdec && telemetry.video.hwdec !== 'no' ? 'text-ink' : 'text-accent'}">
              {telemetry.video.hwdec && telemetry.video.hwdec !== 'no' ? telemetry.video.hwdec : 'Software'}
            </div>
            <div class="mt-0.5 font-mono-tech text-[11px] text-ink-3">
              {telemetry.vo_backend} / {telemetry.gpu_context}
            </div>
          </div>
        </div>

        <div class="divide-y divide-line border-y border-line text-[12px]">
          <div class="flex justify-between py-2">
            <span class="text-ink-3">Color</span>
            <span class="text-ink">
              {telemetry.video.dv_profile
                ? `DV P${telemetry.video.dv_profile}`
                : telemetry.video.is_hdr
                  ? `HDR (${telemetry.video.gamma.toUpperCase()})`
                  : 'SDR BT.709'}
            </span>
          </div>
          <div class="flex justify-between py-2">
            <span class="text-ink-3">Primaries</span>
            <span class="font-mono-tech text-[11.5px] text-ink">{telemetry.video.primaries || '—'}</span>
          </div>
          <div class="flex justify-between py-2">
            <span class="text-ink-3">Peak signal</span>
            <span class="tabular text-ink">{telemetry.video.sig_peak > 0 ? telemetry.video.sig_peak.toFixed(2) + '×' : '—'}</span>
          </div>
          <div class="flex justify-between py-2">
            <span class="text-ink-3">Bitrate</span>
            <span class="tabular text-ink">{telemetry.video.bitrate_mbps > 0 ? telemetry.video.bitrate_mbps.toFixed(1) + ' Mbps' : '—'}</span>
          </div>
          <div class="flex justify-between py-2">
            <span class="text-ink-3">Dropped frames</span>
            <span class="tabular {telemetry.video.dropped_frames > 0 ? 'text-accent' : 'text-ink'}">
              {telemetry.video.dropped_frames}
            </span>
          </div>
          <div class="flex justify-between py-2">
            <span class="text-ink-3">Buffer</span>
            <span class="tabular text-ink">{telemetry.cache_duration.toFixed(1)} s</span>
          </div>
          <div class="flex justify-between py-2">
            <span class="text-ink-3">libmpv API</span>
            <span class="tabular text-ink">{telemetry.mpv_api_version}</span>
          </div>
        </div>

        {#if capabilities}
          <div class="space-y-2">
            <div class="label">Audio & display</div>
            <div class="divide-y divide-line border-y border-line text-[12px]">
              <div class="flex justify-between gap-3 py-2">
                <span class="text-ink-3">Output</span>
                <span class="truncate text-ink">{capabilities.audio_device_name}</span>
              </div>
              <div class="flex justify-between py-2">
                <span class="text-ink-3">Format</span>
                <span class="font-mono-tech text-[11.5px] text-ink">{capabilities.recommended_audio_fourcc}</span>
              </div>
              <div class="flex justify-between py-2">
                <span class="text-ink-3">Refresh rate</span>
                <span class="tabular text-ink">{capabilities.display_refresh_hz} Hz</span>
              </div>
              <div class="flex justify-between py-2">
                <span class="text-ink-3">AV1 decode</span>
                <span class="text-ink">{capabilities.vt_av1 ? 'VideoToolbox' : 'Software (dav1d)'}</span>
              </div>
            </div>
          </div>
        {/if}

      {:else if tab === 'audio'}
        <!-- EQ response curve -->
        <div class="rounded-lg border border-line bg-black/30 p-3">
          <div class="mb-1.5 flex items-center justify-between">
            <span class="label">10-band EQ</span>
            <button
              type="button"
              role="switch"
              aria-checked={equalizer.enabled}
              aria-label="Enable equalizer"
              class="switch"
              onclick={() => toggleAudioFlag('enabled')}
            ></button>
          </div>
          <svg viewBox="0 0 320 88" class="h-[72px] w-full">
            <line x1="12" y1="44" x2="308" y2="44" stroke="rgba(255,255,255,0.12)" stroke-dasharray="3 3" />
            <path
              d={eqSvgPath}
              fill="none"
              stroke={equalizer.enabled ? '#f2603a' : 'rgba(242,240,236,0.35)'}
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
            {#each equalizer.bands as g, i}
              <circle
                cx={14 + (i / 9) * 292}
                cy={44 - (g / 12) * 32}
                r="2.6"
                fill={equalizer.enabled ? '#f2f0ec' : 'rgba(242,240,236,0.4)'}
              />
            {/each}
          </svg>
        </div>

        <!-- Presets -->
        <div class="flex flex-wrap gap-1.5">
          {#each Object.keys(EQ_PRESETS) as p}
            <button
              type="button"
              class={`rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors ${
                equalizer.preset === p
                  ? 'bg-accent text-accent-ink'
                  : 'bg-white/[0.06] text-ink-2 hover:bg-white/[0.11] hover:text-ink'
              }`}
              onclick={() => applyPreset(p)}
            >
              {p}
            </button>
          {/each}
        </div>

        <!-- Band sliders -->
        <div class="grid grid-cols-10 items-end gap-1 rounded-lg border border-line bg-white/[0.02] px-2 py-3">
          {#each equalizer.bands as g, i}
            <div class="flex flex-col items-center gap-1.5">
              <span class="tabular text-[9.5px] text-ink-3">{g > 0 ? `+${g.toFixed(0)}` : g.toFixed(0)}</span>
              <input
                type="range"
                min="-12"
                max="12"
                step="0.5"
                value={g}
                aria-label={`${EQ_BAND_LABELS[i]} Hz`}
                class="h-20 w-4 cursor-pointer accent-accent"
                style="writing-mode: vertical-lr; direction: rtl;"
                oninput={(e) => updateBand(i, Number((e.currentTarget as HTMLInputElement).value))}
              />
              <span class="tabular text-[9.5px] text-ink-3">{EQ_BAND_LABELS[i]}</span>
            </div>
          {/each}
        </div>

        <!-- Dialogue & loudness toggles -->
        <div class="divide-y divide-line border-y border-line">
          <div class="flex items-center justify-between py-2.5">
            <div>
              <div class="text-[12.5px] font-medium text-ink">Voice boost</div>
              <div class="text-[11.5px] text-ink-3">Clearer dialogue</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={equalizer.voice_boost}
              aria-label="Voice boost"
              class="switch"
              onclick={() => toggleAudioFlag('voice_boost')}
            ></button>
          </div>
          <div class="flex items-center justify-between py-2.5">
            <div>
              <div class="text-[12.5px] font-medium text-ink">Night mode</div>
              <div class="text-[11.5px] text-ink-3">Evens out loud peaks</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={equalizer.night_mode}
              aria-label="Night mode"
              class="switch"
              onclick={() => toggleAudioFlag('night_mode')}
            ></button>
          </div>
        </div>

        <!-- A/V sync offset -->
        <div class="space-y-2">
          <div class="flex items-center justify-between text-[12px]">
            <span class="text-ink-2">Audio sync delay</span>
            <span class="tabular text-ink">{(telemetry.audio_delay * 1000).toFixed(0)} ms</span>
          </div>
          <input
            type="range"
            min="-2"
            max="2"
            step="0.02"
            value={telemetry.audio_delay}
            aria-label="Audio sync delay"
            class="lumen-slider w-full"
            oninput={(e) => api.isTauriRuntime() && api.setAudioDelay(Number((e.currentTarget as HTMLInputElement).value))}
          />
        </div>

        <!-- 3D Theater Virtual Surround -->
        <div class="space-y-2.5 border-t border-line pt-4">
          <div class="flex items-center justify-between">
            <span class="label">3D theater</span>
            {#if equalizer.spatial_mode === 'cinema' || equalizer.spatial_mode === 'studio'}
              <span class="text-[11px] text-ink-3">Headphones</span>
            {:else if equalizer.spatial_mode === 'speakers_wide'}
              <span class="text-[11px] text-ink-3">Speakers</span>
            {/if}
          </div>
          <div class="segmented" role="group" aria-label="3D Theater mode">
            {#each [
              { id: 'off', label: 'Off' },
              { id: 'studio', label: 'Studio' },
              { id: 'cinema', label: 'Cinema' },
              { id: 'speakers_wide', label: 'Wide' },
            ] as m}
              <button
                type="button"
                aria-pressed={equalizer.spatial_mode === m.id}
                onclick={() => setSpatialMode(m.id as SpatialMode)}
              >
                {m.label}
              </button>
            {/each}
          </div>

          {#if passthrough}
            <p class="text-[11.5px] text-ink-3">
              Paused while Bitstream passthrough is active so compressed audio reaches your receiver untouched.
            </p>
          {:else if equalizer.spatial_mode === 'studio'}
            <p class="text-[11.5px] text-ink-3">
              Tight mastering room for clear, outside-the-head surround on any headphones.
            </p>
          {:else if equalizer.spatial_mode === 'cinema'}
            <p class="text-[11.5px] text-ink-3">
              Virtual 7.1 screening room with early wall reflections. Pauses automatically on built-in speakers.
            </p>
          {:else if equalizer.spatial_mode === 'speakers_wide'}
            <p class="text-[11.5px] text-ink-3">
              Widens the soundstage safely for MacBook or desktop speakers without headphone HRTF.
            </p>
          {/if}

          {#if !passthrough && (equalizer.spatial_mode === 'studio' || equalizer.spatial_mode === 'cinema')}
            <div class="space-y-1.5 pt-1">
              <div class="flex items-center justify-between text-[12px]">
                <span class="text-ink-2">Room output trim</span>
                <span class="tabular text-ink">{Math.round(equalizer.spatial_intensity * 100)}%</span>
              </div>
              <input
                type="range"
                min="0"
                max="1"
                step="0.05"
                value={equalizer.spatial_intensity}
                aria-label="Room output trim"
                class="lumen-slider w-full"
                oninput={(e) => updateSpatialIntensity(Number((e.currentTarget as HTMLInputElement).value))}
              />
            </div>
            <div class="divide-y divide-line border-y border-line">
              <div class="flex items-center justify-between py-2">
                <div>
                  <div class="text-[12.5px] font-medium text-ink">Upmix stereo to 7.1</div>
                  <div class="text-[11.5px] text-ink-3">Expands 2.0 tracks before virtualization</div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={equalizer.spatial_upmix_stereo}
                  aria-label="Upmix stereo to 7.1"
                  class="switch"
                  onclick={() => toggleAudioFlag('spatial_upmix_stereo')}
                ></button>
              </div>
              <div class="flex items-center justify-between py-2">
                <div>
                  <div class="text-[12.5px] font-medium text-ink">Sub bass boost</div>
                  <div class="text-[11.5px] text-ink-3">+4 dB LFE cinema punch</div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={equalizer.spatial_bass_boost}
                  aria-label="Sub bass boost"
                  class="switch"
                  onclick={() => toggleAudioFlag('spatial_bass_boost')}
                ></button>
              </div>
            </div>
          {:else if !passthrough && equalizer.spatial_mode === 'speakers_wide'}
            <div class="flex items-center justify-between border-y border-line py-2">
              <div>
                <div class="text-[12.5px] font-medium text-ink">Virtual bass</div>
                <div class="text-[11.5px] text-ink-3">Adds low-end warmth on small speakers</div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={equalizer.spatial_bass_boost}
                aria-label="Virtual bass"
                class="switch"
                onclick={() => toggleAudioFlag('spatial_bass_boost')}
              ></button>
            </div>
          {/if}
        </div>

        <!-- Output engine -->
        <div class="space-y-2">
          <div class="label">Output mode</div>
          <div class="segmented">
            <button
              type="button"
              aria-pressed={audioDriver === 'coreaudio' && !passthrough}
              onclick={() => updateAudioOutput('coreaudio', false)}
            >
              Standard
            </button>
            <button
              type="button"
              aria-pressed={audioDriver === 'coreaudio_exclusive'}
              onclick={() => updateAudioOutput('coreaudio_exclusive', true)}
            >
              Bitstream
            </button>
            <button
              type="button"
              aria-pressed={audioDriver === 'avfoundation'}
              onclick={() => updateAudioOutput('avfoundation', false)}
            >
              AVFoundation
            </button>
          </div>
          <p class="text-[11px] text-ink-3">
            Use AVFoundation for native macOS output, Bitstream for HDMI eARC receivers.
          </p>
        </div>

        {#if audioTracks.length > 0}
          <div class="space-y-1.5">
            <div class="label">Tracks</div>
            <div class="divide-y divide-line border-y border-line">
              {#each audioTracks as { tr, info } (tr.id)}
                <button
                  type="button"
                  class="flex w-full items-center justify-between gap-2 py-2 text-left text-[12.5px] transition-colors hover:text-ink {tr.selected ? 'text-accent font-medium' : 'text-ink-2'}"
                  onclick={() => api.isTauriRuntime() && api.setAudioTrack(tr.id)}
                >
                  <span class="min-w-0">
                    <span class="block truncate">{info.primary}</span>
                    {#if info.badges.length > 0}
                      <span class="block text-[10.5px] text-ink-3">{info.badges.join(' · ')}</span>
                    {/if}
                  </span>
                  <span class="shrink-0 font-mono-tech text-[11px] text-ink-3">{info.meta}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}

      {:else if tab === 'video'}
        <!-- Shader presets -->
        <div class="space-y-2">
          <div class="label">Shaders</div>
          <div class="grid grid-cols-2 gap-1.5">
            {#each [
              { id: 'none', label: 'Off' },
              { id: 'crisp', label: 'Lumen Player crisp' },
              { id: 'anime', label: 'Anime lines' },
              { id: 'grain', label: 'Film grain' },
            ] as s}
              <button
                type="button"
                class={`rounded-lg border px-3 py-2 text-left text-[12px] font-medium transition-colors ${
                  picture.shader_preset === s.id
                    ? 'border-accent/60 bg-accent/12 text-ink'
                    : 'border-line bg-white/[0.03] text-ink-2 hover:bg-white/[0.07] hover:text-ink'
                }`}
                onclick={() => updatePic('shader_preset', s.id)}
              >
                {s.label}
              </button>
            {/each}
          </div>
        </div>

        <!-- Ambient & battery -->
        <div class="divide-y divide-line border-y border-line">
          <div class="flex items-center justify-between py-2.5">
            <div>
              <div class="text-[12.5px] font-medium text-ink">Ambient light</div>
              <div class="text-[11.5px] text-ink-3">Soft glow at frame edges</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={ambientMode}
              aria-label="Ambient light"
              class="switch"
              onclick={() => onAmbientToggle(!ambientMode)}
            ></button>
          </div>
          <div class="flex items-center justify-between py-2.5">
            <div>
              <div class="text-[12.5px] font-medium text-ink">Battery saver</div>
              <div class="text-[11.5px] text-ink-3">Lighter decoding profile</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={picture.eco_mode}
              aria-label="Battery saver"
              class="switch"
              onclick={() => updatePic('eco_mode', !picture.eco_mode)}
            ></button>
          </div>
        </div>

        <!-- Picture sliders -->
        <div class="space-y-3">
          {#each [
            { key: 'brightness', label: 'Brightness', min: -50, max: 50, step: 1 },
            { key: 'contrast', label: 'Contrast', min: -50, max: 50, step: 1 },
            { key: 'saturation', label: 'Saturation', min: -50, max: 50, step: 1 },
            { key: 'gamma', label: 'Gamma', min: -50, max: 50, step: 1 },
            { key: 'sharpen', label: 'Sharpness', min: -1, max: 2, step: 0.1 },
          ] as ctl}
            <div class="space-y-1.5">
              <div class="flex justify-between text-[12px]">
                <span class="text-ink-2">{ctl.label}</span>
                <span class="tabular text-ink">
                  {Number(picture[ctl.key as keyof PictureConfig]).toFixed(ctl.step < 1 ? 1 : 0)}
                </span>
              </div>
              <input
                type="range"
                min={ctl.min}
                max={ctl.max}
                step={ctl.step}
                value={Number(picture[ctl.key as keyof PictureConfig])}
                aria-label={ctl.label}
                class="lumen-slider w-full"
                oninput={(e) =>
                  updatePic(
                    ctl.key as keyof PictureConfig,
                    Number((e.currentTarget as HTMLInputElement).value) as never
                  )}
              />
            </div>
          {/each}
        </div>

        <!-- Processing options -->
        <div class="flex flex-wrap gap-1.5">
          <button
            type="button"
            class={`rounded-md px-2.5 py-1.5 text-[11.5px] font-medium transition-colors ${picture.deinterlace ? 'bg-accent text-accent-ink' : 'bg-white/[0.06] text-ink-2 hover:text-ink'}`}
            onclick={() => updatePic('deinterlace', !picture.deinterlace)}
          >
            Deinterlace
          </button>
          <button
            type="button"
            class={`rounded-md px-2.5 py-1.5 text-[11.5px] font-medium transition-colors ${picture.deband ? 'bg-accent text-accent-ink' : 'bg-white/[0.06] text-ink-2 hover:text-ink'}`}
            onclick={() => updatePic('deband', !picture.deband)}
          >
            Deband
          </button>
          <button
            type="button"
            class={`rounded-md px-2.5 py-1.5 text-[11.5px] font-medium transition-colors ${picture.auto_crop ? 'bg-accent text-accent-ink' : 'bg-white/[0.06] text-ink-2 hover:text-ink'}`}
            onclick={() => updatePic('auto_crop', !picture.auto_crop)}
          >
            Auto-crop
          </button>
          <button
            type="button"
            class={`rounded-md px-2.5 py-1.5 text-[11.5px] font-medium transition-colors ${picture.sdr_to_hdr ? 'bg-accent text-accent-ink' : 'bg-white/[0.06] text-ink-2 hover:text-ink'}`}
            onclick={() => updatePic('sdr_to_hdr', !picture.sdr_to_hdr)}
          >
            SDR to HDR
          </button>
          <button
            type="button"
            class="rounded-md bg-white/[0.06] px-2.5 py-1.5 text-[11.5px] font-medium text-ink-2 hover:text-ink"
            onclick={() => updatePic('rotate', (picture.rotate + 90) % 360)}
          >
            Rotate {picture.rotate}°
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1.5 text-[11.5px] text-ink-3 hover:text-ink"
            onclick={resetPic}
          >
            Reset
          </button>
        </div>

        <!-- Aspect ratio & fit -->
        <div class="space-y-3 border-t border-line pt-4">
          <div class="flex items-center justify-between">
            <span class="label">Aspect ratio & fit</span>
            <button
              type="button"
              class="text-[11.5px] text-ink-3 hover:text-ink"
              onclick={() =>
                api.isTauriRuntime() &&
                api.resetVideoGeometry().then(() => onToast('Aspect & zoom reset')).catch(() => {})}
            >
              Reset
            </button>
          </div>
          <div class="segmented" role="group" aria-label="Fit mode">
            {#each FIT_MODE_OPTIONS as fm}
              <button
                type="button"
                aria-pressed={telemetry.fit_mode === fm.id}
                onclick={() =>
                  api.isTauriRuntime() &&
                  api.setFitMode(fm.id as FitMode).then(() => onToast(`Fit: ${fm.label}`)).catch(() => {})}
              >
                {fm.label === 'Fill (Crop)' ? 'Fill' : fm.label}
              </button>
            {/each}
          </div>
          <div class="grid grid-cols-5 gap-1">
            {#each ASPECT_RATIO_OPTIONS as ar}
              <button
                type="button"
                class={`rounded-md px-1.5 py-1 text-center font-mono-tech text-[11px] transition-colors ${
                  telemetry.aspect_ratio === ar.id
                    ? 'bg-accent text-accent-ink font-medium'
                    : 'bg-white/[0.06] text-ink-2 hover:bg-white/[0.11] hover:text-ink'
                }`}
                onclick={() =>
                  api.isTauriRuntime() &&
                  api.setAspectRatio(ar.id as AspectRatioPreset).then(() => onToast(`Aspect: ${ar.label}`)).catch(() => {})}
              >
                {ar.id === 'no' ? 'Auto' : ar.label}
              </button>
            {/each}
          </div>
          <div class="space-y-1.5">
            <div class="flex justify-between text-[12px]">
              <span class="text-ink-2">Zoom</span>
              <span class="tabular text-ink">{zoomDisplayLabel(telemetry.video_zoom)}</span>
            </div>
            <input
              type="range"
              min="-1"
              max="2"
              step="0.05"
              value={telemetry.video_zoom}
              aria-label="Video zoom"
              class="lumen-slider w-full"
              oninput={(e) =>
                api.isTauriRuntime() &&
                api.setVideoZoom(Number((e.currentTarget as HTMLInputElement).value)).catch(() => {})}
            />
          </div>
        </div>

        <!-- A-B loop -->
        <div class="space-y-2 border-t border-line pt-4">
          <div class="label">A–B loop</div>
          <div class="grid grid-cols-3 gap-1.5">
            <button
              type="button"
              class="btn btn-quiet"
              onclick={() =>
                api.isTauriRuntime() &&
                api.setAbLoop('a').then((v) => onToast(v != null ? 'Loop point A set' : 'Play a video first')).catch(() => {})}
            >
              Set A
            </button>
            <button
              type="button"
              class="btn btn-quiet"
              onclick={() =>
                api.isTauriRuntime() &&
                api.setAbLoop('b').then((v) => onToast(v != null ? 'Loop point B set' : 'Play a video first')).catch(() => {})}
            >
              Set B
            </button>
            <button
              type="button"
              class="btn btn-ghost"
              onclick={() =>
                api.isTauriRuntime() &&
                api.setAbLoop('clear').then(() => onToast('Loop cleared')).catch(() => {})}
            >
              Clear
            </button>
          </div>
        </div>

      {:else if tab === 'subtitles'}
        <div class="flex gap-2">
          <button type="button" class="btn btn-quiet flex-1" onclick={loadExternalSub}>
            <Icon name="plus" size={13} />
            Load file
          </button>
          <button
            type="button"
            class="btn btn-quiet"
            onclick={runOcr}
            disabled={ocrBusy}
          >
            <Icon name="text" size={13} />
            {ocrBusy ? 'Reading…' : 'Read text'}
          </button>
        </div>

        <!-- HDR subtitle brightness -->
        <div class="space-y-1.5">
          <div class="flex justify-between text-[12px]">
            <span class="text-ink-2">HDR subtitle brightness</span>
            <span class="tabular text-ink">{Math.round(picture.hdr_subtitle_peak * 100)}%</span>
          </div>
          <input
            type="range"
            min="0.3"
            max="1.4"
            step="0.05"
            value={picture.hdr_subtitle_peak}
            aria-label="HDR subtitle brightness"
            class="lumen-slider w-full"
            oninput={(e) => updatePic('hdr_subtitle_peak', Number((e.currentTarget as HTMLInputElement).value))}
          />
          <p class="text-[11.5px] text-ink-3">Dims pure-white captions during dark HDR scenes.</p>
        </div>

        <!-- OpenSubtitles -->
        <div class="space-y-2.5 border-t border-line pt-4">
          <div class="flex items-center justify-between">
            <span class="label">OpenSubtitles</span>
            {#if osdbHasKey && !editingOsdbKey}
              <button
                type="button"
                class="text-[11.5px] text-ink-3 hover:text-ink"
                onclick={() => (editingOsdbKey = true)}
              >
                Change key
              </button>
            {:else if osdbHasKey && editingOsdbKey}
              <button
                type="button"
                class="text-[11.5px] text-ink-3 hover:text-ink"
                onclick={() => {
                  editingOsdbKey = false;
                  osdbKeyInput = '';
                }}
              >
                Cancel
              </button>
            {/if}
          </div>

          {#if !osdbHasKey || editingOsdbKey}
            <div class="flex gap-1.5">
              <input
                bind:value={osdbKeyInput}
                type="password"
                placeholder="OpenSubtitles API key"
                aria-label="OpenSubtitles API key"
                class="field font-mono-tech flex-1"
                onkeydown={(e) => e.key === 'Enter' && saveOsdbKey()}
              />
              <button type="button" class="btn btn-primary h-8 shrink-0" onclick={saveOsdbKey}>
                Save
              </button>
            </div>
          {:else}
            <div class="flex gap-1.5">
              <input
                bind:value={osdbQuery}
                placeholder="Match by file or title…"
                aria-label="Search subtitles"
                class="field flex-1"
                onkeydown={(e) => e.key === 'Enter' && searchOsdb()}
              />
              <select bind:value={osdbLang} aria-label="Subtitle language" class="field w-[62px] shrink-0 px-1.5">
                <option value="en">EN</option>
                <option value="es">ES</option>
                <option value="fr">FR</option>
                <option value="de">DE</option>
                <option value="ja">JA</option>
                <option value="hi">HI</option>
                <option value="ko">KO</option>
                <option value="zh-cn">ZH</option>
              </select>
              <button
                type="button"
                class="btn btn-primary h-8 shrink-0"
                onclick={searchOsdb}
                disabled={osdbBusy}
              >
                {osdbBusy ? '…' : 'Find'}
              </button>
            </div>
          {/if}

          {#if osdbResults.length > 0}
            <div class="max-h-44 divide-y divide-line overflow-y-auto border-y border-line">
              {#each osdbResults as sub (sub.file_id)}
                <div class="flex items-center justify-between gap-2 py-2">
                  <div class="min-w-0">
                    <div class="truncate text-[12px] text-ink">{sub.release}</div>
                    <div class="tabular mt-0.5 flex items-center gap-1.5 text-[11px] text-ink-3">
                      {#if sub.moviehash_match}
                        <span class="text-accent">Exact match</span><span>·</span>
                      {/if}
                      <span class="uppercase">{sub.language} {sub.format}</span>
                      <span>·</span>
                      <span>{sub.download_count} dl</span>
                    </div>
                  </div>
                  <button
                    type="button"
                    class="btn btn-quiet h-7 shrink-0 px-2.5 text-[11.5px]"
                    onclick={() => downloadOsdbSub(sub.file_id)}
                    disabled={osdbDownloadingId === sub.file_id}
                  >
                    {osdbDownloadingId === sub.file_id ? '…' : 'Load'}
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <!-- Timing & scale -->
        <div class="space-y-3 border-t border-line pt-4">
          <div class="space-y-1.5">
            <div class="flex justify-between text-[12px]">
              <span class="text-ink-2">Timing offset</span>
              <span class="tabular text-ink">{(telemetry.sub_delay * 1000).toFixed(0)} ms</span>
            </div>
            <input
              type="range"
              min="-5"
              max="5"
              step="0.05"
              value={telemetry.sub_delay}
              aria-label="Subtitle timing offset"
              class="lumen-slider w-full"
              oninput={(e) => api.isTauriRuntime() && api.setSubDelay(Number((e.currentTarget as HTMLInputElement).value))}
            />
          </div>
          <div class="space-y-1.5">
            <div class="flex justify-between text-[12px]">
              <span class="text-ink-2">Text size</span>
              <span class="tabular text-ink">{telemetry.sub_scale.toFixed(2)}×</span>
            </div>
            <input
              type="range"
              min="0.5"
              max="2.2"
              step="0.05"
              value={telemetry.sub_scale}
              aria-label="Subtitle text size"
              class="lumen-slider w-full"
              oninput={(e) => api.isTauriRuntime() && api.setSubScale(Number((e.currentTarget as HTMLInputElement).value))}
            />
          </div>
        </div>

        <!-- Tracks -->
        <div class="space-y-1.5 border-t border-line pt-4">
          <div class="label">Primary track</div>
          <div class="divide-y divide-line border-y border-line">
            <button
              type="button"
              class={`flex w-full items-center justify-between py-2 text-left text-[12.5px] ${telemetry.current_sub_id === 0 ? 'font-medium text-accent' : 'text-ink-2 hover:text-ink'}`}
              onclick={() => api.isTauriRuntime() && api.setSubTrack(0)}
            >
              Off
            </button>
            {#each subTracks as { tr, info } (tr.id)}
              <button
                type="button"
                class={`flex w-full items-center justify-between gap-2 py-2 text-left text-[12.5px] ${tr.selected ? 'font-medium text-accent' : 'text-ink-2 hover:text-ink'}`}
                onclick={() => api.isTauriRuntime() && api.setSubTrack(tr.id)}
              >
                <span class="min-w-0">
                  <span class="block truncate">{info.primary}</span>
                  {#if info.badges.length > 0}
                    <span class="block text-[10.5px] text-ink-3">{info.badges.join(' · ')}</span>
                  {/if}
                </span>
                <span class="shrink-0 font-mono-tech text-[11px] text-ink-3">{info.meta}</span>
              </button>
            {/each}
          </div>
        </div>

        {#if subTracks.length > 1}
          <div class="space-y-2">
            <div class="label">Secondary track</div>
            <div class="flex flex-wrap gap-1.5">
              <button
                type="button"
                class={`rounded-md px-2.5 py-1 text-[11.5px] font-medium ${telemetry.secondary_sub_id === 0 ? 'bg-accent text-accent-ink' : 'bg-white/[0.06] text-ink-2 hover:text-ink'}`}
                onclick={() => api.isTauriRuntime() && api.setSecondarySubTrack(0)}
              >
                None
              </button>
              {#each subTracks as { tr } (tr.id)}
                <button
                  type="button"
                  class={`rounded-md px-2.5 py-1 text-[11.5px] font-medium ${telemetry.secondary_sub_id === tr.id ? 'bg-accent text-accent-ink' : 'bg-white/[0.06] text-ink-2 hover:text-ink'}`}
                  onclick={() => api.isTauriRuntime() && api.setSecondarySubTrack(tr.id)}
                >
                  {tr.title || (tr.lang ? `${tr.lang} (${tr.id})` : `Sub ${tr.id}`)}
                </button>
              {/each}
            </div>
          </div>
        {/if}

        {#if ocrText}
          <div class="space-y-2 rounded-lg border border-line bg-black/30 p-3">
            <div class="flex items-center justify-between">
              <span class="label">Recognized text</span>
              <button
                type="button"
                class="text-[11.5px] text-accent hover:text-accent-hover"
                onclick={() => {
                  navigator.clipboard.writeText(ocrText);
                  onToast('Text copied');
                }}
              >
                Copy
              </button>
            </div>
            <pre class="max-h-36 overflow-y-auto whitespace-pre-wrap font-mono-tech text-[11.5px] text-ink">{ocrText}</pre>
          </div>
        {/if}

      {:else if tab === 'cast'}
        <button
          type="button"
          class="btn btn-primary w-full justify-center"
          onclick={runScanCast}
          disabled={scanningCast}
        >
          <Icon name="refresh" size={13} class={scanningCast ? 'animate-spin' : ''} />
          {scanningCast ? 'Scanning network…' : 'Find TVs on Wi-Fi'}
        </button>

        {#if castDevices.length > 0}
          <div class="divide-y divide-line border-y border-line">
            {#each castDevices as dev}
              <div class="py-2.5">
                <div class="flex items-center justify-between">
                  <span class="text-[12.5px] font-medium text-ink">{dev.name}</span>
                  <span class="text-[11.5px] text-ink-3 capitalize">{dev.protocol}</span>
                </div>
                <div class="font-mono-tech mt-0.5 text-[11px] text-ink-3">{dev.address}</div>
              </div>
            {/each}
          </div>
        {:else}
          <p class="text-[12px] leading-relaxed text-ink-3">
            Supports AirPlay 2, Chromecast, and DLNA TVs on the same network, including compatibility fixes for older Samsung, LG, and Sony sets.
          </p>
        {/if}

        {#if castServer}
          <div class="flex flex-col items-center gap-2.5 border-t border-line pt-4 text-center">
            <div class="label">Phone remote</div>
            <div class="rounded-lg bg-white p-2">
              {@html castServer.qr_svg}
            </div>
            <div class="select-all font-mono-tech text-[11.5px] text-ink-2">{castServer.url}</div>
            <p class="text-[11.5px] text-ink-3">Local Wi-Fi only. No app install required.</p>
          </div>
        {/if}
      {/if}
    </div>
  </aside>
{/if}
