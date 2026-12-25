use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::db::MediaServerSecret;

#[derive(Debug, Error)]
pub enum MediaServerError {
    #[error("invalid server URL (only http/https supported): {0}")]
    InvalidUrl(String),
    #[error("unsupported server type for REST browsing: {0}")]
    UnsupportedType(String),
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("server returned status {status}: {body}")]
    Status { status: u16, body: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerHealth {
    pub server_name: String,
    pub version: String,
    pub server_type: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteMediaItem {
    pub id: String,
    pub title: String,
    pub item_type: String, // "movie" | "episode"
    pub series_name: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub year: Option<i64>,
    pub duration_sec: f64,
    pub overview: String,
    pub poster_url: Option<String>,
    pub stream_url: String,
    pub container: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub width: i64,
    pub height: i64,
    pub resume_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaSegment {
    pub segment_type: String, // "Intro" | "Outro" | "Recap" | "Preview" | "Commercial"
    pub start_sec: f64,
    pub end_sec: f64,
}

fn http_client() -> Result<&'static Client, MediaServerError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent(concat!("LumenPlayer/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(c) => Ok(c),
        Err(msg) => Err(MediaServerError::InvalidUrl(msg.clone())),
    }
}

fn normalize_base_url(raw: &str) -> Result<String, MediaServerError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(MediaServerError::InvalidUrl(raw.to_string()));
    }
    Ok(trimmed.to_string())
}

pub async fn test_server(server: &MediaServerSecret) -> Result<ServerHealth, MediaServerError> {
    let base = normalize_base_url(&server.base_url)?;
    let client = http_client()?;

    match server.server_type.as_str() {
        "jellyfin" | "emby" => {
            let url = format!("{base}/System/Info/Public");
            let resp = client.get(&url).send().await?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(MediaServerError::Status {
                    status: status.as_u16(),
                    body: text.chars().take(240).collect(),
                });
            }
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            Ok(ServerHealth {
                server_name: v
                    .get("ServerName")
                    .and_then(|x| x.as_str())
                    .unwrap_or(&server.name)
                    .to_string(),
                version: v
                    .get("Version")
                    .and_then(|x| x.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                server_type: server.server_type.clone(),
                ok: true,
            })
        }
        "plex" => {
            let url = format!("{base}/identity");
            let mut req = client.get(&url).header("Accept", "application/json");
            if !server.token.is_empty() {
                req = req.header("X-Plex-Token", &server.token);
            }
            let resp = req.send().await?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(MediaServerError::Status {
                    status: status.as_u16(),
                    body: text.chars().take(240).collect(),
                });
            }
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let mc = v.get("MediaContainer").unwrap_or(&v);
            Ok(ServerHealth {
                server_name: mc
                    .get("friendlyName")
                    .and_then(|x| x.as_str())
                    .unwrap_or(&server.name)
                    .to_string(),
                version: mc
                    .get("version")
                    .and_then(|x| x.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                server_type: "plex".to_string(),
                ok: true,
            })
        }
        other => Err(MediaServerError::UnsupportedType(other.to_string())),
    }
}

pub async fn browse_server_items(
    server: &MediaServerSecret,
    search: Option<&str>,
    limit: usize,
) -> Result<Vec<RemoteMediaItem>, MediaServerError> {
    let base = normalize_base_url(&server.base_url)?;
    let client = http_client()?;
    let limit = limit.clamp(1, 200);

    match server.server_type.as_str() {
        "jellyfin" | "emby" => {
            let mut req = client.get(format!("{base}/Items")).query(&[
                ("Recursive", "true"),
                ("IncludeItemTypes", "Movie,Episode"),
                ("Fields", "MediaSources,Overview,RunTimeTicks,UserData"),
                ("SortBy", "DateCreated,SortName"),
                ("SortOrder", "Descending"),
                ("Limit", &limit.to_string()),
            ]);
            if let Some(q) = search.filter(|s| !s.trim().is_empty()) {
                req = req.query(&[("SearchTerm", q.trim())]);
            }
            if !server.token.is_empty() {
                req = req.header("X-Emby-Token", &server.token);
            }
            let resp = req.send().await?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(MediaServerError::Status {
                    status: status.as_u16(),
                    body: text.chars().take(240).collect(),
                });
            }
            Ok(parse_jellyfin_items(&base, &server.token, &text))
        }
        "plex" => {
            let endpoint = if let Some(q) = search.filter(|s| !s.trim().is_empty()) {
                client
                    .get(format!("{base}/search"))
                    .query(&[("query", q.trim()), ("type", "1,4")])
            } else {
                client.get(format!("{base}/library/all")).query(&[
                    ("type", "1,4"),
                    ("X-Plex-Container-Size", &limit.to_string()),
                ])
            };
            let mut req = endpoint.header("Accept", "application/json");
            if !server.token.is_empty() {
                req = req.header("X-Plex-Token", &server.token);
            }
            let resp = req.send().await?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(MediaServerError::Status {
                    status: status.as_u16(),
                    body: text.chars().take(240).collect(),
                });
            }
            Ok(parse_plex_items(&base, &server.token, &text))
        }
        other => Err(MediaServerError::UnsupportedType(other.to_string())),
    }
}

