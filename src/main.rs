#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calc;
mod notch_sync;
mod platform;

use arboard::Clipboard;
use eframe::egui::{
    self, Color32, CornerRadius, Key, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2,
    ViewportCommand,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, RefreshKind, System};

// Minimal Spotlight Glass palette (solid opaque shell avoids AMD Vega OpenGL artifacts)
const SHELL_BG: Color32 = Color32::from_rgb(22, 28, 39);
const OUTER_SEAM: Color32 = Color32::from_rgb(56, 70, 94);
const ROW_ACTIVE_BG: Color32 = Color32::from_rgb(38, 62, 98);
const ROW_ACTIVE_STROKE: Color32 = Color32::from_rgb(88, 156, 238);
const BADGE_BG: Color32 = Color32::from_rgb(34, 43, 59);
const ACCENT_BLUE: Color32 = Color32::from_rgb(96, 178, 250);
const ACCENT_GREEN: Color32 = Color32::from_rgb(86, 211, 155);
const ACCENT_RED: Color32 = Color32::from_rgb(240, 108, 125);
const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 198, 92);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 247, 252);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(176, 190, 212);
const TEXT_MUTED: Color32 = Color32::from_rgb(130, 146, 172);

const WIN_W: f32 = 590.0_f32;
const HEADER_H: f32 = 56.0_f32;
const ROW_H: f32 = 42.0_f32;
const FOOTER_H: f32 = 34.0_f32;

#[derive(Clone)]
enum Action {
    LaunchApp(std::path::PathBuf),
    CopyText(String),
    OpenUrl(String),
    SysCmd(&'static str),
    KillProc(u32, String),
    AddNotchTodo(String),
    AddNotchNote(String),
    SetStartup(bool),
    Quit,
}

#[derive(Clone)]
struct ResultItem {
    badge: String,
    badge_color: Color32,
    title: String,
    subtitle: String,
    hint: String,
    bar_frac: Option<f32>,
    action: Action,
}

struct FlowApp {
    query: String,
    selected: usize,
    visible: bool,
    status_msg: String,
    status_until: Option<Instant>,
    startup_enabled: bool,
    focus_input: bool,

    apps: Vec<platform::IndexedApp>,
    sys: System,
    last_ram_refresh: Instant,
    ram_used_pct: f32,

    screen_w: f32,
    screen_h: f32,
    last_win_size: Vec2,

    hotkey_flag: Arc<AtomicBool>,
    hotkey_started: bool,
}

impl FlowApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = SHELL_BG;
        visuals.window_fill = SHELL_BG;
        visuals.override_text_color = Some(TEXT_PRIMARY);
        cc.egui_ctx.set_visuals(visuals);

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

