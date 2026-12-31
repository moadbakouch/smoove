# Third-Party Licenses

Smoove is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**.
In addition to the Rust crates listed in *Settings → About*, Smoove includes or interoperates with the following open-source components:

## LocalSend Protocol Compatibility
- **Project:** LocalSend (`https://localsend.org`)
- **License:** Apache License 2.0
- **Usage:** SmooveDrop implements the LocalSend v2 LAN discovery and HTTPS/HTTP transfer protocol so Windows PCs can exchange files and text directly with the official LocalSend apps on iOS, Android, macOS, Linux, and Windows.

## Bundled Android Phone Mirroring
- **scrcpy** (`https://github.com/Genymobile/scrcpy`) — Apache License 2.0
- **Android Debug Bridge (`adb`)** — Apache License 2.0
- **SDL2** — zlib License
- **FFmpeg** — LGPL v2.1+ / GPL v2+ (bundled with official `scrcpy-win64` release)

All bundled binaries remain private inside `%LOCALAPPDATA%\Smoove\tools\phone-mirror\` and are only extracted on demand when Phone Mirroring is used.

## Optional Deep Uninstaller (On-Demand)
- **Bulk Crap Uninstaller (BCU)** (`https://github.com/Klocman/Bulk-Crap-Uninstaller`) — Apache License 2.0
- Downloaded privately on demand into `%LOCALAPPDATA%\Smoove\tools\bcu\` when you choose Deep Uninstall, keeping your system PATH and Windows Search clean.
