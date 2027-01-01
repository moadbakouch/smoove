//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use crate::shortcuts::{Action, Combo, No};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top, Left, Right });
impl Edge {
    /// True when the bar runs vertically along the left or right screen edge.
    pub fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    /// True when anchored on the far edge of its cross axis (`Bottom` or `Right`).
    pub fn is_far(self) -> bool {
        matches!(self, Self::Bottom | Self::Right)
    }
}
choice!(
    /// When the bar leaves by itself. `Floating` never does: it lies over the apps, and folds into one button when it is told to.
    Hide { Never, Covered, Always, Floating }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(AlertPlace { TopRight, BottomRight, TopCenter, BottomCenter, Pill, Off });
impl AlertPlace {
    /// Whether notifications appear as floating banner cards rather than in the pill or off.
    pub fn is_banner(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight | Self::TopCenter | Self::BottomCenter)
    }
}
choice!(
    /// The notification centre: its own island, or a tab of the home panel.
    NotesPlace { Pill, Home }
);
choice!(
    /// How notifications in the centre are arranged: grouped by app and time, or strictly by time.
    NotesSort { ByApp, ByTime }
);
choice!(
    /// How far the growing of an icon spreads to its neighbours.
    MagnifyStyle { Focused, Wide }
);
choice!(
    /// Start as a search field in the middle of the screen, or as the full panel.
    StartStyle { Pill, Panel }
);
choice!(
    /// Over the apps, which stay on the bar, or out of the pill.
    StartFrom { Apps, Pill }
);
choice!(
    /// Who gets what is typed in the search and not found.
    Enter { Web, Ai }
);
choice!(ControlSize { Normal, Wide, Compact });
choice!(
    /// How voice input is triggered when enabled.
    VoiceTrigger { WinHold, WinLatch, Both }
);
choice!(
    /// Local Whisper model size: Fast (~60 MB) or Accurate (~190 MB).
    VoiceModel { Fast, Accurate }
);
choice!(
    /// Speech recognition language hint.
    VoiceLang { Auto, En, Fr }
);
choice!(
    /// Voice speaking (TTS) engine: built-in Windows voice or downloadable offline Piper neural voice.
    TtsBackend { Windows, Piper }
);

/// Modifier bitmask for `StartKey::Custom`.
pub const MOD_CTRL: u8 = 1;
pub const MOD_ALT: u8 = 2;
pub const MOD_SHIFT: u8 = 4;
pub const MOD_WIN: u8 = 8;

/// Which shortcut opens Smoove Start / Search.
/// When set to anything other than `Win`, the plain Windows key passes through natively to Windows Start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StartKey {
    /// Plain Windows key (default).
    #[default]
    Win,
    /// Alt + Space (PowerToys Command Palette style).
    AltSpace,
    /// Ctrl + Space.
    CtrlSpace,
    /// Win + Space.
    WinSpace,
    /// User-recorded custom shortcut (`mods` bitmask of `MOD_*` + Win32 virtual key code).
    Custom { mods: u8, vk: u16 },
}

impl StartKey {
    pub fn is_plain_win(self) -> bool {
        matches!(self, Self::Win)
    }

    /// Its keys. The Windows key on its own is a key like any other here.
    pub fn combo(self) -> Combo {
        match self {
            Self::Win => Action::Start.usual(),
            Self::AltSpace => Combo::new(MOD_ALT, 0x20),
            Self::CtrlSpace => Combo::new(MOD_CTRL, 0x20),
            Self::WinSpace => Combo::new(MOD_WIN, 0x20),
            Self::Custom { mods, vk } => Combo { mods, vk },
        }
    }
    /// Start always has a key: instead of none it is the Windows key.
    pub fn of(k: Combo) -> Self {
        let all = [Self::Win, Self::AltSpace, Self::CtrlSpace, Self::WinSpace];
        all.into_iter().find(|s| s.combo() == k).unwrap_or(if k.is_none() || k.refused(Action::Start).is_some() { Self::Win } else { Self::Custom { mods: k.mods, vk: k.vk } })
    }
    pub fn label(self) -> String {
        self.combo().label()
    }
    pub fn parse(s: &str) -> Self {
        // Chosen long ago, when programs were not asked whether they need it: it stays.
        match Combo::parse(s) {
            Some(k) if k.mods != 0 && k.refused(Action::Start).is_some_and(|n| n != No::Windows) && !crate::shortcuts::is_modifier(k.vk) => Self::Custom { mods: k.mods, vk: k.vk },
            k => k.map_or(Self::Win, Self::of),
        }
    }
    pub fn serialize_str(self) -> String {
        match self {
            Self::Win => "win".into(),
            _ => self.combo().id(),
        }
    }
}

impl Serialize for StartKey {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.serialize_str())
    }
}

impl<'de> Deserialize<'de> for StartKey {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        Ok(Self::parse(&raw))
    }
}

choice!(
    /// What the panel of the pill is made of. The lists are the tabs with to-dos and the like.
    Block { Music, Timer, Apps, Clipboard, Lists, Calendar }
);

/// The tiles of the quick settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Control {
    Network,
    Bluetooth,
    Sound,
    Power,
    Brightness,
    Volume,
    Mixer,
    Media,
    Quiet,
    Focus,
    Theme,
    Screenshot,
    ColorPicker,
    NightLight,
    Cast,
    Accessibility,
    Clipboard,
    #[serde(alias = "stageflow")]
    StageManager,
    ShowDesktop,
    Settings,
    Tray,
    SmooveDrop,
    Camera,
    PhoneMirror,
    KeepAwake,
    Pomodoro,
}
impl Control {
    pub const ALL: &'static [Control] = &[
        Control::Network,
        Control::Bluetooth,
        Control::Sound,
        Control::Power,
        Control::Brightness,
        Control::Volume,
        Control::Mixer,
        Control::Media,
        Control::Quiet,
        Control::Focus,
        Control::Theme,
        Control::Screenshot,
        Control::ColorPicker,
        Control::NightLight,
        Control::Cast,
        Control::Accessibility,
        Control::Clipboard,
        Control::StageManager,
        Control::ShowDesktop,
        Control::Settings,
        Control::Tray,
        Control::SmooveDrop,
        Control::Camera,
        Control::PhoneMirror,
        Control::KeepAwake,
        Control::Pomodoro,
    ];
    pub fn resizable(self) -> bool {
        !matches!(self, Control::Brightness | Control::Volume | Control::Mixer | Control::Media | Control::Tray)
    }
    pub fn default_wide(self) -> bool {
        matches!(self, Control::Network | Control::Bluetooth | Control::Sound | Control::Power)
    }
    pub fn key(self) -> &'static str {
        match self {
            Control::Network => "network",
            Control::Bluetooth => "bluetooth",
            Control::Sound => "sound",
            Control::Power => "power",
            Control::Brightness => "brightness",
            Control::Volume => "volume",
            Control::Mixer => "mixer",
            Control::Media => "media",
            Control::Quiet => "quiet",
            Control::Focus => "focus",
            Control::Theme => "theme",
            Control::Screenshot => "screenshot",
            Control::ColorPicker => "color-picker",
            Control::NightLight => "night-light",
            Control::Cast => "cast",
            Control::Accessibility => "accessibility",
            Control::Clipboard => "clipboard",
            Control::StageManager => "stage-manager",
            Control::ShowDesktop => "show-desktop",
            Control::Settings => "settings",
            Control::Tray => "tray",
            Control::SmooveDrop => "smoovedrop",
            Control::Camera => "camera",
            Control::PhoneMirror => "phone-mirror",
            Control::KeepAwake => "keep-awake",
            Control::Pomodoro => "pomodoro",
        }
    }
    pub fn from_key(k: &str) -> Option<Control> {
        Self::ALL.iter().copied().find(|c| c.key() == k)
    }
}
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Fr });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });
choice!(AppsOn { Everywhere, Own, MainAndOwn });
choice!(ZoneLayout { Halves, Thirds, Quarters, Priority, Focus });
choice!(StageHide { Auto, Always, EdgeOnly });
choice!(StageSide { Left, Right });
choice!(StageGrouping { ByApp, SingleWindow });
choice!(SwitcherStyle { Previews, Icons });

