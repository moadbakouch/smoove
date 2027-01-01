# Changes

What is under a version here becomes the text of its release, and what the program shows before it updates. So it is written for
those who use Smoove: what they will notice, in plain words.

## Next

### New

- **New sounds for Windows**: three sets of free sounds and the one of Smoove take the place of what Windows plays for notifications, messages, calls, alarms, errors and devices. Hear them under *Settings → Notifications → Sounds*. Each single sound can be another one, a file of yours, or silent. Nothing changes until you choose, and your Windows sounds come back whenever you like.
- **A bar of its own for each screen**: open *Settings → Bar and pill*, click a screen on the map and switch on *This screen has its own bar*. It can be on another edge, with other pills, sizes and hiding, or there can be no bar at all. The other screens stay as they are, and a screen you unplug finds its bar again.
- **Lighter live wallpapers**: the same video on several screens is played once and shown on all of them, each with its own framing. That takes about 40% less memory.
- **SmooveDrop sleeps** until somebody sends something, instead of looking 25 times a second. Laptops last longer.
- **Do not disturb is quiet now**: notification sounds are silent too, not only the banners. Alarms and calls are still heard.
- **Touchpad gestures**: swipe, tap and pinch with three or four fingers to switch desktops or stages, open panels, control music, or press keys of your own. Rest three fingers and slide for volume and brightness. Everything is under *Settings → Shortcuts*, with a place to try it first. Needs a precision touchpad.
- **Temperatures and fans**: a new pill shows how hot the processor and the graphics card are, with the fan speeds right below. For NVIDIA cards you can pick a preset, a speed or a curve. Smoove warns you before anything risky, asks for full speed when it gets too hot, and gives the fans back when it closes. A small helper of its own does that even when Smoove crashes or is ended by force. It installs no driver, so the cores of the processor and the fans of the case need LibreHardwareMonitor to be running.
- **A warning when it gets too hot**, at temperatures you choose.
- **A VPN pill**: connect, disconnect, pick a country or a server, keep favourites, and see how fast it is. NordVPN, Mullvad, Tailscale, Cloudflare WARP, Private Internet Access, WireGuard, OpenVPN and the VPNs of Windows do what you click. Proton VPN, Surfshark and ExpressVPN take no commands from other apps, so Smoove shows how they stand and opens them.
- **Download and upload for every app** in the Network pill, each with its own number. They are estimates, because Windows keeps the exact ones to administrators.
- **Workspaces can close other apps**: switch it on under *Settings → Windows → Workspaces*, and apps that are not part of the workspace are asked to close. What is minimised, sits in the tray or is on a screen the workspace does not use stays, and an app with unsaved work can still ask you first.
- **Workspaces remember StageFlow**: a saved workspace brings its stages back, groups included.
- **Both right-click menus of Windows**: *Show more options* opens the classic menu, and the one of Windows 11 is a click away too.

### Better

- **Windows come ready with StageFlow**: when you turn it on or off, windows get their new size behind a still picture and appear once they have drawn themselves. Nothing looks stretched any more.
- **Steadier StageFlow switches** when a stage holds several windows side by side.
- **Copy just a part of an answer**: mark text in what an AI answered with the mouse, then right-click or press Ctrl + C. A double click takes a word, a triple click all of it. *Copy* still copies the whole answer.
- **Menus that open from another menu** show what is in them again, such as *Switch pill…*. They were empty boxes.

## 2.0.0

### New

- **Live wallpapers**: choose a folder for your wallpapers, with pictures and videos in one place. A click on a video shows it the way it will look: fill, fit or stretch, zoom, position, one screen or all of them, speed, sound and repeat. Right-click the wallpaper pill to pause, skip or go to the next video. Videos rest during games, on battery saver, and when a window covers the desktop.
- **Your own shortcuts**: every shortcut of Smoove can have other keys, under *Settings → Shortcuts*. Smoove tells you when a combination is taken.
- **Drop files on the pill**: drag a file over the main pill and it opens into the shelf. The shelf takes everything Windows can drag, and shows all of it.
- **Phone Mirroring, SmooveDrop & Camera Mirror**: mirror your Android phone over USB or Wi-Fi with an attached glass control drawer and single-entry lockscreen PIN unlock, exchange files across your local network with LocalSend-compatible SmooveDrop, and preview your webcam right from the bar.
- **Focus & Productivity tools**: built-in Pomodoro timer (25/5/15), Focus Mode, real-time focus time per app, Goals & Deadlines, Work vs Personal modes, Keep Awake with a duration slider, context-aware clipboard with multi-select paste, emoji & symbol tabs, a local file converter, Bluetooth/USB controller battery status, and pinned system tray icons on the bar.
- **Optional live moving previews in StageFlow**: enable live moving window miniatures in StageFlow settings (off by default to save resources).

### Better