        Self {
            query: String::new(),
            selected: 0,
            visible: true,
            status_msg: String::new(),
            status_until: None,
            startup_enabled: platform::is_startup_enabled(),
            focus_input: true,

            apps: platform::index_start_menu_apps(),
            sys,
            last_ram_refresh: Instant::now() - Duration::from_secs(5),
            ram_used_pct,

            screen_w,
            screen_h,
            last_win_size: Vec2::ZERO,

            hotkey_flag: Arc::new(AtomicBool::new(false)),
            hotkey_started: false,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_until = Some(Instant::now() + Duration::from_secs(2));
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.visible = false;
        self.query.clear();
        self.selected = 0;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn show(&mut self, ctx: &egui::Context) {
        self.visible = true;
        self.focus_input = true;
        self.selected = 0;
        self.last_win_size = Vec2::ZERO;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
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

        // 1) Empty query — quick overview
        if q.is_empty() {
            items.push(ResultItem {
                badge: "RAM".to_string(),
                badge_color: ACCENT_AMBER,
                title: format!("RAM Relief ({:.0}% used)", self.ram_used_pct),
                subtitle: "Type `ram` to view & close top memory-using apps".to_string(),
                hint: "ram".to_string(),
                bar_frac: Some((self.ram_used_pct / 100.0_f32).clamp(0.0_f32, 1.0_f32)),
                action: Action::SysCmd("taskmgr"),
            });
            items.push(ResultItem {
                badge: "TODO".to_string(),
                badge_color: ACCENT_GREEN,
                title: "Quick-add to NotchRS".to_string(),
                subtitle: "Type `todo <task>` or `note <text>` to sync offline".to_string(),
                hint: "todo".to_string(),
                bar_frac: None,
                action: Action::SysCmd("settings"),
            });
            items.push(ResultItem {
                badge: "YT".to_string(),
                badge_color: ACCENT_RED,
                title: "Jump to YouTube or Kick".to_string(),
                subtitle: "Type `yt <query>` or `kick <channel>`".to_string(),
                hint: "yt".to_string(),
                bar_frac: None,
                action: Action::OpenUrl("https://www.youtube.com".to_string()),
            });
            let next_startup = !self.startup_enabled;
            items.push(ResultItem {
                badge: "BOOT".to_string(),
                badge_color: if self.startup_enabled {
                    ACCENT_GREEN
                } else {
                    ACCENT_BLUE
                },
                title: format!(
                    "Start with Windows: {}",
                    if self.startup_enabled { "ON" } else { "OFF" }
                ),
                subtitle: "Press Enter to toggle auto-start on boot".to_string(),
                hint: "Toggle".to_string(),
                bar_frac: None,
                action: Action::SetStartup(next_startup),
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
                    if matches!(nl.as_str(), "system" | "registry" | "idle" | "flow-rs.exe" | "flowrs.exe") {
                        return false;
                    }
                    filter.is_empty() || nl.contains(filter)
                })
                .collect();
            procs.sort_by(|a, b| b.2.cmp(&a.2));
            let top_mem = procs.first().map(|p| p.2).unwrap_or(1).max(1) as f32;
            for (pid, name, mem) in procs.into_iter().take(6) {
                let mb = mem as f32 / (1024.0_f32 * 1024.0_f32);
                items.push(ResultItem {
                    badge: "APP".to_string(),
                    badge_color: if mb > 350.0_f32 {
                        ACCENT_RED
                    } else {
                        ACCENT_AMBER
                    },
                    title: name.clone(),
                    subtitle: format!("{:.0} MB RAM  •  PID {}", mb, pid),
                    hint: "End Task".to_string(),
                    bar_frac: Some((mem as f32 / top_mem).clamp(0.08_f32, 1.0_f32)),
                    action: Action::KillProc(pid, name),
                });
            }
            return items;
        }

        // 3) NotchRS sync: `todo ...`, `note ...`, `clip`
        if let Some(rest) = low.strip_prefix("todo ").map(|_| q[5..].trim()) {
            if !rest.is_empty() {
                items.push(ResultItem {
                    badge: "TODO".to_string(),
                    badge_color: ACCENT_GREEN,
                    title: format!("Add Todo: {}", rest),
                    subtitle: "Saves directly to NotchRS offline state.json".to_string(),
                    hint: "Save".to_string(),
                    bar_frac: None,
                    action: Action::AddNotchTodo(rest.to_string()),
                });
                items.push(ResultItem {
                    badge: "NOTE".to_string(),
                    badge_color: ACCENT_BLUE,
                    title: format!("Save as Note: {}", rest),
                    subtitle: "Appends to your NotchRS Notes tab".to_string(),
                    hint: "Save".to_string(),
                    bar_frac: None,
                    action: Action::AddNotchNote(rest.to_string()),
                });
            }
        }
        if let Some(rest) = low.strip_prefix("note ").map(|_| q[5..].trim()) {
            if !rest.is_empty() {
                items.push(ResultItem {
                    badge: "NOTE".to_string(),
                    badge_color: ACCENT_BLUE,
                    title: format!("Save Note: {}", rest),
                    subtitle: "Appends directly to NotchRS Notes".to_string(),
                    hint: "Save".to_string(),
                    bar_frac: None,
                    action: Action::AddNotchNote(rest.to_string()),
                });
            }
        }
        if low == "clip" || low.starts_with("clip ") {
            let clips = notch_sync::get_clipboard_items();
            if clips.is_empty() {
                items.push(ResultItem {
                    badge: "CLIP".to_string(),
                    badge_color: TEXT_MUTED,
                    title: "No NotchRS clipboard items found".to_string(),
                    subtitle: "Copy text while NotchRS is running to sync".to_string(),
                    hint: String::new(),
                    bar_frac: None,
                    action: Action::CopyText(String::new()),
                });
            } else {
                for c in clips {
                    items.push(ResultItem {
                        badge: if notch_sync::is_likely_secret(&c) {
                            "OTP".to_string()
                        } else {
                            "CLIP".to_string()
                        },
                        badge_color: if notch_sync::is_likely_secret(&c) {
                            ACCENT_AMBER
                        } else {
                            ACCENT_BLUE
                        },
                        title: notch_sync::mask_preview(&c),
                        subtitle: "From NotchRS clipboard history".to_string(),
                        hint: "Copy".to_string(),
                        bar_frac: None,
                        action: Action::CopyText(c),
                    });
                }
            }
            return items;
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
                badge: "BOOT".to_string(),
                badge_color: if enable { ACCENT_GREEN } else { ACCENT_RED },
                title: format!(
                    "Turn Start with Windows {}",
                    if enable { "ON" } else { "OFF" }
                ),
                subtitle: r"Updates HKCU\...\Run\FlowRS (no admin needed)".to_string(),
                hint: "Apply".to_string(),
                bar_frac: None,
                action: Action::SetStartup(enable),
            });
            return items;
        }

