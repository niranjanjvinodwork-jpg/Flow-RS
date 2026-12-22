#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calc;
mod config;
mod notch_sync;
mod platform;

use arboard::Clipboard;
use eframe::egui::{
    self, Color32, CornerRadius, Key, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2,
    ViewportCommand,
};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, RefreshKind, System};

// Flow Launcher Fluent Dark palette (opaque matte shell = clean AMD Vega rendering)
const SHELL_BG: Color32 = Color32::from_rgb(27, 32, 41);          // #1B2029
const OUTER_SEAM: Color32 = Color32::from_rgb(54, 64, 82);        // subtle border
const DIVIDER: Color32 = Color32::from_rgb(44, 52, 66);
const ROW_ACTIVE_BG: Color32 = Color32::from_rgb(36, 48, 68);     // #243044
const ROW_HOVER_BG: Color32 = Color32::from_rgb(32, 41, 56);
const CARD_BG: Color32 = Color32::from_rgb(33, 40, 52);
const PILL_BG: Color32 = Color32::from_rgb(41, 49, 64);
const ACCENT_BLUE: Color32 = Color32::from_rgb(47, 129, 247);     // Fluent blue
const ACCENT_SKY: Color32 = Color32::from_rgb(98, 182, 255);      // left indicator bar
const ACCENT_GREEN: Color32 = Color32::from_rgb(52, 211, 134);
const ACCENT_RED: Color32 = Color32::from_rgb(239, 76, 94);
const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 178, 66);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 247, 252);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(164, 178, 200);
const TEXT_MUTED: Color32 = Color32::from_rgb(122, 136, 160);

const WIN_W: f32 = 620.0_f32;
const HEADER_H: f32 = 58.0_f32;
const ROW_H: f32 = 52.0_f32;
const FOOTER_H: f32 = 36.0_f32;
const SETTINGS_H: f32 = 368.0_f32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Search,
    Settings,
}

#[derive(Clone, Copy)]
enum IconKind {
    Ram,
    Check,
    Play,
    Power,
    App,
    Calc,
    Web,
    Kick,
    Clip,
    Sys,
    Quit,
}

