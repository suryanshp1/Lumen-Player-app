use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: i64,
    #[serde(rename = "type")]
    pub track_type: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
    #[serde(rename = "demux-w")]
    pub width: Option<i64>,
    #[serde(rename = "demux-h")]
    pub height: Option<i64>,
    #[serde(rename = "demux-fps")]
    pub fps: Option<f64>,
    #[serde(rename = "demux-channel-count")]
    pub channels: Option<i64>,
    #[serde(rename = "demux-samplerate")]
    pub sample_rate: Option<i64>,
    #[serde(rename = "dolby-vision-profile")]
    pub dv_profile: Option<i64>,
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub forced: bool,
    #[serde(rename = "hearing-impaired", default)]
    pub hearing_impaired: bool,
    #[serde(rename = "external-filename", default)]
    pub external_filename: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub index: usize,
    pub title: String,
    pub time: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoParams {
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub codec: String,
    pub pixel_format: String,
    pub primaries: String,
    pub gamma: String,
    pub sig_peak: f64,
    pub hwdec: String,
    pub is_hdr: bool,
    pub dv_profile: Option<i64>,
    pub bitrate_mbps: f64,
    pub dropped_frames: i64,
    pub rotate: i64,
}

impl Default for VideoParams {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            fps: 0.0,
            codec: String::new(),
            pixel_format: String::new(),
            primaries: String::new(),
            gamma: String::new(),
            sig_peak: 0.0,
            hwdec: String::new(),
            is_hdr: false,
            dv_profile: None,
            bitrate_mbps: 0.0,
            dropped_frames: 0,
            rotate: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioParams {
    pub codec: String,
    pub channels: i64,
    pub channel_layout: String,
    pub sample_rate: i64,
    pub output_driver: String,
    pub spdif_mode: String,
    pub device: String,
}

impl Default for AudioParams {
    fn default() -> Self {
        Self {
            codec: String::new(),
            channels: 0,
            channel_layout: String::new(),
            sample_rate: 0,
            output_driver: "coreaudio".to_string(),
            spdif_mode: String::new(),
            device: "auto".to_string(),
        }
    }
}

fn default_spatial_mode() -> String {
    "off".to_string()
}

fn default_spatial_intensity() -> f64 {
    0.65
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqualizerConfig {
    /// 10 ISO octave bands: 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz (dB, -12..+12)
    pub bands: [f64; 10],
    pub preset: String,
    pub enabled: bool,
    pub voice_boost: bool,
    pub night_mode: bool,
    /// Virtual 3D theater mode: `"off" | "studio" | "cinema" | "speakers_wide"`
    #[serde(default = "default_spatial_mode")]
    pub spatial_mode: String,
    /// Spatial gain/presence trim (`0.0..=1.0`, default `0.65`)
    #[serde(default = "default_spatial_intensity")]
    pub spatial_intensity: f64,
    /// Upmix 1ch/2ch sources to 7.1 via RDFT `surround` before binaural convolution
    #[serde(default = "default_true")]
    pub spatial_upmix_stereo: bool,
    /// Subtle LFE / virtual bass enhancement for cinema punch
    #[serde(default)]
    pub spatial_bass_boost: bool,
}

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            bands: [0.0; 10],
            preset: "Flat".to_string(),
            enabled: true,
            voice_boost: false,
            night_mode: false,
            spatial_mode: default_spatial_mode(),
            spatial_intensity: default_spatial_intensity(),
            spatial_upmix_stereo: true,
            spatial_bass_boost: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PictureConfig {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,
    pub hue: f64,
    pub sharpen: f64,
    pub deinterlace: bool,
    pub deband: bool,
    pub auto_crop: bool,
    pub rotate: i64,
    pub shader_preset: String,
    pub eco_mode: bool,
    pub hdr_subtitle_peak: f64,
    pub sdr_to_hdr: bool,
}

impl Default for PictureConfig {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            hue: 0.0,
            sharpen: 0.0,
            deinterlace: false,
            deband: false,
            auto_crop: false,
            rotate: 0,
            shader_preset: "none".to_string(),
            eco_mode: false,
            hdr_subtitle_peak: 1.0,
            sdr_to_hdr: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackTelemetry {
    pub path: Option<String>,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub idle: bool,
    pub buffering: bool,
    pub eof: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub audio_delay: f64,
    pub sub_delay: f64,
    pub sub_scale: f64,
    pub cache_duration: f64,
    pub ab_loop_a: Option<f64>,
    pub ab_loop_b: Option<f64>,
    pub video: VideoParams,
    pub audio: AudioParams,
    pub tracks: Vec<TrackInfo>,
    pub chapters: Vec<ChapterInfo>,
    pub current_sub_id: i64,
    pub secondary_sub_id: i64,
    pub current_audio_id: i64,
    pub aspect_ratio: String,
    pub fit_mode: String,
    pub video_zoom: f64,
    pub mpv_api_version: String,
    pub vo_backend: String,
    pub gpu_context: String,
}

impl Default for PlaybackTelemetry {
    fn default() -> Self {
        Self {
            path: None,
            title: String::new(),
            position: 0.0,
            duration: 0.0,
            paused: true,
            idle: true,
            buffering: false,
            eof: false,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            audio_delay: 0.0,
            sub_delay: 0.0,
            sub_scale: 1.0,
            cache_duration: 0.0,
            ab_loop_a: None,
            ab_loop_b: None,
            video: VideoParams::default(),
            audio: AudioParams::default(),
            tracks: Vec::new(),
            chapters: Vec::new(),
            current_sub_id: 0,
            secondary_sub_id: 0,
            current_audio_id: 0,
            aspect_ratio: "no".to_string(),
            fit_mode: "fit".to_string(),
            video_zoom: 0.0,
            mpv_api_version: "0.0".to_string(),
            vo_backend: "gpu-next".to_string(),
            gpu_context: "macvk".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MpvEventKind {
    FileLoaded {
        path: String,
    },
    EndFile {
        reason: String,
        error: i32,
    },
    VideoReconfig,
    AudioReconfig,
    Seek,
    PlaybackRestart,
    Shutdown,
    Log {
        level: String,
        prefix: String,
        text: String,
    },
}
