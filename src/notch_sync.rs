use directories::ProjectDirs;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

pub fn notch_state_path() -> Option<PathBuf> {
    ProjectDirs::from("", "notchrs", "NotchRS")
        .map(|d| d.config_dir().join("state.json"))
}

pub fn add_todo(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    let Some(path) = notch_state_path() else {
        return false;
    };
    let mut root: Value = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let todos = root
        .as_object_mut()
        .map(|o| o.entry("todos").or_insert_with(|| json!([])));
    if let Some(arr) = todos.and_then(|v| v.as_array_mut()) {
        arr.push(json!({ "text": text, "done": false }));
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    serde_json::to_string_pretty(&root)
        .ok()
        .map(|s| fs::write(&path, s).is_ok())
        .unwrap_or(false)
}

pub fn add_note(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    let Some(path) = notch_state_path() else {
        return false;
    };
    let mut root: Value = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    if let Some(obj) = root.as_object_mut() {
        let existing = obj
            .get("notes")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let next = if existing.trim().is_empty() {
            text.to_string()
        } else {
            format!("{}\n• {}", existing.trim_end(), text)
        };
        obj.insert("notes".to_string(), json!(next));
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    serde_json::to_string_pretty(&root)
        .ok()
        .map(|s| fs::write(&path, s).is_ok())
        .unwrap_or(false)
}

pub fn get_clipboard_items() -> Vec<String> {
    let Some(path) = notch_state_path() else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(root) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    root.get("clipboard_history")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .take(6)
                .collect()
        })
        .unwrap_or_default()
}

pub fn is_likely_secret(s: &str) -> bool {
    let t = s.trim();
    if (t.len() == 4 || t.len() == 6 || t.len() == 8) && t.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let low = t.to_lowercase();
    low.starts_with("sk-")
        || low.starts_with("ghp_")
        || low.starts_with("aiza")
        || low.contains("password")
}

pub fn mask_preview(s: &str) -> String {
    if is_likely_secret(s) {
        let t = s.trim();
        let dots = "•".repeat(t.len().clamp(4, 12));
        format!("{} (masked — Enter to copy)", dots)
    } else {
        let clean = s.replace('\n', " ");
        if clean.chars().count() > 54 {
            format!("{}…", clean.chars().take(54).collect::<String>())
        } else {
            clean
        }
    }
}
