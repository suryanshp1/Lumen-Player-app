export interface TrackInfo {
  id: number;
  type: string;
  title?: string | null;
  lang?: string | null;
  codec?: string | null;
  selected: boolean;
  external: boolean;
  'demux-w'?: number | null;
  'demux-h'?: number | null;
  'demux-fps'?: number | null;
  'demux-channel-count'?: number | null;
  'demux-samplerate'?: number | null;
  'dolby-vision-profile'?: number | null;
  default?: boolean;
  forced?: boolean;
  'hearing-impaired'?: boolean;
  'external-filename'?: string | null;
}

export interface ChapterInfo {
  index: number;
  title: string;
  time: number;
}

export interface VideoParams {
  width: number;
  height: number;
  fps: number;
  codec: string;
  pixel_format: string;
  primaries: string;
  gamma: string;
  sig_peak: number;
  hwdec: string;
  is_hdr: boolean;
  dv_profile?: number | null;
  bitrate_mbps: number;
  dropped_frames: number;
  rotate: number;
}

export interface AudioParams {
  codec: string;
  channels: number;
  channel_layout: string;
  sample_rate: number;
  output_driver: string;
  spdif_mode: string;
  device: string;
}

export type SpatialMode = 'off' | 'studio' | 'cinema' | 'speakers_wide';

export interface EqualizerConfig {
  bands: number[];
  preset: string;
  enabled: boolean;
  voice_boost: boolean;
  night_mode: boolean;
  spatial_mode: SpatialMode;
  spatial_intensity: number;
  spatial_upmix_stereo: boolean;
  spatial_bass_boost: boolean;
}

export interface PictureConfig {
  brightness: number;
  contrast: number;
  saturation: number;
  gamma: number;
  hue: number;
  sharpen: number;
  deinterlace: boolean;
  deband: boolean;
  auto_crop: boolean;
  rotate: number;
  shader_preset: string;
  eco_mode: boolean;
  hdr_subtitle_peak: number;
  sdr_to_hdr: boolean;
}

export interface PlaybackTelemetry {
  path: string | null;
  title: string;
  position: number;
  duration: number;
  paused: boolean;
  idle: boolean;
  buffering: boolean;
  eof: boolean;
  volume: number;
  muted: boolean;
  speed: number;
  audio_delay: number;
  sub_delay: number;
  sub_scale: number;
  cache_duration: number;
  ab_loop_a: number | null;
  ab_loop_b: number | null;
  video: VideoParams;
  audio: AudioParams;
  tracks: TrackInfo[];
  chapters: ChapterInfo[];
  current_sub_id: number;
  secondary_sub_id: number;
  current_audio_id: number;
  aspect_ratio: AspectRatioPreset;
  fit_mode: FitMode;
  video_zoom: number;
  mpv_api_version: string;
  vo_backend: string;
  gpu_context: string;
}

export interface HardwareCapabilities {
  os_version: string;
  native_liquid_glass: boolean;
  display_refresh_hz: number;
  vt_h264: boolean;
  vt_hevc: boolean;
  vt_av1: boolean;
  vt_vp9: boolean;
  vt_prores: boolean;
  audio_device_name: string;
  audio_device_uid: string;
  bitstream_cac3: boolean;
  bitstream_eac3_joc: boolean;
  bitstream_truehd_mat: boolean;
  recommended_audio_fourcc: string;
  unified_memory_gb: number;
  max_recommended_ai_tier: string;
}

export interface LibraryItem {
  id: string;
  path: string;
  title: string;
  category: string;
  year?: number | null;
  season?: number | null;
  episode?: number | null;
  duration_sec: number;
  size_bytes: number;
  width: number;
  height: number;
  video_codec: string;
  audio_codec: string;
  is_hdr: boolean;
  resume_sec: number;
  watched: boolean;
  added_at: number;
  last_played_at?: number | null;
  folder_root: string;
}

export interface WatchedFolder {
  path: string;
  label: string;
  added_at: number;
  item_count: number;
}

export interface LibrarySyncResult {
  added: number;
  updated: number;
  removed: number;
  total: number;
  folders_scanned: number;
  folders_skipped: number;
  synced_at: number;
  already_running: boolean;
}

export interface ResumeRecord {
  path: string;
  position_sec: number;
  duration_sec: number;
  audio_track_id: number;
  sub_track_id: number;
  updated_at: number;
}

export interface MediaServerConfig {
  id: string;
  name: string;
  server_type: string;
  base_url: string;
  username: string;
  has_token: boolean;
}

export interface ServerHealth {
  server_name: string;
  version: string;
  server_type: string;
  ok: boolean;
}

