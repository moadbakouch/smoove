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
| Update | the pill tells you when there is a new version; nothing is installed without a click |
| Quit | `.\smoove.exe --quit` |
| Uninstall | *Installed apps* in Windows, or `.\smoove.exe --uninstall` |
| Taskbar did not come back | `.\smoove.exe --restore` |
| Settings file | `%LOCALAPPDATA%\Smoove\config.toml` |

## What it does

- **A bar of islands** for apps, clock, weather, network, memory, processor and more. Drag them into any order.
- **A pill** that shows music, timers and notifications, and opens into a home panel with notes, a stash and a calendar.
- **Start and search** for apps, files, settings, sums and the web.
- **Quick settings you arrange yourself.** Drag tiles around, resize them, add or remove them.
- **Volume per app.** Scroll over a running app on the bar, or put the whole mixer in the quick settings.
- **Clipboard history** with pictures, and screenshots you can drag straight into a chat.
- **Your own colours** for accent and glass, with a colour picker and an eyedropper.
- **Settings with search** that forgives typos.
- **Show Desktop** in the bottom right corner, which puts every window back where it was.

These are off at first and can be switched on in the settings:

- Search and clipboard as a floating field in the middle of the screen
- Notifications in the top right corner, swiped away to the right
- A separate island for the notification centre
- A bar without the pill, or with a smaller or wider one

![Quick settings](docs/images/quick.png)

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

Smoove asks GitHub a few times a day whether there is a new version; *Settings → About* switches that off. Weather, calendars and
GitHub activity use the network only once you set them up. Everything else stays on your computer.

## Licence

[GPL-3.0](LICENSE). Based on [Smooth](https://github.com/fursonek/smooth) 0.4.1, changed since December 2026. The crates `motion`,
`shapes` and `compose` are under MIT or Apache-2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.
Not affiliated with Microsoft.