        // 5) Smart offline calculator & unit conversion
        if let Some(res) = calc::eval(q) {
            items.push(ResultItem {
                badge: "=".to_string(),
                badge_color: ACCENT_BLUE,
                title: res.display,
                subtitle: res.subtitle,
                hint: "Copy".to_string(),
                bar_frac: None,
                action: Action::CopyText(res.raw),
            });
        }

        // 6) Stream shortcuts: `yt <query>`, `kick <channel>`, `g <query>`
        if let Some(rest) = low.strip_prefix("yt ").map(|_| q[3..].trim()) {
            let encoded = url_encode(rest);
            items.push(ResultItem {
                badge: "YT".to_string(),
                badge_color: ACCENT_RED,
                title: format!("YouTube: {}", rest),
                subtitle: "Jump straight to YouTube search results".to_string(),
                hint: "Open".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(format!(
                    "https://www.youtube.com/results?search_query={}",
                    encoded
                )),
            });
        }
        if let Some(rest) = low.strip_prefix("kick ").map(|_| q[5..].trim()) {
            let slug = rest.replace(' ', "");
            items.push(ResultItem {
                badge: "KICK".to_string(),
                badge_color: ACCENT_GREEN,
                title: format!("Kick: {}", slug),
                subtitle: format!("Open kick.com/{}", slug),
                hint: "Watch".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(format!("https://kick.com/{}", slug)),
            });
        }

        // 7) Fuzzy Start Menu app matches
        let mut matched: Vec<(i32, &platform::IndexedApp)> = self
            .apps
            .iter()
            .filter_map(|app| {
                let nl = app.name.to_lowercase();
                if nl == low {
                    Some((0, app))
                } else if nl.starts_with(&low) {
                    Some((1, app))
                } else if nl.contains(&low) {
                    Some((2, app))
                } else {
                    None
                }
            })
            .collect();
        matched.sort_by_key(|(rank, _)| *rank);
        for (_, app) in matched.into_iter().take(4) {
            items.push(ResultItem {
                badge: "APP".to_string(),
                badge_color: ACCENT_BLUE,
                title: app.name.clone(),
                subtitle: "Application".to_string(),
                hint: "Open".to_string(),
                bar_frac: None,
                action: Action::LaunchApp(app.path.clone()),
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
                    badge: "SYS".to_string(),
                    badge_color: TEXT_SECONDARY,
                    title: label.to_string(),
                    subtitle: desc.to_string(),
                    hint: "Run".to_string(),
                    bar_frac: None,
                    action: Action::SysCmd(cmd),
                });
            }
        }
        if "quit".starts_with(&low) || "exit".starts_with(&low) {
            items.push(ResultItem {
                badge: "QUIT".to_string(),
                badge_color: ACCENT_RED,
                title: "Quit FlowRS".to_string(),
                subtitle: "Close launcher completely".to_string(),
                hint: "Exit".to_string(),
                bar_frac: None,
                action: Action::Quit,
            });
        }

        // 9) Fallback web search / direct URL
        if q.starts_with("http://") || q.starts_with("https://") {
            items.push(ResultItem {
                badge: "URL".to_string(),
                badge_color: ACCENT_BLUE,
                title: q.to_string(),
                subtitle: "Open URL in browser".to_string(),
                hint: "Open".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(q.to_string()),
            });
        } else if items.is_empty() || low.starts_with("g ") {
            let term = low.strip_prefix("g ").map(|_| q[2..].trim()).unwrap_or(q);
            items.push(ResultItem {
                badge: "WEB".to_string(),
                badge_color: ACCENT_BLUE,
                title: format!("Search Google for \"{}\"", term),
                subtitle: "Open in default browser".to_string(),
                hint: "Search".to_string(),
                bar_frac: None,
                action: Action::OpenUrl(format!(
                    "https://www.google.com/search?q={}",
                    url_encode(term)
                )),
            });
        }

        items.truncate(6);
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
}

