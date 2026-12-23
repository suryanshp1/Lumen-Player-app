use serde::{Deserialize, Serialize};

use crate::db::unix_now;
use crate::security::redact_url_secrets;

/// Privacy-safe, local-only diagnostic snapshot for troubleshooting playback, HDR,
/// CoreAudio FourCC negotiation, and library issues without any telemetry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub app_version: String,
    pub generated_at_unix: i64,
    pub os_version: String,
    pub native_liquid_glass: bool,
    pub display_refresh_hz: f64,
    pub unified_memory_gb: u64,
    pub video_toolbox: VideoToolboxSnapshot,
    pub audio_probe: AudioProbeSnapshot,
    pub playback: PlaybackDiagnosticSnapshot,
    pub library_counts: LibraryCountsSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoToolboxSnapshot {
    pub h264: bool,
    pub hevc: bool,
    pub av1: bool,
    pub vp9: bool,
    pub prores: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProbeSnapshot {
    pub device_name: String,
    pub recommended_fourcc: String,
    pub bitstream_cac3: bool,
    pub bitstream_eac3_joc: bool,
    pub bitstream_truehd_mat: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackDiagnosticSnapshot {
    pub has_active_media: bool,
    pub target_redacted: Option<String>,
    pub vo_backend: String,
    pub gpu_context: String,
    pub mpv_api_version: String,
    pub video_codec: String,
    pub resolution: String,
    pub fps: f64,
    pub hwdec: String,
    pub is_hdr: bool,
    pub dv_profile: Option<i64>,
    pub dropped_frames: i64,
    pub audio_codec: String,
    pub audio_driver: String,
    pub spdif_mode: String,
    pub incognito: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryCountsSnapshot {
    pub watched_folders: usize,
    pub media_servers: usize,
    pub recent_resume_entries: usize,
}

impl DiagnosticReport {
    pub fn with_redacted_target(mut self, raw_target: Option<&str>) -> Self {
        self.playback.target_redacted = raw_target.map(|t| {
            if t.contains("://") {
                redact_url_secrets(t)
            } else {
                // Keep only filename for local paths to avoid leaking full user directory layout.
                std::path::Path::new(t)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| format!("<local>/{s}"))
                    .unwrap_or_else(|| "<local>".to_string())
            }
        });
        self.generated_at_unix = unix_now();
        self
    }

    pub fn to_pretty_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_and_local_paths_in_diagnostic_report() {
        let base = DiagnosticReport {
            app_version: "1.0.0".to_string(),
            generated_at_unix: 0,
            os_version: "macOS 26.0.0".to_string(),
            native_liquid_glass: true,
            display_refresh_hz: 120.0,
            unified_memory_gb: 16,
            video_toolbox: VideoToolboxSnapshot {
                h264: true,
                hevc: true,
                av1: true,
                vp9: true,
                prores: true,
            },
            audio_probe: AudioProbeSnapshot {
                device_name: "Built-in".to_string(),
                recommended_fourcc: "LPCM".to_string(),
                bitstream_cac3: false,
                bitstream_eac3_joc: false,
                bitstream_truehd_mat: false,
            },
            playback: PlaybackDiagnosticSnapshot {
                has_active_media: true,
                target_redacted: None,
                vo_backend: "libmpv".to_string(),
                gpu_context: "opengl-cgl".to_string(),
                mpv_api_version: "2.6".to_string(),
                video_codec: "hevc".to_string(),
                resolution: "3840x2160".to_string(),
                fps: 23.976,
                hwdec: "videotoolbox".to_string(),
                is_hdr: true,
                dv_profile: Some(8),
                dropped_frames: 0,
                audio_codec: "truehd".to_string(),
                audio_driver: "coreaudio".to_string(),
                spdif_mode: "".to_string(),
                incognito: false,
            },
            library_counts: LibraryCountsSnapshot {
                watched_folders: 2,
                media_servers: 1,
                recent_resume_entries: 5,
            },
        };

        let remote = base
            .clone()
            .with_redacted_target(Some("http://user:pass@nas.local:8096/stream?api_key=TOPSECRET"));
        let remote_t = remote.playback.target_redacted.unwrap();
        assert!(!remote_t.contains("TOPSECRET"));
        assert!(!remote_t.contains("pass"));

        let local = base.with_redacted_target(Some("/Users/secretname/Movies/Dune.mkv"));
        let local_t = local.playback.target_redacted.unwrap();
        assert_eq!(local_t, "<local>/Dune.mkv");
        assert!(!local_t.contains("secretname"));
    }
}
