use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::net::UdpSocket;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCastDevice {
    pub id: String,
    pub name: String,
    pub protocol: String, // "dlna" | "cast" | "airplay"
    pub address: String,
    pub location: String,
    pub profile_id: String,
    pub server_banner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CastProfile {
    pub id: String,
    pub name: String,
    pub match_keywords: Vec<String>,
    pub protocol: String,
    pub container: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub max_content_length_bytes: u64,
    pub use_chunked_encoding: bool,
    pub require_byte_range: bool,
    pub burn_in_subtitles: bool,
    pub dlna_profile_name: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
struct CastProfileFile {
    profiles: Vec<CastProfile>,
}

pub fn load_cast_profiles(json_content: &str) -> Vec<CastProfile> {
    serde_json::from_str::<CastProfileFile>(json_content)
        .map(|f| f.profiles)
        .unwrap_or_default()
}

pub fn match_profile_id(banner: &str, profiles: &[CastProfile]) -> String {
    let low = banner.to_ascii_lowercase();
    for p in profiles {
        if p.match_keywords
            .iter()
            .any(|k| low.contains(&k.to_ascii_lowercase()))
        {
            return p.id.clone();
        }
    }
    "generic-dlna".to_string()
}

/// Real LAN SSDP M-SEARCH discovery for DLNA/UPnP Smart TVs & media renderers.
pub async fn discover_lan_devices(
    profiles: &[CastProfile],
    timeout_ms: u64,
) -> Vec<DiscoveredCastDevice> {
    let mut devices = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else {
        return devices;
    };
    let _ = sock.set_broadcast(true);

    let msg = concat!(
        "M-SEARCH * HTTP/1.1\r\n",
        "HOST: 239.255.255.250:1900\r\n",
        "MAN: \"ssdp:discover\"\r\n",
        "MX: 1\r\n",
        "ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n",
        "\r\n"
    );
    let _ = sock.send_to(msg.as_bytes(), "239.255.255.250:1900").await;

    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms.clamp(300, 3000));
    let mut buf = vec![0u8; 4096];

    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let remain = deadline - now;
        match tokio::time::timeout(remain, sock.recv_from(&mut buf)).await {
            Ok(Ok((len, addr))) => {
                let text = String::from_utf8_lossy(&buf[..len]);
                let mut location = String::new();
                let mut server = String::new();
                let mut usn = String::new();
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        let key = k.trim().to_ascii_lowercase();
                        let val = v.trim().to_string();
                        match key.as_str() {
                            "location" => location = val,
                            "server" => server = val,
                            "usn" => usn = val,
                            _ => {}
                        }
                    }
                }
                let dedup = if !usn.is_empty() {
                    usn
                } else if !location.is_empty() {
                    location.clone()
                } else {
                    addr.to_string()
                };
                if seen.insert(dedup.clone()) {
                    let profile_id = match_profile_id(&server, profiles);
                    let display = if server.is_empty() {
                        format!("DLNA Renderer ({})", addr.ip())
                    } else {
                        server
                            .split('/')
                            .next()
                            .unwrap_or(&server)
                            .trim()
                            .to_string()
                    };
                    devices.push(DiscoveredCastDevice {
                        id: dedup,
                        name: display,
                        protocol: "dlna".to_string(),
                        address: addr.ip().to_string(),
                        location,
                        profile_id,
                        server_banner: server,
                    });
                }
            }
            _ => break,
        }
    }

    devices
}
