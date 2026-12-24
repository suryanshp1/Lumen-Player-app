use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use lumen_core::cast_server::CastServerHandle;
use lumen_core::db::LumenDb;
use lumen_core::discovery::CastProfile;
use lumen_macos::HardwareCapabilities;
use lumen_mpv::MpvPlayer;

#[derive(Debug, Clone)]
pub struct ActiveMediaContext {
    pub target_key: String,
}

pub struct AppState {
    pub mpv: Arc<MpvPlayer>,
    pub db: Arc<Mutex<LumenDb>>,
    pub capabilities: Arc<RwLock<HardwareCapabilities>>,
    pub cast_server: Arc<Mutex<Option<CastServerHandle>>>,
    pub cast_profiles: Vec<CastProfile>,
    pub incognito: Arc<AtomicBool>,
    pub hud_visible: Arc<AtomicBool>,
    pub telemetry_active: Arc<AtomicBool>,
    pub library_syncing: Arc<AtomicBool>,
    pub app_data_dir: PathBuf,
    pub playlist: Arc<Mutex<Vec<String>>>,
    pub active_media: Arc<Mutex<Option<ActiveMediaContext>>>,
}