#[derive(Clone)]
enum Action {
    LaunchApp(std::path::PathBuf),
    CopyText(String),
    CopyDynamic(&'static str),
    OpenUrl(String),
    WingetInstall(String),
    SysCmd(&'static str),
    KillProc(u32, String),
    AddNotchTodo(String),
    AddNotchNote(String),
    SetStartup(bool),
    Quit,
}

#[derive(Clone)]
struct ResultItem {
    icon: IconKind,
    icon_color: Color32,
    title: String,
    subtitle: String,
    hint: String,
    bar_frac: Option<f32>,
    action: Action,
    hide_key: Option<String>,
}

struct FlowApp {
    view: View,
    query: String,
    selected: usize,
    visible: bool,
    status_msg: String,
    status_until: Option<Instant>,
    startup_enabled: bool,
    cfg: config::AppConfig,
    focus_input: bool,
    corners_applied: bool,

    apps: Vec<platform::IndexedApp>,
    sys: System,
    last_ram_refresh: Instant,
    ram_used_pct: f32,

    screen_w: f32,
    screen_h: f32,
    last_win_size: Vec2,

    hotkey_action: Arc<AtomicU8>,
    hotkey_mode: Arc<AtomicU8>,
    hotkey_started: bool,
    ignore_enter_until: Option<Instant>,
    last_hover_pos: Option<Pos2>,
}

impl FlowApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = SHELL_BG;
        visuals.window_fill = SHELL_BG;
        visuals.override_text_color = Some(TEXT_PRIMARY);
        cc.egui_ctx.set_visuals(visuals);

        let cfg = config::load();
        let (screen_w, screen_h) = platform::screen_size();
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        sys.refresh_memory();
        let ram_used_pct = if sys.total_memory() > 0 {
            (sys.used_memory() as f32 / sys.total_memory() as f32) * 100.0_f32
        } else {
            0.0_f32
        };
        let hk_mode = cfg.hotkey_mode;

        Self {
            view: View::Search,
            query: String::new(),
            selected: 0,
            visible: true,
            status_msg: String::new(),
            status_until: None,
            startup_enabled: platform::is_startup_enabled(),
            cfg,
            focus_input: true,
            corners_applied: false,

            apps: platform::index_start_menu_apps(),
            sys,
            last_ram_refresh: Instant::now() - Duration::from_secs(5),
            ram_used_pct,

            screen_w,
            screen_h,
            last_win_size: Vec2::ZERO,

            hotkey_action: Arc::new(AtomicU8::new(0)),
            hotkey_mode: Arc::new(AtomicU8::new(hk_mode)),
            hotkey_started: false,
            ignore_enter_until: None,
            last_hover_pos: None,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_until = Some(Instant::now() + Duration::from_secs(2));
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.visible = false;
        self.view = View::Search;
        self.query.clear();
        self.selected = 0;
        if !platform::hide_window("FlowRS") {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }

    fn show(&mut self, ctx: &egui::Context) {
        self.visible = true;
        self.view = View::Search;
        self.focus_input = true;
        self.selected = 0;
        self.last_win_size = Vec2::ZERO;
        self.ignore_enter_until = Some(Instant::now() + Duration::from_millis(280));
        platform::bring_to_front("FlowRS");
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        platform::apply_rounded_corners("FlowRS");
    }

    fn refresh_ram_if_needed(&mut self) {
        if self.last_ram_refresh.elapsed() < Duration::from_millis(900) {
            return;
        }
        self.last_ram_refresh = Instant::now();
        self.sys.refresh_memory();
        self.sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );
        let total = self.sys.total_memory();
        if total > 0 {
            self.ram_used_pct = (self.sys.used_memory() as f32 / total as f32) * 100.0_f32;
        }
    }

    fn build_results(&mut self) -> Vec<ResultItem> {
        let q = self.query.trim();
        let low = q.to_lowercase();
        let mut items: Vec<ResultItem> = Vec::new();

        // 1) Empty query — clean Fluent home overview
        if q.is_empty() {
            items.push(ResultItem {
                icon: IconKind::Ram,
                icon_color: ACCENT_AMBER,
                title: format!("RAM Relief ({:.0}% used)", self.ram_used_pct),
                subtitle: "View & close top memory-using apps".to_string(),
                hint: "ram".to_string(),
                bar_frac: Some((self.ram_used_pct / 100.0_f32).clamp(0.0_f32, 1.0_f32)),
                action: Action::SysCmd("taskmgr"),
                hide_key: None,
            });
            if self.cfg.notch_sync_enabled {
                items.push(ResultItem {
                    icon: IconKind::Check,
                    icon_color: ACCENT_GREEN,
                    title: "Quick-add to NotchRS".to_string(),
                    subtitle: "Type todo <task> or note <text> offline".to_string(),
                    hint: "todo".to_string(),
                    bar_frac: None,
                    action: Action::SysCmd("settings"),
                    hide_key: None,
                });
            }
            items.push(ResultItem {
                icon: IconKind::Play,
                icon_color: ACCENT_RED,
                title: "YouTube / Kick".to_string(),
                subtitle: "Type yt <query>, k <stream>, or kick <channel>".to_string(),
                hint: "yt / k".to_string(),
                bar_frac: None,
                action: Action::OpenUrl("https://www.youtube.com".to_string()),
                hide_key: None,
            });
            let next_startup = !self.startup_enabled;
            items.push(ResultItem {
                icon: IconKind::Power,
                icon_color: if self.startup_enabled {
                    ACCENT_GREEN
                } else {
                    ACCENT_SKY
                },
                title: format!(
                    "Start with Windows: {}",
                    if self.startup_enabled { "ON" } else { "OFF" }
                ),
                subtitle: "Toggle auto-start on system boot".to_string(),
                hint: "Toggle".to_string(),
                bar_frac: None,
                action: Action::SetStartup(next_startup),
                hide_key: None,
            });
            return items;
        }

        // 2) Live `ram` / `kill` mode
        if low == "ram" || low.starts_with("kill") {
            self.refresh_ram_if_needed();
            let filter = if low.starts_with("kill ") {
                low[5..].trim()
            } else {
                ""
            };
            let mut procs: Vec<(u32, String, u64)> = self
                .sys
                .processes()
                .iter()
                .map(|(pid, p)| (pid.as_u32(), p.name().to_string_lossy().to_string(), p.memory()))
                .filter(|(_, name, mem)| {
                    if *mem == 0 {
                        return false;
                    }
                    let nl = name.to_lowercase();
                    if matches!(
                        nl.as_str(),
                        "system" | "registry" | "idle" | "flow-rs.exe" | "flowrs.exe"
                    ) {
                        return false;
                    }
                    filter.is_empty() || nl.contains(filter)
                })
                .collect();
            procs.sort_by(|a, b| b.2.cmp(&a.2));
            let top_mem = procs.first().map(|p| p.2).unwrap_or(1).max(1) as f32;
            for (pid, name, mem) in procs.into_iter().take(5) {
                let mb = mem as f32 / (1024.0_f32 * 1024.0_f32);
                items.push(ResultItem {
                    icon: IconKind::Ram,
                    icon_color: if mb > 350.0_f32 {
                        ACCENT_RED
                    } else {
                        ACCENT_AMBER
                    },
                    title: name.clone(),
                    subtitle: format!("{:.0} MB RAM  •  PID {}", mb, pid),
                    hint: "End Task".to_string(),
                    bar_frac: Some((mem as f32 / top_mem).clamp(0.08_f32, 1.0_f32)),
                    action: Action::KillProc(pid, name),
                    hide_key: None,
                });
            }
            return items;
        }

        // 3) NotchRS sync: `todo ...`, `note ...`, `clip`
        if self.cfg.notch_sync_enabled {
            if let Some(rest) = low.strip_prefix("todo ").map(|_| q[5..].trim()) {
                if !rest.is_empty() {
                    items.push(ResultItem {
                        icon: IconKind::Check,
                        icon_color: ACCENT_GREEN,
                        title: format!("Add Todo: {}", rest),
                        subtitle: "Saves to NotchRS offline state.json".to_string(),
                        hint: "Save".to_string(),
                        bar_frac: None,
                        action: Action::AddNotchTodo(rest.to_string()),
                        hide_key: None,
                    });
                    items.push(ResultItem {
                        icon: IconKind::Clip,
                        icon_color: ACCENT_SKY,
                        title: format!("Save as Note: {}", rest),
                        subtitle: "Appends to NotchRS Notes".to_string(),
                        hint: "Save".to_string(),
                        bar_frac: None,
                        action: Action::AddNotchNote(rest.to_string()),
                        hide_key: None,
                    });
                }
            }
            if let Some(rest) = low.strip_prefix("note ").map(|_| q[5..].trim()) {
                if !rest.is_empty() {
                    items.push(ResultItem {
                        icon: IconKind::Clip,
                        icon_color: ACCENT_SKY,
                        title: format!("Save Note: {}", rest),
                        subtitle: "Appends to NotchRS Notes".to_string(),
                        hint: "Save".to_string(),
                        bar_frac: None,
                        action: Action::AddNotchNote(rest.to_string()),
                        hide_key: None,
                    });
                }
            }
            if low == "clip" || low.starts_with("clip ") {
                let clips = notch_sync::get_clipboard_items();
                if clips.is_empty() {
                    items.push(ResultItem {
                        icon: IconKind::Clip,
                        icon_color: TEXT_MUTED,
                        title: "No NotchRS clipboard items found".to_string(),
                        subtitle: "Copy text while NotchRS is running to sync".to_string(),
                        hint: String::new(),
                        bar_frac: None,
                        action: Action::CopyText(String::new()),
                        hide_key: None,
                    });
                } else {
                    for c in clips {
                        let secret = notch_sync::is_likely_secret(&c);
                        items.push(ResultItem {
                            icon: IconKind::Clip,
                            icon_color: if secret { ACCENT_AMBER } else { ACCENT_SKY },
                            title: notch_sync::mask_preview(&c),
                            subtitle: "From NotchRS clipboard history".to_string(),
                            hint: "Copy".to_string(),
                            bar_frac: None,
                            action: Action::CopyText(c),
                            hide_key: None,
                        });
                    }
                }
                return items;
            }
        }

        // 4) Startup toggle command
        if low.starts_with("startup") {
            let enable = if low.contains("off") {
                false
            } else if low.contains("on") {
                true
            } else {
                !self.startup_enabled
            };
            items.push(ResultItem {
                icon: IconKind::Power,
                icon_color: if enable { ACCENT_GREEN } else { ACCENT_RED },
                title: format!(
                    "Turn Start with Windows {}",
                    if enable { "ON" } else { "OFF" }
                ),
                subtitle: r"Updates HKCU\...\Run\FlowRS (no admin needed)".to_string(),
                hint: "Apply".to_string(),
                bar_frac: None,
                action: Action::SetStartup(enable),
                hide_key: None,
            });
            return items;
        }

        // 5) Smart offline calculator & unit conversion
        if let Some(res) = calc::eval(q) {
            items.push(ResultItem {
                icon: IconKind::Calc,
                icon_color: ACCENT_SKY,
                title: res.display,
                subtitle: res.subtitle,
                hint: "Copy".to_string(),
                bar_frac: None,
                action: Action::CopyText(res.raw),
                hide_key: None,
            });
        }

        // 6) Stream shortcuts
        if let Some(rest) = low.strip_prefix("yt ").map(|_| q[3..].trim()) {
            let encoded = url_encode(rest);
            items.push(ResultItem {
                icon: IconKind::Play,
                icon_color: ACCENT_RED,
                title: format!("YouTube: {}", rest),
                subtitle: "Jump straight to YouTube search results".to_string(),
                hint: "Open".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(format!(
                    "https://www.youtube.com/results?search_query={}",
                    encoded
                )),
                hide_key: None,
            });
        }
        if low == "k" || low == "kick" {
            items.push(ResultItem {
                icon: IconKind::Kick,
                icon_color: ACCENT_GREEN,
                title: "Search Kick streams".to_string(),
                subtitle: "Type k <game or streamer> to search Kick".to_string(),
                hint: "k ...".to_string(),
                bar_frac: None,
                action: Action::OpenUrl("https://kick.com".to_string()),
                hide_key: None,
            });
        }
        let kick_arg = if low.starts_with("kick ") {
            Some(q[5..].trim())
        } else if low.starts_with("k ") {
            Some(q[2..].trim())
        } else {
            None
        };
        if let Some(rest) = kick_arg {
            if !rest.is_empty() {
                let encoded = url_encode(rest);
                items.push(ResultItem {
                    icon: IconKind::Kick,
                    icon_color: ACCENT_GREEN,
                    title: format!("Search Kick: {}", rest),
                    subtitle: "Search livestreams & categories on Kick".to_string(),
                    hint: "Search".to_string(),
                    bar_frac: None,
                    action: Action::OpenUrl(format!("https://kick.com/search?query={}", encoded)),
                    hide_key: None,
                });
                let slug = rest.replace(' ', "");
                items.push(ResultItem {
                    icon: IconKind::Kick,
                    icon_color: ACCENT_GREEN,
                    title: format!("Kick Channel: {}", slug),
                    subtitle: format!("Open kick.com/{} directly", slug),
                    hint: "Watch".to_string(),
                    bar_frac: None,
                    action: Action::OpenUrl(format!("https://kick.com/{}", slug)),
                    hide_key: None,
                });
            }
        }

        // 6b) Text Snippets: `sn` or `sn <filter>`
        if low == "sn" || low.starts_with("sn ") {
            let filter = if low.len() > 3 { low[3..].trim() } else { "" };
            for (alias, label, kind) in [
                ("date", "Local Date (YYYY-MM-DD)", "date"),
                ("time", "Local Time (HH:MM:SS)", "time"),
                ("ts", "Unix Timestamp", "ts"),
            ] {
                if filter.is_empty() || alias.contains(filter) || label.to_lowercase().contains(filter) {
                    items.push(ResultItem {
                        icon: IconKind::Clip,
                        icon_color: ACCENT_GREEN,
                        title: format!("Snippet: {}", alias),
                        subtitle: label.to_string(),
                        hint: "Copy".to_string(),
                        bar_frac: None,
                        action: Action::CopyDynamic(kind),
                        hide_key: None,
                    });
                }
            }
            for sn in &self.cfg.snippets {
                if filter.is_empty()
                    || sn.alias.contains(filter)
                    || sn.label.to_lowercase().contains(filter)
                {
                    items.push(ResultItem {
                        icon: IconKind::Clip,
                        icon_color: ACCENT_SKY,
                        title: format!("Snippet: {}", sn.alias),
                        subtitle: sn.label.clone(),
                        hint: "Copy".to_string(),
                        bar_frac: None,
                        action: Action::CopyText(sn.text.clone()),
                        hide_key: None,
                    });
                }
            }
            return items;
        }

        // 6c) Winget quick-install: `wg <package>`
        if let Some(pkg) = low.strip_prefix("wg ").map(|_| q[3..].trim()) {
            if !pkg.is_empty() {
                items.push(ResultItem {
                    icon: IconKind::Sys,
                    icon_color: ACCENT_BLUE,
                    title: format!("Install \"{}\" via Winget", pkg),
                    subtitle: "Runs winget install in a terminal window".to_string(),
                    hint: "Install".to_string(),
                    bar_frac: None,
                    action: Action::WingetInstall(pkg.to_string()),
                    hide_key: None,
                });
            }
        }

        // 6d) Custom Quicklinks & Folder Aliases (`gh <q>`, `wiki <q>`, `dl`, `doc`, `desk`)
        let (first_word, rest_arg) = match q.split_once(' ') {
            Some((a, b)) => (a.to_lowercase(), b.trim()),
            None => (low.clone(), ""),
        };
        for ql in &self.cfg.quicklinks {
            if ql.alias == first_word {
                let is_search = ql.target.contains("%s") || ql.target.contains("{query}");
                let target = if is_search {
                    ql.target
                        .replace("%s", &url_encode(rest_arg))
                        .replace("{query}", &url_encode(rest_arg))
                } else {
                    platform::expand_env_path(&ql.target)
                };
                items.push(ResultItem {
                    icon: IconKind::Web,
                    icon_color: ACCENT_SKY,
                    title: if !rest_arg.is_empty() {
                        format!("{}: {}", ql.label, rest_arg)
                    } else {
                        ql.label.clone()
                    },
                    subtitle: format!("Quicklink ({})", ql.alias),
                    hint: "Open".to_string(),
                    bar_frac: None,
                    action: Action::OpenUrl(target),
                    hide_key: None,
                });
            }
        }

        // 7) Fuzzy Start Menu app matches (with hidden-app blacklist)
        let mut matched: Vec<(i32, &platform::IndexedApp)> = self
            .apps
            .iter()
            .filter_map(|app| {
                let nl = app.name.to_lowercase();
                if self.cfg.hidden_apps.contains(&nl) {
                    return None;
                }
                fuzzy_score(&low, &nl).map(|score| (score, app))
            })
            .collect();
        matched.sort_by_key(|(score, _)| -*score);
        for (_, app) in matched.into_iter().take(4) {
            items.push(ResultItem {
                icon: IconKind::App,
                icon_color: ACCENT_SKY,
                title: app.name.clone(),
                subtitle: "Application  •  Del to hide".to_string(),
                hint: "Open".to_string(),
                bar_frac: None,
                action: Action::LaunchApp(app.path.clone()),
                hide_key: Some(app.name.to_lowercase()),
            });
        }

        // 8) Built-in system commands
        for (kw, label, desc, cmd) in [
            ("calc", "Calculator", "Open Windows Calculator", "calc"),
            ("taskmgr", "Task Manager", "Open Task Manager", "taskmgr"),
            ("term", "Terminal", "Open Windows Terminal", "term"),
            ("explorer", "File Explorer", "Open File Explorer", "explorer"),
            ("settings", "Windows Settings", "Open system settings", "settings"),
            ("lock", "Lock PC", "Lock workstation immediately", "lock"),
            ("sleep", "Sleep", "Put laptop to sleep", "sleep"),
        ] {
            if kw.contains(&low) || label.to_lowercase().contains(&low) {
                items.push(ResultItem {
                    icon: IconKind::Sys,
                    icon_color: TEXT_SECONDARY,
                    title: label.to_string(),
                    subtitle: desc.to_string(),
                    hint: "Run".to_string(),
                    bar_frac: None,
                    action: Action::SysCmd(cmd),
                    hide_key: None,
                });
            }
        }
        if "quit".starts_with(&low) || "exit".starts_with(&low) {
            items.push(ResultItem {
                icon: IconKind::Quit,
                icon_color: ACCENT_RED,
                title: "Quit FlowRS".to_string(),
                subtitle: "Close launcher completely".to_string(),
                hint: "Exit".to_string(),
                bar_frac: None,
                action: Action::Quit,
                hide_key: None,
            });
        }

        // 9) Web fallback
        if q.starts_with("http://") || q.starts_with("https://") {
            items.push(ResultItem {
                icon: IconKind::Web,
                icon_color: ACCENT_SKY,
                title: q.to_string(),
                subtitle: "Open URL in browser".to_string(),
                hint: "Open".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(q.to_string()),
                hide_key: None,
            });
        } else if items.is_empty() || low.starts_with("g ") {
            let term = low.strip_prefix("g ").map(|_| q[2..].trim()).unwrap_or(q);
            items.push(ResultItem {
                icon: IconKind::Web,
                icon_color: ACCENT_SKY,
                title: format!("Search Google for \"{}\"", term),
                subtitle: "Open in default browser".to_string(),
                hint: "Search".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(format!(
                    "https://www.google.com/search?q={}",
                    url_encode(term)
                )),
                hide_key: None,
            });
        }

        items.truncate(5);
        items
    }

    fn execute(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::LaunchApp(path) => {
                platform::launch_path(&path);
                self.hide(ctx);
            }
            Action::CopyText(text) => {
                if !text.is_empty() {
                    if let Ok(mut cb) = Clipboard::new() {
                        let _ = cb.set_text(text);
                    }
                    self.set_status("Copied to clipboard");
                }
                self.hide(ctx);
            }
            Action::CopyDynamic(kind) => {
                let text = match kind {
                    "ts" => std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs().to_string())
                        .unwrap_or_default(),
                    other => platform::local_date_time(other),
                };
                if !text.is_empty() {
                    if let Ok(mut cb) = Clipboard::new() {
                        let _ = cb.set_text(text.clone());
                    }
                    self.set_status(format!("Copied {}", text));
                }
                self.hide(ctx);
            }
            Action::WingetInstall(pkg) => {
                platform::run_winget_install(&pkg);
                self.hide(ctx);
            }
            Action::OpenUrl(url) => {
                platform::open_target(&url);
                self.hide(ctx);
            }
            Action::SysCmd(cmd) => {
                platform::run_system_cmd(cmd);
                self.hide(ctx);
            }
            Action::KillProc(pid, name) => {
                if let Some(p) = self.sys.process(Pid::from_u32(pid)) {
                    let _ = p.kill();
                    self.set_status(format!("Closed {}", name));
                }
                self.last_ram_refresh = Instant::now() - Duration::from_secs(5);
            }
            Action::AddNotchTodo(text) => {
                if notch_sync::add_todo(&text) {
                    self.set_status("Saved to NotchRS Todos");
                } else {
                    self.set_status("Could not write NotchRS state.json");
                }
                self.query.clear();
            }
            Action::AddNotchNote(text) => {
                if notch_sync::add_note(&text) {
                    self.set_status("Saved to NotchRS Notes");
                } else {
                    self.set_status("Could not write NotchRS state.json");
                }
                self.query.clear();
            }
            Action::SetStartup(enable) => {
                if platform::set_startup_enabled(enable) {
                    self.startup_enabled = enable;
                    self.set_status(format!(
                        "Start with Windows: {}",
                        if enable { "ON" } else { "OFF" }
                    ));
                } else {
                    self.set_status("Failed to update startup setting");
                }
                self.query.clear();
            }
            Action::Quit => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn draw_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Header: back arrow + "Settings" + Done pill
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (back_r, back_resp) =
                        ui.allocate_exact_size(Vec2::new(28.0_f32, 28.0_f32), egui::Sense::click());
                    if back_resp.hovered() {
                        ui.painter().rect_filled(back_r, CornerRadius::same(8), PILL_BG);
                    }
                    draw_back_arrow(ui.painter(), back_r.center(), TEXT_PRIMARY);
                    if back_resp.clicked() {
                        self.view = View::Search;
                        self.focus_input = true;
                    }
                    ui.add_space(6.0_f32);
                    ui.label(
                        RichText::new("Settings")
                            .size(18.0_f32)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let done_btn = egui::Button::new(
                            RichText::new("Done")
                                .size(11.5_f32)
                                .strong()
                                .color(TEXT_PRIMARY),
                        )
                        .fill(PILL_BG)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(56.0_f32, 26.0_f32))
                        .stroke(Stroke::NONE);
                        if ui.add(done_btn).clicked() {
                            self.view = View::Search;
                            self.focus_input = true;
                        }
                    });
                });
            });

        draw_divider(ui, 16.0_f32);
        ui.add_space(10.0_f32);

        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(18, 0))
            .show(ui, |ui| {
                // Row 1: Global Hotkey segmented picker
                settings_row(ui, "Global Hotkey", |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(24, 29, 38))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(3, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0_f32;
                                for mode in [
                                    platform::HK_ALT_ENTER,
                                    platform::HK_ALT_SPACE,
                                    platform::HK_CTRL_SPACE,
                                ] {
                                    let active = self.cfg.hotkey_mode == mode;
                                    let b = egui::Button::new(
                                        RichText::new(platform::hotkey_label(mode))
                                            .size(11.0_f32)
                                            .strong()
                                            .color(if active {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    )
                                    .fill(if active {
                                        ACCENT_BLUE
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .corner_radius(CornerRadius::same(7))
                                    .min_size(Vec2::new(72.0_f32, 24.0_f32))
                                    .stroke(Stroke::NONE);
                                    if ui.add(b).clicked() {
                                        self.cfg.hotkey_mode = mode;
                                        self.hotkey_mode.store(mode, Ordering::SeqCst);
                                        config::save(&self.cfg);
                                        self.set_status(format!(
                                            "Hotkey set to {}",
                                            platform::hotkey_label(mode)
                                        ));
                                    }
                                }
                            });
                        });
                });

                ui.add_space(8.0_f32);
                // Row 2: Start with Windows toggle
                settings_row(ui, "Start with Windows", |ui| {
                    if draw_toggle(ui, self.startup_enabled, ACCENT_GREEN) {
                        let next = !self.startup_enabled;
                        if platform::set_startup_enabled(next) {
                            self.startup_enabled = next;
                            self.set_status(format!(
                                "Start with Windows: {}",
                                if next { "ON" } else { "OFF" }
                            ));
                        }
                    }
                });

                ui.add_space(8.0_f32);
                // Row 3: NotchRS Offline Sync toggle
                settings_row(ui, "NotchRS Offline Sync", |ui| {
                    if draw_toggle(ui, self.cfg.notch_sync_enabled, ACCENT_BLUE) {
                        self.cfg.notch_sync_enabled = !self.cfg.notch_sync_enabled;
                        config::save(&self.cfg);
                    }
                });

                ui.add_space(8.0_f32);
                // Row 4: Maintenance buttons
                settings_row(ui, "Maintenance", |ui| {
                    ui.horizontal(|ui| {
                        let reidx = egui::Button::new(
                            RichText::new("Re-index Apps")
                                .size(11.0_f32)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(PILL_BG)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(92.0_f32, 28.0_f32))
                        .stroke(Stroke::NONE);
                        if ui.add(reidx).clicked() {
                            self.apps = platform::index_start_menu_apps();
                            self.set_status(format!("Indexed {} apps", self.apps.len()));
                        }

                        let quit = egui::Button::new(
                            RichText::new("Quit FlowRS")
                                .size(11.0_f32)
                                .color(ACCENT_RED),
                        )
                        .fill(PILL_BG)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(82.0_f32, 28.0_f32))
                        .stroke(Stroke::NONE);
                        if ui.add(quit).clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    });
                });

                ui.add_space(8.0_f32);
                // Row 5: Quicklinks/Snippets JSON + Hidden Apps restore
                settings_row(ui, "Quicklinks & Snippets", |ui| {
                    ui.horizontal(|ui| {
                        let hidden_n = self.cfg.hidden_apps.len();
                        let restore = egui::Button::new(
                            RichText::new(format!("Restore ({})", hidden_n))
                                .size(11.0_f32)
                                .color(if hidden_n > 0 { TEXT_PRIMARY } else { TEXT_MUTED }),
                        )
                        .fill(PILL_BG)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(82.0_f32, 28.0_f32))
                        .stroke(Stroke::NONE);
                        if ui.add(restore).clicked() && hidden_n > 0 {
                            self.cfg.hidden_apps.clear();
                            config::save(&self.cfg);
                            self.set_status("Hidden apps restored");
                        }

                        let edit_cfg = egui::Button::new(
                            RichText::new("Edit JSON")
                                .size(11.0_f32)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(PILL_BG)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(76.0_f32, 28.0_f32))
                        .stroke(Stroke::NONE);
                        if ui.add(edit_cfg).clicked() {
                            config::save(&self.cfg);
                            if let Some(p) = config::config_path() {
                                platform::edit_file_in_notepad(&p);
                                self.set_status("Opened config.json in Notepad");
                            }
                        }
                    });
                });
            });

        ui.add_space(14.0_f32);
        draw_divider(ui, 16.0_f32);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(18, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let info = if !self.status_msg.is_empty() {
                        self.status_msg.clone()
                    } else {
                        "Saved locally  •  0% CPU Sleep  •  FlowRS v0.3.6".to_string()
                    };
                    ui.label(RichText::new(info).size(10.8_f32).color(TEXT_MUTED));
                });
            });
    }
}

