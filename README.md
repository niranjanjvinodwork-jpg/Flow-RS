# FlowRS

Ultra-lightweight Spotlight-style launcher for Windows 11 written in **pure Rust** (`eframe`/`egui`). Zero Electron, zero WebView2, zero Python plugins, zero telemetry.

## Features
- **Global `Alt+Space` hotkey** *(note: quit Flow Launcher first if both use `Alt+Space`)*
- **Fuzzy Start Menu app launcher** (scans `.lnk` and `.url` shortcuts locally)
- **Live `ram` mode:** type `ram` to see top memory-using apps with usage bars and press `Enter` to end a stuck task
- **Direct NotchRS sync:** `todo <text>`, `note <text>`, and `clip` read/write `%APPDATA%\notchrs\NotchRS\config\state.json` directly (with masked OTP clipboard display)
- **Smart offline math & conversions:** `250*1.18`, `18% of 2400`, `250 + 18%`, `5 km to mi`, `32 c to f`, `100 g to oz`
- **Instant stream shortcuts:** `yt <query>`, `kick <channel>`, `g <search>`
- **Built-in startup toggle:** type `startup` (or `startup on` / `startup off`) to toggle Launch at Windows Startup (`HKCU\...\Run\FlowRS`)
- **System commands:** `calc`, `term`, `taskmgr`, `explorer`, `settings`, `lock`, `sleep`, `quit`

## Running
Because `FlowRS.exe` is unsigned, Windows SmartScreen may show a prompt on first launch: click **More info → Run anyway**.
