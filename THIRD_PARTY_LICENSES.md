# Third-Party Licenses

Smoove is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**.
In addition to the Rust crates listed in *Settings → About*, Smoove includes or interoperates with the following open-source components:

## LocalSend Protocol Compatibility
- **Project:** LocalSend (`https://localsend.org`)
- **License:** Apache License 2.0
- **Usage:** SmooveDrop implements the LocalSend v2 LAN discovery and HTTPS/HTTP transfer protocol so Windows PCs can exchange files and text directly with the official LocalSend apps on iOS, Android, macOS, Linux, and Windows.

## Fluent UI System Icons
- **Project:** Fluent UI System Icons (`https://github.com/microsoft/fluentui-system-icons`)
- **License:** MIT License
- **Usage:** The icons of Smoove. `crates/compose/assets/icons.ttf` holds the ones in use (made by `tools/icons.py`), and `crates/shell/assets/settings/` the coloured ones of Settings.

```text
MIT License

Copyright (c) 2020 Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Bundled Android Phone Mirroring
- **scrcpy** (`https://github.com/Genymobile/scrcpy`) — Apache License 2.0
- **Android Debug Bridge (`adb`)** — Apache License 2.0
- **SDL2** — zlib License
- **FFmpeg** — LGPL v2.1+ / GPL v2+ (bundled with official `scrcpy-win64` release)

All bundled binaries remain private inside `%LOCALAPPDATA%\Smoove\tools\phone-mirror\` and are only extracted on demand when Phone Mirroring is used.

## Bundled video player for live wallpapers
- **mpv / libmpv** (`https://github.com/mpv-player/mpv`), GNU General Public License v2 or later
- **FFmpeg** (`https://ffmpeg.org`), GNU General Public License v3 in this build, with the codec libraries it contains
- Built by `https://github.com/shinchiro/mpv-winbuild-cmake` (release `20261210`, file `mpv-dev-x86_64-20261210-git-afd386480c.7z`). The build scripts are there, and the sources at the two addresses above. Smoove uses the library as it is.
- Unpacked with **sevenz-rust2** (`https://github.com/hasenbanck/sevenz-rust2`), Apache License 2.0

It stays inside `%LOCALAPPDATA%\Smoove\tools\player\`, is unpacked only when a video wallpaper needs it, and is checked against its known SHA-256 every time it is loaded.

## Sound sets
The sounds in `crates/core/assets/sounds.adp` were trimmed, normalized to Windows loudness, and packed by `tools/sounds.py`.
- **Calm, Zen, Dreamy, Glass, Clean, Organic, Studio, Tactile, Mechanical, Cinematic, Sci-Fi, Arcade**: from *uisfx* (`https://github.com/romainsimon/uisfx`). Audio assets dedicated to the public domain under Creative Commons Zero, CC0 1.0 (`https://creativecommons.org/publicdomain/zero/1.0/`).
- **Crystal** and **Minimal**: from *Interface Sounds* 1.0 by Kenney (`https://www.kenney.nl`), taken from `https://github.com/Calinou/kenney-interface-sounds` (`4596a49`). Creative Commons Zero, CC0 1.0.
- **Ocean**: from *KDE Ocean Sound Theme* (`https://github.com/KDE/ocean-sound-theme`), CC-BY-SA 4.0 / GPL.
- **Oxygen**: from *KDE Oxygen Sounds* (`https://github.com/KDE/oxygen-sounds`), GNU General Public License v2 or later.
- **Yaru**: from *Ubuntu Yaru* (`https://github.com/ubuntu/yaru`), CC-BY-SA 4.0.
- **Deepin**: from *Deepin Sound Theme* (`https://github.com/linuxdeepin/deepin-sound-theme`), GNU General Public License v3.
- **Modern**: from *Modern Minimal UI Sounds* (`https://github.com/cadecomposer/modern-minimal-ui-sounds`), CC-BY-SA 4.0.
- **Bright**: from *Notifications* by Aarni Koskela (`https://github.com/akx/Notifications`, `db184d3`), CC0 / CC-BY 3.0 Unported.
- **Smoove**: made by Smoove itself from tones.

## Optional Deep Uninstaller (On-Demand)
- **Bulk Crap Uninstaller (BCU)** (`https://github.com/Klocman/Bulk-Crap-Uninstaller`) — Apache License 2.0
- Downloaded privately on demand into `%LOCALAPPDATA%\Smoove\tools\bcu\` when you choose Deep Uninstall, keeping your system PATH and Windows Search clean.