- **Settings look like those of Windows**, with real Fluent icons everywhere and clean grouped categories.
- **True Glass & Solid appearance**: restored live frosted glass backdrop with opacity control (`15%–100%`) alongside crisp Solid mode, and removed unused middle styles.
- **Dragging pills is smooth**: the pill stays under your pointer and glides over the others, plus an option to lock pills in place.
- **One look everywhere**: phone mirroring, desktop widgets, snap zones, and StageFlow cards follow your colours, glass, and corners.
- **Tidier screens**: buttons fit their text, and what is still too long shows in full when you point at it. CPU, Memory, and Network top apps now sort high-to-low and pause reordering while hovered.

### Fixed

- **StageFlow with a game open**: you can switch to other windows again, and the game stays where it is.
- **A bar on the left or right** shows codes, volume, notifications, and the other messages of the pill.
- **Desktop, Explorer & Search**: fixed native Desktop *New folder* creation and inline rename, stale deleted shortcuts in Search, fast `Alt + Tab` when StageFlow is off, and notification multi-monitor placement.

### Open-source components

- Live wallpapers bundle **mpv / libmpv** (`https://github.com/mpv-player/mpv`, GPL-2.0+) and **FFmpeg** (`https://ffmpeg.org`, GPL-3.0 in this build), built with `https://github.com/shinchiro/mpv-winbuild-cmake`. Source code and build scripts are available at those addresses and listed in `THIRD_PARTY_LICENSES.md`.

## 1.4.0

### New

- **Left & Right vertical bar + Edge distance + Auto-fit apps**: place Smoove on the Left, Right, Top, or Bottom edge of your screen, adjust its distance from the edge (`0–48 px`), resize and rearrange vertical pills smoothly, see album art + live sound wave vertically, and let the Apps pill auto-fit cleanly up to nearby pills. StageFlow automatically moves to the opposite side when the bar is vertical.
- **Local Voice Assistant & Offline Wake Word ("Hey Smoove")**: opt-in 100% on-device speech-to-text powered by local Whisper (Fast ~60 MB or Accurate ~190 MB). Hold `Win` to speak (or hold briefly & release for hands-free), use optional `Alt + Space`, or enable the offline `"Hey Smoove"` trigger word. Features a fluid accent border glow, smooth 20% music ducking, selectable input/output devices, mic button inside AI Chat, headless fullscreen & game commands (`"stop music"`, `"next song"`, `"volume down"`, timers — zero overlay, zero focus steal), instant offline actions (media, window snap/close/minimize, volume/brightness, Calendar, To-dos, Timers, Workspaces, Folders, StageFlow, dictation, safe WhatsApp/Discord draft helper) with 1-click Undo, and Agentic Level 2 multi-step AI actions.
- **Warm AI Assistant Mode**: keep Claude or Antigravity warm in memory for instant follow-ups (10-minute auto-sleep, automatic pause in games, and one-click **Sleep all**).
- **Shortcuts & menus enabled by default**: `Win + X` power menu, `Win + R` Run, `Win + .` Emoji, `Space` File Preview, Caps/Num Lock indicator, empty desktop right-click menu, and Explorer `Ctrl + right-click` menu now turn on automatically once for all users — and you can turn any of them off anytime under *Settings → Keys*.

### Better

- **Smarter notifications**: repeated Smoove toggles (Caps/Num Lock, StageFlow, Night Light, Do Not Disturb, downloads) update cleanly in place instead of stacking, while real incoming app notifications continue stacking normally.
- **Contextual tips & bar picker**: hidden-feature tutorials stay out of your way until first use, with optional periodic hidden-shortcut tips every 2–3 hours (never in games or Do Not Disturb) and a one-time *"What do you want on your bar?"* prompt with a 5-second safety timer on *Choose now*.
- **Clearer hover feedback & device pickers**: stronger hover glow, readable full-width microphone/speaker selectors, and live App Folder renaming that never resets during setup.

### Fixed

- **No more flashing PowerShell / console windows when asking AI**: all AI CLI calls, limit checks, installers, and sign-in flows now run inside an invisible Windows PseudoConsole (ConPTY) with Job Object cleanup so background helper processes never pop up visible `conhost.exe` or PowerShell windows.
- **AI installer 15% stall & Parallels OAuth**: fixed installers stalling at 15% or failing on permissions/warnings, fixed `Alt + Shift` keyboard language switching, fixed Whisper download 404s, and fixed Parallels/VM OAuth browser callbacks.

## 1.1.2

### New

- **One-click AI setup**: install and sign in to Claude, Codex, or Antigravity right inside Smoove with a progress bar and direct browser sign-in.
- **Pick your bar on first run**: new users can choose presets or toggle bar pills during setup and watch the bar update live.
- **End task on Network**: CPU, Memory, and Network flyouts now share a cleaner **End** button.

### Better

- **Cleaner AI settings & Tour**: simplified the AI page, clearer Antigravity label, and a smoother hidden-features tour with a progress bar and keyboard navigation.
- **Works out of the box on fresh PCs & VMs**: no longer requires extra Windows runtime files to launch.

### Fixed

- **AI detection & answers**: fixed missing AI apps, false offline errors on VPNs, and permission errors when asking questions.

## 1.1.1

### Fixed