impl eframe::App for FlowApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [
            27.0_f32 / 255.0_f32,
            32.0_f32 / 255.0_f32,
            41.0_f32 / 255.0_f32,
            1.0_f32,
        ]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.corners_applied {
            self.corners_applied = true;
            let _ = platform::cache_own_hwnd("FlowRS");
            platform::apply_rounded_corners("FlowRS");
        }
        if !self.hotkey_started {
            self.hotkey_started = true;
            platform::spawn_global_hotkey(
                ctx.clone(),
                self.hotkey_action.clone(),
                self.hotkey_mode.clone(),
            );
        }

        match self.hotkey_action.swap(0, Ordering::SeqCst) {
            1 => self.show(ctx),
            2 => {
                self.visible = false;
                self.view = View::Search;
                self.query.clear();
                self.selected = 0;
            }
            _ => {}
        }

        // Hard OS sleep when hidden: prevents eframe/glutin + AMD OpenGL driver
        // from busy-spinning a full CPU core (12.5%) when SW_HIDE disables vsync.
        if !self.visible {
            self.last_hover_pos = None;
            std::thread::sleep(Duration::from_millis(60));
            return;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.view == View::Settings {
                self.view = View::Search;
                self.focus_input = true;
            } else {
                self.hide(ctx);
            }
            return;
        }

        if let Some(until) = self.status_until {
            if Instant::now() >= until {
                self.status_msg.clear();
                self.status_until = None;
            }
        }

        let results = if self.view == View::Search {
            self.build_results()
        } else {
            Vec::new()
        };
        if !results.is_empty() && self.selected >= results.len() {
            self.selected = results.len() - 1;
        }

        let mut pending_action: Option<Action> = None;
        if self.view == View::Search {
            if ctx.input(|i| i.key_pressed(Key::ArrowDown)) && !results.is_empty() {
                self.selected = (self.selected + 1) % results.len();
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowUp)) && !results.is_empty() {
                self.selected = if self.selected == 0 {
                    results.len() - 1
                } else {
                    self.selected - 1
                };
            }
            let enter_allowed = self
                .ignore_enter_until
                .map(|t| Instant::now() >= t)
                .unwrap_or(true);
            if ctx.input(|i| i.key_pressed(Key::Delete)) {
                if let Some(item) = results.get(self.selected) {
                    if let Some(key) = item.hide_key.clone() {
                        if !self.cfg.hidden_apps.contains(&key) {
                            self.cfg.hidden_apps.push(key);
                            config::save(&self.cfg);
                            self.set_status(format!("Hidden \"{}\" (restore in Settings)", item.title));
                        }
                    }
                }
            }
            if enter_allowed && ctx.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.alt) {
                if let Some(item) = results.get(self.selected) {
                    pending_action = Some(item.action.clone());
                }
            }
        }

        // Exact DPI-centered sizing
        let win_h = if self.view == View::Settings {
            SETTINGS_H
        } else {
            let rows_h = (results.len() as f32) * ROW_H;
            (HEADER_H + rows_h + FOOTER_H + 18.0_f32).clamp(160.0_f32, 378.0_f32)
        };
        let desired = Vec2::new(WIN_W, win_h);
        if (desired - self.last_win_size).length() > 0.5_f32 {
            self.last_win_size = desired;
            let ppp = ctx.pixels_per_point().max(1.0_f32);
            let sw = self.screen_w / ppp;
            let sh = self.screen_h / ppp;
            let x = ((sw - WIN_W) * 0.5_f32).max(0.0_f32).round();
            let y = ((sh - win_h) * 0.34_f32).max(40.0_f32).round();
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y)));
            platform::apply_rounded_corners("FlowRS");
        }

        let frame = egui::Frame::NONE
            .fill(SHELL_BG)
            .corner_radius(CornerRadius::same(14))
            .stroke(Stroke::new(1.0_f32, OUTER_SEAM));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if self.view == View::Settings {
                self.draw_settings(ui, ctx);
                return;
            }

            // 1) Fluent Search Header: vector magnifying glass + input + hotkey pill + Settings gear
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(18, 13))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (mag_r, _) =
                            ui.allocate_exact_size(Vec2::new(24.0_f32, 24.0_f32), egui::Sense::hover());
                        draw_search_icon(ui.painter(), mag_r.center(), TEXT_SECONDARY);
                        ui.add_space(6.0_f32);

                        let edit = egui::TextEdit::singleline(&mut self.query)
                            .desired_width((ui.available_width() - 122.0_f32).max(120.0_f32))
                            .frame(false)
                            .font(egui::FontId::proportional(19.0_f32))
                            .hint_text(
                                RichText::new("Search apps, sn, wg, gh, dl, #hex, ram...")
                                    .color(TEXT_MUTED),
                            );
                        let resp = ui.add(edit);
                        if self.focus_input {
                            resp.request_focus();
                            self.focus_input = false;
                        }
                        if resp.changed() {
                            self.selected = 0;
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Gear Settings button
                            let (gear_r, gear_resp) = ui.allocate_exact_size(
                                Vec2::new(28.0_f32, 28.0_f32),
                                egui::Sense::click(),
                            );
                            if gear_resp.hovered() {
                                ui.painter().rect_filled(gear_r, CornerRadius::same(8), PILL_BG);
                            }
                            draw_gear_icon(
                                ui.painter(),
                                gear_r.center(),
                                if gear_resp.hovered() {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                },
                            );
                            if gear_resp.clicked() {
                                self.view = View::Settings;
                            }

                            ui.add_space(6.0_f32);
                            // Hotkey indicator pill
                            egui::Frame::NONE
                                .fill(PILL_BG)
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(platform::hotkey_label(self.cfg.hotkey_mode))
                                            .size(10.2_f32)
                                            .color(TEXT_SECONDARY),
                                    );
                                });
                        });
                    });
                });

            draw_divider(ui, 16.0_f32);
            ui.add_space(6.0_f32);

            // 2) Fluent result rows with NotchRS-style cosine-bell hover wave
            let hover_pos = ctx.input(|i| i.pointer.hover_pos());
            let mut any_hover = false;

            for (idx, item) in results.iter().enumerate() {
                let is_sel = idx == self.selected;
                let (slot_r, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width() - 24.0_f32, ROW_H - 4.0_f32),
                    egui::Sense::click(),
                );
                let row_rect = slot_r.translate(Vec2::new(12.0_f32, 0.0_f32));
                if resp.hovered() {
                    self.selected = idx;
                }
                if resp.clicked() {
                    pending_action = Some(item.action.clone());
                }

                // Smooth cosine-bell hover proximity wave (NotchRS style)
                let prox = hover_pos
                    .filter(|p| {
                        p.x >= row_rect.left() - 8.0_f32 && p.x <= row_rect.right() + 8.0_f32
                    })
                    .map(|p| {
                        let dist = (p.y - row_rect.center().y).abs();
                        let radius = 64.0_f32;
                        if dist < radius {
                            0.5_f32
                                * (1.0_f32 + (std::f32::consts::PI * dist / radius).cos())
                        } else {
                            0.0_f32
                        }
                    })
                    .unwrap_or(0.0_f32);
                if prox > 0.01_f32 {
                    any_hover = true;
                }

                // Tonal fill (zero harsh wireframe outlines)
                if is_sel {
                    ui.painter().rect_filled(row_rect, CornerRadius::same(10), ROW_ACTIVE_BG);
                    // Flow Launcher's signature slim 3px rounded sky-blue vertical accent bar
                    let bar_h = (22.0_f32 + prox * 6.0_f32).min(row_rect.height() - 12.0_f32);
                    let accent = Rect::from_center_size(
                        Pos2::new(row_rect.left() + 4.5_f32, row_rect.center().y),
                        Vec2::new(3.5_f32, bar_h),
                    );
                    ui.painter().rect_filled(accent, CornerRadius::same(2), ACCENT_SKY);
                } else if prox > 0.15_f32 {
                    ui.painter().rect_filled(row_rect, CornerRadius::same(10), ROW_HOVER_BG);
                }

                // Vector icon badge with subtle hover magnification lift
                let icon_size = 24.0_f32 + prox * 4.0_f32;
                let lift_y = -prox * 1.6_f32;
                let icon_center = Pos2::new(row_rect.left() + 30.0_f32, row_rect.center().y + lift_y);
                draw_result_icon(ui.painter(), icon_center, icon_size, item.icon, item.icon_color);

                // Title & subtitle
                ui.painter().text(
                    Pos2::new(row_rect.left() + 56.0_f32, row_rect.center().y - 7.5_f32 + lift_y * 0.4_f32),
                    egui::Align2::LEFT_CENTER,
                    &item.title,
                    egui::FontId::proportional(13.8_f32),
                    TEXT_PRIMARY,
                );
                ui.painter().text(
                    Pos2::new(row_rect.left() + 56.0_f32, row_rect.center().y + 9.0_f32 + lift_y * 0.4_f32),
                    egui::Align2::LEFT_CENTER,
                    &item.subtitle,
                    egui::FontId::proportional(10.8_f32),
                    TEXT_SECONDARY,
                );

                // Optional sleek rounded RAM progress bar
                if let Some(frac) = item.bar_frac {
                    let bar_bg = Rect::from_center_size(
                        Pos2::new(row_rect.right() - 120.0_f32, row_rect.center().y),
                        Vec2::new(84.0_f32, 6.0_f32),
                    );
                    ui.painter().rect_filled(
                        bar_bg,
                        CornerRadius::same(3),
                        Color32::from_rgb(46, 56, 74),
                    );
                    let bar_fg = Rect::from_min_size(
                        bar_bg.min,
                        Vec2::new(bar_bg.width() * frac, bar_bg.height()),
                    );
                    ui.painter()
                        .rect_filled(bar_fg, CornerRadius::same(3), item.icon_color);
                }

                // Right keycap hint (pure ASCII text — zero missing □ boxes)
                if !item.hint.is_empty() {
                    let label = if is_sel { "Enter" } else { item.hint.as_str() };
                    let w = (label.len() as f32 * 6.5_f32 + 16.0_f32).max(40.0_f32);
                    let pill = Rect::from_center_size(
                        Pos2::new(row_rect.right() - 14.0_f32 - w * 0.5_f32, row_rect.center().y),
                        Vec2::new(w, 22.0_f32),
                    );
                    ui.painter().rect_filled(
                        pill,
                        CornerRadius::same(6),
                        if is_sel {
                            Color32::from_rgb(48, 62, 86)
                        } else {
                            Color32::from_rgb(35, 43, 56)
                        },
                    );
                    ui.painter().text(
                        pill.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(10.0_f32),
                        if is_sel { TEXT_PRIMARY } else { TEXT_MUTED },
                    );
                }
                ui.add_space(4.0_f32);
            }

            // 3) Clean Fluent footer strip
            ui.add_space(2.0_f32);
            draw_divider(ui, 16.0_f32);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(18, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let left_txt = if !self.status_msg.is_empty() {
                            self.status_msg.clone()
                        } else {
                            format!(
                                "RAM {:.0}%  •  Offline Rust  •  Startup {}",
                                self.ram_used_pct,
                                if self.startup_enabled { "ON" } else { "OFF" }
                            )
                        };
                        ui.label(RichText::new(left_txt).size(10.6_f32).color(TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for k in ["Esc", "Enter", "Up/Down"] {
                                egui::Frame::NONE
                                    .fill(PILL_BG)
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(k).size(9.8_f32).color(TEXT_SECONDARY),
                                        );
                                    });
                            }
                        });
                    });
                });

            // Only repaint the hover wave when the pointer actually moves (0% CPU when resting)
            if any_hover && hover_pos != self.last_hover_pos {
                ctx.request_repaint();
            }
            self.last_hover_pos = hover_pos;
        });

        if let Some(action) = pending_action {
            self.execute(action, ctx);
        }

        // Sleep completely when idle; only wake for live RAM view or status toast expiry
        let qtrim = self.query.trim();
        if qtrim == "ram" || qtrim.starts_with("kill") {
            ctx.request_repaint_after(Duration::from_millis(1500));
        } else if let Some(until) = self.status_until {
            let rem = until.saturating_duration_since(Instant::now());
            if !rem.is_zero() {
                ctx.request_repaint_after(rem);
            }
        }
    }
}

