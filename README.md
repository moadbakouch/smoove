<h1 align="center">Smoove</h1>
<p align="center">A floating bar for Windows 11, in place of the taskbar, the Start menu, Alt+Tab and the quick settings.</p>

![The bar](docs/images/bar.png)

One small native program written in Rust. No browser engine, no account, no telemetry.

## Install

1. Download `smoove.exe` from the [latest release](https://github.com/moadbakouch/smoove/releases/latest).
2. Try it next to your normal taskbar, without changing anything:
   ```
   .\smoove.exe --try
   ```
3. If you like it, install it. This copies it to your programs and adds a shortcut:
   ```
   .\smoove.exe --install
   ```

The file is not signed, so Windows may warn you the first time: *More info → Run anyway*.

Needs Windows 11 on x64.

| | |
|---|---|
| Update | a notification tells you about bigger versions, like 0.4, and brings them with one click, or by itself if you allow that. Small versions install themselves while you are away and tell you when you are back; soft patches are [listed here](SOFTPATCHES.md) |
| Quit | `.\smoove.exe --quit` |
| Uninstall | *Installed apps* in Windows, or `.\smoove.exe --uninstall` |
| Taskbar did not come back | `.\smoove.exe --restore` |
| Settings file | `%LOCALAPPDATA%\Smoove\config.toml` |

## What it does

- **A bar of pills** for apps, clock, weather, network, memory, processor, AI limits and more. Place each pill wherever you like along the edge. Each screen can have its own bar: another edge, other pills, other sizes.
- **StageFlow.** A macOS-style focus workspace (`Ctrl + Alt + S`) with 3D-tilted side cards, stacked multi-app groups, cross-monitor dragging, per-Virtual-Desktop memory, and automatic fullscreen game respect. (`Win + Tab` stays native Windows.)
- **Sounds.** Three free sound sets and Smoove's own chimes can replace what Windows plays, each sound on its own if you like, with full undo.
- **Match Windows to Smoove.** Optionally bring Smoove's accent colour, light/dark theme, borders, title bars, cursors, lock screen and folder icons to Windows, with a 15-second preview and full undo.
- **Smoove Preview.** Hold or tap Space on any file in Explorer, the desktop, or supported file managers to preview images, code, Markdown, PDFs, video, audio, archives and fonts in an isolated process.
- **Menus, pop-ups & snap zones.** Smoove-styled `Win + X`, empty desktop menu, `Ctrl + right-click` file menu, `Win + R` Run, `Win + .` Emoji picker, Caps/Num Lock pill, and `Shift`-drag glass Snap Zones.
- **Temperatures and fans.** See how hot the processor and the graphics card are, with the fan speeds right below. NVIDIA fans follow a preset, a speed or a curve of yours, with an emergency limit that cannot be switched off. They go back to automatic when Smoove closes, and a helper does it when Smoove crashes. No driver is installed.
- **VPN on the bar.** Connect, pick a country and see the speed of NordVPN, Mullvad, Tailscale, Cloudflare WARP, PIA, WireGuard, OpenVPN and the VPNs of Windows. Proton VPN and others are shown and opened.
- **Touchpad gestures.** Swipe, tap and pinch with three or four fingers for whatever you like, on precision touchpads.
- **Live wallpapers.** Put a video on your desktop (MP4, MKV, WebM, MOV, GIF and more), on one screen, on all, or across them. Choose how it is framed, and control it from the wallpaper pill. It rests during games, on battery saver, and when a window covers it.
- **Desktop widgets.** Optional clock, weather and music glass widgets anchored quietly on the desktop.
- **A pill** that shows music, timers and notifications. Open it for your apps, clipboard, to-dos and calendar, in the order you like.
- **Shaped by hand.** Pull the edges of the app pill and the main pill to resize them, drag apps between the bar and the box behind the dots, and turn one pill into another with a right click.
- **Workspaces, window pairs & Peek.** Save multi-monitor and split-screen layouts, restore side-by-side pairs in one click, and peek at windows from their previews.
- **Start and search** for apps, files, settings, sums and the web.
- **Ask an AI** in the search: type a question and press Shift + Enter, then go on asking (the settings can swap the two, so that Enter asks and Shift + Enter searches the web). Codex, Claude Code or Gemini answers, with the account you have there, or a model on your own PC through Ollama or LM Studio (with optional warm-idle mode and automatic VRAM unload in games). Choose who in the settings, or ask one directly with `/codex`, `/claude`, `/gemini` or the name of a model, like `/gemma4`.
- **Quick settings you arrange yourself.** Drag tiles around, resize them, add or remove them, including direct Night Light toggle and precision Colour Picker.
- **Controls & live info on hover.** Hover over a running app for media controls, per-app mute, live download speed/ETA, and Windows Jump Lists (tasks and recent files on right click).
- **Volume per app.** Scroll over a running app on the bar, or put the whole mixer in the quick settings.
- **Clipboard history** with pictures, pins, and screenshots you can drag straight into a chat.
- **Game clips**: when the Game Bar has saved one, Smoove shows it, ready to watch or to find in its folder.
- **Your own look**: colours, corners from round to square, spacing, size and motion.
- **Settings with search** that forgives typos.
- **An introduction** that shows every feature with a moving picture, in one minute or in five, plus an 8-step StageFlow guide. Always available under *Settings → Hints*.
- **Show Desktop** in the bottom right corner, which puts every window back where it was.
- **Out of the way in games.** No overlays, no shortcuts and no handles to anti-cheats while you play. Only the Windows key still opens Start; switch that off under *Settings → Games* and there is no keyboard hook either.

These are off at first and can be switched on in the settings:

- StageFlow, Match Windows, and desktop widgets
- Apps inside the pill, with or without the dock
- Search and clipboard as a floating field in the middle of the screen
- Icons-only Alt + Tab
- A lock for the Windows key

<p align="center"><img src="docs/images/pill.png" width="420" alt="Inside the pill"> <img src="docs/images/quick.png" width="380" alt="Quick settings"></p>

## Keys

| | |
|---|---|
| <kbd>Win</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>V</kbd> | what you copied |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | windows |
| scroll over an app | its volume |
| middle click on an app | new window |

Each of the system keys can be handed back to Windows in the settings.

## Build it

Get [Rust](https://rustup.rs) and the Visual Studio C++ build tools, then:

```
cargo build --release
```

The program is then `target\release\smoove.exe`. [docs/DESIGN.md](docs/DESIGN.md) explains how it works.

## Privacy

There is no account and no tracking, and what Smoove remembers stays in one folder on your PC. It asks GitHub for new versions; weather, calendars, questions to an AI and reports about bugs
use the network only when you set them up or send them. [PRIVACY.md](PRIVACY.md) says exactly what is kept, what leaves your PC and when, and how to delete it.

## Licence

[GPL-3.0](LICENSE). Based on [Smooth](https://github.com/fursonek/smooth) 0.4.1, changed since December 2026. The crates `motion`,
`shapes` and `compose` are under MIT or Apache-2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.
Not affiliated with Microsoft.
