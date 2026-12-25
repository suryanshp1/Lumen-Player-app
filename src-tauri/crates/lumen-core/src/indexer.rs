use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::db::{unix_now, LibraryItem};

const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "avi", "webm", "flv", "wmv", "ts", "m2ts", "rmvb", "ogv", "vob",
    "iso",
];

const SUB_EXTS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "sup"];

pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_subtitle_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUB_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Returns true for macOS File Provider cloud-only stubs (`SF_DATALESS`) so indexing
/// iCloud/Dropbox/OneDrive folders never triggers unwanted multi-GB downloads.
#[cfg(target_os = "macos")]
pub fn is_dataless_cloud_stub(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    (meta.st_flags() & SF_DATALESS) != 0
}

#[cfg(not(target_os = "macos"))]
pub fn is_dataless_cloud_stub(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Scans a local folder in place (never copying or moving files) and parses title/year/SxxExx.
pub fn scan_folder(root: &Path, max_items: usize) -> Vec<LibraryItem> {
    let root_str = root.to_string_lossy().into_owned();
    let now = unix_now();
    let mut items = Vec::new();

    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if items.len() >= max_items {
            break;
        }
        let path = entry.path();
        if !path.is_file() || !is_video_file(path) {
            continue;
        }
        let meta = entry.metadata().ok();
        if let Some(ref m) = meta {
            if is_dataless_cloud_stub(m) {
                continue;
            }
        }
        let size_bytes = meta.map(|m| m.len() as i64).unwrap_or(0);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled");
        let parsed = parse_media_filename(stem);

        let lower = path.to_string_lossy().to_ascii_lowercase();
        let is_hdr = lower.contains("hdr")
            || lower.contains("dovi")
            || lower.contains(".dv.")
            || lower.contains("dolby.vision")
            || lower.contains("hlg");
        let (width, height) =
            if lower.contains("2160p") || lower.contains("4k") || lower.contains("uhd") {
                (3840, 2160)
            } else if lower.contains("1080p") {
                (1920, 1080)
            } else if lower.contains("720p") {
                (1280, 720)
            } else {
                (0, 0)
            };
        let video_codec = if lower.contains("av1") {
            "av1"
        } else if lower.contains("hevc") || lower.contains("x265") || lower.contains("h265") {
            "hevc"
        } else if lower.contains("x264") || lower.contains("h264") {
            "h264"
        } else if lower.contains("prores") {
            "prores"
        } else {
            ""
        }
        .to_string();
        let audio_codec = if lower.contains("truehd") {
            "truehd"
        } else if lower.contains("dts-hd") || lower.contains("dtshd") {
            "dts-hd"
        } else if lower.contains("eac3") || lower.contains("ddp") {
            "eac3"
        } else if lower.contains("ac3") {
            "ac3"
        } else if lower.contains("flac") {
            "flac"
        } else if lower.contains("aac") {
            "aac"
        } else {
            ""
        }
        .to_string();

        let category = if lower.contains("anime") || parsed.looks_like_anime {
            "anime"
        } else if parsed.season.is_some() || parsed.episode.is_some() {
            "series"
        } else if lower.contains("home") || lower.contains("iphone") || lower.contains("dji_") {
            "home"
        } else {
            "movie"
        }
        .to_string();

        items.push(LibraryItem {
            id: uuid::Uuid::new_v4().to_string(),
            path: path.to_string_lossy().into_owned(),
            title: parsed.title,
            category,
            year: parsed.year,
            season: parsed.season,
            episode: parsed.episode,
            duration_sec: 0.0,
            size_bytes,
            width,
            height,
            video_codec,
            audio_codec,
            is_hdr,
            resume_sec: 0.0,
            watched: false,
            added_at: now,
            last_played_at: None,
            folder_root: root_str.clone(),
        });
    }

    items
}

/// Discovers sibling video files in natural sort order for auto-episode queueing.
pub fn find_sibling_episodes(file_path: &Path) -> Vec<PathBuf> {
    let Some(parent) = file_path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_video_file(p))
        .collect();
    files.sort_by(|a, b| {
        let sa = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let sb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
        natural_cmp(sa, sb)
    });
    files
}

