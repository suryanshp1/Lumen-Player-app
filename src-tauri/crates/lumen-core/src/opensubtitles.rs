use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const OPENSUBTITLES_API_BASE: &str = "https://api.opensubtitles.com/api/v1";
const MAX_SUBTITLE_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum OpenSubtitlesError {
    #[error("OpenSubtitles API key not configured — add one in Settings or Subtitles panel")]
    MissingApiKey,
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("OpenSubtitles API error ({status}): {body}")]
    ApiStatus { status: u16, body: String },
    #[error("I/O error writing subtitle: {0}")]
    Io(#[from] std::io::Error),
    #[error("download response did not include a link")]
    MissingDownloadLink,
    #[error("unsafe subtitle download URL or oversized payload")]
    UnsafeDownload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleSearchResult {
    pub file_id: i64,
    pub release: String,
    pub language: String,
    pub format: String,
    pub download_count: i64,
    pub hearing_impaired: bool,
    pub moviehash_match: bool,
    pub fps: f64,
    pub uploader: String,
}

fn client() -> Result<&'static Client, OpenSubtitlesError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("LumenPlayer v", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(c) => Ok(c),
        Err(_) => Err(OpenSubtitlesError::UnsafeDownload),
    }
}

fn sanitize_subtitle_filename(raw_name: &str, file_id: i64) -> String {
    if raw_name.contains('/') || raw_name.contains('\\') || raw_name.contains("..") {
        return format!("osdb-{file_id}.srt");
    }
    let filtered: String = raw_name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
        .collect();
    let trimmed = filtered.trim().trim_start_matches('.');
    if trimmed.is_empty() || trimmed.contains("..") {
        format!("osdb-{file_id}.srt")
    } else {
        trimmed.to_string()
    }
}

/// Hash-first OpenSubtitles REST v1 search: prioritizes exact 64-bit file hash matches
/// before falling back to filename/release query results.
pub async fn search_subtitles(
    api_key: &str,
    movie_hash: Option<&str>,
    query: Option<&str>,
    languages: &str,
) -> Result<Vec<SubtitleSearchResult>, OpenSubtitlesError> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(OpenSubtitlesError::MissingApiKey);
    }

    let mut params: Vec<(&str, String)> = Vec::new();
    let lang = if languages.trim().is_empty() {
        "en"
    } else {
        languages.trim()
    };
    params.push(("languages", lang.to_string()));
    params.push(("order_by", "download_count".to_string()));
    params.push(("order_direction", "desc".to_string()));

    if let Some(h) = movie_hash.filter(|s| s.len() == 16) {
        params.push(("moviehash", h.to_string()));
    }
    if let Some(q) = query.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        params.push(("query", q.to_string()));
    }

    let resp = client()?
        .get(format!("{OPENSUBTITLES_API_BASE}/subtitles"))
        .header("Api-Key", key)
        .header("Accept", "application/json")
        .query(&params)
        .send()
        .await?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(OpenSubtitlesError::ApiStatus {
            status: status.as_u16(),
            body: text.chars().take(240).collect(),
        });
    }

    Ok(parse_search_response(&text))
}

