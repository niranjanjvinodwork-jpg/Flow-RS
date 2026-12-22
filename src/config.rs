use directories::ProjectDirs;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

pub struct AppConfig {
    pub hotkey_mode: u8,
    pub notch_sync_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey_mode: crate::platform::HK_ALT_ENTER,
            notch_sync_enabled: true,
        }
    }
}

fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "flowrs", "FlowRS").map(|d| d.config_dir().join("config.json"))
}

pub fn load() -> AppConfig {
    let Some(path) = config_path() else {
        return AppConfig::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return AppConfig::default();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return AppConfig::default();
    };
    AppConfig {
        hotkey_mode: val
            .get("hotkey_mode")
            .and_then(|v| v.as_u64())
            .map(|n| n as u8)
            .unwrap_or(crate::platform::HK_ALT_ENTER),
        notch_sync_enabled: val
            .get("notch_sync_enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    }
}

pub fn save(cfg: &AppConfig) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let val = json!({
        "hotkey_mode": cfg.hotkey_mode,
        "notch_sync_enabled": cfg.notch_sync_enabled,
    });
    if let Ok(s) = serde_json::to_string_pretty(&val) {
        let _ = fs::write(path, s);
    }
}