/// Fetches Jellyfin 10.10+ Media Segments (Intro, Recap, Credits/Outro) for Skip pills.
pub async fn fetch_jellyfin_segments(
    server: &MediaServerSecret,
    item_id: &str,
) -> Result<Vec<MediaSegment>, MediaServerError> {
    if server.server_type != "jellyfin" {
        return Ok(Vec::new());
    }
    let base = normalize_base_url(&server.base_url)?;
    let client = http_client()?;
    let mut req = client.get(format!("{base}/MediaSegments/{item_id}"));
    if !server.token.is_empty() {
        req = req.header("X-Emby-Token", &server.token);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let text = resp.text().await.unwrap_or_default();
    Ok(parse_jellyfin_segments(&text))
}

pub fn parse_jellyfin_items(base: &str, token: &str, json_text: &str) -> Vec<RemoteMediaItem> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let Some(arr) = root.get("Items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    arr.iter()
        .filter_map(|it| {
            let id = it.get("Id")?.as_str()?.to_string();
            let title = it.get("Name")?.as_str()?.to_string();
            let raw_type = it.get("Type").and_then(|v| v.as_str()).unwrap_or("Movie");
            let item_type = if raw_type.eq_ignore_ascii_case("Episode") {
                "episode"
            } else {
                "movie"
            }
            .to_string();

            let ticks = it
                .get("RunTimeTicks")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let duration_sec = ticks / 10_000_000.0;
            let resume_ticks = it
                .get("UserData")
                .and_then(|u| u.get("PlaybackPositionTicks"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);

            let first_source = it
                .get("MediaSources")
                .and_then(|m| m.as_array())
                .and_then(|a| a.first());
            let container = first_source
                .and_then(|m| m.get("Container"))
                .and_then(|v| v.as_str())
                .unwrap_or("mkv")
                .to_string();
            let streams = first_source
                .and_then(|m| m.get("MediaStreams"))
                .and_then(|s| s.as_array());
            let video_stream = streams.and_then(|arr| {
                arr.iter()
                    .find(|s| s.get("Type").and_then(|t| t.as_str()) == Some("Video"))
            });
            let audio_stream = streams.and_then(|arr| {
                arr.iter()
                    .find(|s| s.get("Type").and_then(|t| t.as_str()) == Some("Audio"))
            });

            let stream_url = if token.is_empty() {
                format!("{base}/Videos/{id}/stream?static=true")
            } else {
                format!("{base}/Videos/{id}/stream?static=true&api_key={token}")
            };

            let has_primary = it.get("ImageTags").and_then(|t| t.get("Primary")).is_some();
            let poster_url = if has_primary {
                Some(format!(
                    "{base}/Items/{id}/Images/Primary?maxWidth=360&quality=82"
                ))
            } else {
                None
            };

            Some(RemoteMediaItem {
                id,
                title,
                item_type,
                series_name: it
                    .get("SeriesName")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                season: it.get("ParentIndexNumber").and_then(|v| v.as_i64()),
                episode: it.get("IndexNumber").and_then(|v| v.as_i64()),
                year: it.get("ProductionYear").and_then(|v| v.as_i64()),
                duration_sec,
                overview: it
                    .get("Overview")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                poster_url,
                stream_url,
                container,
                video_codec: video_stream
                    .and_then(|s| s.get("Codec"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                audio_codec: audio_stream
                    .and_then(|s| s.get("Codec"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                width: video_stream
                    .and_then(|s| s.get("Width"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                height: video_stream
                    .and_then(|s| s.get("Height"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                resume_sec: resume_ticks / 10_000_000.0,
            })
        })
        .collect()
}

pub fn parse_jellyfin_segments(json_text: &str) -> Vec<MediaSegment> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let Some(arr) = root.get("Items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|s| {
            let start = s.get("StartTicks")?.as_f64()? / 10_000_000.0;
            let end = s.get("EndTicks")?.as_f64()? / 10_000_000.0;
            let seg_type = s
                .get("Type")
                .and_then(|v| v.as_str())
                .unwrap_or("Intro")
                .to_string();
            if end > start {
                Some(MediaSegment {
                    segment_type: seg_type,
                    start_sec: start,
                    end_sec: end,
                })
            } else {
                None
            }
        })
        .collect()
}

pub fn parse_plex_items(base: &str, token: &str, json_text: &str) -> Vec<RemoteMediaItem> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let Some(arr) = root
        .get("MediaContainer")
        .and_then(|mc| mc.get("Metadata"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };

    arr.iter()
        .filter_map(|it| {
            let id = it.get("ratingKey").and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })?;
            let title = it.get("title")?.as_str()?.to_string();
            let raw_type = it.get("type").and_then(|v| v.as_str()).unwrap_or("movie");
            let item_type = if raw_type == "episode" {
                "episode"
            } else {
                "movie"
            }
            .to_string();
            let media = it
                .get("Media")
                .and_then(|m| m.as_array())
                .and_then(|a| a.first());
            let part_key = media
                .and_then(|m| m.get("Part"))
                .and_then(|p| p.as_array())
                .and_then(|a| a.first())
                .and_then(|p| p.get("key"))
                .and_then(|v| v.as_str())?;

            let stream_url = if token.is_empty() {
                format!("{base}{part_key}")
            } else {
                let sep = if part_key.contains('?') { '&' } else { '?' };
                format!("{base}{part_key}{sep}X-Plex-Token={token}")
            };

            let poster_url = it.get("thumb").and_then(|v| v.as_str()).map(|t| {
                if token.is_empty() {
                    format!("{base}{t}")
                } else {
                    let sep = if t.contains('?') { '&' } else { '?' };
                    format!("{base}{t}{sep}X-Plex-Token={token}")
                }
            });

            Some(RemoteMediaItem {
                id,
                title,
                item_type,
                series_name: it
                    .get("grandparentTitle")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                season: it.get("parentIndex").and_then(|v| v.as_i64()),
                episode: it.get("index").and_then(|v| v.as_i64()),
                year: it.get("year").and_then(|v| v.as_i64()),
                duration_sec: it.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
                overview: it
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                poster_url,
                stream_url,
                container: media
                    .and_then(|m| m.get("container"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                video_codec: media
                    .and_then(|m| m.get("videoCodec"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                audio_codec: media
                    .and_then(|m| m.get("audioCodec"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                width: media
                    .and_then(|m| m.get("width"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                height: media
                    .and_then(|m| m.get("height"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                resume_sec: it.get("viewOffset").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
            })
        })
        .collect()
}

fn is_safe_remote_item_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn build_jellyfin_stream_url(
    base: &str,
    token: &str,
    item_id: &str,
) -> Result<String, MediaServerError> {
    if !is_safe_remote_item_id(item_id) {
        return Err(MediaServerError::InvalidUrl(format!(
            "invalid remote item id: {item_id}"
        )));
    }
    let clean_base = normalize_base_url(base)?;
    if token.is_empty() {
        Ok(format!("{clean_base}/Videos/{item_id}/stream?static=true"))
    } else {
        Ok(format!(
            "{clean_base}/Videos/{item_id}/stream?static=true&api_key={token}"
        ))
    }
}

/// Resolves a fresh playable stream URL for a saved remote history item using
/// Keychain-hydrated credentials so tokens never need to be stored in SQLite.
pub async fn resolve_remote_item_url(
    server: &MediaServerSecret,
    item_id: &str,
) -> Result<String, MediaServerError> {
    if !is_safe_remote_item_id(item_id) {
        return Err(MediaServerError::InvalidUrl(format!(
            "invalid remote item id: {item_id}"
        )));
    }
    let base = normalize_base_url(&server.base_url)?;
    match server.server_type.as_str() {
        "jellyfin" | "emby" => build_jellyfin_stream_url(&base, &server.token, item_id),
        "plex" => {
            let client = http_client()?;
            let url = format!("{base}/library/metadata/{item_id}");
            let mut req = client.get(&url).header("Accept", "application/json");
            if !server.token.is_empty() {
                req = req.header("X-Plex-Token", &server.token);
            }
            let resp = req.send().await?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(MediaServerError::Status {
                    status: status.as_u16(),
                    body: text.chars().take(240).collect(),
                });
            }
            let items = parse_plex_items(&base, &server.token, &text);
            items
                .into_iter()
                .next()
                .map(|it| it.stream_url)
                .ok_or_else(|| MediaServerError::Status {
                    status: 404,
                    body: "Plex metadata item did not contain a playable stream part".to_string(),
                })
        }
        other => Err(MediaServerError::UnsupportedType(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jellyfin_direct_play_and_segments() {
        let sample = r#"{
          "Items": [{
            "Id": "abc123",
            "Name": "Arrival",
            "Type": "Movie",
            "ProductionYear": 2016,
            "RunTimeTicks": 69600000000,
            "ImageTags": { "Primary": "tag" },
            "MediaSources": [{
              "Container": "mkv",
              "MediaStreams": [
                { "Type": "Video", "Codec": "hevc", "Width": 3840, "Height": 2160 },
                { "Type": "Audio", "Codec": "truehd" }
              ]
            }]
          }]
        }"#;
        let items = parse_jellyfin_items("http://nas:8096", "tok9", sample);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].stream_url,
            "http://nas:8096/Videos/abc123/stream?static=true&api_key=tok9"
        );
        assert_eq!(items[0].width, 3840);
        assert_eq!(items[0].audio_codec, "truehd");

        let segs = parse_jellyfin_segments(
            r#"{"Items":[{"Type":"Intro","StartTicks":450000000,"EndTicks":1350000000}]}"#,
        );
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].start_sec, 45.0);
        assert_eq!(segs[0].end_sec, 135.0);
    }

    #[test]
    fn parses_plex_direct_play() {
        let sample = r#"{
          "MediaContainer": {
            "Metadata": [{
              "ratingKey": "42",
              "title": "Dune",
              "type": "movie",
              "year": 2021,
              "duration": 9300000,
              "thumb": "/library/metadata/42/thumb",
              "Media": [{
                "container": "mkv",
                "videoCodec": "hevc",
                "audioCodec": "eac3",
                "width": 3840,
                "height": 2160,
                "Part": [{ "key": "/library/parts/99/file.mkv" }]
              }]
            }]
          }
        }"#;
        let items = parse_plex_items("http://plex:32400", "px1", sample);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].stream_url,
            "http://plex:32400/library/parts/99/file.mkv?X-Plex-Token=px1"
        );
        assert_eq!(items[0].height, 2160);

        let with_query = sample.replace(
            "\"/library/metadata/42/thumb\"",
            "\"/library/metadata/42/thumb?size=lg\"",
        );
        let items2 = parse_plex_items("http://plex:32400", "px1", &with_query);
        assert_eq!(
            items2[0].poster_url.as_deref(),
            Some("http://plex:32400/library/metadata/42/thumb?size=lg&X-Plex-Token=px1")
        );
    }

    #[test]
    fn validates_remote_item_ids_for_replay() {
        assert!(build_jellyfin_stream_url("http://nas:8096", "tok", "abc-123_def").is_ok());
        assert_eq!(
            build_jellyfin_stream_url("http://nas:8096/", "tok", "abc123").unwrap(),
            "http://nas:8096/Videos/abc123/stream?static=true&api_key=tok"
        );
        for bad in ["", "../etc", "abc?api_key=x", "a/b", "foo bar"] {
            assert!(
                build_jellyfin_stream_url("http://nas:8096", "tok", bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
    }
}