/// Stage Manager (macOS-style focus stages + 3D tilted recent strip along the screen edge).
/// Toggled from Quick Settings (Control Center) or `Ctrl + Alt + S`. Never hooks `Win + Tab`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StageConfig {
    pub enabled: bool,
    /// Dedicated `Ctrl + Alt + S` shortcut to toggle Stage Manager on/off.
    pub shortcut: bool,
    pub hide: StageHide,
    pub side: StageSide,
    /// Where it really is, by screen: an upright bar sends it to the other side. Only known while it runs.
    #[serde(skip)]
    pub sides: Vec<(isize, StageSide)>,
    /// Whether windows of the same app group together or open one at a time.
    pub grouping: StageGrouping,
    /// Frame resizable windows neatly beside the 3D strip on first use (restored when turned off).
    pub fit_maximized: bool,
    /// Remember user-changed StageFlow window sizes across off/on cycles (`false` resets to neat size each time StageFlow turns on).
    pub remember_sizes: bool,
    /// Gently nudge floating windows clear of the 3D side strip when they fit beside it.
    pub nudge_clear: bool,
    /// Click empty desktop wallpaper to tuck the active stage sideways and reveal the desktop.
    pub desktop_click: bool,
    /// App IDs that float across all stages without being tucked.
    pub excluded: Vec<String>,
    /// Monitor device names (e.g. `\\.\DISPLAY2`) where StageFlow is explicitly disabled.
    pub disabled_monitors: Vec<String>,
    /// Keep parked StageFlow windows un-minimized off-screen so DWM thumbnails animate live (uses more GPU/CPU).
    pub live_previews: bool,
}
impl StageConfig {
    pub fn side_on(&self, monitor: isize) -> StageSide {
        self.sides.iter().find(|s| s.0 == monitor).map_or(self.side, |s| s.1)
    }
}
impl Default for StageConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            shortcut: true,
            hide: StageHide::Auto,
            side: StageSide::Left,
            sides: vec![],
            grouping: StageGrouping::ByApp,
            fit_maximized: true,
            remember_sizes: false,
            nudge_clear: true,
            desktop_click: true,
            excluded: Vec::new(),
            disabled_monitors: Vec::new(),
            live_previews: false,
        }
    }
}

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Notifications,
    Apps,
    Folders,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    ScreenTime,
    Wallpaper,
    Spaces,
    SmooveDrop,
    Camera,
    PhoneMirror,
    KeepAwake,
    Shelf,
    Vpn,
    /// Temperatures, and the fans with them.
    Fans,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Notifications,
        Island::Apps,
        Island::Folders,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Spaces,
        Island::SmooveDrop,
        Island::Camera,
        Island::PhoneMirror,
        Island::KeepAwake,
        Island::Shelf,
        Island::Vpn,
        Island::Fans,
    ];
    /// Pills that only tell something. Each of them can turn into any other; the rest holds things of the user, or the bar
    /// needs it.
    pub const INFO: [Island; 15] = [
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Spaces,
        Island::SmooveDrop,
        Island::Camera,
        Island::PhoneMirror,
        Island::KeepAwake,
        Island::Shelf,
        Island::Vpn,
        Island::Fans,
    ];
    pub fn info(self) -> bool {
        Self::INFO.contains(&self)
    }
    /// These cannot be switched off (the Main Pill hosts Home, Shelf, Camera, SmooveDrop, Phone, timers & media).
    pub fn fixed(self) -> bool {
        matches!(self, Island::Notifications | Island::Apps | Island::Status | Island::Pill)
    }
}

/// Top-level feature tabs inside the Main Pill (`Home` is always present; the others can be toggled or reordered).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HomeTabId {
    Home,
    Shelf,
    Camera,
    SmooveDrop,
    Phone,
}
impl HomeTabId {
    pub const ALL: [HomeTabId; 5] = [Self::Home, Self::Shelf, Self::Camera, Self::SmooveDrop, Self::Phone];
}

/// Deserializes `bar.order` while silently dropping removed island names (e.g. legacy `"github"`).
fn deserialize_islands<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Island>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| serde_json::from_value::<Island>(v).ok()).collect())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub quick: QuickCfg,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub voice: VoiceCfg,
    pub lan_share: crate::lanshare::LanShareCfg,
    pub qos: crate::qos::QosCfg,
    pub camera: CameraCfg,
    pub phone: crate::lanshare::ScrcpyPreset,
    pub shortcuts: crate::shortcuts::Shortcuts,
    pub wallpaper: crate::live::WallCfg,
    pub gestures: crate::gestures::GestureConfig,
    pub vpn: crate::vpn::VpnCfg,
    pub fans: crate::fans::FanCfg,
    pub sounds: crate::sounds::Sounds,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraCfg {
    pub preferred_device: String,
    pub mirrored: bool,
}

