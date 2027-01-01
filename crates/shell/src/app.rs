//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg, Top};
use crate::overlay::{alone, Desk, Overlay, Panel, Scene, Screens, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use smooth_compose::glass::Shape;
use smooth_compose::{Bitmap, Gfx};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{AlertPlace, Config, Edge, Face, Glass, Hide, Island, Lang, MotionSpeed, MotionStyle, NotesPlace, Seat, Theme};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::shortcuts;
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::{audio, keys, media, net, notify, power, taskbar, tray, util, winkey, wins};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// Read the temperatures.
    Heat,
    /// How fast the VPN is, while its panel is open.
    Vpn,
    VpnAddress,
    /// Tunnels take a moment after the app said that it is done.
    VpnLook(u8),
    /// The plan for the fans could not be written.
    FanPlan,
    Minute,
    Second,
    /// The time until the PC shuts down.
    Shutdown,
    /// The seconds of the clock on the bar.
    Clock,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    /// Fallback cursor-at-edge watcher while hidden (immune to Z-order hijacking).
    Edge,
    Tip,
    /// Programs have said how far they are.
    Marks,
    /// The next value of a slider that is being dragged.
    Slide,
    /// A slider has been let go for a while, so what is reported counts again.
    Slid,
    /// A list has come to rest after the wheel.
    Rolled,
    /// Something that is being dragged has rested on an app.
    Carry,
    /// Is it still being dragged?
    Carried,
    /// What was dropped on the shelf goes to its place, and then is there.
    Falls,
    /// Show the tour, if nothing speaks against it.
    Tour,
    /// Open an app's right-click menu after waiting at most 100 ms for its recent files and tasks.
    AppMenu,
    /// Show a hovered preview window in its real place.
    Peek,
    /// Debounce wallpaper-driven A1 Windows accent updates (3 s).
    MatchAccent,
    /// 1-second countdown for the 15-second *Match Windows* trial.
    MatchTry,
    /// C6: Track Shift + cursor while an external window is being dragged (active only during drag).
    Zones,
    /// What is new in a big version, once the introduction is over.
    Notes,
    /// The picture in it goes on.
    Scene,
    /// Tell about a quicker way.
    Hint,
    /// Say that a small version is here, once somebody is there to see it.
    News,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    /// Debounced live folder smart search (Windows Search supplement / AllFiles fallback).
    /// Re-check Admin Helper availability shortly after launching one-time UAC prompt.
    AdminCheck,
    /// Debounced ADB device refresh on USB plug/unplug (`WM_DEVICECHANGE`).
    AdbRefresh,
    FolderSearch,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Limits,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    /// The overlays that were replaced can go.
    Replaced,
    /// Is this a good moment for a new version?
    Quiet,
    /// The window of the settings has been painted.
    Desk,
    /// They have flown to it from the pill: it can be seen, and then it takes them over.
    DeskOpen,
    DeskLand,
    /// They have left it, and it can go.
    DeskGone,
    Display,
    Trim,
    /// Has anybody written?
    Inbox,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
    DesktopPlace,
    DesktopHideCheck,
    /// Has the pointer left the bar it called?
    Leave,
    /// Have the windows of a workspace come?
    Spaces,
    /// Settle a restored split-screen window pair (same fast check as Workspaces).
    PairSettle,
    /// A snoozed notification is due again.
    Snooze,
    /// Stage Manager: wait briefly (non-blocking, max 64 ms) behind Frame 0 for `ShowWindowAsync(SW_SHOWMINNOACTIVE)`
    /// to actually hide outgoing windows before launching the GPU 3D flight (zero double-window freeze!).
    StageLaunch,
    /// Stage Manager: GPU 3D sideways flight reached its target -> restore & activate real incoming windows.
    StageFinish,
    /// Stage Manager: hold `fx_hwnd` solid until restored windows are genuinely presented on screen (zero blink!).
    StageWaitReady,
    /// Stage Manager: dissolve complete (or hard watchdog) -> hide `fx_hwnd` to restore DirectFlip/MPO.
    StageCleanup,
    StageStill,
    /// Stage Manager: smooth strip slide-out animation finished -> hide `strip_bg_hwnd`.
    StageStripHide,
    /// Fluid wall-clock `dt`-driven voice glow & trailing-silence frame tick (0% CPU at idle).
    VoiceFrame,
    /// Periodic 2–3 hour hidden-feature & shortcut tip timer.
    HiddenTip,
    /// 1-second countdown for the 5-second safety guard on the one-time bar customizer prompt.
    BarPrompt,
    /// One-shot timer that clears the Settings section highlight glow (zero idle polling).
    SettingFocus,
}

struct PendingStageLaunch {
    monitor: isize,
    dur: Duration,
    tucks: Vec<isize>,
    started: Instant,
    sync_strip_on_launch: bool,
}

/// A still picture of each screen stays in front while the windows behind it get their sizes.
struct StageStill {
    screens: Vec<isize>,
    /// What was asked of them. Slow apps are not that size yet when they are looked at.
    sized: std::collections::HashMap<isize, Rect>,
    /// What is done once the windows are ready.
    then: smooth_core::stage::StageActions,
    drawn: std::sync::Arc<std::sync::atomic::AtomicBool>,
    since: Instant,
    /// Everything is where it belongs; what was put away may still have to disappear.
    done: Option<Instant>,
}

struct PendingStageWait {
    monitor: isize,
    hwnds: Vec<isize>,
    places: Vec<(isize, Rect)>,
    focus: Option<isize>,
    since: Instant,
    fading: bool,
    /// The windows have drawn themselves.
    drawn: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct PendingStageTransition {
    monitor: isize,
    restore: Vec<isize>,
    focus: Option<isize>,
    place: Vec<(isize, Rect)>,
    /// Screen-space landing rects for incoming windows without a pre-captured snapshot (frozen before `restore_silent`).
    unfrozen_land: Vec<(isize, Rect)>,
    /// First outgoing window handle so aborting mid-flight can cleanly revert `active[monitor]`.
    prev_active_hint: Option<isize>,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
    retries: u8,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long the pointer may slip off a bar that hides by itself.
const LEAVE: Duration = Duration::from_millis(12);
/// How long a game may stay in front after the Windows key was pressed in it.
const CALLED: Duration = Duration::from_millis(600);
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 60 * 60_000;
/// Seconds without the mouse and the keyboard after which nobody is at the computer.
const AWAY: u32 = 60;
/// How long the tour waits after a game, or while something else is open, in milliseconds.
const TOUR_AFTER_GAME: u64 = 20_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub spaces: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
    pub folders: bool,
    pub notes: bool,
    pub talks: bool,
    pub models: bool,
    pub habits: bool,
    pub run: bool,
    pub emoji: bool,
    pub shelf: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub power: Sender<power::Pick>,
    pub stats: Sender<crate::jobs::StatsReq>,
    pub clips: Sender<()>,
    pub preview: Sender<(u64, String, u32)>,
    pub preview_media: Option<Sender<os::preview_media::MediaCmd>>,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
    /// Open the introduction immediately after handing over from first-run install.
    pub open_tour: bool,
    /// Open Phone Mirroring panel immediately on launch (`--phone-mirror`).
    pub open_phone_mirror: bool,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Screens,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    pub reels: crate::live::Reels,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    // The pointer and the keyboard.
    /// When a slider last set something.
    pub slid: Option<Instant>,
    /// What was reported of the sound while a slider was held.
    heard: Option<audio::Sound>,
    /// Monotonic generation for async power scheme / overlay updates so stale refreshes never snap back.
    pub power_gen: u64,
    /// The song that was just moved to another place.
    pub sought: Option<String>,
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Where the pointer was when a hidden bar last looked for it, and since when.
    moved: ((i32, i32), Instant),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// The box with the other apps was closed by a click on the dots, and the pointer has not left them since.
    pub dots_shut: bool,
    /// Files have just pushed this from the first place in the search.
    pub just_first: Option<(Instant, Hit)>,
    /// When the search was left with something in it, and whether that was a talk. Never written down anywhere.
    pub search_left: Option<(Instant, bool)>,
    /// When a talk that was read was left.
    pub talk_left: Option<Instant>,
    /// An AI has answered while nobody was looking.
    pub unseen: bool,
    /// Whose keyboard it was before a panel took it.
    pub before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back, and when the pointer left its area (for Windows-like leave grace).
    pub revealed: Option<isize>,
    revealed_left: Option<Instant>,
    /// Screens with a game on top, whoever has the keyboard. The pointer alone does not call the bar there.
    pub played: Vec<isize>,
    pub game: bool,
    /// User manually toggled Win-key lock via Ctrl+Alt+Win.
    pub manual_win_locked: bool,
    /// Temporary in-game override when toggling Ctrl+Alt+Win while a game is focused; clears on exit.
    pub game_win_override: Option<bool>,
    /// When the Windows key was pressed in a game, for as long as what it opened is there.
    pub(crate) called: Option<Instant>,
    /// Somebody can see what we draw: the display is on and nobody has to log in.
    pub visible: bool,
    display_on: bool,
    locked: bool,
    listening: bool,
    used: (String, i64),
    /// The last notification shown (id, aumid, text, when).
    said: (u32, String, String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub bringing: Option<crate::spaces::Bringing>,
    pub pair_restore: Option<crate::spaces::PairRestore>,
    /// The number of the last question to an AI, and what holds the tool while it answers.
    pub asked: u64,
    pub asking: Option<std::sync::Arc<os::child::Leash>>,
    /// True after the user clicks "Unload now" so `LocalIdle::Always` respects manual unload until next question or setting toggle.
    pub ai_manually_unloaded: bool,
    pub switch_all: Vec<isize>,
    /// True MRU window history (front = most recently focused) for deterministic fast Alt+Tab & Alt+Caps Lock.
    pub mru_wins: Vec<isize>,
    /// Most recent Alt+Tab switch `(prev_fg, target, at)` so rapid back-to-back taps toggle cleanly
    /// even before Win32 finishes updating `GetForegroundWindow()`.
    pub last_switch: Option<(isize, isize, Instant)>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// Films nobody was told about yet.
    clips: Vec<String>,
    clip_pictures: Vec<String>,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    pub carry: Option<crate::carry::Carry>,
    /// Where the pill was before a drag turned it to the shelf.
    pub tab_was: Option<HomeTab>,
    /// The switcher stays open without Alt.
    pub staying: bool,
    pub walking: Option<crate::input::Walk>,
    marks_new: HashMap<isize, smooth_platform::buttons::Mark>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    /// The colours have changed.
    recolour: bool,
    /// The settings have the keyboard, and where their window was last.
    pub desk_active: bool,
    desk_at: Option<(i32, i32)>,
    /// Overlays whose place others have taken.
    replaced: Vec<Overlay>,
    /// What the settings are about to grow out of, and on which screen.
    launch: Option<(isize, Shape)>,
    /// Windows the settings have just left, with nothing in them.
    old_desks: Vec<(isize, Overlay)>,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    pub memory: Memory,
    /// Nobody has asked for the version that is being fetched.
    by_itself: bool,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    /// Where a colour picked from the screen goes; `None` copies it.
    pub picker_target: Option<ColorKind>,
    /// The settings page to return to after picking a file or a colour.
    pub reopen_settings: Option<Page>,
    /// Return to `What::Folders` after picking an item or custom icon.
    pub reopen_folders: bool,
    /// Return to the menu of a folder after choosing an icon there: the one on the bar, and the one in it that was open.
    pub reopen_menu: Option<(u64, Option<u64>)>,
    /// For double and triple clicks in text fields.
    pub last_text_click: Option<(Instant, Field, f32, u8)>,
    pub last_said_click: Option<(Instant, Said, f32, f32, u8)>,
    /// True while system or per-process stats are seeding a fresh baseline.
    stats_warming: bool,
    /// Live SmooveDrop (LocalSend v2) UDP multicast + HTTPS/HTTP engine (running only when enabled).
    /// Reads the temperatures while somebody wants them.
    pub(crate) heat: Option<std::sync::mpsc::Sender<()>>,
    pub(crate) fan_line: Option<os::fans::Line>,
    pub smoovedrop: Option<os::lanshare::SmooveDropService>,
    /// Live Media Foundation webcam session (open ONLY while Camera Mirror UI is visible).
    pub camera: Option<os::camera::CameraSession>,
    /// Snoozed notifications waiting to return.
    pub snoozed: Vec<(Instant, notify::Note)>,
    /// The tour is still to be shown: it waits for the end of a game, or one has closed it.
    tour_due: bool,
    /// The privacy text is still to be shown.
    privacy_due: bool,
    pub coach: crate::coach::Coach,
    /// What `run.trial` will be once a new user has accepted: until then nothing in Windows is touched.
    waits: Option<bool>,
    quit: bool,
    /// The window manager this copy draws through, and since when this copy runs.
    drawn_by: (u32, Instant),
    /// Another copy starts as soon as this one has left.
    again: bool,
    /// Hand over to `%LOCALAPPDATA%\Programs\Smoove\smoove.exe` on exit; `true` opens the tour there.
    install_handover: Option<bool>,
    /// Loading recent files and tasks for an app's right-click menu.
    jump_seq: u64,
    jump_inflight: Option<(u64, String)>,
    jump_ready: Option<(u64, String, smooth_platform::jump::JumpList)>,
    jump_pending: Option<(u64, String, isize, f32, f32)>,
    peek: crate::peek::Peek,
    peek_state: smooth_core::peek::PeekState,
    /// Suppress WM_SETTINGCHANGE echo right after Smoove updates Windows' accent/theme (one-direction rule).
    match_win_echo: Option<Instant>,
    /// What Windows was told to play, and whether that was the quiet kind.
    sounds_done: Option<(smooth_core::sounds::Sounds, bool)>,
    /// Deferred Unicode text insertion (C3 Emoji) without touching the clipboard: `(text, target_hwnd, since, focused_at)`.
    unicode_paste: Option<(String, isize, Instant, Option<Instant>)>,
    /// C6: Active external window move/size drag state + translucent glass zone overlay.
    zone_drag: Option<isize>,
    zone_target: Option<Rect>,
    zone_overlay: os::snap_zones::ZoneOverlay,
    /// C4: Hold-vs-tap state machine and request sequence for Smoove Preview.
    pub preview_hold: smooth_core::preview::HoldState,
    preview_seq: u64,
    preview_probe_seq: u64,
    /// D: Desktop-anchored glass widgets (Clock, Weather, Music).
    desktop_widgets: crate::desktop_widgets::DesktopWidgetHost,
    /// StageFlow: per-monitor focus stages + floating 3D-tilted edge strip & sideways animator.
    pub stage_mgr: smooth_core::stage::StageManager,
    stage_host: crate::stage::StageStripHost,
    stage_hover: Option<(isize, u64)>,
    stage_reveal: Option<isize>,
    /// Local voice assistant runtime handles.
    pub voice_seq: u64,
    pub voice_recorder: Option<os::voice::Recorder>,
    pub voice_wake: Option<os::voice::WakeListener>,
    pub voice_wake_busy: bool,
    pub voice_ai_ask_id: Option<u64>,
    pub voice_duck: Option<os::voice::MediaDuckGuard>,
    pub voice_last_frame: Option<Instant>,
    pub voice_dl_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Last non-Smoove foreground window captured when Voice starts (for "maximize it" / "close it" / "snap it left").
    pub voice_target_hwnd: isize,
    /// Clean spoken user text to display in AI chat instead of the internal `level2_prompt` JSON wrapper.
    pub voice_display_prompt: Option<String>,
    /// Active TTS playback handle & offline Piper download cancel token.
    pub tts_handle: Option<os::voice::TtsHandle>,
    pub tts_dl_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    stage_reveal_left: Option<Instant>,
    stage_dwell: Option<(isize, Instant)>,
    stage_dragging: Option<(isize, u64)>,
    stage_flying_out: Vec<isize>,
    stage_just_landed: Vec<isize>,
    stage_launch: Option<PendingStageLaunch>,
    stage_anim: Option<PendingStageTransition>,
    stage_wait: Option<PendingStageWait>,
    stage_still: Option<StageStill>,
    /// The games and fullscreen windows that were already open when the running switch began, and until when that counts.
    /// Putting the front window away makes Windows activate the next one, which is the game: that is not the player going
    /// back to it, so it neither ends the switch nor starts game mode.
    stage_behind: Option<(Instant, Vec<isize>)>,
    stage_win_drag: Option<(isize, Option<smooth_core::stage::WindowGeometry>, Option<isize>)>,
    stage_in_flight: Vec<isize>,
    /// Windows currently mid-flight or waking up asynchronously via `restore_silent` (prevents `windows()` from evicting `active[mon]`).
    stage_pending_restore: Vec<(isize, Instant)>,
    /// Windows currently minimizing asynchronously via `tuck_silent` (prevents `windows()` from re-promoting them).
    stage_pending_tuck: Vec<(isize, Instant)>,
    /// Short post-transition window ignoring stale async `EVENT_SYSTEM_FOREGROUND` echoes during rapid clicks.
    stage_focus_guard: Option<Instant>,
    /// Frozen BGRA screen snapshots captured right before tucking windows (max ~5 strip windows; freed on restore/disengage).
    stage_snapshots: HashMap<isize, Rc<Bitmap>>,
    /// Windows parked off-screen when optional `stage.live_previews` is on: `hwnd -> (orig_monitor, orig_vis_rect, orig_maximized)`.
    pub(crate) stage_offscreen: HashMap<isize, (isize, Rect, bool)>,
    /// Timestamp of each window's most recent `restore_silent` so rapid re-tucks don't BitBlt a half-painted frame.
    stage_last_restore: HashMap<isize, Instant>,
    /// Last StageFlow switch `(monitor, group_id, at)` to coalesce insane rapid duplicate clicks.
    stage_last_switch: Option<(isize, u64, Instant)>,
    /// Unfiltered StageFlow stages captured when Alt+Tab opened in StageFlow mode.
    pub switch_stages_all: Vec<SwitchStage>,
    /// Set briefly when StageFlow is turned off automatically by opening a saved Workspace.
    pub stage_off_for_workspace: bool,
    /// Set briefly when StageFlow is turned on automatically by opening a StageFlow Workspace.
    pub stage_for_workspace: bool,
    /// Monitors whose Stage Strip is currently shown on screen (used for snapshot strip-occlusion gating).
    stage_strip_visible: HashSet<isize>,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

impl App {
    pub fn new(mut run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = Config::load(&file("config.toml"));
        let memory: smooth_core::release::Memory = store::load(&crate::update::memory_file());
        let known = memory.privacy >= smooth_core::privacy::VERSION;
        // The checks have no time to read, unless they are about this.
        let asks = !run.hands_off || std::env::var_os("SMOOVE_ASK").is_some();
        let waits = (asks && !known && !cfg.general.welcomed).then_some(run.trial);
        run.trial |= waits.is_some();
        // Hide Explorer's taskbar immediately before building anything so there is zero flash at boot.
        if !run.trial && cfg.general.replace_taskbar {
            taskbar::hide();
        }
        if !run.trial && !run.hands_off && cfg.alerts.place != AlertPlace::Off {
            notify::set_suppress_banners(true);
        }
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.spaces = store::load(&file("spaces.json"));
        smooth_core::spaces::repair(&mut st.spaces);
        st.folders = smooth_core::folders::load(&file("folders.json"));
        st.note_store = store::load(&file("notes.json"));
        st.note_store.repair();
        st.sync_notes_view();
        st.talks = store::load(&file("talks.json"));
        st.talks.trim();
        st.models = store::load(&file("ai-models.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        // Older versions wrote login codes down.
        let codes = st.stash.forget_codes();
        st.screen = store::load(&file("screen.json"));
        st.run_history = store::load(&file("run.json"));
        st.emoji_history = store::load(&file("emoji.json"));
        st.shelf = store::load(&file("shelf.json"));
        st.battery = power::battery();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes)),
            light: power::brightness(link.post(Msg::Screens)),
            power: power::schemes(link.post(Msg::Schemes)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            preview: jobs::preview_service(&link),
            preview_media: None,
            loader: Loader::new(&link),
        };
        if !st.cfg.home.media_disabled.is_empty() {
            let _ = to.media.send(media::Cmd::Ignore(st.cfg.home.media_disabled.clone()));
        }
        st.night_light = power::night_light().unwrap_or(false);
        let _ = to.power.send(power::Pick::Refresh(0));
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: Screens::default(),
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved { stash: codes, ..Default::default() },
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            reels: Default::default(),
            used_up: HashMap::new(),
            slid: None,
            heard: None,
            power_gen: 0,
            sought: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            moved: ((0, 0), Instant::now()),
            switch_cursor: None,
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            dots_shut: false,
            just_first: None,
            search_left: None,
            talk_left: None,
            unseen: false,
            before: 0,
            passing: None,
            active: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            revealed_left: None,
            played: vec![],
            game: false,
            manual_win_locked: false,
            game_win_override: None,
            called: None,
            visible: true,
            display_on: true,
            locked: false,
            listening: false,
            used: (String::new(), util::now()),
            said: (0, String::new(), String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            starting: vec![],
            bringing: None,
            pair_restore: None,
            asked: 0,
            asking: None,
            ai_manually_unloaded: false,
            switch_all: vec![],
            mru_wins: vec![],
            last_switch: None,
            pasting: None,
            flight: None,
            shots: Default::default(),
            clips: vec![],
            clip_pictures: vec![],
            sketch: None,
            taking: None,
            carry: None,
            tab_was: None,
            staying: false,
            walking: None,
            marks_new: Default::default(),
            reveal: false,
            recolour: false,
            desk_active: false,
            desk_at: None,
            replaced: vec![],
            launch: None,
            old_desks: vec![],
            apps_at: None,
            apps_again: vec![],
            memory,
            by_itself: false,
            pins_were: vec![],
            picker_target: None,
            reopen_settings: None,
            reopen_folders: false,
            reopen_menu: None,
            last_text_click: None,
            last_said_click: None,
            stats_warming: false,
            heat: None,
            fan_line: None,
            smoovedrop: None,
            camera: None,
            snoozed: vec![],
            quit: false,
            drawn_by: (wins::window_manager(), Instant::now()),
            again: false,
            install_handover: None,
            jump_seq: 0,
            jump_inflight: None,
            jump_ready: None,
            jump_pending: None,
            peek: crate::peek::Peek::default(),
            peek_state: smooth_core::peek::PeekState::Idle,
            match_win_echo: None,
            sounds_done: None,
            unicode_paste: None,
            zone_drag: None,
            zone_target: None,
            zone_overlay: Default::default(),
            preview_hold: Default::default(),
            preview_seq: 0,
            preview_probe_seq: 0,
            desktop_widgets: Default::default(),
            stage_mgr: {
                let mut m = smooth_core::stage::StageManager::new();
                m.set_app_stage_memory(store::load(&file("stage_sizes.json")));
                m
            },
            stage_host: crate::stage::StageStripHost::default(),
            stage_hover: None,
            stage_reveal: None,
            stage_reveal_left: None,
            stage_dwell: None,
            stage_dragging: None,
            stage_flying_out: Vec::new(),
            stage_just_landed: Vec::new(),
            stage_launch: None,
            stage_anim: None,
            stage_wait: None,
            stage_still: None,
            stage_behind: None,
            stage_win_drag: None,
            stage_in_flight: Vec::new(),
            stage_pending_restore: Vec::new(),
            stage_pending_tuck: Vec::new(),
            stage_focus_guard: None,
            stage_snapshots: HashMap::new(),
            stage_offscreen: HashMap::new(),
            stage_last_restore: HashMap::new(),
            stage_last_switch: None,
            switch_stages_all: Vec::new(),
            stage_off_for_workspace: false,
            stage_for_workspace: false,
            stage_strip_visible: HashSet::new(),
            voice_seq: 0,
            voice_recorder: None,
            voice_wake: None,
            voice_wake_busy: false,
            voice_ai_ask_id: None,
            voice_duck: None,
            voice_last_frame: None,
            voice_dl_cancel: None,
            voice_target_hwnd: 0,
            voice_display_prompt: None,
            tts_handle: None,
            tts_dl_cancel: None,
            tour_due: false,
            privacy_due: false,
            coach: crate::coach::Coach::new(store::load(&file("habits.json"))),
            waits,
        };
        a.st.privacy = (a.memory.privacy, a.memory.privacy_at);
        a.st.new_here = a.waits.is_some();
        a.st.seen.clone_from(&a.memory.seen);
        a.st.can_install = !run.trial && !run.hands_off && crate::install::should_offer_install();
        a.st.want_install = a.st.can_install;
        a.desktop_widgets.set_post(a.link.post(Msg::DesktopWidget));
        a.stage_host.set_post(a.link.post(Msg::Stage));
        a.tidy();
        a.look();
        a.build(None)?;
        // Draw and present the first frame immediately before starting slower background scans.
        let _ = a.settle();
        a.windows();
        a.look_around();
        a.take_over();
        if a.st.cfg.bar.stage.enabled && !a.run.trial && !a.run.hands_off && !a.game && a.played.is_empty() {
            a.stage_engage();
        }
        a.init_kbd();
        a.sync_match_windows(true);
        // Everything else arrives while the bar is already on screen.
        wins::warm_game_store();
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        // Automatic checks bring films of their own.
        if let Some(dir) = if run.hands_off { std::env::var_os("SMOOVE_CLIPS").map(Into::into) } else { os::captures::folder() } {
            os::captures::watch(dir, a.link.post(Msg::Clip));
        }
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        // Warm local/cloud AI tool & model discovery on startup so pressing Win immediately knows what is installed!
        jobs::ai_tools(&a.link, &a.st.cfg.search.places);
        jobs::ai_models(&a.link);
        if !a.run.trial && !a.run.hands_off && !a.game && a.st.cfg.search.local_idle == smooth_core::config::LocalIdle::Always {
            if let Some(model) = a.preferred_ollama_model() {
                jobs::update_local_idle(&a.link, smooth_core::config::LocalIdle::Always, Some(model));
            }
        }
        if !a.run.trial && !a.run.hands_off && a.shelf_known() {
            let used: Vec<String> = a.st.shelf.items.iter().map(|i| i.path.clone()).collect();
            util::thread_sta("shelf-tidy", move || {
                let left = crate::incoming::orphans(&used);
                if !left.is_empty() {
                    smooth_platform::shell_menu::recycle_quietly(&left);
                }
            });
        }
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Limits, Tick::Look, Tick::Inbox] {
            a.at(t, now);
        }
        a.arrived();
        a.voice_refresh_status();
        a.sync_wake_listener();
        a.schedule_hidden_tip();
        a.sync_smoovedrop();
        crate::vpn::detect(&a.link);
        a.sync_fans(false);
        a.fans_left();
        jobs::check_admin_helper(&a.link);
        if a.st.cfg.general.welcomed && !a.memory.migrated_hide_covered {
            a.memory.migrated_hide_covered = true;
            let _ = smooth_core::store::save(&crate::update::memory_file(), &a.memory);
            if a.st.cfg.bar.face.hide == Hide::Always {
                a.st.cfg.bar.face.hide = Hide::Covered;
                a.unsaved.config = true;
                a.after(Tick::Save, 400);
                a.notify_self(
                    "hide-covered-migration",
                    tr("Bar hiding updated to Covered"),
                    tr("Your bar now stays visible on empty desktop and hides only when a window covers it. Change anytime in Settings → Bar."),
                    8,
                    To::SelfToggle,
                    None,
                );
            }
        }
        if a.waits.is_some() {
            a.open(What::Privacy(false), None, None);
        } else if !a.st.cfg.general.welcomed && asks {
            a.open(What::Welcome(0), None, None);
        } else if run.open_tour {
            a.open(What::Tour(0), None, None);
        } else if run.open_phone_mirror {
            a.st.home_tab = HomeTab::Phone;
            a.open(What::Home, None, None);
            jobs::adb_devices(&a.link);
        } else if asks && !known {
            // The bar works all the while; nobody is kept from it by a text.
            a.privacy_due = true;
            a.after(Tick::Tour, 5000);
        } else {
            a.maybe_show_bar_prompt();
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty != 0 {
            if std::mem::take(&mut self.recolour) {
                self.restyle();
            }
            if self.dirty != topic::PLACE {
                self.aside();
                self.sync_sounds();
            }
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        // Something else has opened, or a window was clicked. Every key would still go to the switcher.
        if self.staying && self.panel() != Some(&What::Switcher) {
            self.end_switch();
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in self.screens.every_mut() {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        let paint = |a: &mut App, dirty: u32| {
            let mut ok = true;
            for s in &mut a.screens {
                ok &= s.refresh(&a.st, a.motion, &a.shown, dirty).is_ok();
            }
            if let (Some(d), Some(p)) = (&mut a.screens.desk, a.shown.desk) {
                ok &= d.refresh_desk(&a.st, a.motion, p, &a.shown, dirty).is_ok();
            }
            ok
        };
        // The graphics device can be taken away at any time: a driver update, a crash, sleep, or RDP/DWM reset.
        if !paint(self, dirty) && self.gfx.recover_forced(true) {
            self.restyle();
            paint(self, topic::ALL);
            if self.st.cfg.bar.stage.enabled && !self.game {
                self.stage_sync_strips();
            }
        }
        if self.st.settings_focus_pending && self.shown.desk.is_some() {
            self.st.settings_focus_pending = false;
        }
        if dirty == topic::PLACE {
            // A step of a drag. Letting go looks at everything again.
            return;
        }
        self.launch_desk();
        self.shown.still = None;
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.sync_desktop_widgets();
        self.demand();
        // Whatever was painted has filled the buffers of Direct2D again: the clock, a new song, a bar that has come up.
        if !self.waiting(Tick::Trim) {
            self.after(Tick::Trim, TRIM);
        }
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    pub(crate) fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        self.heat_demand(widget, bar);
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network);
        let hovering_dl = matches!(self.panel(), Some(What::Windows(id)) if self.st.download_info(id).is_some());
        let any_marks = self.st.cfg.bar.marks && self.has_active_progress();
        let stats = widget.is_some_and(|i| measured(&i)) || bar && self.st.faces().any(|f| f.order.iter().any(measured)) || hovering_dl || any_marks;
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: processor load and top-CPU need two fresh looks.
            self.after(
                Tick::Stats,
                if self.stats_warming || !self.st.stats.ready {
                    250
                } else if widget.is_some() || hovering_dl {
                    1000
                } else if any_marks {
                    1500
                } else {
                    2000
                },
            );
        } else if !stats {
            self.stats_warming = false;
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        let awake_timed = self.st.keep_awake && self.st.keep_awake_until.is_some();
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if left.is_zero() { 1 } else { ms });
        } else if (home && playing) || awake_timed {
            self.after(Tick::Second, 1000);
        }
        // Seconds cost a picture each, so only while somebody can see them.
        let seen = self.st.cfg.general.seconds && self.visible && !self.game && bar && self.screens.iter().any(|s| s.side == Side::Here && self.st.face(s.m.id).order.contains(&Island::Status));
        if !seen {
            self.cancel(Tick::Clock);
        } else if !self.waiting(Tick::Clock) {
            self.after(Tick::Clock, 1000 - util::millis() + 2);
        }
        if let Some(s) = &self.st.shutdown {
            let wait = smooth_core::shutdown::wait(s.left().as_millis() as i64);
            self.after(Tick::Shutdown, wait);
        }
        // When does something shown for a moment run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.lock_pill.map(|(_, _, t)| t), self.st.app_mixer.as_ref().map(|m| m.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)]
            .into_iter()
            .flatten()
            .chain(self.st.toasts.iter().map(|t| t.until));
        if let Some(t) = ends.filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave(&self.st));
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], Duration::from_millis(250));
                }
            }
        }
        // Run the edge-watcher on desktop auto-hide screens, non-focused fullscreen screens (e.g. a borderless game
        // sitting in the background while another monitor is focused), or occluded StageFlow edges — never while
        // a game is actively focused (`self.game` or `self.played`).
        let hidden_edge = self.visible
            && !self.game
            && !self.run.hands_off
            && (self.screens.iter().any(|s| s.side != Side::Here && !self.st.floating(s.m.id) && !self.played.contains(&s.m.id)) || self.stage_needs_edge_watch());
        if hidden_edge && !self.waiting(Tick::Edge) {
            self.watch_edge();
        } else if !hidden_edge {
            self.cancel(Tick::Edge);
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Minute => {
                self.st.now = util::local_now();
                self.places();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                crate::voice_engine::reap_idle_warm_whisper();
                self.st.voice_warm = crate::voice_engine::is_warm_whisper_running();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                if self.st.keep_awake {
                    if let Some(until) = self.st.keep_awake_until {
                        if until <= Instant::now() {
                            self.st.keep_awake = false;
                            self.st.keep_awake_until = None;
                            self.st.keep_awake_total = 0;
                            power::set_keep_awake(false, true);
                            self.say(tr("Keep Awake finished"), "");
                            self.dirty |= topic::PILL | topic::VIEW;
                        } else {
                            self.dirty |= topic::PILL | topic::VIEW;
                        }
                    }
                }
                self.dirty |= topic::TIMER | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Clock => {
                self.st.now = util::local_now();
                self.dirty |= topic::SECONDS;
            }
            Tick::Shutdown => self.shutdown_comes(),
            Tick::Stats => {
                use crate::jobs::{StatsReq, StatsTop};
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory)) => StatsTop::Memory,
                    Some(What::Widget(Island::Cpu)) => StatsTop::Cpu,
                    Some(What::Widget(Island::Network)) => StatsTop::Network,
                    _ => StatsTop::None,
                };
                let hovering_win = matches!(self.shown.panel.as_ref().map(|p| &p.what), Some(What::Windows(_)));
                let scan_downloads = self.st.cfg.bar.marks && (hovering_win || self.has_active_progress() || self.st.stats.down >= smooth_core::stats::NET_TOP_THRESHOLD_BPS);
                let _ = self.to.stats.send(StatsReq { top, scan_downloads });
            }
            Tick::Pill => {
                let now = Instant::now();
                let hovering_banner = matches!(self.hover, Some((_, Slot::Banner(_), _))) || matches!(self.grab, crate::input::Grab::Banner { .. });
                let editing_uid = match self.st.field {
                    Some(Field::NoteReply(uid, _)) => Some(uid),
                    _ => None,
                };
                if hovering_banner {
                    for t in &mut self.st.toasts {
                        if t.until <= now {
                            t.until = now + Duration::from_secs(2);
                        }
                    }
                } else {
                    for t in &mut self.st.toasts {
                        if editing_uid.is_some_and(|u| u == t.note.uid) && t.until <= now {
                            t.until = now + Duration::from_secs(5);
                        }
                    }
                    self.st.toasts.retain(|t| t.until > now);
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                let holding_mixer = matches!(self.hover, Some((_, Slot::Tip, _))) || matches!(self.grab, crate::input::Grab::Slide(Slide::AppMixer(_), ..));
                if self.st.app_mixer.as_ref().is_some_and(|m| m.until <= now) {
                    if holding_mixer {
                        if let Some(m) = &mut self.st.app_mixer {
                            m.until = now + Duration::from_millis(900);
                        }
                    } else {
                        self.st.app_mixer = None;
                        self.dirty |= topic::VIEW;
                    }
                }
                if self.st.lock_pill.is_some_and(|(_, _, t)| t <= now) {
                    self.st.lock_pill = None;
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => {
                self.go_on_pasting();
                self.go_on_typing_unicode();
            }
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_at_the_drawing();
                self.look_around();
                if !self.game {
                    // Explorer can lose the space for the bar without a word; never touch appbar strips on fullscreen monitors.
                    for s in &mut self.screens {
                        if !self.covered.contains(&s.m.id) {
                            s.check_strip(&self.st);
                        }
                    }
                }
                self.after(Tick::Look, 500);
            }
            Tick::Cover => {
                if !self.run.trial && self.st.cfg.general.replace_taskbar && !self.game {
                    taskbar::cover();
                    self.raise();
                }
            }
            Tick::Edge => {
                if self.visible && !self.game && !self.run.hands_off {
                    self.stage_check_edge();
                    let button_down = win::down(windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON) || win::down(windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON);
                    let (cx, cy) = self.pointer();
                    let hit_id = if button_down {
                        None
                    } else {
                        self.screens.iter().find_map(|s| {
                            if s.side == Side::Here || self.st.floating(s.m.id) || self.played.contains(&s.m.id) || !self.at_edge(s) {
                                return None;
                            }
                            let (ux, uy) = s.point(cx - s.m.x, cy - s.m.y);
                            if s.desktop_rect(&self.st).is_some_and(|r| r.contains(ux, uy)) || matches!(s.hit(&self.st, ux, uy), Some((Slot::Desktop | Slot::Banner(_), _))) {
                                return None;
                            }
                            Some(s.m.id)
                        })
                    };
                    if let Some(id) = hit_id {
                        self.reveal_on(id);
                    }
                    let want_more = self.screens.iter().any(|s| s.side != Side::Here && !self.st.floating(s.m.id) && !self.played.contains(&s.m.id)) || self.stage_needs_edge_watch();
                    if want_more && hit_id.is_none() {
                        self.watch_edge();
                    }
                }
            }
            Tick::Tip => self.show_tip(),
            Tick::Tour => self.begin_tour(),
            Tick::AppMenu => {
                if let Some((_, id, monitor, x, y)) = self.jump_pending.take() {
                    self.st.jump_list = None;
                    self.open_menu(What::Menu(Menu::App(id)), monitor, x, y);
                }
            }
            Tick::Peek => {
                let target = match self.peek_state {
                    smooth_core::peek::PeekState::Waiting(h) | smooth_core::peek::PeekState::Showing(h) => Some(h),
                    smooth_core::peek::PeekState::Idle => None,
                };
                let ctx = self.peek_ctx(target);
                let step = smooth_core::peek::timer_fired(&mut self.peek_state, ctx);
                self.apply_peek(step);
            }
            Tick::MatchAccent => self.apply_match_accent_now(),
            Tick::MatchTry => {
                if let Some((prev, left)) = self.st.match_try.clone() {
                    if left <= 1 {
                        self.st.match_try = None;
                        self.set(|c| c.look.match_win = prev);
                    } else {
                        self.st.match_try = Some((prev, left - 1));
                        self.dirty |= topic::VIEW;
                        self.later(Tick::MatchTry, 1000);
                    }
                }
            }
            Tick::Zones => self.step_zones(),
            Tick::Notes => self.show_notes(),
            Tick::Scene => self.next_beat(),
            Tick::Hint => self.say_hint(),
            Tick::Slide => self.slide_on(),
            Tick::Slid => {
                self.sought = None;
                if let Some(s) = self.heard.take() {
                    self.message(Msg::Sound(s));
                }
            }
            Tick::Rolled => {
                for s in self.screens.every_mut() {
                    s.rest(&self.st, self.motion);
                }
            }
            Tick::News => self.tell_news(),
            Tick::Marks => {
                let now_ms = self.drawn_by.1.elapsed().as_millis() as u64;
                for (h, k) in std::mem::take(&mut self.marks_new) {
                    if k == Default::default() {
                        self.st.marks.remove(&h);
                        self.st.mark_exes.remove(&h);
                        continue;
                    }
                    if !self.st.mark_exes.contains_key(&h) {
                        if let Some(exe) = self.st.wins.iter().find(|w| w.hwnd == h && !w.exe.is_empty()).map(|w| w.exe.clone()).or_else(|| wins::process_exe_for_window(h)) {
                            self.st.mark_exes.insert(h, exe);
                        }
                    }
                    if let os::buttons::Progress::Normal(frac) = k.progress {
                        let resolved_id = self.st.owner.get(&h).cloned().or_else(|| {
                            let exe = self.st.mark_exes.get(&h)?;
                            self.st
                                .tasks
                                .iter()
                                .find(|t| {
                                    t.windows.iter().any(|wh| self.st.wins.iter().any(|w| w.hwnd == *wh && w.exe.eq_ignore_ascii_case(exe)))
                                        || self.st.app(&t.id).is_some_and(|a| !a.target.is_empty() && a.target.eq_ignore_ascii_case(exe))
                                })
                                .map(|t| t.id.clone())
                        });
                        if let Some(app_id) = resolved_id {
                            self.st.progress_vel.entry(app_id).or_default().update(frac, now_ms);
                        }
                    }
                    let old = self.st.marks.get(&h).filter(|o| o.0.badge == k.badge).and_then(|o| o.1.clone());
                    let b = old.or_else(|| k.badge.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone())));
                    self.st.marks.insert(h, (k, b));
                }
                if self.st.cfg.bar.marks {
                    self.dirty |= topic::APPS;
                    if matches!(self.panel(), Some(What::Windows(_))) {
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Tick::Carry => self.carry_rested(),
            Tick::Carried => self.carried(),
            Tick::Falls => {
                match &mut self.st.shelf_falls {
                    Some(f) if !f.landing => {
                        f.landing = true;
                        self.after(Tick::Falls, 420);
                    }
                    f => *f = None,
                }
                self.dirty |= topic::VIEW;
            }
            Tick::Unhover => {
                if self.soft && self.panel() != Some(&What::Voice) {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if self.game {
                    return;
                }
                let (cx, cy) = self.pointer();
                let hit_id = self.screens.iter().find_map(|s| {
                    if s.side == Side::Here || self.played.contains(&s.m.id) {
                        return None;
                    }
                    // Over a fullscreen video/app require staying close to the bezel; otherwise allow wrist bounce.
                    let tol = if self.covered.contains(&s.m.id) { (8.0 * s.scale).max(6.0) } else { (24.0 * s.scale).max(16.0) };
                    let close = self.depth(s).is_some_and(|d| (d as f32) <= tol);
                    if !close {
                        return None;
                    }
                    let (ux, uy) = s.point(cx - s.m.x, cy - s.m.y);
                    if s.desktop_rect(&self.st).is_some_and(|r| r.contains(ux, uy)) || matches!(s.hit(&self.st, ux, uy), Some((Slot::Desktop | Slot::Banner(_), _))) {
                        return None;
                    }
                    Some(s.m.id)
                });
                if let Some(id) = hit_id {
                    self.reveal_on(id);
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                let ask = self.st.chatting || smooth_core::ask::command(&q, &self.st.ai, &self.st.models).is_some();
                let only = self.st.only;
                // Who asks for files gets them, even if they are left out otherwise.
                let wanted = only.files().is_some() || only == Only::All && self.st.cfg.search.files && q.chars().count() >= 2;
                if wanted && !q.is_empty() && !ask {
                    jobs::files(&self.link, q, only);
                } else {
                    self.st.finding = false;
                }
            }
            Tick::FolderSearch => {
                let q = self.st.draft(Field::FolderAppSearch).trim().to_string();
                if self.folders_open() && self.st.folder_adding_item && q.chars().count() >= 2 {
                    jobs::folder_search(&self.link, q, self.st.folder_search_mode);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Limits => {
                if !self.game && self.st.net.online {
                    jobs::limits(&self.link, &self.st.cfg.ai, false);
                }
                self.after(Tick::Limits, if self.st.on_a_bar(Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Update => {
                if self.st.cfg.general.updates && !self.st.update.busy() && self.waits.is_none() {
                    self.ask_for_versions();
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::AdminCheck => {
                jobs::check_admin_helper(&self.link);
            }
            Tick::AdbRefresh => {
                jobs::adb_devices(&self.link);
            }
            Tick::Desk => self.show_desk(),
            Tick::DeskOpen => {
                win::cloak(self.st.desk, false);
                // A moment later, or there would be a moment without either.
                self.later(Tick::DeskLand, 40);
            }
            Tick::DeskLand => self.land_desk(),
            Tick::DeskGone => self.old_desks.drain(..).for_each(|(h, _)| win::destroy(h)),
            Tick::Quiet => {
                self.update_quietly();
                self.patch_quietly();
            }
            Tick::Replaced => self.replaced.clear(),
            Tick::Display => self.rebuild(),
            Tick::Inbox => self.check_inbox(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                self.tray_click = None;
                let ours = self.screens.iter().any(|s| s.input == wins::foreground());
                if !ours && !self.soft && self.tray_menu.is_none() && self.panel().is_some_and(|p| matches!(p, What::Quick(_))) {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
            Tick::DesktopPlace => {
                for s in &self.st.desktop_placing {
                    wins::place_snapshot(s);
                }
                self.st.desktop_snap_passes = self.st.desktop_snap_passes.saturating_sub(1);
                if self.st.desktop_snap_passes > 0 {
                    self.later(Tick::DesktopPlace, 240);
                } else {
                    self.st.desktop_placing.clear();
                }
            }
            Tick::Spaces => self.bring(),
            Tick::PairSettle => self.pair_settle(),
            Tick::Snooze => self.fire_snoozed(),
            Tick::StageLaunch => self.stage_launch_ready(),
            Tick::StageFinish => self.stage_finish_pending(),
            Tick::StageWaitReady => self.stage_wait_ready(),
            Tick::StageCleanup => self.stage_cleanup_fx(),
            Tick::StageStill => self.stage_still_ready(),
            Tick::StageStripHide => {
                if let Some(rem) = self.stage_host.complete_hides() {
                    self.later(Tick::StageStripHide, rem);
                }
            }
            Tick::Heat => self.heat_tick(),
            Tick::Vpn => self.vpn_tick(),
            Tick::VpnLook(n) => self.vpn_look(n),
            Tick::FanPlan => self.sync_fans(false),
            Tick::VpnAddress => self.vpn_look_up_later(),
            Tick::VoiceFrame => self.voice_tick(),
            Tick::HiddenTip => self.fire_hidden_tip(),
            Tick::BarPrompt => self.tick_bar_prompt(),
            Tick::SettingFocus => {
                if self.st.settings_focus.take().is_some() {
                    self.st.settings_focus_pending = false;
                    self.dirty |= topic::VIEW;
                }
            }
            Tick::Leave => {
                self.still_wanted();
                if self.revealed.is_none() {
                    self.aside();
                }
            }
            Tick::DesktopHideCheck => {
                self.windows();
                let mut stubborn = vec![];
                self.st.desktop_saved.retain(|s| {
                    if wins::exists(s.hwnd) && !wins::is_minimized(s.hwnd) {
                        stubborn.push(s.hwnd);
                        false
                    } else {
                        true
                    }
                });
                self.st.desktop_stubborn = stubborn;
            }
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) if h == self.st.desk => {
                self.desk_active = on;
                if !on {
                    self.pad_done();
                    if self.shown.menu.as_ref().is_some_and(|p| p.monitor == self.st.desk) {
                        self.close_menu();
                    }
                    if self.shown.panel.is_none() {
                        self.set_field(None);
                        self.show_focus(None);
                    }
                }
            }
            Ev::Moved(h) if h == self.st.desk => self.desk_moved(),
            Ev::Close(h) if h == self.st.desk => self.close_desk(),
            Ev::Moved(_) | Ev::Close(_) => {}
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if !on && self.walking.is_some() {
                    self.stop_walking(false);
                }
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // The first click on an icon may bring its program forward; the second one still needs the icon.
                if !on && self.tray_click.is_some() {
                    return;
                }
                // Clicking anywhere else closes what is open. If it is on another screen, the keyboard has only gone there.
                let here = |p: &Option<Panel>| p.as_ref().is_some_and(|p| self.screen(p.monitor).is_none_or(|s| s.input == h));
                let keep_pinned_preview = self.panel() == Some(&What::Preview) && self.st.preview_pinned;
                if !on && !self.soft && !keep_pinned_preview && here(&self.shown.panel) && self.panel().is_some_and(closes_on_blur) {
                    self.close(false);
                } else if !on && here(&self.shown.menu) {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let echo = self.match_win_echo.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                if !echo {
                    let look = util::system_look();
                    if look != self.st.look {
                        let drive_theme = self.st.cfg.look.match_win.enabled && self.st.cfg.look.match_win.theme && self.st.cfg.look.theme != smooth_core::config::Theme::Auto;
                        self.st.look = if drive_theme { util::SystemLook { dark: self.st.look.dark, ..look } } else { look };
                        self.look();
                        self.restyle();
                        self.wallpaper();
                    }
                }
                self.after(Tick::Display, 400);
                self.refresh_kbd(0, true);
                if let Some(nl) = power::night_light() {
                    if nl != self.st.night_light {
                        self.st.night_light = nl;
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::DeviceChange => {
                // Debounced USB plug/unplug auto-detection for Android Phone Mirroring (zero idle polling).
                self.after(Tick::AdbRefresh, 650);
            }
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            e @ (Ev::Visible(_) | Ev::Locked(_)) => {
                self.screen_time();
                match e {
                    // The password is asked for on a display that is on.
                    Ev::Visible(on) => self.display_on = on,
                    Ev::Locked(on) => (self.locked, self.display_on) = (on, self.display_on || !on),
                    _ => {}
                }
                self.visible = self.display_on && !self.locked;
                self.sync_camera();
                self.sync_films();
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => {
                self.power();
                self.sync_films();
            }
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial {
                    taskbar::cover_again();
                }
                self.sync_banners();
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Strip => {
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
            }
            Ev::Ending => {
                self.revert_match_try_on_exit();
                self.sounds_loud();
                self.screen_time();
                self.save_stage_sizes();
                self.save();
                self.fans_end();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Call(Call::PhoneMirror) => {
                self.st.home_tab = HomeTab::Phone;
                self.open(What::Home, None, None);
                jobs::adb_devices(&self.link);
            }
            Ev::Drop(fell) => self.dropped(fell),
            Ev::Carries(files) => self.carries(files),
            Ev::Rehearse(k, n) if self.run.hands_off => {
                use keys::Key::*;
                let all = [Tasks(false), Tasks(true), AppMenu(n), AppLast(n), SwitchStay, Switch(false), SwitchDone, SwitchKey(n as u16), Fold];
                if let Some(key) = all.into_iter().nth(k) {
                    if matches!(key, Switch(_) | SwitchStay) {
                        keys::SWITCHING.store(true, Relaxed);
                    }
                    self.key(key);
                }
            }
            Ev::Rehearse(..) => {}
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn init_kbd(&mut self) {
        if std::env::var_os("SMOOVE_KBD_TEST").is_some() {
            self.st.kbd_layouts = smooth_core::kbd::sample_layouts();
            self.st.kbd_current = self.st.kbd_layouts.first().map(|l| l.hkl);
        } else {
            self.st.kbd_layouts = smooth_platform::kbd::layouts();
            self.st.kbd_current = smooth_platform::kbd::active_for(0);
        }
    }
    fn refresh_kbd(&mut self, h: isize, reload_list: bool) {
        if std::env::var_os("SMOOVE_KBD_TEST").is_some() {
            return;
        }
        let mut changed = false;
        if reload_list {
            let list = smooth_platform::kbd::layouts();
            if list != self.st.kbd_layouts {
                self.st.kbd_layouts = list;
                changed = true;
            }
        }
        if smooth_core::kbd::visible(&self.st.kbd_layouts) {
            if let Some(hkl) = smooth_platform::kbd::active_for(h) {
                if self.st.kbd_current != Some(hkl) {
                    self.st.kbd_current = Some(hkl);
                    changed = true;
                }
            }
        }
        if changed {
            self.dirty |= topic::CLOCK;
        }
    }
    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        const LANGUAGE: u32 = 8;
        if code == LANGUAGE {
            self.refresh_kbd(h, true);
            return;
        }
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            if self.staying {
                self.end_switch();
            }
            self.activated();
            if self.stage_launch.is_some() || self.stage_anim.is_some() || self.stage_wait.is_some() {
                self.look_around();
            }
            self.raise();
            self.refresh_kbd(h, false);
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        self.started(id);
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Publish whether `fg` is a supported 3rd-party file manager (off-hook, zero `OpenProcess` inside `WH_KEYBOARD_LL`).
    /// Another window came to the front.
    fn activated(&mut self) {
        let raw_fg = wins::foreground();
        let h = wins::root_owner(raw_fg);
        if self.screens.iter().any(|s| s.input == h) || self.stage_host.is_own_window(h) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.mru_wins.retain(|&x| x != h);
            self.mru_wins.insert(0, h);
            if self.mru_wins.len() > 64 {
                self.mru_wins.truncate(64);
            }
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
            self.sync_match_dwm();
            self.stage_on_focus(h);
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Pad(p) => self.pad(p),
            Msg::Track(ms) => {
                let sources_changed = st.media_sources != ms.sources;
                st.media_sources = ms.sources;
                st.media_controls = ms.controls;
                let new = ms.track.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = smooth_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                let was = std::mem::replace(&mut st.track, ms.track);
                // The song is where the pointer has taken it, whatever its player says until it has heard of that.
                if self.timers.iter().any(|t| t.0 == Tick::Slid) || matches!(&self.grab, crate::input::Grab::Slide(Slide::Seek, ..)) {
                    if let (Some(t), Some(w)) = (&mut st.track, was.filter(|w| self.sought.as_ref() == Some(&w.title))) {
                        if t.title == w.title {
                            (t.position, t.at) = (w.position, w.at);
                        }
                    }
                }
                self.dirty |= topic::MEDIA | if sources_changed { topic::VIEW } else { 0 };
            }
            Msg::Schemes((gen_id, mode, plans)) => {
                if gen_id < self.power_gen {
                    return;
                }
                if (st.mode, &st.plans) != (mode, &plans) {
                    (st.mode, st.plans) = (mode, plans);
                    self.dirty |= topic::POWER;
                }
            }
            // The last ones of a song may arrive after it was paused.
            Msg::Levels(_) if !self.listening => {}
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave(&self.st)) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(mut s) => {
                if let Some((exe, volume, muted)) = s.stepped.take() {
                    if let Some((app, _, from, monitor)) = self.st.app_mixer_pending.clone().filter(|p| p.1.eq_ignore_ascii_case(&exe)) {
                        self.shown.tip = None;
                        self.st.app_mixer = Some(AppMixer { app, exe, volume, muted, until: Instant::now() + Duration::from_millis(1600), from, monitor });
                        self.dirty |= topic::SOUND | topic::VIEW;
                    }
                }
                // While a slider is being dragged it knows better, and for a moment after.
                if self.waiting(Tick::Slid) || matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_) | Slide::AppMixer(_), ..)) {
                    self.heard = Some(s);
                } else if self.st.sound != s {
                    self.st.sound = s;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Net(n) => {
                crate::vpn::detect(&self.link);
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Clip(p) => self.clip_saved(p.to_string_lossy().into_owned()),
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
                self.sync_wake_listener();
            }
            Msg::Notes(e) => self.notes(e),
            Msg::NoteActivated(fallback_app, win_id, res) => {
                if win_id != 0 {
                    let _ = self.to.notes.send(notify::Cmd::Remove(win_id));
                }
                match res {
                    notify::ActivateResult::FallbackShowApp if !fallback_app.is_empty() => self.show(&fallback_app),
                    notify::ActivateResult::ActivatedForeground if !fallback_app.is_empty() => {
                        self.windows();
                        let wins = self.windows_of(&fallback_app);
                        let front = wins::foreground();
                        if !wins.is_empty() && !wins.contains(&front) {
                            if let Some(w) = smooth_core::tasks::to_show(&wins, self.st.active) {
                                wins::activate(w);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Msg::Tray(e) => self.tray(e),
            Msg::Mail(m) => self.mail(m),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.tray_foreground(false);
            }
            Msg::Windows(wins::Change::Moved) => {
                self.after(Tick::Look, 60);
                if self.st.cfg.bar.stage.enabled && self.st.cfg.bar.stage.hide == smooth_core::config::StageHide::Auto {
                    self.stage_sync_strips();
                }
            }
            Msg::Windows(wins::Change::DragStart(h)) => self.zone_drag_start(h),
            Msg::Windows(wins::Change::DragEnd(h)) => self.zone_drag_end(h),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial && self.st.cfg.general.replace_taskbar && !self.game {
                    taskbar::cover();
                    self.raise();
                    self.after(Tick::Cover, 150);
                }
            }
            Msg::Stats(s, top, net_top, net_apps, dl_files) => {
                let ready = s.ready;
                if ready {
                    st.cpu.push_back(s.cpu);
                    st.traffic.push_back((s.down as f32, s.up as f32));
                    while st.cpu.len() > 60 {
                        st.cpu.pop_front();
                    }
                    while st.traffic.len() > 60 {
                        st.traffic.pop_front();
                    }
                    st.stats = s;
                } else {
                    st.stats.mem_used = s.mem_used;
                    st.stats.mem_total = s.mem_total;
                    st.stats.disks = s.disks;
                    st.stats.ready = false;
                }
                self.stats_warming = !ready || matches!(top, Top::Warming);
                if let Top::Ready(t) = top {
                    st.top = t;
                }
                let net_changed = st.net_top != net_top || st.net_apps != net_apps;
                st.net_top = net_top;
                let net_open = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Widget(Island::Network));
                if !net_apps.is_empty() || net_open {
                    st.net_apps = net_apps;
                }
                if let Some(files) = dl_files {
                    if st.active_downloads != files {
                        st.active_downloads = files;
                        self.dirty |= topic::APPS;
                        if matches!(self.panel(), Some(What::Windows(_))) {
                            self.dirty |= topic::VIEW;
                        }
                    }
                } else if !st.active_downloads.is_empty() && !self.has_active_progress() {
                    self.st.active_downloads.clear();
                    self.dirty |= topic::APPS;
                }
                if net_changed && self.panel() == Some(&What::Widget(Island::Network)) {
                    self.dirty |= topic::VIEW;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::MouseMenu(hit) => self.handle_mouse_menu(hit),
            Msg::ShellMenuReady { kind, hwnd, px, py, files, dir, verbs, open_with, desktop_state } => {
                self.finish_shell_menu(kind, hwnd, px, py, files, dir, verbs, open_with, desktop_state);
            }
            Msg::PreviewReady(seq, payload, pixels) => {
                if seq == self.preview_seq && self.panel() == Some(&What::Preview) {
                    let media_start = match &payload.content {
                        smooth_core::preview::PreviewContent::Media { is_video, .. } => Some((payload.path.clone(), *is_video)),
                        _ => None,
                    };
                    self.st.preview_image = pixels.map(|p| Bitmap::new(p.w, p.h, p.bgra));
                    self.st.preview = Some(payload);
                    self.st.preview_media_pos = 0;
                    self.st.preview_media_dur = 0;
                    self.st.preview_media_error = None;
                    if let Some((path, is_video)) = media_start {
                        self.st.preview_playing = true;
                        self.preview_media_send(os::preview_media::MediaCmd::Play { seq, path, is_video, volume: self.st.preview_media_vol, muted: self.st.preview_media_muted });
                    } else {
                        self.st.preview_playing = false;
                        self.preview_media_stop();
                    }
                    self.dirty |= topic::VIEW | topic::ICONS;
                }
            }
            Msg::PreviewProbe(seq, selected, siblings) => self.preview_probe_done(seq, selected, siblings),
            Msg::PreviewSiblings(seq, path, list) => {
                if seq == self.preview_probe_seq && self.panel() == Some(&What::Preview) && self.st.preview_list.get(self.st.preview_idx).is_some_and(|p| p.eq_ignore_ascii_case(&path)) {
                    let idx = list.iter().position(|x| x.eq_ignore_ascii_case(&path)).unwrap_or(0);
                    self.st.preview_list = list;
                    self.st.preview_idx = idx;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::PreviewMedia(u) => {
                if u.seq == self.preview_seq && self.panel() == Some(&What::Preview) {
                    if let Some(px) = u.frame {
                        self.st.preview_image = Some(Bitmap::new(px.w, px.h, px.bgra));
                    }
                    self.st.preview_playing = u.playing;
                    self.st.preview_media_pos = u.position_ms;
                    self.st.preview_media_dur = u.duration_ms;
                    self.st.preview_media_muted = u.muted;
                    self.st.preview_media_vol = u.volume;
                    if u.error.is_some() {
                        self.st.preview_media_error = u.error;
                    } else if u.playing || u.duration_ms > 0 {
                        self.st.preview_media_error = None;
                    }
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::DesktopWidget(ev) => self.handle_desktop_widget(ev),
            Msg::Stage(ev) => self.handle_stage_ui(ev),
            Msg::Openers(files, v, pin) => self.openers_known(files, v, pin),
            Msg::NotOpened => self.say(tr("Windows did not allow it"), ""),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Keep tray, button, and currently open window icons so Stage Manager strip icons never vanish.
                if st.icons.borrow().len() > 500 {
                    let keep_open: std::collections::HashSet<&str> = st.owner.values().map(String::as_str).collect();
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:") || k.starts_with("button:") || k.starts_with("winicon:") || keep_open.contains(k.as_str()));
                }
                let got = p.is_some();
                let is_winicon = k.starts_with("winicon:");
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
                // Re-sync StageFlow strips on icon arrival OR primary-key miss so `stage_icon_for` immediately
                // falls through to `&w.aumid` / `&w.exe` / `winicon:<hwnd>` (e.g. Windows Terminal / cmd).
                if (got || !is_winicon) && self.st.cfg.bar.stage.enabled && !self.game {
                    self.stage_sync_strips();
                }
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::JumpList(seq, id, list) => {
                if self.jump_inflight.as_ref().is_some_and(|(s, _)| *s == seq) {
                    self.jump_inflight = None;
                }
                if self.jump_pending.as_ref().is_some_and(|(s, ..)| *s == seq) {
                    let (_, pid, monitor, x, y) = self.jump_pending.take().unwrap();
                    self.cancel(Tick::AppMenu);
                    self.st.jump_list = (!list.is_empty()).then_some((pid.clone(), list));
                    self.open_menu(What::Menu(Menu::App(pid)), monitor, x, y);
                } else if seq == self.jump_seq {
                    self.jump_ready = Some((seq, id, list));
                }
            }
            Msg::AiTools(v, apps) => {
                if st.ai_apps != apps {
                    st.ai_apps = apps;
                    self.dirty |= topic::VIEW;
                }
                if st.ai != v {
                    st.ai = v;
                    self.others_answer();
                }
                if !self.st.about.is_empty() {
                    self.st.about = self.about_this();
                }
            }
            Msg::AiSetup(tool, state) => {
                let done = state.as_ref().is_some_and(|s| s.phase == smooth_core::ask::SetupPhase::Done);
                match state {
                    Some(s) => {
                        st.ai_setup.insert(tool, s);
                    }
                    None => {
                        st.ai_setup.remove(&tool);
                    }
                }
                if done {
                    if tool == smooth_core::ask::Tool::Claude && !self.st.claude_ready && crate::install::claude_setup().is_ok() {
                        self.st.claude_ready = true;
                    }
                    jobs::limits(&self.link, &self.st.cfg.ai, true);
                }
                self.dirty |= topic::VIEW;
            }
            Msg::WarmStatus(status) => {
                if st.warm_status != status {
                    st.warm_status = status;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::VoiceLevel(seq, lvl) => self.on_voice_level(seq, lvl),
            Msg::VoiceError(seq, err) => self.on_voice_error(seq, err),
            Msg::VoiceTranscribed(seq, res) => self.on_voice_transcribed(seq, res),
            Msg::VoiceWakeChunk(samples) => self.on_voice_wake_chunk(samples),
            Msg::VoiceWakeResult(res) => self.on_voice_wake_result(res),
            Msg::VoiceDownloadProgress(pct, detail) => self.on_voice_download_progress(pct, detail),
            Msg::VoiceDownloadDone(res) => self.on_voice_download_done(res),
            Msg::TtsDownloadProgress(pct, detail) => self.on_tts_download_progress(pct, detail),
            Msg::TtsDownloadDone(res) => self.on_tts_download_done(res),
            Msg::TtsDone => {
                self.tts_handle = None;
                self.st.tts_speaking = false;
                self.dirty |= topic::VIEW;
            }
            Msg::VoiceDevices(ins, outs) => {
                self.st.voice_devices = (ins, outs);
                self.dirty |= topic::VIEW;
            }
            Msg::AdminHelperReady(ready) => {
                if self.st.admin_helper != ready {
                    self.st.admin_helper = ready;
                    self.dirty |= topic::VIEW;
                }
                if !ready {
                    self.maybe_prompt_admin();
                }
            }
            Msg::Vpn(n) => self.vpn_news(n),
            Msg::Fans(r) => self.heat_news(r),
            Msg::FanWork(w) => self.fan_work(w),
            Msg::FansLeft => self.fans_were_left(),
            Msg::SmooveDrop(ev) => self.handle_smoovedrop_event(ev),
            Msg::SmooveDropPicked(peer_fp, paths) => {
                if let Some(peer) = self.st.lan_peers.iter().find(|p| p.fingerprint == peer_fp).cloned() {
                    if let Some(svc) = &self.smoovedrop {
                        svc.send_files(peer, paths);
                    }
                }
            }
            Msg::ShelfPicked(paths) => {
                let list = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
                self.shelve(crate::incoming::Fell { files: list, ..Default::default() }, None);
            }
            Msg::CameIn(files, lost, target) => {
                self.st.shelf_waits = self.st.shelf_waits.saturating_sub(1);
                self.dirty |= topic::VIEW;
                if files.is_empty() {
                    self.say(tr("File Shelf"), tr("The other program did not hand over its files"));
                } else {
                    match target {
                        jobs::CameTarget::Shelf => {
                            self.shelve(crate::incoming::Fell { files, lost, ..Default::default() }, None);
                        }
                        jobs::CameTarget::SmooveDrop(fp) => {
                            self.beam_to(fp, files);
                            self.missed(lost);
                        }
                        jobs::CameTarget::Phone(serial) => {
                            self.push_to_phone(serial, files);
                            self.missed(lost);
                        }
                    }
                }
            }
            Msg::Camera(ev) => match ev {
                os::camera::CameraEvent::Devices(devs) => {
                    self.st.camera_devices = devs;
                    self.dirty |= topic::VIEW;
                }
                os::camera::CameraEvent::Frame(px) => {
                    self.st.camera_error.clear();
                    self.st.camera_frame = Some(smooth_compose::painter::Bitmap::new(px.w, px.h, px.bgra));
                    self.dirty |= topic::VIEW;
                }
                os::camera::CameraEvent::Error(e) => {
                    self.st.camera_error = e;
                    self.st.camera_frame = None;
                    self.dirty |= topic::VIEW;
                }
            },
            Msg::AdbDevices(devs) => {
                if self.st.adb_devices != devs {
                    self.st.adb_devices = devs;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::AdbMdns(mdns) => {
                if self.st.adb_mdns != mdns {
                    self.st.adb_mdns = mdns;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::PhoneResult(res) => match res {
                Ok(msg) => {
                    self.st.phone_status = msg.clone();
                    self.say(tr("Phone Mirroring"), &msg);
                    self.dirty |= topic::VIEW;
                }
                Err(e) => {
                    self.st.phone_status = e.clone();
                    self.say(tr("Phone Mirroring"), &e);
                    self.dirty |= topic::VIEW;
                }
            },
            Msg::BcuProgress(name, frac) => {
                self.st.bcu_progress = Some((name.clone(), frac));
                let pct = (frac * 100.0).round() as u32;
                self.notify_self("bcu-progress", tr("Preparing Deep Uninstaller…"), format!("{name} · {pct}%"), 6, To::SelfToggle, Some(frac));
                self.dirty |= topic::VIEW;
            }
            Msg::BcuDone(id, name, res) => {
                self.st.bcu_progress = None;
                match res {
                    Ok(msg) => {
                        self.say(&name, &msg);
                        self.refresh_apps();
                    }
                    Err(e) => self.say(&tr("Could not uninstall {}").replace("{}", &name), &e),
                }
                let _ = id;
                self.dirty |= topic::VIEW | topic::APPS;
            }
            Msg::Controllers(ctrls) => {
                if self.st.controllers != ctrls {
                    self.st.controllers = ctrls;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::AiModels(v) => {
                // Those that are not running say nothing, and what they had last time still counts.
                let mut all = st.models.clone();
                all.extend(v);
                if st.models != all {
                    st.models = all;
                    self.unsaved.models = true;
                    self.later(Tick::Save, 500);
                    self.others_answer();
                }
            }
            Msg::AiModelInfo(metas, live, vram, full_refresh) => {
                let mut changed = false;
                // Only clear stale `loaded` flags on tools absent from a FULL local refresh (never cross-wipe
                // LM Studio when asking Ollama, or vice versa!).
                if full_refresh {
                    for (t, list) in &mut st.model_meta {
                        if t.local() && !metas.contains_key(t) {
                            for m in list.iter_mut() {
                                if m.loaded || !m.loaded_instances.is_empty() {
                                    m.loaded = false;
                                    m.loaded_instances.clear();
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                for (t, m) in metas {
                    if st.model_meta.get(&t) != Some(&m) {
                        st.model_meta.insert(t, m);
                        changed = true;
                    }
                }
                if let Some(live) = live {
                    if st.model_live != live {
                        st.model_live = live;
                        changed = true;
                    }
                }
                if vram > 0 && st.gpu_vram != vram {
                    st.gpu_vram = vram;
                    changed = true;
                }
                if changed {
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::MatchFolders(count) => {
                if st.match_folders != count {
                    st.match_folders = count;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::Asked(id, h) => self.answered(id, h),
            Msg::Files(q, only, v, all) => {
                if st.draft(Field::Search).trim() == q && st.only == only {
                    st.finding = !all;
                    let was = st.results.get(st.selected).cloned();
                    st.results.retain(|h| !crate::search::is_file_hit(h));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results);
                    if let Some(h) = crate::search::stay(st, was) {
                        self.just_first = Some((Instant::now(), h));
                    }
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::FolderIndex(entries, at) => {
                st.folder_index = entries;
                st.folder_index_at = at;
                st.folder_indexing = false;
                self.dirty |= topic::VIEW;
            }
            Msg::FolderSearchHits(q, mode, hits) => {
                if st.folder_search_mode == mode && st.draft(Field::FolderAppSearch).trim() == q {
                    st.folder_search_query = q;
                    st.folder_search_extra = hits;
                    st.folder_search_selected = 0;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::SpaceLaunchFailed(space_id, key) => self.space_launch_failed(space_id, key),
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Back off cleanly when offline or in a game instead of polling every minute forever.
                None => self.later(Tick::Weather, if self.st.net.online && !self.game { 300_000 } else { 900_000 }),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Patch(r) => {
                st.update.patch = Some(r);
                self.patch_quietly();
            }
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    // The notification stays for as long as it has something to show.
                    let until = Instant::now() + Duration::from_secs(10);
                    st.toasts.iter_mut().filter(|t| t.to == To::Offer).for_each(|t| t.until = t.until.max(until));
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                let by_itself = std::mem::take(&mut self.by_itself);
                if self.panel() != Some(&What::Update) && !by_itself {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            // One that was asked for earlier took longer.
            Msg::Wallpaper(n, ..) if n != self.reels.asked.get() => {}
            Msg::Wallpaper(_, small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                    if self.st.cfg.look.match_win.enabled && self.st.cfg.look.match_win.accent && self.st.cfg.look.accent.trim().is_empty() {
                        self.later(Tick::MatchAccent, 3000);
                    }
                    self.sync_match_dwm();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(folder, ..) if folder != st.cfg.wallpaper.folder => {}
            Msg::Wallpapers(_, v, now) => {
                st.films.moving = v.iter().filter(|w| w.1).map(|w| w.0.clone()).collect();
                (st.wallpapers, st.wallpaper_now) = (v.into_iter().map(|w| w.0).collect(), now);
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(|c| {
                c.bar.icons.insert(id, path);
            }),
            Msg::MatchFolder(Some(path)) => {
                let p = std::path::PathBuf::from(&path);
                if smooth_core::assets::is_sensitive_folder(&path, p.join(".git").exists()) {
                    self.say(tr("Skipped cloud or Git folder"), &path);
                } else {
                    let rgb = self.effective_accent_rgb();
                    let dark = self.effective_dark();
                    if os::match_win::apply_folder_icon(&p, rgb, dark) {
                        self.st.match_folders = os::match_win::themed_folders_count();
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Msg::MatchFolder(None) => {}
            Msg::OwnSound(e, Some(f)) => self.choose_sound(e, Some(smooth_core::sounds::Choice::Own(f))),
            Msg::OwnSound(_, None) => self.say(tr("This file cannot be used"), tr("Windows cannot read it as a sound. MP3, WAV, M4A and FLAC files usually work.")),
            Msg::Film(n) => self.film_news(n),
            Msg::FilmFollows(on, was, path) => self.film_follows(on, &was, path),
            Msg::NextWall(monitor, path, film) => self.wall_pick(monitor, path, film),
            Msg::WallFolder(to, back) => self.wall_folder(to, back),
            Msg::AiShown(None) => self.say(tr("That is none of them"), tr("Look for claude.exe, codex.exe, agy.exe, gemini.cmd, ollama.exe or lms.exe.")),
            Msg::AiShown(Some((t, path))) => {
                self.set(|c| {
                    c.search.places.insert(t, path);
                });
                self.ask_look();
            }
            Msg::ChosenMediaBlock(path) => {
                if let Some(path) = path {
                    let entry = path.trim().to_string();
                    if !entry.is_empty() {
                        self.set(|c| {
                            if !c.home.media_disabled.iter().any(|x| x.eq_ignore_ascii_case(&entry)) {
                                c.home.media_disabled.push(entry);
                            }
                        });
                    }
                }
                if let Some(page) = self.reopen_settings.take() {
                    self.open(What::Settings(page), None, None);
                }
            }
            Msg::ChosenFolderItem(fid, path) => {
                if let Some(path) = path {
                    let target = smooth_core::folders::normalize_target(&path);
                    if !target.is_empty() {
                        if self.st.folder_item_edit.is_some() {
                            self.st.drafts.insert(Field::FolderItemTarget, TextBox::new(&target));
                            if self.st.draft(Field::FolderItemName).trim().is_empty() {
                                let name = smooth_core::folders::display_name_from_target(&target);
                                self.st.drafts.insert(Field::FolderItemName, TextBox::new(&name));
                            }
                            self.dirty |= topic::EDIT | topic::VIEW;
                        } else {
                            let draft_name = if self.st.folder_adding_item { self.st.draft(Field::FolderItemName).trim().to_string() } else { String::new() };
                            let draft_args = if self.st.folder_adding_item { self.st.draft(Field::FolderItemArgs).trim().to_string() } else { String::new() };
                            let name = if draft_name.is_empty() { smooth_core::folders::display_name_from_target(&target) } else { draft_name };
                            let item = smooth_core::folders::FolderItem { id: 0, name, target, args: draft_args, icon: String::new() };
                            if smooth_core::folders::add_item(&mut self.st.folders, fid, item).is_some() {
                                self.st.folder_edit = Some(fid);
                                self.st.folder_adding_item = false;
                                self.st.folder_item_edit = None;
                                self.st.drafts.insert(Field::FolderItemName, TextBox::default());
                                self.st.drafts.insert(Field::FolderItemTarget, TextBox::default());
                                self.st.drafts.insert(Field::FolderItemArgs, TextBox::default());
                                self.folders_changed();
                            }
                        }
                    }
                }
                if std::mem::take(&mut self.reopen_folders) {
                    self.open(What::Folders, None, None);
                } else if self.folders_open() {
                    self.show_desk();
                }
            }
            Msg::ChosenFolderIcon(fid, item_id, path) => {
                if let Some(path) = path {
                    let icon = smooth_core::folders::normalize_target(&path);
                    let ok = match item_id {
                        Some(iid) => smooth_core::folders::set_item_icon(&mut self.st.folders, fid, iid, &icon),
                        None => smooth_core::folders::set_folder_icon(&mut self.st.folders, fid, &icon),
                    };
                    if ok {
                        self.folders_changed();
                    }
                }
                if std::mem::take(&mut self.reopen_folders) {
                    self.open(What::Folders, None, None);
                } else if self.folders_open() {
                    self.show_desk();
                }
                if let Some((root, at)) = self.reopen_menu.take().filter(|(root, _)| self.st.folder(*root).is_some()) {
                    self.open(What::FolderMenu(root), None, None);
                    self.st.folder_at = at;
                }
            }
            Msg::Picked(p) => self.picked(p),
            Msg::Mirror(serial, win) => crate::mirror_overlay::open(&self.gfx, self.skin(), serial, win),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        smooth_core::i18n::set_french(match cfg.general.language {
            Lang::Auto => sys.french,
            Lang::En => false,
            Lang::Fr => true,
        });
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = Color::parse(&cfg.look.accent).unwrap_or(self.st.accent);
        let glass = Color::parse(&cfg.look.glass_colour);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: cfg.look.reduce_motion,
        };
        self.gfx.shared.corners.set(cfg.look.corners);
        self.st.pal = Palette::with_glass(dark, accent, glass, cfg.look.tint);
        crate::mirror_overlay::restyle(self.skin());
    }
    /// Whether the shelf is really all that was kept. It may have begun anew after a list that could not be read, and then the copies
    /// that seem to belong to nobody are the only thing left of it.
    fn shelf_known(&self) -> bool {
        let list = smooth_platform::util::data_dir().join("shelf.json");
        !list.with_extension("bad").exists() && (!self.st.shelf.items.is_empty() || !list.exists() || std::fs::read(&list).is_ok())
    }
    /// The look, for windows that are not one of the screens.
    pub fn skin(&self) -> crate::skin::Skin {
        crate::skin::Skin { pal: self.st.pal, corners: self.st.cfg.look.corners, solid: self.solid() || !util::win11(), font: self.gfx.shared.typeface() }
    }
    /// The button, the panel and the place for the PIN go along with the window of a mirrored phone.
    pub fn attach_mirror_overlay(&self, serial: String) {
        crate::mirror_overlay::wait(&self.link, serial);
    }
    /// Live backdrop blur requires Windows transparency; legacy Wallpaper mode migrates cleanly to live Glass on Win11.
    fn solid(&self) -> bool {
        self.st.cfg.look.glass == Glass::Solid || (self.st.cfg.look.glass != Glass::Solid && !self.st.look.transparency && util::win11())
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass != Glass::Solid && !util::win11()
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        let primary_wall = self.screens.first().and_then(|s| self.walls.get(&s.m.id)).filter(|_| use_wall);
        if let Some(d) = &mut self.screens.desk {
            let _ = d.restyle(&self.st, self.motion, solid || (!util::win11() && primary_wall.is_none()), primary_wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let w = &self.st.cfg.wallpaper;
        let spot = |m: &util::Monitor| (m.x + m.w / 2, m.y + m.h / 2, w.at(&self.wall_name(m)).map(|i| w.films[i].path.clone()));
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, spot(&s.m), s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0, None), |s| spot(&s.m));
        self.reels.asked.set(self.reels.asked.get() + 1);
        jobs::wallpaper(&self.link, self.reels.asked.get(), main, v);
    }

    /// Is something the same on the bar of every screen that is there?
    fn same_bars<T: PartialEq>(&self, was: &Config, now: &Config, of: impl Fn(&Face) -> T) -> bool {
        of(&was.bar.face) == of(&now.bar.face) && self.st.named.iter().all(|(_, n)| of(was.bar.on(n)) == of(now.bar.on(n)))
    }
    fn has_bar(&self, n: usize) -> bool {
        self.screens.get(n).is_some_and(|s| self.st.has_bar(s.m.id))
    }

    fn stage_enabled_on(&self, m: &util::Monitor) -> bool {
        self.st.cfg.bar.stage.enabled && !self.st.cfg.bar.stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&m.name))
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 => all,
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    /// `only`: the bars of these screens look different now, and the others stay as they are.
    fn build(&mut self, only: Option<&[isize]>) -> Result<()> {
        let mut old = self.screens.take_all();
        let mons = self.monitors();
        self.st.monitors = mons.clone();
        self.st.monitor_count = mons.len().max(1);
        self.st.primary_monitor = mons.iter().find(|m| m.primary).or_else(|| mons.first()).map_or(0, |m| m.id);
        self.st.named = mons.iter().map(|m| (m.id, Some(util::monitor_details(m).1).filter(|n| !n.is_empty()).unwrap_or_else(|| m.name.clone()))).collect();
        if !self.st.named.iter().any(|n| n.1 == self.st.bar_of) {
            self.st.bar_of = self.st.screen_name(self.st.primary_monitor).into();
        }
        for m in mons {
            let stays = only.is_some_and(|o| !o.contains(&m.id));
            if let Some(i) = old.iter().position(|o| stays && o.m == m) {
                self.screens.push(old.remove(i));
                continue;
            }
            let mut s = Overlay::new(&self.gfx, &self.st, &m)?;
            if let Some(o) = old.iter().find(|o| o.m == s.m) {
                s.follow(o, &self.st);
            }
            self.screens.push(s);
        }
        // They stay until the new ones can be seen.
        let time = old.iter_mut().map(|o| o.retire(&self.st, self.motion)).max();
        self.replaced.extend(old);
        if let Some(t) = time {
            self.later(Tick::Replaced, t.as_millis() as u64);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        if only.is_none() || self.screen(self.st.monitor).is_none() {
            self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        }
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:") || k.starts_with("button:"));
        }
        self.restyle();
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        self.reels.names.borrow_mut().clear();
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                self.restyle();
                self.stage_sync_strips();
            }
            for s in &mut self.screens {
                s.check_strip(&self.st);
            }
            return;
        }
        self.stage_dragging = None;
        self.stage_hover = None;
        self.stage_reveal = None;
        self.stage_reveal_left = None;
        self.stage_dwell = None;
        self.stage_win_drag = None;
        self.stage_host.cancel_drag_capture();
        self.stage_host.finish_fx(None);
        self.stage_abort_pending();
        self.start_over();
        self.windows();
        self.stage_sync_strips();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// The bars of these screens are somewhere else now, or have come or gone.
    fn bars_again(&mut self, on: &[isize]) {
        // What is shown there goes, or moves along with the bar. And with the one on the other screen nothing happens.
        let stays = self.shown.panel.as_ref().is_some_and(|p| matches!(p.what, What::Welcome(_) | What::Privacy(_) | What::Tour(_) | What::Start));
        if stays || on.len() >= self.screens.len() || self.failed > 0 {
            return self.start_over();
        }
        if self.shown.panel.as_ref().is_some_and(|p| on.contains(&p.monitor)) {
            self.close(false);
            self.shown.panel = None;
        }
        self.close_menu();
        (self.hover, self.pointer, self.focus, self.switch_cursor, self.shown.tip) = (None, None, None, None, None);
        self.grab = crate::input::Grab::None;
        (self.st.lead, self.st.glide) = (None, None);
        if self.build(Some(on)).is_err() {
            return self.start_over();
        }
        self.reserve();
        self.look_around();
        self.dirty |= topic::VIEW;
    }
    pub fn start_over(&mut self) {
        // Stay in the welcome or feature tour while trying things out. Anything else is closed in an orderly way.
        if !matches!(self.panel(), Some(What::Welcome(_) | What::Privacy(_) | What::Tour(_) | What::Start)) {
            self.close(false);
        }
        let open = self.shown.panel.take();
        // A game that had another resolution gives it back when Start opens over it.
        let start = open.as_ref().filter(|p| p.what == What::Start).map(|p| (p.monitor, self.before));
        if start.is_some() {
            self.search_leaves();
        }
        let open = open.filter(|p| matches!(p.what, What::Welcome(_) | What::Privacy(_) | What::Tour(_)));
        let desk = self.shown.desk;
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        self.shown.desk = desk;
        self.grab = crate::input::Grab::None;
        (self.st.lead, self.st.glide) = (None, None);
        self.gfx.recover();
        self.desk_again();
        if self.build(None).is_ok() {
            if let (Some(mut p), Some(first)) = (open, self.screens.first().map(|s| s.m.id)) {
                if self.screen(p.monitor).is_none() {
                    p.monitor = first;
                }
                let input = self.screen(p.monitor).map(|s| s.input);
                (self.shown.panel, self.shown.still) = (Some(p), Some(0.0));
                if let Some(h) = input.filter(|_| !self.run.hands_off) {
                    win::focus(h);
                }
            }
            if let Some((monitor, before)) = start {
                self.open(What::Start, Some(monitor), None);
                // Not our own window from a moment ago.
                self.before = before;
            }
            if self.failed >= GIVE_BACK {
                self.take_over();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                os::shell_menu::stop_hook();
                self.end_zones();
                winkey::want(false, self.link.post(Msg::Key));
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
    }

    /// Sync keyboard hook state for normal desktop use, Win-key lock, and genuine game isolation.
    pub fn sync_keys(&mut self) {
        self.sync_trackpad();
        let g = &self.st.cfg.general;
        let games = &self.st.cfg.games;
        let on = !self.run.trial;
        if !games.win_lock_key {
            self.manual_win_locked = false;
            self.game_win_override = None;
        }
        let locked = on
            && if self.game {
                self.game_win_override.unwrap_or(self.manual_win_locked || games.auto_win_lock)
            } else if !games.step_aside && games.auto_win_lock {
                let fg = wins::foreground();
                let in_game = self.plays(fg, wins::fullscreen(fg).is_some()).2;
                if in_game {
                    self.game_win_override.unwrap_or(true)
                } else {
                    self.manual_win_locked
                }
            } else {
                self.manual_win_locked
            };
        self.st.win_locked = locked;
        keys::WIN_LOCKED.store(locked, Relaxed);
        keys::WIN_LOCK_KEY.store(on && games.win_lock_key, Relaxed);
        let waits = self.st.recording.is_some() || self.st.gesture_keys.is_some();
        keys::RECORD.store(waits, Relaxed);
        if waits {
            // The hook hands over what is pressed in the settings, and does nothing else meanwhile.
            winkey::want(false, self.link.post(Msg::Key));
            keys::VOICE_WIN.store(false, Relaxed);
            keys::start(self.link.post(Msg::Key));
            return;
        }
        // The key on its own is asked for at Windows as well, for when the hook does not get to see it.
        let plain_win_start = g.start_key.is_plain_win();
        let game = self.game;
        let start = on && g.win_key && plain_win_start && (!game || games.start_key);
        winkey::want(on && locked || start, self.link.post(Msg::Key));
        let voice_on = crate::voice_ctrl::voice_unlocked(&self.st) && self.st.cfg.voice.enabled;
        let now = shortcuts::Now { game, floating: self.st.any_floating(), voice: voice_on };
        let mut list = if on { shortcuts::table(&self.st.cfg, now) } else { vec![] };
        list.retain(|x| x.1 != shortcuts::Action::Start || !(game && locked));
        // While a game is focused, all of these stay off except for the Start key and Alt+Tab if enabled.
        let desk = on && !game;
        let alt_tab = on && g.alt_tab && (!game || games.alt_tab);
        let (volume, lock_keys, preview, voice) = (desk && g.media_keys, desk && g.lock_keys, desk && g.preview_key, desk && voice_on);
        let lock = on && (games.win_lock_key || locked || game && games.auto_win_lock);
        keys::set_table(&list);
        keys::START.store(start && !(game && locked), Relaxed);
        keys::IN_GAME.store(start && game && !locked, Relaxed);
        keys::ALT_TAB.store(alt_tab, Relaxed);
        keys::VOLUME.store(volume, Relaxed);
        keys::LOCK_KEYS.store(lock_keys, Relaxed);
        keys::PREVIEW.store(preview, Relaxed);
        keys::VOICE_WIN.store(voice, Relaxed);
        if start || !list.is_empty() || alt_tab || volume || lock_keys || preview || voice || lock {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        let zones_on = !self.run.trial && !self.game && !self.run.hands_off && (self.st.cfg.bar.zones || self.st.cfg.bar.stage.enabled);
        wins::ZONES.store(zones_on, Relaxed);
        if !zones_on {
            self.end_zones();
        }
        let d_menu = !self.run.trial && !self.game && !self.run.hands_off && self.st.cfg.general.desktop_menu;
        let d_icons = self.st.cfg.general.desktop_icons;
        let f_menu = !self.run.trial && !self.game && !self.run.hands_off && self.st.cfg.general.file_menu;
        let f_normal = self.st.cfg.general.explorer_normal_click;
        let t_menu = !self.run.trial && !self.game && !self.run.hands_off && self.st.cfg.general.titlebar_menu;
        let s_desk = !self.run.trial && !self.game && !self.run.hands_off && self.st.cfg.bar.stage.enabled && self.st.cfg.bar.stage.desktop_click;
        os::shell_menu::DESKTOP_MENU.store(d_menu, Relaxed);
        os::shell_menu::DESKTOP_ICONS.store(d_icons, Relaxed);
        os::shell_menu::FILE_MENU.store(f_menu, Relaxed);
        os::shell_menu::EXPLORER_NORMAL_CLICK.store(f_normal, Relaxed);
        os::shell_menu::TITLEBAR_MENU.store(t_menu, Relaxed);
        os::shell_menu::STAGE_DESKTOP_CLICK.store(s_desk, Relaxed);
        if d_menu || f_menu || t_menu || s_desk {
            os::shell_menu::start_hook(self.link.post(Msg::MouseMenu));
        } else {
            os::shell_menu::stop_hook();
        }
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        let on = !self.run.trial;
        let replace = self.st.cfg.general.replace_taskbar;
        self.sync_keys();
        if on && replace {
            taskbar::hide();
            self.after(Tick::Cover, 250);
            let post = self.link.post(Msg::Tray);
            taskbar::after_hide(move || {
                if taskbar::enforcing() {
                    tray::start(post);
                }
            });
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
            self.st.app_buttons.clear();
            self.st.marks.clear();
            self.marks_new.clear();
        }
        self.quiet_windows();
        self.reserve();
    }
    /// Set the taskbar of Windows to match, or put it back. Never before the first questions are answered.
    fn quiet_windows(&mut self) {
        let g = &self.st.cfg.general;
        if self.run.trial || self.run.hands_off || !g.welcomed {
            return;
        }
        if g.quiet_windows && g.replace_taskbar {
            os::quiet::apply();
        } else {
            os::quiet::undo();
        }
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        let need_follow = self.st.faces().any(|f| f.hide == Hide::Covered) || (c.bar.stage.enabled && c.bar.stage.hide == smooth_core::config::StageHide::Auto);
        wins::set_follow(!self.game && need_follow);
        let on = c.general.replace_taskbar && !self.run.trial;
        for n in 0..self.screens.len() {
            let has_bar = self.has_bar(n);
            let s = &mut self.screens[n];
            let blocked_here = self.game || self.played.contains(&s.m.id) || self.covered.contains(&s.m.id);
            let f = self.st.face(s.m.id);
            let keeps = f.reserve_space && f.hide == Hide::Never;
            s.reserve(&self.st, on && keeps && has_bar && !blocked_here);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    pub fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        self.windows_inner(true);
    }

    /// Lightweight window-list refresh for the Alt+Tab hot path: skips per-window DWM pair scans
    /// so opening or quick-tapping Alt+Tab stays instant (pairs stay fresh from window events).
    pub fn windows_for_switcher(&mut self) {
        self.windows_inner(false);
    }

    fn windows_inner(&mut self, refresh_pairs: bool) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        if let Some(h) = self.peek.active() {
            if list.iter().find(|w| w.hwnd == h).is_none_or(|w| w.minimized) {
                smooth_core::peek::cancel(&mut self.peek_state);
                self.peek.hide();
            }
        }
        let mut pins = {
            let day = st.today();
            let min = ((st.now / 60).rem_euclid(1440)) as u16;
            st.cfg.home.modes.active_pins(day.weekday() as u8, min).map(|s| s.to_vec()).unwrap_or_else(|| st.pins().to_vec())
        };
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let mut hidden = st.cfg.bar.hidden_apps.clone();
        if let Some(t) = &st.pin_try {
            hidden.retain(|h| h != t);
            if !pins.contains(t) {
                pins.push(t.clone());
            }
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &hidden);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        // A window may send its buttons before it is on the list.
        st.app_buttons.retain(|h, _| wins::exists(*h));
        st.marks.retain(|h, _| wins::exists(*h));
        st.mark_exes.retain(|h, _| st.marks.contains_key(h));
        let active_prog_ids: std::collections::HashSet<String> = st.tasks.iter().filter(|t| st.mark(t).0 != os::buttons::Progress::None).map(|t| t.id.clone()).collect();
        st.progress_vel.retain(|id, _| active_prog_ids.contains(id));
        let stage_enabled = st.cfg.bar.stage.enabled;
        if stage_enabled && refresh_pairs {
            // Prune StageFlow only for truly closed windows (`!IsWindow`), NEVER wiping cloaked windows on other Virtual Desktops!
            let valid_desks = wins::all_desktop_ids();
            self.stage_mgr.prune_dead(wins::exists, &valid_desks);
            self.stage_snapshots.retain(|h, _| wins::exists(*h));
        } else if !stage_enabled && !self.stage_snapshots.is_empty() {
            self.stage_snapshots.clear();
        }
        st.icons.borrow_mut().retain(|k, _| k.strip_prefix("button:").is_none_or(|k| k.split(':').next().and_then(|h| h.parse().ok()).is_some_and(|h: isize| st.app_buttons.contains_key(&h))));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        // The last window of the app that is being looked at is gone, so there is nothing to look at.
        if matches!(self.panel(), Some(What::Windows(id)) if !self.st.owner.values().any(|o| o == id)) {
            self.close(!self.soft);
        }
        let mut desk_changed = false;
        if stage_enabled && refresh_pairs {
            // Check for Virtual Desktop switch BEFORE `activated()` so `stage_on_focus()` never runs
            // with the new desktop's windows while `stage_mgr.current_desktop` still points at the old desktop!
            let cur_desk = wins::current_desktop_id();
            desk_changed = cur_desk != self.stage_mgr.current_desktop();
            if desk_changed {
                (self.stage_reveal, self.stage_reveal_left, self.stage_dwell, self.stage_hover, self.stage_dragging) = (None, None, None, None, None);
                // Abort any in-flight transition on the outgoing desktop without activating its windows (avoids yanking Windows back!).
                self.stage_abort_pending();
                let fg_h = wins::root_owner(wins::foreground());
                let active_for_desk = if self.st.wins.iter().any(|w| w.hwnd == fg_h) { fg_h } else { self.st.active };
                let snap = self.stage_snapshot();
                let work = self.stage_work_areas();
                let cfg = self.stage_config();
                let active_ok = !self.game && !self.run.trial && !self.run.hands_off;
                let fx = self.stage_mgr.set_desktop(cur_desk, &snap, active_for_desk, &cfg, &work, active_ok);
                if active_ok {
                    wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);
                    if !fx.is_empty() {
                        self.stage_animate_and_execute(fx, None, None);
                    } else {
                        self.stage_sync_strips();
                    }
                }
            }
        }
        let prev_active = self.st.active;
        self.activated();
        if refresh_pairs {
            self.update_pairs();
        }
        if self.st.active == prev_active {
            self.sync_match_dwm();
        }
        if self.panel() == Some(&What::Switcher) {
            let live: std::collections::HashSet<isize> = self.st.wins.iter().map(|w| w.hwnd).collect();
            let mut dead: Vec<isize> = self.switch_all.iter().copied().filter(|h| !live.contains(h)).collect();
            if self.st.stage_switcher_active() {
                for s in &self.switch_stages_all {
                    match s {
                        SwitchStage::Group { windows, .. } => {
                            for &h in windows {
                                if !live.contains(&h) && !dead.contains(&h) {
                                    dead.push(h);
                                }
                            }
                        }
                        SwitchStage::Floating(h) => {
                            if !live.contains(h) && !dead.contains(h) {
                                dead.push(*h);
                            }
                        }
                    }
                }
            }
            for h in dead {
                self.leave_switcher(h);
            }
        }
        if stage_enabled && refresh_pairs && !desk_changed && !self.game && !self.run.trial && !self.run.hands_off && !self.bringing.as_ref().is_some_and(|b| b.stage.is_some()) {
            let snap = self.stage_snapshot();
            let (pend_restore, pend_tuck) = self.stage_pending_lists();
            self.stage_mgr.sync_windows_with_pending(&snap, &self.st.cfg.bar.stage.excluded, self.st.cfg.bar.stage.grouping, &pend_restore, &pend_tuck);
            wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);
            // Reconcile newly launched or cross-monitor dragged active windows whose `HSHELL_WINDOWACTIVATED`
            // arrived before `Tick::Windows` added them to `st.wins` or while `stage_focus_guard` was active.
            let active = self.st.active;
            let active_needs_focus = active != 0
                && self.stage_launch.is_none()
                && self.stage_anim.is_none()
                && self.stage_wait.is_none()
                && !self.stage_focus_guard.is_some_and(|t| t > Instant::now())
                && self
                    .st
                    .wins
                    .iter()
                    .find(|w| w.hwnd == active && !w.minimized)
                    .is_some_and(|w| self.stage_mgr.group_of(active).is_some_and(|gid| self.stage_mgr.active_group_id(w.monitor) != Some(gid)));
            if active_needs_focus {
                self.stage_on_focus(active);
            } else if self.stage_launch.is_none() {
                self.stage_sync_strips();
            }
        }
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
        self.look_for_mixer();
    }

    /// Step aside on screens where something covers everything; let go of the keys during games.
    pub fn look_around(&mut self) {
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        let mut played: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.face(s.m.id).hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // Determine whether a fullscreen window is genuinely ON TOP of this screen (never let a borderless
            // fullscreen game sitting in the background behind a desktop window block the taskbar, AND never
            // let a tiny focused dialog/popup hide a borderless fullscreen game right behind it!).
            let mon_area = (s.m.w as f32 * s.m.h as f32).max(1.0);
            let front_on_mon = front != 0 && wins::monitor_of(front) == s.m.id;
            let front_is_full = front_on_mon && wins::fullscreen(front) == Some(s.m.id);
            let front_covers_desk = front_on_mon && wins::frame_info(front).is_some_and(|(r, max)| max || (r.w * r.h) >= mon_area * 0.25);
            let full_h = if front_is_full {
                Some(front)
            } else if front_covers_desk {
                None
            } else {
                let mut found = None;
                for w in self.st.wins.iter().filter(|w| w.monitor == s.m.id && !w.minimized).take(8) {
                    if wins::fullscreen(w.hwnd) == Some(s.m.id) {
                        found = Some(w.hwnd);
                        break;
                    }
                    // Stop at the first normal-sized desktop window covering this monitor so a background
                    // borderless game underneath it is never mistaken for being on top.
                    if let Some((r, max)) = wins::frame_info(w.hwnd) {
                        if max || (r.w * r.h) >= mon_area * 0.25 {
                            break;
                        }
                    }
                }
                found
            };
            // A screen that was covered before the switch stays so: there the game can really be seen.
            if let Some(h) = full_h.filter(|&h| !self.stage_passes_over(h) || self.covered.contains(&s.m.id)) {
                covered.push(s.m.id);
                // Only block mouse-at-edge reveal (`played`) when the game actually has foreground focus (`h == front`).
                // When a borderless fullscreen game is in the background, moving the mouse to the screen bezel still reveals the bar!
                if h == front {
                    let (exe, class, game) = self.plays(h, true);
                    if self.st.cfg.games.step_aside && smooth_core::anticheat::keeps_the_edge(&exe, &class, game) {
                        played.push(s.m.id);
                    }
                }
            }
        }
        let front_full = wins::fullscreen(front).is_some();
        let detected = self.st.cfg.games.step_aside && self.plays(front, front_full).2;
        // Keep Smoove awake while a panel opened via Windows key is still in use over the game.
        let coming = self.called.is_some_and(|t| t.elapsed() < CALLED || self.shown.panel.is_some());
        // Never tear down the keyboard hook or toggle game mode while Alt+Tab is actively open.
        let switching = keys::SWITCHING.load(Relaxed) || self.panel() == Some(&What::Switcher) || self.stage_passes_over(front);
        let game = next_game_state(self.game, detected, coming, switching);
        // Before `play`, which arranges the windows again by what is on the screens now.
        let prev_screens = (std::mem::replace(&mut self.covered, covered), std::mem::replace(&mut self.played, played));
        if game != self.game {
            // Windows drops a hook without a word when it was kept waiting, so begin with a new one, on the way in as well:
            // it has to last for the whole game.
            keys::stop();
            os::shell_menu::stop_hook();
            self.end_zones();
            self.play(game);
        }
        self.still_wanted();
        if !self.run.trial && self.st.cfg.general.replace_taskbar && !self.game {
            taskbar::cover();
        }
        if prev_screens != (self.covered.clone(), self.played.clone()) {
            self.sync_match_dwm();
            if self.st.cfg.bar.stage.enabled && !self.game {
                let active_mon = self.stage_launch.as_ref().map(|l| l.monitor).or_else(|| self.stage_anim.as_ref().map(|p| p.monitor)).or_else(|| self.stage_wait.as_ref().map(|w| w.monitor));
                if active_mon.is_some_and(|m| self.stage_transition_blocked(m)) {
                    self.stage_abort_pending();
                }
                self.stage_sync_strips();
            }
        }
        self.sync_films();
        self.tell_clips();
        // Where our own message has to wait, that of the Game Bar is the only one.
        let clips = self.st.cfg.alerts.clips && self.st.cfg.alerts.place != AlertPlace::Off;
        os::captures::ours(clips && !self.run.trial && !self.run.hands_off && !self.free_screens().is_empty());
        self.aside();
    }
    /// Whose window it is, of which class, and whether that is a game.
    pub(crate) fn plays(&self, h: isize, full: bool) -> (String, String, bool) {
        let exe = self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.exe.clone()).unwrap_or_else(|| {
            let pid = wins::pid(util::hwnd(h));
            if pid > 4 && pid != std::process::id() {
                util::process_path(pid).unwrap_or_default()
            } else {
                String::new()
            }
        });
        let class = wins::window_class(h);
        let lower = exe.to_lowercase();
        let markers = !smooth_core::anticheat::is_desktop_class(&class) && !smooth_core::anticheat::is_desktop_app(&lower) && wins::has_game_files(&exe);
        let store = full && wins::listed_game(&lower);
        let d3d = full && wins::game_running();
        let game = smooth_core::anticheat::classify_game(&exe, &class, &self.st.cfg.games.exes, full, store, d3d, markers);
        (exe, class, game)
    }
    /// Go away for a game, or come back from it.
    /// Per-monitor fullscreen hiding is handled in `aside()` so secondary monitors stay usable like native Windows.
    fn play(&mut self, game: bool) {
        self.game = game;
        self.st.playing = game;
        self.pad_done();
        self.sync_camera();
        if let Some(svc) = &self.smoovedrop {
            svc.set_paused(game && self.st.cfg.lan_share.pause_in_games);
        }
        self.sync_match_dwm();
        self.game_win_override = None;
        if game {
            (self.revealed, self.revealed_left) = (None, None);
            (self.stage_reveal, self.stage_reveal_left, self.stage_dwell, self.stage_hover, self.stage_dragging) = (None, None, None, None, None);
            self.stage_flying_out.clear();
            self.stage_wait = None;
            self.stage_win_drag = None;
            self.stage_snapshots.clear();
            self.stage_abort_pending();
            self.stage_host.hide_all();
            wins::reset_tracked_stage_transitions();
            self.tour_due |= matches!(self.panel(), Some(What::Tour(_)));
            self.privacy_due |= matches!(self.panel(), Some(What::Privacy(_))) && !self.st.privacy_known();
            // A model on this computer would take the graphics card away from the game. Unload VRAM immediately!
            if self.st.chat.as_ref().is_some_and(|c| c.tool.local()) {
                self.ask_stop();
            }
            jobs::unload_local_models(&self.link);
            jobs::ai_warm_sleep(&self.link, true);
            self.voice_cancel();
            if !(self.st.cfg.voice.enabled && self.st.cfg.voice.wake_word && self.st.cfg.voice.wake_in_fullscreen) {
                crate::voice_engine::unload_warm_whisper();
                self.st.voice_warm = false;
            }
            self.sync_wake_listener();
            self.close(false);
            self.sync_keys();
            taskbar::set_enforcing(false);
            wins::set_follow(false);
            self.cancel(Tick::Stats);
            self.cancel(Tick::Edge);
            if self.listening {
                self.listening = false;
                audio::stop_listening();
            }
        } else {
            self.take_over();
            // Never re-engage StageFlow or reload multi-GB local models into VRAM during a brief `Win` key press in a game!
            if self.called.is_none() && self.st.cfg.bar.stage.enabled && !self.run.trial && !self.run.hands_off && !self.bringing.as_ref().is_some_and(|b| b.stage.is_some()) {
                if !self.stage_mgr.is_current_desktop_engaged() {
                    self.stage_engage();
                } else {
                    self.windows();
                    if self.st.active != 0 {
                        self.stage_on_focus(self.st.active);
                    }
                    wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);
                    self.stage_sync_strips();
                }
            }
            if self.called.is_none() && self.st.warm_status == WarmStatus::PausedInGame {
                self.st.warm_status = WarmStatus::Off;
            }
            if self.called.is_none() && self.st.cfg.search.local_idle == smooth_core::config::LocalIdle::Always && !self.ai_manually_unloaded {
                if let Some(model) = self.preferred_ollama_model() {
                    jobs::update_local_idle(&self.link, smooth_core::config::LocalIdle::Always, Some(model));
                }
            }
            if self.tour_due || self.privacy_due {
                self.later(Tick::Tour, TOUR_AFTER_GAME);
            }
        }
        self.dirty |= topic::CLOCK;
    }
    /// The Windows key was pressed in a game: be there before Start opens. Once that is closed the game is in front
    /// again, and everything leaves by itself.
    pub fn called_in_game(&mut self) {
        if self.game {
            self.called = Some(Instant::now());
            self.play(false);
        }
    }
    /// Above all other windows again.
    fn raise(&self) {
        for s in &self.screens {
            // A tray app's own popup must be free to appear over Quick settings.
            if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                s.raise();
            }
        }
    }
    /// Fold the floating bar of a screen into its button, or bring it back.
    pub fn fold(&mut self, on: isize) {
        if !self.st.floating(on) {
            return;
        }
        let folded = !self.st.face(on).folded;
        if folded {
            self.close(true);
        }
        let name = self.st.screen_name(on).to_string();
        self.set(|c| c.bar.on_mut(&name).folded = folded);
    }
    /// The pointer has called the bar on this screen.
    pub fn reveal_on(&mut self, id: isize) {
        (self.revealed, self.revealed_left) = (Some(id), None);
        self.aside();
        if let Some(s) = self.screen(id) {
            s.raise();
        }
        self.after(Tick::Leave, 40);
    }
    /// A bar that the pointer has called stays for as long as that is near.
    fn still_wanted(&mut self) {
        let Some(m) = self.revealed else {
            self.revealed_left = None;
            return;
        };
        let near = !self.game && (self.walking.is_some() || self.screens.iter().any(|s| s.m.id == m && self.near(s)));
        let hovering_bar = self.hover.as_ref().is_some_and(|(_, slot, _)| !matches!(slot, Slot::Desktop | Slot::Banner(_)));
        let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || hovering_bar || !matches!(self.grab, crate::input::Grab::None);
        if near || busy {
            self.revealed_left = None;
        } else if self.revealed_left.get_or_insert_with(Instant::now).elapsed() >= LEAVE {
            (self.revealed, self.revealed_left) = (None, None);
            return;
        }
        // Nobody tells us about a pointer that is over another program.
        self.after(Tick::Leave, if self.revealed_left.is_some() { 12 } else { 25 });
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        let now = Instant::now();
        let has_banners = !self.st.banner_ids(now).is_empty();
        let has_clip = has_banners && self.st.has_clip_banner(now);
        if has_clip {
            // Player-triggered clip notifications (Win+Alt+G) belong on the current active/game screen, not the other monitor.
            let front_mon = wins::monitor_of(wins::foreground());
            let target = self
                .screens
                .iter()
                .map(|s| s.m.id)
                .find(|&m| m == front_mon)
                .or_else(|| {
                    let here = self.here();
                    self.screens.iter().map(|s| s.m.id).find(|&m| m == here)
                })
                .or_else(|| self.screens.first().map(|s| s.m.id));
            self.shown.banner_monitor = target;
        } else {
            let primary_id = self.screens.iter().find(|s| s.m.primary).map(|s| s.m.id).unwrap_or_else(|| self.here());
            let preferred = match self.st.cfg.alerts.monitor {
                smooth_core::config::AlertMonitor::Primary => primary_id,
                smooth_core::config::AlertMonitor::Cursor => self.here(),
            };
            // Never jump banners off the primary screen just because a non-game borderless/maximized window is open:
            // only fall back when a real fullscreen game is active on preferred (and never if `stay_on_primary` is on).
            let preferred_gaming = self.played.contains(&preferred) || (self.game && wins::monitor_of(wins::foreground()) == preferred);
            if !has_banners {
                self.shown.banner_monitor = None;
            } else if !preferred_gaming {
                self.shown.banner_monitor = Some(preferred);
            } else if self.st.cfg.alerts.stay_on_primary {
                self.shown.banner_monitor = None;
            } else {
                let free = self.free_screens();
                self.shown.banner_monitor = free.into_iter().next();
            }
        }
        self.ring();
        for n in 0..self.screens.len() {
            let has_bar = self.has_bar(n);
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            let played = self.played.contains(&id);
            // Match native Windows taskbar: any fullscreen monitor (or non-bar monitor) keeps the screen edge completely to itself.
            self.screens[n].keep_off(&self.st, !has_bar || full || self.game || played);
            let s = &self.screens[n];
            // While somebody chooses how it should look, it can be seen.
            let shown = has_bar && matches!(self.panel(), Some(What::Welcome(_) | What::Privacy(_)));
            // Folded by hand; the edge does not bring it back, and it leaves from under the pointer.
            let floating = has_bar && self.st.floating(id);
            let folded = floating && self.st.face(id).folded && !shown;
            let away = !has_bar || full || folded || !shown && (self.st.face(id).hide == Hide::Always || self.reached.contains(&id));
            // It does not leave from under the pointer, except for something that is full screen.
            if has_bar && away && !full && !floating && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| alone(&self.st, &p.what, !has_bar || full || self.called.is_some()));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            let banner = has_banners && self.shown.banner_monitor == Some(id) && (!played || has_clip);
            // The card of a screenshot is the pill still, and the rest of the bar stays away.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill while it is pointed at.
            let home = crate::overlay::home_island(&self.st, id);
            let pointed = has_bar && s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(i), _)) if w == s.input && i == home);
            let side = Side::of(Scene {
                away,
                revealed: has_bar && !played && !self.game && !floating && self.revealed == Some(id),
                used: has_bar
                    && (self.shown.ring.is_some_and(|r| r.0 == id)
                        || self.tray_menu.as_ref().is_some_and(|tm| tm.input == s.input)
                        || panel == Some(false) && !shot
                        || panel.is_none() && menu && !matches!(self.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::Folded)))),
                middle: panel == Some(true) || (!has_bar && menu) || cargo || banner || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: has_bar && !full && (pointed || shot || self.news(false)),
                folded: folded && !full && !played && !self.game,
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            // Per-monitor native fullscreen isolation (and silent non-bar monitors): when nothing of Smoove
            // is open on a fullscreen or bar-less monitor, hide BOTH `show` and `input` via `SW_HIDE`.
            let hide_window = (!has_bar || full || played) && side == Side::Gone;
            self.screens[n].vanish(hide_window);
            if pointed && !full {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.volume_until.is_some_and(|t| t > now) || !full && (shot || st.pill_toast().is_some() || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(match self.st.face(s.m.id).edge {
            Edge::Bottom => s.m.y + s.m.h - y,
            Edge::Top => y - s.m.y,
            Edge::Left => x - s.m.x,
            Edge::Right => s.m.x + s.m.w - x,
        })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| if self.st.face(s.m.id).edge.vertical() { s.point(0, y - s.m.y).1 } else { s.point(x - s.m.x, 0).0 })
    }
    /// Look again soon whether the pointer wants the bar.
    fn watch_edge(&mut self) {
        let (at, now) = (self.pointer(), Instant::now());
        if self.moved.0 != at {
            self.moved = (at, now);
        }
        let idle = now - self.moved.1;
        let mut ms = next_look(idle);
        if self.stage_dwell.is_some() || self.stage_reveal_left.is_some() {
            ms = ms.min(20);
        } else if self.stage_reveal.is_some() || (idle < Duration::from_secs(2) && self.stage_needs_edge_watch()) {
            ms = ms.min(70);
        }
        self.after(Tick::Edge, ms);
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        // Over a fullscreen video/app, require hitting the literal bezel (3px) so video controls never trigger it accidentally.
        let lim = if self.covered.contains(&s.m.id) { (3.0 * s.scale).max(3.0) } else { (8.0 * s.scale).max(6.0) };
        self.depth(s).is_some_and(|d| (d as f32) <= lim)
    }
    fn near(&self, s: &Overlay) -> bool {
        let zone = (crate::layout::strip(&self.st, s.m.id) + 14.0) * s.scale;
        self.depth(s).is_some_and(|d| (d as f32) < zone)
    }

    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
        if self.st.keep_awake && self.st.battery.as_ref().is_some_and(|bat| !bat.plugged && bat.percent <= 15) {
            self.st.keep_awake = false;
            self.st.keep_awake_until = None;
            self.st.keep_awake_total = 0;
            power::set_keep_awake(false, true);
            self.say(tr("Keep Awake paused"), tr("Battery is below 15%"));
            self.dirty |= topic::PILL | topic::VIEW;
        }
        let _ = self.to.power.send(power::Pick::Refresh(self.power_gen));
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            let today = self.st.today();
            self.st.screen.add(today, &id, secs);
            if self.st.focus_active() {
                self.st.focus_time.add(today, &id, secs);
            }
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    /// The apps used the most. Before the list of apps is there they go by their path, and among those are
    /// installers and the like, which nobody wants to start again.
    fn often(&self) -> Vec<String> {
        let st = &self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let known = |id: &str| {
            if st.app(id).is_some() {
                return Some(id.to_string());
            }
            if let Some(i) = smooth_core::tasks::match_app("", id, &apps) {
                return Some(apps[i].0.to_string());
            }
            let low = id.to_lowercase();
            let passing = ["\\temp\\", "setup", "install", "update", "\\windows\\", "smoove", "smooth"].iter().any(|w| low.contains(w));
            (low.contains(":\\") && !passing && std::path::Path::new(id).is_file()).then(|| id.to_string())
        };
        st.screen.favourites(st.today(), known)
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    /// The screens where a message is in nobody's way: nothing is full screen there, and no game is played on them.
    fn free_screens(&self) -> Vec<isize> {
        let front = wins::foreground();
        let play = self.game.then(|| wins::monitor_of(front));
        self.screens.iter().map(|s| s.m.id).filter(|m| !self.covered.contains(m) && play != Some(*m)).collect()
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Whether the App folders manager is currently open in the desktop window.
    pub fn folders_open(&self) -> bool {
        self.shown.desk == Some(Desk::Folders)
    }

    /// Show Settings or App folders in Smoove's own desktop window, which stays until closed.
    fn open_desk(&mut self, desk: Desk) {
        let id = self.here();
        let from = self.screen(id).filter(|_| self.motion.panel().is_some()).and_then(|s| s.source(&self.st));
        if self.shown.panel.is_some() {
            self.close(false);
        }
        self.close_menu();
        self.set_field(None);
        self.show_focus(None);
        self.pad_done();
        self.st.drafts.insert(Field::SettingsSearch, TextBox::default());
        self.shown.tip = None;
        let fresh = self.screens.desk.is_none();
        if fresh && !self.st.screen_name(id).is_empty() {
            self.st.bar_of = self.st.screen_name(id).into();
        }
        let switched_kind = self.shown.desk.is_some_and(|was| std::mem::discriminant(&was) != std::mem::discriminant(&desk));
        if fresh {
            let Some(m) = self.screen(id).or(self.screens.first()).map(|s| s.m.clone()) else { return };
            let (w, h) = self.desk_size(&m);
            let (x, y) = self.desk_at.filter(|(x, y)| util::monitor_at(x + w / 2, y + 40) == m.id).unwrap_or((m.x + (m.w - w) / 2, m.y + (m.h - h) * 2 / 5));
            let title = match desk {
                Desk::Settings(_) => format!("{} - {}", tr("Settings"), smooth_core::APP),
                Desk::Folders => format!("{} - {}", tr("App folders"), smooth_core::APP),
            };
            let Ok(win) = win::desk(&title, x, y, w, h, self.st.pal.dark) else { return };
            let at = util::Monitor { id: win, x, y, w, h, ..m };
            self.st.desk = win;
            match Overlay::desk(&self.gfx, &self.st, &at) {
                Ok(o) => self.screens.desk = Some(o),
                Err(_) => {
                    self.st.desk = 0;
                    return win::destroy(win);
                }
            }
            self.launch = from.map(|f| (id, f));
            win::cloak(win, self.launch.is_some());
            self.restyle();
        }
        if fresh || switched_kind {
            self.prepare(&desk.what());
        }
        if let Desk::Settings(page) = desk {
            (self.st.reset_ask, self.st.talks_doomed, self.st.wipe) = (None, false, None);
            if !self.st.settings_focus_pending {
                self.st.settings_focus = None;
                self.cancel(Tick::SettingFocus);
            }
            if page == Page::Ai {
                self.ask_look();
            }
            if page == Page::Users {
                self.look_inbox(false);
            }
        }
        self.shown.desk = Some(desk);
        self.desk_active = true;
        self.dirty |= topic::VIEW;
        // Once there is something in it.
        self.after(Tick::Desk, 20);
    }
    /// It has been painted and can be seen.
    fn show_desk(&mut self) {
        let win = self.st.desk;
        if win == 0 {
            return;
        }
        win::visible(win, true);
        if !self.run.hands_off && wins::foreground() != win {
            wins::activate(win);
        }
    }
    /// The settings have been painted for the first time and set out from the pill.
    fn launch_desk(&mut self) {
        let Some((id, from)) = self.launch.take() else { return };
        let (st, motion) = (&self.st, self.motion);
        let way = match (&mut self.screens.desk, self.screens.all.iter_mut().find(|s| s.m.id == id)) {
            (Some(d), Some(s)) => d.launch(st, motion, s, from).unwrap_or_default(),
            _ => Duration::ZERO,
        };
        self.later(Tick::DeskOpen, (way.as_millis() as u64).max(20));
    }
    /// They are in their own window from now on, wherever they have got to.
    fn land_desk(&mut self) {
        self.launch = None;
        self.cancel(Tick::DeskOpen);
        self.cancel(Tick::DeskLand);
        win::cloak(self.st.desk, false);
        if let Some(d) = &mut self.screens.desk {
            let _ = d.settle_down(&self.st, self.motion);
        }
        for s in &mut self.screens {
            s.clear_sky(&self.st);
        }
    }
    pub fn close_desk(&mut self) {
        self.cancel(Tick::Desk);
        self.cancel(Tick::DeskOpen);
        self.cancel(Tick::DeskLand);
        self.cancel(Tick::SettingFocus);
        self.st.settings_focus = None;
        self.st.settings_focus_pending = false;
        self.launch = None;
        self.set_field(None);
        self.show_focus(None);
        self.pad_done();
        let win = std::mem::take(&mut self.st.desk);
        self.desk_at = win::bounds(win).map(|b| (b.0, b.1)).or(self.desk_at);
        self.shown.desk = None;
        self.shown.tip = None;
        self.desk_active = false;
        if self.hover.is_some_and(|h| h.0 == win) {
            (self.hover, self.pointer) = (None, None);
        }
        self.st.drafts.remove(&Field::SettingsSearch);
        let mut old = self.screens.desk.take();
        for s in &mut self.screens {
            s.clear_sky(&self.st);
        }
        let flies = !self.quit && self.visible && win::bounds(win).is_some() && old.as_mut().is_some_and(|d| self.sink_desk(d));
        match old {
            Some(d) if flies => {
                // It goes when the glass has surely been seen elsewhere.
                self.old_desks.push((win, d));
                self.later(Tick::DeskGone, 40);
            }
            old => {
                // First the window, so that Windows still has a picture of it to fade out.
                win::destroy(win);
                drop(old);
            }
        }
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
    }
    fn sink_desk(&mut self, d: &mut Overlay) -> bool {
        let id = util::monitor_at(d.m.x + d.m.w / 2, d.m.y + d.m.h / 2);
        let Some(s) = self.screens.all.iter_mut().find(|s| s.m.id == id) else { return false };
        d.leave_for(&self.st, self.motion, s).unwrap_or(false)
    }
    /// The settings have the keyboard.
    pub fn at_desk(&self) -> bool {
        self.desk_active && self.st.desk != 0 && self.shown.menu.is_none() && (self.shown.panel.is_none() || self.soft)
    }
    /// In pixels, on that screen.
    fn desk_size(&self, m: &util::Monitor) -> (i32, i32) {
        let k = m.scale * self.st.cfg.general.size.factor();
        let ctx = crate::ui::Ctx { apps: 0, monitor: 0, w: m.w as f32 / k, h: m.h as f32 / k };
        let (w, h) = crate::views::size(&self.st, &self.gfx.shared, ctx, &What::Settings(Page::General));
        ((w * k).round() as i32, (h * k).round() as i32)
    }
    fn desk_moved(&mut self) {
        let Some((x, y, w, h)) = win::bounds(self.st.desk) else { return };
        let Some(m) = util::monitors().into_iter().find(|m| m.id == util::monitor_at(x + w / 2, y + h / 2)) else { return };
        let k = m.scale * self.st.cfg.general.size.factor();
        let Some(d) = &mut self.screens.desk else { return };
        (d.m.x, d.m.y) = (x, y);
        if (d.scale - k).abs() > 0.001 {
            self.desk_again();
        } else {
            crate::uia::publish(self);
        }
    }
    /// The same at another scale.
    fn desk_again(&mut self) {
        self.land_desk();
        let win = self.st.desk;
        let Some((x, y, w, h)) = win::bounds(win) else { return };
        let Some(m) = util::monitors().into_iter().find(|m| m.id == util::monitor_at(x + w / 2, y + h / 2)) else { return };
        let Some(old) = self.screens.desk.take() else { return };
        self.shown.still = old.surface(Slot::Sheet).map(|s| s.page.scrolled());
        let size = self.desk_size(&m);
        // It grows around its middle, and its top stays on the screen.
        let (x, y) = (x + (w - size.0) / 2, (y + (h - size.1) / 2).max(m.y));
        // A window has room for one of them only.
        drop(old);
        win::place(win, x, y, size.0, size.1);
        match Overlay::desk(&self.gfx, &self.st, &util::Monitor { id: win, x, y, w: size.0, h: size.1, ..m }) {
            Ok(o) => self.screens.desk = Some(o),
            Err(_) => return self.close_desk(),
        }
        self.restyle();
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        if self.panel() == Some(&What::Voice) && what != What::Voice && self.st.voice_phase.active() {
            self.voice_cancel();
        }
        if let What::Settings(page) = what {
            if page != Page::Keys {
                self.pad_done();
            }
            if self.panel() == Some(&What::Preview) {
                self.close_preview();
            }
            return self.open_desk(Desk::Settings(page));
        }
        if what == What::Folders {
            if self.panel() == Some(&What::Preview) {
                self.close_preview();
            }
            return self.open_desk(Desk::Folders);
        }
        if matches!(what, What::Start | What::Menu(Menu::Home | Menu::Power)) {
            (self.st.can_hibernate, self.st.update_waits) = (util::session::can_hibernate(), util::session::update_waits());
        }
        // Something in the settings may open a panel, but there is no bar in there.
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything, and there is none in the window of the settings.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let home = crate::overlay::home_island(&self.st, monitor);
        let island = match &what {
            What::Widget(i) => *i,
            What::Notifications => Island::Notifications,
            What::Weather | What::Calendar | What::Quick(_) => Island::Status,
            What::Windows(_) => Island::Apps,
            What::FolderMenu(_) => Island::Folders,
            What::Start | What::StartApps if crate::overlay::start_over_apps(&self.st, monitor) => Island::Apps,
            _ => home,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if let What::FolderMenu(fid) = &what {
                if let Some(surf) = s.surface(Slot::Bar(Island::Folders)) {
                    if let Some(spot) = surf.page.out.spots.iter().find(|sp| matches!(sp.act, Act::Toggle(What::FolderMenu(id)) if id == *fid)) {
                        return Some(spot.r.offset(surf.rect.x, surf.rect.y));
                    }
                }
            }
            s.island(island).or_else(|| s.island(home))
        });
        let fresh = self.panel() != Some(&what);
        if fresh && self.panel() == Some(&What::Start) {
            self.search_leaves();
        }
        // If another panel replaces an open Smoove Preview, tear down Preview cleanly so media playback
        // stops and `PREVIEW_OPEN` never leaks to swallow Spacebar in Start Search / Explorer!
        if fresh && self.panel() == Some(&What::Preview) {
            self.preview_hold.close();
            keys::PREVIEW_OPEN.store(false, Relaxed);
            self.preview_media_stop();
            self.st.preview_playing = false;
            self.st.preview_media_pos = 0;
            self.st.preview_media_dur = 0;
            self.st.preview_media_error = None;
            self.st.preview_pinned = false;
            self.st.preview = None;
            self.st.preview_image = None;
        }
        self.tour_due &= !matches!(what, What::Tour(_));
        self.privacy_due &= !matches!(what, What::Privacy(_));
        if let Some(was) = self.panel().cloned() {
            self.introduced(&was, Some(&what));
        }
        if !what.start() {
            self.st.here = false;
        }
        self.opened(&what);
        if what != What::Home {
            self.tab_back();
        }
        let was = std::mem::take(&mut self.soft);
        self.sync_folder_menu(&what);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        // Normally the switcher stays non-activating so the active app keeps focus while Alt is held;
        // inside a fullscreen game, unhide the overlay FIRST and then take focus so exclusive-fullscreen
        // games yield their swapchain and Smoove holds foreground rights when releasing Alt.
        if (what != What::Switcher || self.game) && !self.run.hands_off {
            if self.screen(monitor).is_some_and(|s| s.is_vanished()) {
                self.aside();
            }
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) && !wins::is_taskbar(front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
        if self.st.cfg.bar.stage.enabled {
            self.stage_sync_strips();
        }
    }
    /// The open pill turns into the search, with this already typed.
    pub fn search_here(&mut self, text: &str) {
        let monitor = self.shown.panel.as_ref().filter(|p| p.what == What::Home).map(|p| p.monitor);
        self.st.here = monitor.is_some();
        self.open(What::Start, monitor, None);
        if !text.is_empty() {
            // What is typed now counts more than what was kept.
            (self.st.chatting, self.st.only) = (false, Only::All);
            self.st.drafts.insert(Field::Search, TextBox::new(text));
            self.edited(Field::Search);
        }
    }
    /// The search closes or makes room, with everything that is in it. An AI goes on answering.
    fn search_leaves(&mut self) {
        let talk = std::mem::take(&mut self.st.chatting);
        self.st.ask_mark = None;
        self.search_left = Some((Instant::now(), talk));
        if talk && self.st.ask_view == AskView::Talk {
            self.talk_left = Some(Instant::now());
        }
    }
    /// What was found has been used, and the next search begins with nothing.
    pub fn search_used(&mut self) {
        if self.panel() != Some(&What::Start) {
            self.search_left = None;
            self.st.drafts.remove(&Field::Search);
        }
    }
    /// The search opens. The results are found again, because apps and files may have changed.
    fn search_returns(&mut self) {
        use smooth_core::kept::{back, Back, Left};
        let left = self.search_left.take();
        let back = back(Left {
            since: left.map_or(Duration::MAX, |l| l.0.elapsed()),
            text: left.is_some() && !self.st.draft(Field::Search).trim().is_empty(),
            talk: left.is_some_and(|l| l.1),
            busy: self.st.chat.as_ref().is_some_and(|c| c.stage.busy()),
            unseen: std::mem::take(&mut self.unseen) && self.st.chat.is_some(),
        });
        let st = &mut self.st;
        // Another view than the talk itself is only found again by whoever has just been there.
        if back == Back::Talk && (left.is_none_or(|l| !l.1) || st.chat.as_ref().is_some_and(|c| c.stage != Asked::Ready)) {
            st.ask_view = AskView::Talk;
        }
        st.chatting = back == Back::Talk && (st.chat.is_some() || st.ask_view != AskView::Talk);
        match back {
            Back::Empty => drop(st.drafts.insert(Field::Search, TextBox::default())),
            Back::Selected => st.drafts.entry(Field::Search).or_default().select_all(),
            Back::Same | Back::Talk => {}
        }
        if back == Back::Empty {
            st.only = Only::All;
        }
        const LATELY: Duration = Duration::from_secs(3600);
        let answered = st.chat.as_ref().is_some_and(|c| c.turns.iter().any(|t| !t.answer.is_empty()));
        st.last_answer = !st.chatting && answered && self.talk_left.is_some_and(|t| t.elapsed() < LATELY);
        (st.results, st.selected, st.finding) = (vec![], 0, false);
        self.set_field(Some(Field::Search));
        if !self.st.chatting && !self.st.draft(Field::Search).trim().is_empty() {
            self.edited(Field::Search);
        }
    }
    pub fn back_home(&mut self) {
        let monitor = self.shown.panel.as_ref().map(|p| p.monitor);
        self.open(What::Home, monitor, None);
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        if matches!(&what, What::Windows(_)) {
            let _ = self.to.audio.send(audio::Cmd::Watch(true));
        }
        self.opened(&what);
        if what != What::Home {
            self.tab_back();
        }
        prepare_open_soft(&mut self.st, &mut self.shown, &mut self.soft, &mut self.dirty, &mut self.timers, what, monitor, from);
        if self.st.cfg.bar.stage.enabled {
            self.stage_sync_strips();
        }
    }
    fn sync_folder_menu(&mut self, what: &What) {
        sync_folder_menu_state(&mut self.st, what);
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        let watch = matches!(w, What::Quick(Quick::Sound) | What::Windows(_)) || (matches!(w, What::Quick(Quick::Main)) && self.st.cfg.quick.controls.contains(&smooth_core::config::Control::Mixer));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start => {
                jobs::ai_tools(&self.link, &self.st.cfg.search.places);
                jobs::ai_models(&self.link);
                self.search_returns();
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Clips => self.open_clips(),
            What::Run => {
                self.st.drafts.insert(Field::Run, TextBox::default());
                self.st.run_selected = 0;
                self.st.run_error.clear();
                self.set_field(Some(Field::Run));
            }
            What::Emoji => {
                self.st.drafts.insert(Field::Emoji, TextBox::default());
                self.st.emoji_selected = 0;
                self.set_field(Some(Field::Emoji));
            }
            What::Settings(Page::Keys) => {
                self.st.quicklook = os::preview::quicklook_status();
            }
            What::Settings(Page::Ai) => {
                self.voice_refresh_status();
            }
            What::Widget(Island::Spaces) => {
                (self.st.space_edit, self.st.space_doomed) = (None, None);
                self.st.drafts.insert(Field::SpaceName, TextBox::default());
            }
            What::Folders => {
                let valid = self.st.folder_edit.filter(|id| self.st.folder(*id).is_some());
                let switched = valid != self.st.folder_edit || valid.is_none();
                self.st.folder_edit = valid.or_else(|| self.st.folders.first().map(|f| f.id));
                if switched {
                    self.st.folder_item_edit = None;
                    self.st.folder_adding_item = false;
                } else if let (Some(fid), Some(iid)) = (self.st.folder_edit, self.st.folder_item_edit) {
                    if self.st.folder(fid).is_none_or(|f| !f.items.iter().any(|i| i.id == iid)) {
                        self.st.folder_item_edit = None;
                    }
                }
                if let Some(f) = self.st.folder_edit.and_then(|id| self.st.folder(id)) {
                    let sync_name = switched || !self.st.drafts.contains_key(&Field::FolderName) || (self.st.field != Some(Field::FolderName) && self.st.draft(Field::FolderName).is_empty());
                    if sync_name {
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&f.name));
                    }
                } else {
                    self.st.drafts.remove(&Field::FolderName);
                }
                self.refresh_apps();
                self.ensure_folder_index(false);
                self.st.often = self.often();
            }
            What::PillApps | What::BarApps | What::StartApps => {
                self.st.drafts.insert(Field::PillApps, TextBox::default());
                self.set_field(Some(Field::PillApps));
                self.refresh_apps();
                self.ensure_folder_index(false);
                self.st.often = self.often();
            }
            What::Home | What::Calendar => {
                self.st.strip_at = 0;
                self.st.often = self.often();
                self.st.day = self.st.today();
                self.st.now = util::local_now();
                if matches!(w, What::Home) {
                    self.sync_camera();
                    if self.st.home_tab == HomeTab::SmooveDrop {
                        if let Some(svc) = &self.smoovedrop {
                            svc.announce_now();
                        }
                    } else if self.st.home_tab == HomeTab::Phone {
                        jobs::adb_devices(&self.link);
                    }
                }
            }
            What::Quick(q) => {
                self.st.night_light = power::night_light().unwrap_or(self.st.night_light);
                let _ = self.to.power.send(power::Pick::Refresh(self.power_gen));
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                        if matches!(q, Quick::Bluetooth) {
                            jobs::controllers(&self.link);
                        }
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                        jobs::controllers(&self.link);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Shutdown => drop(self.st.drafts.remove(&Field::Shutdown)),
            What::Widget(Island::Wallpaper) => {
                self.st.films.edit = None;
                jobs::wallpapers(&self.link, self.st.cfg.wallpaper.folder.clone());
                self.sync_films();
            }
            What::Widget(Island::Ai) => jobs::limits(&self.link, &self.st.cfg.ai, true),
            What::Widget(Island::Vpn) => self.vpn_opens(),
            What::Widget(Island::Fans) => (self.st.fans.ask, self.st.fans.open) = (None, None),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.st.stats_pill_hovered = false;
                self.st.frozen_proc_order.clear();
                self.st.frozen_net_order.clear();
                if matches!(w, What::Widget(Island::Network)) {
                    crate::vpn::detect(&self.link);
                }
                self.later(Tick::Stats, 0);
            }
            What::Widget(Island::SmooveDrop) => {
                jobs::check_admin_helper(&self.link);
                if let Some(svc) = &self.smoovedrop {
                    svc.announce_now();
                }
            }
            What::Widget(Island::Camera) => {
                self.sync_camera();
            }
            What::Widget(Island::PhoneMirror) => {
                jobs::adb_devices(&self.link);
            }
            What::Settings(page) => {
                self.st.ai_looked = false;
                self.st.about = self.about_this();
                self.setting_fields();
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
                jobs::check_admin_helper(&self.link);
                jobs::ai_tools(&self.link, &self.st.cfg.search.places);
                jobs::ai_models(&self.link);
                if *page == Page::Ai {
                    jobs::limits(&self.link, &self.st.cfg.ai, true);
                }
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.end_peek();
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        self.called = None;
        let Some(p) = self.shown.panel.take() else { return };
        self.tab_back();
        self.sync_camera();
        if p.what == What::Voice || (p.what == What::Start && self.st.voice_phase.active()) {
            self.voice_cancel();
        }
        if p.what == What::Start {
            self.search_leaves();
        }
        if p.what == What::Preview {
            self.preview_hold.close();
            keys::PREVIEW_OPEN.store(false, Relaxed);
            self.preview_media_stop();
            self.st.preview_playing = false;
            self.st.preview_media_pos = 0;
            self.st.preview_media_dur = 0;
            self.st.preview_media_error = None;
            self.st.preview_pinned = false;
            self.st.preview = None;
            self.st.preview_image = None;
        }
        if p.what.start() {
            self.st.here = false;
        }
        if matches!(p.what, What::FolderMenu(_)) {
            self.st.active_folder = None;
            self.st.folder_at = None;
            self.st.folder_selected = None;
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        self.introduced(&p.what, None);
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        self.st.quick_edit = false;
        self.st.quick_drag = None;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && !wins::is_taskbar(self.before) && self.screens.iter().any(|s| s.input == mine) {
            // The window that was in front may be the one that was just closed.
            let next = Some(self.before).filter(|w| wins::exists(*w)).or_else(|| self.st.wins.iter().find(|w| !w.minimized && wins::exists(w.hwnd)).map(|w| w.hwnd));
            if let Some(w) = next {
                wins::activate(w);
            }
        }
        self.before = 0;
        if self.st.cfg.bar.stage.enabled {
            self.stage_sync_strips();
        }
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        self.st.jump_list = None;
        self.cancel_app_menu();
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
            if self.st.cfg.bar.stage.enabled {
                self.stage_sync_strips();
            }
        }
    }
    pub fn prefetch_app_menu(&mut self, id: &str) {
        self.jump_seq = self.jump_seq.wrapping_add(1);
        let seq = self.jump_seq;
        self.jump_ready = None;
        self.jump_inflight = Some((seq, id.to_string()));
        let target = self.st.app(id).map(|a| a.target.clone()).unwrap_or_default();
        let mut extra_ids = Vec::new();
        for w in &self.st.wins {
            if self.st.owner.get(&w.hwnd).map(String::as_str) == Some(id) {
                for s in [&w.aumid, &w.exe] {
                    if !s.is_empty() && !s.eq_ignore_ascii_case(id) && !extra_ids.iter().any(|e: &String| e.eq_ignore_ascii_case(s)) {
                        extra_ids.push(s.clone());
                    }
                }
            }
        }
        jobs::jump_list(&self.link, seq, id.to_string(), target, extra_ids, self.st.cfg.bar.app_recent);
    }
    pub fn open_app_menu(&mut self, id: String, monitor: isize, x: f32, y: f32) {
        self.cancel_app_menu();
        if let Some((_, _, list)) = self.jump_ready.take().filter(|(_, aid, _)| *aid == id) {
            self.st.jump_list = (!list.is_empty()).then_some((id.clone(), list));
            self.open_menu(What::Menu(Menu::App(id)), monitor, x, y);
            return;
        }
        let seq = if let Some((seq, _)) = self.jump_inflight.as_ref().filter(|(_, aid)| *aid == id) {
            *seq
        } else {
            self.prefetch_app_menu(&id);
            self.jump_seq
        };
        self.jump_pending = Some((seq, id, monitor, x, y));
        self.after(Tick::AppMenu, 100);
    }
    pub fn cancel_app_menu(&mut self) {
        self.jump_pending = None;
        self.cancel(Tick::AppMenu);
    }
    fn peek_ctx(&self, hwnd: Option<isize>) -> smooth_core::peek::Context {
        smooth_core::peek::Context {
            enabled: self.st.cfg.bar.peek,
            in_windows_panel: matches!(self.panel(), Some(What::Windows(_))) && self.shown.menu.is_none(),
            game: self.game,
            covered: !self.covered.is_empty(),
            dragging: !matches!(self.grab, crate::input::Grab::None) || self.carry.is_some(),
            minimized: hwnd.is_some_and(|h| self.st.wins.iter().find(|w| w.hwnd == h).is_none_or(|w| w.minimized)),
        }
    }
    fn apply_peek(&mut self, step: smooth_core::peek::Step) {
        use smooth_core::peek::Step;
        match step {
            Step::Nothing => {}
            Step::Wait(_, ms) => self.after(Tick::Peek, ms),
            Step::Show(h) => {
                self.cancel(Tick::Peek);
                let below = self.shown.panel.as_ref().and_then(|p| self.screen(p.monitor)).map_or(0, |s| s.show);
                if !self.peek.show(h, below, &self.st.pal) {
                    smooth_core::peek::cancel(&mut self.peek_state);
                }
            }
            Step::Hide => {
                self.cancel(Tick::Peek);
                self.peek.hide();
            }
        }
    }
    pub fn hover_peek(&mut self, hwnd: Option<isize>) {
        let ctx = self.peek_ctx(hwnd);
        let step = smooth_core::peek::hover(&mut self.peek_state, hwnd, ctx, self.st.cfg.look.speed);
        self.apply_peek(step);
    }
    pub fn end_peek(&mut self) {
        let step = smooth_core::peek::cancel(&mut self.peek_state);
        self.apply_peek(step);
    }
    fn update_pairs(&mut self) {
        if !self.st.cfg.bar.window_pairs {
            if !self.st.pairs.is_empty() {
                self.st.pairs.clear();
            }
            return;
        }
        let mut frames = Vec::with_capacity(self.st.wins.len());
        for w in &self.st.wins {
            if w.minimized {
                frames.push(smooth_core::pairs::Frame { hwnd: w.hwnd, monitor: w.monitor, rect: Rect::default(), minimized: true, maximized: false });
            } else if let Some((rect, maximized)) = wins::frame_info(w.hwnd) {
                frames.push(smooth_core::pairs::Frame { hwnd: w.hwnd, monitor: w.monitor, rect, minimized: false, maximized });
            }
        }
        let works: Vec<(isize, Rect, f32)> = self.screens.iter().filter_map(|s| wins::work_area(s.m.id).map(|w| (s.m.id, w, s.scale))).collect();
        smooth_core::pairs::update(&mut self.st.pairs, &frames, &works, self.st.active);
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.st.films.menu_on = monitor;
        self.end_peek();
        self.clear_tray_menu();
        prepare_open_menu(&mut self.shown, &mut self.focus, &mut self.dirty, &mut self.timers, what, monitor, x, y);
        if !self.run.hands_off {
            if let Some(s) = self.screens.number_of(monitor).map(|n| &self.screens[n]) {
                // Ensure `s.show` (which renders the menu) is raised above StageFlow strips before syncing Z-order!
                win::raise(s.show);
                win::raise(s.input);
                let h = s.input;
                let front = wins::foreground();
                if front != h {
                    if !wins::is_taskbar(front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
        if self.st.cfg.bar.stage.enabled {
            self.stage_sync_strips();
        }
    }
    /// Open a context menu anchored near the Start button (or bottom-left of the screen) for `Win + X`.
    pub fn open_menu_at_start(&mut self, menu: Menu, monitor: isize) {
        let (x, y) = if let Some(s) = self.screens.number_of(monitor).map(|n| &self.screens[n]) {
            let edge_y = if self.st.face(monitor).edge == Edge::Top { 64.0 } else { (s.m.h as f32 / s.scale) - 64.0 };
            (28.0, edge_y)
        } else {
            (28.0, 600.0)
        };
        self.open_menu(What::Menu(menu), monitor, x, y);
    }
    /// Execute a C2 *Run* command, recording it in local history (`run.json`) on success or showing an inline error.
    pub fn execute_run_cmd(&mut self, cmd: String, admin: bool) {
        let cmd = cmd.trim().to_string();
        if cmd.is_empty() {
            return;
        }
        if smooth_platform::winx::execute_run(&cmd, admin) {
            self.st.run_history.record(&cmd);
            self.unsaved.run = true;
            self.after(Tick::Save, 500);
            self.st.run_error.clear();
            self.close(false);
        } else {
            self.st.run_error = tr("Could not run that command").into();
            self.dirty |= topic::VIEW;
        }
    }
    /// C3: Insert an emoji/kaomoji/symbol directly into the previously focused window without touching the clipboard.
    pub fn insert_emoji(&mut self, glyph: String) {
        if glyph.is_empty() {
            return;
        }
        if self.panel() == Some(&What::Clips) && self.st.cfg.general.clips_extras {
            match self.st.clips_tab {
                ClipsTab::Kaomoji => self.st.emoji_history.record_kaomoji(&glyph),
                ClipsTab::Symbols => self.st.emoji_history.record_symbol(&glyph),
                _ => self.st.emoji_history.record(&glyph),
            }
        } else {
            self.st.emoji_history.record(&glyph);
        }
        self.unsaved.emoji = true;
        self.after(Tick::Save, 500);
        let to = self.before;
        self.close(false);
        if to != 0 && wins::exists(to) {
            wins::activate(to);
            self.unicode_paste = Some((glyph, to, Instant::now(), None));
            self.later(Tick::Paste, 12);
        }
    }
    fn go_on_typing_unicode(&mut self) {
        let Some((text, to, since, mut there)) = self.unicode_paste.take() else { return };
        if since.elapsed() > Duration::from_secs(3) || !wins::exists(to) {
            return;
        }
        if wins::foreground() != to {
            there = None;
        } else if !keys::busy() && there.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(25) {
            keys::type_unicode(&text);
            return;
        }
        self.unicode_paste = Some((text, to, since, there));
        self.after(Tick::Paste, 12);
    }
    /// C6 & Stage Manager: Begin tracking an external window drag (zones when Shift held; drag-back to Stage strip when Stage Manager ON).
    fn zone_drag_start(&mut self, h: isize) {
        if self.game || self.run.trial || self.run.hands_off || h == 0 {
            return;
        }
        let want_zones = self.st.cfg.bar.zones;
        let want_stage = self.st.cfg.bar.stage.enabled && h != self.st.desk && !self.stage_host.is_own_window(h);
        if !want_zones && !want_stage {
            return;
        }
        self.zone_drag = Some(h);
        self.zone_target = None;
        if want_stage || want_zones {
            let pre_geom = wins::frame_info(h).map(|(r, maximized)| smooth_core::stage::WindowGeometry { rect: r, insets: wins::visible_source_insets(h).unwrap_or((7, 0, 7, 7)), maximized });
            self.stage_win_drag = Some((h, pre_geom, None));
        }
        self.later(Tick::Zones, 16);
    }
    fn step_zones(&mut self) {
        let Some(h) = self.zone_drag else {
            self.end_zones();
            return;
        };
        let want_zones = self.st.cfg.bar.zones;
        let want_stage = self.st.cfg.bar.stage.enabled && self.stage_win_drag.is_some();
        if self.game || (!want_zones && !want_stage) || !wins::exists(h) {
            self.end_zones();
            return;
        }
        if !win::primary_mouse_down() {
            // Mouse was released before EVENT_SYSTEM_MOVESIZEEND arrived: commit cleanly!
            self.zone_drag_end(h);
            return;
        }
        let (cx, cy) = self.pointer();
        let shift = win::down(windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT);
        let is_resize = self.stage_win_drag.as_ref().and_then(|(_, pre, _)| *pre).is_some_and(|pre| {
            // Tearing a maximized window off by its titlebar shrinks it; that's a drag, NOT a border resize!
            !pre.maximized
                && wins::frame_info(h).is_some_and(|(cur, _)| {
                    let size_changed = (cur.w - pre.rect.w).abs() > 2.0 || (cur.h - pre.rect.h).abs() > 2.0;
                    // Border resizes keep at least one edge anchored; moving across DPI/Aero Snap moves both x and y.
                    let edge_anchored =
                        (cur.x - pre.rect.x).abs() <= 2.0 || (cur.y - pre.rect.y).abs() <= 2.0 || (cur.right() - pre.rect.right()).abs() <= 2.0 || (cur.bottom() - pre.rect.bottom()).abs() <= 2.0;
                    size_changed && edge_anchored
                })
        });
        if want_zones && shift && !is_resize {
            if let Some(s) = self.screens.iter().find(|s| cx >= s.m.x && cx < s.m.x + s.m.w && cy >= s.m.y && cy < s.m.y + s.m.h) {
                if let Some(work) = wins::work_area(s.m.id) {
                    let gap = (8.0 * s.scale).round();
                    let zones = smooth_core::snap_zones::zones_for(work, self.st.cfg.bar.zones_layout, gap);
                    let hovered = smooth_core::snap_zones::hit_test(&zones, cx as f32, cy as f32);
                    self.zone_target = hovered.and_then(|i| zones.get(i).copied());
                    let (gfx, pal, scale) = (&self.gfx, &self.st.pal, s.scale);
                    self.zone_overlay.show(work, zones.len(), hovered, |w, h| gfx.offscreen(w, h, 1.0, |p| crate::skin::zones(p, pal, scale, (work.x, work.y), &zones, hovered)).ok());
                }
            }
        } else {
            self.zone_target = None;
            self.zone_overlay.hide();
        }
        // Stage Manager live drag-back-to-strip feedback (auto-reveals occluded strip + glowing drop zone!).
        // Never draw drop-zone overlay or reveal strip during a border resize or over a fullscreen/borderless game!
        if want_stage && !shift && !is_resize {
            let hit = self
                .screens
                .iter()
                .find(|s| {
                    self.stage_enabled_on(&s.m)
                        && cx >= s.m.x
                        && cx < s.m.x + s.m.w
                        && cy >= s.m.y
                        && cy < s.m.y + s.m.h
                        && !smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&s.m.id), self.covered.contains(&s.m.id), self.stage_yielded_on(s.m.id))
                })
                .and_then(|s| {
                    let sw = smooth_core::stage::strip_width(s.m.w as f32, s.m.h as f32, s.scale);
                    let side = self.st.stage_side(s.m.id);
                    let dist = match side {
                        smooth_core::config::StageSide::Left => (cx - s.m.x) as f32,
                        smooth_core::config::StageSide::Right => (s.m.x + s.m.w - cx) as f32,
                    };
                    (dist <= sw).then(|| (s.m.clone(), s.show, sw, s.scale, side))
                });
            if let Some((m, bar_hwnd, sw, scale, side)) = hit {
                let pad_x = (14.0 * scale).round();
                let pad_y = (64.0 * scale).round();
                let zx = match side {
                    smooth_core::config::StageSide::Left => pad_x,
                    smooth_core::config::StageSide::Right => (m.w as f32) - sw - pad_x,
                };
                let zone = rect(zx, pad_y, sw, (m.h as f32 - pad_y * 2.0).max(160.0));
                let rad = (14.0 * self.st.cfg.look.corners * scale).clamp(10.0, 18.0);
                if self.stage_reveal != Some(m.id) {
                    self.stage_reveal = Some(m.id);
                    self.stage_sync_strips();
                }
                self.stage_host.show_drop_zone(&self.gfx, &m, side, bar_hwnd, zone, rad, &self.st.pal);
                if let Some((_, _, ref mut hov_m)) = self.stage_win_drag {
                    *hov_m = Some(m.id);
                }
            } else if self.stage_win_drag.as_ref().is_some_and(|(_, _, m)| m.is_some()) {
                self.stage_host.clear_drop_zone();
                self.stage_reveal = None;
                self.stage_reveal_left = None;
                self.stage_sync_strips();
                if let Some((_, _, ref mut hov_m)) = self.stage_win_drag {
                    *hov_m = None;
                }
            }
        } else if self.stage_win_drag.as_ref().is_some_and(|(_, _, m)| m.is_some()) {
            self.stage_host.clear_drop_zone();
            self.stage_reveal = None;
            self.stage_reveal_left = None;
            self.stage_sync_strips();
            if let Some((_, _, ref mut hov_m)) = self.stage_win_drag {
                *hov_m = None;
            }
        }
        self.later(Tick::Zones, 16);
    }
    fn zone_drag_end(&mut self, h: isize) {
        // Guard against double-invocation when `step_zones` already committed before `EVENT_SYSTEM_MOVESIZEEND` arrives.
        if self.zone_drag.is_none() && self.stage_win_drag.is_none() {
            return;
        }
        let dragged = self.zone_drag.take();
        let target = self.zone_target.take();
        let stage_drag = self.stage_win_drag.take();
        self.zone_overlay.hide();
        self.cancel(Tick::Zones);
        if stage_drag.as_ref().is_some_and(|(_, _, m)| m.is_some()) {
            self.stage_host.clear_drop_zone();
            self.stage_reveal = None;
            self.stage_reveal_left = None;
        }
        let mut snapped = false;
        if let (Some(dh), Some(rect)) = (dragged, target) {
            if !self.game && self.st.cfg.bar.zones && (dh == h || h == 0) {
                os::snap_zones::snap_window(dh, rect);
                // Re-apply briefly after Windows' native WM_EXITSIZEMOVE / Aero Snap finishes so edge snaps never bounce back.
                util::thread("zone-snap-settle", move || {
                    std::thread::sleep(Duration::from_millis(75));
                    os::snap_zones::snap_window(dh, rect);
                });
                self.after(Tick::Windows, 120);
                snapped = true;
            }
        }
        // Stage Manager: dragging ANY active window (single or bundled) onto the Stage Manager strip parks it there!
        let wh = if h != 0 { h } else { dragged.unwrap_or(0) };
        let is_resize = stage_drag.as_ref().and_then(|(_, pre, _)| *pre).is_some_and(|pre| {
            !pre.maximized
                && wh != 0
                && wins::frame_info(wh).is_some_and(|(cur, _)| {
                    let size_changed = (cur.w - pre.rect.w).abs() > 2.0 || (cur.h - pre.rect.h).abs() > 2.0;
                    let edge_anchored =
                        (cur.x - pre.rect.x).abs() <= 2.0 || (cur.y - pre.rect.y).abs() <= 2.0 || (cur.right() - pre.rect.right()).abs() <= 2.0 || (cur.bottom() - pre.rect.bottom()).abs() <= 2.0;
                    size_changed && edge_anchored
                })
        });
        if snapped && self.st.cfg.bar.stage.enabled && wh != 0 {
            self.stage_mgr.mark_user_positioned(wh);
        }
        if !snapped && self.st.cfg.bar.stage.enabled && !self.game && !self.run.trial && !self.run.hands_off && wh != 0 {
            let (cx, cy) = self.pointer();
            let dropped_strip_mon = if !is_resize {
                self.screens
                    .iter()
                    .find(|s| {
                        self.stage_enabled_on(&s.m)
                            && cx >= s.m.x
                            && cx < s.m.x + s.m.w
                            && cy >= s.m.y
                            && cy < s.m.y + s.m.h
                            && !smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&s.m.id), self.covered.contains(&s.m.id), self.stage_yielded_on(s.m.id))
                    })
                    .and_then(|s| {
                        let sw = smooth_core::stage::strip_width(s.m.w as f32, s.m.h as f32, s.scale);
                        let dist = match self.st.stage_side(s.m.id) {
                            smooth_core::config::StageSide::Left => (cx - s.m.x) as f32,
                            smooth_core::config::StageSide::Right => (s.m.x + s.m.w - cx) as f32,
                        };
                        (dist <= sw).then_some(s.m.id)
                    })
            } else {
                None
            };
            let orig_mon = self.st.wins.iter().find(|w| w.hwnd == wh).map(|w| w.monitor);
            let is_active_win = self.screens.iter().any(|s| self.stage_mgr.active_group(s.m.id).is_some_and(|g| g.windows.contains(&wh)));
            if let Some(dest_mon) = dropped_strip_mon.filter(|_| is_active_win) {
                if orig_mon.is_some_and(|om| om != dest_mon) {
                    // Dragged onto a *different* monitor's strip: move directly onto `dest_mon` instead of parking on `orig_mon`!
                    if let Some(gid) = self.stage_mgr.group_of(wh) {
                        let snap = self.stage_snapshot();
                        let work = self.stage_work_areas();
                        let cfg = self.stage_config();
                        let fx = self.stage_mgr.move_group_to_monitor(gid, dest_mon, true, false, &snap, &cfg, &work);
                        self.stage_animate_and_execute(fx, Some(dest_mon), None);
                    }
                } else {
                    self.stage_park(wh);
                    // Preserve clean pre-drag size AFTER fly-out starts so Aero Snap at x=0 never corrupts restored size or `remember_sizes`!
                    if let Some((_, Some(pre), _)) = stage_drag {
                        self.stage_mgr.remember_geometry(wh, pre.rect, pre.insets, pre.maximized);
                        if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == wh) {
                            let app_id = self.st.owner.get(&wh).cloned().unwrap_or_else(|| w.exe.clone());
                            if let Some((work, _)) = self.stage_work_areas().get(&w.monitor) {
                                self.stage_mgr.remember_stage_size(wh, &app_id, *work, pre.rect, pre.maximized);
                            }
                        }
                    }
                }
            } else {
                self.stage_mgr.mark_user_positioned(wh);
                self.after(Tick::Windows, 60);
            }
        }
    }
    fn end_zones(&mut self) {
        self.zone_drag = None;
        self.zone_target = None;
        if self.stage_win_drag.take().is_some_and(|(_, _, m)| m.is_some()) {
            self.stage_host.clear_drop_zone();
            self.stage_reveal = None;
            self.stage_reveal_left = None;
        }
        self.zone_overlay.hide();
        self.cancel(Tick::Zones);
    }
    /// C4: Spacebar pressed while Explorer/Desktop file list is focused (or Preview is open).
    pub fn preview_space_down(&mut self) {
        if self.game || self.run.trial || self.run.hands_off {
            return;
        }
        let now_ms = self.drawn_by.1.elapsed().as_millis() as u64;
        match self.preview_hold.on_space_down(now_ms) {
            smooth_core::preview::PreviewAction::Open => {
                let fg = wins::foreground();
                self.preview_probe_seq += 1;
                let seq = self.preview_probe_seq;
                let link = self.link.clone();
                util::thread_sta("preview-probe", move || {
                    let selected = os::shell_menu::selected_files(fg);
                    let siblings = if selected.len() == 1 { os::preview::sibling_files(&selected[0]) } else { Vec::new() };
                    link.send(Msg::PreviewProbe(seq, selected, siblings));
                });
            }
            smooth_core::preview::PreviewAction::Close => self.close_preview(),
            smooth_core::preview::PreviewAction::None => {}
        }
    }
    fn preview_probe_done(&mut self, seq: u64, selected: Vec<String>, siblings: Vec<String>) {
        if seq != self.preview_probe_seq {
            return;
        }
        if selected.is_empty() {
            self.preview_hold.close();
            keys::PREVIEW_OPEN.store(false, Relaxed);
            keys::send_space();
            return;
        }
        if !self.preview_hold.is_open() {
            return;
        }
        let first = selected[0].clone();
        let list = if selected.len() > 1 {
            selected
        } else if !siblings.is_empty() {
            siblings
        } else {
            vec![first.clone()]
        };
        let start_idx = list.iter().position(|x| x.eq_ignore_ascii_case(&first)).unwrap_or(0);
        self.st.preview_list = list;
        self.st.preview_idx = start_idx;
        self.st.preview_zoom = 1.0;
        self.st.preview_pinned = false;
        self.st.preview_playing = false;
        self.st.preview_media_pos = 0;
        self.st.preview_media_dur = 0;
        self.st.preview_media_error = None;
        self.st.preview = None;
        self.st.preview_image = None;
        keys::PREVIEW_OPEN.store(true, Relaxed);
        let fg_mon = wins::monitor_of(wins::foreground());
        let mon = if fg_mon != 0 && self.screens.iter().any(|s| s.ctx.monitor == fg_mon) { fg_mon } else { self.here() };
        self.open(What::Preview, Some(mon), None);
        self.load_preview_at(start_idx);
    }
    pub fn preview_space_up(&mut self) {
        let now_ms = self.drawn_by.1.elapsed().as_millis() as u64;
        if self.preview_hold.on_space_up(now_ms) == smooth_core::preview::PreviewAction::Close {
            self.close_preview();
        }
    }
    pub fn step_preview(&mut self, delta: i32) {
        let n = self.st.preview_list.len();
        if n <= 1 {
            return;
        }
        // Keep the media worker alive across steps so mute & volume persist; only stop playback.
        if let Some(tx) = &self.to.preview_media {
            let _ = tx.send(os::preview_media::MediaCmd::Stop);
        }
        self.st.preview_playing = false;
        self.st.preview_media_pos = 0;
        self.st.preview_media_dur = 0;
        self.st.preview_media_error = None;
        let next = (self.st.preview_idx as isize + delta as isize).rem_euclid(n as isize) as usize;
        self.st.preview_idx = next;
        self.st.preview_zoom = 1.0;
        self.load_preview_at(next);
    }
    fn load_preview_at(&mut self, idx: usize) {
        if let Some(path) = self.st.preview_list.get(idx).cloned() {
            self.preview_seq += 1;
            let _ = self.to.preview.send((self.preview_seq, path, 0));
        }
    }
    pub fn step_preview_pdf(&mut self, delta: i32) {
        let Some(pv) = self.st.preview.as_ref() else { return };
        let smooth_core::preview::PreviewContent::Pdf { page, total_pages, .. } = pv.content else { return };
        if total_pages <= 1 {
            return;
        }
        let next = (page as i32 + delta).clamp(0, (total_pages - 1) as i32) as u32;
        if next != page {
            let path = pv.path.clone();
            self.preview_seq += 1;
            let _ = self.to.preview.send((self.preview_seq, path, next));
        }
    }
    pub fn open_preview_for(&mut self, path: String, monitor: isize) {
        self.preview_probe_seq += 1;
        let seq = self.preview_probe_seq;
        let link = self.link.clone();
        let path_bg = path.clone();
        util::thread("preview-siblings", move || {
            let list = os::preview::sibling_files(&path_bg);
            link.send(Msg::PreviewSiblings(seq, path_bg, list));
        });
        self.st.preview_list = vec![path];
        self.st.preview_idx = 0;
        self.st.preview_zoom = 1.0;
        self.st.preview_pinned = false;
        self.st.preview_playing = false;
        self.st.preview = None;
        self.st.preview_image = None;
        self.preview_hold = smooth_core::preview::HoldState::Tapped;
        keys::PREVIEW_OPEN.store(true, Relaxed);
        let mon = if monitor != 0 { monitor } else { self.here() };
        self.open(What::Preview, Some(mon), None);
        self.load_preview_at(0);
    }
    pub fn preview_media_send(&mut self, cmd: os::preview_media::MediaCmd) {
        if matches!(cmd, os::preview_media::MediaCmd::Stop) {
            self.preview_media_stop();
            return;
        }
        let tx = self.to.preview_media.get_or_insert_with(|| os::preview_media::start_service(self.link.post(Msg::PreviewMedia)));
        if tx.send(cmd).is_err() {
            self.to.preview_media = None;
        }
    }
    fn preview_media_stop(&mut self) {
        if let Some(tx) = self.to.preview_media.take() {
            let _ = tx.send(os::preview_media::MediaCmd::Stop);
            self.later(Tick::Trim, 2000);
        }
    }
    pub fn close_preview(&mut self) {
        self.preview_hold.close();
        keys::PREVIEW_OPEN.store(false, Relaxed);
        self.preview_media_stop();
        self.st.preview_playing = false;
        self.st.preview_media_pos = 0;
        self.st.preview_media_dur = 0;
        self.st.preview_media_error = None;
        self.st.preview_pinned = false;
        self.st.preview = None;
        self.st.preview_image = None;
        if self.panel() == Some(&What::Preview) {
            self.close(true);
        }
        self.later(Tick::Trim, 2000);
    }
    /// D: Synchronize desktop widgets (Clock, Weather, Music) — hidden during games or when off.
    fn sync_desktop_widgets(&mut self) {
        let cfg = &self.st.cfg.look.widgets;
        if !cfg.enabled || self.game || self.run.trial || self.run.hands_off {
            self.desktop_widgets.hide_all();
            return;
        }
        let skin = self.skin();
        let mut specs = Vec::with_capacity(3);
        if cfg.clock.on {
            let day = smooth_core::date::Date::of(self.st.now);
            let time = self.st.clock(smooth_core::date::minutes(self.st.now));
            let date = smooth_core::i18n::long_date(day);
            specs.push(crate::desktop_widgets::WidgetSpec {
                kind: crate::desktop_widgets::WidgetKind::Clock,
                x: cfg.clock.x.round() as i32,
                y: cfg.clock.y.round() as i32,
                w: cfg.clock.w.round() as i32,
                h: cfg.clock.h.round() as i32,
                skin,
                title: time,
                subtitle: date,
                detail: String::new(),
                playing: false,
            });
        }
        if cfg.weather.on {
            let (title, subtitle, detail) = if let Some(w) = &self.st.weather {
                let temp = crate::views::bar::degrees(&self.st, w.temp);
                let town = self.st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str()).to_string();
                let detail = format!("{} · {:.0}%", crate::views::bar::degrees(&self.st, w.feels), w.humidity);
                (temp, town, detail)
            } else {
                ("--°".into(), tr("Weather").into(), String::new())
            };
            specs.push(crate::desktop_widgets::WidgetSpec {
                kind: crate::desktop_widgets::WidgetKind::Weather,
                x: cfg.weather.x.round() as i32,
                y: cfg.weather.y.round() as i32,
                w: cfg.weather.w.round() as i32,
                h: cfg.weather.h.round() as i32,
                skin,
                title,
                subtitle,
                detail,
                playing: false,
            });
        }
        if cfg.music.on {
            let (title, subtitle, playing) = if let Some(t) = &self.st.track { (t.title.clone(), t.artist.clone(), t.playing) } else { (tr("Nothing playing").into(), String::new(), false) };
            specs.push(crate::desktop_widgets::WidgetSpec {
                kind: crate::desktop_widgets::WidgetKind::Music,
                x: cfg.music.x.round() as i32,
                y: cfg.music.y.round() as i32,
                w: cfg.music.w.round() as i32,
                h: cfg.music.h.round() as i32,
                skin,
                title,
                subtitle,
                detail: String::new(),
                playing,
            });
        }
        self.desktop_widgets.sync(&self.gfx, &specs);
    }
    fn handle_desktop_widget(&mut self, ev: crate::desktop_widgets::WidgetEvent) {
        use crate::desktop_widgets::{WidgetEvent, WidgetKind};
        match ev {
            WidgetEvent::Moved(kind, x, y, w, h) => {
                self.set(|c| {
                    let b = match kind {
                        WidgetKind::Clock => &mut c.look.widgets.clock,
                        WidgetKind::Weather => &mut c.look.widgets.weather,
                        WidgetKind::Music => &mut c.look.widgets.music,
                    };
                    (b.x, b.y, b.w, b.h) = (x, y, w, h);
                });
            }
            WidgetEvent::MediaPrev => {
                let _ = self.to.media.send(media::Cmd::Prev);
            }
            WidgetEvent::MediaToggle => {
                let _ = self.to.media.send(media::Cmd::Toggle);
            }
            WidgetEvent::MediaNext => {
                let _ = self.to.media.send(media::Cmd::Next);
            }
        }
    }
    /// B2/B3/Titlebar: Handle an intercepted desktop, Explorer, or titlebar right-click.
    fn handle_mouse_menu(&mut self, hit: os::shell_menu::MouseHit) {
        if self.game || self.run.trial || self.run.hands_off {
            return;
        }
        let find_mon = |px: i32, py: i32| -> Option<(isize, f32, f32)> {
            let s = self.screens.iter().find(|s| px >= s.m.x && px < s.m.x + s.m.w && py >= s.m.y && py < s.m.y + s.m.h)?;
            Some((s.m.id, (px - s.m.x) as f32 / s.scale, (py - s.m.y) as f32 / s.scale))
        };
        match hit {
            os::shell_menu::MouseHit::Desktop(px, py) => {
                if find_mon(px, py).is_none() {
                    util::thread("desktop-win-menu", move || os::shell_menu::send_windows_right_click(px, py));
                    return;
                }
                let desktop_icons = self.st.cfg.general.desktop_icons;
                let link = self.link.clone();
                util::thread_sta("shell-desktop-probe", move || {
                    match os::shell_menu::desktop_item_at(px, py) {
                        Some(Some(path)) if desktop_icons => {
                            let files = vec![path.clone()];
                            let verbs = os::shell_verbs::verbs_for_paths(&files);
                            let open_with = os::shell_verbs::open_with_apps(&path);
                            link.send(Msg::ShellMenuReady { kind: jobs::ShellMenuKind::DesktopIcon, hwnd: 0, px, py, files, dir: String::new(), verbs, open_with, desktop_state: None });
                        }
                        Some(_) => {
                            // Virtual shell icon (Recycle Bin / This PC) or desktop_icons off -> native Windows menu.
                            os::shell_menu::send_windows_right_click(px, py);
                        }
                        None => {
                            let ds = os::shell_menu::desktop_state();
                            let verbs = os::shell_verbs::verbs_for_background();
                            let dir = os::shell_menu::desktop_path();
                            link.send(Msg::ShellMenuReady { kind: jobs::ShellMenuKind::DesktopBg, hwnd: 0, px, py, files: Vec::new(), dir, verbs, open_with: Vec::new(), desktop_state: Some(ds) });
                        }
                    }
                });
            }
            os::shell_menu::MouseHit::DesktopLeft(px, py) => {
                // Never tuck the active stage when the user clicked empty desktop merely to dismiss an open Smoove panel/menu,
                // or while a game / fullscreen app / active window drag is in progress!
                if self.game || self.stage_win_drag.is_some() || self.shown.panel.is_some() || self.shown.menu.is_some() || self.tray_menu.is_some() {
                    return;
                }
                if self.st.cfg.bar.stage.enabled && self.st.cfg.bar.stage.desktop_click && !os::shell_menu::desktop_point_has_icon(px, py) {
                    if let Some((mon, _, _)) = find_mon(px, py) {
                        if self.played.contains(&mon) || self.covered.contains(&mon) {
                            return;
                        }
                        // When restoring from desktop reveal, launch the incoming flight directly from its bezel-peek pose!
                        let was_revealed = self.stage_mgr.is_desktop_revealed(mon);
                        let peek_from = if was_revealed {
                            self.screens.iter().find(|s| s.m.id == mon).and_then(|s| {
                                let layouts = self.stage_strip_layouts(s);
                                let poses: Vec<(Rect, f32)> = layouts.iter().map(|c| (c.rect, c.tilt_y_deg)).collect();
                                let peek_x = smooth_compose::stage3d::strip_peek_offset(s.m.w as f32, s.scale, self.st.stage_side(mon) == smooth_core::config::StageSide::Right, &poses);
                                let gid = self.stage_mgr.revealed_group_id(mon).or_else(|| self.stage_mgr.active_group_id(mon))?;
                                layouts.into_iter().find(|c| c.group_id == gid).map(|c| (rect(c.rect.x + peek_x, c.rect.y, c.rect.w, c.rect.h), c.tilt_y_deg, c.tilt_x_deg))
                            })
                        } else {
                            None
                        };
                        let fx = self.stage_mgr.toggle_desktop_reveal(mon);
                        let from_card = peek_from.or_else(|| self.stage_mgr.active_group_id(mon).and_then(|gid| self.stage_card_pose(mon, gid)));
                        self.stage_animate_and_execute(fx, Some(mon), from_card);
                    }
                }
            }
            os::shell_menu::MouseHit::Explorer(hwnd, px, py) => {
                if find_mon(px, py).is_none() {
                    util::thread("explorer-win-menu", move || os::shell_menu::send_windows_right_click(px, py));
                    return;
                }
                let normal_click = self.st.cfg.general.explorer_normal_click;
                let link = self.link.clone();
                util::thread_sta("shell-explorer-probe", move || {
                    let mut files = os::shell_menu::selected_files(hwnd);
                    // On normal right-click with 0 or 1 item selected, click once at `(px, py)` so an unselected file gets
                    // selected (and blank space clears selection), matching native Windows Explorer without disturbing multi-select.
                    if normal_click && files.len() <= 1 {
                        os::shell_menu::send_windows_left_click(px, py);
                        std::thread::sleep(Duration::from_millis(25));
                        files = os::shell_menu::selected_files(hwnd);
                    }
                    let dir = os::shell_menu::explorer_folder_path(hwnd).unwrap_or_default();
                    if !files.is_empty() {
                        let verbs = os::shell_verbs::verbs_for_paths(&files);
                        let open_with = if files.len() == 1 { os::shell_verbs::open_with_apps(&files[0]) } else { Vec::new() };
                        link.send(Msg::ShellMenuReady { kind: jobs::ShellMenuKind::ExplorerFiles, hwnd, px, py, files, dir, verbs, open_with, desktop_state: None });
                    } else if !dir.is_empty() {
                        let verbs = os::shell_verbs::verbs_for_background();
                        link.send(Msg::ShellMenuReady { kind: jobs::ShellMenuKind::ExplorerBg, hwnd, px, py, files: Vec::new(), dir, verbs, open_with: Vec::new(), desktop_state: None });
                    } else {
                        // Virtual Explorer folder (This PC / Quick Access / Recycle Bin) -> forward native Windows menu.
                        os::shell_menu::send_windows_right_click(px, py);
                    }
                });
            }
            os::shell_menu::MouseHit::Titlebar(hwnd, px, py) => {
                if let Some((mon, x, y)) = find_mon(px, py) {
                    self.st.shell_click = (px, py);
                    self.st.titlebar_topmost = os::shell_menu::is_window_topmost(hwnd);
                    self.open_menu(What::Menu(Menu::Titlebar(hwnd)), mon, x, y);
                } else {
                    util::thread("titlebar-win-menu", move || os::shell_menu::send_windows_right_click(px, py));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_shell_menu(
        &mut self,
        kind: jobs::ShellMenuKind,
        hwnd: isize,
        px: i32,
        py: i32,
        files: Vec<String>,
        dir: String,
        verbs: Vec<smooth_core::shell_verbs::ShellVerb>,
        open_with: Vec<smooth_core::shell_verbs::OpenWithApp>,
        desktop_state: Option<os::shell_menu::DesktopState>,
    ) {
        if self.game || self.run.trial || self.run.hands_off {
            return;
        }
        let Some((mon, x, y)) =
            self.screens.iter().find(|s| px >= s.m.x && px < s.m.x + s.m.w && py >= s.m.y && py < s.m.y + s.m.h).map(|s| (s.m.id, (px - s.m.x) as f32 / s.scale, (py - s.m.y) as f32 / s.scale))
        else {
            util::thread("shell-win-menu", move || os::shell_menu::send_windows_right_click(px, py));
            return;
        };
        self.st.desktop_click = (px, py);
        self.st.shell_click = (px, py);
        self.st.explorer_files = files;
        self.st.explorer_dir = dir;
        self.st.explorer_hwnd = hwnd;
        self.st.shell_verbs = verbs;
        self.st.open_with_apps = open_with;
        self.st.desktop_icon_selected = matches!(kind, jobs::ShellMenuKind::DesktopIcon);
        if let Some(ds) = desktop_state {
            self.st.desktop_state = ds;
        }
        let menu = match kind {
            jobs::ShellMenuKind::DesktopBg => Menu::Desktop,
            jobs::ShellMenuKind::DesktopIcon => Menu::DesktopIcon,
            jobs::ShellMenuKind::ExplorerFiles => Menu::ExplorerFiles,
            jobs::ShellMenuKind::ExplorerBg => Menu::ExplorerBg,
        };
        self.open_menu(What::Menu(menu), mon, x, y);
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn sync_banners(&self) {
        let on = !self.run.trial && !self.run.hands_off && self.st.cfg.alerts.place != AlertPlace::Off && !self.st.notes_denied;
        notify::set_suppress_banners(on);
    }

    fn notes(&mut self, e: notify::Event) {
        let was_denied = self.st.notes_denied;
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::Snapshot { live, initial } => {
                self.st.notes_denied = false;
                let sync = self.st.note_store.sync(live, !initial, util::now());
                self.st.sync_notes_view();
                // Keep any live toast banners in sync once wpndatabase.db commits rich XML (launch args, actions, face/hero).
                for t in &mut self.st.toasts {
                    if t.note.uid != 0 {
                        if let Some(updated) = self.st.notes.iter().find(|n| n.uid == t.note.uid) {
                            t.note = updated.clone();
                        }
                    }
                }
                if sync.changed {
                    self.notes_changed();
                }
                // Pictures of people and hero previews go when their messages do.
                let notes = &self.st.notes;
                let toasts = &self.st.toasts;
                self.st.icons.borrow_mut().retain(|k, _| {
                    if let Some(p) = k.strip_prefix(FACE) {
                        notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p)) || toasts.iter().any(|t| t.note.face.as_ref().is_some_and(|f| f.path == p))
                    } else if let Some(p) = k.strip_prefix(crate::icons::HERO) {
                        notes.iter().any(|n| n.hero.as_deref() == Some(p)) || toasts.iter().any(|t| t.note.hero.as_deref() == Some(p))
                    } else {
                        true
                    }
                });
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| sync.fresh_uids.contains(&n.uid) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        if self.st.notes_denied != was_denied {
            self.sync_banners();
        }
        self.dirty |= topic::NOTES;
    }
    pub fn notes_changed(&mut self) {
        self.unsaved.notes = true;
        self.after(Tick::Save, 400);
        self.dirty |= topic::NOTES;
    }
    pub fn schedule_snooze(&mut self, note: notify::Note, mins: u64) {
        let mins = mins.clamp(1, 1440);
        let due = Instant::now() + Duration::from_secs(mins * 60);
        self.snoozed.push((due, note));
        self.rearm_snooze();
    }
    fn rearm_snooze(&mut self) {
        let now = Instant::now();
        if let Some(soonest) = self.snoozed.iter().map(|(at, _)| *at).min() {
            let ms = soonest.saturating_duration_since(now).as_millis().clamp(100, u64::MAX as u128) as u64;
            self.later(Tick::Snooze, ms);
        } else {
            self.cancel(Tick::Snooze);
        }
    }
    fn fire_snoozed(&mut self) {
        let now = Instant::now();
        let mut ready = vec![];
        let mut keep = vec![];
        for (at, note) in self.snoozed.drain(..) {
            if at <= now + Duration::from_millis(50) {
                ready.push(note);
            } else {
                keep.push((at, note));
            }
        }
        self.snoozed = keep;
        for mut n in ready {
            n.at = util::now();
            n.id = 0;
            let uid = self.st.note_store.push_local(n);
            self.st.sync_notes_view();
            self.notes_changed();
            if let Some(note) = self.st.note_by_uid(uid).cloned() {
                self.toast(note);
            }
        }
        self.rearm_snooze();
    }
    pub fn quiet(&self) -> bool {
        let in_meeting = self.st.cfg.alerts.meeting_auto_dnd
            && (self.st.in_use.microphone.iter().any(|p| smooth_core::notes::is_meeting_app(p)) || self.st.in_use.camera.iter().any(|p| smooth_core::notes::is_meeting_app(p)));
        self.st.cfg.alerts.do_not_disturb || in_meeting || self.st.focus_active()
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification — without swallowing distinct same-app alerts like back-to-back screenshots.
        let text = format!("{}\n{}", n.title, n.body);
        let again = smooth_core::toast::suppress_duplicate_toast(self.said.0, &self.said.1, &self.said.2, n.id, &n.aumid, &text, self.said.3.elapsed() < Duration::from_secs(4));
        self.said = (n.id, n.aumid.clone(), text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // Respect category mutes (Work / Social / System) and per-app scheduled silent hours.
        let cat = smooth_core::notes::classify_category(&n.app, &n.aumid);
        let minute_of_day = ((self.st.now / 60).rem_euclid(1440)) as u16;
        let focus_on = self.st.focus_active();
        if self.st.cfg.alerts.muted_categories.contains(&cat) || self.st.cfg.alerts.silent_rules.iter().any(|r| r.matches(&n.app, &n.aumid, minute_of_day, focus_on)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.place != AlertPlace::Off && !self.quiet() {
            self.st.push_toast(n, Instant::now() + secs, To::Sender);
            self.dirty |= topic::NOTES | topic::PILL;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { app: smooth_core::APP.into(), title: title.into(), body: body.into(), at: util::now(), ..Default::default() };
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        self.st.push_toast(n, Instant::now() + secs, To::Sender);
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES | topic::PILL;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        self.panel() == Some(&What::Quick(Quick::Main))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting, retries: 0 });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    fn clear_tray_menu(&mut self) {
        let had = self.tray_menu.take().is_some();
        self.cancel(Tick::TrayMenu);
        if had && self.st.cfg.bar.stage.enabled {
            self.stage_sync_strips();
        }
    }

    fn tray_foreground(&mut self, settled: bool) {
        const MAX_EXIT_RETRIES: u8 = 4;
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        let icon_present = self.st.tray.iter().any(|t| t.hwnd == menu.window || tray::owner_pid(t) == menu.pid);
        let owner_alive = wins::exists(menu.window) && icon_present;
        if settled && owner_alive && foreground == Foreground::Elsewhere && menu.focus == MenuFocus::App && menu.retries < MAX_EXIT_RETRIES {
            // Slow Electron/CEF apps (Discord, Spotify, Steam) can take up to ~1s to destroy their tray icon on Exit.
            menu.retries += 1;
            self.later(Tick::TrayMenu, 250);
            return;
        }
        match menu.focus.change(foreground, settled, owner_alive) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                menu.retries = 0;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => {
                menu.retries = 0;
                self.later(Tick::TrayMenu, 200);
            }
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                let restore_input = self.tray_menu.as_ref().and_then(|menu| {
                    let still_there = v.iter().any(|t| t.hwnd == menu.window || tray::owner_pid(t) == menu.pid);
                    (!still_there).then_some(menu.input)
                });
                self.st.tray = v;
                self.dirty |= topic::TRAY;
                if let Some(input) = restore_input {
                    self.clear_tray_menu();
                    if self.tray_in_panel() {
                        win::focus(input);
                    }
                }
            }
            tray::Event::Buttons(window, list) => {
                let own = format!("button:{window}:");
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with(&own));
                for b in &list {
                    icons.insert(format!("{own}{}", b.id), b.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone())));
                }
                drop(icons);
                self.st.app_buttons.insert(window, list);
                self.dirty |= topic::APPS;
            }
            tray::Event::Mark(window, k) => {
                // A download says so a hundred times a second. Ten are enough for the eye.
                self.marks_new.insert(window, k);
                if !self.waiting(Tick::Marks) {
                    self.after(Tick::Marks, 100);
                }
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    let note = notify::Note { app, aumid: id, title, body, at: util::now(), active: true, ..Default::default() };
                    let uid = self.st.note_store.push_local(note);
                    self.st.sync_notes_view();
                    self.notes_changed();
                    if let Some(stored) = self.st.note_by_uid(uid).cloned() {
                        self.toast(stored);
                    }
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let kept = file("shutdown.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                self.st.shutdown = Some(Shutdown { total: t.total, ends: Instant::now() + Duration::from_millis(ms as u64), warned: false });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own_ver = own;
        let own = own.to_string();
        match news {
            Some(News::Updated) => {
                self.rest_today();
                if self.st.cfg.general.welcomed && self.memory.needs_tour(own_ver) {
                    (self.tour_due, self.st.tour_new) = (true, true);
                    // By then it is known whether a game is in front.
                    self.after(Tick::Tour, 1500);
                } else {
                    self.after(Tick::Notes, 3000);
                    self.say_update(&tr("Smoove is now {}").replace("{}", &own), tr("If something is wrong with it, please say so"), To::Update, 8);
                }
            }
            Some(News::Failed(v)) => self.say_update(&tr("Smoove {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own), To::Update, 8),
            None => {
                self.after_a_crash();
                // It was turned off before anybody saw what is new.
                if self.memory.has_notes(own_ver) && self.st.cfg.general.welcomed {
                    self.after(Tick::Update, 1000);
                    if self.memory.needs_tour(own_ver) {
                        (self.tour_due, self.st.tour_new) = (true, true);
                        self.after(Tick::Tour, 5000);
                    } else {
                        self.after(Tick::Notes, 5000);
                    }
                }
            }
        }
        if self.memory.has_news(own_ver) {
            self.after(Tick::News, 5_000);
        }
    }
    /// It came while nobody was at the computer, so it waits for them to be back, and for the end of a game.
    fn tell_news(&mut self) {
        let away = !self.run.hands_off && util::idle_seconds() >= 10;
        if away || self.game || self.quiet() || !self.st.cfg.general.welcomed {
            return self.later(Tick::News, 10_000);
        }
        self.memory.news.clear();
        let _ = store::save(&crate::update::memory_file(), &self.memory);
        self.rest_today();
        // The introduction says it too, and one of them is enough.
        if self.memory.needs_tour(Version::own()) {
            (self.tour_due, self.st.tour_new) = (true, true);
            return self.begin_tour();
        }
        self.say_update(&tr("Smoove is now {}").replace("{}", &Version::own().to_string()), tr("Installed and ready to use"), To::Update, 8);
    }
    /// Open the tour if it is still to come. The end of a game asks again, and an open panel is not pushed aside.
    fn begin_tour(&mut self) {
        if !self.tour_due && !self.privacy_due || self.game {
            return;
        }
        let away = !self.run.hands_off && util::idle_seconds() >= 30;
        if away || !self.covered.is_empty() || self.shown.panel.is_some() || self.shown.menu.is_some() || self.st.desk != 0 {
            return self.later(Tick::Tour, TOUR_AFTER_GAME);
        }
        // First what has to be known, then what is new.
        if self.privacy_due {
            self.open(What::Privacy(false), None, None);
        } else if self.st.tour_new {
            let pages = crate::views::tour::round(&self.st, Round::New);
            if !pages.is_empty() {
                self.st.tour = pages;
                self.st.tour_whole = true;
                self.open(What::Tour(1), None, None);
            } else {
                self.open(What::Tour(0), None, None);
            }
        } else {
            self.open(What::Tour(0), None, None);
        }
    }
    /// The changes of a big version, once: not in a game, and not on top of something that is open.
    fn show_notes(&mut self) {
        let own = Version::own();
        if !self.memory.has_notes(own) || self.tour_due || self.privacy_due {
            return;
        }
        let away = !self.run.hands_off && util::idle_seconds() >= 30;
        if away || self.game || !self.covered.is_empty() || self.shown.panel.is_some() || self.shown.menu.is_some() || self.st.desk != 0 {
            return self.later(Tick::Notes, TOUR_AFTER_GAME);
        }
        match self.st.update.release.as_ref().map(|r| r.version) {
            // Maybe there is no network yet.
            None => {
                self.ask_for_versions();
                self.later(Tick::Notes, 5 * 60_000);
            }
            Some(v) => {
                self.memory.notes.clear();
                let _ = store::save(&crate::update::memory_file(), &self.memory);
                if v == own {
                    self.open(What::Update, None, None);
                }
            }
        }
    }
    /// The privacy text was accepted. A new user goes on with the first questions, and only now is something changed in Windows.
    pub fn accept_privacy(&mut self) {
        (self.memory.privacy, self.memory.privacy_at) = (smooth_core::privacy::VERSION, util::now());
        self.remember();
        self.privacy_due = false;
        if let Some(trial) = self.waits.take() {
            self.run.trial = trial;
            self.st.new_here = false;
            self.take_over();
            self.sync_banners();
            self.look_around();
            self.after(Tick::Update, 1000);
        }
        if !self.st.cfg.general.welcomed {
            self.open(What::Welcome(0), None, None);
        } else if self.tour_due {
            self.open(What::Tour(0), None, None);
        } else {
            self.close(true);
        }
    }
    /// What this copy knows about itself, to its file and to the pages.
    pub fn remember(&mut self) {
        let _ = store::save(&crate::update::memory_file(), &self.memory);
        self.st.privacy = (self.memory.privacy, self.memory.privacy_at);
        self.st.seen.clone_from(&self.memory.seen);
        self.dirty |= topic::VIEW;
    }
    /// Offer the single one-time Admin Helper UAC prompt once on startup (or after an update if not yet granted),
    /// granting fans, WireGuard VPN tunnels, firewall, and deep uninstall without repeated prompts.
    fn maybe_prompt_admin(&mut self) {
        let own = Version::own();
        if self.st.admin_helper || self.run.trial || self.run.hands_off || !self.st.cfg.general.welcomed || self.game || crate::install::is_dev_build_current() || !self.memory.needs_admin_prompt(own)
        {
            return;
        }
        self.memory.admin_prompted = own.to_string();
        self.remember();
        let exe = if crate::install::target_exe().is_file() { crate::install::target_exe() } else { std::env::current_exe().unwrap_or_default() };
        if os::admin_helper::request_install_once(&exe).is_ok() {
            self.later(Tick::AdminCheck, 2500);
        }
    }

    /// The first run and the tour are over once something else takes their place, or nothing does.
    fn introduced(&mut self, was: &What, next: Option<&What>) {
        match was {
            What::Welcome(_) if !matches!(next, Some(What::Welcome(_))) && !self.st.cfg.general.welcomed => {
                self.set(|c| c.general.welcomed = true);
                if !self.memory.bar_prompted {
                    self.memory.bar_prompted = true;
                    self.remember();
                }
                if self.st.can_install && self.st.want_install && !self.run.trial && !self.run.hands_off {
                    self.install_and_handover(matches!(next, Some(What::Tour(_))));
                } else if !self.st.admin_helper {
                    self.maybe_prompt_admin();
                }
            }
            What::Tour(_) if !matches!(next, Some(What::Tour(_))) && !self.tour_due => {
                self.mark_toured();
                if self.memory.has_notes(Version::own()) {
                    self.later(Tick::Notes, 700);
                }
            }
            // Without an answer a new user gets it again. Everybody else is asked at the next start.
            What::Privacy(_) if !matches!(next, Some(What::Privacy(_))) && self.waits.is_some() => {
                self.privacy_due = true;
                self.later(Tick::Tour, 600);
            }
            // The introduction does not depend on the answer.
            What::Privacy(_) if next.is_none() && self.tour_due => self.later(Tick::Tour, 600),
            _ => {}
        }
    }
    /// Record that the current version's feature tour has been seen or skipped.
    pub fn mark_toured(&mut self) {
        self.st.tour_new = false;
        if self.memory.mark_toured(Version::own()) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
    }
    /// Ensure the on-demand executable & shortcut index for App Folders is loaded and reasonably fresh.
    pub fn ensure_folder_index(&mut self, force: bool) {
        let now = util::now();
        let stale = force || self.st.folder_index.is_empty() || now.saturating_sub(self.st.folder_index_at) > 15 * 60;
        if stale && !self.st.folder_indexing {
            self.st.folder_indexing = true;
            self.dirty |= topic::VIEW;
            jobs::index_folder_programs(&self.link, force);
        }
    }
    /// It has come back by itself, but whoever was using it may wonder.
    fn after_a_crash(&mut self) {
        let note = file("crash.txt");
        let when = std::fs::metadata(&note).and_then(|m| m.modified()).ok().and_then(|t| Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64));
        let Some(when) = when.filter(|w| *w > self.memory.crash) else { return };
        self.memory.crash = when;
        let _ = store::save(&crate::update::memory_file(), &self.memory);
        if util::now() - when < 10 * 60 && last_crash().is_some() {
            self.say_update(tr("Smoove had to start again"), tr("Something went wrong in it. A report helps to find out what."), To::Crash, 12);
        }
    }
    /// What a report about a bug should say about this copy, and nothing about whose it is.
    pub fn about_this(&self) -> Vec<String> {
        let c = &self.st.cfg;
        let screens: Vec<_> = self.screens.iter().map(|s| format!("{}×{} at {}%", s.m.w, s.m.h, (s.m.scale * 100.0).round())).collect();
        let mut v = vec![
            format!("{} {}", smooth_core::APP, smooth_core::release::own_name()),
            format!("Windows {}", util::build()),
            format!("Screens: {}", screens.join(", ")),
            format!("Bar: {:?}, hides: {:?}, free: {}, size: {:?}", c.bar.face.edge, c.bar.face.hide, c.bar.face.free, c.general.size),
            format!("Bars of their own: {:?}", c.bar.screens.values().map(|f| (f.shown, f.edge, f.hide, f.free)).collect::<Vec<_>>()),
            format!("Look: {:?}, {:?}, {:?}, {:?}, corners {}", c.look.theme, c.look.glass, c.look.style, c.look.speed, c.look.corners),
        ];
        if !self.st.ai.is_empty() || !self.st.ai_apps.is_empty() {
            v.push(self.st.ai_found(|s| s).join(", "));
        }
        v.extend(last_crash().map(|p| format!("Last crash: {p}")));
        v
    }
    /// A word about a version, with what can be done about it.
    /// The Game Bar sends no notification about it.
    fn clip_saved(&mut self, path: String) {
        if self.st.cfg.alerts.clips && self.st.cfg.alerts.place != AlertPlace::Off {
            self.clips.push(path);
            self.tell_clips();
            self.aside();
        }
    }
    /// Beside a game on another screen this comes at once; with a single screen, once the game makes room.
    fn tell_clips(&mut self) {
        if self.clips.is_empty() || self.screens.is_empty() {
            return;
        }
        let all = std::mem::take(&mut self.clips);
        let Some(last) = all.last().cloned() else { return };
        let game = smooth_core::stash::clip_of(&last);
        let (title, body) = match all.len() {
            1 => (tr("Clip saved").to_string(), game),
            n => (tr("{} clips saved").replace("{}", &n.to_string()), tr("The last one: {}").replace("{}", &game)),
        };
        // The pictures of those that nobody sees any more.
        let seen: Vec<String> = self.st.toasts.iter().filter_map(|t| if let To::Clip(p) = &t.to { Some(format!("preview:{p}")) } else { None }).collect();
        self.st.icons.borrow_mut().retain(|k, _| !self.clip_pictures.contains(k) || seen.contains(k));
        self.clip_pictures.retain(|k| seen.contains(k));
        self.clip_pictures.push(format!("preview:{last}"));
        self.say_update(&title, &body, To::Clip(last), 2);
    }
    pub fn say_update(&mut self, title: &str, body: &str, to: To, longer: u64) {
        self.say(title, body);
        if let Some(t) = self.st.toasts.first_mut() {
            t.to = to;
            t.until += Duration::from_secs(longer);
        }
    }
    pub fn fetch_update(&mut self, by_itself: bool) {
        if let Some(r) = self.st.update.newer().cloned() {
            self.fetch(r, by_itself);
        }
    }
    fn fetch(&mut self, r: smooth_core::release::Release, by_itself: bool) {
        if !self.st.update.busy() {
            self.by_itself = by_itself;
            self.st.update.stage = Stage::Fetching(0.0);
            self.dirty |= topic::UPDATE;
            crate::update::fetch(&self.link, r, self.run.trial);
        }
    }
    /// Put the new version in place once nobody would notice.
    fn update_quietly(&mut self) {
        if self.st.update.busy() || !self.comes_by_itself() {
            return;
        }
        if self.somebody_there() {
            return self.later(Tick::Quiet, 20_000);
        }
        self.fetch_update(true);
    }
    /// Is there a new version that needs no click? Small ones belong to the small fixes.
    fn comes_by_itself(&self) -> bool {
        let g = &self.st.cfg.general;
        let wanted = |v: Version| g.auto_update || g.soft_patches && !v.is_big_after(Version::own());
        self.st.update.newer().is_some_and(|r| g.updates && wanted(r.version) && self.memory.refused != r.version.to_string())
    }
    /// The same for a soft patch, which nobody hears about. A new version has it already.
    fn patch_quietly(&mut self) {
        let g = &self.st.cfg.general;
        let u = &self.st.update;
        let Some(r) = u.patch.clone().filter(|r| g.updates && g.soft_patches && !u.busy() && self.memory.refused != r.name()) else { return };
        if self.comes_by_itself() {
            return;
        }
        if self.somebody_there() {
            return self.later(Tick::Quiet, 20_000);
        }
        self.fetch(r, true);
    }
    /// Would anybody notice if this were gone for a moment?
    fn somebody_there(&self) -> bool {
        let used = self.game || self.st.desk != 0 || self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None);
        used || !self.run.hands_off && util::idle_seconds() < AWAY
    }
    fn ask_for_versions(&self) {
        let g = &self.st.cfg.general;
        crate::update::look(&self.link, g.updates && g.soft_patches);
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            self.ask_for_versions();
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        if self.comes_by_itself() {
            return self.update_quietly();
        }
        // Who wants to know can see it under About.
        if !v.is_big_after(Version::own()) {
            return;
        }
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            let have = tr("You have {}").replace("{}", &Version::own().to_string());
            self.say_update(&tr("Smoove {} is here").replace("{}", &v.to_string()), &have, To::Offer, 20);
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
        if let Some(s) = &self.st.shutdown {
            let t = KeptTimer { total: s.total, left: s.left().as_millis() as i64, at: util::now(), ..Default::default() };
            let _ = store::save(&file("shutdown.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = smooth_core::date::exact(t.total);
        if t.focus && self.st.cfg.home.pomodoro {
            let step =
                smooth_core::productivity::next_pomodoro(self.st.pomodoro_phase, self.st.goals.pomodoro_cycles_today, self.st.cfg.home.focus_minutes, self.st.cfg.home.pomodoro_break_minutes, 15);
            self.st.pomodoro_phase = step.phase;
            self.st.goals.pomodoro_cycles_today = step.completed_focus_cycles;
            let (title, next_focus) = match step.phase {
                smooth_core::productivity::PomodoroPhase::ShortBreak => (tr("Focus done, 5 min break"), false),
                smooth_core::productivity::PomodoroPhase::LongBreak => (tr("4 cycles done, 15 min break"), false),
                smooth_core::productivity::PomodoroPhase::Focus => (tr("Break over, back to focus"), true),
            };
            self.say(title, &len);
            self.st.timer = Some(Timer { total: step.duration_secs, ends: Instant::now() + Duration::from_secs(step.duration_secs.max(1) as u64), paused: None, focus: next_focus });
            self.dirty |= topic::TIMER | topic::VIEW;
            return;
        }
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER | topic::VIEW;
    }

    fn shutdown_comes(&mut self) {
        use smooth_core::shutdown::{due, Due};
        let Some(s) = &mut self.st.shutdown else { return };
        let now = Instant::now();
        let left = s.left().as_millis() as i64 - now.saturating_duration_since(s.ends).as_millis() as i64;
        self.dirty |= topic::TIMER;
        match due(left, s.warned) {
            Due::Not => {}
            Due::Warn => {
                s.warned = true;
                unsafe {
                    let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
                }
                self.say_update(tr("The PC shuts down in a minute"), tr("Save what is open, or click here to change the time."), To::Shutdown, 8);
            }
            Due::Missed => {
                self.st.shutdown = None;
                self.say(tr("The PC was not shut down"), tr("It was asleep when the time was up."));
            }
            Due::Now => {
                self.st.shutdown = None;
                self.close(false);
                self.save_stage_sizes();
                self.save();
                // A copy that is being tried out leaves the PC alone.
                if self.run.trial || self.run.hands_off {
                    self.say(tr("Shut down"), "--try");
                } else {
                    util::session::shut_down();
                }
            }
        }
    }

    // Settings and files.

    /// They were changed without `set`.
    pub fn keep_config(&mut self) {
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
    }
    pub fn folders_changed(&mut self) {
        self.unsaved.folders = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::VIEW | topic::ICONS | topic::APPS;
        if self.st.active_folder.is_some_and(|id| self.st.folder(id).is_none()) {
            self.st.active_folder = None;
            self.st.folder_selected = None;
        }
        if self.st.folder_at.is_some_and(|id| self.st.folder(id).is_none()) {
            self.st.folder_at = None;
        }
        if self.st.folder_edit.is_some_and(|id| self.st.folder(id).is_none()) {
            self.st.folder_edit = None;
            self.st.folder_item_edit = None;
        }
    }
    /// Change a setting in the middle of a drag, which only moves something. `set` compares every setting and paints everything,
    /// so the pointer would get ahead of what it carries.
    pub fn set_dragged(&mut self, dirty: u32, f: impl FnOnce(&mut Config)) {
        f(&mut self.st.cfg);
        self.keep_config();
        self.dirty |= dirty;
    }
    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        let bars = |st: &State| st.named.iter().map(|n| (n.0, st.has_bar(n.0), st.face(n.0).edge)).collect::<Vec<_>>();
        let bars_were = bars(&self.st);
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.keep_config();
        self.walls_changed(&was.wallpaper);
        if was.fans != now.fans {
            self.sync_fans(false);
        }
        self.pills_changed(&was, &now);
        if was.lan_share != now.lan_share {
            self.sync_smoovedrop();
        }
        if was.camera.mirrored != now.camera.mirrored {
            if let Some(cam) = &self.camera {
                cam.set_mirrored(now.camera.mirrored);
            }
        }
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            if was.look.accent != now.look.accent {
                if self.st.field != Some(Field::Accent) {
                    self.st.drafts.insert(Field::Accent, TextBox::new(&now.look.accent));
                }
                if !matches!(self.grab, crate::input::Grab::Slide(Slide::ColorHue(ColorKind::Accent) | Slide::ColorSat(ColorKind::Accent) | Slide::ColorLit(ColorKind::Accent), ..)) {
                    self.st.picker_hsl[ColorKind::Accent.index()] = None;
                }
            }
            if was.look.glass_colour != now.look.glass_colour {
                if self.st.field != Some(Field::GlassColour) {
                    self.st.drafts.insert(Field::GlassColour, TextBox::new(&now.look.glass_colour));
                }
                if !matches!(self.grab, crate::input::Grab::Slide(Slide::ColorHue(ColorKind::Glass) | Slide::ColorSat(ColorKind::Glass) | Slide::ColorLit(ColorKind::Glass), ..)) {
                    self.st.picker_hsl[ColorKind::Glass.index()] = None;
                }
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            // What only moves differently, or has other corners, keeps its colours.
            let colours = |c: &smooth_core::config::Look| smooth_core::config::Look {
                style: Default::default(),
                speed: Default::default(),
                corners: 1.0,
                marquee: true,
                album_colour: true,
                match_win: Default::default(),
                widgets: Default::default(),
                ..c.clone()
            };
            self.recolour |= colours(&was.look) != colours(&now.look);
            // Cancel any active 15-second Match Windows trial if the user manually changes Match Windows settings!
            if was.look.match_win != now.look.match_win && self.st.match_try.is_some() {
                self.st.match_try = None;
                self.cancel(Tick::MatchTry);
            }
            if was.look.match_win != now.look.match_win
                || (now.look.match_win.enabled && (was.look.accent != now.look.accent || was.look.theme != now.look.theme || was.look.glass_colour != now.look.glass_colour))
            {
                let dragging_color = matches!(self.grab, crate::input::Grab::Slide(Slide::ColorHue(_) | Slide::ColorSat(_) | Slide::ColorLit(_), ..));
                if !dragging_color {
                    let immediate = was.look.match_win != now.look.match_win || was.look.accent != now.look.accent;
                    self.sync_match_windows(immediate);
                } else {
                    self.sync_match_dwm();
                }
            }
            if was.look.widgets != now.look.widgets {
                self.sync_desktop_widgets();
            }
            if now.bar.stage.enabled {
                self.stage_sync_strips();
            }
        }
        let moved: Vec<isize> = bars(&self.st).iter().zip(&bars_were).filter(|(a, b)| a != b).map(|(a, _)| a.0).collect();
        if was.general.size != now.general.size {
            self.start_over();
        } else if !moved.is_empty() {
            self.bars_again(&moved);
        }
        if (was.bar.stage.side != now.bar.stage.side || !self.same_bars(&was, &now, |f| f.edge)) && now.bar.stage.enabled {
            (self.stage_reveal, self.stage_reveal_left, self.stage_dwell, self.stage_hover) = (None, None, None, None);
            self.stage_host.hide_all();
            self.stage_sync_strips();
        }
        if was.general.clocks != now.general.clocks {
            self.places();
            self.clock_fields();
            self.dirty |= topic::CLOCK | topic::VIEW;
        }
        if was.general.seconds != now.general.seconds {
            self.st.now = util::local_now();
            self.dirty |= topic::CLOCK;
        }
        if was.general.tips_enabled != now.general.tips_enabled {
            self.schedule_hidden_tip();
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.replace_taskbar, (g.quiet_windows, g.welcomed), g.win_key, g.alt_tab, g.media_keys, (g.clips_key && c.feeds.clipboard, g.fold_key))
        };
        if g(&was) != g(&now) || !self.same_bars(&was, &now, |f| (f.reserve_space, f.hide)) {
            self.take_over();
            self.look_around();
        }
        if !self.same_bars(&was, &now, |f| f.folded) {
            self.aside();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.alerts.place != now.alerts.place {
            self.sync_banners();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.alerts.center != now.alerts.center && now.alerts.center == NotesPlace::Home && self.panel() == Some(&What::Notifications) {
            self.close(false);
        }
        if was.ai != now.ai {
            let sources_changed = was.ai.claude != now.ai.claude || was.ai.antigravity != now.ai.antigravity || was.ai.codex != now.ai.codex || was.ai.sources != now.ai.sources;
            if sources_changed {
                jobs::limits(&self.link, &self.st.cfg.ai, true);
            }
        }
        if was.search.places != now.search.places {
            jobs::ai_tools_fresh(&self.link, &now.search.places);
        }
        if was.search.warm && !now.search.warm {
            jobs::ai_warm_sleep(&self.link, false);
            crate::voice_engine::unload_warm_whisper();
            self.st.voice_warm = false;
        }
        if was.voice != now.voice {
            if was.voice.model != now.voice.model {
                self.st.voice_ready = crate::voice_engine::is_ready(now.voice.model);
                self.st.voice_disk_bytes = crate::voice_engine::voice_disk_bytes();
            }
            if was.voice.input_device != now.voice.input_device {
                self.voice_wake = None;
            }
            if !now.voice.enabled && self.st.voice_phase.active() {
                self.voice_cancel();
            }
            self.sync_voice_keys();
            self.sync_wake_listener();
        }
        if was.search.local_idle != now.search.local_idle {
            self.ai_manually_unloaded = false;
            let warm = (now.search.local_idle == smooth_core::config::LocalIdle::Always).then(|| self.preferred_ollama_model()).flatten();
            jobs::update_local_idle(&self.link, now.search.local_idle, warm);
        }
        if now.general.updates && !was.general.updates || now.general.auto_update && !was.general.auto_update || now.general.soft_patches && !was.general.soft_patches {
            self.look_for_update();
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify || was.bar.magnify_style != now.bar.magnify_style {
            self.recolour = true;
        }
        if !self.same_bars(&was, &now, |f| (f.pill_size.to_bits(), f.edge_gap.to_bits(), f.order.contains(&Island::Pill))) {
            self.reserve();
        }
        if was.home.media_disabled != now.home.media_disabled {
            let _ = self.to.media.send(media::Cmd::Ignore(now.home.media_disabled.clone()));
        }
        if was.gestures != now.gestures {
            self.sync_trackpad();
        }
        let other_keys = was.general.start_key != now.general.start_key || was.shortcuts != now.shortcuts;
        if other_keys {
            self.record_keys(None);
        }
        if was.games != now.games || other_keys || keys_sync_signature(&was) != keys_sync_signature(&now) {
            self.sync_keys();
            self.look_around();
        }
        if was.bar.stage != now.bar.stage {
            self.reserve();
            if was.bar.stage.enabled != now.bar.stage.enabled {
                let for_ws_off = std::mem::take(&mut self.stage_off_for_workspace);
                let for_ws_on = std::mem::take(&mut self.stage_for_workspace);
                if now.bar.stage.enabled {
                    if !for_ws_on {
                        self.stage_engage();
                        if !self.run.trial && !self.run.hands_off && !self.game {
                            self.notify_self("toggle-stage", tr("StageFlow is on"), tr("Alt + Tab now switches stages. Drag cards from the edge to group apps."), 5, To::SelfToggle, None);
                            // Offer the 8-step ELI5 StageFlow tutorial automatically once on very first enable.
                            if !self.st.seen.iter().any(|s| s.starts_with("stageflow-")) {
                                let mon = self.here();
                                self.tour_go(Round::StageFlow, crate::acts::At { monitor: mon, slot: Slot::Pop, from: Rect::default(), x: 0.0, y: 0.0 });
                            }
                        }
                    }
                } else {
                    self.stage_disengage(false);
                    if !self.run.trial && !self.run.hands_off && !self.game {
                        let body =
                            if for_ws_off { tr("Turned off for your workspace. Alt + Tab now switches single windows.") } else { tr("All windows are back. Alt + Tab now switches single windows.") };
                        self.notify_self("toggle-stage", tr("StageFlow is off"), body, 4, To::SelfToggle, None);
                    }
                }
            } else if now.bar.stage.enabled {
                let snap = self.stage_snapshot();
                let work = self.stage_work_areas();
                for added in now.bar.stage.excluded.iter().filter(|a| !was.bar.stage.excluded.iter().any(|w| w.eq_ignore_ascii_case(a))) {
                    let (restore, saved) = self.stage_mgr.release_excluded(added, &snap);
                    let mut saved_map: HashMap<isize, smooth_core::stage::SavedPlacement> = saved.into_iter().collect();
                    for h in restore {
                        if let Some(pl) = saved_map.remove(&h) {
                            let geom = self.stage_mgr.remembered_geometry(h);
                            let target = (!pl.maximized).then_some(pl.rect);
                            let _ = wins::restore_silent(h, false, target, geom.map(|g| g.insets), pl.maximized);
                        } else {
                            let _ = wins::restore_silent(h, false, None, None, false);
                        }
                    }
                    for (h, pl) in saved_map {
                        let _ = wins::place_visible_rect(h, pl.rect, pl.maximized);
                    }
                }
                if was.bar.stage.live_previews && !now.bar.stage.live_previews {
                    // Convert any off-screen live-preview windows cleanly back to standard minimized parking.
                    let parked: Vec<(isize, (isize, Rect, bool))> = self.stage_offscreen.drain().collect();
                    for (h, (_, vis, max)) in parked {
                        if wins::exists(h) {
                            let _ = wins::place_visible_rect(h, vis, max);
                            let _ = wins::tuck_silent(h);
                        }
                    }
                }
                if was.bar.stage.grouping != now.bar.stage.grouping || was.bar.stage.disabled_monitors != now.bar.stage.disabled_monitors {
                    // Release any tucked windows on newly disabled monitors cleanly before regrouping!
                    if was.bar.stage.disabled_monitors != now.bar.stage.disabled_monitors {
                        for s in &self.screens {
                            if now.bar.stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&s.m.name)) && !was.bar.stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&s.m.name)) {
                                let tucked: Vec<isize> = self.stage_mgr.strip_groups(s.m.id).into_iter().flat_map(|g| g.windows.iter().copied()).collect();
                                for h in tucked {
                                    let geom = self.stage_mgr.remembered_geometry(h);
                                    self.stage_mgr.release_window(h);
                                    let _ = wins::restore_silent(h, false, geom.map(|g| g.rect), geom.map(|g| g.insets), geom.is_some_and(|g| g.maximized));
                                }
                            }
                        }
                    }
                    let scfg = self.stage_config();
                    let fx = self.stage_mgr.regroup_current_desktop(&snap, &scfg, &work);
                    self.stage_animate_and_execute(fx, None, None);
                } else {
                    let (pr, pt) = self.stage_pending_lists();
                    self.stage_mgr.sync_windows_with_pending(&snap, &now.bar.stage.excluded, now.bar.stage.grouping, &pr, &pt);
                    wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);
                    self.stage_sync_strips();
                }
            }
        }
        self.dirty = topic::ALL;
    }

    /// Back to how it came. What was there before is kept until the program ends.
    pub fn reset(&mut self, part: Part) {
        // What is half written in a field belongs to what can come back.
        self.set_field(None);
        self.st.before_reset.entry(part).or_default().push(self.st.cfg.clone());
        self.set_part(part, &Config::default());
    }
    pub fn set_part(&mut self, part: Part, from: &Config) {
        self.st.reset_ask = None;
        self.set_field(None);
        self.set(|c| part.copy(from, c));
        self.setting_fields();
        self.dirty |= topic::VIEW;
    }
    /// The fields show what is set.
    fn setting_fields(&mut self) {
        let c = &self.st.cfg;
        for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Accent, &c.look.accent), (Field::GlassColour, &c.look.glass_colour)] {
            self.st.drafts.insert(f, TextBox::new(t));
        }
        self.clock_fields();
    }
    pub fn clock_fields(&mut self) {
        for (i, c) in self.st.cfg.general.clocks.iter().enumerate() {
            self.st.drafts.insert(Field::ClockName(i as u8), TextBox::new(&c.name));
        }
    }
    /// How far ahead the other clocks are. It changes with the summer time of here and there.
    fn places(&mut self) {
        let utc = util::now();
        let here = util::to_local(utc);
        self.st.places = self.st.cfg.general.clocks.iter().filter_map(|c| Some((c.name.clone(), os::zones::local(&c.zone, utc)? - here))).collect();
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.spaces {
            ok &= store::save(&file("spaces.json"), &st.spaces).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash.lasting()).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if u.folders {
            ok &= smooth_core::folders::save(&file("folders.json"), &st.folders).is_ok();
        }
        if u.notes {
            ok &= store::save(&file("notes.json"), &st.note_store).is_ok();
        }
        if u.talks {
            ok &= store::save(&file("talks.json"), &st.talks).is_ok();
        }
        if u.habits {
            ok &= store::save(&file("habits.json"), &self.coach.habits).is_ok();
        }
        if u.models {
            ok &= store::save(&file("ai-models.json"), &st.models).is_ok();
        }
        if u.run {
            ok &= store::save(&file("run.json"), &st.run_history).is_ok();
        }
        if u.emoji {
            ok &= store::save(&file("emoji.json"), &st.emoji_history).is_ok();
        }
        if u.shelf {
            ok &= store::save(&file("shelf.json"), &st.shelf).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }

    /// Start, stop, or update the real LocalSend v2 SmooveDrop background service.
    pub fn sync_smoovedrop(&mut self) {
        if self.run.hands_off {
            return;
        }
        let cfg = self.st.cfg.lan_share.clone();
        if !cfg.enabled {
            if let Some(svc) = self.smoovedrop.take() {
                svc.stop();
            }
            self.st.lan_peers.clear();
            self.st.lan_offer = None;
            self.st.lan_error.clear();
            return;
        }
        if let Some(svc) = &self.smoovedrop {
            if svc.port() == cfg.port {
                svc.update_cfg(cfg.clone());
                svc.set_paused(self.game && cfg.pause_in_games);
                return;
            }
        }
        if let Some(svc) = self.smoovedrop.take() {
            svc.stop();
        }
        match os::lanshare::SmooveDropService::start(cfg.clone(), self.link.post(Msg::SmooveDrop)) {
            Ok(svc) => {
                svc.set_paused(self.game && cfg.pause_in_games);
                self.st.lan_error.clear();
                self.smoovedrop = Some(svc);
                // Silently ensure Windows Firewall rule when Admin Helper is already enabled.
                if self.st.admin_helper {
                    let exe = if crate::install::target_exe().is_file() { crate::install::target_exe() } else { std::env::current_exe().unwrap_or_default() };
                    let port = cfg.port;
                    util::thread("smoovedrop-fw", move || {
                        let _ = os::admin_helper::run_request(&os::admin_helper::AdminRequest::EnsureLanShareFirewall { exe_path: exe.to_string_lossy().into_owned(), port });
                    });
                }
            }
            Err(e) => {
                self.st.lan_error = e;
            }
        }
        self.dirty |= topic::VIEW;
    }

    /// Strict zero-idle Camera Mirror lifecycle: open ONLY while visible and never during games or lock screen.
    pub fn sync_camera(&mut self) {
        if self.run.hands_off {
            return;
        }
        let panel = self.shown.panel.as_ref().map(|p| &p.what);
        let want = !self.game && self.visible && (panel == Some(&What::Widget(Island::Camera)) || (panel == Some(&What::Home) && self.st.home_tab == HomeTab::Camera));
        if want {
            if self.camera.is_none() {
                self.st.camera_error.clear();
                self.camera = Some(os::camera::CameraSession::start(self.st.camera_index, self.st.cfg.camera.mirrored, self.link.post(Msg::Camera)));
            }
        } else if self.camera.is_some() {
            self.camera = None;
            self.st.camera_frame = None;
        }
    }

    pub fn say_keyed(&mut self, key: &'static str, progress: Option<f32>, title: &str, body: &str) {
        let n = notify::Note { app: smooth_core::APP.into(), title: title.into(), body: body.into(), at: util::now(), ..Default::default() };
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        self.st.push_toast_keyed(key, progress, n, Instant::now() + secs, To::Sender);
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES | topic::PILL;
    }

    fn handle_smoovedrop_event(&mut self, ev: os::lanshare::SmooveDropEvent) {
        match ev {
            os::lanshare::SmooveDropEvent::Peers(peers) => {
                self.st.lan_peers = peers;
                self.dirty |= topic::VIEW;
            }
            os::lanshare::SmooveDropEvent::Incoming(offer) => {
                let title = format!("SmooveDrop · {}", offer.sender_alias);
                let body = format!("{} ({})", offer.files.len(), crate::ui::bytes(offer.total_bytes));
                self.st.lan_offer = Some(offer);
                self.say_keyed("smoovedrop-offer", None, &title, &body);
                if !self.game {
                    if self.st.on_a_bar(Island::SmooveDrop) {
                        self.open(What::Widget(Island::SmooveDrop), None, None);
                    } else {
                        self.st.home_tab = HomeTab::SmooveDrop;
                        self.open(What::Home, None, None);
                    }
                }
                self.dirty |= topic::VIEW | topic::PILL;
            }
            os::lanshare::SmooveDropEvent::Transfer(t) => {
                let mode = self.st.cfg.lan_share.progress;
                if mode.show_in_notifications() {
                    let frac = t.fraction();
                    let pct = (frac * 100.0).round() as u32;
                    let (msg, prog) = match &t.status {
                        smooth_core::lanshare::TransferStatus::Done => (tr("Transfer complete").to_string(), Some(1.0)),
                        smooth_core::lanshare::TransferStatus::Rejected => (tr("Declined").to_string(), None),
                        smooth_core::lanshare::TransferStatus::Cancelled => (tr("Cancelled").to_string(), None),
                        smooth_core::lanshare::TransferStatus::Error(e) => (e.clone(), None),
                        _ => (format!("{} · {pct}%", t.current_file), Some(frac)),
                    };
                    self.say_keyed("smoovedrop-progress", prog, &format!("SmooveDrop · {}", t.peer_alias), &msg);
                }
                if t.status == smooth_core::lanshare::TransferStatus::Done {
                    self.st.lan_offer = None;
                }
                self.st.lan_transfer = Some(t);
                self.dirty |= topic::VIEW | topic::PILL;
            }
            os::lanshare::SmooveDropEvent::ReceivedText { from, text } => {
                let _ = smooth_platform::clipboard::write(0, &smooth_platform::clipboard::Clip::Text(text));
                self.say_keyed("smoovedrop-text", None, &format!("SmooveDrop · {from}"), tr("Copied received text to clipboard"));
                self.dirty |= topic::VIEW;
            }
            os::lanshare::SmooveDropEvent::Error(e) => {
                self.st.lan_error = e.clone();
                self.say_keyed("smoovedrop-err", None, "SmooveDrop", &e);
                self.dirty |= topic::VIEW;
            }
        }
    }
    /// Copy this binary to `%LOCALAPPDATA%\Programs\Smoove\smoove.exe`, register shortcuts/uninstall, and hand over.
    pub fn install_and_handover(&mut self, tour: bool) {
        if crate::install::is_installed() {
            return;
        }
        match crate::install::install_self() {
            Ok(()) => {
                self.install_handover = Some(tour);
                self.quit();
            }
            Err(e) => self.say(tr("That did not work"), &e.message()),
        }
    }
    /// When the window manager of Windows crashes, Windows starts another. What this copy has drawn is lost then and never
    /// comes back, although everything else goes on: the bar is there, but nobody sees it. Only a new copy draws again.
    fn look_at_the_drawing(&mut self) {
        let now = wins::window_manager();
        let (was, since) = self.drawn_by;
        if now == 0 || now == was {
            return;
        }
        if was == 0 {
            self.drawn_by.0 = now;
        } else if since.elapsed() > Duration::from_secs(20) && wins::ended(was) {
            // Not sooner, so that it never goes round in circles.
            self.again = true;
            self.quit();
        }
    }
    fn effective_accent_rgb(&self) -> u32 {
        let c = Color::parse(&self.st.cfg.look.accent).unwrap_or(self.st.accent);
        smooth_core::match_win::pack_rgb((c.r * 255.0).round().clamp(0.0, 255.0) as u8, (c.g * 255.0).round().clamp(0.0, 255.0) as u8, (c.b * 255.0).round().clamp(0.0, 255.0) as u8)
    }

    fn effective_dark(&self) -> bool {
        match self.st.cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => self.st.look.dark,
        }
    }

    fn apply_match_accent_now(&mut self) {
        if self.run.trial || self.run.hands_off {
            return;
        }
        let mw = &self.st.cfg.look.match_win;
        if mw.enabled && mw.accent {
            let rgb = self.effective_accent_rgb();
            self.match_win_echo = Some(Instant::now());
            jobs::send_match_job(&self.link, jobs::MatchJob::AccentOnly(rgb));
        }
    }

    /// Synchronize Windows settings (A1 Accent, A2 Light/Dark, A3 Borders, A4 Title Bars, A5–A8) via the
    /// serialized background Match Windows worker (never blocks UI thread, never races apply vs. undo).
    pub fn sync_match_windows(&mut self, immediate_accent: bool) {
        if self.run.trial || self.run.hands_off {
            return;
        }
        let mw = self.st.cfg.look.match_win.clone();
        if mw.enabled && mw.accent {
            if immediate_accent {
                self.cancel(Tick::MatchAccent);
            } else {
                self.later(Tick::MatchAccent, 3000);
            }
        } else {
            self.cancel(Tick::MatchAccent);
        }
        if mw.enabled && (mw.accent || mw.theme) || !mw.enabled {
            self.match_win_echo = Some(Instant::now());
        }
        // A3 Borders + A4 Title Bars (fast DWM attribute sync).
        self.sync_match_dwm();
        jobs::send_match_job(&self.link, jobs::MatchJob::Sync { mw, rgb: self.effective_accent_rgb(), dark: self.effective_dark(), apply_accent_now: immediate_accent });
    }

    pub fn undo_match_folders(&mut self) {
        jobs::send_match_job(&self.link, jobs::MatchJob::UndoFolders);
        self.dirty |= topic::VIEW;
    }

    /// Synchronize DWM borders (A3), title bars (A4), window corners, and Win11 backdrop on open non-Smoove windows. Off during games.
    pub fn sync_match_dwm(&mut self) {
        if self.run.trial || self.run.hands_off {
            return;
        }
        let mw = &self.st.cfg.look.match_win;
        let borders = (mw.enabled && mw.borders).then(|| {
            let rgb = smooth_core::match_win::readable_accent(self.effective_accent_rgb());
            (smooth_core::match_win::colorref_bgr(rgb), smooth_core::match_win::muted_border_bgr(rgb, self.effective_dark()))
        });
        let caption = (mw.enabled && mw.title_bars).then(|| {
            let glass_rgb = Color::parse(&self.st.cfg.look.glass_colour)
                .map(|c| smooth_core::match_win::pack_rgb((c.r * 255.0).round().clamp(0.0, 255.0) as u8, (c.g * 255.0).round().clamp(0.0, 255.0) as u8, (c.b * 255.0).round().clamp(0.0, 255.0) as u8));
            smooth_core::match_win::caption_bgr(self.effective_dark(), glass_rgb)
        });
        let corners = (mw.enabled && mw.corners).then(|| os::match_win::corner_pref(self.st.cfg.look.corners));
        let backdrop = (mw.enabled && mw.backdrop).then(|| {
            let glass_on = self.st.cfg.look.glass != smooth_core::config::Glass::Solid;
            os::match_win::backdrop_pref(glass_on)
        });
        if self.game || (borders.is_none() && caption.is_none() && corners.is_none() && backdrop.is_none()) {
            os::match_win::sync_dwm(&[], self.st.active, None, None, None, None, self.game);
            return;
        }
        // Never apply DWM attributes onto any game window or fullscreen window (even on Monitor 1 while Monitor 2 has focus!).
        let hwnds: Vec<isize> = self
            .st
            .wins
            .iter()
            .filter(|w| {
                let full = !w.minimized && wins::fullscreen(w.hwnd).is_some();
                !full && !self.plays(w.hwnd, full).2
            })
            .map(|w| w.hwnd)
            .collect();
        os::match_win::sync_dwm(&hwnds, self.st.active, borders, caption, corners, backdrop, self.game);
    }

    pub fn start_match_try(&mut self) {
        if self.st.match_try.is_some() {
            return;
        }
        let prev = self.st.cfg.look.match_win.clone();
        self.set(|c| {
            c.look.match_win.enabled = true;
            c.look.match_win.accent = true;
            c.look.match_win.theme = true;
            c.look.match_win.borders = true;
        });
        self.st.match_try = Some((prev, 15));
        self.later(Tick::MatchTry, 1000);
    }

    pub fn keep_match_try(&mut self) {
        self.st.match_try = None;
        self.cancel(Tick::MatchTry);
        self.dirty |= topic::VIEW;
    }

    pub fn revert_match_try(&mut self) {
        self.cancel(Tick::MatchTry);
        if let Some((prev, _)) = self.st.match_try.take() {
            self.set(|c| c.look.match_win = prev);
        }
    }

    /// Let Windows play what is chosen, and nothing of what apps tell while nobody wants to be disturbed.
    fn sync_sounds(&mut self) {
        if self.run.trial || self.run.hands_off {
            return;
        }
        let quiet = self.quiet();
        if self.sounds_done.as_ref().is_some_and(|(s, q)| *q == quiet && *s == self.st.cfg.sounds) {
            return;
        }
        let now = (self.st.cfg.sounds.clone(), quiet);
        os::sounds::apply_soon(now.0.clone(), quiet);
        self.sounds_done = Some(now);
    }

    /// Nobody is there afterwards to end the silence. Should Windows go on after all, it begins anew.
    fn sounds_loud(&mut self) {
        if self.sounds_done.take().is_some_and(|d| d.1) {
            os::sounds::leave(&self.st.cfg.sounds);
        }
    }
    /// Whoever chooses one wants to hear it.
    pub fn choose_sound(&mut self, e: smooth_core::sounds::SoundEvent, c: Option<smooth_core::sounds::Choice>) {
        self.set(|cfg| cfg.sounds.choose(e, c));
        self.play_sound(e);
    }
    pub fn play_sound(&self, e: smooth_core::sounds::SoundEvent) {
        if !self.run.hands_off {
            os::sounds::play(self.st.cfg.sounds.clone(), e);
        }
    }

    fn revert_match_try_on_exit(&mut self) {
        if let Some((prev, _)) = self.st.match_try.take() {
            self.st.cfg.look.match_win = prev;
            // CRITICAL: mark config dirty so `save()` overwrites the trial's `enabled = true` in `config.toml`!
            self.unsaved.config = true;
            if !self.run.trial && !self.run.hands_off {
                let mw = &self.st.cfg.look.match_win;
                if !(mw.enabled && mw.accent) {
                    let _ = os::match_win::undo_accent();
                }
                if !(mw.enabled && mw.theme) {
                    let _ = os::match_win::undo_theme();
                }
                if !(mw.enabled && mw.pointers) {
                    let _ = os::match_win::undo_pointers();
                }
                if !(mw.enabled && mw.lock_screen) {
                    let _ = os::match_win::undo_lock_screen();
                }
                if !(mw.enabled && mw.folders) {
                    let _ = os::match_win::undo_folder_icons();
                }
            }
        }
    }

    fn leave(&mut self) {
        self.revert_match_try_on_exit();
        os::match_win::reset_all_dwm();
        self.sounds_loud();
        if let Some(d) = self.voice_duck.take() {
            d.restore_sync();
        }
        self.voice_wake = None;
        self.voice_cancel();
        crate::voice_engine::unload_warm_whisper();
        self.ask_drop();
        jobs::serve_no_more();
        self.screen_time();
        self.save_stage_sizes();
        self.save();
        if self.st.keep_awake {
            os::power::set_keep_awake(false, false);
        }
        self.camera = None;
        self.reels = Default::default();
        if let Some(svc) = self.smoovedrop.take() {
            svc.stop();
        }
        audio::stop_listening();
        winkey::want(false, self.link.post(Msg::Key));
        keys::stop();
        os::trackpad::end();
        os::shell_menu::stop_hook();
        crate::mirror_overlay::stop();
        self.preview_media_stop();
        self.desktop_widgets.hide_all();
        if self.st.cfg.bar.stage.enabled && !self.run.trial && !self.run.hands_off {
            self.stage_disengage(true);
        } else {
            self.stage_cleanup_fx();
            self.stage_host.hide_all();
        }
        wins::reset_all_stage_transitions();
        self.end_zones();
        let trial = self.waits.unwrap_or(self.run.trial);
        if !trial {
            crate::guard::leaving();
        }
        tray::stop();
        if self.st.desk != 0 {
            self.close_desk();
        }
        self.screens.clear();
        self.replaced.clear();
        if !self.run.trial {
            notify::restore_banners();
            taskbar::give_back(Duration::from_secs(2));
        }
        if let Some(tour) = self.install_handover {
            let _ = crate::install::launch_installed(tour);
        } else if self.again {
            if let Ok(exe) = std::env::current_exe() {
                // It waits until this one is gone.
                let _ = std::process::Command::new(exe).args(trial.then_some("--try")).spawn();
            }
        }
    }

    // Stage Manager v2: macOS-style focus stages + GPU 3D-tilted recent strip & sideways transitions.

    /// StageFlow as it is used: on a screen with an upright bar its strip is on the other side.
    pub(crate) fn stage_config(&self) -> smooth_core::config::StageConfig {
        let mut cfg = self.st.cfg.bar.stage.clone();
        cfg.sides = self.st.named.iter().map(|n| (n.0, self.st.stage_side(n.0))).collect();
        cfg.side = self.st.stage_side(self.st.primary_monitor);
        cfg
    }

    pub fn stage_toggle(&mut self) {
        let on = !self.st.cfg.bar.stage.enabled;
        if on {
            if self.bringing.is_some() {
                self.space_cancel();
            }
            self.pair_restore = None;
            self.cancel(Tick::PairSettle);
        }
        self.set(|c| {
            c.bar.stage.enabled = on;
        });
    }

    pub(crate) fn stage_work_areas(&self) -> HashMap<isize, (Rect, f32)> {
        self.screens
            .iter()
            .map(|s| {
                let work = wins::work_area(s.m.id).unwrap_or_else(|| rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32));
                (s.m.id, (work, s.scale))
            })
            .collect()
    }

    fn stage_snapshot(&self) -> Vec<smooth_core::stage::StageWindow> {
        let work = self.stage_work_areas();
        // A game that keeps itself on top stays in the list, so that what is on its screen is known.
        let topmost_game = |w: &wins::Win| {
            let full = !w.minimized && wins::fullscreen(w.hwnd).is_some();
            full || self.plays(w.hwnd, full).2
        };
        self.st
            .wins
            .iter()
            // Always exclude our own windows, Always-on-Top (`WS_EX_TOPMOST`) floating windows, and windows on monitors
            // where the user disabled StageFlow!
            .filter(|w| {
                w.hwnd != self.st.desk
                    && !self.stage_host.is_own_window(w.hwnd)
                    && (!wins::is_topmost(w.hwnd) || topmost_game(w))
                    && self.screens.iter().find(|s| s.m.id == w.monitor).is_none_or(|s| self.stage_enabled_on(&s.m))
            })
            .map(|w| {
                let app_id = self.st.owner.get(&w.hwnd).cloned().unwrap_or_else(|| w.exe.clone());
                if let Some(&(orig_mon, orig_rect, orig_max)) = self.stage_offscreen.get(&w.hwnd) {
                    let resizable = wins::is_resizable(w.hwnd);
                    return smooth_core::stage::StageWindow {
                        hwnd: w.hwnd,
                        app_id,
                        monitor: orig_mon,
                        minimized: true,
                        maximized: orig_max,
                        fullscreen: false,
                        is_game: false,
                        resizable,
                        rect: orig_rect,
                    };
                }
                let (rect, maximized) = if w.minimized {
                    let mon_work = work.get(&w.monitor).map(|(r, _)| *r).unwrap_or_default();
                    wins::target_restore_rect(w.hwnd, mon_work)
                } else {
                    wins::frame_info(w.hwnd).unwrap_or((Rect::default(), false))
                };
                let fullscreen = !w.minimized && wins::fullscreen(w.hwnd).is_some();
                let is_game = wins::is_topmost(w.hwnd) || self.plays(w.hwnd, fullscreen).2;
                let resizable = wins::is_resizable(w.hwnd);
                smooth_core::stage::StageWindow { hwnd: w.hwnd, app_id, monitor: w.monitor, minimized: w.minimized, maximized, fullscreen, is_game, resizable, rect }
            })
            .collect()
    }

    fn stage_flight_duration(&self) -> Duration {
        if self.motion.panel().is_none() {
            return Duration::ZERO;
        }
        match self.st.cfg.look.speed {
            smooth_core::config::MotionSpeed::Snappy => Duration::from_millis(220),
            smooth_core::config::MotionSpeed::Normal => Duration::from_millis(280),
            smooth_core::config::MotionSpeed::Relaxed => Duration::from_millis(360),
        }
    }

    fn stage_hover_duration(&self) -> Duration {
        if self.motion.panel().is_none() {
            return Duration::ZERO;
        }
        match self.st.cfg.look.speed {
            smooth_core::config::MotionSpeed::Snappy => Duration::from_millis(130),
            smooth_core::config::MotionSpeed::Normal => Duration::from_millis(165),
            smooth_core::config::MotionSpeed::Relaxed => Duration::from_millis(210),
        }
    }

    /// Resolve a high-DPI App Icon for `hwnd`, triggering async loading if not cached yet and falling
    /// back cleanly through custom icon -> owner id -> AUMID -> exe -> live `WM_GETICON` (`winicon:<hwnd>`).
    fn stage_icon_for(&self, hwnd: isize) -> Option<Rc<Bitmap>> {
        if let Some(app_id) = self.st.owner.get(&hwnd) {
            let key = self.st.cfg.bar.icons.get(app_id).unwrap_or(app_id);
            if let Some(bmp) = self.st.icon(key) {
                return Some(bmp);
            }
            // If `key` is still loading (`None` not yet settled), don't skip fallback if it already settled as `Some(None)`.
            let settled_none = self.st.icons.borrow().get(key).is_some_and(|v| v.is_none());
            if !settled_none {
                return None;
            }
        }
        if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == hwnd) {
            for cand in [&w.aumid, &w.exe] {
                if !cand.is_empty() {
                    if let Some(bmp) = self.st.icon(cand) {
                        return Some(bmp);
                    }
                }
            }
        }
        let win_key = format!("winicon:{hwnd}");
        self.st.icon(&win_key)
    }

    /// Collect up to 3 deduplicated app icons across all windows in a stage group (ordered back-to-front
    /// so the frontmost app's icon sits cleanly on top of a stacked multi-app card!).
    fn stage_icons_for_group(&self, windows: &[isize]) -> Vec<Rc<Bitmap>> {
        let mut seen_apps: Vec<String> = Vec::new();
        let mut out: Vec<Rc<Bitmap>> = Vec::new();
        // Walk front-to-back to keep the 3 most prominent distinct apps, then reverse so frontmost is drawn last!
        for &h in windows.iter().rev() {
            let app_key = self.st.owner.get(&h).cloned().or_else(|| self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.exe.clone())).unwrap_or_else(|| format!("hwnd:{h}"));
            if seen_apps.iter().any(|k| k.eq_ignore_ascii_case(&app_key)) {
                continue;
            }
            if let Some(bmp) = self.stage_icon_for(h) {
                seen_apps.push(app_key);
                out.push(bmp);
                if out.len() >= 3 {
                    break;
                }
            }
        }
        out.reverse();
        out
    }

    /// True when Smoove's bar has a popup, hover preview (`What::Windows`), flyout, tray menu,
    /// or non-Stage-Manager right-click menu open on `monitor` so the Stage Strip steps smoothly aside!
    fn stage_yielded_on(&self, monitor: isize) -> bool {
        // Peek's dark scrim covers the entire virtual screen: yield strips on ALL monitors while peeking!
        if !matches!(self.peek_state, smooth_core::peek::PeekState::Idle) {
            return true;
        }
        let panel_here = self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor);
        let bar_menu_here = self.shown.menu.as_ref().is_some_and(|p| p.monitor == monitor && !matches!(p.what, What::Menu(Menu::StageGroup(m, _, _, _)) if m == monitor));
        let tray_here = self.tray_menu.as_ref().is_some_and(|tm| self.screens.iter().any(|s| s.m.id == monitor && s.input == tm.input));
        smooth_core::stage::strip_yields_for_ui(panel_here, bar_menu_here, tray_here)
    }

    fn stage_strip_layouts(&self, s: &Overlay) -> Vec<smooth_core::stage::StripCardLayout> {
        let cfg = self.stage_config();
        let groups = self.stage_mgr.strip_groups(s.m.id);
        let items: Vec<(u64, f32)> = groups.iter().map(|g| (g.id, self.stage_mgr.aspect_of(g))).collect();
        let hovered = self.stage_hover.and_then(|(m, gid)| (m == s.m.id).then_some(gid));
        let reduce = self.motion.panel().is_none();
        smooth_core::stage::layout_strip_cards(s.m.w as f32, s.m.h as f32, s.scale, cfg.side_on(s.m.id), &items, hovered, reduce)
    }

    pub(crate) fn stage_engage(&mut self) {
        wins::bump_stage_dwm_gen();
        if self.bringing.is_some() {
            self.space_cancel();
        }
        self.pair_restore = None;
        self.cancel(Tick::PairSettle);
        if self.run.trial || self.run.hands_off || self.game || !self.played.is_empty() {
            self.stage_host.hide_all();
            return;
        }
        let cur_desk = wins::current_desktop_id();
        let snap = self.stage_snapshot();
        let work = self.stage_work_areas();
        let cfg = self.stage_config();
        let fx = self.stage_mgr.set_desktop(cur_desk, &snap, self.st.active, &cfg, &work, true);
        wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);
        let active_mon = self.st.wins.iter().find(|w| w.hwnd == self.st.active).map(|w| w.monitor);
        self.stage_animate_and_execute(fx, active_mon, None);
    }

    pub(crate) fn apply_workspace_stage_actions(
        &mut self,
        stage: &smooth_core::spaces::SpaceStage,
        got: &[Option<isize>],
        target_geoms: &[Option<smooth_core::stage::WindowGeometry>],
        apart: &std::collections::HashSet<isize>,
    ) {
        let mut snap = self.stage_snapshot();
        // They are taken in by the next look, like any window that is new.
        snap.retain(|w| !apart.contains(&w.hwnd));
        let work = self.stage_work_areas();
        let cfg = self.stage_config();
        let hide_others = self.st.cfg.bar.space_hide_others;
        let mut fx = self.stage_mgr.apply_workspace_stage(stage, got, target_geoms, &snap, &cfg, &work, hide_others);
        if apart.contains(&wins::foreground()) {
            fx.focus = None;
        }
        wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);

        // Keep Windows' `rcNormalPosition` aligned with saved pre-tuck rects for already-minimized parked windows.
        for (idx, h_opt) in got.iter().enumerate() {
            let Some(h) = *h_opt else { continue };
            if !fx.restore.contains(&h) && !fx.tuck.contains(&h) && wins::is_iconic(h) {
                if let Some(gm) = target_geoms.get(idx).copied().flatten().filter(|g| !g.maximized) {
                    let _ = wins::set_minimized_placement(h, gm.rect, Some(gm.insets));
                }
            }
        }

        let live_previews = self.st.cfg.bar.stage.live_previews;
        let now = Instant::now();
        let tuck_until = now + Duration::from_millis(400);
        let restore_until = now + Duration::from_millis(450);

        for &h in &fx.tuck {
            self.stage_snapshots.remove(&h);
            let ok = if live_previews {
                if !self.stage_offscreen.contains_key(&h) {
                    let mon = self.stage_mgr.group_for_hwnd(h).map(|(m, _)| m).or_else(|| self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.monitor)).unwrap_or(0);
                    if let Some(gm) = self.stage_mgr.remembered_geometry(h) {
                        self.stage_offscreen.insert(h, (mon, gm.rect, gm.maximized));
                    } else if let Some((vis_r, max)) = wins::frame_info(h).filter(|(r, _)| r.x > -16000.0 && r.y > -16000.0 && r.w >= 40.0) {
                        self.stage_offscreen.insert(h, (mon, vis_r, max));
                    }
                }
                wins::park_offscreen_silent(h)
            } else {
                wins::tuck_silent(h)
            };
            if !ok {
                self.stage_offscreen.remove(&h);
                self.stage_mgr.mark_unmanaged(h);
            } else {
                self.stage_pending_restore.retain(|&(x, _)| x != h);
                self.stage_pending_tuck.retain(|&(x, _)| x != h);
                self.stage_pending_tuck.push((h, tuck_until));
            }
        }

        for &(h, r) in &fx.place {
            self.stage_offscreen.remove(&h);
            if !fx.restore.contains(&h) {
                let _ = wins::place_visible_rect(h, r, false);
            }
        }

        let mut ordered_restore: Vec<isize> = fx.restore.iter().copied().filter(|&h| Some(h) != fx.focus).collect();
        if let Some(f) = fx.focus {
            if fx.restore.contains(&f) {
                ordered_restore.push(f);
            }
        }
        for h in ordered_restore {
            let off_saved = self.stage_offscreen.remove(&h);
            let geom = self.stage_mgr.remembered_geometry(h);
            let explicit = fx.place.iter().find(|(ph, _)| *ph == h).map(|(_, r)| *r);
            let target = explicit.or_else(|| geom.filter(|g| !g.maximized).map(|g| g.rect)).or_else(|| off_saved.filter(|(_, _, m)| !m).map(|(_, r, _)| r));
            let insets = geom.map(|g| g.insets);
            let restore_max = explicit.is_none() && (geom.is_some_and(|g| g.maximized) || (geom.is_none() && off_saved.is_some_and(|(_, _, m)| m)));
            let _ = wins::restore_silent(h, Some(h) == fx.focus && !self.run.hands_off, target, insets, restore_max);
            self.stage_pending_tuck.retain(|&(x, _)| x != h);
            self.stage_pending_restore.retain(|&(x, _)| x != h);
            self.stage_pending_restore.push((h, restore_until));
            self.stage_snapshots.remove(&h);
        }

        if !self.run.hands_off {
            for s in &self.screens {
                if let Some(g) = self.stage_mgr.active_group(s.m.id) {
                    let stack: Vec<isize> = g.windows.iter().copied().filter(|h| !fx.restore.contains(h) && Some(*h) != fx.focus).collect();
                    if !stack.is_empty() {
                        wins::bring_stack_to_front(&stack);
                    }
                }
            }
            if let Some(f) = fx.focus {
                if !fx.restore.contains(&f) {
                    wins::activate(f);
                }
            }
        }
        self.stage_focus_guard = Some(Instant::now() + Duration::from_millis(320));
        self.stage_sync_strips();
    }

    fn save_stage_sizes(&mut self) {
        if !self.st.cfg.bar.stage.enabled || !self.st.cfg.bar.stage.remember_sizes {
            return;
        }
        let work_areas = self.stage_work_areas();
        for h in self.stage_mgr.all_managed_hwnds() {
            if let Some((vis_r, maximized)) = wins::frame_info(h) {
                if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) {
                    let app_id = self.st.owner.get(&h).cloned().unwrap_or_else(|| w.exe.clone());
                    if let Some((work, _)) = work_areas.get(&w.monitor) {
                        self.stage_mgr.remember_stage_size(h, &app_id, *work, vis_r, maximized);
                    }
                }
            }
        }
        let _ = store::save(&file("stage_sizes.json"), self.stage_mgr.app_stage_memory());
    }

    /// `quitting`: nobody is left to take a picture away again.
    fn stage_disengage(&mut self, quitting: bool) {
        self.cancel(Tick::StageStill);
        let mut unfinished = std::collections::HashMap::new();
        if let Some(s) = self.stage_still.take() {
            self.stage_host.finish_flights(None);
            unfinished = s.sized;
        }
        // Snapshot live StageFlow geometry of currently visible managed windows before restoring pre-StageFlow rects,
        // so `remember_sizes = true` remembers every window's chosen windowed/maximized state across toggles & restarts.
        let work_areas = self.stage_work_areas();
        for h in self.stage_mgr.managed_hwnds().into_iter().filter(|h| !unfinished.contains_key(h)) {
            if let Some((vis_r, maximized)) = wins::frame_info(h) {
                let insets = wins::visible_source_insets(h).unwrap_or((7, 0, 7, 7));
                self.stage_mgr.remember_geometry(h, vis_r, insets, maximized);
                if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) {
                    let app_id = self.st.owner.get(&h).cloned().unwrap_or_else(|| w.exe.clone());
                    if let Some((work, _)) = work_areas.get(&w.monitor) {
                        self.stage_mgr.remember_stage_size(h, &app_id, *work, vis_r, maximized);
                    }
                }
            }
        }
        let remember_sizes = self.st.cfg.bar.stage.remember_sizes;
        if remember_sizes {
            let _ = store::save(&file("stage_sizes.json"), self.stage_mgr.app_stage_memory());
        }
        (self.stage_reveal, self.stage_reveal_left, self.stage_dwell, self.stage_hover, self.stage_dragging) = (None, None, None, None, None);
        self.stage_last_switch = None;
        self.cancel(Tick::StageLaunch);
        self.cancel(Tick::StageFinish);
        self.cancel(Tick::StageWaitReady);
        self.cancel(Tick::StageCleanup);
        self.stage_launch = None;
        self.stage_anim = None;
        self.stage_wait = None;
        self.stage_in_flight.clear();
        self.stage_flying_out.clear();
        self.stage_just_landed.clear();
        self.stage_pending_restore.clear();
        self.stage_pending_tuck.clear();
        self.stage_snapshots.clear();
        self.stage_last_restore.clear();
        self.stage_strip_visible.clear();
        self.stage_cleanup_fx();
        self.stage_host.hide_all();
        // Restore any off-screen live-preview windows first so no window can ever remain off-screen.
        let offscreen_saved = std::mem::take(&mut self.stage_offscreen);
        let (tucked, saved) = self.stage_mgr.disengage(remember_sizes);
        let mut saved_map: HashMap<isize, smooth_core::stage::SavedPlacement> = saved.into_iter().collect();
        // All windows come back and get their old sizes behind a still picture.
        let mut back: Vec<isize> = tucked.iter().chain(saved_map.keys()).copied().filter(|&h| wins::exists(h)).collect();
        back.sort_unstable();
        back.dedup();
        let still = !quitting && !self.game && !back.is_empty();
        let screens = if still { self.stage_cover(&back) } else { vec![] };
        for h in &tucked {
            if let Some(pl) = saved_map.remove(h) {
                let geom = self.stage_mgr.remembered_geometry(*h);
                let target = (!pl.maximized).then_some(pl.rect);
                let _ = wins::restore_silent(*h, false, target, geom.map(|g| g.insets), pl.maximized);
            } else if let Some(&(_, vis, max)) = offscreen_saved.get(h) {
                let geom = self.stage_mgr.remembered_geometry(*h);
                let _ = wins::restore_silent(*h, false, (!max).then_some(vis), geom.map(|g| g.insets), max);
            } else {
                let _ = wins::restore_silent(*h, false, None, None, false);
            }
        }
        for (h, pl) in saved_map {
            let _ = wins::place_visible_rect(h, pl.rect, pl.maximized);
        }
        for (h, (_, vis, max)) in offscreen_saved {
            if !tucked.contains(&h) && wins::is_parked_offscreen(h) {
                let _ = wins::place_visible_rect(h, vis, max);
            }
        }
        if !tucked.is_empty() && self.st.active != 0 && wins::exists(self.st.active) {
            wins::activate(self.st.active);
        }
        if still {
            let drawn = wins::when_drawn(&back, &[], Duration::from_millis(700));
            self.stage_still = Some(StageStill { screens, sized: Default::default(), then: Default::default(), drawn, since: Instant::now(), done: None });
            self.later(Tick::StageStill, 16);
        }
        // Delay re-enabling DWM transitions slightly so async `restore_silent` messages execute
        // without triggering Windows' native bottom-taskbar zoom animation. Guarded by generation token
        // so rapid OFF->ON toggles never clobber freshly re-engaged DWM attributes.
        let dwm_gen = wins::bump_stage_dwm_gen();
        util::thread("stage-reset-dwm", move || {
            std::thread::sleep(Duration::from_millis(260));
            wins::reset_tracked_stage_transitions_if_gen(dwm_gen);
        });
    }

    fn stage_on_focus(&mut self, h: isize) {
        if !self.st.cfg.bar.stage.enabled || self.game || self.run.trial || self.run.hands_off {
            return;
        }
        // A game or fullscreen app is left alone. Whether game mode begins is up to `look_around`, which also knows
        // about the switches, Start and the settings that hold it back.
        let full = wins::fullscreen(h).is_some();
        if full || self.plays(h, full).2 {
            self.after(Tick::Look, 40);
            return;
        }
        if wins::current_desktop_id() != self.stage_mgr.current_desktop() {
            // Virtual Desktop just changed — let `windows()` run `set_desktop()` cleanly instead of
            // syncing new-desktop windows against the outgoing desktop's remembered stages!
            self.after(Tick::Windows, 0);
            return;
        }
        if self.stage_launch.is_some()
            || self.stage_anim.is_some()
            || self.stage_wait.is_some()
            || self.stage_still.is_some()
            || self.stage_in_flight.contains(&h)
            || self.stage_focus_guard.is_some_and(|t| t > Instant::now())
            || self.bringing.as_ref().is_some_and(|b| b.stage.is_some())
            || h == self.st.desk
            || self.stage_host.is_own_window(h)
        {
            return;
        }
        // Keep modal/owned dialogs attached to their parent stage and ignore transient non-taskbar popups.
        if wins::is_owned_dialog(h) || !self.st.wins.iter().any(|w| w.hwnd == h) {
            return;
        }
        if let Some((r, _)) = wins::frame_info(h) {
            if r.w < 120.0 || r.h < 80.0 {
                return;
            }
        }
        let mon = self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.monitor);
        let snap = self.stage_snapshot();
        let work = self.stage_work_areas();
        let cfg = self.stage_config();
        let fx = self.stage_mgr.on_focus(h, &snap, &cfg, &work);
        self.stage_animate_and_execute(fx, mon, None);
    }

    /// True when at least one window reports an active `ITaskbarList3` progress bar (ignores Spotify/Electron stuck 0%!).
    fn has_active_progress(&self) -> bool {
        self.st.marks.values().any(|(m, _)| m.progress.is_active())
    }

    /// Active `(pending_restore, pending_tuck)` window lists for `StageManager::sync_windows_with_pending`.
    /// Prunes entries once their async Win32 state has genuinely settled (or their deadline elapsed).
    fn stage_pending_lists(&mut self) -> (Vec<isize>, Vec<isize>) {
        let now = Instant::now();
        let anim_restore: Vec<isize> = self.stage_anim.as_ref().map(|p| p.restore.clone()).unwrap_or_default();
        let launch_tucks: Vec<isize> = self.stage_launch.as_ref().map(|l| l.tucks.clone()).unwrap_or_default();
        self.stage_pending_restore.retain(|&(h, until)| anim_restore.contains(&h) || (now < until && wins::exists(h) && wins::is_stage_tucked(h)));
        self.stage_pending_tuck.retain(|&(h, until)| launch_tucks.contains(&h) || (now < until && wins::exists(h) && !wins::is_stage_tucked(h)));
        let mut r: Vec<isize> = self.stage_pending_restore.iter().map(|&(h, _)| h).collect();
        for h in anim_restore {
            if !r.contains(&h) {
                r.push(h);
            }
        }
        let mut t: Vec<isize> = self.stage_pending_tuck.iter().map(|&(h, _)| h).collect();
        for h in launch_tucks {
            if !t.contains(&h) {
                t.push(h);
            }
        }
        (r, t)
    }

    /// Cleanly interrupt any in-flight StageFlow transition when a new rapid click arrives,
    /// without stalling on stale `BitBlt`/`flush_dwm` captures or bouncing windows that are about to be tucked.
    fn stage_interrupt_pending(&mut self, incoming_tucks: &[isize], mon_hint: Option<isize>) {
        self.cancel(Tick::StageLaunch);
        self.cancel(Tick::StageFinish);
        self.cancel(Tick::StageWaitReady);
        self.cancel(Tick::StageCleanup);
        self.stage_launch = None;
        if let Some(w) = self.stage_wait.take() {
            if Some(w.monitor) != mon_hint {
                self.stage_host.finish_flights(Some(w.monitor));
            }
        }
        self.stage_flying_out.clear();
        self.stage_just_landed.clear();
        self.stage_host.finish_flights(mon_hint);
        if let Some(mut p) = self.stage_anim.take() {
            if Some(p.monitor) != mon_hint {
                self.stage_host.finish_flights(Some(p.monitor));
            }
            p.restore.retain(|h| !incoming_tucks.contains(h));
            p.place.retain(|(h, _)| !incoming_tucks.contains(h));
            if p.focus.is_some_and(|f| incoming_tucks.contains(&f)) {
                p.focus = None;
            }
            let now = Instant::now();
            let until = now + Duration::from_millis(450);
            for h in p.restore {
                let geom = self.stage_mgr.remembered_geometry(h);
                let explicit = p.place.iter().find(|(ph, _)| *ph == h).map(|(_, r)| *r);
                let target = explicit.or_else(|| geom.filter(|g| !g.maximized).map(|g| g.rect));
                let insets = geom.map(|g| g.insets);
                let restore_max = explicit.is_none() && geom.is_some_and(|g| g.maximized);
                let _ = wins::restore_silent(h, Some(h) == p.focus, target, insets, restore_max);
                self.stage_last_restore.insert(h, now);
                self.stage_pending_tuck.retain(|&(x, _)| x != h);
                self.stage_pending_restore.retain(|&(x, _)| x != h);
                self.stage_pending_restore.push((h, until));
                self.stage_snapshots.remove(&h);
            }
        }
        self.stage_in_flight.clear();
    }

    /// Execute a stage switch/merge/split with zero Windows bottom-taskbar zoom and full-monitor GPU 3D sideways flight!
    fn stage_animate_and_execute(&mut self, fx: smooth_core::stage::StageActions, mon_hint: Option<isize>, from_card: Option<(Rect, f32, f32)>) {
        if self.stage_launch.is_some() || self.stage_anim.is_some() || self.stage_wait.is_some() {
            self.stage_interrupt_pending(&fx.tuck, mon_hint);
        }
        if fx.is_empty() {
            self.stage_switch_over();
            self.stage_sync_strips();
            return;
        }
        self.stage_still_end();
        // Nothing comes in, but windows get another size: that happens behind a still picture.
        if fx.restore.is_empty() && !(fx.ready.is_empty() && (fx.place.is_empty() || !fx.tuck.is_empty())) {
            return self.stage_behind_still(fx);
        }
        self.stage_execute(fx, mon_hint, from_card, false);
    }

    /// Cover the screens these windows are on with a picture of what they show now. Returns the screens that are covered.
    fn stage_cover(&mut self, hwnds: &[isize]) -> Vec<isize> {
        let mut mons: Vec<isize> = self.st.wins.iter().filter(|w| hwnds.contains(&w.hwnd)).map(|w| w.monitor).collect();
        mons.sort_unstable();
        mons.dedup();
        let pal = self.st.pal;
        let screens: Vec<(util::Monitor, isize)> = self.screens.iter().filter(|s| mons.contains(&s.m.id)).map(|s| (s.m.clone(), s.show)).collect();
        let mut out = vec![];
        for (m, bar) in screens {
            let area = wins::work_area(m.id).unwrap_or_else(|| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
            let Some(px) = wins::capture_screen_rect(area, 8192) else { continue };
            let at = rect(area.x - m.x as f32, area.y - m.y as f32, area.w, area.h);
            let still = smooth_compose::TransitionFlight {
                source_hwnd: 0,
                crop: None,
                snapshot: Some(Bitmap::new(px.w, px.h, px.bgra)),
                is_outgoing: false,
                pivot_x: 0.5,
                persp_d: 100_000.0,
                from_rect: at,
                to_rect: at,
                from_tilt_y: 0.0,
                to_tilt_y: 0.0,
                from_tilt_x: 0.0,
                to_tilt_x: 0.0,
                radius: 0.0,
                from_opacity: 1.0,
                to_opacity: 1.0,
                pal,
                icons: vec![],
            };
            if self.stage_host.prepare_transition(&self.gfx, &m, self.st.stage_side(m.id), bar, &[still]) {
                out.push(m.id);
            }
        }
        if !out.is_empty() {
            wins::flush_dwm();
        }
        out
    }
    /// If `h` was parked off-screen by StageFlow's `live_previews` mode, bring it back on-screen before activating.
    pub fn restore_stage_offscreen(&mut self, h: isize) {
        if let Some((_, rect, max)) = self.stage_offscreen.remove(&h) {
            let geom = self.stage_mgr.remembered_geometry(h);
            let target = geom.filter(|g| !g.maximized).map(|g| g.rect).or((!max).then_some(rect));
            let insets = geom.map(|g| g.insets);
            let restore_max = geom.is_some_and(|g| g.maximized) || max;
            let _ = wins::restore_silent(h, true, target, insets, restore_max);
            self.stage_snapshots.remove(&h);
        }
    }

    fn stage_behind_still(&mut self, mut fx: smooth_core::stage::StageActions) {
        let behind = self.stage_games_open();
        self.stage_behind = (!behind.is_empty()).then(|| (Instant::now() + Duration::from_millis(1800), behind));
        let sized: Vec<(isize, Rect)> = fx.ready.drain(..).chain(fx.place.drain(..)).collect();
        let front: Vec<isize> = sized.iter().map(|s| s.0).filter(|h| !fx.tuck.contains(h)).collect();
        let all: Vec<isize> = sized.iter().map(|s| s.0).chain(fx.tuck.iter().copied()).collect();
        let screens = self.stage_cover(&all);
        wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);
        for &(h, r) in &sized {
            let _ = wins::place_visible_rect_async(h, r, false);
        }
        self.stage_focus_guard = Some(Instant::now() + Duration::from_millis(1400));
        self.stage_in_flight = all;
        let others: Vec<isize> = sized.iter().map(|s| s.0).filter(|h| !front.contains(h)).collect();
        let drawn = wins::when_drawn(&front, &others, Duration::from_millis(700));
        self.stage_still = Some(StageStill { screens, sized: sized.iter().copied().collect(), then: fx, drawn, since: Instant::now(), done: None });
        self.later(Tick::StageStill, 16);
    }
    fn stage_still_ready(&mut self) {
        self.cancel(Tick::StageStill);
        let Some(s) = &mut self.stage_still else { return };
        if s.done.is_none() && !s.drawn.load(Relaxed) && s.since.elapsed() < Duration::from_millis(900) {
            return self.later(Tick::StageStill, 16);
        }
        let Some(at) = s.done else {
            s.done = Some(Instant::now());
            let fx = std::mem::take(&mut s.then);
            if fx.is_empty() {
                self.stage_sync_strips();
            } else {
                self.stage_execute(fx, None, None, true);
                self.cancel(Tick::StageCleanup);
            }
            return self.later(Tick::StageStill, 16);
        };
        let gone = self.stage_pending_tuck.iter().all(|t| !wins::exists(t.0) || wins::is_stage_tucked(t.0));
        if at.elapsed() < Duration::from_millis(40) || !gone && at.elapsed() < Duration::from_millis(140) {
            return self.later(Tick::StageStill, 16);
        }
        let Some(s) = self.stage_still.take() else { return };
        let fade = if self.motion.panel().is_none() { 12 } else { 130 };
        for m in s.screens {
            self.stage_host.fade_out_fx(Some(m), Duration::from_millis(fade));
        }
        self.stage_in_flight.clear();
        self.later(Tick::StageCleanup, fade + 24);
    }
    /// Something else begins: do what is left at once, and take the picture away.
    fn stage_still_end(&mut self) {
        self.cancel(Tick::StageStill);
        let Some(s) = &mut self.stage_still else { return };
        let then = std::mem::take(&mut s.then);
        if s.done.is_none() && !then.is_empty() {
            self.stage_execute(then, None, None, true);
        }
        let Some(s) = self.stage_still.take() else { return };
        for m in s.screens {
            self.stage_host.finish_flights(Some(m));
        }
        self.stage_in_flight.clear();
    }

    /// `covered`: nobody sees it, so nothing has to fly, and the screen shows no window that could be photographed.
    fn stage_execute(&mut self, fx: smooth_core::stage::StageActions, mon_hint: Option<isize>, from_card: Option<(Rect, f32, f32)>, covered: bool) {
        let dur = if covered { Duration::ZERO } else { self.stage_flight_duration() };
        let now = Instant::now();
        let behind = self.stage_games_open();
        self.stage_behind = (!behind.is_empty()).then(|| (now + dur + Duration::from_millis(900), behind));
        self.stage_focus_guard = Some(now + dur + Duration::from_millis(320));
        let restore_until = now + dur + Duration::from_millis(600);
        let tuck_until = now + dur + Duration::from_millis(400);
        for &h in &fx.tuck {
            self.stage_pending_restore.retain(|&(x, _)| x != h);
            self.stage_pending_tuck.retain(|&(x, _)| x != h);
            self.stage_pending_tuck.push((h, tuck_until));
        }
        for &h in &fx.restore {
            self.stage_pending_tuck.retain(|&(x, _)| x != h);
            self.stage_pending_restore.retain(|&(x, _)| x != h);
            self.stage_pending_restore.push((h, restore_until));
        }
        wins::sync_stage_transitions(&self.stage_mgr.managed_hwnds(), true);

        let target_mon = mon_hint.or_else(|| fx.restore.first().or(fx.tuck.first()).and_then(|&h| self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.monitor)));

        // Capture exact visible geometry, DWM border insets, maximized state & an immutable frozen snapshot
        // BEFORE tucking outgoing windows so they later restore to the exact pixel with ZERO blink!
        // Check per-window higher-Z occlusion against `self.st.wins` and gate strip overlap on `strip_visible`
        // so hidden `Auto`/`EdgeOnly` strips never block left-half split-screen snapshots.
        let strip_band = target_mon.and_then(|mid| self.screens.iter().find(|s| s.m.id == mid)).map(|s| {
            let sw = smooth_core::stage::strip_width(s.m.w as f32, s.m.h as f32, s.scale);
            match self.st.stage_side(s.m.id) {
                smooth_core::config::StageSide::Left => rect(s.m.x as f32, s.m.y as f32, sw, s.m.h as f32),
                smooth_core::config::StageSide::Right => rect((s.m.x + s.m.w) as f32 - sw, s.m.y as f32, sw, s.m.h as f32),
            }
        });
        let strip_visible = target_mon.is_some_and(|mid| self.stage_strip_visible.contains(&mid));
        let strip_visible_band = strip_visible.then_some(strip_band).flatten();
        let work_areas = self.stage_work_areas();
        let wins_front_to_back: Vec<(isize, Rect)> = self
            .st
            .wins
            .iter()
            .filter(|w| !w.minimized && w.hwnd != self.st.desk && !self.stage_host.is_own_window(w.hwnd))
            .filter_map(|w| wins::frame_info(w.hwnd).filter(|(r, _)| r.w >= 40.0 && r.h >= 40.0 && r.x > -16000.0 && r.y > -16000.0).map(|(r, _)| (w.hwnd, r)))
            .collect();
        // Collect visible always-on-top windows so we never bake a floating PiP/topmost tool into a tucked snapshot!
        let topmost_rects: Vec<(isize, Rect)> = self
            .st
            .wins
            .iter()
            .filter(|w| !w.minimized && w.hwnd != self.st.desk && !self.stage_host.is_own_window(w.hwnd) && wins::is_topmost(w.hwnd))
            .filter_map(|w| wins::frame_info(w.hwnd).map(|(r, _)| (w.hwnd, r)))
            .collect();
        for &h in &fx.tuck {
            // CRITICAL: On rapid back-and-forth clicks, a window whose previous restore was cancelled mid-flight
            // is STILL `IsIconic(h)` — NEVER overwrite its remembered geometry with `(-32000, -32000)` or BitBlt it!
            if wins::is_stage_tucked(h) {
                continue;
            }
            let asked = self.stage_still.as_ref().filter(|_| covered).and_then(|s| s.sized.get(&h)).map(|r| (*r, false));
            if let Some((vis_r, maximized)) = asked.or_else(|| wins::frame_info(h)) {
                if vis_r.w < 40.0 || vis_r.h < 40.0 || vis_r.x < -16000.0 || vis_r.y < -16000.0 {
                    continue;
                }
                let insets = wins::visible_source_insets(h).unwrap_or((7, 0, 7, 7));
                self.stage_mgr.remember_geometry(h, vis_r, insets, maximized);
                if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) {
                    let app_id = self.st.owner.get(&h).cloned().unwrap_or_else(|| w.exe.clone());
                    if let Some((work, _)) = work_areas.get(&w.monitor) {
                        self.stage_mgr.remember_stage_size(h, &app_id, *work, vis_r, maximized);
                    }
                }
                let recently_restored = self.stage_last_restore.get(&h).is_some_and(|t| t.elapsed() < Duration::from_millis(160));
                let unobstructed = smooth_core::stage::is_window_unobstructed_for_snapshot(h, vis_r, &wins_front_to_back, strip_visible_band, &topmost_rects);
                if covered {
                    self.stage_snapshots.remove(&h);
                } else if unobstructed && !recently_restored {
                    if let Some(px) = wins::capture_screen_rect(vis_r, 1600) {
                        self.stage_snapshots.insert(h, Bitmap::new(px.w, px.h, px.bgra));
                    }
                } else if !recently_restored {
                    self.stage_snapshots.remove(&h);
                }
            }
        }

        let mut flights: Vec<smooth_compose::TransitionFlight> = Vec::new();
        let mut animated_mon: Option<(util::Monitor, isize)> = None;
        let mut unfrozen_land: Vec<(isize, Rect)> = Vec::new();

        if !dur.is_zero() {
            if let Some(s) = target_mon.and_then(|mid| self.screens.iter().find(|s| s.m.id == mid)) {
                let m = s.m.clone();
                let bar_hwnd = s.show;
                let work = wins::work_area(m.id).unwrap_or_else(|| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
                let cfg = self.stage_config();
                let layouts = self.stage_strip_layouts(s);
                let top_card = layouts.first().copied();
                let side = cfg.side_on(m.id);
                let default_tilt_y = match side {
                    smooth_core::config::StageSide::Left => 18.0,
                    smooth_core::config::StageSide::Right => -18.0,
                };
                let sw = smooth_core::stage::strip_width(m.w as f32, m.h as f32, s.scale);
                let fallback_card_r = rect(
                    match side {
                        smooth_core::config::StageSide::Left => 28.0 * s.scale,
                        smooth_core::config::StageSide::Right => (m.w as f32) - sw + 14.0 * s.scale,
                    },
                    (m.h as f32) * 0.25,
                    (sw - 28.0 * s.scale).max(160.0),
                    136.0 * s.scale,
                );
                let pal = self.st.pal;
                let radius = (12.0 * self.st.cfg.look.corners * s.scale).clamp(8.0, 16.0);
                let to_local = |r: Rect| rect(r.x - m.x as f32, r.y - m.y as f32, r.w, r.h);

                // Direct slot-for-slot swap: when switching with a clicked card (`from_card`),
                // outgoing windows fly directly INTO that exact vacated slot!
                // When tucking via desktop reveal, glide all the way to the exact 28px bezel-peek offset & 0.72 opacity
                // so the window never freezes in mid-air over desktop icons before disappearing!
                let revealed_now = self.stage_mgr.is_desktop_revealed(m.id);
                let peek_shift = if revealed_now {
                    let poses: Vec<(Rect, f32)> = layouts.iter().map(|c| (c.rect, c.tilt_y_deg)).collect();
                    smooth_compose::stage3d::strip_peek_offset(m.w as f32, s.scale, side == smooth_core::config::StageSide::Right, &poses)
                } else {
                    0.0
                };
                let (out_base, out_ty, out_tx) = from_card.unwrap_or_else(|| top_card.map_or((fallback_card_r, default_tilt_y, 0.0), |c| (c.rect, c.tilt_y_deg, c.tilt_x_deg)));
                let out_slot = (rect(out_base.x + peek_shift, out_base.y, out_base.w, out_base.h), out_ty, out_tx);
                let out_to_opacity = if revealed_now { 0.72 } else { 0.96 };
                let strip_pivot = match side {
                    smooth_core::config::StageSide::Left => 0.0,
                    smooth_core::config::StageSide::Right => 1.0,
                };
                let strip_persp = 920.0 * s.scale.max(1.0);

                // Outgoing windows: fly sideways from real screen rect (0°) -> target strip card slot (±18°)!
                // Match `stage3d.rs` layer ordering: take the last 3 windows back-to-front so frontmost lands on top layer!
                let out_tucks: Vec<isize> = fx.tuck.iter().copied().filter(|&h| !wins::is_iconic(h) && !self.st.wins.iter().find(|w| w.hwnd == h).is_some_and(|w| w.monitor != m.id)).collect();
                let show_tucks: Vec<isize> = out_tucks.iter().rev().take(3).rev().copied().collect();
                let out_layers = smooth_core::stage::stacked_layer_rects(out_slot.0, show_tucks.len(), s.scale);
                for (li, &h) in show_tucks.iter().enumerate() {
                    let Some((vis_r, _)) = wins::frame_info(h) else { continue };
                    if vis_r.w < 40.0 || vis_r.h < 40.0 || vis_r.x < -16000.0 || vis_r.y < -16000.0 {
                        continue;
                    }
                    let (_, dst_ty, dst_tx) = out_slot;
                    let dst_r = out_layers.get(li).copied().unwrap_or(out_slot.0);
                    let crop = wins::visible_source_insets(h);
                    // Lightweight blur only on compact thumbnails so 1440p/4K cross-screen transitions never stall the UI thread.
                    let outgoing_snap = self.stage_snapshots.get(&h).map(|b| {
                        if !self.motion.reduced && !dur.is_zero() && (b.w as u64) * (b.h as u64) <= 640 * 480 {
                            let mut pix = os::image::Pixels { w: b.w, h: b.h, bgra: b.bgra.clone() };
                            pix.blur(1);
                            Bitmap::new(pix.w, pix.h, pix.bgra)
                        } else {
                            b.clone()
                        }
                    });
                    flights.push(smooth_compose::TransitionFlight {
                        source_hwnd: h,
                        crop,
                        snapshot: outgoing_snap,
                        is_outgoing: true,
                        pivot_x: strip_pivot,
                        persp_d: strip_persp,
                        from_rect: to_local(vis_r),
                        to_rect: dst_r,
                        from_tilt_y: 0.0,
                        to_tilt_y: dst_ty,
                        from_tilt_x: 0.0,
                        to_tilt_x: dst_tx,
                        radius,
                        from_opacity: 1.0,
                        to_opacity: out_to_opacity,
                        pal,
                        icons: self.stage_icon_for(h).into_iter().collect(),
                    });
                }

                // Incoming windows on this monitor: swing sideways from clicked strip card (±18°) -> exact cached screen rect (0°)!
                let (src_r, src_ty, src_tx) = from_card.unwrap_or_else(|| top_card.map_or((fallback_card_r, default_tilt_y, 0.0), |c| (c.rect, c.tilt_y_deg, c.tilt_x_deg)));
                let in_from_opacity = if src_r.x < -8.0 || src_r.right() > m.w as f32 + 8.0 { 0.72 } else { 0.96 };
                let in_restores: Vec<isize> = fx
                    .restore
                    .iter()
                    .copied()
                    .filter(|&h| {
                        self.stage_mgr.group_of(h).and_then(|gid| self.stage_mgr.group(gid)).map(|g| g.monitor) == Some(m.id)
                            || self.st.wins.iter().find(|w| w.hwnd == h).is_some_and(|w| w.monitor == m.id)
                    })
                    .collect();
                let in_from_rects = restore_flight_from_rects(src_r, in_restores.len(), s.scale);
                for (i, &h) in in_restores.iter().enumerate() {
                    let from_rect = in_from_rects.get(i).copied().unwrap_or(src_r);
                    let cached = self.stage_mgr.remembered_geometry(h);
                    let dst_screen = fx.place.iter().find(|(ph, _)| *ph == h).map(|(_, r)| *r).or_else(|| cached.map(|g| g.rect)).unwrap_or_else(|| wins::target_restore_rect(h, work).0);
                    let crop = cached.map(|g| g.insets).or(Some((7, 0, 7, 7)));
                    let snap = self.stage_snapshots.get(&h).cloned();
                    if snap.is_none() {
                        unfrozen_land.push((h, dst_screen));
                    }
                    flights.push(smooth_compose::TransitionFlight {
                        source_hwnd: h,
                        crop,
                        snapshot: snap,
                        is_outgoing: false,
                        pivot_x: strip_pivot,
                        persp_d: strip_persp,
                        from_rect,
                        to_rect: to_local(dst_screen),
                        from_tilt_y: src_ty,
                        to_tilt_y: 0.0,
                        from_tilt_x: src_tx,
                        to_tilt_x: 0.0,
                        radius,
                        from_opacity: in_from_opacity,
                        to_opacity: 1.0,
                        pal,
                        icons: self.stage_icon_for(h).into_iter().collect(),
                    });
                }
                if !flights.is_empty() {
                    animated_mon = Some((m, bar_hwnd));
                }
            }
        }

        // Track in-flight HWNDs (including active windows being framed) so asynchronous `EVENT_SYSTEM_FOREGROUND` echoes don't bounce.
        let mut in_flight: Vec<isize> = Vec::new();
        in_flight.extend(&fx.tuck);
        in_flight.extend(&fx.restore);
        for &(h, _) in &fx.place {
            if !in_flight.contains(&h) {
                in_flight.push(h);
            }
        }
        if let Some(f) = fx.focus {
            in_flight.push(f);
        }
        self.stage_in_flight = in_flight;

        // Rehome minimized windows moved directly from one monitor's strip onto another monitor's strip
        // (updates Windows' `rcNormalPosition` without un-minimizing so `Lister::list()` keeps them on the new screen!).
        for &(h, r) in &fx.rehome {
            let insets = self.stage_mgr.remembered_geometry(h).map(|g| g.insets);
            if wins::set_minimized_placement(h, r, insets) {
                if let Some(mon) = target_mon {
                    if let Some(w) = self.st.wins.iter_mut().find(|w| w.hwnd == h) {
                        w.monitor = mon;
                    }
                }
            }
        }

        // Place already-visible active windows right away (instead of deferring 280 ms until `stage_finish_pending`)
        // so enabling StageFlow frames the active window immediately without a delayed flash or jump!
        // Keep target geometry (explicit or non-maximized remembered geometry) in `fx_place` for restored
        // windows so `stage_wait_ready` verifies split-screen alignment asynchronously before crossfading.
        let mut remaining_place = Vec::with_capacity(fx.place.len().max(fx.restore.len()));
        for (h, r) in fx.place {
            if fx.restore.contains(&h) {
                remaining_place.push((h, r));
            } else {
                let _ = wins::place_visible_rect_async(h, r, false);
            }
        }
        for &h in &fx.restore {
            if !remaining_place.iter().any(|(ph, _)| *ph == h) {
                if let Some(g) = self.stage_mgr.remembered_geometry(h).filter(|g| !g.maximized) {
                    remaining_place.push((h, g.rect));
                }
            }
        }
        let fx_place = remaining_place;

        // Phase 1: Commit Frame 0 on `fx_hwnd`.
        // - For switches/restores (`!fx.restore.is_empty()`), sync the strip IMMEDIATELY before `flush_dwm()` so
        //   the returning miniature vanishes in the exact same DWM vblank that its Frame 0 appears on `fx_hwnd`!
        // - For desktop-reveal tucks (`fx.restore.is_empty()`), defer the strip bezel-peek slide until `StageLaunch`
        //   so the existing strip cards and the active window glide to the bezel peek on the exact same vblank!
        let anim_started = animated_mon.as_ref().is_some_and(|(m, bar)| self.stage_host.prepare_transition(&self.gfx, m, self.st.stage_side(m.id), *bar, &flights));
        if anim_started {
            // Only suppress groups whose windows ACTUALLY have an active outgoing flight visual on `m`.
            self.stage_flying_out = flights.iter().map(|f| f.source_hwnd).filter(|h| fx.tuck.contains(h)).collect();
            if !fx.restore.is_empty() {
                self.stage_sync_strips();
            }
            if !fx.tuck.is_empty() {
                wins::flush_dwm();
            }
        }

        // Tuck outgoing windows silently (`DWMWA_TRANSITIONS_FORCEDISABLED` already TRUE -> zero bottom zoom!).
        // When optional `live_previews` is on, park un-minimized off-screen so DWM keeps animating thumbnails live.
        let live_previews = self.st.cfg.bar.stage.live_previews;
        let mut waiting_tucks = Vec::new();
        for &h in &fx.tuck {
            let ok = if live_previews {
                if !self.stage_offscreen.contains_key(&h) {
                    let mon = self.st.wins.iter().find(|w| w.hwnd == h).map_or(0, |w| w.monitor);
                    if let Some((vis_r, max)) = wins::frame_info(h).filter(|(r, _)| r.x > -16000.0 && r.y > -16000.0 && r.w >= 40.0) {
                        self.stage_offscreen.insert(h, (mon, vis_r, max));
                    } else if let Some(g) = self.stage_mgr.remembered_geometry(h) {
                        self.stage_offscreen.insert(h, (mon, g.rect, g.maximized));
                    }
                }
                wins::park_offscreen_silent(h)
            } else {
                wins::tuck_silent(h)
            };
            if !ok {
                // UIPI refused elevated window -> remove from Stage Manager so no phantom strip card appears.
                self.stage_offscreen.remove(&h);
                self.stage_mgr.mark_unmanaged(h);
                self.stage_snapshots.remove(&h);
            } else if wins::exists(h) && !wins::is_stage_tucked(h) {
                waiting_tucks.push(h);
            }
        }

        if anim_started {
            if let Some((m, _)) = animated_mon {
                let sync_strip_on_launch = fx.restore.is_empty();
                self.stage_anim = Some(PendingStageTransition { monitor: m.id, restore: fx.restore, focus: fx.focus, place: fx_place, unfrozen_land, prev_active_hint: fx.tuck.last().copied() });
                let ms = dur.as_millis() as u64;
                if !waiting_tucks.is_empty() {
                    // Hold exact 1:1 Frame 0 over outgoing windows until `ShowWindowAsync(SW_SHOWMINNOACTIVE)` actually
                    // hides them (typically 8–24 ms, capped at 64 ms) so real windows NEVER stay frozen in center stage!
                    self.stage_launch = Some(PendingStageLaunch { monitor: m.id, dur, tucks: waiting_tucks, started: Instant::now(), sync_strip_on_launch });
                    self.later(Tick::StageLaunch, 8);
                    self.later(Tick::StageCleanup, ms + 440);
                } else {
                    if sync_strip_on_launch {
                        self.stage_sync_strips();
                    }
                    self.stage_host.launch_transition(m.id, dur);
                    self.later(Tick::StageFinish, ms);
                    self.later(Tick::StageCleanup, ms + 360);
                }
                return;
            }
        }

        // Instant path (`Reduce motion` or no animation needed): restore/place immediately with zero bottom zoom.
        // Restore siblings first and `fx.focus` LAST so the focused window always lands on top in z-order!
        let mut ordered_restore: Vec<isize> = fx.restore.iter().copied().filter(|&h| Some(h) != fx.focus).collect();
        if let Some(f) = fx.focus {
            if fx.restore.contains(&f) {
                ordered_restore.push(f);
            }
        }
        for h in ordered_restore {
            let off_saved = self.stage_offscreen.remove(&h);
            let geom = self.stage_mgr.remembered_geometry(h);
            let explicit = fx_place.iter().find(|(ph, _)| *ph == h).map(|(_, r)| *r);
            let target = explicit.or_else(|| geom.filter(|g| !g.maximized).map(|g| g.rect)).or_else(|| off_saved.filter(|(_, _, m)| !m).map(|(_, r, _)| r));
            let insets = geom.map(|g| g.insets);
            let restore_max = explicit.is_none() && (geom.is_some_and(|g| g.maximized) || (geom.is_none() && off_saved.is_some_and(|(_, _, m)| m)));
            let _ = wins::restore_silent(h, Some(h) == fx.focus, target, insets, restore_max);
            self.stage_snapshots.remove(&h);
        }
        if let Some(f) = fx.focus {
            if !fx.restore.contains(&f) {
                wins::activate(f);
            }
        }
        self.later(Tick::StageCleanup, 120);
        self.stage_sync_strips();
    }

    /// Is a window in front that does not belong to the stage of this monitor: a game, a fullscreen app or a floating one?
    pub fn stage_outside_in_front(&self, monitor: isize) -> bool {
        let h = wins::root_owner(wins::foreground());
        h != self.st.desk && self.st.wins.iter().any(|w| w.hwnd == h) && self.stage_mgr.active_group(monitor).is_some_and(|g| !g.windows.contains(&h))
    }
    /// The games and fullscreen windows that are open now.
    fn stage_games_open(&self) -> Vec<isize> {
        self.st
            .wins
            .iter()
            .filter(|w| !w.minimized && w.hwnd != self.st.desk)
            .filter(|w| {
                let full = wins::fullscreen(w.hwnd).is_some();
                full || self.plays(w.hwnd, full).2
            })
            .map(|w| w.hwnd)
            .collect()
    }
    /// Is this a game that only shows because a switch has just put away the window in front of it?
    fn stage_passes_over(&self, h: isize) -> bool {
        h != 0 && self.stage_behind.as_ref().is_some_and(|(until, v)| Instant::now() < *until && v.contains(&h))
    }
    /// The switch is done: from now on a game in front is being played.
    fn stage_switch_over(&mut self) {
        if self.stage_behind.take().is_some() {
            self.after(Tick::Look, 60);
        }
    }

    /// True if an in-flight StageFlow transition on `mon` must abort: a game or fullscreen app that was not there when it
    /// began came to the front, or the Virtual Desktop changed.
    fn stage_transition_blocked(&self, mon: isize) -> bool {
        if self.game {
            return true;
        }
        if wins::current_desktop_id() != self.stage_mgr.current_desktop() {
            return true;
        }
        let fg = wins::root_owner(wins::foreground());
        if fg != 0 && !self.stage_passes_over(fg) && !self.stage_host.is_own_window(fg) && !self.screens.iter().any(|s| s.input == fg) {
            let fg_full = wins::fullscreen(fg);
            if fg_full == Some(mon) || (self.st.cfg.games.step_aside && self.plays(fg, fg_full.is_some()).2) {
                return true;
            }
        }
        false
    }

    /// Phase 2 launcher: waits non-blockingly behind Frame 0 until outgoing windows actually become iconic
    /// (typically 1–2 frames, capped at 64 ms), then launches the GPU 3D flight + synchronized strip pose!
    fn stage_launch_ready(&mut self) {
        self.cancel(Tick::StageLaunch);
        let Some(l) = self.stage_launch.take() else { return };
        if self.stage_transition_blocked(l.monitor) {
            self.stage_abort_pending();
            self.after(Tick::Windows, 0);
            return;
        }
        let all_tucked = l.tucks.iter().all(|&h| !wins::exists(h) || wins::is_stage_tucked(h));
        if !all_tucked && l.started.elapsed() < Duration::from_millis(64) {
            self.stage_launch = Some(l);
            self.later(Tick::StageLaunch, 8);
            return;
        }
        if l.sync_strip_on_launch {
            self.stage_sync_strips();
        }
        self.stage_host.launch_transition(l.monitor, l.dur);
        let ms = l.dur.as_millis() as u64;
        self.later(Tick::StageFinish, ms);
        self.later(Tick::StageCleanup, ms + 360);
    }

    /// Fires at the exact end of the GPU 3D flight:
    /// 1. Hands off outgoing flights -> real 3D strip cards IMMEDIATELY (0 ms linger!).
    /// 2. Restores real incoming windows asynchronously behind SOLID `fx_hwnd`, and waits via
    ///    `Tick::StageWaitReady` until Chromium/Electron/Win32 finishes presenting before dissolving `fx_hwnd`!
    fn stage_finish_pending(&mut self) {
        self.cancel(Tick::StageLaunch);
        self.cancel(Tick::StageFinish);
        self.stage_launch = None;
        let Some(p) = self.stage_anim.take() else { return };
        if self.stage_transition_blocked(p.monitor) {
            self.stage_abort_pending();
            self.after(Tick::Windows, 0);
            return;
        }
        self.stage_just_landed = std::mem::take(&mut self.stage_flying_out);

        // STEP 1 (ZERO DELAY): Hand off landed outgoing flights straight to the real 3D strip cards FIRST
        // so outgoing cards NEVER linger on top of the strip while incoming windows wake up!
        self.stage_sync_strips();
        self.stage_just_landed.clear();
        self.stage_host.finish_outgoing_flights(Some(p.monitor));

        for &(h, r) in &p.place {
            if !p.restore.contains(&h) {
                let _ = wins::place_visible_rect_async(h, r, false);
            }
        }
        if p.restore.is_empty() {
            if let Some(f) = p.focus {
                wins::activate(f);
            }
            self.stage_focus_guard = Some(Instant::now() + Duration::from_millis(220));
            self.stage_cleanup_fx();
            return;
        }

        // STEP 2: For any pre-minimized incoming window that had no cached snapshot yet, capture its landed
        // frame right off `fx_hwnd` BEFORE `restore_silent` runs so DWM invalidation can NEVER flash!
        if !p.unfrozen_land.is_empty() {
            let mut captures = Vec::new();
            for &(h, r) in &p.unfrozen_land {
                if let Some(px) = wins::capture_screen_rect(r, 1600) {
                    captures.push((h, Bitmap::new(px.w, px.h, px.bgra)));
                }
            }
            if !captures.is_empty() {
                self.stage_host.freeze_transition_flights(p.monitor, &captures);
                wins::flush_dwm();
            }
        }

        // STEP 3: Restore non-focus windows first and `p.focus` LAST using non-blocking `restore_silent`.
        let mut ordered_restore: Vec<isize> = p.restore.iter().copied().filter(|&h| Some(h) != p.focus).collect();
        if let Some(f) = p.focus {
            if p.restore.contains(&f) {
                ordered_restore.push(f);
            }
        }
        let now = Instant::now();
        let restore_until = now + Duration::from_millis(450);
        for h in ordered_restore {
            let off_saved = self.stage_offscreen.remove(&h);
            let geom = self.stage_mgr.remembered_geometry(h);
            let explicit = p.place.iter().find(|(ph, _)| *ph == h).map(|(_, r)| *r);
            let target = explicit.or_else(|| geom.filter(|g| !g.maximized).map(|g| g.rect)).or_else(|| off_saved.filter(|(_, _, m)| !m).map(|(_, r, _)| r));
            let insets = geom.map(|g| g.insets);
            let restore_max = explicit.is_none() && (geom.is_some_and(|g| g.maximized) || (geom.is_none() && off_saved.is_some_and(|(_, _, m)| m)));
            let _ = wins::restore_silent(h, Some(h) == p.focus, target, insets, restore_max);
            self.stage_pending_tuck.retain(|&(x, _)| x != h);
            self.stage_pending_restore.retain(|&(x, _)| x != h);
            self.stage_pending_restore.push((h, restore_until));
            self.stage_snapshots.remove(&h);
        }
        if let Some(f) = p.focus {
            if !p.restore.contains(&f) {
                wins::activate(f);
            }
        }
        self.stage_focus_guard = Some(now + Duration::from_millis(260));
        // Hold ONLY the incoming window's frozen handover shield briefly until it presents!
        let drawn = wins::when_drawn(&p.restore, &[], Duration::from_millis(560));
        self.stage_wait = Some(PendingStageWait { monitor: p.monitor, hwnds: p.restore, places: p.place, focus: p.focus, since: now, fading: false, drawn });
        self.later(Tick::StageWaitReady, 16);
        self.later(Tick::StageCleanup, 760);
    }

    /// Zero-blink readiness gate: keeps immutable frozen `fx_hwnd` solid over center stage until all restored
    /// windows report `!IsIconic && IsWindowVisible` PLUS 65 ms compositor paint grace (Chromium/Electron),
    /// nudges any cross-monitor DPI drift once behind the shield, then smoothly crossfades `fx_hwnd` (`45 ms`)!
    fn stage_wait_ready(&mut self) {
        self.cancel(Tick::StageWaitReady);
        let Some(mut w) = self.stage_wait.take() else { return };
        if self.stage_transition_blocked(w.monitor) {
            self.stage_abort_pending();
            self.after(Tick::Windows, 0);
            return;
        }
        if w.fading {
            self.stage_cleanup_fx();
            return;
        }
        let elapsed = w.since.elapsed();
        let all_ready = w.hwnds.iter().all(|&h| wins::is_window_presented(h));
        if all_ready {
            if !w.places.is_empty() {
                // If an explicit stage/cross-monitor/remembered rect drifted due to per-monitor DPI scaling on restore,
                // align it ONCE asynchronously while `fx_hwnd` is still covering it!
                for (h, target) in w.places.drain(..) {
                    if let Some((cur, max)) = wins::frame_info(h) {
                        let drift = (cur.x - target.x).abs().max((cur.y - target.y).abs()).max((cur.w - target.w).abs()).max((cur.h - target.h).abs());
                        if max || drift > 4.0 {
                            let _ = wins::place_visible_rect_async(h, target, false);
                        }
                    }
                }
            }
            if let Some(f) = w.focus {
                let fg = wins::foreground();
                // Only re-assert focus if nothing else (besides Smoove/Desktop) took foreground intentionally.
                let fg_is_ours_or_none = fg == 0 || self.stage_host.is_own_window(fg) || self.screens.iter().any(|s| s.input == fg);
                if fg != f && fg_is_ours_or_none && wins::exists(f) && !wins::is_iconic(f) {
                    wins::front(f);
                }
                if w.hwnds.len() > 1 && wins::exists(f) && !wins::is_iconic(f) {
                    let live: Vec<isize> = w.hwnds.iter().copied().filter(|&h| wins::exists(h) && !wins::is_iconic(h)).collect();
                    for (sibling, above) in smooth_core::stage::stack_behind_pairs(&live, f) {
                        wins::stack_behind(sibling, above);
                    }
                }
            }
        }
        let timed_out = elapsed >= Duration::from_millis(600);
        if (!all_ready || !w.drawn.load(Relaxed)) && !timed_out {
            self.stage_wait = Some(w);
            self.later(Tick::StageWaitReady, 16);
            return;
        }
        if let Some(f) = w.focus.take() {
            let fg = wins::foreground();
            let fg_is_ours_or_none = fg == 0 || self.stage_host.is_own_window(fg) || self.screens.iter().any(|s| s.input == fg);
            if fg != f && fg_is_ours_or_none && wins::exists(f) && !wins::is_iconic(f) {
                wins::front(f);
            }
            if !all_ready && w.hwnds.len() > 1 && wins::exists(f) && !wins::is_iconic(f) {
                let live: Vec<isize> = w.hwnds.iter().copied().filter(|&h| wins::exists(h) && !wins::is_iconic(h)).collect();
                for (sibling, above) in smooth_core::stage::stack_behind_pairs(&live, f) {
                    wins::stack_behind(sibling, above);
                }
            }
        }
        let fade_ms = if self.motion.panel().is_none() { 12 } else { 45 };
        if fade_ms > 16 {
            self.stage_host.fade_out_fx(Some(w.monitor), Duration::from_millis(fade_ms));
        }
        w.fading = true;
        self.stage_wait = Some(w);
        self.later(Tick::StageCleanup, fade_ms + 16);
    }

    /// Abort any in-flight Stage Manager transition WITHOUT restoring or activating desktop windows
    /// (used when entering a game or switching Virtual Desktops so Smoove never steals focus!).
    pub(crate) fn stage_abort_pending(&mut self) {
        if let Some(s) = &mut self.stage_still {
            // A game or another desktop is in front now: nothing may take the focus.
            s.then.focus = None;
        }
        self.stage_still_end();
        self.cancel(Tick::StageLaunch);
        self.cancel(Tick::StageFinish);
        self.cancel(Tick::StageWaitReady);
        self.cancel(Tick::StageCleanup);
        self.stage_launch = None;
        if let Some(p) = self.stage_anim.take() {
            // Re-track un-restored windows in `tucked_by_us` and revert `active[monitor]` so nothing is orphaned minimized!
            self.stage_mgr.revert_aborted_restore(p.monitor, &p.restore, p.prev_active_hint);
        }
        self.stage_wait = None;
        self.stage_dragging = None;
        self.stage_hover = None;
        self.stage_flying_out.clear();
        self.stage_in_flight.clear();
        self.stage_pending_restore.clear();
        self.stage_pending_tuck.clear();
        self.stage_host.cancel_drag_capture();
        self.stage_host.finish_fx(None);
        self.stage_switch_over();
    }

    /// Clear landed flight visuals and `SW_HIDE` `fx_hwnd` (only if no card drag or drop zone is active!)
    /// so DirectFlip/MPO/VRR are 100% restored at rest without interrupting a newly started card drag.
    fn stage_cleanup_fx(&mut self) {
        self.cancel(Tick::StageLaunch);
        self.cancel(Tick::StageCleanup);
        self.cancel(Tick::StageWaitReady);
        self.stage_launch = None;
        if self.stage_anim.is_some() {
            // Let `stage_finish_pending` own the handover shield and arm `StageWaitReady` / `StageCleanup`.
            self.stage_finish_pending();
            return;
        }
        self.stage_wait = None;
        self.stage_flying_out.clear();
        self.stage_host.finish_flights(None);
        self.stage_in_flight.clear();
        self.stage_focus_guard = Some(Instant::now() + Duration::from_millis(180));
        self.stage_switch_over();
        if !self.st.cfg.bar.stage.enabled && self.stage_still.is_none() {
            self.stage_host.hide_all();
        }
    }

    pub fn stage_merge(&mut self, monitor: isize, group_id: u64) {
        if !self.st.cfg.bar.stage.enabled {
            return;
        }
        let from_card = self.stage_card_pose(monitor, group_id);
        let snap = self.stage_snapshot();
        let work = self.stage_work_areas();
        let cfg = self.stage_config();
        let fx = self.stage_mgr.merge_into_active(monitor, group_id, &snap, &cfg, &work);
        self.stage_animate_and_execute(fx, Some(monitor), from_card);
    }

    pub fn stage_park(&mut self, hwnd: isize) {
        if !self.st.cfg.bar.stage.enabled || self.game {
            return;
        }
        let full = wins::fullscreen(hwnd).is_some();
        if full || self.plays(hwnd, full).2 {
            return;
        }
        let mon = self.st.wins.iter().find(|w| w.hwnd == hwnd).map(|w| w.monitor);
        let fx = self.stage_mgr.park_window(hwnd);
        self.stage_animate_and_execute(fx, mon, None);
    }

    pub fn stage_split(&mut self, hwnd: isize) {
        self.stage_park(hwnd);
    }

    pub fn stage_minimize_to_bar(&mut self, monitor: isize, group_id: u64) {
        if !self.st.cfg.bar.stage.enabled {
            return;
        }
        let fx = self.stage_mgr.minimize_to_bar(group_id);
        self.stage_animate_and_execute(fx, Some(monitor), None);
    }

    fn preferred_ollama_model(&self) -> Option<String> {
        use smooth_core::ask::Tool;
        if let Some(w) = self.st.answers_usually() {
            if w.tool == Tool::Ollama && !w.model.is_empty() {
                return Some(w.model);
            }
        }
        if let Some(m) = self.st.cfg.search.models.get(&Tool::Ollama).filter(|m| !m.is_empty()) {
            return Some(m.clone());
        }
        self.st.model_live.first().map(|m| m.name.clone()).or_else(|| self.st.models.get(&Tool::Ollama).and_then(|v| v.first()).cloned())
    }

    pub fn stage_close_group(&mut self, group_id: u64) {
        let Some(g) = self.stage_mgr.group(group_id) else { return };
        let wins = g.windows.clone();
        for h in wins {
            wins::close(h);
        }
    }

    fn stage_card_pose(&self, monitor: isize, group_id: u64) -> Option<(Rect, f32, f32)> {
        let s = self.screens.iter().find(|s| s.m.id == monitor)?;
        let c = self.stage_strip_layouts(s).into_iter().find(|c| c.group_id == group_id)?;
        Some((c.rect, c.tilt_y_deg, c.tilt_x_deg))
    }

    /// Route a taskbar / window click cleanly through StageFlow when StageFlow is active
    /// (handles both the 5 recent strip stages and any 6th+ overflow apps living on the taskbar).
    pub fn stage_activate_hwnd(&mut self, h: isize) -> bool {
        if !self.st.cfg.bar.stage.enabled || self.game || self.run.trial || self.run.hands_off {
            return false;
        }
        if self.stage_mgr.group_for_hwnd(h).is_none() {
            let snap = self.stage_snapshot();
            self.stage_mgr.sync_windows(&snap, &self.st.cfg.bar.stage.excluded, self.st.cfg.bar.stage.grouping);
        }
        let Some((mon, gid)) = self.stage_mgr.group_for_hwnd(h) else {
            return false;
        };
        if self.stage_mgr.active_group_id(mon) == Some(gid) && !self.stage_mgr.is_desktop_revealed(mon) {
            wins::activate(h);
            return true;
        }
        self.stage_switch_group_focus(mon, gid, Some(h));
        true
    }

    /// Switch to StageFlow group `group_id` on `monitor` (used by both strip clicks and StageFlow Alt+Tab!).
    pub fn stage_switch_group(&mut self, monitor: isize, group_id: u64) {
        self.stage_switch_group_focus(monitor, group_id, None);
    }

    fn stage_switch_group_focus(&mut self, monitor: isize, group_id: u64, focus_hwnd: Option<isize>) {
        if !self.st.cfg.bar.stage.enabled || self.game || self.run.trial || self.run.hands_off {
            return;
        }
        // Coalesce mad rapid duplicate clicks on the same card within 110 ms or when already active.
        if let Some((lm, lg, at)) = self.stage_last_switch {
            if lm == monitor && lg == group_id && at.elapsed() < Duration::from_millis(110) && focus_hwnd.is_none() {
                return;
            }
        }
        if self.stage_mgr.active_group_id(monitor) == Some(group_id) && !self.stage_mgr.is_desktop_revealed(monitor) && focus_hwnd.is_none() {
            // It has the stage, but a game or another window that is on no stage may be in front of it.
            if self.stage_outside_in_front(monitor) {
                if let Some(h) = self.stage_mgr.group(group_id).map(|g| g.last_active).filter(|h| *h != 0) {
                    wins::activate(h);
                }
            }
            return;
        }
        self.stage_last_switch = Some((monitor, group_id, Instant::now()));
        self.stage_hover = None;
        self.stage_reveal = None;
        self.stage_reveal_left = None;
        self.stage_dwell = None;
        self.stage_dragging = None;
        let from_card = self.stage_card_pose(monitor, group_id);
        let snap = self.stage_snapshot();
        let work = self.stage_work_areas();
        let cfg = self.stage_config();
        let fx = match focus_hwnd {
            Some(h) => self.stage_mgr.switch_to_hwnd(monitor, group_id, h, &snap, &cfg, &work),
            None => self.stage_mgr.switch_to(monitor, group_id, &snap, &cfg, &work),
        };
        self.stage_animate_and_execute(fx, Some(monitor), from_card);
    }

    fn handle_stage_ui(&mut self, ev: crate::stage::StageUiEvent) {
        if !self.st.cfg.bar.stage.enabled || self.game || self.run.trial || self.run.hands_off {
            return;
        }
        match ev {
            crate::stage::StageUiEvent::Hover { monitor, group_id } => {
                let next = group_id.map(|g| (monitor, g));
                if self.stage_hover != next {
                    self.stage_hover = next;
                    self.stage_sync_strips();
                }
            }
            crate::stage::StageUiEvent::PointerLeft { monitor } => {
                if self.stage_hover.is_some_and(|(m, _)| m == monitor) {
                    self.stage_hover = None;
                    self.stage_sync_strips();
                }
            }
            crate::stage::StageUiEvent::DragMove { monitor, group_id, px, py, ready_to_merge } => {
                if self.stage_dragging != Some((monitor, group_id)) {
                    self.stage_dragging = Some((monitor, group_id));
                    self.stage_sync_strips();
                }
                // Support dragging smoothly across monitors: render the live 3D floating card on whichever
                // monitor the pointer is currently over, clearing stale previews on the origin monitor!
                let dest_screen = self.screens.iter().find(|s| px >= s.m.x && px < s.m.x + s.m.w && py >= s.m.y && py < s.m.y + s.m.h).or_else(|| self.screens.iter().find(|s| s.m.id == monitor));
                let Some(s) = dest_screen else {
                    self.stage_dragging = None;
                    self.stage_host.finish_fx(None);
                    return;
                };
                let Some(g) = self.stage_mgr.group(group_id) else {
                    // Dragged group closed mid-drag: clean up floating card & capture immediately!
                    self.stage_dragging = None;
                    self.stage_hover = None;
                    self.stage_host.cancel_drag_capture();
                    self.stage_host.finish_fx(None);
                    self.stage_sync_strips();
                    return;
                };
                let Some(&src_h) = g.windows.last() else {
                    self.stage_dragging = None;
                    self.stage_host.finish_fx(None);
                    return;
                };
                let dest_mon = s.m.id;
                let cross_mon = dest_mon != monitor;
                // Never draw a topmost DComp drag overlay over a borderless fullscreen game or fullscreen video!
                if smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&dest_mon), self.covered.contains(&dest_mon), false) {
                    self.stage_host.clear_drag_except(0);
                    return;
                }
                let m = s.m.clone();
                let bar_hwnd = s.show;
                let aspect = self.stage_mgr.aspect_of(g).clamp(0.75, 2.0);
                let w = (240.0 * s.scale).round();
                let h = (w / aspect).clamp(110.0 * s.scale, 180.0 * s.scale).round();
                let lx = (px - m.x) as f32 - w * 0.5;
                let ly = (py - m.y) as f32 - h * 0.5;
                let side = self.st.stage_side(m.id);
                let base_tilt = match side {
                    smooth_core::config::StageSide::Left => 18.0,
                    smooth_core::config::StageSide::Right => -18.0,
                };
                let sw = smooth_core::stage::strip_width(m.w as f32, m.h as f32, s.scale);
                let dist_to_strip = match side {
                    smooth_core::config::StageSide::Left => (px - m.x) as f32,
                    smooth_core::config::StageSide::Right => (m.x + m.w - px) as f32,
                };
                let over_dest_strip = cross_mon && dist_to_strip <= sw + 24.0 * s.scale;
                let inward = if over_dest_strip {
                    0.0
                } else if cross_mon {
                    1.0
                } else {
                    match side {
                        smooth_core::config::StageSide::Left => ((px - m.x) as f32 / (320.0 * s.scale)).clamp(0.0, 1.0),
                        smooth_core::config::StageSide::Right => ((m.x + m.w - px) as f32 / (320.0 * s.scale)).clamp(0.0, 1.0),
                    }
                };
                let tilt_y = if self.motion.panel().is_none() { 0.0 } else { base_tilt * (1.0 - inward) };
                let spec = smooth_compose::DragPreviewSpec {
                    source_hwnd: src_h,
                    crop: self.stage_mgr.remembered_geometry(src_h).map(|g| g.insets),
                    rect: rect(lx, ly, w, h),
                    tilt_y_deg: tilt_y,
                    ready_to_merge: ready_to_merge || cross_mon,
                    count: g.windows.len(),
                    radius: (12.0 * self.st.cfg.look.corners * s.scale).clamp(8.0, 16.0),
                    scale: s.scale,
                    pal: self.st.pal,
                    icons: self.stage_icons_for_group(&g.windows),
                };
                self.stage_host.clear_drag_except(dest_mon);
                if over_dest_strip {
                    let pad_x = (14.0 * s.scale).round();
                    let pad_y = (64.0 * s.scale).round();
                    let zx = match side {
                        smooth_core::config::StageSide::Left => pad_x,
                        smooth_core::config::StageSide::Right => (m.w as f32) - sw - pad_x,
                    };
                    let zone = rect(zx, pad_y, sw, (m.h as f32 - pad_y * 2.0).max(160.0));
                    let rad = (14.0 * self.st.cfg.look.corners * s.scale).clamp(10.0, 18.0);
                    self.stage_host.show_drop_zone(&self.gfx, &m, side, bar_hwnd, zone, rad, &self.st.pal);
                    // Reveal destination screen's auto-hidden strip while hovering over its drop zone so
                    // the user can see the cards already parked there!
                    if self.stage_reveal != Some(dest_mon) {
                        self.stage_reveal = Some(dest_mon);
                        self.stage_reveal_left = None;
                        self.stage_sync_strips();
                    }
                } else {
                    self.stage_host.clear_drop_zone();
                }
                self.stage_host.show_drag_preview(&self.gfx, &m, side, bar_hwnd, &spec);
            }
            crate::stage::StageUiEvent::DragDrop { monitor, group_id, px, py, ready_to_merge, shift } => {
                self.stage_hover = None;
                self.stage_reveal = None;
                self.stage_reveal_left = None;
                self.stage_dwell = None;
                self.stage_dragging = None;
                self.stage_host.finish_fx(None);
                let dest = self.screens.iter().find(|s| px >= s.m.x && px < s.m.x + s.m.w && py >= s.m.y && py < s.m.y + s.m.h);
                if let Some(ds) = dest.filter(|s| s.m.id != monitor) {
                    let dest_mon = ds.m.id;
                    let dest_enabled = self.stage_enabled_on(&ds.m);
                    if !dest_enabled {
                        // Dropped onto a monitor where StageFlow is disabled: release & restore the group cleanly onto that screen!
                        if let Some(g) = self.stage_mgr.group(group_id).cloned() {
                            let work = wins::work_area(dest_mon).unwrap_or_else(|| rect(ds.m.x as f32, ds.m.y as f32, ds.m.w as f32, ds.m.h as f32));
                            for &h in &g.windows {
                                self.stage_mgr.release_window(h);
                                let geom = self.stage_mgr.remembered_geometry(h);
                                let (w, ht) = geom.map(|gm| (gm.rect.w.min(work.w - 40.0).max(420.0), gm.rect.h.min(work.h - 40.0).max(320.0))).unwrap_or((work.w * 0.72, work.h * 0.78));
                                let target = rect(work.x + (work.w - w) * 0.5, work.y + (work.h - ht) * 0.5, w, ht);
                                let _ = wins::restore_silent(h, true, Some(target), geom.map(|gm| gm.insets), false);
                            }
                            self.stage_sync_strips();
                            self.after(Tick::Windows, 60);
                        }
                        return;
                    }
                    if smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&dest_mon), self.covered.contains(&dest_mon), false) {
                        self.stage_sync_strips();
                        return;
                    }
                    let sw = smooth_core::stage::strip_width(ds.m.w as f32, ds.m.h as f32, ds.scale);
                    let dist = match self.st.stage_side(ds.m.id) {
                        smooth_core::config::StageSide::Left => (px - ds.m.x) as f32,
                        smooth_core::config::StageSide::Right => (ds.m.x + ds.m.w - px) as f32,
                    };
                    let park_only = dist <= sw + 24.0 * ds.scale;
                    if park_only {
                        // Keep destination strip briefly visible after parking so the user immediately sees
                        // the landed card even when `hide = "auto"` and another window overlaps that edge.
                        self.stage_reveal = Some(dest_mon);
                        self.stage_reveal_left = None;
                    }
                    let snap = self.stage_snapshot();
                    let work = self.stage_work_areas();
                    let cfg = self.stage_config();
                    let fx = self.stage_mgr.move_group_to_monitor(group_id, dest_mon, park_only, shift, &snap, &cfg, &work);
                    self.stage_animate_and_execute(fx, Some(dest_mon), None);
                } else if ready_to_merge {
                    self.stage_merge(monitor, group_id);
                } else {
                    self.stage_sync_strips();
                }
            }
            crate::stage::StageUiEvent::DragCancel { .. } => {
                self.stage_dragging = None;
                self.stage_hover = None;
                self.stage_host.finish_fx(None);
                self.stage_sync_strips();
            }
            crate::stage::StageUiEvent::Switch { monitor, group_id } | crate::stage::StageUiEvent::SpringSwitch { monitor, group_id } => {
                self.stage_switch_group(monitor, group_id);
            }
            crate::stage::StageUiEvent::Merge { monitor, group_id } => {
                self.stage_hover = None;
                self.stage_reveal = None;
                self.stage_reveal_left = None;
                self.stage_dwell = None;
                self.stage_dragging = None;
                self.stage_host.finish_fx(None);
                self.stage_merge(monitor, group_id);
            }
            crate::stage::StageUiEvent::Context { monitor, group_id, px, py } => {
                let (app_id, is_group) = self
                    .stage_mgr
                    .group(group_id)
                    .map(|g| {
                        let aid = g.windows.last().and_then(|h| self.st.owner.get(h)).cloned().unwrap_or_default();
                        (aid, g.windows.len() > 1)
                    })
                    .unwrap_or_default();
                if let Some(s) = self.screens.iter().find(|s| s.m.id == monitor) {
                    let (ux, uy) = s.point(px - s.m.x, py - s.m.y);
                    self.open_menu(What::Menu(Menu::StageGroup(monitor, group_id, app_id, is_group)), monitor, ux, uy);
                }
            }
        }
    }

    fn stage_monitor_occluded(&self, s: &Overlay) -> bool {
        let cfg = self.stage_config();
        if self.stage_mgr.is_desktop_revealed(s.m.id) {
            return false;
        }
        let active_rects: Vec<Rect> = self.stage_mgr.active_group(s.m.id).map(|g| g.windows.iter().filter_map(|&h| wins::frame_info(h).map(|(r, _)| r)).collect()).unwrap_or_default();
        let mon_r = rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32);
        let sw = smooth_core::stage::strip_width(s.m.w as f32, s.m.h as f32, s.scale);
        smooth_core::stage::strip_occluded(cfg.hide, cfg.side_on(s.m.id), mon_r, sw, &active_rects)
    }

    fn stage_needs_edge_watch(&self) -> bool {
        if !self.st.cfg.bar.stage.enabled || self.game || self.run.trial || self.run.hands_off {
            return false;
        }
        if self.stage_reveal.is_some() {
            return true;
        }
        // Respect BOTH game monitors (`played`) AND fullscreen monitors (`covered`) AND revealed desktop!
        self.screens.iter().any(|s| {
            self.stage_enabled_on(&s.m)
                && !self.stage_mgr.is_desktop_revealed(s.m.id)
                && !smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&s.m.id), self.covered.contains(&s.m.id), self.stage_yielded_on(s.m.id))
                && !self.stage_mgr.strip_groups(s.m.id).is_empty()
                && self.stage_monitor_occluded(s)
        })
    }

    fn stage_check_edge(&mut self) {
        if !self.st.cfg.bar.stage.enabled || self.game || self.run.trial || self.run.hands_off {
            return;
        }
        let (cx, cy) = self.pointer();
        let cfg = self.stage_config();
        let at_edge = self.screens.iter().any(|s| {
            cy >= s.m.y
                && cy < s.m.y + s.m.h
                && match cfg.side_on(s.m.id) {
                    smooth_core::config::StageSide::Left => cx >= s.m.x && cx <= s.m.x + 12,
                    smooth_core::config::StageSide::Right => cx >= s.m.x + s.m.w - 12 && cx <= s.m.x + s.m.w,
                }
        });
        // Zero DWM queries at rest when the pointer hasn't moved and isn't resting on an edge trigger!
        if self.moved.0 == (cx, cy) && !at_edge && self.stage_reveal.is_none() && self.stage_dwell.is_none() {
            return;
        }
        let now = Instant::now();
        let mut changed = false;

        // Hysteresis on revealed strip: stay open inside `strip_w + 64 px` or for `140 ms` grace after leaving.
        // Immediately clear `stage_reveal` if the monitor became fullscreen/game-blocked or its strip emptied!
        if let Some(rev_id) = self.stage_reveal {
            let blocked_or_empty = self.stage_mgr.is_desktop_revealed(rev_id)
                || smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&rev_id), self.covered.contains(&rev_id), self.stage_yielded_on(rev_id))
                || self.stage_mgr.strip_groups(rev_id).is_empty();
            if blocked_or_empty {
                self.stage_reveal = None;
                self.stage_reveal_left = None;
                changed = true;
            } else {
                let menu_open = matches!(self.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::StageGroup(m, _, _, _))) if *m == rev_id);
                let keep_zone = menu_open
                    || self.stage_dragging.is_some()
                    || self.stage_hover.is_some_and(|(m, _)| m == rev_id)
                    || self.screens.iter().find(|s| s.m.id == rev_id).is_some_and(|s| {
                        let on_mon = cx >= s.m.x && cx < s.m.x + s.m.w && cy >= s.m.y && cy < s.m.y + s.m.h;
                        if !on_mon {
                            return false;
                        }
                        let sw = smooth_core::stage::strip_width(s.m.w as f32, s.m.h as f32, s.scale);
                        let dist = match cfg.side_on(s.m.id) {
                            smooth_core::config::StageSide::Left => cx - s.m.x,
                            smooth_core::config::StageSide::Right => s.m.x + s.m.w - cx,
                        };
                        (dist as f32) <= sw + 64.0 * s.scale
                    });
                if keep_zone {
                    self.stage_reveal_left = None;
                } else if self.stage_reveal_left.get_or_insert(now).elapsed() >= Duration::from_millis(140) {
                    self.stage_reveal = None;
                    self.stage_reveal_left = None;
                    changed = true;
                }
            }
        }

        // Smart multi-monitor edge & corner detection:
        // - Outer bezel & top/bottom corners on any screen trigger immediately.
        // - Shared seam between two monitors uses a wider 18px band with an 85ms dwell (plus instant 36px corner pockets!).
        if self.stage_reveal.is_none() {
            let all_mons: Vec<Rect> = self.screens.iter().map(|s| rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32)).collect();
            let mut matched_dwell: Option<isize> = None;
            let mut instant_mon: Option<isize> = None;

            for s in &self.screens {
                if !self.stage_enabled_on(&s.m)
                    || self.stage_mgr.is_desktop_revealed(s.m.id)
                    || smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&s.m.id), self.covered.contains(&s.m.id), self.stage_yielded_on(s.m.id))
                    || self.stage_mgr.strip_groups(s.m.id).is_empty()
                    || !self.stage_monitor_occluded(s)
                {
                    continue;
                }
                let mon_r = rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32);
                match smooth_core::stage::edge_trigger_hit(mon_r, &all_mons, cfg.side_on(s.m.id), s.scale, (cx as f32, cy as f32)) {
                    smooth_core::stage::EdgeTrigger::Instant => {
                        instant_mon = Some(s.m.id);
                        break;
                    }
                    smooth_core::stage::EdgeTrigger::Dwell => {
                        matched_dwell = Some(s.m.id);
                        break;
                    }
                    smooth_core::stage::EdgeTrigger::None => {}
                }
            }

            if let Some(mid) = instant_mon {
                self.stage_reveal = Some(mid);
                self.stage_reveal_left = None;
                self.stage_dwell = None;
                changed = true;
            } else if let Some(mid) = matched_dwell {
                match self.stage_dwell {
                    Some((dm, since)) if dm == mid => {
                        if since.elapsed() >= Duration::from_millis(85) {
                            self.stage_reveal = Some(mid);
                            self.stage_reveal_left = None;
                            self.stage_dwell = None;
                            changed = true;
                        }
                    }
                    _ => {
                        self.stage_dwell = Some((mid, now));
                    }
                }
            } else {
                self.stage_dwell = None;
            }
        }

        if changed {
            self.stage_sync_strips();
        }
    }

    pub(crate) fn stage_sync_strips(&mut self) {
        let cfg = self.stage_config();
        if !cfg.enabled || self.game || self.run.trial || self.run.hands_off {
            self.stage_strip_visible.clear();
            // While it is being turned off, a picture may still be in front of the windows.
            if self.stage_still.is_none() || self.game {
                self.stage_host.hide_all();
            }
            return;
        }
        let pal = self.st.pal;
        let radius = 12.0 * self.st.cfg.look.corners;
        let reduce_motion = self.motion.panel().is_none();
        let anim_dur = self.stage_hover_duration();
        let pose_dur = self.stage_flight_duration();
        let mut specs = Vec::with_capacity(self.screens.len());
        for s in &self.screens {
            if !self.stage_enabled_on(&s.m) {
                self.stage_strip_visible.remove(&s.m.id);
                continue;
            }
            let blocked = smooth_core::stage::strip_blocked_on_monitor(self.game, self.played.contains(&s.m.id), self.covered.contains(&s.m.id), self.stage_yielded_on(s.m.id));
            let revealed = self.stage_mgr.is_desktop_revealed(s.m.id);
            let groups = self.stage_mgr.strip_groups(s.m.id);
            let layouts = self.stage_strip_layouts(s);
            let occluded = self.stage_monitor_occluded(s);
            let menu_here = matches!(self.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::StageGroup(m, _, _, _))) if *m == s.m.id);
            let edge_peek = !blocked && revealed && !groups.is_empty();
            let visible = !blocked
                && !groups.is_empty()
                && (revealed
                    || !occluded
                    || self.stage_reveal == Some(s.m.id)
                    || self.stage_hover.is_some_and(|(m, _)| m == s.m.id)
                    || self.stage_dragging.is_some_and(|(m, _)| m == s.m.id)
                    || menu_here);
            let cards: Vec<crate::stage::StripCard> = groups
                .into_iter()
                .zip(layouts)
                // Suppress a group whose windows are mid-flight toward the strip (zero double-card pop!).
                .filter(|(g, _)| self.stage_flying_out.is_empty() || !g.windows.iter().all(|h| self.stage_flying_out.contains(h)))
                .map(|(g, layout)| {
                    let icons = self.stage_icons_for_group(&g.windows);
                    let windows = g.windows.iter().map(|&h| (h, self.stage_mgr.remembered_geometry(h).map(|gm| gm.insets))).collect();
                    let dimmed = self.stage_dragging == Some((s.m.id, g.id));
                    let landed = !self.stage_just_landed.is_empty() && g.windows.iter().any(|h| self.stage_just_landed.contains(h));
                    crate::stage::StripCard { layout, windows, count: g.windows.len(), dimmed, landed, icons }
                })
                .collect();
            let hovered = if edge_peek { None } else { self.stage_hover.and_then(|(m, gid)| (m == s.m.id).then_some(gid)) };
            let keep_shown_if_empty = !self.stage_flying_out.is_empty();
            if visible && !cards.is_empty() {
                self.stage_strip_visible.insert(s.m.id);
            } else if !(visible && keep_shown_if_empty && !edge_peek) {
                self.stage_strip_visible.remove(&s.m.id);
            }
            specs.push(crate::stage::MonitorStripSpec {
                monitor: s.m.clone(),
                bar_hwnd: s.show,
                side: cfg.side_on(s.m.id),
                visible,
                edge_peek,
                pal,
                radius,
                reduce_motion,
                keep_shown_if_empty,
                hovered,
                anim_dur,
                pose_dur,
                cards,
            });
        }
        // Dispatch any icons requested by `stage_icon_for` immediately onto the background loader!
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        for k in wanted {
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        if self.stage_host.sync(&self.gfx, &specs) {
            self.later(Tick::StageStripHide, 195);
        }
        // Always ensure edge-reveal watcher is armed if strip just became occluded (even when `self.dirty == 0`!).
        if self.stage_needs_edge_watch() && !self.waiting(Tick::Edge) {
            self.watch_edge();
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Compute per-window Frame-0 `from_rect`s for `count` incoming restore flights on a monitor,
/// matching the strip card's up-to-3 stacked layers and clamping any overflow backmost windows cleanly.
fn restore_flight_from_rects(src_r: Rect, count: usize, scale: f32) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let layer_rects = smooth_core::stage::stacked_layer_rects(src_r, count.min(3), scale);
    let overflow = count.saturating_sub(layer_rects.len());
    (0..count)
        .map(|i| {
            let li = i.saturating_sub(overflow).min(layer_rects.len().saturating_sub(1));
            layer_rects.get(li).copied().unwrap_or(src_r)
        })
        .collect()
}

fn sync_folder_menu_state(st: &mut State, what: &What) {
    match what {
        What::FolderMenu(id) => {
            if st.active_folder != Some(*id) {
                st.active_folder = Some(*id);
                st.folder_at = None;
                st.folder_page = 0;
                st.folder_selected = None;
            }
        }
        _ => {
            st.active_folder = None;
            st.folder_at = None;
            st.folder_selected = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare_open_soft(st: &mut State, shown: &mut Shown, soft: &mut bool, dirty: &mut u32, timers: &mut Vec<(Tick, Instant)>, what: What, monitor: isize, from: Rect) {
    timers.retain(|x| x.0 != Tick::Unhover);
    sync_folder_menu_state(st, &what);
    shown.panel = Some(Panel { what, monitor, from });
    shown.tip = None;
    *soft = true;
    *dirty |= topic::VIEW;
}

#[allow(clippy::too_many_arguments)]
fn prepare_open_menu(shown: &mut Shown, focus: &mut Option<(isize, Slot, Place)>, dirty: &mut u32, timers: &mut Vec<(Tick, Instant)>, what: What, monitor: isize, x: f32, y: f32) {
    shown.tip = None;
    timers.retain(|t| t.0 != Tick::Tip);
    *focus = None;
    shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
    *dirty |= topic::VIEW;
}

fn last_crash() -> Option<String> {
    smooth_core::release::crash_place(&std::fs::read_to_string(file("crash.txt")).ok()?, Version::own())
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run)?.main_loop();
    Ok(())
}

/// How long after painting the memory it took is given back, in milliseconds. Not more often than that either, although it takes
/// less than one. An open panel keeps its own until it is closed.
const TRIM: u64 = 8000;

/// How long a hidden bar waits until it looks for the pointer again, in milliseconds. One that moves is followed closely. One that
/// rests cannot reach the edge much faster than the next look comes, and most of the day it rests.
fn next_look(rests: Duration) -> u64 {
    match rests.as_millis() {
        0..1000 => 30,
        1000..60_000 => 80,
        _ => 160,
    }
}

/// Whether clicking another window dismisses this panel automatically.
pub fn closes_on_blur(what: &What) -> bool {
    !matches!(what, What::Switcher | What::Welcome(_) | What::Privacy(_) | What::Tour(_))
}

/// Next game-isolation state. While Alt+Tab is open, keep `current` steady so `keys::stop()` is never
/// called mid-switch (which would clear `SWITCHING` while Alt is still held).
pub fn next_game_state(current: bool, detected: bool, coming: bool, switching: bool) -> bool {
    if switching {
        current
    } else {
        detected && !coming
    }
}

/// Every setting that controls keyboard/mouse hooks or Shift+drag window zones.
/// Any change here must immediately re-run `sync_keys()` without requiring a restart.
pub fn keys_sync_signature(c: &Config) -> [bool; 18] {
    let g = &c.general;
    [
        g.win_key,
        g.alt_tab,
        g.media_keys,
        g.clips_key && c.feeds.clipboard,
        g.fold_key,
        g.win_x_key,
        g.run_key,
        g.lock_keys,
        g.emoji_key,
        g.desktop_menu,
        g.file_menu,
        g.preview_key,
        c.bar.zones,
        c.bar.stage.shortcut,
        c.bar.stage.enabled,
        c.bar.stage.desktop_click,
        c.voice.enabled,
        c.voice.enabled && c.voice.alt_space,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_by_pointing_takes_the_place_of_a_folder() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Config::default(), look);
        (st.active_folder, st.folder_at, st.folder_selected) = (Some(1), Some(2), Some(1));
        let (mut shown, mut soft, mut dirty) = (Shown::default(), false, 0);
        let now = Instant::now();
        let mut timers = vec![(Tick::Unhover, now + Duration::from_millis(140)), (Tick::Minute, now + Duration::from_secs(60))];

        prepare_open_soft(&mut st, &mut shown, &mut soft, &mut dirty, &mut timers, What::Windows("Notes".into()), 1, rect(100.0, 1000.0, 60.0, 32.0));
        assert!(soft && timers.len() == 1 && timers[0].0 == Tick::Minute);
        assert_eq!((st.active_folder, st.folder_at, st.folder_selected), (None, None, None));
    }

    #[test]
    fn a_hidden_bar_looks_less_often_while_the_pointer_rests() {
        let look = |ms| next_look(Duration::from_millis(ms));
        assert_eq!((look(0), look(999), look(1000), look(3_600_000)), (30, 30, 80, 160));
        // Nobody should notice: it is less than the bar takes to come up.
        assert!((0..100).all(|s| look(s * 1000) <= 160));
    }

    #[test]
    fn a_menu_ends_the_waiting_too() {
        let anchor = rect(100.0, 1000.0, 60.0, 32.0);
        let now = Instant::now();
        let mut shown = Shown { tip: Some(Panel { what: What::Tip("Work".into()), monitor: 1, from: anchor }), ..Default::default() };
        let mut focus = Some((1, Slot::Bar(Island::Folders), Place::Body(0)));
        let mut dirty = 0;
        let mut timers = vec![(Tick::Tip, now + Duration::from_millis(200)), (Tick::Minute, now + Duration::from_secs(60))];

        prepare_open_menu(&mut shown, &mut focus, &mut dirty, &mut timers, What::Menu(Menu::Folder(1)), 1, 120.0, 1010.0);
        assert!(shown.tip.is_none() && focus.is_none());
        assert!(timers.len() == 1 && timers[0].0 == Tick::Minute);
        assert_eq!(shown.menu.as_ref().map(|p| &p.what), Some(&What::Menu(Menu::Folder(1))));
        assert_ne!(dirty & topic::VIEW, 0);
    }

    #[test]
    fn desk_enum_maps_settings_and_folders() {
        assert_eq!(Desk::Settings(Page::Apps).what(), What::Settings(Page::Apps));
        assert_eq!(Desk::Folders.what(), What::Folders);
        assert!(!closes_on_blur(&What::Switcher));
        assert!(!closes_on_blur(&What::Welcome(0)));
        assert!(!closes_on_blur(&What::Tour(0)));
        assert!(closes_on_blur(&What::Home));
        assert!(closes_on_blur(&What::Start));
        assert!(closes_on_blur(&What::FolderMenu(1)));
    }

    #[test]
    fn game_state_stays_steady_while_alt_tab_is_open() {
        // Switching inside a game keeps game mode steady even after switcher takes focus (`detected == false`).
        assert!(next_game_state(true, false, false, true));
        // Switching on the desktop does not enter game mode mid-switch either.
        assert!(!next_game_state(false, true, false, true));
        // Once switching ends, normal detection applies.
        assert!(!next_game_state(true, false, false, false));
        assert!(next_game_state(false, true, false, false));
        assert!(!next_game_state(true, true, true, false));
    }

    #[test]
    fn every_shortcut_menu_and_zone_toggle_changes_keys_sync_signature() {
        let base = Config::default();
        let sig0 = keys_sync_signature(&base);
        type Toggle = (&'static str, fn(&mut Config));
        let toggles: [Toggle; 15] = [
            ("win_key", |c| c.general.win_key ^= true),
            ("alt_tab", |c| c.general.alt_tab ^= true),
            ("media_keys", |c| c.general.media_keys ^= true),
            ("fold_key", |c| c.general.fold_key ^= true),
            ("win_x_key", |c| c.general.win_x_key ^= true),
            ("run_key", |c| c.general.run_key ^= true),
            ("lock_keys", |c| c.general.lock_keys ^= true),
            ("emoji_key", |c| c.general.emoji_key ^= true),
            ("desktop_menu", |c| c.general.desktop_menu ^= true),
            ("file_menu", |c| c.general.file_menu ^= true),
            ("preview_key", |c| c.general.preview_key ^= true),
            ("zones", |c| c.bar.zones ^= true),
            ("stage.shortcut", |c| c.bar.stage.shortcut ^= true),
            ("stage.enabled", |c| c.bar.stage.enabled ^= true),
            ("stage.desktop_click", |c| c.bar.stage.desktop_click ^= true),
        ];
        for (name, f) in toggles {
            let mut c = base.clone();
            f(&mut c);
            assert_ne!(keys_sync_signature(&c), sig0, "{name} toggle must trigger sync_keys()");
        }
    }

    #[test]
    fn restore_flight_from_rects_fans_split_screen_and_clamps_overflow() {
        let card = rect(28.0, 200.0, 240.0, 150.0);
        assert!(restore_flight_from_rects(card, 0, 1.0).is_empty());
        assert_eq!(restore_flight_from_rects(card, 1, 1.0), vec![card]);

        let two = restore_flight_from_rects(card, 2, 1.0);
        assert_eq!(two, smooth_core::stage::stacked_layer_rects(card, 2, 1.0));
        assert_ne!(two[0], two[1]);

        let four = restore_flight_from_rects(card, 4, 1.0);
        let three = smooth_core::stage::stacked_layer_rects(card, 3, 1.0);
        assert_eq!(four, vec![three[0], three[0], three[1], three[2]]);
    }
}