impl eframe::App for FlowApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [22.0_f32 / 255.0_f32, 28.0_f32 / 255.0_f32, 39.0_f32 / 255.0_f32, 1.0_f32]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.hotkey_started {
            self.hotkey_started = true;
            platform::spawn_global_hotkey(ctx.clone(), self.hotkey_flag.clone());
        }

        if self.hotkey_flag.swap(false, Ordering::SeqCst) {
            if self.visible {
                self.hide(ctx);
            } else {
                self.show(ctx);
            }
        }

        if !self.visible {
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hide(ctx);
            return;
        }

        if let Some(until) = self.status_until {
            if Instant::now() >= until {
                self.status_msg.clear();
                self.status_until = None;
            }
        }

        let results = self.build_results();
        if !results.is_empty() && self.selected >= results.len() {
            self.selected = results.len() - 1;
        }

        // Keyboard navigation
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
        let mut pending_action: Option<Action> = None;
        if ctx.input(|i| i.key_pressed(Key::Enter)) {
            if let Some(item) = results.get(self.selected) {
                pending_action = Some(item.action.clone());
            }
        }

        // Exact DPI-centered sizing
        let rows_h = (results.len() as f32) * ROW_H;
        let win_h = (HEADER_H + rows_h + FOOTER_H + 14.0_f32).clamp(150.0_f32, 368.0_f32);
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
        }

        let frame = egui::Frame::NONE
            .fill(SHELL_BG)
            .stroke(Stroke::new(1.0_f32, OUTER_SEAM));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            // 1) Spotlight Search Bar Header
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("⌕")
                                .size(21.0_f32)
                                .color(TEXT_SECONDARY),
                        );
                        ui.add_space(6.0_f32);
                        let edit = egui::TextEdit::singleline(&mut self.query)
                            .desired_width(ui.available_width() - 82.0_f32)
                            .frame(false)
                            .font(egui::FontId::proportional(19.0_f32))
                            .hint_text(
                                RichText::new("Search apps, ram, todo, math, yt…")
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
                            egui::Frame::NONE
                                .fill(BADGE_BG)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(7, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Alt+Space")
                                            .size(10.0_f32)
                                            .color(TEXT_MUTED),
                                    );
                                });
                        });
                    });
                });

            // Hairline divider
            let div = Rect::from_min_size(
                Pos2::new(ui.max_rect().left() + 14.0_f32, ui.cursor().top()),
                Vec2::new(ui.available_width() - 28.0_f32, 1.0_f32),
            );
            ui.painter().rect_filled(
                div,
                CornerRadius::same(0),
                Color32::from_rgba_unmultiplied(150, 185, 235, 34),
            );
            ui.add_space(6.0_f32);

            // 2) Result rows
            for (idx, item) in results.iter().enumerate() {
                let is_sel = idx == self.selected;
                let (row_rect, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width() - 20.0_f32, ROW_H - 4.0_f32),
                    egui::Sense::click(),
                );
                let row_rect = row_rect.translate(Vec2::new(10.0_f32, 0.0_f32));
                if resp.hovered() {
                    self.selected = idx;
                }
                if resp.clicked() {
                    pending_action = Some(item.action.clone());
                }

                if is_sel {
                    ui.painter().rect_filled(row_rect, CornerRadius::same(10), ROW_ACTIVE_BG);
                    ui.painter().rect_stroke(
                        row_rect,
                        CornerRadius::same(10),
                        Stroke::new(1.0_f32, ROW_ACTIVE_STROKE),
                        StrokeKind::Inside,
                    );
                }

                // Left pill badge
                let badge_rect = Rect::from_center_size(
                    Pos2::new(row_rect.left() + 28.0_f32, row_rect.center().y),
                    Vec2::new(38.0_f32, 22.0_f32),
                );
                ui.painter().rect_filled(badge_rect, CornerRadius::same(6), BADGE_BG);
                ui.painter().text(
                    badge_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &item.badge,
                    egui::FontId::proportional(9.5_f32),
                    item.badge_color,
                );

                // Title & subtitle
                ui.painter().text(
                    Pos2::new(row_rect.left() + 56.0_f32, row_rect.center().y - 6.0_f32),
                    egui::Align2::LEFT_CENTER,
                    &item.title,
                    egui::FontId::proportional(13.2_f32),
                    TEXT_PRIMARY,
                );
                ui.painter().text(
                    Pos2::new(row_rect.left() + 56.0_f32, row_rect.center().y + 8.0_f32),
                    egui::Align2::LEFT_CENTER,
                    &item.subtitle,
                    egui::FontId::proportional(10.4_f32),
                    TEXT_SECONDARY,
                );

                // Optional subtle RAM bar
                if let Some(frac) = item.bar_frac {
                    let bar_bg = Rect::from_center_size(
                        Pos2::new(row_rect.right() - 122.0_f32, row_rect.center().y),
                        Vec2::new(72.0_f32, 6.0_f32),
                    );
                    ui.painter().rect_filled(
                        bar_bg,
                        CornerRadius::same(3),
                        Color32::from_rgb(38, 48, 66),
                    );
                    let bar_fg = Rect::from_min_size(
                        bar_bg.min,
                        Vec2::new(bar_bg.width() * frac, bar_bg.height()),
                    );
                    ui.painter()
                        .rect_filled(bar_fg, CornerRadius::same(3), item.badge_color);
                }

                // Right hint text
                if !item.hint.is_empty() {
                    let hint_txt = if is_sel {
                        format!("{}  ↵", item.hint)
                    } else {
                        item.hint.clone()
                    };
                    ui.painter().text(
                        Pos2::new(row_rect.right() - 14.0_f32, row_rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        hint_txt,
                        egui::FontId::proportional(10.6_f32),
                        if is_sel { TEXT_PRIMARY } else { TEXT_MUTED },
                    );
                }
                ui.add_space(4.0_f32);
            }

            // 3) Minimal Spotlight footer strip
            ui.add_space(2.0_f32);
            let fdiv = Rect::from_min_size(
                Pos2::new(ui.max_rect().left() + 14.0_f32, ui.cursor().top()),
                Vec2::new(ui.available_width() - 28.0_f32, 1.0_f32),
            );
            ui.painter().rect_filled(
                fdiv,
                CornerRadius::same(0),
                Color32::from_rgba_unmultiplied(150, 185, 235, 28),
            );
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(16, 7))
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
                        ui.label(RichText::new(left_txt).size(10.5_f32).color(TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("↑↓  Enter  Esc")
                                    .size(10.5_f32)
                                    .color(TEXT_MUTED),
                            );
                        });
                    });
                });
        });

        if let Some(action) = pending_action {
            self.execute(action, ctx);
        }

        ctx.request_repaint_after(Duration::from_millis(if self.query.trim() == "ram" {
            900
        } else {
            250
        }));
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
            .with_inner_size([WIN_W, 250.0_f32]),
        ..Default::default()
    };

    eframe::run_native(
        "FlowRS",
        options,
        Box::new(|cc| Ok(Box::new(FlowApp::new(cc)))),
    )
}
