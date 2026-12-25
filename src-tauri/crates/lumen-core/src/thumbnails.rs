use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::security::resolve_cli_binary;

const PREVIEW_TIMEOUT: Duration = Duration::from_secs(4);
const PREVIEW_BUCKET_SEC: f64 = 2.0;
const MAX_CACHE_ENTRIES: usize = 64;

static PREVIEW_GEN: AtomicU64 = AtomicU64::new(0);
static ACTIVE_CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static PREVIEW_CACHE: OnceLock<Mutex<VecDeque<((PathBuf, i64), Vec<u8>)>>> = OnceLock::new();

fn active_child_slot() -> &'static Mutex<Option<Child>> {
    ACTIVE_CHILD.get_or_init(|| Mutex::new(None))
}

fn cache_slot() -> &'static Mutex<VecDeque<((PathBuf, i64), Vec<u8>)>> {
    PREVIEW_CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_CACHE_ENTRIES)))
}

fn cancel_active_child() {
    if let Ok(mut guard) = active_child_slot().lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn run_ffmpeg_preview(
    ffmpeg: &Path,
    media_path: &Path,
    ts: &str,
    use_hwaccel: bool,
    gen: u64,
) -> Option<Vec<u8>> {
    if PREVIEW_GEN.load(Ordering::Acquire) != gen {
        return None;
    }

    let mut cmd = Command::new(ffmpeg);
    if use_hwaccel {
        cmd.args(["-hwaccel", "videotoolbox"]);
    }
    cmd.args(["-noaccurate_seek", "-ss", ts, "-skip_frame", "nokey", "-i"])
        .arg(media_path)
        .args([
            "-an",
            "-sn",
            "-dn",
            "-threads",
            "2",
            "-frames:v",
            "1",
            "-vf",
            "scale=320:-2",
            "-q:v",
            "6",
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;

    // Register as the sole active preview process so newer requests kill it immediately.
    if let Ok(mut guard) = active_child_slot().lock() {
        if let Some(mut prev) = guard.take() {
            let _ = prev.kill();
            let _ = prev.wait();
        }
        *guard = Some(child);
    } else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }

    let reader = std::thread::spawn(move || {
        let mut buf = Vec::with_capacity(32 * 1024);
        let _ = stdout.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + PREVIEW_TIMEOUT;
    let status = loop {
        if PREVIEW_GEN.load(Ordering::Acquire) != gen {
            cancel_active_child();
            let _ = reader.join();
            return None;
        }
        let poll = if let Ok(mut guard) = active_child_slot().lock() {
            match guard.as_mut() {
                Some(c) => match c.try_wait() {
                    Ok(Some(s)) => {
                        guard.take();
                        Ok(Some(s))
                    }
                    Ok(None) => Ok(None),
                    Err(_) => {
                        if let Some(mut dead) = guard.take() {
                            let _ = dead.kill();
                            let _ = dead.wait();
                        }
                        Err(())
                    }
                },
                None => Err(()),
            }
        } else {
            Err(())
        };

        match poll {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                cancel_active_child();
                let _ = reader.join();
                return None;
            }
        }
    };

    let bytes = reader.join().ok()?;
    if status.success() && !bytes.is_empty() {
        Some(bytes)
    } else {
        None
    }
}

/// Extracts a single scaled JPEG frame preview at `timestamp_sec` using a single-flight,
/// cached ffmpeg worker so scrubbing 4K/8K timelines never spawns process storms.
/// Returns raw JPEG bytes suitable for `tauri::ipc::Response` without Base64 bloat.
pub fn extract_preview_frame_jpeg(media_path: &Path, timestamp_sec: f64) -> Option<Vec<u8>> {
    if !media_path.is_file() {
        return None;
    }

    let bucket = (timestamp_sec.max(0.0) / PREVIEW_BUCKET_SEC).round() as i64;
    let key = (media_path.to_path_buf(), bucket);

    // Cache hit returns immediately without touching ffmpeg or disk decoding.
    if let Ok(mut cache) = cache_slot().lock() {
        if let Some(pos) = cache.iter().position(|(k, _)| *k == key) {
            if let Some(entry) = cache.remove(pos) {
                let bytes = entry.1.clone();
                cache.push_back(entry);
                return Some(bytes);
            }
        }
    }

    let gen = PREVIEW_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    cancel_active_child();

    let ffmpeg = resolve_cli_binary("ffmpeg")?;
    let ts = format!("{:.2}", (bucket as f64) * PREVIEW_BUCKET_SEC);

    // Try VideoToolbox hardware decode first on macOS; fall back to CPU if unsupported.
    let bytes = if cfg!(target_os = "macos") {
        run_ffmpeg_preview(&ffmpeg, media_path, &ts, true, gen)
            .or_else(|| run_ffmpeg_preview(&ffmpeg, media_path, &ts, false, gen))
    } else {
        run_ffmpeg_preview(&ffmpeg, media_path, &ts, false, gen)
    }?;

    if let Ok(mut cache) = cache_slot().lock() {
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.pop_front();
        }
        cache.push_back((key, bytes.clone()));
    }
    Some(bytes)
}