- **Smoove Preview reliability & formats**: focused Spacebar Preview cleanly on Windows File Explorer and the desktop (direct Shell selection, zero clipboard touch), fixed worker crashes/timeouts on large files and noisy Shell extensions, added seek-based listing for ZIP archives of any size and `.7z`/`.rar`/`.tar`/`.gz`/`.cab` listing, added EXIF photo orientation, SVG XML fallback, automatic text sniffing for unknown extensions, Windows-1252 smart-quote decoding, 50+ additional code/media extensions, clear error messages when a video/audio codec is missing, and proper foreground-monitor placement.
- **StageFlow, Workspaces & game safety**: fixed handover-shield blink races, smooth DWM transition resets when turning StageFlow off, fullscreen/game guards on desktop reveal, parking, and cross-monitor moves, small dialogs over borderless fullscreen games, `Win` key presses inside games no longer re-engaging StageFlow, Always-on-Top window exclusions in Workspaces, and async window placement to prevent UI stalls.
- **AI, Local AI & Search**: fixed non-ASCII filename crashes in App Folders search, Ollama keep-warm races and model-switch pre-warming under *Always*, false Claude "Sign in needed" alerts on short-lived token refresh or transient 403/WAF pages, LM Studio thinking-only stream hangs, parallel custom limit URLs, and 429 rate-limit backoff.
- **Menus, Updater, Audio & Windows compatibility**: made tall right-click menus scrollable on smaller or scaled displays, added left-handed mouse (`SM_SWAPBUTTON`) support to desktop/Explorer hooks, hardened `config.toml` parsing for nested sections, added automatic proxy-free fallback for GitHub update checks, fixed notification banner anchors and toast restoration, fixed audio session listener cleanup, and added safe binary rollback on install/update copy failure.

## 1.1.0

### New

- **One-click End task in Processor & Memory pills**: every app row in the CPU and RAM flyouts now has a one-click *End task* button (Windows system processes, anti-cheats, and Smoove itself stay protected).

### Better

- **Animations always on**: Smoove keeps its animations running even when Windows is set to *Adjust for best performance*. If you want instant transitions, use Smoove's own **Reduce motion** switch under *Settings → Appearance → Motion*.
- **AI assistants & live limits detection**: Claude Code, Codex, Antigravity, and Gemini CLI are now detected reliably across Windows `PATH` entries (including unexpanded `%VAR%` paths), MSIX aliases, `.bat` wrappers, Claude Desktop's bundled CLI, `.claude\local`, Antigravity/VS Code/Cursor extensions, WinGet packages, and Node version managers (`fnm`, `nvm`, `nvm4w`, `volta`, `pnpm`, `bun`), and live Claude/Codex limits pick up custom environment variables without restarting Smoove.
- **Spotlight default for new users**: fresh installs now open Search as the big floating Spotlight pill in the middle (existing users keep their chosen Start style).

### Fixed

- **Smoove Preview (QuickLook)**: fixed Spacebar preview failing on Windows 11 File Explorer tabs, the desktop, and third-party file managers such as RustyFiles (immediate foreground tracking, reliable `Ctrl+C` clipboard probing with restore, and active-tab fallback).
- **StageFlow cursor click-through**: fixed the invisible bounding box around StageFlow miniatures (and bezel-peek strips) blocking mouse movement, hover, scroll, and clicks on apps and desktop icons underneath.

## 1.0.1

### Fixed

- **Alt + Tab responsiveness**: removed StageFlow Virtual Desktop checks, per-window DWM border scans, and pair scans from the Alt + Tab path when StageFlow is turned off, restoring instant pre-StageFlow switching.
- **Grouped window pairs in Alt + Tab**: hovering, arrow keys, number keys, and clicking now select grouped pair tiles cleanly, and restoring a pair uses the same visible-frame settle and back-to-front stacking as Workspaces so both halves come back together reliably.

## 1.0.0

### New