/// Requests a signed temporary download link for `file_id` and saves the subtitle safely
/// inside `dest_dir`.
pub async fn download_subtitle(
    api_key: &str,
    file_id: i64,
    dest_dir: &Path,
) -> Result<PathBuf, OpenSubtitlesError> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(OpenSubtitlesError::MissingApiKey);
    }

    let http = client()?;
    let resp = http
        .post(format!("{OPENSUBTITLES_API_BASE}/download"))
        .header("Api-Key", key)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(&serde_json::json!({ "file_id": file_id }))
        .send()
        .await?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(OpenSubtitlesError::ApiStatus {
            status: status.as_u16(),
            body: text.chars().take(240).collect(),
        });
    }

    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let link = v
        .get("link")
        .and_then(|x| x.as_str())
        .ok_or(OpenSubtitlesError::MissingDownloadLink)?;
    if !(link.starts_with("https://") || link.starts_with("http://")) {
        return Err(OpenSubtitlesError::UnsafeDownload);
    }
    let raw_name = v
        .get("file_name")
        .and_then(|x| x.as_str())
        .unwrap_or("subtitle.srt");
    let final_name = sanitize_subtitle_filename(raw_name, file_id);

    let dl = http.get(link).send().await?;
    if !dl.status().is_success() {
        return Err(OpenSubtitlesError::ApiStatus {
            status: dl.status().as_u16(),
            body: "Failed to download subtitle file".to_string(),
        });
    }
    if dl
        .content_length()
        .is_some_and(|n| n > MAX_SUBTITLE_BYTES as u64)
    {
        return Err(OpenSubtitlesError::UnsafeDownload);
    }
    let bytes = dl.bytes().await?;
    if bytes.len() > MAX_SUBTITLE_BYTES {
        return Err(OpenSubtitlesError::UnsafeDownload);
    }
    std::fs::create_dir_all(dest_dir)?;
    let out_path = dest_dir.join(final_name);
    std::fs::write(&out_path, &bytes)?;
    Ok(out_path)
}

pub fn parse_search_response(json_text: &str) -> Vec<SubtitleSearchResult> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let Some(data) = root.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut results: Vec<SubtitleSearchResult> = data
        .iter()
        .filter_map(|row| {
            let attrs = row.get("attributes")?;
            let files = attrs.get("files")?.as_array()?;
            let first = files.first()?;
            let file_id = first.get("file_id")?.as_i64()?;
            let file_name = first
                .get("file_name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let release = attrs
                .get("release")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(file_name)
                .to_string();
            let format = file_name
                .rsplit('.')
                .next()
                .filter(|e| e.len() <= 4)
                .unwrap_or("srt")
                .to_lowercase();

            Some(SubtitleSearchResult {
                file_id,
                release,
                language: attrs
                    .get("language")
                    .and_then(|v| v.as_str())
                    .unwrap_or("en")
                    .to_string(),
                format,
                download_count: attrs
                    .get("download_count")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                hearing_impaired: attrs
                    .get("hearing_impaired")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                moviehash_match: attrs
                    .get("moviehash_match")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                fps: attrs.get("fps").and_then(|v| v.as_f64()).unwrap_or(0.0),
                uploader: attrs
                    .get("uploader")
                    .and_then(|u| u.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("community")
                    .to_string(),
            })
        })
        .collect();

    // Hash matches strictly first, then download count descending
    results.sort_by(|a, b| {
        b.moviehash_match
            .cmp(&a.moviehash_match)
            .then_with(|| b.download_count.cmp(&a.download_count))
    });
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_moviehash_matches_first() {
        let json = r#"{
          "data": [
            { "attributes": { "release": "Fallback.Release", "language": "en", "download_count": 999, "moviehash_match": false, "files": [{ "file_id": 1, "file_name": "a.srt" }] } },
            { "attributes": { "release": "Exact.Hash.Match", "language": "en", "download_count": 12, "moviehash_match": true, "files": [{ "file_id": 2, "file_name": "b.ass" }] } }
          ]
        }"#;
        let out = parse_search_response(json);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].file_id, 2);
        assert!(out[0].moviehash_match);
        assert_eq!(out[0].format, "ass");
    }

    #[test]
    fn sanitizes_traversal_subtitle_names() {
        assert_eq!(
            sanitize_subtitle_filename("../../../etc/passwd", 7),
            "osdb-7.srt"
        );
        assert_eq!(sanitize_subtitle_filename(".hidden.srt", 8), "hidden.srt");
        assert_eq!(
            sanitize_subtitle_filename("Dune.2021.en.srt", 9),
            "Dune.2021.en.srt"
        );
    }
}