impl Default for CameraCfg {
    fn default() -> Self {
        Self { preferred_device: String::new(), mirrored: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    /// Set the taskbar of Windows to match, also for when Smoove is not running.
    pub quiet_windows: bool,
    pub win_key: bool,
    /// Shortcut that opens Smoove Start / Search (`Win` by default, or e.g. `Alt + Space`).
    pub start_key: StartKey,
    pub alt_tab: bool,
    pub switcher_style: SwitcherStyle,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    /// Show Emoji, Kaomoji / ASCII art, and Symbols tabs inside the Clipboard panel.
    pub clips_extras: bool,
    /// Ctrl+Alt+B folds a floating bar and brings it back.
    pub fold_key: bool,
    /// Win+X opens Smoove's power-user menu.
    pub win_x_key: bool,
    /// Win+R opens Smoove's Run dialog.
    pub run_key: bool,
    /// Show a brief Caps Lock / Num Lock indicator in the pill.
    pub lock_keys: bool,
    /// Win+. opens Smoove's emoji and symbol picker.
    pub emoji_key: bool,
    /// B2: Right-clicking the empty desktop opens Smoove's desktop menu.
    pub desktop_menu: bool,
    /// Right-clicking icons on the desktop (including third-party apps) opens Smoove's Glass menu.
    pub desktop_icons: bool,
    /// B3: Right-clicking files and folders in Explorer opens Smoove's file menu.
    pub file_menu: bool,
    /// When true, normal right-click in File Explorer opens Smoove's menu (Shift+Right-click for native Windows); when false, requires Ctrl+Right-click.
    pub explorer_normal_click: bool,
    /// Optional: right-clicking non-game app titlebars opens Smoove's Glass window menu.
    pub titlebar_menu: bool,
    /// C4: Hold or tap Space on a file in Explorer/Desktop to preview it (QuickLook replacement).
    pub preview_key: bool,
    /// One-time migration marker so v1.2 turns on shortcuts & menus once while preserving user opt-outs.
    pub shortcuts_v12: bool,
    /// Periodic hidden-feature & shortcut tips every 2–3 hours (disabled when the user clicks "Never show again").
    pub tips_enabled: bool,
    pub clock: Clock,
    /// The clock on the bar counts them.
    pub seconds: bool,
    /// Clicking the time and date opens the calendar and weather instead of the pill.
    pub clock_calendar: bool,
    /// In other places, `CLOCKS` at most.
    pub clocks: Vec<Elsewhere>,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
    /// Put them in place without asking, while nobody is at the computer.
    pub auto_update: bool,
    /// The same for the small fixes in between, see `release::PATCHES`.
    pub soft_patches: bool,
    /// Say it when there is a quicker way for something that is done often.
    pub suggest: bool,
}

/// The time in another place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Elsewhere {
    /// The name Windows has for the time zone.
    pub zone: String,
    pub name: String,
}
pub const CLOCKS: usize = 2;

/// The narrowest and the widest pill.
pub const PILL_WIDTH: (f32, f32) = (140.0, 560.0);
/// What it really gets depends on how many apps there are, and on the screen.
pub const APPS_WIDTH: (f32, f32) = (80.0, 6000.0);
pub const MAX_GAP: f32 = 60.0;
pub const MAX_EDGE_GAP: f32 = 48.0;
pub const DEFAULT_EDGE_GAP: f32 = 8.0;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MatchWindows {
    /// Master switch for matching Windows to Smoove. Always off by default for existing users.
    pub enabled: bool,
    /// A1: Windows accent colour & palette.
    pub accent: bool,
    /// A2: Windows light/dark theme.
    pub theme: bool,
    /// A3: DWM window borders in the accent colour.
    pub borders: bool,
    /// A4: DWM title bars matching Smoove's theme.
    pub title_bars: bool,
    /// Match desktop window corner rounding to Smoove's corners setting via DWM.
    pub corners: bool,
    /// Match Win11-compatible window backdrops (Acrylic/Mica when Glass is on, Solid when off).
    pub backdrop: bool,
    /// A5: Smoove mouse pointers (off by default to preserve custom cursor packs).
    pub pointers: bool,
    /// Until 2.0 this was all there was to choose. Read once, see `Config::as_it_was`.
    #[serde(skip_serializing)]
    pub sounds: bool,
    /// A7: Lock screen picture.
    pub lock_screen: bool,
    /// A8: Custom folder icons.
    pub folders: bool,
}

impl MatchWindows {
    pub fn any_active(&self) -> bool {
        self.enabled && (self.accent || self.theme || self.borders || self.title_bars || self.corners || self.backdrop || self.pointers || self.lock_screen || self.folders)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopWidgetBox {
    pub on: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Default for DesktopWidgetBox {
    fn default() -> Self {
        Self { on: false, x: 40.0, y: 40.0, w: 260.0, h: 112.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopWidgets {
    /// Master switch for desktop widgets (off by default).
    pub enabled: bool,
    pub clock: DesktopWidgetBox,
    pub weather: DesktopWidgetBox,
    pub music: DesktopWidgetBox,
}
impl Default for DesktopWidgets {
    fn default() -> Self {
        Self {
            enabled: false,
            clock: DesktopWidgetBox { on: true, x: 48.0, y: 48.0, w: 260.0, h: 110.0 },
            weather: DesktopWidgetBox { on: true, x: 48.0, y: 174.0, w: 260.0, h: 110.0 },
            music: DesktopWidgetBox { on: true, x: 48.0, y: 300.0, w: 280.0, h: 118.0 },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.05 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    /// `#rrggbb`; empty follows the accent.
    pub glass_colour: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    /// When true, Smoove skips animations; defaults to false so Windows "Adjust for best performance" never kills Smoove animations.
    pub reduce_motion: bool,
    pub marquee: bool,
    pub album_colour: bool,
    /// 0 (square) – 1 (as round as it gets).
    pub corners: f32,
    /// Match Windows colours, theme, borders, and more to Smoove (all off by default).
    pub match_win: MatchWindows,
    /// D: Desktop widgets (Clock, Weather, Music) anchored below all windows (off by default).
    pub widgets: DesktopWidgets,
}

/// What the bar of one screen looks like: where it is, what is on it and how large that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Face {
    /// Is there a bar at all? The shared one is asked through `all_screens`.
    pub shown: bool,
    pub edge: Edge,
    #[serde(deserialize_with = "deserialize_islands")]
    pub order: Vec<Island>,
    pub hide: Hide,
    /// Floating, and only the button is there.
    pub folded: bool,
    /// Where that button is along the edge, like `spots`, by the name of the screen. Until it is moved it is where the pill was.
    pub folds: BTreeMap<String, f32>,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// 0.8 – 1.35.
    pub pill_size: f32,
    /// In units; 0 makes it as wide as what it shows.
    pub pill_width: f32,
    /// The same for the apps: narrower leaves some to the button for more, wider puts them further apart.
    pub apps_width: f32,
    /// Dynamically fit the Apps pill tightly to its open apps (expanding up to neighboring pills without empty gaps).
    pub apps_auto_fit: bool,
    /// Between the islands, in units.
    pub gap: f32,
    /// Distance between the bar and its anchored screen edge (0–48 px, default 8 px).
    pub edge_gap: f32,
    /// Every island stays where it is dropped, in place of one row in the middle.
    /// Until 0.8 it was called `free` and defaulted to `false`: under `free_pills` it defaults to `true`
    /// once for all upgrading users (while preserving existing `spots`/`placed`), and respects explicit toggles after.
    #[serde(rename = "free_pills")]
    pub free: bool,
    /// Where that is, from 0 at the left end to 1 at the right one.
    pub spots: BTreeMap<Island, f32>,
    /// In which order they were put there. When there is not enough room, the last one stays and the others step aside.
    pub placed: Vec<Island>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    /// On every screen that has none of its own.
    #[serde(flatten)]
    pub face: Face,
    /// By the name of the monitor that stays the same when it is plugged in again.
    pub screens: BTreeMap<String, Face>,
    pub all_screens: bool,
    pub magnify: bool,
    pub magnify_style: MagnifyStyle,
    /// The grey behind what the pointer is on. Until 0.4.0 it was called `icon_hover` and was on: under a new
    /// name it is off for everybody once, and stays as it is chosen from then on.
    #[serde(rename = "icon_highlight")]
    pub icon_hover: bool,
    /// Progress and small pictures that programs put on their icons.
    pub marks: bool,
    pub labels: bool,
    pub show_desktop: bool,
    /// When opening a workspace, minimize windows that are not part of it.
    pub space_hide_others: bool,
    /// When opening a workspace, ask the apps that are not part of it to close.
    pub space_close_others: bool,
    /// The wheel over a running app changes its volume.
    pub app_scroll_volume: bool,
    /// Show recent files in the right-click menu of an app.
    pub app_recent: bool,
    /// Recent files pinned to the top of an app's right-click menu.
    pub app_recent_pins: BTreeMap<String, Vec<String>>,
    /// Recent files hidden from an app's right-click menu.
    pub app_recent_hidden: BTreeMap<String, Vec<String>>,
    /// Resting on a preview shows that window in its real place.
    pub peek: bool,
    /// Which apps appear on each screen when there are several screens.
    pub apps_on: AppsOn,
    /// Two windows side by side show up as one tile in previews and Alt + Tab.
    pub window_pairs: bool,
    /// C6: Show glass window zones while dragging a window with Shift held.
    pub zones: bool,
    /// C6: Layout used for Shift+drag window zones (adapts automatically on upright screens).
    pub zones_layout: ZoneLayout,
    /// Stage Manager focus stages and edge strip settings.
    pub stage: StageConfig,
    /// Lock pill positions and widths so dragging/rearranging/resizing cannot move them accidentally.
    pub locked: bool,
    /// System tray / background app keys pinned directly beside Wi-Fi & Volume on the bar.
    pub pinned_tray: Vec<String>,
    /// Show a compact chevron beside Wi-Fi & Volume when unpinned background tray apps are running.
    pub show_tray_chevron: bool,
    /// Only what is pinned, and nothing about what is open.
    pub launcher: bool,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// Enabled & ordered top feature tabs inside the Main Pill (`Home` is always kept).
    pub tabs: Vec<HomeTabId>,
    /// From top to bottom, also those that are switched off.
    pub blocks: Vec<Block>,
    /// A line of apps: those that were pinned to it, and then the ones used the most.
    pub apps: bool,
    /// A field on top, to search or to ask an AI.
    pub search: bool,
    pub app_pins: Vec<String>,
    pub app_often: bool,
    /// Used often, but not wanted there.
    pub app_skip: Vec<String>,
    /// What was copied last, and how much of it.
    pub clips: bool,
    pub clips_rows: u8,
    /// To-dos and the like, one tab each.
    pub lists: bool,
    pub media: bool,
    /// Players the pill ignores: app ids, file names or parts of them.
    pub media_disabled: Vec<String>,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
    /// Hide non-task pills (Notifications, Weather, Stats, AI, etc.) while Focus Mode is active.
    pub focus_hide_pills: bool,
    /// Run built-in 25/5/15 Pomodoro cycles from the Clock/Focus button.
    pub pomodoro: bool,
    pub pomodoro_break_minutes: i64,
    /// Show countdown timers to upcoming deadlines in Home/Calendar.
    pub show_deadlines: bool,
    /// Automatic Work vs Personal time-of-day app grouping.
    pub modes: crate::productivity::ModeSchedule,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    pub controls: Vec<Control>,
    /// Only those that differ from the usual size.
    pub sizes: BTreeMap<Control, ControlSize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
    /// Show the current weather next to the clock on the bar.
    pub show_on_bar: bool,
}

/// How long a local AI model (Ollama / LM Studio) stays warm in memory after an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalIdle {
    /// Unload after 2 minutes (saves VRAM/RAM; default for existing users).
    #[default]
    Short,
    /// Stay warm for 10 minutes after the last question.
    Medium,
    /// Stay warm for 30 minutes after the last question.
    Long,
    /// Keep warm indefinitely for instant replies; still unloads immediately when a game starts.
    Always,
}

impl LocalIdle {
    /// Ollama `keep_alive` JSON value (`"2m"`, `"10m"`, `"30m"`, or `-1` for indefinite).
    pub fn ollama_keep_alive(self) -> serde_json::Value {
        match self {
            Self::Short => serde_json::json!("2m"),
            Self::Medium => serde_json::json!("10m"),
            Self::Long => serde_json::json!("30m"),
            Self::Always => serde_json::json!(-1),
        }
    }
    /// LM Studio `ttl` seconds (`86400` = 24h when `Always` so LM Studio's default auto-evict never unloads it).
    pub fn lm_studio_ttl(self) -> Option<u64> {
        match self {
            Self::Short => Some(120),
            Self::Medium => Some(600),
            Self::Long => Some(1800),
            Self::Always => Some(86_400),
        }
    }
    /// How long Smoove's own `ollama serve` stays alive after the last answer (`None` = stay running until game/quit).
    pub fn serve_idle_secs(self) -> Option<u64> {
        match self {
            Self::Short => Some(120),
            Self::Medium => Some(600),
            Self::Long => Some(1800),
            Self::Always => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub style: StartStyle,
    /// Where the full Start menu opens while both are on the bar.
    pub from: StartFrom,
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Recent files pinned to the top of Start's recent section.
    pub recent_pins: Vec<String>,
    /// Recent files removed from Start's recent section.
    pub recent_hidden: Vec<String>,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    /// Who answers when nobody is named. Without one the user is asked first.
    pub ai: Option<crate::ask::Tool>,
    /// The floating search opens with the pins, recent files and questions below it, not only as a field.
    pub big: bool,
    /// Keep what was talked about with an AI.
    pub talks: bool,
    /// The models on this computer, where another one than the first was chosen.
    pub models: BTreeMap<crate::ask::Tool, String>,
    /// What Enter does with something that is not found. Shift + Enter does the other one.
    pub enter: Enter,
    /// Ask the quickest model of each maker, not the one that was chosen last in its own program.
    pub fast: bool,
    /// How long local AI models (Ollama / LM Studio) stay warm in memory for faster replies.
    pub local_idle: LocalIdle,
    /// Keep cloud AI CLI (`Claude` / `Antigravity`) warm in memory for instant follow-ups (10 min sleep, pauses in games).
    pub warm: bool,
    /// Where the user has shown a tool to be that was not found.
    pub places: BTreeMap<crate::ask::Tool, String>,
}

/// Which monitor shows notification banners.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlertMonitor {
    /// Always prefer the primary monitor (predictable, never jumps screens with the cursor).
    #[default]
    Primary,
    /// Follow whichever monitor the mouse cursor is currently on.
    Cursor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub place: AlertPlace,
    pub monitor: AlertMonitor,
    /// Never move banners onto a secondary screen when the primary monitor is busy/fullscreen.
    pub stay_on_primary: bool,
    pub center: NotesPlace,
    pub sort: NotesSort,
    pub swipe: bool,
    pub codes: bool,
    pub seconds: u32,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    /// Tell about a clip that the Game Bar has saved.
    pub clips: bool,
    pub muted: Vec<String>,
    /// Quick-muted notification categories (Work, Social, System).
    pub muted_categories: Vec<crate::notes::NoteCategory>,
    /// Scheduled silent hours per app (e.g. Slack during focus blocks).
    pub silent_rules: Vec<crate::notes::AppSilenceRule>,
    /// Automatically enable Do Not Disturb while a call/meeting app uses your mic or camera.
    pub meeting_auto_dnd: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    /// The Windows key brings the bar and Start over a game all the same.
    pub start_key: bool,
    /// Alt+Tab opens Smoove's window switcher over a game instead of Windows' Alt+Tab.
    pub alt_tab: bool,
    /// Press Ctrl+Alt+Win to lock/unlock the Windows key (mimics Fn+Win on gaming keyboards).
    pub win_lock_key: bool,
    /// Automatically lock the Windows key while a genuine game is focused.
    pub auto_win_lock: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    pub claude: bool,
    pub antigravity: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceCfg {
    /// Opt-in local voice assistant (off until the user enables it and downloads the model).
    pub enabled: bool,
    /// Hold Win, latch Win, or both.
    pub trigger: VoiceTrigger,
    /// Optional Alt+Space fallback shortcut.
    pub alt_space: bool,
    /// Optional offline trigger word (e.g. "Hey Smoove") via ultra-low-CPU WASAPI VAD + local Whisper.
    pub wake_word: bool,
    /// Trigger phrase to listen for when `wake_word` is enabled.
    pub wake_phrase: String,
    /// Allow headless wake-word commands (stop music, volume, timers) during fullscreen apps & games without any overlay.
    pub wake_in_fullscreen: bool,
    /// Local Whisper model quality.
    pub model: VoiceModel,
    /// Recognition language hint.
    pub language: VoiceLang,
    /// Automatically submit after trailing silence or key release.
    pub auto_send: bool,
    /// Execute Smoove/Windows actions directly before falling back to AI.
    pub smart_actions: bool,
    /// Smoothly lower background media to 20% while listening and restore afterwards.
    pub duck_media: bool,
    /// Soft start/stop audio cue (respects DND and mute).
    pub chime: bool,
    /// Read AI answers aloud when you ask a general question via voice.
    pub read_answers: bool,
    /// Speaking engine: built-in Windows voice (instant) or downloadable offline Piper neural voice.
    pub tts_backend: TtsBackend,
    /// Preferred microphone endpoint ID (empty = Windows default input).
    pub input_device: String,
    /// Preferred speaker/headphone endpoint ID (empty = Windows default output).
    pub output_device: String,
}

impl Default for VoiceCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            trigger: VoiceTrigger::Both,
            alt_space: false,
            wake_word: false,
            wake_phrase: "Hey Smoove".into(),
            wake_in_fullscreen: true,
            model: VoiceModel::Fast,
            language: VoiceLang::Auto,
            auto_send: true,
            smart_actions: true,
            duck_media: true,
            chime: true,
            read_answers: true,
            tts_backend: TtsBackend::Windows,
            input_device: String::new(),
            output_device: String::new(),
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            quiet_windows: true,
            win_key: true,
            start_key: StartKey::Win,
            alt_tab: true,
            switcher_style: SwitcherStyle::Previews,
            media_keys: true,
            clips_key: true,
            clips_extras: true,
            fold_key: true,
            win_x_key: true,
            run_key: true,
            lock_keys: true,
            emoji_key: true,
            desktop_menu: true,
            desktop_icons: true,
            file_menu: true,
            explorer_normal_click: true,
            titlebar_menu: false,
            preview_key: true,
            shortcuts_v12: true,
            tips_enabled: true,
            clock: Clock::Auto,
            seconds: false,
            clock_calendar: false,
            clocks: vec![],
            week_starts_monday: true,
            welcomed: false,
            updates: true,
            auto_update: false,
            soft_patches: true,
            suggest: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            glass: Glass::Solid,
            tint: 0.95,
            accent: "#f0f0f0".into(),
            glass_colour: "#111114".into(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            reduce_motion: false,
            marquee: true,
            album_colour: true,
            corners: 1.0,
            match_win: MatchWindows::default(),
            widgets: DesktopWidgets::default(),
        }
    }
}
impl Bar {
    /// The bar of the screen with this name.
    pub fn on(&self, screen: &str) -> &Face {
        self.screens.get(screen).unwrap_or(&self.face)
    }
    /// The same to change it. Without one of its own it is the one of all such screens.
    pub fn on_mut(&mut self, screen: &str) -> &mut Face {
        self.screens.get_mut(screen).unwrap_or(&mut self.face)
    }
    pub fn faces(&self) -> impl Iterator<Item = &Face> {
        std::iter::once(&self.face).chain(self.screens.values())
    }
    pub fn faces_mut(&mut self) -> impl Iterator<Item = &mut Face> {
        std::iter::once(&mut self.face).chain(self.screens.values_mut())
    }
}
impl Face {
    /// Where the strip of StageFlow goes: on the other side of an upright bar, otherwise where it was `chosen` to be.
    pub fn stage_side(&self, chosen: StageSide) -> StageSide {
        match self.edge {
            Edge::Left => StageSide::Right,
            Edge::Right => StageSide::Left,
            Edge::Bottom | Edge::Top => chosen,
        }
    }
    /// On the bar with it, unless it is there. Folders belong beside the apps.
    pub fn put(&mut self, i: Island) {
        if !self.order.contains(&i) {
            let at = self.order.iter().position(|o| *o == Island::Apps).filter(|_| i == Island::Folders).map_or(self.order.len(), |p| p + 1);
            self.order.insert(at, i);
        }
    }
    /// `own`: of one screen, which may do without the clock, the apps and the bell, since others have them.
    fn repair(&mut self, own: bool, apps_inside: bool) {
        let mut seen = std::collections::HashSet::new();
        self.order.retain(|i| seen.insert(*i));
        self.folds.retain(|_, v| v.is_finite());
        for v in self.folds.values_mut() {
            *v = v.clamp(0.0, 1.0);
        }
        // Main Pill is always kept on the bar because it holds Home, Shelf, Camera, SmooveDrop, Phone & media.
        if !self.order.contains(&Island::Pill) {
            let at = self.order.iter().position(|i| *i == Island::Status).map_or(0, |p| p + 1);
            self.order.insert(at.min(self.order.len()), Island::Pill);
        }
        if !own {
            // The apps can move into the pill, but not disappear altogether.
            for (must, at) in [(Island::Status, 0), (Island::Apps, usize::MAX)] {
                if !self.order.contains(&must) && !(must == Island::Apps && apps_inside) {
                    self.order.insert(at.min(self.order.len()), must);
                }
            }
            if !self.order.contains(&Island::Notifications) {
                let after = self.order.iter().position(|i| *i == Island::Pill).map_or(self.order.len(), |p| p + 1);
                self.order.insert(after, Island::Notifications);
            }
        }
        self.pill_size = if self.pill_size.is_finite() { self.pill_size.clamp(0.8, 1.35) } else { 1.0 };
        // Version 0.1.0 kept a factor here.
        self.pill_width = if self.pill_width.is_finite() && self.pill_width >= 10.0 { self.pill_width.clamp(PILL_WIDTH.0, PILL_WIDTH.1) } else { 0.0 };
        self.apps_width = if self.apps_width.is_finite() && self.apps_width >= 10.0 { self.apps_width.clamp(APPS_WIDTH.0, APPS_WIDTH.1) } else { 0.0 };
        self.gap = if self.gap.is_finite() { self.gap.clamp(0.0, MAX_GAP) } else { 8.0 };
        self.edge_gap = if self.edge_gap.is_finite() { self.edge_gap.clamp(0.0, MAX_EDGE_GAP) } else { DEFAULT_EDGE_GAP };
        self.spots.retain(|_, at| at.is_finite());
        let mut seen_placed = std::collections::HashSet::new();
        self.placed.retain(|i| seen_placed.insert(*i));
        // Places from before this was known: the pill is what the others were put around.
        if self.placed.is_empty() && self.spots.contains_key(&Island::Pill) {
            self.placed.push(Island::Pill);
        }
        self.spots.values_mut().for_each(|at| *at = at.clamp(0.0, 1.0));
    }
    /// Turn the pill `a` into `b`, right where it is. If `b` is on the bar already, they change places, so there are never two of
    /// one kind and none gets lost. Returns whether anything changed.
    pub fn switch(&mut self, a: Island, b: Island) -> bool {
        let Some(at) = self.order.iter().position(|i| *i == a).filter(|_| a != b && a.info() && b.info()) else { return false };
        let other = self.order.iter().position(|i| *i == b);
        match other {
            Some(other) => self.order.swap(at, other),
            None => self.order[at] = b,
        }
        // Its own place goes along. Where `b` stood when it was last on the bar means nothing any more.
        let (mine, its) = (self.spots.remove(&a), self.spots.remove(&b).filter(|_| other.is_some()));
        self.spots.extend(mine.map(|x| (b, x)).into_iter().chain(its.map(|x| (a, x))));
        if other.is_none() {
            self.placed.retain(|i| *i != b);
        }
        for i in &mut self.placed {
            *i = if *i == a {
                b
            } else if *i == b {
                a
            } else {
                *i
            };
        }
        true
    }
}
impl Default for Face {
    fn default() -> Self {
        use Island::*;
        Self {
            shown: true,
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Notifications, Apps, Folders, Ai],
            hide: Hide::Covered,
            folded: false,
            folds: BTreeMap::new(),
            reserve_space: true,
            pill_size: 1.0,
            pill_width: 0.0,
            apps_width: 0.0,
            apps_auto_fit: true,
            gap: 8.0,
            edge_gap: DEFAULT_EDGE_GAP,
            free: true,
            spots: BTreeMap::new(),
            placed: vec![],
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        Self {
            face: Face::default(),
            screens: BTreeMap::new(),
            all_screens: true,
            magnify: true,
            magnify_style: MagnifyStyle::Wide,
            icon_hover: false,
            marks: true,
            labels: true,
            show_desktop: true,
            space_hide_others: true,
            space_close_others: false,
            app_scroll_volume: true,
            app_recent: true,
            app_recent_pins: BTreeMap::new(),
            app_recent_hidden: BTreeMap::new(),
            peek: true,
            apps_on: AppsOn::Everywhere,
            window_pairs: true,
            zones: false,
            zones_layout: ZoneLayout::Halves,
            stage: StageConfig::default(),
            locked: false,
            pinned_tray: vec![],
            show_tray_chevron: true,
            launcher: false,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self {
            tabs: HomeTabId::ALL.to_vec(),
            blocks: Block::ALL.to_vec(),
            apps: false,
            search: true,
            app_pins: vec![],
            app_often: true,
            app_skip: vec![],
            clips: false,
            clips_rows: 3,
            lists: true,
            media: true,
            media_disabled: vec![],
            timer: true,
            stash: true,
            todo: true,
            notifications: true,
            calendar: true,
            focus_minutes: 25,
            focus_hide_pills: true,
            pomodoro: true,
            pomodoro_break_minutes: 5,
            show_deadlines: true,
            modes: crate::productivity::ModeSchedule::default(),
        }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        use Control::*;
        Self {
            controls: vec![Network, Bluetooth, Sound, Power, Brightness, Volume, Quiet, Focus, StageManager, Theme, Screenshot, ColorPicker, NightLight, Cast, Accessibility, Tray],
            sizes: BTreeMap::new(),
        }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius, show_on_bar: true }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self {
            style: StartStyle::Pill,
            from: StartFrom::Apps,
            engine: Engine::Google,
            files: true,
            recent: true,
            recent_pins: vec![],
            recent_hidden: vec![],
            all_apps: true,
            ai: None,
            big: true,
            talks: true,
            models: BTreeMap::new(),
            enter: Enter::Web,
            fast: true,
            local_idle: LocalIdle::Short,
            warm: false,
            places: BTreeMap::new(),
        }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            place: AlertPlace::Pill,
            monitor: AlertMonitor::Primary,
            stay_on_primary: false,
            center: NotesPlace::Home,
            sort: NotesSort::ByApp,
            swipe: true,
            codes: true,
            seconds: 6,
            shots: true,
            clips: true,
            muted: vec![],
            muted_categories: vec![],
            silent_rules: vec![],
            meeting_auto_dnd: true,
        }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, start_key: true, alt_tab: true, win_lock_key: false, auto_win_lock: false, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { claude: true, antigravity: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else {
            // Somebody has written it, so this is nobody new.
            let mut c = Config::default();
            c.as_it_was(&toml::Table::new());
            return c;
        };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, recursing into nested tables/arrays so one bad entry
            // never wipes an entire nested section (`bar.spots`, `bar.placed`, `bar.stage`, `look.widgets`, etc.).
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                } else if let Some(sub) = val.as_table() {
                    let mut kept = toml::Table::new();
                    for (sk, sv) in sub {
                        let mut probe_sub = toml::Table::new();
                        probe_sub.insert(sk.clone(), sv.clone());
                        let mut probe = toml::Table::new();
                        probe.insert(key.clone(), toml::Value::Table(probe_sub));
                        if toml::Value::Table(probe).try_into::<T>().is_ok() {
                            kept.insert(sk.clone(), sv.clone());
                        }
                    }
                    if !kept.is_empty() {
                        good.insert(key.clone(), toml::Value::Table(kept));
                    }
                } else if let Some(arr) = val.as_array() {
                    let mut kept = Vec::new();
                    for item in arr {
                        let mut probe = toml::Table::new();
                        probe.insert(key.clone(), toml::Value::Array(vec![item.clone()]));
                        if toml::Value::Table(probe).try_into::<T>().is_ok() {
                            kept.push(item.clone());
                        }
                    }
                    if !kept.is_empty() {
                        good.insert(key.clone(), toml::Value::Array(kept));
                    }
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            quick: section(&t, "quick"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            voice: section(&t, "voice"),
            lan_share: section(&t, "lan_share"),
            qos: section(&t, "qos"),
            camera: section(&t, "camera"),
            phone: section(&t, "phone"),
            shortcuts: section(&t, "shortcuts"),
            wallpaper: section(&t, "wallpaper"),
            gestures: section(&t, "gestures"),
            vpn: section(&t, "vpn"),
            fans: section(&t, "fans"),
            sounds: section(&t, "sounds"),
        };
        if !t.is_empty() {
            c.as_it_was(&t);
        }
        c.repair();
        c
    }
    /// New defaults are for new users. Whoever has used it before, so has a file `t`, keeps what they are used to where it says nothing.
    fn as_it_was(&mut self, t: &toml::Table) {
        let said = |section: &str, key: &str| t.get(section).and_then(|s| s.get(key));
        if said("search", "style").and_then(|v| v.clone().try_into::<StartStyle>().ok()).is_none() {
            self.search.style = StartStyle::Panel;
        }
        if said("search", "big").and_then(|v| v.as_bool()).is_none() {
            self.search.big = false;
        }
        if said("bar", "hide").and_then(|v| v.clone().try_into::<Hide>().ok()).is_none() {
            self.bar.face.hide = Hide::Never;
        }
        // Nobody's Windows changes over night because of an update.
        if said("general", "quiet_windows").and_then(|v| v.as_bool()).is_none() {
            self.general.quiet_windows = false;
        }
        // The sounds have got a place of their own.
        if !t.contains_key("sounds") && self.look.match_win.enabled && self.look.match_win.sounds {
            self.sounds.set = crate::sounds::SoundSet::Smoove;
        }
        self.look.match_win.sounds = false;
        // One-time v1.2 migration: enable Smoove shortcuts & menus for all upgrading users once,
        // while preserving any subsequent user opt-out forever.
        if said("general", "shortcuts_v12").and_then(|v| v.as_bool()) != Some(true) {
            self.general.win_x_key = true;
            self.general.run_key = true;
            self.general.lock_keys = true;
            self.general.emoji_key = true;
            self.general.desktop_menu = true;
            self.general.file_menu = true;
            self.general.preview_key = true;
            self.general.shortcuts_v12 = true;
        }
    }
    pub fn repair(&mut self) {
        self.fans.repair();
        self.wallpaper.repair();
        self.gestures = std::mem::take(&mut self.gestures).sane();
        self.bar.face.repair(false, self.home.apps);
        self.bar.screens.retain(|name, _| !name.trim().is_empty());
        self.bar.screens.values_mut().for_each(|f| f.repair(true, self.home.apps));
        let mut seen_ctrl = std::collections::HashSet::new();
        self.quick.controls.retain(|c| seen_ctrl.insert(*c));
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.05, 0.95) } else { 0.95 };
        self.look.corners = if self.look.corners.is_finite() { self.look.corners.clamp(0.0, 1.0) } else { 1.0 };
        let def_w = DesktopWidgets::default();
        for (w, d) in [(&mut self.look.widgets.clock, &def_w.clock), (&mut self.look.widgets.weather, &def_w.weather), (&mut self.look.widgets.music, &def_w.music)] {
            if !w.x.is_finite() {
                w.x = d.x;
            }
            if !w.y.is_finite() {
                w.y = d.y;
            }
            w.w = if w.w.is_finite() && w.w > 0.0 { w.w.clamp(120.0, 1600.0) } else { d.w };
            w.h = if w.h.is_finite() && w.h > 0.0 { w.h.clamp(60.0, 1200.0) } else { d.h };
        }
        if !self.look.accent.is_empty() && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        if !self.look.glass_colour.is_empty() && Color::parse(&self.look.glass_colour).is_none() {
            self.look.glass_colour.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        self.home.pomodoro_break_minutes = self.home.pomodoro_break_minutes.clamp(1, 60);
        let mut seen = vec![];
        self.home.blocks.retain(|b| {
            !seen.contains(b) && {
                seen.push(*b);
                true
            }
        });
        for (i, b) in Block::ALL.iter().enumerate() {
            if !self.home.blocks.contains(b) {
                self.home.blocks.insert(i.min(self.home.blocks.len()), *b);
            }
        }
        self.home.clips_rows = self.home.clips_rows.clamp(1, 6);
        let mut seen_tabs = vec![];
        self.home.tabs.retain(|t| {
            !seen_tabs.contains(t) && {
                seen_tabs.push(*t);
                true
            }
        });
        if !self.home.tabs.contains(&HomeTabId::Home) {
            self.home.tabs.insert(0, HomeTabId::Home);
        }
        self.qos.clamp();
        // Clean stale AI settings from older versions so upgrades and fresh installs behave predictably.
        self.search.models.retain(|t, m| t.local() && !m.trim().is_empty());
        self.search.places.retain(|_, p| !p.trim().is_empty());
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

/// Portable layout backup bundle (bar, appearance, quick settings, folders, and workspaces).
/// Never includes API keys, tokens, or personal credentials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutBundle {
    pub version: u32,
    pub bar: Bar,
    pub look: Look,
    pub quick: QuickCfg,
    pub folders: Vec<crate::folders::Folder>,
    pub spaces: Vec<crate::spaces::Space>,
}

impl Default for LayoutBundle {
    fn default() -> Self {
        Self { version: 1, bar: Bar::default(), look: Look::default(), quick: QuickCfg::default(), folders: vec![], spaces: vec![] }
    }
}

impl LayoutBundle {
    pub fn from_app(cfg: &Config, folders: &[crate::folders::Folder], spaces: &[crate::spaces::Space]) -> Self {
        Self { version: 1, bar: cfg.bar.clone(), look: cfg.look.clone(), quick: cfg.quick.clone(), folders: folders.to_vec(), spaces: spaces.to_vec() }
    }

    pub fn export_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn import_json(raw: &str) -> Result<Self, String> {
        let mut bundle: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let mut probe = Config { bar: bundle.bar, look: bundle.look, quick: bundle.quick, ..Config::default() };
        probe.repair();
        bundle.bar = probe.bar;
        bundle.look = probe.look;
        bundle.quick = probe.quick;
        Ok(bundle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_screen_can_have_a_bar_of_its_own() {
        let mut c = Config::default();
        c.bar.face.gap = 12.0;
        // Like the others until it has one.
        c.bar.on_mut("B").gap = 14.0;
        assert_eq!((c.bar.on("A").gap, c.bar.on("B").gap), (14.0, 14.0));
        let own = Face { edge: Edge::Right, order: vec![Island::Network, Island::Pill], ..c.bar.face.clone() };
        c.bar.screens.insert("B".into(), own);
        c.bar.on_mut("B").spots.insert(Island::Pill, 0.5);
        c.repair();
        assert_eq!((c.bar.on("A").edge, c.bar.on("B").edge), (Edge::Bottom, Edge::Right));
        assert_eq!(c.bar.on("B").order, [Island::Network, Island::Pill], "others have the clock and the apps");
        assert!(c.bar.on("A").spots.is_empty());
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text), c);
        // What nobody can read does not take the rest along, and the pill is always there.
        let odd = Config::parse("[bar]\ngap = 3.0\n[bar.screens.B]\nedge = \"left\"\norder = [\"network\"]\ngap = nan\n[bar.screens.C]\nedge = \"upwards\"\ngap = 5.0\n");
        assert_eq!((odd.bar.on("A").gap, odd.bar.on("B").edge, odd.bar.on("B").gap), (3.0, Edge::Left, 8.0));
        assert!(odd.bar.on("B").order.contains(&Island::Pill) && odd.bar.on("B").order.len() == 2);
        // A file from before, and one for a version from before: the same names in the same place.
        assert_eq!(Config::parse("[bar]\nedge = \"top\"\n").bar.on("B").edge, Edge::Top);
        assert!(text.contains("free_pills") && !text.contains("face"));
    }

    #[test]
    fn free_pills_defaults_on_for_new_and_upgrading_users_but_respects_explicit_off() {
        assert!(Config::default().bar.face.free);
        assert!(Config::parse("").bar.face.free);
        // Existing user upgrading from older config with `free = false` gets `free_pills = true` once.
        let upgraded = Config::parse("[bar]\nfree = false\n[bar.spots]\npill = 0.5\n");
        assert!(upgraded.bar.face.free);
        assert_eq!(upgraded.bar.face.spots.get(&Island::Pill), Some(&0.5));
        // Once explicitly toggled off, `free_pills = false` persists across restarts.
        let mut off = upgraded;
        off.bar.face.free = false;
        let saved = toml::to_string_pretty(&off).unwrap();
        assert!(saved.contains("free_pills = false"));
        assert!(!Config::parse(&saved).bar.face.free);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"live\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Live, 0.95, "Ola", Size::Normal));
        for must in [Island::Notifications, Island::Apps, Island::Status, Island::Pill] {
            assert_eq!(c.bar.face.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml [").look, Config::default().look);
        // Legacy configs with removed T3/GitHub fields still parse cleanly and keep the rest of bar.order.
        let legacy = Config::parse("[bar]\norder = [\"apps\", \"github\", \"network\", \"status\"]\n[alerts]\nagents = \"all\"\n[feeds]\ngithub = \"octocat\"\n[ai]\nt3 = true\n");
        assert!(legacy.bar.face.order.contains(&Island::Network));
        assert!(legacy.bar.face.order.contains(&Island::Apps));
        assert!(legacy.bar.face.order.contains(&Island::Status));
    }
    #[test]
    fn only_new_users_begin_with_the_big_search() {
        assert!(Config::default().search.big && Config::parse("").search.big);
        assert_eq!(Config::default().search.style, StartStyle::Pill);
        assert_eq!(Config::parse("").search.style, StartStyle::Pill);
        assert!(!Config::parse("[search]\nstyle = \"pill\"\n").search.big);
        assert_eq!(Config::parse("[search]\nstyle = \"pill\"\n").search.style, StartStyle::Pill);
        assert!(!Config::parse("[look]\ntint = 0.5\n").search.big);
        assert_eq!(Config::parse("[look]\ntint = 0.5\n").search.style, StartStyle::Panel);
        let mut c = Config::parse("[look]\ntint = 0.5\n");
        c.search.big = true;
        c.search.style = StartStyle::Pill;
        let round = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(round.search.big && round.search.style == StartStyle::Pill);
    }
    #[test]
    fn windows_is_only_changed_for_new_users() {
        let quiet = |t: &str| Config::parse(t).general.quiet_windows;
        assert!(Config::default().general.quiet_windows && quiet(""));
        assert!(!quiet("[general]\nreplace_taskbar = true\n") && !quiet("[general]\nquiet_windows = 3\n") && quiet("[general]\nquiet_windows = true\n"));
        // As 0.6.4 wrote it, read, saved and read again.
        let mut old: toml::Table = toml::to_string(&Config::default()).unwrap().parse().unwrap();
        old["general"].as_table_mut().unwrap().remove("quiet_windows");
        let c = Config::parse(&old.to_string());
        assert!(!c.general.quiet_windows && !quiet(&toml::to_string(&c).unwrap()));
    }
    #[test]
    fn only_for_new_users_the_bar_hides() {
        let hide = |t: &str| Config::parse(t).bar.face.hide;
        assert_eq!((Config::default().bar.face.hide, hide("")), (Hide::Covered, Hide::Covered));
        assert_eq!(Config::load(Path::new("no such file.toml")).bar.face.hide, Hide::Covered);
        for old in ["[look]\ntint = 0.5\n", "[bar]\nedge = \"top\"\n", "[bar]\nhide = \"sideways\"\n", "not toml ["] {
            assert_eq!(hide(old), Hide::Never, "{old}");
            assert!(!Config::parse(old).general.quiet_windows, "{old}");
        }
        for h in Hide::ALL {
            let mut c = Config::parse("[look]\ntint = 0.5\n");
            c.bar.face.hide = *h;
            assert_eq!(hide(&toml::to_string_pretty(&c).unwrap()), *h);
        }
    }
    #[test]
    fn who_answers_is_kept_and_one_nobody_knows_is_not() {
        use crate::ask::Tool;
        assert_eq!(Config::parse("[search]\nai = \"claude\"\n").search.ai, Some(Tool::Claude), "as older versions wrote it");
        let c = Config::parse("[search]\nai = \"somebody\"\nengine = \"bing\"\n");
        assert_eq!((c.search.ai, c.search.engine), (None, Engine::Bing));
        let mut c = Config::default();
        c.search.models.insert(Tool::Ollama, "llama3.2:3b".into());
        c.search.ai = Some(Tool::GeminiCli);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        let c = Config::load(&p);
        assert_eq!((&c.look, c.bar.face.hide), (&Config::default().look, Hide::Never), "a slip in the file does not make anybody new");
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
    }
    #[test]
    fn alert_place_defaults_to_the_pill_and_parses_all_choices() {
        assert_eq!(Config::default().alerts.place, AlertPlace::Pill);
        assert_eq!(Config::parse("[alerts]\nin_pill = true\n").alerts.place, AlertPlace::Pill);
        assert_eq!(Config::parse("[alerts]\nplace = \"pill\"\n").alerts.place, AlertPlace::Pill);
        assert_eq!(Config::parse("[alerts]\nplace = \"off\"\n").alerts.place, AlertPlace::Off);
        assert_eq!(Config::parse("[alerts]\nplace = \"top-right\"\n").alerts.place, AlertPlace::TopRight);
        assert_eq!(Config::parse("[alerts]\nplace = \"bottom-right\"\n").alerts.place, AlertPlace::BottomRight);
        assert_eq!(Config::parse("[alerts]\nplace = \"top-center\"\n").alerts.place, AlertPlace::TopCenter);
        assert_eq!(Config::parse("[alerts]\nplace = \"bottom-center\"\n").alerts.place, AlertPlace::BottomCenter);
        assert_eq!(Config::parse("[alerts]\nplace = \"invalid\"\n").alerts.place, AlertPlace::Pill);
    }
    #[test]
    fn the_apps_are_always_somewhere() {
        let apps = |t: &str| Config::parse(t).bar.face.order.contains(&Island::Apps);
        assert!(apps("[bar]\norder = [\"pill\", \"status\"]\n"));
        assert!(!apps("[bar]\norder = [\"pill\", \"status\"]\n[home]\napps = true\n"));
        assert!(Config::parse("[bar]\norder = [\"status\"]\n").bar.face.order.contains(&Island::Pill), "main pill stays on the bar");
        let c = Config::parse("[home]\nblocks = [\"calendar\", \"clipboard\", \"clipboard\"]\nclips_rows = 99\n");
        assert_eq!((c.home.blocks.len(), c.home.clips_rows), (6, 6));
        assert_eq!(Config::default().home.blocks, Block::ALL);
    }
    #[test]
    fn shape_and_places_of_the_bar() {
        let d = Config::default();
        assert_eq!((d.look.corners, d.bar.face.gap, d.bar.face.free, d.bar.face.pill_width), (1.0, 8.0, true, 0.0));
        let c = Config::parse("[look]\ncorners = -3.0\n[bar]\ngap = 900.0\nfree_pills = false\npill_width = 0.98\n[bar.spots]\npill = 0.5\napps = 7.0\n");
        assert_eq!((c.look.corners, c.bar.face.gap, c.bar.face.free, c.bar.face.pill_width), (0.0, MAX_GAP, false, 0.0));
        assert_eq!(c.bar.face.spots, BTreeMap::from([(Island::Pill, 0.5), (Island::Apps, 1.0)]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        assert_eq!(Config::parse("[bar]\npill_width = 300.0\n").bar.face.pill_width, 300.0);
        assert_eq!((c.bar.face.placed, d.bar.face.placed), (vec![Island::Pill], vec![]));
    }
    #[test]
    fn custom_shell_options_default_and_round_trip() {
        let def = Config::default();
        assert_eq!((def.alerts.center, def.alerts.swipe, def.search.style, def.bar.icon_hover, def.bar.show_desktop), (NotesPlace::Home, true, StartStyle::Pill, false, true));
        let c = Config::parse(
            "[look]\ntint = 0.08\nglass_colour = \"#0f172a\"\n[bar]\nicon_highlight = true\nshow_desktop = false\n[alerts]\ncenter = \"pill\"\nswipe = false\n[search]\nstyle = \"pill\"\n",
        );
        assert_eq!((c.look.tint, c.look.glass_colour.as_str(), c.bar.icon_hover, c.bar.show_desktop), (0.08, "#0f172a", true, false));
        assert!(!Config::parse("[bar]\nicon_hover = true\n").bar.icon_hover, "off after the update, whatever it was");
        assert_eq!((c.alerts.center, c.alerts.swipe, c.search.style), (NotesPlace::Pill, false, StartStyle::Pill));
    }

    /// What has to be true after every switch.
    fn whole(before: &Bar, after: &Bar, a: Island, b: Island) {
        let both = before.face.order.contains(&b);
        let name = |i: Island| {
            if i == a {
                b
            } else if i == b {
                a
            } else {
                i
            }
        };
        assert_eq!(after.face.order, before.face.order.iter().map(|i| name(*i)).collect::<Vec<_>>(), "everybody else stays where they are");
        assert!(after.face.order.contains(&b) && after.face.order.contains(&a) == both, "{a:?} -> {b:?}");
        let mut seen = std::collections::HashSet::new();
        assert!(after.face.order.iter().all(|i| seen.insert(*i)), "no two of one kind");
        assert_eq!((after.face.spots.get(&b), after.face.spots.get(&a)), (before.face.spots.get(&a), before.face.spots.get(&b).filter(|_| both)), "the place goes along");
        assert!(before.face.spots.iter().filter(|x| *x.0 != a && *x.0 != b).all(|(i, x)| after.face.spots.get(i) == Some(x)));
        let rank = |v: &Bar, i: Island| v.face.placed.iter().filter(|p| both || **p != b || i == b).position(|p| *p == i);
        assert_eq!(after.face.placed.iter().position(|p| *p == b), rank(before, a).filter(|_| before.face.placed.contains(&a)), "and who gives way to whom");
    }
    #[test]
    fn every_pill_can_turn_into_every_other() {
        for a in Island::INFO {
            for b in Island::INFO {
                for both in [false, true] {
                    for old in [false, true] {
                        let mut c = Bar { face: Face { order: vec![Island::Status, a, Island::Pill, Island::Notifications, Island::Apps], free: old, ..Default::default() }, ..Default::default() };
                        if both && a != b {
                            c.face.order.insert(3, b);
                        }
                        c.face.spots = [(a, 0.2), (Island::Pill, 0.5)].into();
                        c.face.placed = vec![Island::Pill, a];
                        if both || old {
                            // From now, or from long ago.
                            c.face.spots.insert(b, 0.9);
                            c.face.placed.insert(0, b);
                        }
                        c.face.placed.dedup();
                        let before = c.clone();
                        assert_eq!(c.face.switch(a, b), a != b);
                        if a == b {
                            assert_eq!(c, before);
                            continue;
                        }
                        whole(&before, &c, a, b);
                        // Back again, and nothing is left of it, except for a place that meant nothing.
                        assert!(c.face.switch(b, a));
                        let mut was = before.clone();
                        if !both {
                            was.face.spots.remove(&b);
                            was.face.placed.retain(|i| *i != b);
                        }
                        assert_eq!(c, was);
                    }
                }
            }
        }
    }
    #[test]
    fn what_is_no_info_pill_stays() {
        let mut c = Bar { face: Face { order: Island::ALL.to_vec(), ..Default::default() }, ..Default::default() };
        let before = c.clone();
        for a in Island::ALL {
            for b in Island::ALL {
                if !(a.info() && b.info()) {
                    assert!(!c.face.switch(*a, *b), "{a:?} {b:?}");
                }
            }
        }
        // One that somebody has switched off meanwhile.
        c.face.order.retain(|i| *i != Island::Cpu);
        assert!(!c.face.switch(Island::Cpu, Island::Disk));
        c.face.order.clone_from(&before.face.order);
        assert_eq!(c, before);
        assert!(Island::INFO.iter().all(|i| !i.fixed()) && Island::ALL.iter().filter(|i| i.info()).count() == Island::INFO.len());
    }
    #[test]
    fn thousands_of_switches_in_a_row_lose_nothing() {
        let mut n = 0x5eed_u64;
        let mut roll = |k: usize| {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            (n >> 16) as usize % k
        };
        let mut c = Config::default();
        c.bar.face.order = vec![Island::Network, Island::Status, Island::Pill, Island::Memory, Island::Notifications, Island::Apps, Island::Ai];
        (c.bar.face.free, c.bar.face.spots) = (true, [(Island::Network, 0.1), (Island::Pill, 0.5), (Island::Memory, 0.7), (Island::Ai, 1.0)].into());
        c.bar.face.placed = vec![Island::Pill, Island::Memory, Island::Network, Island::Ai];
        c.repair();
        let kept = c.bar.face.order.clone();
        for _ in 0..5000 {
            let (a, b) = (Island::INFO[roll(8)], Island::INFO[roll(8)]);
            let before = c.bar.clone();
            if c.bar.face.switch(a, b) {
                whole(&before, &c.bar, a, b);
            } else {
                assert_eq!(c.bar, before);
            }
            // Saved, and read again after a restart.
            let mut again = Config::parse(&toml::to_string(&c).unwrap());
            again.repair();
            assert_eq!(again.bar, c.bar);
            for (at, i) in kept.iter().enumerate().filter(|x| !x.1.info()) {
                assert_eq!(c.bar.face.order[at], *i);
            }
            assert_eq!((c.bar.face.order.len(), c.bar.face.spots.len(), c.bar.face.placed.len()), (kept.len(), 4, 4));
        }
    }

    #[test]
    fn repair_cleans_stale_ai_settings() {
        let old = r#"
[search]
linked = ["chatgpt", "chatgpt"]
linked_default = "claude"
[search.models]
claude = "old-model"
ollama = "llama3"
[search.places]
codex = "   "
claude = "C:\\tools\\claude.exe"
"#;
        let c = Config::parse(old);
        assert!(!c.search.models.contains_key(&crate::ask::Tool::Claude));
        assert_eq!(c.search.models.get(&crate::ask::Tool::Ollama).map(String::as_str), Some("llama3"));
        assert!(!c.search.places.contains_key(&crate::ask::Tool::Codex));
        assert_eq!(c.search.places.get(&crate::ask::Tool::Claude).map(String::as_str), Some("C:\\tools\\claude.exe"));
    }

    #[test]
    fn edge_gap_clamps_and_stage_side_flips_for_vertical_bar() {
        let mut c = Config::parse("[bar]\nedge = \"left\"\nedge_gap = 120.0\n");
        assert_eq!(c.bar.face.edge, Edge::Left);
        assert!(c.bar.face.edge.vertical());
        assert_eq!(c.bar.face.edge_gap, MAX_EDGE_GAP);
        c.bar.stage.side = StageSide::Left;
        assert_eq!(c.bar.face.stage_side(c.bar.stage.side), StageSide::Right);
        c.bar.face.edge = Edge::Right;
        c.bar.stage.side = StageSide::Right;
        assert_eq!(c.bar.face.stage_side(c.bar.stage.side), StageSide::Left);
        c.bar.face.edge = Edge::Bottom;
        assert_eq!(c.bar.face.stage_side(c.bar.stage.side), StageSide::Right);
        let neg = Config::parse("[bar]\nedge_gap = -10.0\n");
        assert_eq!(neg.bar.face.edge_gap, 0.0);
    }

    #[test]
    fn shortcuts_v12_migrates_once_and_respects_opt_out() {
        // Fresh config has all shortcuts on.
        let fresh = Config::default();
        assert!(
            fresh.general.win_x_key
                && fresh.general.run_key
                && fresh.general.lock_keys
                && fresh.general.emoji_key
                && fresh.general.desktop_menu
                && fresh.general.file_menu
                && fresh.general.preview_key
                && fresh.general.shortcuts_v12
        );
        // Old config with them off migrates to on once.
        let upgraded = Config::parse("[general]\nwin_x_key = false\nrun_key = false\ndesktop_menu = false\npreview_key = false\n");
        assert!(upgraded.general.shortcuts_v12);
        assert!(upgraded.general.win_x_key && upgraded.general.run_key && upgraded.general.desktop_menu && upgraded.general.preview_key);
        // Once migrated, toggling any off persists.
        let mut off = upgraded;
        off.general.win_x_key = false;
        off.general.desktop_menu = false;
        let saved = toml::to_string_pretty(&off).unwrap();
        let reloaded = Config::parse(&saved);
        assert!(!reloaded.general.win_x_key && !reloaded.general.desktop_menu);
        assert!(reloaded.general.run_key && reloaded.general.shortcuts_v12);
    }

    #[test]
    fn voice_config_defaults_and_round_trip() {
        let mut c = Config::default();
        assert!(!c.voice.enabled);
        assert_eq!(c.voice.trigger, VoiceTrigger::Both);
        assert!(c.voice.duck_media && c.voice.chime && c.voice.auto_send && c.voice.smart_actions);
        c.voice.enabled = true;
        c.voice.model = VoiceModel::Accurate;
        c.voice.language = VoiceLang::Fr;
        c.voice.input_device = "mic-123".into();
        let saved = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&saved).voice, c.voice);
    }

    #[test]
    fn layout_bundle_roundtrips_cleanly() {
        let mut c = Config::default();
        c.bar.face.edge = Edge::Left;
        c.bar.face.edge_gap = 18.0;
        c.look.corners = 0.75;
        let bundle = LayoutBundle::from_app(&c, &[], &[]);
        let json = bundle.export_json().unwrap();
        let restored = LayoutBundle::import_json(&json).unwrap();
        assert_eq!(restored.bar.face.edge, Edge::Left);
        assert_eq!(restored.bar.face.edge_gap, 18.0);
        assert_eq!(restored.look.corners, 0.75);
    }
}
