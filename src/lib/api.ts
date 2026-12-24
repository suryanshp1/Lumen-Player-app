import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AiEnvironmentStatus,
  AspectRatioPreset,
  BootstrapInfo,
  CastServerInfo,
  DiscoveredCastDevice,
  EqualizerConfig,
  FitMode,
  HistoryFilter,
  HistoryReplayResult,
  LibraryItem,
  LibrarySyncResult,
  MediaServerConfig,
  MediaSegment,
  OpenMediaResult,
  PictureConfig,
  PlaybackTelemetry,
  RemoteMediaItem,
  ServerHealth,
  SubtitleSearchResult,
  WatchHistoryEntry,
} from './types';

export const isTauriRuntime = () =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function bootstrap(): Promise<BootstrapInfo> {
  return invoke('bootstrap');
}

export async function subscribeTelemetry(
  onUpdate: (snap: PlaybackTelemetry) => void
): Promise<void> {
  const ch = new Channel<PlaybackTelemetry>();
  ch.onmessage = onUpdate;
  await invoke('subscribe_telemetry', { channel: ch });
}

export async function setHudVisible(visible: boolean): Promise<void> {
  return invoke('set_hud_visible', { visible });
}

export async function setCursorHidden(hidden: boolean): Promise<void> {
  return invoke('set_cursor_hidden', { hidden });
}

export async function openMedia(target: string, startOver = false): Promise<OpenMediaResult> {
  return invoke('open_media', { target, startOver });
}

export async function togglePause(): Promise<boolean> {
  return invoke('toggle_pause');
}

export async function stopPlayback(): Promise<void> {
  return invoke('stop_playback');
}

export async function seekAbsolute(seconds: number, exact = false): Promise<void> {
  return invoke('seek_absolute', { seconds, exact });
}

export async function seekRelative(delta: number): Promise<void> {
  return invoke('seek_relative', { delta });
}

export async function frameStep(forward: boolean): Promise<void> {
  return invoke('frame_step', { forward });
}

export async function setSpeed(speed: number): Promise<void> {
  return invoke('set_speed', { speed });
}

export async function setVolume(volume: number): Promise<void> {
  return invoke('set_volume', { volume });
}

export async function setMuted(muted: boolean): Promise<void> {
  return invoke('set_muted', { muted });
}

export async function setAbLoop(point: 'a' | 'b' | 'clear'): Promise<number | null> {
  return invoke('set_ab_loop', { point });
}

export async function setAudioTrack(id: number): Promise<void> {
  return invoke('set_audio_track', { id });
}

export async function setSubTrack(id: number): Promise<void> {
  return invoke('set_sub_track', { id });
}

export async function setSecondarySubTrack(id: number): Promise<void> {
  return invoke('set_secondary_sub_track', { id });
}

export async function addSubtitleFile(path: string): Promise<void> {
  return invoke('add_subtitle_file', { path });
}

export async function setAudioDelay(seconds: number): Promise<void> {
  return invoke('set_audio_delay', { seconds });
}

export async function setSubDelay(seconds: number): Promise<void> {
  return invoke('set_sub_delay', { seconds });
}

export async function setSubScale(scale: number): Promise<void> {
  return invoke('set_sub_scale', { scale });
}

export async function setSubPos(pos: number): Promise<void> {
  return invoke('set_sub_pos', { pos });
}

export async function applyEqualizer(config: EqualizerConfig): Promise<void> {
  return invoke('apply_equalizer', { config });
}

export async function setAudioOutputMode(driver: string, passthrough: boolean): Promise<void> {
  return invoke('set_audio_output_mode', { driver, passthrough });
}

export async function applyPicture(config: PictureConfig): Promise<void> {
  return invoke('apply_picture', { config });
}

export async function setAspectRatio(ratio: AspectRatioPreset): Promise<void> {
  return invoke('set_aspect_ratio', { ratio });
}

export async function setFitMode(mode: FitMode): Promise<void> {
  return invoke('set_fit_mode', { mode });
}

export async function setVideoZoom(zoom: number): Promise<void> {
  return invoke('set_video_zoom', { zoom });
}

export async function setVideoPan(panX: number, panY: number): Promise<void> {
  return invoke('set_video_pan', { panX, panY });
}

export async function resetVideoGeometry(): Promise<void> {
  return invoke('reset_video_geometry');
}

export async function setIncognito(enabled: boolean): Promise<boolean> {
  return invoke('set_incognito', { enabled });
}

export async function setPipMode(enabled: boolean): Promise<void> {
  return invoke('set_pip_mode', { enabled });
}

export async function setFullscreen(enabled: boolean): Promise<boolean> {
  return invoke('set_fullscreen', { enabled });
}

export async function isFullscreen(): Promise<boolean> {
  return invoke('is_fullscreen');
}

export async function subscribeFullscreen(
  onChange: (fullscreen: boolean) => void
): Promise<UnlistenFn> {
  return listen<boolean>('lumen://fullscreen-changed', (ev) => onChange(Boolean(ev.payload)));
}