fn draw_divider(ui: &mut egui::Ui, pad_x: f32) {
    let div = Rect::from_min_size(
        Pos2::new(ui.max_rect().left() + pad_x, ui.cursor().top()),
        Vec2::new((ui.available_width() - pad_x * 2.0_f32).max(20.0_f32), 1.0_f32),
    );
    ui.painter().rect_filled(div, CornerRadius::same(0), DIVIDER);
}

fn settings_row(ui: &mut egui::Ui, title: &str, right: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(CARD_BG)
        .corner_radius(CornerRadius::same(11))
        .inner_margin(egui::Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(13.0_f32).color(TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
            });
        });
}

fn draw_toggle(ui: &mut egui::Ui, on: bool, active_color: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0_f32, 22.0_f32), egui::Sense::click());
    let bg = if on {
        active_color
    } else {
        Color32::from_rgb(54, 64, 82)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
    let knob_x = if on {
        rect.right() - 11.0_f32
    } else {
        rect.left() + 11.0_f32
    };
    ui.painter()
        .circle_filled(Pos2::new(knob_x, rect.center().y), 8.5_f32, Color32::WHITE);
    resp.clicked()
}

fn draw_search_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    let ring = Pos2::new(c.x - 2.0_f32, c.y - 2.0_f32);
    p.circle_stroke(ring, 6.8_f32, Stroke::new(1.8_f32, color));
    p.line_segment(
        [
            Pos2::new(ring.x + 5.0_f32, ring.y + 5.0_f32),
            Pos2::new(ring.x + 9.5_f32, ring.y + 9.5_f32),
        ],
        Stroke::new(2.0_f32, color),
    );
}

