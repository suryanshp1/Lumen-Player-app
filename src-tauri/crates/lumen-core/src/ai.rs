use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

use crate::security::resolve_cli_binary;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelSpec {
    pub id: String,
    pub name: String,
    pub role: String, // "asr" | "llm"
    pub size_mb: u64,
    pub min_ram_gb: u64,
    pub recommended: bool,
    pub installed: bool,
    pub blocked_by_ram: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiEnvironmentStatus {
    pub whisper_cli_available: bool,
    pub llama_cli_available: bool,
    pub ffmpeg_available: bool,
    pub ytdlp_available: bool,
    pub models_dir: String,
    pub models: Vec<AiModelSpec>,
}

pub fn check_ai_environment(models_dir: &Path, unified_memory_gb: u64) -> AiEnvironmentStatus {
    let whisper_cli_available = which_exists("whisper-cli") || which_exists("whisper-cpp");
    let llama_cli_available = which_exists("llama-cli") || which_exists("llama-server");
    let ffmpeg_available = which_exists("ffmpeg");
    let ytdlp_available = which_exists("yt-dlp");

    let catalog = vec![
        (
            "whisper-tiny",
            "Whisper Tiny",
            "asr",
            75,
            4,
            false,
            "ggml-tiny.bin",
            "Ultra-fast draft captions on any Mac.",
        ),
        (
            "whisper-small",
            "Whisper Small",
            "asr",
            466,
            8,
            true,
            "ggml-small.bin",
            "Best speed/accuracy balance for Apple Silicon.",
        ),
        (
            "whisper-large-v3",
            "Whisper Large v3",
            "asr",
            3100,
            16,
            false,
            "ggml-large-v3.bin",
            "Cinema-grade multilingual transcription.",
        ),
        (
            "qwen2.5-3b-q4",
            "Qwen 2.5 3B Q4_K_M",
            "llm",
            2100,
            8,
            true,
            "qwen2.5-3b-instruct-q4_k_m.gguf",
            "Offline 5-line sliding-window subtitle translation.",
        ),
        (
            "gemma4-e4b-q4",
            "Gemma 4 E4B Q4_K_M",
            "llm",
            3400,
            16,
            false,
            "gemma-4-e4b-q4_k_m.gguf",
            "High-nuance contextual idiom translation.",
        ),
    ];

    let models = catalog
        .into_iter()
        .map(
            |(id, name, role, size_mb, min_ram_gb, rec, filename, desc)| {
                let installed = models_dir.join(filename).exists();
                let blocked_by_ram = unified_memory_gb < min_ram_gb;
                AiModelSpec {
                    id: id.to_string(),
                    name: name.to_string(),
                    role: role.to_string(),
                    size_mb,
                    min_ram_gb,
                    recommended: rec && !blocked_by_ram,
                    installed,
                    blocked_by_ram,
                    description: desc.to_string(),
                }
            },
        )
        .collect();

    AiEnvironmentStatus {
        whisper_cli_available,
        llama_cli_available,
        ffmpeg_available,
        ytdlp_available,
        models_dir: models_dir.to_string_lossy().into_owned(),
        models,
    }
}

/// Extracts a 16 kHz mono WAV track from a video file using ffmpeg (for Whisper.cpp input).
pub fn extract_audio_for_whisper(media_path: &Path, wav_output: &Path) -> anyhow::Result<()> {
    let ffmpeg = resolve_cli_binary("ffmpeg")
        .ok_or_else(|| anyhow::anyhow!("ffmpeg not found in PATH or Homebrew directories"))?;
    let status = Command::new(ffmpeg)
        .args(["-y", "-i"])
        .arg(media_path)
        .args(["-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(wav_output)
        .output()?;
    if !status.status.success() {
        anyhow::bail!(
            "ffmpeg audio extraction failed: {}",
            String::from_utf8_lossy(&status.stderr)
        );
    }
    Ok(())
}

fn which_exists(bin: &str) -> bool {
    resolve_cli_binary(bin).is_some()
}
