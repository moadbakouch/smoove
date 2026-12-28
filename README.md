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

- **A bar of pills** for apps, clock, weather, network, memory, processor and more. In one row, or each one where you drop it.
- **A pill** that shows music, timers and notifications. Open it for your apps, clipboard, to-dos and calendar, in the order you like.
- **Shaped by hand.** Pull the edges of the app pill and the main pill to resize them, drag apps between the bar and the box behind the dots, and turn one pill into another with a right click.
- **Workspaces.** Save which windows are open and where, and bring them all back with one click.
- **Start and search** for apps, files, settings, sums and the web.
- **Ask an AI** in the search: type a question and press Shift + Enter, then go on asking (the settings can swap the two, so that Enter asks and Shift + Enter searches the web). Codex, Claude Code or Gemini answers, with the account you have there, or a model on your own PC through Ollama or LM Studio (beta). Choose who in the settings, or ask one directly with `/codex`, `/claude`, `/gemini` or the name of a model, like `/gemma4`.
- **Quick settings you arrange yourself.** Drag tiles around, resize them, add or remove them.
- **Controls on hover.** Hover over a running app for its Windows media controls (when available), per-app mute, and close.
- **Volume per app.** Scroll over a running app on the bar, or put the whole mixer in the quick settings.
- **Clipboard history** with pictures, and screenshots you can drag straight into a chat.
- **Game clips**: when the Game Bar has saved one, Smoove shows it, ready to watch or to find in its folder.
- **Your own look**: colours, corners from round to square, spacing, size and motion.
- **Settings with search** that forgives typos.
- **A short tour** of what is new and what is easy to miss, under *Settings → Hints*.
- **Show Desktop** in the bottom right corner, which puts every window back where it was.
- **Out of the way in games.** No overlays, no shortcuts and no handles to anti-cheats while you play. Only the Windows key still opens Start; switch that off under *Settings → Games* and there is no keyboard hook either.

These are off at first and can be switched on in the settings:

- Pills that stay where you drop them
- Apps inside the pill, with or without the dock
- Search and clipboard as a floating field in the middle of the screen
- Notifications in the top right corner, swiped away to the right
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

Smoove asks GitHub a few times a day whether there is a new version; *Settings → About* switches that off. A report about a bug is only sent when you press Send, with what you see on that page and nothing else. Weather and calendars use
the network only once you set them up. A question for an AI goes to the one you chose,
and only when you send it, without anything else from your computer. Your questions and the answers are kept on this PC, where you can
delete them or switch that off. Everything else stays on your computer.

## Licence

[GPL-3.0](LICENSE). Based on [Smooth](https://github.com/fursonek/smooth) 0.4.1, changed since December 2026. The crates `motion`,
`shapes` and `compose` are under MIT or Apache-2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.
Not affiliated with Microsoft.