- **StageFlow**: a macOS-style focus workspace (`Ctrl + Alt + S` or Quick settings) that keeps your current app or group centered while up to five recent stages wait neatly tilted in 3D along the side. Drag cards out to bundle 2–3 apps together (shown as stacked cards with all their icons), drag windows back to the strip or across monitors (into center stage or directly onto another screen's strip), click empty desktop to slide everything to a subtle bezel peek, and keep separate remembered stages on every Windows Virtual Desktop. Includes a full 8-step illustrated guide in Settings, StageFlow-aware Alt + Tab, first-use window framing with an optional *Remember window sizes* toggle, and automatic respect for exclusive and borderless fullscreen games. `Win + Tab` stays native Windows.
- **Match Windows to Smoove** (*Settings → Appearance → Match Windows*): one switch brings Smoove's accent colour, light/dark theme, active window borders, title bars, custom cursors, sounds, lock screen, and folder icons to Windows — each with its own toggle, a 15-second *Try it* preview, and full per-part backup and undo (also restored automatically on `--restore` or uninstall).
- **Smoove Preview**: press Space on a file in File Explorer, the desktop, third-party explorers (such as RustyFiles), or Smoove Search to preview pictures, GIF/WebP/SVG, syntax-highlighted code, Markdown, PDFs, audio, video, ZIP archives, folders, and fonts in an isolated helper process. Hold Space to peek, or tap to keep it open.
- **Menus & Pop-ups**: Smoove-styled `Win + X` power menu, right-click empty desktop menu, `Ctrl + right-click` Explorer file menu (copy, cut, rename, zip, properties, recycle bin), `Win + R` Run launcher with history, `Win + .` Emoji picker in English and French, Caps/Num Lock pill, and `Shift`-drag glass Snap Zones.
- **Desktop Widgets**: optional clock, weather, and music glass widgets anchored quietly below all windows, paused when covered or in games.
- **Windows Jump Lists & Recent Items**: right-click an app on the bar for its Windows Jump List tasks (such as *New private window*) and up to eight recent files, plus individual pin and delete controls for recent items, clipboard entries, and *Asked before* AI conversations.
- **Window Peek, Window Pairs, Apps per screen & Keyboard language**: rest on a preview to peek at the window in place; two side-by-side windows appear as a single pair tile in previews and Alt + Tab; filter apps per monitor with several screens; see and switch keyboard layouts from the status pill when two or more are installed.
- **Icon-only Alt + Tab & Live Download / Network Telemetry**: optional macOS-style icons-only Alt + Tab switcher; hovering a downloading app shows live filename, progress, speed, and ETA; expanding Network shows the highest active app above 1 MB/s.
- **Local AI Warm Mode & Live Plan Limits**: keep local Ollama / LM Studio models ready for fast answers (`2m` / `10m` / `30m` / `Always (pauses in games)`) with live or estimated VRAM readout, one-click *Unload now*, and automatic VRAM unload on game launch, plus live usage limits for Claude, Codex, and Antigravity.
- **Notifications & Calendar**: place notification banners at *Top right*, *Top middle*, *Bottom right*, or *Bottom middle* with deep-link activation straight into messages and playlists; click Time & Date to open Calendar + Weather directly; *Custom sound (Coming soon)* placeholder in Notification settings.
- **Direct Night Light & Precision Colour Picker**: Night Light toggles directly from Quick settings without opening Windows Settings, and the Colour Picker uses a precision crosshair cursor.
- **Proper User Install & Reorganized Settings**: downloaded copies install cleanly into `%LOCALAPPDATA%\Programs\Smoove` with a Start Menu shortcut and *Installed apps* entry; *App folders* opens as a native Settings window branch; Settings is reorganized for faster navigation, and pills stay where you place them by default.

### Better

- **Workspaces** now restore split-screen and multi-monitor layouts reliably and much faster.
- **Game handling**: Alt + Tab from inside fullscreen games opens Smoove's switcher; borderless fullscreen games sitting in the background no longer block the bar from revealing when you move your mouse to the edge; game clip notifications (`Win + Alt + G`) stay on the active screen cleanly.
- **Power plan quick setting** stays in sync with Windows instead of reverting or mismatching.
- **After an update**, the introduction shows only the pages new in this version, followed by these changes.

### Fixed

- Hardened StageFlow transitions, rapid desktop/card clicking, Z-order above menus/previews, Always-on-Top window handling, and cross-monitor dragging.
- Fixed COM, Direct2D, DirectComposition, and Win32 edge cases across notifications, downloads, desktop hooks, and WIC image encoding.

## 0.7.0

### New

- Every window in Alt + Tab has an X that closes it, without leaving the switcher. Del and a middle click still do the same.
- The three dots on the bar open their box when you point at them. A click still works, and keeps it open.
- *Quiet Windows taskbar* under *Settings → General*: the taskbar of Windows hides by itself, shows no badges, does not flash and stays on one screen, also while Smoove is not running. Switching it off puts everything back as it was. It is off for you, and on for new users, who are asked first.
- Every model of Ollama and LM Studio can be the one that answers. They stand in one list with Codex, Claude and Gemini under *Settings → AI assistants*, and stay there while Ollama is off.
- Each model has its own command in the search, and its beginning is enough: `/gemma4 why is the sky blue`. If several fit, you see all of them and nobody is asked.
- *Floating*, a new choice under *Settings → Bar → Hiding*: the bar lies on top of your apps and takes no room from them. The small arrow on the pill or Ctrl + Alt + B folds it into one round button with the house, and a click on that brings it back. The button can be dragged along the edge, and every screen remembers its own place. Notifications, codes and the volume come out of it. In this mode a click beside the pills always goes to the app below.
- Drag a file, a picture or text onto an app on the bar and rest there: its window comes forward and you can drop it inside. With several windows their previews open first. It works through the three dots, folders, a folded floating bar and Alt + Tab too. Let go right on the app, and the files open with it, if it can open them; the label says so beforehand. Programs that run as administrator take nothing, that is a rule of Windows.
- Files found in the search, recent files and the picture in the message about a game clip can be dragged into other programs.
- App icons show how far a download or a copy is, and the small sign programs put there for new messages. Switch it off under *Settings → Apps → Progress and badges*.
- Shift + click opens a new window of an app, Ctrl + Shift + click opens it as administrator, and Shift + right click shows the menu of its window: restore, move, resize, minimise, maximise, close.
- New shortcuts: Win + T goes through the apps on the bar, Win + Ctrl + 1…9 brings the window of an app you used last, Win + Alt + 1…9 opens its menu, Win + Ctrl + Shift + 1…9 starts it as administrator, and with Ctrl + Alt + Tab the switcher stays open after letting go.
- Drag a program, a shortcut or an app out of Start between two icons on the bar to pin it there.
- Hold a file in the corner for the desktop, and the desktop comes out so that you can drop it there.
- The clock can show seconds, and up to two more clocks tell the time in other places, in the calendar and when you rest on the clock (*Settings → General → Time*).
- The power menu has *Hibernate* where the PC can do it, and *Update and restart* and *Update and shut down* when an update is waiting.
- What Smoove keeps and what leaves your PC is written down in plain words. You are asked to accept it once; the bar works all the while. *Settings → Privacy* shows it again.
- *Settings → Privacy* can delete what Smoove has saved, piece by piece or all of it.
- Before your first question to an AI that is not on this PC, Smoove says where it goes.
- A report about a bug has a number, with which you can ask for it to be deleted.
- A new introduction shows every feature on a page of its own, with a moving picture. Take the short round, all of it, or only one chapter, and try things right on your bar; what you changed that way can be put back. It opens once after this update and is always there in the menu of the home icon and under *Settings → Hints*.
- Smoove tells you when there is a quicker way for something you do often, at most once a day, and each of them can be silenced for good. It only counts, on your PC. Switch it off under *Settings → Hints*.
- *Enter* can ask the AI: under *Settings → AI assistants* or *Start and search*. What is found still opens, and Shift + Enter searches the web then.

### Better

- The search keeps what is in it when you click elsewhere, open something else or press the Windows key: text, filter and conversation. After two minutes the text is selected, so that typing replaces it. Opening a result or pressing Esc still leaves it empty.
- An AI goes on answering while the search is closed, and its answer is there when you come back. A model on your own PC stops when a game starts, and your question stays.
- Online AIs answer with their fastest model: GPT Luna, Claude Haiku and Gemini Helium. Where an account does not have it, the usual one answers. Switch off *Fastest models* under *Settings → AI assistants* to get the model you chose last in each app.
- An AI that is installed somewhere unusual, also on another drive, is found through Windows. If one is still missing, *Not found?* lets you show where it is.
- Claude Code, Codex and the others are found in many more places, and without starting Smoove again after you have installed one. If only the app of Claude or ChatGPT is there, the settings say what is missing, and *Look again* tells what was found.
- A conversation goes on with the model it began with. If that one is gone, you are told, and no other one answers in its place.
- Files that are found a moment later no longer move the row you have gone to, and Enter pressed at that very moment still does what you saw.
- For new users the bar hides by itself, and the first setup asks how it should be. Yours stays as you have set it.

### Fixed

- Choosing a model of Ollama made two circles look chosen, and somebody else went on answering.
- A minimised app stays in the app pill and in Alt + Tab when it takes its title away or hides its window in its own way. The taskbar of Windows shows those too.
- Arranging the quick settings is smooth: the tile you carry stays on the pointer and the others glide out of its way. *In the background* shows all of its icons there, in one card.
- Models of Ollama answer much sooner: they no longer think at length first, and a question that follows does not wait for Ollama to start again.
- Sliders stay right under the pointer, from the moment you press, and their filled part ends exactly there. With *Calm* and *Relaxed* they came along a moment later, and the volume of an app went in steps.
- Dragging the volume or the brightness takes far less of the processor.
- The position of a song and the small volume slider of an app no longer jump back while you hold them.
- The highlight no longer runs ahead of a list while you scroll it with the wheel. It comes back once the list has stopped.

## 0.6.4

### New

- When the Game Bar has saved a clip, with Win + Alt + G for example, Smoove tells you in its own style: a picture from the clip, *Watch* and *Show in folder*. While you play, that shows on another screen; with a single one, once you are out of the game. The message of the Game Bar itself stays away then, so there is only one, on one screen. You can switch it off under *Settings → Notifications → Game clips*.

### Better

- Smoove gives memory back a few seconds after it has drawn something, and looks around less while nothing happens.

### Fixed

- The highlight no longer stays on something that has just closed, for example when you press Escape while holding a mouse button, and a menu opened again under a resting mouse shows it right away.
- When the window manager of Windows crashed, Smoove went on running, but its bar could no longer be seen. It now starts itself again within seconds.
- A folder inside another one, found with the search in the pill, opens at its full height. It could be a strip a few pixels tall.
- Notifications from a program that Windows has no name for get a name read from the id of the program, not an empty heading.

## 0.6.3

### New

- Filters in the search, on the right of what you type: *All*, *Apps*, *Files* and *Media*. Files leaves out programs, and Media shows pictures, videos and music. Ctrl + 1 to 4 does the same from the keyboard.

### Better

- The preview of a window is bigger and says its name once. Mute and the play buttons stand beside its X.
- After a small version has installed itself, a notification tells you once you are back, and its button shows what is new. Until now nobody was told.
- New versions are found within an hour, not six.
- With many windows open, the previews get smaller until all of them fit on the screen.

### Fixed

- The buttons of Discord and other programs under their preview, like mute and deafen, no longer go missing after Smoove restarts or updates. If they are missing now, close the program completely and start it once more.

## 0.6.2

### New

- *Shut down in…* turns the PC off after a while. Slide to set the time, or click the number and type it, like `45` or `1h30`. It is in the menu of the home icon, beside the other power buttons, and in the search: `shutdown 30`. There is a warning one minute before, and until then you can change or cancel it. If the PC was asleep when the time was up, it is not shut down.
- Smoove speaks French. *Automatic* follows the language of Windows, and you can choose it under *Settings → General*. Polish is no longer there; whoever had it gets the automatic choice.
- *Hints*, with a lamp, is a new page in the settings. All the tricks that no button tells you about are there, and the tour is shorter for it.
- A plus beside *Pinned* in the search and in Start: choose there which apps you want in it. You can type a name and press Enter, or click as many as you like.

### Better

- A right click on a pill offers what fits it. The clock has timers and the date settings, the sound and network icons have mute, output and Wi-Fi, the bell has *Do not disturb* (or the clock, if notifications have no pill of their own), memory and processor lead to the Task Manager, and workspaces open right from the menu. The main pill follows what it shows: play and skip for music, pause for a timer.
- Every pill leads to its own settings if it has some, and the ones that show something can be taken off the bar right there.
- With a menu open, a right click on another pill opens the menu of that one right away.
- The previews of an app have one X per window, not a second one above them that closes everything. *Close all windows* is still in the menu of the app.
- What concerns all of Smoove or Windows, like *What is on the bar*, *Restart Explorer* and *Quit Smoove*, is in the menu of the home icon.

### Fixed

- The window of the settings no longer has dark, square corners behind its round ones.
- `1h30` and `1h 30` work for a timer, as its field always said.
- On a very low screen the last pages of the settings can still be reached.
- In a chooser of apps, Esc first empties the field, as in the other searches, and does not close everything at once.

## 0.6.0

### New

- Turn one pill into another: right click memory, processor, disks, network, AI limits, screen time, wallpaper or workspaces, and choose *Switch pill…*. The new one takes the same place, and the old one is switched off in the settings by itself. If the one you choose is on the bar already, the two change places.
- Ask an AI without typing a command: write anything in the search and press Shift + Enter. Enter alone still opens what is chosen, or searches the web.
- *Settings → AI assistants* shows every AI found on this PC, and there you choose who answers. The first time you ask, the search lets you choose as well. The others answer with a command of their own: `/codex`, `/claude`, `/gemini`.
- Gemini can answer too, through the Antigravity CLI or the older Gemini CLI.
- AIs that run on your own PC (beta): Ollama and LM Studio, with the model you choose. Nothing runs in the background while you don't ask.
- Go on asking about an answer, and find earlier questions again: in the search, under *Asked before*. They stay on this PC. You can delete them one by one or all at once, or switch them off.
- The main pill has a search field when it is open. You can also just start typing there.
- Drag an edge of the app pill to make it wider or narrower. Narrower puts the last apps behind the button with the dots, wider spreads the icons. Near its usual width it snaps back. The main pill can be resized the same way.
- Drag apps out of the box behind the dots onto the bar, and the other way round. The last app on the bar takes the free place in the box. Inside the box you can arrange them too. Holding an app over the dots opens the box.
- The search pill can open large, with your apps and recent files, or small, with only the field. Large is the choice for new users; whoever had it small keeps it small.

- A new tour shows what is new and the tricks that are easy to miss, like the volume of one app by scrolling over it. It opens once after this update, new users can start it at the end of the first setup, and it is always under *Settings → About*.

### Better

- The settings open out of the pill and go back into it, with the motion, speed, size, corners and colours you chose. Pages glide from one to the next.
- The grey highlight under the pointer glides from one item to the next everywhere: menus, settings, folders, search and the bar. It keeps up with the pointer at every speed setting, and no longer blinks at the lines and gaps between items. The outline for the keyboard glides too.
- The settings and the search have room on small screens.

### Fixed

- On a full bar a pill could disappear although there was room for it, and on a narrow screen the row could reach past the edge.
- The button that empties the search in the settings had the wrong word in Polish.
- Freely placed pills on a full bar no longer trade places because one of them has more to say.

## 0.5.1

### Better

- Every folder on the bar opens out of its pill, as smoothly as the main one, however many there are, whatever they show and however large their grid is. It opens where you clicked.
- Folders inside a folder open with a click, no longer by resting the pointer on them. So a right click gets to them as well.
- The right button works everywhere in an open folder: change the icon of a game or a folder right there, add a folder, or switch between icons and a list. After choosing an icon you are back where you were.
- A folder you put into one with icons shows icons too, and one that only holds other folders shows them in small.
- The folder pill no longer turns grey under the pointer, unless you switched that on.

### Fixed

- Icons no longer hang over the desktop while a folder or the main pill opens. They stay inside the panel.
- Where the bar has no room for the folder pill, opening a folder showed nothing.
- Pills that you placed yourself opened to the side when a neighbour had pushed them away.
- The bar no longer runs off a narrow screen because of a wide pill, a large gap between the pills, or a launcher without apps.

## 0.5.0

### New

- Folders in folders: an app folder can hold others, and opens as a list or as a grid of icons, 3×3, 4×4 or your own size. Drag things in it to arrange them, or into another folder. It suggests the games on this PC and the apps you use most.
- Ask right in the search: `/ai` and a question, or `/codex` and `/claude`. The answer comes from Codex or Claude Code, if you have one of them and are signed in there.
- Controls on hover: point at a running app on the bar to play, pause or skip what it plays, mute it, or close it, right above its windows. Made by T3NSHO.
- Buttons that programs bring themselves are there too, under the picture of their window: mute, deafen and hang up in Discord, for example. A program that was running before Smoove has to be started again once.
- The cover in the pill leads to the app that plays: Spotify, or the browser window with the video. The names next to it do the same once the pill is open.
- Report a bug without leaving Smoove, under *Settings → About*: write what happened, add up to three pictures, videos or logs, and send it. No account is needed, your name can stay empty, and you see everything that goes along. Only the maker of Smoove can read it.

### Better

- A single folder on the bar is a pill like all the others. It rises to the pointer, opens out of itself, and no longer shows its name in a bubble.
- Folders on the bar open with a click, not by pointing at them.
- A right click on the home icon leads to the settings too, not only to shutting down.
- Pills that were pushed aside while you arrange the bar go back to their own place.
- The grey behind an icon you point at is off, unless you switch it on in the settings.
- Icons of games and other programs are sharper.

### Fixed

- Smoove asks Windows itself for the Windows key now. While a program that runs as administrator is in front, as some games do, Smoove did not get to see the key before, and the Start menu of Windows opened.
- Smoove listens for the Windows key anew with every game, so it does not stay deaf after the computer was very busy.
- *End task* leaves other apps alone that share the same program.

## 0.4.0

### New

- App Folders: group apps, games, shortcuts, and web links into custom menus on the bar, with icon/label display options, custom glyphs or pictures, and paged scrolling.
- Smart search in App Folders: Flow-Launcher-style indexed search finds installed apps, games, `.exe` programs, and shortcuts across your folders and drives first — matching folder names, abbreviations, and typos — with a one-click switch to search all files when needed.
- Overhauled Notification Center: persistent notification history, app grouping, snooze, and native inline replies and actions.
- Interactive 0.4.0 feature tour: after updating, a short skippable walkthrough introduces App Folders, Smart Search, and Workspaces (also replayable anytime from *Settings → About*).
- *Minimize other windows when switching* in Workspaces (enabled by default, toggleable anytime) to keep your screen tidy when jumping between setups.

### Better

- Workspaces now show live restore progress with a Cancel button, a *Show on bar* button in the panel, and cleaner focus handoff to the saved front window.
- Hardened URI, HTTP, IPC, image, clipboard, updater, and shell launch paths.

### Fixed

- Workspaces no longer lose maximized windows across monitors or drift when the bar is at the top of the screen.
- Hidden splash screens no longer block workspace restoration from claiming the real app window.
- Case-insensitive app and executable fallback matching fixes workspaces failing to recognize already-open apps, and failed app launches report right away instead of waiting 40 seconds.
- Pressing Escape while renaming a workspace cancels the rename instead of closing the panel.

## 0.3.3

### Better

- Native Windows notification popups are hidden automatically while Smoove shows banners, so alerts appear only through Smoove. They are restored on exit, crash recovery, `--restore`, or when banners are turned off.
- Windows notifications arrive much faster (within ~250 ms instead of up to 1.5 s) with minimal idle overhead.
- Clicking a Snipping Tool notification in Smoove opens the recent screenshot directly in Snipping Tool for markup, and notifications with a hero image show its preview thumbnail.

### Fixed

- Snipping Tool notifications (`Win+Shift+S`, `PrintScreen`) are no longer hidden when Smoove banners are set to top-right.
- Back-to-back identical notifications with distinct Windows IDs (such as taking two screenshots in a row) are no longer dropped by the 4-second deduplicator.

## 0.3.2

### Fixed

- The selection border in Alt+Tab now moves right away instead of sliding between windows.
- Memory per app matches Windows Task Manager (private working set instead of commit size).
- Processor and network readings reset stale baselines after idle stretches or adapter switches, and top-CPU apps show live numbers instead of starting at 0%.
- Byte sizes use exact binary units so values like 954 MB no longer display as 0.9 GB.

## 0.3.1

### New

- Small fixes come by themselves. Soft patches, and versions that only raise the last number, arrive quietly while nobody is at the computer. You
  are only told about bigger ones, like 0.4. Every soft patch is listed on GitHub, and *Settings → About* shows which one you have, leads to the
  list, and can switch this off.

### Fixed

- An update no longer restarts Smoove while its settings are open.

## 0.3.0

### New

- The Windows key works in games: the bar and Start open over the game, and closing them brings you back to it. The pointer alone still calls
  nothing there. It can be switched off under *Settings → Games*.
- Back to default, on every page of the settings, and one button under *General* that resets everything. Both can be undone until Smoove is
  closed.
- Clear all notifications: always in sight in the notification centre, and in the menu of a right-click on the bar.
- The settings are a window of their own. It can be moved, minimised and left open while you try things out.
- Start can open above your apps, as in Windows, or out of the pill. Choose under *Settings → Start and search*.

### Better

- Smoove does much less while nothing happens. It used to ask Windows for all notifications every second and a half.
- More games are recognised, Minecraft among them. Launchers such as Steam, Epic Games and the Riot client no longer count as games, so the
  Windows key and the bar work there.
- A key opens its panel on the screen the pointer is on.
- Sums understand thousands: 5,000+500 is 5500, or 505 where decimals are written with a comma.
- Search finds names without their accents in more languages.
- Previews of windows come and go together with their panel.
- Which program uses the microphone is known on every version of Windows.

### Fixed

- The Windows key opened the Start menu of Windows while some ordinary programs were in front.
- Login codes are no longer written to the disk, unless you pin one.
- Telephone numbers are not taken for login codes, and codes that look like a year are found.
- Notifications that were cleared stay cleared.
- Icons in the background come back after Explorer has started again, their menus are no longer covered by the bar, and a middle click reaches
  them.
- The space for the bar comes back when Windows forgets it.
- Windows no longer turns on "do not disturb" because of Smoove.
- "Sun", "sat" and "wed" inside a sentence do not become dates, and prices do not become times.
- Repeating events in calendars fall on the right days in more cases.
- A program started as administrator keeps the arguments of its shortcut.
- Drawing on a screenshot works with newer versions of the Snipping Tool.
- Games from Steam appear only once in Start.
- A panel that is open while the resolution changes is closed properly.

Some of these fixes come from Smooth.

## 0.2.1

### New

- Only a launcher: the bar and the pill can show just the apps you chose, and nothing about which ones are open. Turn it on under
  Settings → Apps.
- The notification about a new version brings it with one click, and shows how far it has come.
- New versions can install themselves while you are away from the computer. This is off until you turn it on under Settings → About.
- Report a bug, in Settings → About and with a right-click on a pill. It opens a form on GitHub with the version filled in, and nothing is
  sent until you do.

### Better

- Switches, choices, sliders and volume bars glide to their new place.
- Rows that appear in the settings fade in.
- A pill that is being dragged follows the pointer without a jump, and eases into the middle and the ends.

### Fixed

- The pill with the music can be dragged like the others, also when all of them stand in one row.
- Pills can be dragged while the settings are open.
- The settings stay where you scrolled to when something is clicked. They used to jump to the top.

## 0.2.0

### New

- Workspaces: arrange your windows, save them, and one click brings them all back to their places. Apps that are closed are started.
  Right-click a pill, or search for "workspaces".
- Pills can stay where you drop them: one on the left, one in the middle, one on the right, and nothing between them. Turn it on under
  *Settings → Bar*.
- The corners of everything can be anything from round to square, and the space between the pills can be chosen.
- You decide what is inside the pill, and in which order: music, timer, apps, clipboard, lists and calendar.
- Your apps can be in the pill: a line to scroll through, with those you pin first and then the ones you use the most. The dock on the bar
  can stay or go.
- The Windows key can be locked with Ctrl+Alt+Win, or by itself while you play. Both are off until you turn them on under
  *Settings → Games*.

### Better

- A bar that hides by itself fades away smoothly as soon as the pointer leaves it.
- The width of the pill is now really its width.
- The settings are in order: appearance, bar, pill, apps and games each have a page of their own.
- Games are told apart from browsers and other programs more reliably.
- Smoove has its own icon, the house.

### Fixed

- SourceTree and other programs that show their progress on the taskbar no longer crash at their start. This fix comes from Smooth 0.5.0.

### Gone

- The island for GitHub activity, and everything about T3 Code.

## 0.1.0

The first version.

### New

- Quick settings can be arranged: drag tiles, resize them, add and remove them. The volume of every app can be one of them.
- Scroll over a running app on the bar to change its volume.
- Colours of your own for accent and glass, with a colour picker and an eyedropper.
- The settings can be searched, typos included.
- The bottom right corner shows the desktop, and a second click brings every window back where it was.
- Music and videos are found in any player or browser. Those you do not want in the pill can be ignored.
- A small house opens Start. Its door stands ajar under the pointer, and open while Start is.

### In the settings, if you like

- Search and clipboard as a floating field in the middle of the screen.
- Notifications in the top right corner, swiped away to the right, and an island of their own for the notification centre.
- A bar without the pill, or with a smaller or wider one.