/// Discovers adjacent subtitle files matching the video stem.
pub fn find_adjacent_subtitles(file_path: &Path) -> Vec<PathBuf> {
    let Some(parent) = file_path.parent() else {
        return Vec::new();
    };
    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let ext_ok = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| SUB_EXTS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            if !ext_ok {
                return false;
            }
            let name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if stem.is_empty() || !name.starts_with(&stem) {
                return false;
            }
            matches!(
                name.as_bytes().get(stem.len()).copied(),
                None | Some(b'.' | b'_' | b'-' | b' ')
            )
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct ParsedFilename {
    pub title: String,
    pub year: Option<i64>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub looks_like_anime: bool,
}

pub fn parse_media_filename(raw_stem: &str) -> ParsedFilename {
    let looks_like_anime = raw_stem.trim_start().starts_with('[') && raw_stem.contains(']');
    // Strip bracketed release group tags like [SubsPlease]
    let mut cleaned = String::with_capacity(raw_stem.len());
    let mut depth = 0usize;
    for ch in raw_stem.chars() {
        if ch == '[' {
            depth += 1;
        } else if ch == ']' && depth > 0 {
            depth -= 1;
        } else if depth == 0 {
            cleaned.push(if matches!(ch, '.' | '_' | '-') {
                ' '
            } else {
                ch
            });
        }
    }

    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    let mut year = None;
    let mut year_idx = None;
    let mut season = None;
    let mut episode = None;
    let mut title_end = tokens.len();

    for (idx, tok) in tokens.iter().enumerate() {
        let low = tok.to_ascii_lowercase();
        if let Some((s, e)) = parse_sxxexx(&low) {
            season = Some(s);
            episode = Some(e);
            title_end = title_end.min(idx);
            break;
        }
        if matches!(
            low.as_str(),
            "2160p"
                | "1080p"
                | "720p"
                | "4k"
                | "uhd"
                | "bluray"
                | "remux"
                | "webrip"
                | "webdl"
                | "hdr"
                | "hdr10"
        ) {
            title_end = title_end.min(idx);
            break;
        }
        if idx > 0 && tok.len() == 4 && tok.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(y) = tok.parse::<i64>() {
                if (1920..=2050).contains(&y) {
                    // Prefer the last year token before quality tags (e.g. "Blade Runner 2049 2017")
                    year = Some(y);
                    year_idx = Some(idx);
                }
            }
        }
    }

    if let Some(yi) = year_idx {
        title_end = title_end.min(yi);
    }

    let title = if title_end > 0 {
        tokens[..title_end].join(" ")
    } else {
        cleaned.trim().to_string()
    };

    ParsedFilename {
        title: if title.is_empty() {
            raw_stem.to_string()
        } else {
            title
        },
        year,
        season,
        episode,
        looks_like_anime,
    }
}

fn parse_sxxexx(low: &str) -> Option<(i64, i64)> {
    let bytes = low.as_bytes();
    if bytes.len() >= 4 && bytes[0] == b's' {
        if let Some(ep_pos) = low.find('e') {
            let s = low[1..ep_pos].parse::<i64>().ok()?;
            let e = low[ep_pos + 1..].parse::<i64>().ok()?;
            return Some((s, e));
        }
    }
    None
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut ia, mut ib) = (a.chars().peekable(), b.chars().peekable());
    while let (Some(&ca), Some(&cb)) = (ia.peek(), ib.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut na = String::new();
            while let Some(&c) = ia.peek() {
                if c.is_ascii_digit() {
                    na.push(ia.next().unwrap());
                } else {
                    break;
                }
            }
            let mut nb = String::new();
            while let Some(&c) = ib.peek() {
                if c.is_ascii_digit() {
                    nb.push(ib.next().unwrap());
                } else {
                    break;
                }
            }
            let va = na.parse::<u64>().unwrap_or(0);
            let vb = nb.parse::<u64>().unwrap_or(0);
            if va != vb {
                return va.cmp(&vb);
            }
        } else {
            let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            ia.next();
            ib.next();
        }
    }
    ia.count().cmp(&ib.count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_movie_and_series_names() {
        let m = parse_media_filename("Dune.Part.Two.2024.2160p.UHD.BluRay.Remux.DV.HDR10");
        assert_eq!(m.title, "Dune Part Two");
        assert_eq!(m.year, Some(2024));

        let br = parse_media_filename("Blade.Runner.2049.2017.2160p.HDR");
        assert_eq!(br.title, "Blade Runner 2049");
        assert_eq!(br.year, Some(2017));

        let s = parse_media_filename("Severance.S02E03.1080p.WEB-DL");
        assert_eq!(s.title, "Severance");
        assert_eq!(s.season, Some(2));
        assert_eq!(s.episode, Some(3));
    }

    #[test]
    fn adjacent_subtitles_require_stem_boundary() {
        let dir = std::env::temp_dir().join(format!("lumen_sub_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let vid = dir.join("movie.mkv");
        std::fs::write(&vid, b"").unwrap();
        std::fs::write(dir.join("movie.en.srt"), b"").unwrap();
        std::fs::write(dir.join("movie.srt"), b"").unwrap();
        std::fs::write(dir.join("movie2.en.srt"), b"").unwrap();

        let subs = find_adjacent_subtitles(&vid);
        let names: Vec<String> = subs
            .iter()
            .filter_map(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
            })
            .collect();
        assert!(names.contains(&"movie.en.srt".to_string()));
        assert!(names.contains(&"movie.srt".to_string()));
        assert!(!names.contains(&"movie2.en.srt".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn natural_sort_handles_episode_numbers() {
        assert_eq!(natural_cmp("ep2.mkv", "ep10.mkv"), std::cmp::Ordering::Less);
    }

    #[test]
    fn subtitle_extension_detection_and_cloud_stub_check() {
        assert!(is_subtitle_file(Path::new("/tmp/movie.en.srt")));
        assert!(is_subtitle_file(Path::new("/tmp/anime.ASS")));
        assert!(!is_subtitle_file(Path::new("/tmp/movie.mkv")));

        let tmp = std::env::temp_dir().join(format!("lumen_local_test_{}", uuid::Uuid::new_v4()));
        std::fs::write(&tmp, b"local").unwrap();
        let meta = std::fs::metadata(&tmp).unwrap();
        assert!(!is_dataless_cloud_stub(&meta));
        let _ = std::fs::remove_file(tmp);
    }
}
