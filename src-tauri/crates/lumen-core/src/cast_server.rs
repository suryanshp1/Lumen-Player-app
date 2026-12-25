use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::body::Body;
use axum::extract::{ConnectInfo, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;
use tracing::info;
use uuid::Uuid;

use crate::security::{is_lan_ip, local_lan_ipv4};

/// Chunk cap applied only to HTTP 206 byte-range slices (keeps response sizes bounded).
const RANGE_CHUNK_CAP_BYTES: u64 = 4 * 1024 * 1024;
/// Strictly below 2^31 bytes to prevent 32-bit signed integer wrap on legacy DLNA TVs.
const LEGACY_DLNA_MAX_CONTENT_LENGTH: u64 = (1u64 << 31) - 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RemotePlaybackState {
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub active_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCommand {
    pub action: String, // "toggle_pause" | "seek_rel" | "volume" | "next" | "prev"
    pub value: Option<f64>,
}

pub type RemoteCommandHandler = Arc<dyn Fn(RemoteCommand) + Send + Sync>;

#[derive(Clone)]
struct ServerState {
    playback: Arc<RwLock<RemotePlaybackState>>,
    on_command: RemoteCommandHandler,
    session_token: Arc<String>,
    stream_token: Arc<String>,
}

#[derive(Debug, Deserialize, Default)]
struct TokenQuery {
    t: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct StreamQuery {
    legacy: Option<u8>,
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.iter()
        .zip(bb.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn is_authorized(headers: &HeaderMap, query: Option<&TokenQuery>, expected: &str) -> bool {
    if let Some(hdr) = headers.get("x-lumen-token").and_then(|v| v.to_str().ok()) {
        if constant_time_eq(hdr, expected) {
            return true;
        }
    }
    if let Some(tok) = query.and_then(|q| q.t.as_deref()) {
        if constant_time_eq(tok, expected) {
            return true;
        }
    }
    false
}

pub struct CastServerHandle {
    pub url: String,
    pub base_url: String,
    pub lan_ip: String,
    pub port: u16,
    pub qr_svg: String,
    stream_token: String,
    playback: Arc<RwLock<RemotePlaybackState>>,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl CastServerHandle {
    pub fn update_state(&self, next: RemotePlaybackState) {
        if let Ok(mut guard) = self.playback.write() {
            *guard = next;
        }
    }

    pub fn media_stream_url(&self) -> String {
        format!("{}/stream/{}", self.base_url, self.stream_token)
    }

    pub fn legacy_media_stream_url(&self) -> String {
        format!("{}/stream/{}?legacy=1", self.base_url, self.stream_token)
    }
}

impl Drop for CastServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub async fn start_cast_server(
    on_command: RemoteCommandHandler,
) -> anyhow::Result<CastServerHandle> {
    let playback = Arc::new(RwLock::new(RemotePlaybackState::default()));
    let session_token = Arc::new(Uuid::new_v4().simple().to_string());
    let stream_token = Uuid::new_v4().simple().to_string();
    let state = ServerState {
        playback: Arc::clone(&playback),
        on_command,
        session_token: Arc::clone(&session_token),
        stream_token: Arc::new(stream_token.clone()),
    };

    let app = Router::new()
        .route("/", get(remote_ui_handler))
        .route("/api/state", get(state_handler))
        .route("/api/control", post(control_handler))
        .route("/stream/{token}", get(stream_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await?;
    let port = listener.local_addr()?.port();
    let lan_ip = local_lan_ipv4();
    let base_url = format!("http://{lan_ip}:{port}");
    let url = format!("{base_url}/?t={session_token}");
    let qr_svg = render_qr_svg(&url);

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    info!(url = %base_url, "Started Lumen Player RFC1918 casting & QR mobile remote server");

    tokio::spawn(async move {
        let svc = app.into_make_service_with_connect_info::<SocketAddr>();
        let _ = axum::serve(listener, svc)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    Ok(CastServerHandle {
        url,
        base_url,
        lan_ip,
        port,
        qr_svg,
        stream_token,
        playback,
        shutdown_tx: Some(shutdown_tx),
    })
}

fn render_qr_svg(content: &str) -> String {
    match QrCode::new(content.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color<'_>>()
            .min_dimensions(180, 180)
            .dark_color(svg::Color("#F4F5F7"))
            .light_color(svg::Color("#0E1015"))
            .build(),
        Err(_) => String::new(),
    }
}

async fn remote_ui_handler(ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Response {
    if !is_lan_ip(addr.ip()) {
        return (StatusCode::FORBIDDEN, "LAN access only").into_response();
    }
    Html(MOBILE_REMOTE_HTML).into_response()
}

async fn state_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Response {
    if !is_lan_ip(addr.ip()) {
        return (StatusCode::FORBIDDEN, "LAN access only").into_response();
    }
    if !is_authorized(&headers, Some(&query), &state.session_token) {
        return (StatusCode::UNAUTHORIZED, "Invalid remote token").into_response();
    }
    let snapshot = state.playback.read().map(|g| g.clone()).unwrap_or_default();
    Json(snapshot).into_response()
}

async fn control_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<ServerState>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(cmd): Json<RemoteCommand>,
) -> Response {
    if !is_lan_ip(addr.ip()) {
        return (StatusCode::FORBIDDEN, "LAN access only").into_response();
    }
    if !is_authorized(&headers, Some(&query), &state.session_token) {
        return (StatusCode::UNAUTHORIZED, "Invalid remote token").into_response();
    }
    (state.on_command)(cmd);
    Json(serde_json::json!({ "ok": true })).into_response()
}

/// Streams the active local media file on a tokenized LAN route with full HTTP 200 streaming,
/// optional legacy 32-bit DLNA Content-Length bounding (`?legacy=1`), and HTTP 206 byte-range seeking.
async fn stream_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<ServerState>,
    AxumPath(token): AxumPath<String>,
    Query(query): Query<StreamQuery>,
    headers: HeaderMap,
) -> Response {
    if !is_lan_ip(addr.ip()) {
        return (StatusCode::FORBIDDEN, "LAN access only").into_response();
    }
    if !constant_time_eq(&token, &state.stream_token) {
        return (StatusCode::UNAUTHORIZED, "Invalid stream token").into_response();
    }

    let active = state
        .playback
        .read()
        .ok()
        .and_then(|g| g.active_file.clone());
    let Some(path_str) = active else {
        return (StatusCode::NOT_FOUND, "No active media file").into_response();
    };
    let path = PathBuf::from(&path_str);
    let Ok(mut file) = File::open(&path).await else {
        return (StatusCode::NOT_FOUND, "Media file unreadable").into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Metadata error").into_response();
    };
    let total_size = meta.len();
    let mime = guess_mime(&path);

    let mut resp = if let Some(range) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range, total_size) {
            let chunk_len = end
                .saturating_sub(start)
                .saturating_add(1)
                .min(RANGE_CHUNK_CAP_BYTES);
            if file.seek(SeekFrom::Start(start)).await.is_err() {
                return (StatusCode::RANGE_NOT_SATISFIABLE, "Seek failed").into_response();
            }
            let mut buf = vec![0u8; chunk_len as usize];
            let n = file.read(&mut buf).await.unwrap_or(0);
            buf.truncate(n);
            let actual_end = if n == 0 {
                start
            } else {
                start.saturating_add((n - 1) as u64)
            };
            let mut r = (StatusCode::PARTIAL_CONTENT, buf).into_response();
            if let Ok(cr) = format!("bytes {start}-{actual_end}/{total_size}").parse() {
                r.headers_mut().insert(header::CONTENT_RANGE, cr);
            }
            r
        } else {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total_size}"))],
                "Range not satisfiable",
            )
                .into_response();
        }
    } else {
        // Stream full file without buffering in RAM or truncating at 4 MiB.
        // Only cap Content-Length strictly below 2^31 bytes for legacy 32-bit DLNA TVs.
        let legacy_mode = query.legacy == Some(1);
        let advertised_len = if legacy_mode {
            total_size.min(LEGACY_DLNA_MAX_CONTENT_LENGTH)
        } else {
            total_size
        };
        let body = if legacy_mode && total_size > LEGACY_DLNA_MAX_CONTENT_LENGTH {
            Body::from_stream(ReaderStream::with_capacity(
                file.take(advertised_len),
                64 * 1024,
            ))
        } else {
            Body::from_stream(ReaderStream::with_capacity(file, 64 * 1024))
        };
        let mut r = Response::new(body);
        *r.status_mut() = StatusCode::OK;
        if let Ok(cl) = advertised_len.to_string().parse() {
            r.headers_mut().insert(header::CONTENT_LENGTH, cl);
        }
        r
    };

    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, mime.parse().unwrap());
    h.insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
    h.insert(
        "contentFeatures.dlna.org",
        "DLNA.ORG_OP=01;DLNA.ORG_CI=0".parse().unwrap(),
    );
    resp
}

fn parse_byte_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header_val.strip_prefix("bytes=")?;
    let (s, e) = spec.split_once('-')?;
    let start = s.trim().parse::<u64>().ok()?;
    let end = if e.trim().is_empty() {
        total.saturating_sub(1)
    } else {
        e.trim().parse::<u64>().ok()?.min(total.saturating_sub(1))
    };
    if start <= end && start < total {
        Some((start, end))
    } else {
        None
    }
}

fn guess_mime(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("ts") | Some("m2ts") => "video/mp2t",
        Some("avi") => "video/x-msvideo",
        _ => "application/octet-stream",
    }
}

const MOBILE_REMOTE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover" />
  <title>Lumen Player Remote</title>
  <style>
    :root { color-scheme: dark; }
    * { box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", sans-serif; }
    body { margin: 0; min-height: 100vh; background: radial-gradient(circle at 50% 0%, #1d222b 0%, #07080a 70%); color: #f4f5f7; display: flex; align-items: center; justify-content: center; padding: 20px; }
    .card { width: 100%; max-width: 390px; background: rgba(255,255,255,0.06); backdrop-filter: blur(28px); border: 1px solid rgba(255,255,255,0.14); border-radius: 28px; padding: 24px; box-shadow: 0 24px 80px rgba(0,0,0,0.55); }
    .brand { font-size: 11px; letter-spacing: 0.22em; text-transform: uppercase; color: #e8a849; font-weight: 700; margin-bottom: 12px; }
    h1 { font-size: 19px; line-height: 1.3; margin: 0 0 6px; font-weight: 600; word-break: break-word; }
    .time { font-family: ui-monospace, SFMono-Regular, monospace; font-size: 12px; color: #9ea6b3; margin-bottom: 22px; }
    .bar { height: 5px; border-radius: 999px; background: rgba(255,255,255,0.12); overflow: hidden; margin-bottom: 24px; }
    .fill { height: 100%; background: linear-gradient(90deg, #4fd1c5, #e8a849); width: 0%; transition: width .3s linear; }
    .row { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin-bottom: 12px; }
    button { background: rgba(255,255,255,0.09); border: 1px solid rgba(255,255,255,0.12); color: #f4f5f7; border-radius: 16px; padding: 14px 10px; font-size: 15px; font-weight: 600; }
    button:active { opacity: 0.7; }
    button.primary { background: linear-gradient(135deg, #e8a849, #d4892a); color: #090a0c; border: none; }
    .vol { display: flex; align-items: center; gap: 10px; margin-top: 16px; font-size: 12px; color: #9ea6b3; }
    input[type=range] { flex: 1; accent-color: #e8a849; }
  </style>
</head>
<body>
  <div class="card">
    <div class="brand">LUMEN PLAYER · LAN REMOTE</div>
    <h1 id="title">Waiting for playback…</h1>
    <div class="time" id="time">00:00 / 00:00</div>
    <div class="bar"><div class="fill" id="fill"></div></div>
    <div class="row">
      <button onclick="send('seek_rel', -15)">−15s</button>
      <button class="primary" id="pp" onclick="send('toggle_pause')">Play / Pause</button>
      <button onclick="send('seek_rel', 15)">+15s</button>
    </div>
    <div class="row">
      <button onclick="send('prev')">Prev</button>
      <button onclick="send('seek_rel', 85)">Skip Intro</button>
      <button onclick="send('next')">Next</button>
    </div>
    <div class="vol">
      <span>VOL</span>
      <input id="vol" type="range" min="0" max="200" value="100" oninput="send('volume', Number(this.value))" />
      <span id="vtxt">100%</span>
    </div>
  </div>
  <script>
    const token = new URLSearchParams(location.search).get('t') || '';
    const authHeaders = () => ({ 'content-type': 'application/json', 'x-lumen-token': token });
    const fmt = s => { s = Math.max(0, Math.floor(s||0)); const h = Math.floor(s/3600), m = Math.floor((s%3600)/60), sec = s%60; return (h?h+':':'') + String(m).padStart(2,'0') + ':' + String(sec).padStart(2,'0'); };
    async function send(action, value) {
      await fetch('/api/control', { method: 'POST', headers: authHeaders(), body: JSON.stringify({ action, value }) });
      refresh();
    }
    async function refresh() {
      if (document.hidden) return;
      try {
        const res = await fetch('/api/state', { headers: { 'x-lumen-token': token } });
        if (!res.ok) return;
        const s = await res.json();
        document.getElementById('title').textContent = s.title || 'Nothing Playing';
        document.getElementById('time').textContent = fmt(s.position) + ' / ' + fmt(s.duration);
        document.getElementById('pp').textContent = s.paused ? 'Play' : 'Pause';
        document.getElementById('fill').style.width = s.duration > 0 ? Math.min(100, s.position / s.duration * 100) + '%' : '0%';
        document.getElementById('vol').value = Math.round(s.volume || 100);
        document.getElementById('vtxt').textContent = Math.round(s.volume || 100) + '%';
      } catch {}
    }
    refresh();
    document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
    setInterval(refresh, 1000);
  </script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_range_parser_handles_large_and_invalid_ranges() {
        let five_gib = 5u64 * 1024 * 1024 * 1024;
        assert_eq!(parse_byte_range("bytes=0-1023", five_gib), Some((0, 1023)));
        assert_eq!(
            parse_byte_range("bytes=3221225472-", five_gib),
            Some((3221225472, five_gib - 1))
        );
        assert_eq!(parse_byte_range("bytes=999999999999-", five_gib), None);
        assert_eq!(parse_byte_range("bytes=50-10", 100), None);
    }

    #[tokio::test]
    async fn streams_full_file_over_4mb_without_truncation() {
        let tmp = std::env::temp_dir().join(format!("lumen_stream_test_{}.bin", Uuid::new_v4()));
        let expected_len = 5 * 1024 * 1024 + 123;
        tokio::fs::write(&tmp, vec![0xABu8; expected_len])
            .await
            .unwrap();

        let srv = start_cast_server(Arc::new(|_| {})).await.unwrap();
        srv.update_state(RemotePlaybackState {
            active_file: Some(tmp.to_string_lossy().into_owned()),
            ..Default::default()
        });

        let client = reqwest::Client::new();
        let unauth = client
            .get(format!("{}/api/state", srv.base_url))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        let unauth_stream = client
            .get(format!("{}/stream/bad-token", srv.base_url))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth_stream.status(), reqwest::StatusCode::UNAUTHORIZED);

        let missing_token = client
            .get(format!("{}/stream", srv.base_url))
            .send()
            .await
            .unwrap();
        assert_eq!(missing_token.status(), reqwest::StatusCode::NOT_FOUND);

        let resp = client.get(srv.media_stream_url()).send().await.unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        assert!(resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
        let body = resp.bytes().await.unwrap();
        assert_eq!(body.len(), expected_len);
        assert!(srv.legacy_media_stream_url().ends_with("?legacy=1"));
        assert!(LEGACY_DLNA_MAX_CONTENT_LENGTH < (1u64 << 31));
        let _ = tokio::fs::remove_file(tmp).await;
    }
}