export interface RemoteMediaItem {
  id: string;
  title: string;
  item_type: string;
  series_name?: string | null;
  season?: number | null;
  episode?: number | null;
  year?: number | null;
  duration_sec: number;
  overview: string;
  poster_url?: string | null;
  stream_url: string;
  container: string;
  video_codec: string;
  audio_codec: string;
  width: number;
  height: number;
  resume_sec: number;
}

export interface MediaSegment {
  segment_type: string;
  start_sec: number;
  end_sec: number;
}

export interface SubtitleSearchResult {
  file_id: number;
  release: string;
  language: string;
  format: string;
  download_count: number;
  hearing_impaired: boolean;
  moviehash_match: boolean;
  fps: number;
  uploader: string;
}

export interface CastProfile {
  id: string;
  name: string;
  match_keywords: string[];
  protocol: string;
  container: string;
  video_codec: string;
  audio_codec: string;
  max_content_length_bytes: number;
  use_chunked_encoding: boolean;
  require_byte_range: boolean;
  burn_in_subtitles: boolean;
  dlna_profile_name?: string | null;
  notes: string;
}

export interface DiscoveredCastDevice {
  id: string;
  name: string;
  protocol: string;
  address: string;
  location: string;
  profile_id: string;
  server_banner: string;
}

export interface CastServerInfo {
  url: string;
  stream_url: string;
  lan_ip: string;
  port: number;
  qr_svg: string;
}

export interface AiModelSpec {
  id: string;
  name: string;
  role: string;
  size_mb: number;
  min_ram_gb: number;
  recommended: boolean;
  installed: boolean;
  blocked_by_ram: boolean;
  description: string;
}

export interface AiEnvironmentStatus {
  whisper_cli_available: boolean;
  llama_cli_available: boolean;
  ffmpeg_available: boolean;
  ytdlp_available: boolean;
  models_dir: string;
  models: AiModelSpec[];
}

export interface BootstrapInfo {
  capabilities: HardwareCapabilities;
  incognito: boolean;
  equalizer: EqualizerConfig;
  picture: PictureConfig;
  cast_profiles: CastProfile[];
  watched_folders: WatchedFolder[];
  recent_resume: ResumeRecord[];
  media_servers: MediaServerConfig[];
}

export interface OpenMediaResult {
  path: string;
  resume_sec: number;
  siblings: string[];
  subtitles_loaded: number;
  osdb_hash?: string | null;
}

export type InspectorTab = 'none' | 'signal' | 'audio' | 'video' | 'subtitles' | 'cast';
export type ShortcutPreset = 'lumen' | 'iina' | 'mpv' | 'vlc';
export type FitMode = 'fit' | 'fill' | 'stretch';
export type AspectRatioPreset =
  | 'no'
  | '16:9'
  | '16:10'
  | '4:3'
  | '21:9'
  | '2.35:1'
  | '2.39:1'
  | '1.85:1'
  | '1:1'
  | '9:16';

export interface GestureConfig {
  scrollVolumeBrightness: boolean;
  scrollSeek: boolean;
  dragSeekAndLevels: boolean;
  pinchZoom: boolean;
  holdSpeedBoost: boolean;
  invertScrollSeek: boolean;
}

export interface GestureHudState {
  icon: string;
  label: string;
  value: string;
  progress?: number;
}
export type HistorySourceKind = 'local' | 'remote_server' | 'stream';
export type HistoryAvailability = 'available' | 'missing' | 'cloud' | 'remote';
export type HistoryFilter = 'all' | 'in_progress' | 'completed' | 'local' | 'remote';

export interface WatchHistoryEntry {
  target_key: string;
  source_kind: HistorySourceKind;
  display_target: string;
  title: string;
  series_name?: string | null;
  season?: number | null;
  episode?: number | null;
  year?: number | null;
  server_id?: string | null;
  remote_item_id?: string | null;
  position_sec: number;
  duration_sec: number;
  width: number;
  height: number;
  video_codec: string;
  audio_codec: string;
  is_hdr: boolean;
  watched: boolean;
  needs_reauth: boolean;
  play_count: number;
  first_played_at: number;
  last_played_at: number;
  availability: HistoryAvailability;
}

export type HistoryReplayResult =
  | { kind: 'local'; result: OpenMediaResult }
  | { kind: 'stream'; result: OpenMediaResult }
  | {
      kind: 'remote';
      result: {
        server_id: string;
        item_id: string;
        title: string;
        resume_sec: number;
        segments: MediaSegment[];
      };
    };

export type HubSection =
  | 'history'
  | 'all'
  | 'movie'
  | 'series'
  | 'anime'
  | 'home'
  | 'folders'
  | 'servers'
  | 'cast'
  | 'ai'
  | 'settings';