fn draw_gear_icon(p: &egui::Painter, c: Pos2, color: Color32) {
    p.circle_stroke(c, 5.2_f32, Stroke::new(1.7_f32, color));
    p.circle_stroke(c, 2.0_f32, Stroke::new(1.4_f32, color));
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
        let dir = Vec2::new(ang.cos(), ang.sin());
        p.line_segment(
            [c + dir * 5.6_f32, c + dir * 8.2_f32],
            Stroke::new(1.9_f32, color),
        );
    }
}

fn draw_back_arrow(p: &egui::Painter, c: Pos2, color: Color32) {
    p.line_segment(
        [Pos2::new(c.x + 6.0_f32, c.y), Pos2::new(c.x - 5.0_f32, c.y)],
        Stroke::new(1.9_f32, color),
    );
    p.line_segment(
        [Pos2::new(c.x - 5.0_f32, c.y), Pos2::new(c.x - 0.5_f32, c.y - 4.8_f32)],
        Stroke::new(1.9_f32, color),
    );
    p.line_segment(
        [Pos2::new(c.x - 5.0_f32, c.y), Pos2::new(c.x - 0.5_f32, c.y + 4.8_f32)],
        Stroke::new(1.9_f32, color),
    );
}

fn draw_result_icon(p: &egui::Painter, c: Pos2, size: f32, kind: IconKind, color: Color32) {
    let r = size * 0.5_f32;
    let badge = Rect::from_center_size(c, Vec2::new(size, size));
    match kind {
        IconKind::Ram => {
            p.rect_stroke(
                badge.shrink(4.0_f32),
                CornerRadius::same(3),
                Stroke::new(1.6_f32, color),
                StrokeKind::Inside,
            );
            p.rect_filled(badge.shrink(7.5_f32), CornerRadius::same(2), color);
            for off in [-4.0_f32, 0.0_f32, 4.0_f32] {
                p.line_segment(
                    [Pos2::new(c.x + off, badge.top() + 1.0_f32), Pos2::new(c.x + off, badge.top() + 4.0_f32)],
                    Stroke::new(1.4_f32, color),
                );
                p.line_segment(
                    [Pos2::new(c.x + off, badge.bottom() - 4.0_f32), Pos2::new(c.x + off, badge.bottom() - 1.0_f32)],
                    Stroke::new(1.4_f32, color),
                );
            }
        }
        IconKind::Check => {
            p.circle_filled(c, r * 0.85_f32, color);
            p.line_segment(
                [Pos2::new(c.x - 4.5_f32, c.y + 0.2_f32), Pos2::new(c.x - 1.2_f32, c.y + 3.5_f32)],
                Stroke::new(2.0_f32, Color32::from_rgb(16, 24, 20)),
            );
            p.line_segment(
                [Pos2::new(c.x - 1.2_f32, c.y + 3.5_f32), Pos2::new(c.x + 5.0_f32, c.y - 3.2_f32)],
                Stroke::new(2.0_f32, Color32::from_rgb(16, 24, 20)),
            );
        }
        IconKind::Play => {
            let play_bg = Rect::from_center_size(c, Vec2::new(size, size * 0.72_f32));
            p.rect_filled(play_bg, CornerRadius::same(5), color);
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 2.8_f32, c.y - 4.2_f32),
                    Pos2::new(c.x - 2.8_f32, c.y + 4.2_f32),
                    Pos2::new(c.x + 4.2_f32, c.y),
                ],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        IconKind::Power => {
            p.circle_stroke(Pos2::new(c.x, c.y + 1.0_f32), r * 0.65_f32, Stroke::new(1.8_f32, color));
            p.line_segment(
                [Pos2::new(c.x, c.y - r * 0.82_f32), Pos2::new(c.x, c.y + 0.5_f32)],
                Stroke::new(2.0_f32, color),
            );
        }
        IconKind::Calc => {
            p.rect_filled(badge, CornerRadius::same(6), color);
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "=",
                egui::FontId::proportional(14.0_f32),
                Color32::from_rgb(16, 22, 32),
            );
        }
        IconKind::Kick => {
            p.rect_filled(badge, CornerRadius::same(6), color);
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "K",
                egui::FontId::proportional(13.0_f32),
                Color32::from_rgb(12, 24, 18),
            );
        }
        IconKind::Web => {
            p.circle_stroke(c, r * 0.78_f32, Stroke::new(1.7_f32, color));
            p.line_segment(
                [Pos2::new(c.x - r * 0.75_f32, c.y), Pos2::new(c.x + r * 0.75_f32, c.y)],
                Stroke::new(1.3_f32, color),
            );
            p.line_segment(
                [Pos2::new(c.x, c.y - r * 0.75_f32), Pos2::new(c.x, c.y + r * 0.75_f32)],
                Stroke::new(1.3_f32, color),
            );
        }
        IconKind::Clip => {
            p.rect_stroke(
                badge.shrink(3.5_f32),
                CornerRadius::same(4),
                Stroke::new(1.6_f32, color),
                StrokeKind::Inside,
            );
            p.line_segment(
                [Pos2::new(c.x - 4.0_f32, c.y - 1.5_f32), Pos2::new(c.x + 4.0_f32, c.y - 1.5_f32)],
                Stroke::new(1.4_f32, color),
            );
            p.line_segment(
                [Pos2::new(c.x - 4.0_f32, c.y + 2.5_f32), Pos2::new(c.x + 2.0_f32, c.y + 2.5_f32)],
                Stroke::new(1.4_f32, color),
            );
        }
        IconKind::App => {
            p.rect_filled(badge.shrink(1.0_f32), CornerRadius::same(7), color);
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "A",
                egui::FontId::proportional(12.0_f32),
                Color32::from_rgb(16, 22, 32),
            );
        }
        IconKind::Sys => {
            p.rect_filled(badge.shrink(1.5_f32), CornerRadius::same(6), Color32::from_rgb(48, 58, 76));
            p.circle_stroke(c, 4.2_f32, Stroke::new(1.6_f32, color));
        }
        IconKind::Quit => {
            p.rect_filled(badge.shrink(1.5_f32), CornerRadius::same(6), color);
            p.line_segment(
                [Pos2::new(c.x - 4.0_f32, c.y - 4.0_f32), Pos2::new(c.x + 4.0_f32, c.y + 4.0_f32)],
                Stroke::new(1.9_f32, Color32::WHITE),
            );
            p.line_segment(
                [Pos2::new(c.x + 4.0_f32, c.y - 4.0_f32), Pos2::new(c.x - 4.0_f32, c.y + 4.0_f32)],
                Stroke::new(1.9_f32, Color32::WHITE),
            );
        }
    }
}

fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    if query.is_empty() {
        return None;
    }
    if candidate == query {
        return Some(1000);
    }
    if candidate.starts_with(query) {
        return Some(800 - (candidate.len() as i32 - query.len() as i32));
    }
    if let Some(pos) = candidate.find(query) {
        return Some(600 - pos as i32 * 2);
    }
    // Subsequence fuzzy match (e.g. "vsc" -> "visual studio code")
    let mut qi = query.chars().peekable();
    let mut score = 0i32;
    let mut prev_match = false;
    let mut prev_ch = ' ';
    for ch in candidate.chars() {
        if let Some(&qc) = qi.peek() {
            if ch == qc {
                score += if prev_match { 25 } else { 10 };
                if prev_ch == ' ' || prev_ch == '-' || prev_ch == '_' {
                    score += 18;
                }
                prev_match = true;
                qi.next();
            } else {
                prev_match = false;
            }
        }
        prev_ch = ch;
    }
    if qi.peek().is_none() {
        Some(score.max(1) - candidate.len() as i32)
    } else {
        None
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FlowRS")
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_transparent(false)
            .with_inner_size([WIN_W, 286.0_f32]),
        ..Default::default()
    };

    eframe::run_native(
        "FlowRS",
        options,
        Box::new(|cc| Ok(Box::new(FlowApp::new(cc)))),
    )
}
