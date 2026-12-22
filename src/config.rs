use directories::ProjectDirs;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

#[derive(Clone)]
pub struct QuickLink {
    pub alias: String,
    pub label: String,
    pub target: String,
}

#[derive(Clone)]
pub struct Snippet {
    pub alias: String,
    pub label: String,
    pub text: String,
}

pub struct AppConfig {
    pub hotkey_mode: u8,
    pub notch_sync_enabled: bool,
    pub quicklinks: Vec<QuickLink>,
    pub snippets: Vec<Snippet>,
    pub hidden_apps: Vec<String>,
}

pub fn default_quicklinks() -> Vec<QuickLink> {
    vec![
        QuickLink {
            alias: "gh".to_string(),
            label: "GitHub Search".to_string(),
            target: "https://github.com/search?q=%s".to_string(),
        },
        QuickLink {
            alias: "wiki".to_string(),
            label: "Wikipedia".to_string(),
            target: "https://en.wikipedia.org/wiki/Special:Search?search=%s".to_string(),
        },
        QuickLink {
            alias: "dl".to_string(),
            label: "Downloads Folder".to_string(),
            target: r"%USERPROFILE%\Downloads".to_string(),
        },
        QuickLink {
            alias: "doc".to_string(),
            label: "Documents Folder".to_string(),
            target: r"%USERPROFILE%\Documents".to_string(),
        },
        QuickLink {
            alias: "desk".to_string(),
            label: "Desktop Folder".to_string(),
            target: r"%USERPROFILE%\Desktop".to_string(),
        },
    ]
}

pub fn default_snippets() -> Vec<Snippet> {
    vec![Snippet {
        alias: "shrug".to_string(),
        label: "Shrug emoticon".to_string(),
        text: r"¯\_(ツ)_/¯".to_string(),
    }]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey_mode: crate::platform::HK_ALT_ENTER,
            notch_sync_enabled: true,
            quicklinks: default_quicklinks(),
            snippets: default_snippets(),
            hidden_apps: Vec::new(),
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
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

    let quicklinks = val
        .get("quicklinks")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some(QuickLink {
                        alias: item.get("alias")?.as_str()?.trim().to_lowercase(),
                        label: item.get("label")?.as_str()?.trim().to_string(),
                        target: item.get("target")?.as_str()?.trim().to_string(),
                    })
                })
                .filter(|q| !q.alias.is_empty() && !q.target.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(default_quicklinks);

    let snippets = val
        .get("snippets")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some(Snippet {
                        alias: item.get("alias")?.as_str()?.trim().to_lowercase(),
                        label: item.get("label")?.as_str()?.trim().to_string(),
                        text: item.get("text")?.as_str()?.to_string(),
                    })
                })
                .filter(|s| !s.alias.is_empty() && !s.text.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(default_snippets);

    let hidden_apps = val
        .get("hidden_apps")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_lowercase()))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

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
        quicklinks,
        snippets,
        hidden_apps,
    }
}

pub fn save(cfg: &AppConfig) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ql: Vec<Value> = cfg
        .quicklinks
        .iter()
        .map(|q| {
            json!({
                "alias": q.alias,
                "label": q.label,
                "target": q.target,
            })
        })
        .collect();
    let sn: Vec<Value> = cfg
        .snippets
        .iter()
        .map(|s| {
            json!({
                "alias": s.alias,
                "label": s.label,
                "text": s.text,
            })
        })
        .collect();
    let val = json!({
        "hotkey_mode": cfg.hotkey_mode,
        "notch_sync_enabled": cfg.notch_sync_enabled,
        "quicklinks": ql,
        "snippets": sn,
        "hidden_apps": cfg.hidden_apps,
    });
    if let Ok(s) = serde_json::to_string_pretty(&val) {
        let _ = fs::write(path, s);
    }
}
