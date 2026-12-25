use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("path traversal rejected: {0}")]
    PathTraversal(String),
    #[error("unsupported URL scheme: {0}")]
    UnsupportedScheme(String),
    #[error("file does not exist or cannot be canonicalized: {0}")]
    InvalidPath(String),
}

const ALLOWED_SCHEMES: &[&str] = &[
    "http", "https", "rtsp", "rtsps", "smb", "ftp", "sftp", "webdav", "webdavs", "dvd", "bd",
    "file",
];

/// Validates a local filesystem path by rejecting `..` components and canonicalizing it.
pub fn validate_local_path(raw: &str) -> Result<PathBuf, SecurityError> {
    let p = Path::new(raw);
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(SecurityError::PathTraversal(raw.to_string()));
    }
    p.canonicalize()
        .map_err(|_| SecurityError::InvalidPath(raw.to_string()))
}

/// Validates either a local path or an allowlisted streaming URL.
pub fn validate_media_target(target: &str) -> Result<String, SecurityError> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err(SecurityError::InvalidPath("empty target".to_string()));
    }
    if let Some((scheme, _)) = trimmed.split_once("://") {
        let lower = scheme.to_ascii_lowercase();
        if !ALLOWED_SCHEMES.contains(&lower.as_str()) {
            return Err(SecurityError::UnsupportedScheme(lower));
        }
        return Ok(trimmed.to_string());
    }
    let canon = validate_local_path(trimmed)?;
    Ok(canon.to_string_lossy().into_owned())
}

/// Enforces RFC1918 + loopback restriction for the built-in LAN casting & mobile remote server.
pub fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Discovers the best local LAN IPv4 address via a non-routed UDP socket connect trick.
pub fn local_lan_ipv4() -> String {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.0.2.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if let IpAddr::V4(v4) = addr.ip() {
                    if !v4.is_unspecified() {
                        return v4.to_string();
                    }
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Redacts URL userinfo and query parameters before logging to prevent secret leaks.
pub fn redact_url_secrets(raw: &str) -> String {
    let without_query = raw
        .split('#')
        .next()
        .unwrap_or(raw)
        .split('?')
        .next()
        .unwrap_or(raw);
    if let Some((scheme, rest)) = without_query.split_once("://") {
        if let Some((_userinfo, host_and_path)) = rest.split_once('@') {
            return format!("{scheme}://***@{host_and_path}");
        }
    }
    without_query.to_string()
}

/// Resolves a CLI binary across PATH and common macOS Homebrew locations so GUI `.app`
/// launches from Finder/Dock (which have a minimal PATH) still locate tools like `ffmpeg`.
pub fn resolve_cli_binary(name: &str) -> Option<PathBuf> {
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let mut extras = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/local/bin"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        extras.push(PathBuf::from(home).join(".local/bin"));
    }
    for dir in extras {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_parent_traversal() {
        assert!(validate_local_path("/tmp/../etc/passwd").is_err());
    }

    #[test]
    fn allows_safe_url_schemes() {
        assert!(validate_media_target("https://example.com/movie.m3u8").is_ok());
        assert!(validate_media_target("javascript:alert(1)").is_err());
    }

    #[test]
    fn rfc1918_guard() {
        assert!(is_lan_ip("127.0.0.1".parse().unwrap()));
        assert!(is_lan_ip("192.168.1.42".parse().unwrap()));
        assert!(is_lan_ip("10.0.0.5".parse().unwrap()));
        assert!(!is_lan_ip("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn redacts_url_query_and_userinfo_secrets() {
        assert_eq!(
            redact_url_secrets("http://nas:8096/Videos/1/stream?static=true&api_key=secret99"),
            "http://nas:8096/Videos/1/stream"
        );
        assert_eq!(
            redact_url_secrets("smb://alice:hunter2@nas.local/movies/dune.mkv?foo=bar"),
            "smb://***@nas.local/movies/dune.mkv"
        );
        assert_eq!(
            redact_url_secrets("/Users/me/Movies/Dune.mkv"),
            "/Users/me/Movies/Dune.mkv"
        );
    }
}