export async function takeScreenshot(includeSubtitles = false): Promise<string> {
  return invoke('take_screenshot', { includeSubtitles });
}

export async function ocrCurrentFrame(): Promise<string> {
  return invoke('ocr_current_frame');
}

export async function getPreviewFrame(seconds: number): Promise<ArrayBuffer> {
  return invoke('get_preview_frame', { seconds });
}

export async function addLibraryFolder(folderPath: string): Promise<number> {
  return invoke('add_library_folder', { folderPath });
}

export async function refreshLibrary(): Promise<LibrarySyncResult> {
  return invoke('refresh_library');
}

export async function subscribeLibraryUpdated(
  onUpdate: (result: LibrarySyncResult) => void
): Promise<UnlistenFn> {
  return listen<LibrarySyncResult>('lumen://library-updated', (ev) => onUpdate(ev.payload));
}

export async function removeLibraryFolder(folderPath: string): Promise<void> {
  return invoke('remove_library_folder', { folderPath });
}

export async function queryLibrary(category?: string, search?: string): Promise<LibraryItem[]> {
  return invoke('query_library', { category, search });
}

export async function upsertMediaServer(params: {
  id?: string;
  name: string;
  serverType: string;
  baseUrl: string;
  username: string;
  token: string;
}): Promise<MediaServerConfig[]> {
  return invoke('upsert_media_server', params);
}

export async function deleteMediaServer(id: string): Promise<MediaServerConfig[]> {
  return invoke('delete_media_server', { id });
}

export async function discoverCastDevices(): Promise<DiscoveredCastDevice[]> {
  return invoke('discover_cast_devices');
}

export async function getCastServerInfo(): Promise<CastServerInfo> {
  return invoke('get_cast_server_info');
}

export async function getAiStatus(): Promise<AiEnvironmentStatus> {
  return invoke('get_ai_status');
}

export async function prepareWhisperAudio(): Promise<string> {
  return invoke('prepare_whisper_audio');
}

export async function playNextEpisode(direction: 1 | -1): Promise<string | null> {
  return invoke('play_next_episode', { direction });
}

export async function testMediaServer(id: string): Promise<ServerHealth> {
  return invoke('test_media_server', { id });
}

export async function browseMediaServer(
  id: string,
  search?: string
): Promise<RemoteMediaItem[]> {
  return invoke('browse_media_server', { id, search });
}

export async function playRemoteItem(params: {
  serverId: string;
  itemId: string;
  streamUrl: string;
  resumeSec?: number;
  title?: string;
  seriesName?: string | null;
  season?: number | null;
  episode?: number | null;
  year?: number | null;
  durationSec?: number;
  width?: number;
  height?: number;
  videoCodec?: string;
  audioCodec?: string;
}): Promise<MediaSegment[]> {
  return invoke('play_remote_item', params);
}

export async function queryHistory(
  filter?: HistoryFilter,
  search?: string,
  limit = 200
): Promise<WatchHistoryEntry[]> {
  return invoke('query_history', { filter, search, limit });
}

export async function removeHistoryEntry(targetKey: string): Promise<void> {
  return invoke('remove_history_entry', { targetKey });
}

export async function clearHistory(clearResume = true): Promise<number> {
  return invoke('clear_history', { clearResume });
}

export async function setHistoryWatched(targetKey: string, watched: boolean): Promise<void> {
  return invoke('set_history_watched', { targetKey, watched });
}

export async function replayHistoryEntry(
  targetKey: string,
  startOver = false
): Promise<HistoryReplayResult> {
  return invoke('replay_history_entry', { targetKey, startOver });
}

export async function saveOpenSubtitlesKey(apiKey: string): Promise<boolean> {
  return invoke('save_opensubtitles_key', { apiKey });
}

export async function hasOpenSubtitlesKey(): Promise<boolean> {
  return invoke('has_opensubtitles_key');
}

export async function searchOpenSubtitles(
  query?: string,
  languages = 'en'
): Promise<SubtitleSearchResult[]> {
  return invoke('search_opensubtitles', { query, languages });
}

export async function downloadAndLoadSubtitle(fileId: number): Promise<string> {
  return invoke('download_and_load_subtitle', { fileId });
}

export async function exportDiagnosticReport(): Promise<string> {
  return invoke('export_diagnostic_report');
}

export async function subscribeAudioRouteChanged(
  onChange: (deviceName: string) => void
): Promise<UnlistenFn> {
  return listen<string>('lumen://audio-route-changed', (ev) => onChange(String(ev.payload)));
}

export async function subscribeOpenFiles(
  onOpen: (paths: string[]) => void
): Promise<UnlistenFn> {
  return listen<string[]>('lumen://open-files', (ev) => onOpen(ev.payload ?? []));
}

export async function takePendingOpenFiles(): Promise<string[]> {
  return invoke('take_pending_open_files');
}
