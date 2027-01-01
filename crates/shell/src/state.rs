//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::ask::{self, Who};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::shortcuts::{self, Action, Combo};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_core::Rect;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    /// The button a floating bar folds into, in place of the pill.
    Folded,
    Home,
    /// Which apps are in there.
    PillApps,
    /// The same for the bar.
    BarApps,
    Notifications,
    Start,
    /// Which apps are pinned in there.
    StartApps,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// Run a command, file, or URL (Win + R).
    Run,
    /// Emoji and symbol picker (Win + .).
    Emoji,
    /// C4: Smoove Preview — Spacebar QuickLook replacement.
    Preview,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    /// Shut the PC down after a while.
    Shutdown,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// Standalone calendar and weather panel opened from the clock.
    Calendar,
    /// The windows of one app.
    Windows(String),
    /// A custom app folder menu on the bar.
    FolderMenu(u64),
    /// Custom app folders manager.
    Folders,
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    /// The volume of one app, above its icon.
    AppVolume,
    Banner(u64),
    Settings(Page),
    Welcome(u8),
    /// What is kept and what is sent: in short, or all of it.
    Privacy(bool),
    /// Interactive post-update feature tour (`0..tour::STEPS`).
    Tour(u8),
    /// Standalone floating voice pill (`WS_EX_NOACTIVATE`) when Floating Search is closed.
    Voice,
}
impl What {
    /// Start, or the choice of its apps, which takes its place.
    pub fn start(&self) -> bool {
        matches!(self, What::Start | What::StartApps)
    }
}
/// The places that have apps of one's own choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pins {
    Bar,
    Pill,
    Start,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    Add,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    /// What the menu of a window itself offers, for one or for all windows of an app.
    Windows(Vec<isize>),
    StartApp(String),
    PillApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    /// One thing on the File Shelf.
    Shelf(u64),
    /// A recent file shown in Start (can also be pinned or removed from recent).
    RecentFile(String),
    /// A past AI conversation shown under Asked before.
    Talk(u64),
    /// A text in the chat.
    Said(Said),
    /// What fits this pill, and its own settings.
    Pill(Island),
    /// The button of a folded bar.
    Folded,
    /// The main pill, with what it showed when it was clicked. It may show something else by now.
    Main(Pill),
    /// A word from Smoove itself, which no notification stands behind.
    Toast(u64),
    /// The parts of the pill with the clock.
    Weather,
    Quick,
    Keyboard,
    Clock,
    SwitchPill(Island),
    Folder(u64),
    /// Where to put a folder.
    FolderInto(u64),
    FoldersBar,
    /// On an empty place in an open folder.
    FolderInside(u64),
    FolderItem(u64, u64),
    /// What the home icon offers: everything about Smoove and Windows as a whole, and everything of `Power`.
    Home,
    /// Windows' Win + X power-user menu.
    WinX,
    /// B2: Right-click menu on the empty desktop (and its View / Sort / New submenus).
    Desktop,
    DesktopIcon,
    DesktopView,
    DesktopSort,
    DesktopNew,
    /// B3: Right-click menu on selected files/folders or empty folder background in Explorer.
    ExplorerFiles,
    ExplorerBg,
    ExplorerBgNew,
    ExplorerSendTo,
    OpenWith,
    /// Optional right-click menu on a normal window's titlebar.
    Titlebar(isize),
    TitlebarSnap(isize),
    TitlebarMove(isize),
    /// StageFlow: right-click context menu on a side-strip card `(monitor, group_id, app_id, is_multi_window_group)`.
    StageGroup(isize, u64, String, bool),
    Power,
    Stash(u64),
    Note(u64),
    /// A program that may have nothing but its icon in the notification area `(pid, pin_key)`.
    Tray(u32, String),
}

/// Active tab inside the Clipboard popup when `cfg.general.clips_extras` is enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipsTab {
    Clipboard,
    Emoji,
    Kaomoji,
    Symbols,
}
impl ClipsTab {
    pub const ALL: [ClipsTab; 4] = [Self::Clipboard, Self::Emoji, Self::Kaomoji, Self::Symbols];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Look,
    Bar,
    Apps,
    /// StageFlow, Alt + Tab switcher, Snap Zones, Window Pairs, Peek & Workspaces.
    Windows,
    Search,
    Alerts,
    Keys,
    Games,
    /// Unified AI assistants, local models & usage limits.
    Ai,
    /// Phone & Devices: Phone Mirroring, SmooveDrop & Camera Mirror.
    Devices,
    /// Tools & Utilities: Admin Helper, Keep Awake, File Shelf, Network Display & BCU.
    Tools,
    Feeds,
    Privacy,
    /// What no button tells anybody about.
    Hints,
    About,
    /// Writing about a bug. It belongs to the page before.
    Report,
    /// What others wrote. Only with the key.
    Users,
}
impl Page {
    pub const ALL: [Page; 16] = [
        Page::General,
        Page::Look,
        Page::Bar,
        Page::Apps,
        Page::Windows,
        Page::Search,
        Page::Alerts,
        Page::Keys,
        Page::Games,
        Page::Ai,
        Page::Devices,
        Page::Tools,
        Page::Feeds,
        Page::Privacy,
        Page::Hints,
        Page::About,
    ];

    /// Take over from `from` whatever can be changed on this page.
    pub fn copy(self, from: &Config, to: &mut Config) {
        let c = from.clone();
        match self {
            Page::General => {
                (to.general.name, to.general.language, to.general.clock) = (c.general.name, c.general.language, c.general.clock);
                (to.general.seconds, to.general.clock_calendar, to.general.clocks) = (c.general.seconds, c.general.clock_calendar, c.general.clocks);
                (to.general.week_starts_monday, to.general.replace_taskbar) = (c.general.week_starts_monday, c.general.replace_taskbar);
                to.general.quiet_windows = c.general.quiet_windows;
            }
            Page::Devices => {
                to.lan_share = c.lan_share;
                (to.camera, to.phone) = (c.camera, c.phone);
            }
            Page::Tools => {
                (to.qos, to.vpn, to.fans) = (c.qos, c.vpn, c.fans);
                same_place(Island::Vpn, from, to);
                same_place(Island::Fans, from, to);
            }
            // The film that plays has a button of its own.
            Page::Look => (to.look, to.general.size, to.wallpaper.folder) = (c.look, c.general.size, c.wallpaper.folder),
            Page::Bar => {
                // Where the apps live (bar vs inside pill) belongs to `Page::Apps`.
                let apps_on_bar = to.bar.face.order.contains(&Island::Apps);
                let apps_in_pill = to.home.apps;
                (to.bar.face.order, to.bar.face.spots, to.bar.face.placed, to.bar.face.free, to.bar.locked, to.bar.face.gap, to.bar.face.edge_gap) =
                    (c.bar.face.order, c.bar.face.spots, c.bar.face.placed, c.bar.face.free, c.bar.locked, c.bar.face.gap, c.bar.face.edge_gap);
                (to.bar.pinned_tray, to.bar.show_tray_chevron) = (c.bar.pinned_tray, c.bar.show_tray_chevron);
                (to.bar.face.edge, to.bar.all_screens, to.bar.show_desktop) = (c.bar.face.edge, c.bar.all_screens, c.bar.show_desktop);
                (to.bar.face.hide, to.bar.face.reserve_space) = (c.bar.face.hide, c.bar.face.reserve_space);
                (to.bar.screens, to.bar.face.shown) = (c.bar.screens, c.bar.face.shown);
                (to.bar.face.folded, to.bar.face.folds) = (c.bar.face.folded, c.bar.face.folds);
                (to.home, to.bar.face.pill_size, to.bar.face.pill_width) = (c.home, c.bar.face.pill_size, c.bar.face.pill_width);
                to.home.apps = apps_in_pill;
                if !apps_on_bar {
                    to.bar.face.order.retain(|i| *i != Island::Apps);
                }
            }
            Page::Apps => {
                (to.home.apps, to.bar.launcher, to.bar.pins, to.bar.hidden_apps, to.bar.icons) = (c.home.apps, c.bar.launcher, c.bar.pins, c.bar.hidden_apps, c.bar.icons);
                (to.bar.face.apps_width, to.bar.face.apps_auto_fit) = (c.bar.face.apps_width, c.bar.face.apps_auto_fit);
                for (name, f) in &mut to.bar.screens {
                    let c = from.bar.on(name);
                    (f.apps_width, f.apps_auto_fit) = (c.apps_width, c.apps_auto_fit);
                }
                (to.bar.magnify, to.bar.magnify_style, to.bar.icon_hover) = (c.bar.magnify, c.bar.magnify_style, c.bar.icon_hover);
                (to.bar.labels, to.bar.app_scroll_volume, to.bar.marks, to.bar.app_recent, to.bar.apps_on) = (c.bar.labels, c.bar.app_scroll_volume, c.bar.marks, c.bar.app_recent, c.bar.apps_on);
                (to.bar.app_recent_pins, to.bar.app_recent_hidden) = (c.bar.app_recent_pins, c.bar.app_recent_hidden);
                same_place(Island::Apps, from, to);
            }
            Page::Windows => {
                to.bar.stage = c.bar.stage;
                (to.general.alt_tab, to.general.switcher_style) = (c.general.alt_tab, c.general.switcher_style);
                to.bar.space_close_others = c.bar.space_close_others;
                (to.bar.peek, to.bar.window_pairs, to.bar.zones, to.bar.zones_layout, to.bar.space_hide_others) =
                    (c.bar.peek, c.bar.window_pairs, c.bar.zones, c.bar.zones_layout, c.bar.space_hide_others);
            }
            Page::Search => {
                let own = to.search.clone();
                (to.search, to.bar.start_pins) = (c.search, c.bar.start_pins);
                (to.search.ai, to.search.talks, to.search.models, to.search.fast, to.search.local_idle, to.search.warm, to.search.places) =
                    (own.ai, own.talks, own.models, own.fast, own.local_idle, own.warm, own.places);
            }
            Page::Alerts => (to.alerts, to.sounds) = (c.alerts, c.sounds),
            Page::Keys => {
                (to.general.win_key, to.general.start_key, to.shortcuts) = (c.general.win_key, c.general.start_key, c.shortcuts);
                (to.general.media_keys, to.general.clips_key, to.general.clips_extras, to.general.fold_key) = (c.general.media_keys, c.general.clips_key, c.general.clips_extras, c.general.fold_key);
                (to.general.win_x_key, to.general.run_key, to.general.lock_keys) = (c.general.win_x_key, c.general.run_key, c.general.lock_keys);
                to.general.emoji_key = c.general.emoji_key;
                (to.general.desktop_menu, to.general.desktop_icons, to.general.file_menu, to.general.explorer_normal_click, to.general.titlebar_menu) =
                    (c.general.desktop_menu, c.general.desktop_icons, c.general.file_menu, c.general.explorer_normal_click, c.general.titlebar_menu);
                (to.general.preview_key, to.general.shortcuts_v12) = (c.general.preview_key, c.general.shortcuts_v12);
                to.gestures = c.gestures;
            }
            Page::Games => to.games = c.games,
            Page::Ai => {
                (to.search.ai, to.search.talks, to.search.models, to.search.fast, to.search.local_idle, to.search.warm, to.search.places) =
                    (c.search.ai, c.search.talks, c.search.models, c.search.fast, c.search.local_idle, c.search.warm, c.search.places);
                to.ai = c.ai;
                to.voice = c.voice;
                same_place(Island::Ai, from, to);
            }
            Page::Feeds => (to.weather, to.feeds.calendars) = (c.weather, c.feeds.calendars),
            Page::Privacy => to.feeds.clipboard = c.feeds.clipboard,
            Page::About => (to.general.updates, to.general.auto_update, to.general.soft_patches) = (c.general.updates, c.general.auto_update, c.general.soft_patches),
            Page::Hints => (to.general.suggest, to.general.tips_enabled) = (c.general.suggest, c.general.tips_enabled),
            Page::Report | Page::Users => {}
        }
        to.repair();
    }
}

/// On the bar or not, as in `from`. The others stay where they are.
fn same_place(i: Island, from: &Config, to: &mut Config) {
    match (from.bar.face.order.iter().position(|x| *x == i), to.bar.face.order.contains(&i)) {
        (Some(at), false) => to.bar.face.order.insert(at.min(to.bar.face.order.len()), i),
        (None, true) => to.bar.face.order.retain(|x| *x != i),
        _ => {}
    }
}

/// What goes back to how it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Page(Page),
    /// All of it, also what is not on any page.
    All,
}
impl Part {
    pub fn copy(self, from: &Config, to: &mut Config) {
        match self {
            Part::Page(p) => p.copy(from, to),
            Part::All => {
                // Whoever starts afresh still knows the program.
                let welcomed = to.general.welcomed;
                *to = from.clone();
                to.general.welcomed = welcomed;
            }
        }
    }
    pub fn is_default(self, cfg: &Config) -> bool {
        let mut c = cfg.clone();
        self.copy(&Config::default(), &mut c);
        c == *cfg
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    /// In how many minutes the PC shuts down.
    Shutdown,
    /// In how many minutes Keep Awake stops.
    KeepAwake,
    WifiPassword,
    Town,
    /// A place for another clock, and what one of them is called.
    Zone,
    ClockName(u8),
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Accent,
    GlassColour,
    MediaBlock,
    Filter,
    /// The search in what was copied.
    Clips,
    /// The command line in the Run dialog (Win + R).
    Run,
    /// Search inside the Emoji picker (Win + .).
    Emoji,
    SettingsSearch,
    /// Where the VPN shall go.
    VpnSearch,
    /// The name for a new workspace, and another one for an old.
    SpaceName,
    /// The search among all apps, for those in the pill.
    PillApps,
    SpaceRename,
    FolderName,
    FolderItemName,
    FolderItemTarget,
    FolderItemArgs,
    FolderAppSearch,
    /// Inline text reply box inside a notification (`note.uid`, input index).
    NoteReply(u64, u8),
    SmooveDropAlias,
    PhoneIpPort,
    PhoneCode,
    PhoneUnlockPin,
    ReportName,
    ReportText,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeTab {
    #[default]
    Home,
    Shelf,
    Camera,
    SmooveDrop,
    Phone,
}
impl Field {
    /// Room for more than one line, and Enter begins the next.
    pub fn lines(self) -> Option<usize> {
        (self == Field::ReportText).then_some(smooth_core::reports::TEXT)
    }
    /// Masked password/PIN field (hidden bullets, never copied out or exposed to UIA).
    pub fn is_secret(self) -> bool {
        matches!(self, Field::WifiPassword | Field::PhoneUnlockPin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorKind {
    Accent,
    Glass,
}
impl ColorKind {
    pub fn index(self) -> usize {
        match self {
            ColorKind::Accent => 0,
            ColorKind::Glass => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    AppMixer(String),
    Seek,
    PreviewSeek,
    PreviewVolume,
    FilmSeek,
    FilmZoom,
    FilmX,
    FilmY,
    FilmVolume,
    /// The speed of a fan, by its key.
    FanSpeed(u32),
    CurveHeat(u8),
    CurveSpeed(u8),
    FanGuard,
    WarnCpu,
    WarnGpu,
    GestureDistance,
    GestureTap,
    PillSize,
    Corners,
    Tint,
    Gap,
    EdgeGap,
    Shutdown,
    KeepAwake,
    ColorHue(ColorKind),
    ColorSat(ColorKind),
    ColorLit(ColorKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
    Hibernate,
    /// With the update that is waiting for it.
    UpdateRestart,
    UpdateShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Begins the key of a picture that falls into its place.
pub const FALL: &str = "fall:";
/// What was just dropped on the shelf, on its way from the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Falls {
    pub ids: Vec<u64>,
    /// Where it was let go, on the panel.
    pub at: (f32, f32),
    pub landing: bool,
}

/// What can be dragged out into another program.
#[derive(Clone, Debug, PartialEq)]
pub enum Take {
    /// Something from the list of what is kept.
    Kept(u64),
    File(String),
    /// One or more files from File Shelf or multi-select Clipboard.
    Files(Vec<String>),
    Text(String),
    /// An app, to be pinned to the bar.
    App(String),
}

/// Highlighted drop target while dragging files over SmooveDrop or Phone Mirroring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropHighlight {
    SmooveDrop(Option<String>),
    Phone(Option<String>),
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    /// The settings show the bar of this screen.
    BarOf(String),
    /// Open Settings directly on a page, auto-scroll to the named section, and highlight it briefly.
    OpenSetting(Page, &'static str),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    /// Open a recent file with a specific app.
    OpenWith(String, String),
    /// Run a Jump List task shortcut (aumid, target, args, dir).
    JumpTask(String, String, String, String),
    /// Pin or unpin a file in Start's recent list.
    RecentPin(String),
    /// Remove a file from Start's recent list.
    RecentRemove(String),
    /// Remove all files from Start's recent list.
    RecentClear,
    /// Pin or unpin a recent file in an app's right-click menu.
    AppRecentPin(String, String),
    /// Remove a recent file from an app's right-click menu.
    AppRecentRemove(String, String),
    /// Start the 15-second *Match Windows* trial preview.
    MatchTry,
    /// Keep the currently previewed *Match Windows* settings.
    MatchKeep,
    /// Revert the *Match Windows* trial preview immediately.
    MatchRevert,
    /// Pick a folder to tint with Smoove's folder icon (A8).
    MatchFolderPick,
    /// Restore all themed folder icons back to Windows defaults (A8).
    MatchFoldersUndo,
    /// Execute the current Run dialog input (`true` = run as administrator).
    RunExec(bool),
    /// Pick and run a suggestion from the Run dialog (`cmd`, `admin`).
    RunPick(String, bool),
    /// Insert an emoji/symbol into the foreground window without using the clipboard.
    EmojiPick(String),
    /// Switch the Emoji picker category tab.
    EmojiCat(u8),
    /// Switch the Fitzpatrick skin tone (`0..=5`).
    EmojiTone(u8),
    /// B2: Desktop context menu actions.
    DesktopView(os::shell_menu::DesktopIconSize),
    DesktopAutoArrange,
    DesktopToggleIcons,
    DesktopSort(os::shell_menu::DesktopSort),
    DesktopRefresh,
    DesktopPaste,
    DesktopNew(os::shell_menu::NewItemKind),
    DesktopNextWallpaper,
    DesktopWindowsMenu,
    /// Close Smoove's shell menu and open Windows 10's classic right-click menu directly at the same cursor spot.
    ShellWindowsMenu,
    /// Close Smoove's shell menu and open Windows 11's normal modern right-click menu at the same cursor spot.
    ShellWindows11Menu,
    /// B3: Explorer / Desktop icon file context menu actions.
    FilesOpen,
    FilesRunAsAdmin,
    FilesOpenLocation,
    FilesPinToBar,
    FilesOpenWith,
    FilesOpenWithCmd(String),
    FilesInvokeVerb(String),
    FilesCopy(bool),
    FilesCopyPath,
    FilesRename,
    FilesZip,
    FilesSendTo(String),
    FilesProperties,
    FilesRecycle,
    /// Explorer empty folder background actions.
    BgPaste,
    BgNew(os::shell_menu::NewItemKind),
    BgRefresh,
    BgTerminal,
    BgProperties,
    BgInvokeVerb(String),
    /// Titlebar window menu actions.
    TitlebarTopmost(isize),
    TitlebarSnap(isize, os::shell_menu::SnapHalf),
    TitlebarMove(isize, isize),
    /// C4: Smoove Preview actions.
    PreviewOpen,
    PreviewPath(String),
    PreviewOpenWith,
    PreviewShare,
    PreviewPin,
    PreviewClose,
    PreviewStep(i32),
    PreviewPdfPage(i32),
    PreviewZoom(i32),
    PreviewMediaToggle,
    PreviewMediaMute,
    DisableQuickLook,
    /// StageFlow actions.
    StageToggle,
    StageSwitch(isize, u64),
    StageMerge(isize, u64),
    StageSplit(isize),
    StageMinimizeToBar(isize, u64),
    StageCloseGroup(u64),
    StageExclude(String),
    /// Switch the active window's keyboard layout to this `HKL`.
    Keyboard(isize),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    /// One-click end task for a grouped executable row in the Processor / Memory pill: `(exe_path, [(pid, create_time)])`.
    EndExe(String, Vec<(u32, u64)>),
    Window(isize),
    /// Restore a paired group of two windows to their side-by-side / stacked places.
    Pair(isize, isize),
    CloseWindow(isize),
    Command(Vec<isize>, os::wins::Command),
    Media(os::media::Cmd),
    MediaFor(String, os::media::Transport),
    /// Go to the app that plays.
    Player,
    /// A button that a window has under its picture on the taskbar.
    AppButton(isize, u32),
    Timer(i64),
    Focus,
    /// Fold a floating bar, or bring it back.
    Fold,
    TimerPause,
    TimerStop,
    /// Shut the PC down in so many minutes, instead of whenever that was planned before.
    ShutdownIn(i64),
    ShutdownStop,
    /// Narrow the search down.
    Only(Only),
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u64),
    NoteDismiss(u64),
    NoteAction(u64, usize),
    NotePick(u64, String, String),
    NotesClearApp(String),
    NotesClearCategory(smooth_core::notes::NoteCategory),
    NotesGroupToggle(String),
    ToastOpen(u64),
    ToastDismiss(u64),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    NightLight,
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mute,
    MuteApp(String, bool),
    QuickEdit(bool),
    QuickRemove(smooth_core::config::Control),
    QuickAdd(smooth_core::config::Control),
    QuickPinMixer,
    QuickResize(smooth_core::config::Control),
    QuickReset,
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    /// Pin or unpin a system tray icon (`pin_key`) beside Wi-Fi & Volume on the bar.
    TrayPinToggle(String),
    /// Switch active tab inside the Clipboard popup.
    ClipsTab(ClipsTab),
    KaomojiCat(smooth_core::emoji::KaomojiCat),
    SymbolCat(smooth_core::emoji::SymbolCat),
    /// Start/cancel live shortcut capture for Smoove Start hotkey in Settings -> Keys.
    /// Wait for other keys for this one, or stop waiting.
    KeysRecord(Action),
    /// Take these, if nothing speaks against it.
    KeysTry(Action, Combo),
    /// Show what a gesture can do, or hide that.
    GestureOpen(smooth_core::gestures::Gesture),
    GestureRecord(smooth_core::gestures::Gesture),
    /// Show every single sound, or only the set.
    SoundRows,
    /// Show what can be heard for this, or hide that.
    SoundOpen(smooth_core::sounds::SoundEvent),
    SoundPlay(smooth_core::sounds::SoundEvent),
    SoundSet(smooth_core::sounds::SoundSet),
    /// What is heard for this. `None`: what the set has.
    SoundFor(smooth_core::sounds::SoundEvent, Option<smooth_core::sounds::Choice>),
    /// Ask for a file to hear instead.
    SoundPick(smooth_core::sounds::SoundEvent),
    /// Only show what the fingers do, without doing it.
    GestureTry,
    Vpn(crate::vpn::VpnAct),
    Fan(crate::fans::FanAct),
    /// One-click portable layout config export/import (bar, look, quick, folders, spaces).
    ExportLayout,
    ImportLayout,
    /// Convert a file in the background to `TargetFormat`.
    ConvertFile(String, smooth_core::convert::TargetFormat),
    /// Toggle Amphetamine-style Keep Awake (prevents sleep & display dim).
    KeepAwakeToggle,
    /// Enable Keep Awake for `secs` (`0` = turn off; `u64::MAX` = smart Indefinite toggle).
    KeepAwakeFor(u64),
    /// BoringNotch File Shelf actions.
    ShelfAdd,
    ShelfAddPath(String),
    ShelfRemove(u64),
    ShelfClear,
    /// Left-click on Phone Mirroring bar pill: focus open mirror window, launch if connected, or open inside Main Pill.
    PhoneQuickLaunch,
    /// Open a specific BoringNotch tab directly inside the Main Pill.
    OpenInMainPill(HomeTab),
    /// Launch `scrcpy` directly for connected Android device.
    LaunchScrcpy,
    /// Open Windows Camera preview on demand.
    OpenCameraPreview,
    /// Install the one-time silent Admin Helper Scheduled Task (`SmooveAdminHelper`).
    AdminHelperInstall,
    /// Remove the `SmooveAdminHelper` Scheduled Task.
    AdminHelperRemove,
    /// Switch BoringNotch top tab inside the Main Pill (`Home | Camera | SmooveDrop | Phone`).
    HomeTab(HomeTab),
    /// SmooveDrop (LocalSend v2) actions.
    SmooveDropRefresh,
    SmooveDropFixFirewall,
    SmooveDropRenameToggle,
    SmooveDropQr(Option<smooth_core::lanshare::StoreLink>),
    SmooveDropSendPick(String),
    /// Send files staged via drag-and-drop to a specific SmooveDrop peer (or pick files if none staged).
    SmooveDropPeerSend(String),
    SmooveDropClearStaged,
    SmooveDropSendClipboard(String),
    SmooveDropOfferRespond(String, bool),
    SmooveDropCancel(String),
    SmooveDropOpenFolder(String),
    /// Camera Mirror controls.
    CameraFlip,
    CameraNext,
    /// Bundled Android Phone Mirroring controls.
    PhoneRefresh,
    PhoneLaunch(Option<String>),
    PhoneWirelessToggle,
    PhonePair,
    PhoneConnect,
    PhoneUsbToWifi(String),
    PhoneMdnsConnect(String, bool),
    PhoneUnlockToggle,
    PhoneUnlockSend(String),
    PhoneKey(String, u32),
    PhoneNotifications(String),
    PhonePushFiles(String),
    PhoneResize(os::scrcpy::MirrorSize),
    PhoneShortcutsToggle,
    PhoneGuideToggle,
    PhoneCycleFps,
    PhoneCycleBitrate,
    PhoneCycleRes,
    PhoneSetRes(u16),
    PhoneSetBitrate(u8),
    PhoneSetFps(u8),
    PhoneToggleAudio,
    PhoneToggleScreenOff,
    PhoneToggleStayAwake,
    PhoneToggleTop,
    /// Explorer-style multi-select clipboard actions (`Ctrl+Click` / `Shift+Click`).
    ClipSelect(u64, bool, bool),
    ClipsMultiPaste,
    ClipsMultiCopy,
    ClipsMultiPin,
    ClipsMultiDelete,
    ClipsClearSelection,
    /// Deep uninstall with leftover cleanup via privately downloaded Bulk Crap Uninstaller (BCU).
    DeepUninstall(String),
    /// Start a 25-minute Pomodoro focus session directly.
    PomodoroStart,
    /// Toggle Focus Mode (hides non-task pills on the bar).
    FocusModeToggle,
    Wallpaper(String),
    Film(crate::live::Reel),
    ScreenDay(i64),
    Url(String),
    /// Open an OAuth sign-in URL via `jobs::open_oauth_url` (Edge on Parallels) without closing Settings.
    OpenOAuth(String),
    Reveal(String),
    Copy(String),
    /// Another clock: its time zone, and what to call it.
    AddClock(String, String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    /// Toggle whether first-run welcome should install Smoove to `%LOCALAPPDATA%\Programs\Smoove`.
    ToggleInstall,
    /// Copy Smoove to `%LOCALAPPDATA%\Programs\Smoove` and hand over to the installed copy.
    Install,
    ClaudeSetup,
    /// Force an immediate refresh of all AI limits sources.
    LimitsRefresh,
    /// Ask an AI, or only get ready to when there is no question yet.
    Ask(smooth_core::ask::Who, String),
    /// The same with the usual one. Where there is none yet, the user chooses.
    AskUsual(String),
    /// This one from now on, and what stands in the field right away.
    AskChoose(smooth_core::ask::Who),
    /// Something else, to the same one.
    AskNew,
    /// What was asked before, one of these, and to forget it.
    AskPast,
    AskTalk(u64),
    AskPin(u64),
    AskForget(u64),
    /// All of it; `true` once that has been asked.
    AskForgetAll(bool),
    /// Look once more which ones there are.
    AskLook,
    /// Show where one is that was not found.
    AskPlace,
    /// Immediately unload any warm local Ollama model from VRAM/RAM.
    AskUnload,
    /// Put all warm AI engines (cloud warm session + local models) to sleep immediately.
    AiSleepAll,
    /// Search or ask right where the pill has opened.
    SearchHere,
    /// Back to what it said last.
    AskShow,
    AskAgain,
    AskStop,
    AskCopy,
    /// Text that is there to be read, and can be marked.
    AskText(Said),
    /// Only what is marked, all of one text, and to mark all of it.
    AskCopyMarked,
    AskCopyText(Said),
    AskMark(Said),
    /// Back to the search.
    AskLeave,
    AskLogin(smooth_core::ask::Tool),
    /// Install a CLI assistant in the background with in-app progress and direct browser sign-in.
    AskInstall(smooth_core::ask::Tool),
    /// Cancel an active in-app AI CLI install or browser sign-in.
    AskSetupCancel(smooth_core::ask::Tool),
    /// Ask for a new version now.
    LookForUpdate,
    /// Turn a pill into another one, or let them change places.
    SwitchPill(Island, Island),
    ReportBug,
    ReportAttach,
    ReportDetach(usize),
    ReportSend,
    /// Look what has come in; `true`: older ones as well.
    Inbox(bool),
    InboxOpen(String),
    InboxSave(String, usize),
    InboxAsk(Option<String>),
    InboxDelete(String),
    CopyText(String),
    /// The window of the settings.
    Minimize,
    Update,
    ColorPicker,
    ToggleColorPicker(ColorKind),
    PickScreenColor(ColorKind),
    SettingsQuery(String),
    /// Back to how it came; everything at once only after it has asked.
    Reset(Part),
    ResetAsk(bool),
    ResetUndo(Part),
    ChooseMediaBlock,
    ShowDesktop,
    PillPin(String),
    PillSkip(String),
    /// Move the line of apps by that many.
    Strip(i32),
    SpaceOpen(u64),
    /// Save what is open in its place.
    SpaceUpdate(u64),
    SpaceRename(Option<u64>),
    /// And whether the question has been answered.
    SpaceDelete(u64, bool),
    SpaceKeep,
    SpaceCancel,
    SpacesShowOnBar,
    FolderPage(usize),
    /// In the open menu, go to this folder.
    FolderEnter(u64),
    FolderLaunch(u64, u64, bool),
    FolderCreate,
    FolderCreateIn(u64),
    FolderParent(u64, u64),
    FolderLayout(u64, smooth_core::folders::FolderLayout, u8, u8),
    FoldersShowOnBar,
    FolderSelect(u64),
    FolderDelete(u64),
    FolderMove(u64, isize),
    FolderView(u64, smooth_core::folders::FolderView),
    FolderIcon(u64, String),
    FolderChooseIcon(u64),
    FolderItemStartAdd(bool),
    FolderItemAddApp(u64, String),
    FolderItemAddTarget(u64, String, String),
    FolderItemToggleManual,
    FolderSearchMode(smooth_core::folder_search::SearchMode),
    FolderIndexRefresh,
    FolderItemBrowse(u64),
    FolderItemEdit(u64, Option<u64>),
    FolderItemSave(u64),
    /// Up or down among everything in the folder.
    FolderEntryMove(u64, smooth_core::folders::EntryId, isize),
    FolderItemRemove(u64, u64),
    FolderItemChooseIcon(u64, u64),
    FolderItemResetIcon(u64, u64),
    TourSkip,
    /// Go through some of its pages, or open the page of one feature.
    TourGo(Round),
    TourShow(&'static str),
    /// Try what page number so and so is about, on the real bar; then go on, or take back what was changed.
    TourTry(u8),
    TryOn,
    TryUndo,
    HintNever(smooth_core::habits::Habit),
    HintsForget,
    PrivacyAccept,
    /// Ask before something that was saved is deleted.
    WipeAsk(Option<Wipe>),
    Wipe(Wipe),
    /// Voice assistant controls.
    VoiceToggle,
    VoiceStop,
    VoiceCancel,
    VoiceDownload,
    VoiceDownloadCancel,
    VoiceDeleteData,
    VoiceRefreshDevices,
    VoiceUndo,
    /// Speaking (TTS) download & playback controls.
    TtsDownload,
    TtsDownloadCancel,
    TtsDeleteData,
    TtsTest,
    TtsStop,
    /// Periodic hidden-feature & shortcut tips.
    TipOpen(usize),
    TipNever,
    /// One-time "What do you want on your bar?" upgrade prompt.
    BarPromptKeep,
    BarPromptChoose,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}
impl Hit {
    /// Whether both lead to the same.
    pub fn same(&self, o: &Hit) -> bool {
        (&self.title, &self.sub, self.kind) == (&o.title, &o.sub, o.kind)
    }
}

/// One of the texts in a chat: the question of a turn, or what stands under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub chat: u64,
    pub turn: usize,
    pub question: bool,
}
/// What is being talked about with an AI in the search.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    /// Its number among those that are kept, or 0.
    pub id: u64,
    /// Monotonic runtime session id (never 0) so warm cloud processes stay bound to one chat.
    pub session_id: u64,
    pub tool: smooth_core::ask::Tool,
    /// The model it began with, and goes on with. Empty: whichever the program has.
    pub model: String,
    /// The last one is the one being asked, unless `stage` is `Ready`.
    pub turns: Vec<smooth_core::ask::Turn>,
    pub stage: Asked,
}
impl Chat {
    pub fn who(&self) -> smooth_core::ask::Who {
        smooth_core::ask::Who::of(self.tool, &self.model)
    }
}
/// What the search is narrowed down to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Only {
    #[default]
    All,
    Apps,
    Files,
    Media,
}
impl Only {
    pub const ALL: [Only; 4] = [Only::All, Only::Apps, Only::Files, Only::Media];
    /// What to ask the index for. `None`: files are no part of it, or only by the way.
    pub fn files(self) -> Option<os::files::Which> {
        match self {
            Only::All | Only::Apps => None,
            Only::Files => Some(os::files::Which::Files),
            Only::Media => Some(os::files::Which::Media),
        }
    }
}
/// What the search shows instead of results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AskView {
    #[default]
    Talk,
    /// Who is to answer?
    Who,
    /// What was asked before.
    Past,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Ready,
    Busy(smooth_core::ask::Stage),
    Failed(smooth_core::ask::Why),
}
impl Asked {
    pub fn busy(&self) -> bool {
        matches!(self, Asked::Busy(_))
    }
}

/// What was saved, in the pieces it can be deleted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wipe {
    Lists,
    Clipboard,
    Notes,
    Screen,
    Talks,
    Groups,
    Faults,
    /// What was counted for the suggestions.
    Habits,
    /// Downloaded local Whisper voice engine & models.
    Voice,
    All,
}
impl Wipe {
    pub const EACH: [Wipe; 9] = [Wipe::Lists, Wipe::Clipboard, Wipe::Notes, Wipe::Screen, Wipe::Talks, Wipe::Groups, Wipe::Faults, Wipe::Habits, Wipe::Voice];
}
impl State {
    /// A text that names shortcuts, with the keys they have now. Empty if it was only about keys that are gone.
    pub fn keyed<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        shortcuts::reworded(&self.cfg, text)
    }
    /// Whether the text that is in this version was accepted.
    pub fn privacy_known(&self) -> bool {
        self.privacy.0 >= smooth_core::privacy::VERSION
    }
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// The PC is going to be shut down.
#[derive(Clone, Debug)]
pub struct Shutdown {
    /// Seconds.
    pub total: i64,
    pub ends: Instant,
    pub warned: bool,
}
impl Shutdown {
    pub fn left(&self) -> Duration {
        self.ends.saturating_duration_since(Instant::now())
    }
    pub fn close(&self) -> bool {
        self.left().as_secs() < smooth_core::shutdown::CLOSE as u64
    }
}

pub const MAX_TOASTS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct AppMixer {
    pub app: String,
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    pub until: Instant,
    pub from: Rect,
    pub monitor: isize,
}

/// A tile being dragged while the quick settings are edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickDrag {
    pub ctrl: smooth_core::config::Control,
    /// In the coordinates of the body.
    pub pos: (f32, f32),
    /// From the corner of the tile to where it was grabbed.
    pub grab: (f32, f32),
}

/// Something the pill or a banner says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub seq: u64,
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
    /// Optional replace-in-place key for Smoove's own status/toggle/progress toasts so repeated
    /// toggles never stack, while real incoming app/person notifications (`None`) still stack.
    pub replace_key: Option<&'static str>,
    /// Optional progress bar fraction (`0.0..=1.0`) for progress notifications.
    pub progress: Option<f32>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// What is new, for a version that is not here yet. It can be fetched right there.
    Offer,
    /// What is new, for this one.
    Update,
    /// Nowhere: it was about a crash.
    Crash,
    /// Somebody wrote about a bug.
    Users,
    /// The PC is about to be shut down.
    Shutdown,
    /// The film at this path.
    Clip(String),
    /// The introduction: this card belongs to a page that is being tried.
    Try,
    /// A quicker way for something that is done often.
    Hint(smooth_core::habits::Habit),
    /// A Smoove toggle/status/progress notification that replaces itself in place.
    SelfToggle,
    /// Voice action completed with a 1-click Undo button.
    VoiceUndo,
    /// Voice needs setup/model download (opens Settings → AI).
    VoiceSetup,
    /// Periodic hidden-feature / shortcut tip with "Check it out" & "Never show again".
    Tip(usize),
    /// One-time "What do you want on your bar?" prompt for upgrading users (5 s guard on Choose now).
    BarPrompt,
}

/// Which pages of the introduction somebody goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Short,
    New,
    All,
    Chapter(u8),
    /// Dedicated 8-step illustrated ELI5 StageFlow guide.
    StageFlow,
}

/// One tile inside Alt+Tab when StageFlow is active.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchStage {
    /// A StageFlow group on `monitor` (1 or more bundled windows, back-to-front).
    Group { monitor: isize, group_id: u64, windows: Vec<isize> },
    /// A floating/excluded window not owned by any StageFlow group.
    Floating(isize),
}
/// A page of it that is being tried on the real bar.
#[derive(Clone, Debug)]
pub struct Trying {
    pub id: &'static str,
    pub page: u8,
    /// Where the ring is.
    pub real: Option<Island>,
    pub seq: u64,
    pub done: bool,
    /// The bar as it was, and how loud an app was.
    pub was: Box<smooth_core::config::Bar>,
    pub volume: Option<(String, f32)>,
}
impl State {
    /// Whether trying has changed something that can be put back.
    fn try_changed(&self) -> bool {
        self.trying.as_ref().is_some_and(|t| {
            let mut was = (*t.was).clone();
            was.face.folded = self.cfg.bar.face.folded;
            was.screens.iter_mut().for_each(|(n, f)| f.folded = self.cfg.bar.on(n).folded);
            t.volume.is_some() || was != self.cfg.bar
        })
    }
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    /// A soft patch that waits for nobody to be there.
    pub patch: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    Lock,
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Shutdown,
    Media,
    Next(usize),
    Idle,
}

/// Live status of the persistent cloud Warm AI session (`Claude` / `Antigravity`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WarmStatus {
    #[default]
    Off,
    Warm(smooth_core::ask::Tool),
    PausedInGame,
}

/// Live state for an in-app AI CLI installation or browser sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSetupState {
    pub phase: smooth_core::ask::SetupPhase,
    pub pct: u8,
    pub detail: String,
    pub url: Option<String>,
    pub code: Option<String>,
}

/// Live state of Smoove's local voice assistant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VoicePhase {
    #[default]
    Idle,
    Listening {
        latched: bool,
    },
    Thinking,
    Done(String),
    Error(String),
}

impl VoicePhase {
    pub fn active(&self) -> bool {
        !matches!(self, Self::Idle)
    }
    pub fn listening(&self) -> bool {
        matches!(self, Self::Listening { .. })
    }
}

/// Live state of local Whisper model download.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceDownload {
    pub active: bool,
    pub pct: f32,
    pub detail: String,
    pub error: Option<String>,
}

/// Reversible last voice action for 1-click Undo.
#[derive(Clone, Debug, PartialEq)]
pub enum VoiceUndo {
    RemoveLastTodo,
    RemoveLastEvent,
    ToggleNightLight,
    ToggleDnd,
    ToggleStage,
    StopTimer,
    RestoreVolume(f32),
}

/// Waiting for new keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recording {
    pub action: Action,
    /// Pressed, but there is something to say first.
    pub about: Option<(Combo, Trouble)>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    Taken(Action),
    Refused(shortcuts::No),
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// Something is held between the icons, and has a place there until it is let go or moves on.
    pub pin_try: Option<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub media_sources: Vec<String>,
    pub media_controls: Vec<os::media::MediaControls>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub night_light: bool,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,
    /// Highest-bandwidth non-noise user app (> 1 MB/s sustained), populated while Network flyout is open.
    pub net_top: Option<os::stats::NetApp>,
    /// Up to 5 active network-using apps, populated while the Network flyout is open.
    pub net_apps: Vec<os::stats::NetApp>,
    pub vpn: crate::vpn::Vpn,
    pub fans: crate::fans::Fans,
    /// True when the one-time `SmooveAdminHelper` scheduled task is ready (or running elevated).
    pub admin_helper: bool,
    /// True while pointer hovers inside CPU/Memory/Network pill so row ordering freezes in place.
    pub stats_pill_hovered: bool,
    /// Snapshot of exe order (lowercase) frozen on hover in CPU/Memory pills.
    pub frozen_proc_order: Vec<String>,
    /// Snapshot of exe order (lowercase) frozen on hover in Network pill.
    pub frozen_net_order: Vec<String>,
    /// Active BoringNotch tab inside the Main Pill (`Home | Camera | SmooveDrop | Phone`).
    pub home_tab: HomeTab,
    /// SmooveDrop (LocalSend v2) live peer list, incoming offer, active transfer, QR view, and error.
    pub lan_peers: Vec<smooth_core::lanshare::Peer>,
    pub lan_staged: Vec<String>,
    pub lan_offer: Option<smooth_core::lanshare::IncomingOffer>,
    pub lan_transfer: Option<smooth_core::lanshare::LanTransfer>,
    pub lan_qr: Option<smooth_core::lanshare::StoreLink>,
    pub lan_renaming: bool,
    pub lan_error: String,
    /// Live Camera Mirror devices, selected index, latest Direct2D frame, and error.
    pub camera_devices: Vec<os::camera::CameraDevice>,
    pub camera_index: usize,
    pub camera_frame: Option<Rc<Bitmap>>,
    pub camera_error: String,
    /// Bundled Android Phone Mirroring devices, preset, and pairing UI state.
    pub adb_devices: Vec<os::scrcpy::AdbDevice>,
    pub phone_wireless_open: bool,
    pub phone_status: String,
    /// Connected Xbox / DualSense / DualShock / Switch Pro controllers & battery levels.
    pub controllers: Vec<os::controllers::ControllerInfo>,
    /// Live active partial downloads in the user's Downloads folder (populated only while relevant).
    pub active_downloads: Vec<os::downloads::ActiveFileDownload>,
    /// Smoothed progress velocity per app id for live ETA on any taskbar-progress app.
    pub progress_vel: HashMap<String, smooth_core::downloads::ProgressVelocity>,

    pub note_store: smooth_core::notes::NoteStore,
    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub note_picks: HashMap<(u64, String), String>,
    pub notes_collapsed: HashSet<String>,
    pub toasts: Vec<Toast>,
    toast_seq: u64,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    /// A game is in front.
    pub playing: bool,
    pub volume_until: Option<Instant>,
    /// Brief Caps Lock / Num Lock pill indicator: `(is_caps, is_on, until)`.
    pub lock_pill: Option<(bool, bool, Instant)>,
    /// Loaded Win + X power-user shortcut groups.
    pub winx: Vec<Vec<os::winx::WinXEntry>>,
    /// Run dialog (Win + R) history, selection, and last error.
    pub run_history: smooth_core::run::RunHistory,
    pub run_selected: usize,
    pub run_error: String,
    /// Emoji picker (Win + .) history, category, and selection.
    pub emoji_history: smooth_core::emoji::EmojiHistory,
    pub emoji_cat: u8,
    pub emoji_selected: usize,
    /// B2: Last desktop view state & raw screen click point `(x, y)` for *Show Windows menu*.
    pub desktop_state: os::shell_menu::DesktopState,
    pub desktop_click: (i32, i32),
    pub shell_click: (i32, i32),
    /// B3: Selected files, current folder, Explorer handle, and discovered third-party verbs/apps for shell menus.
    pub explorer_files: Vec<String>,
    pub explorer_dir: String,
    pub explorer_hwnd: isize,
    pub shell_verbs: Vec<smooth_core::shell_verbs::ShellVerb>,
    pub open_with_apps: Vec<smooth_core::shell_verbs::OpenWithApp>,
    pub desktop_icon_selected: bool,
    pub titlebar_topmost: bool,
    /// C4: Smoove Preview active file payload, decoded bitmap, file list, zoom, pin, audio playback, QuickLook conflict status.
    pub preview: Option<smooth_core::preview::PreviewPayload>,
    pub preview_image: Option<Rc<Bitmap>>,
    pub preview_list: Vec<String>,
    pub preview_idx: usize,
    pub preview_zoom: f32,
    pub preview_pinned: bool,
    pub preview_playing: bool,
    pub preview_media_pos: u64,
    pub preview_media_dur: u64,
    pub preview_media_muted: bool,
    pub preview_media_vol: f32,
    pub preview_media_error: Option<String>,
    pub quicklook: os::preview::QuickLookStatus,
    pub app_mixer: Option<AppMixer>,
    pub app_mixer_pending: Option<(String, String, Rect, isize)>,
    /// Tasks and recent files loaded for the open right-click menu of an app.
    pub jump_list: Option<(String, os::jump::JumpList)>,
    pub kbd_layouts: Vec<smooth_core::kbd::Layout>,
    pub kbd_current: Option<isize>,
    /// Primary monitor handle, total active monitor count, and attached monitor geometry (for StageFlow monitor map).
    pub primary_monitor: isize,
    /// The screen whose bar the settings show; empty for the one all share.
    pub bar_of: String,
    /// The screens that are there, with the names that stay the same when they are plugged in again.
    pub named: Vec<(isize, String)>,
    pub monitor_count: usize,
    pub monitors: Vec<os::util::Monitor>,
    /// Remembered pairs of tiled windows (kept in memory only, up to 5).
    pub pairs: Vec<smooth_core::pairs::Pair>,
    /// Active 15-second *Match Windows* trial: `(previous_settings, seconds_left)`.
    pub match_try: Option<(smooth_core::config::MatchWindows, u8)>,
    /// Number of folders currently using Smoove's folder icon (A8).
    pub match_folders: usize,
    pub quick_edit: bool,
    pub quick_drag: Option<QuickDrag>,
    /// The window of the settings, or 0.
    pub desk: isize,
    /// For a picture: nothing is left to the compositor.
    pub flat: bool,
    /// The slider that is being dragged, and where the pointer is on it. It shows that, and not its value: many go in steps.
    pub sliding: Option<(Slide, f32)>,
    /// The island on the pointer, for which the others make room.
    pub lead: Option<Island>,
    /// The same one while it is carried over the others, and the screen where that happens.
    pub glide: Option<(isize, smooth_core::layout::Glide<Island>)>,
    /// The apps used the most, and how far the line of apps in the pill has been scrolled.
    pub often: Vec<String>,
    pub strip_at: usize,
    pub report: crate::mail::Draft,
    pub inbox: crate::mail::Inbox,
    /// What a report says about this copy.
    pub about: Vec<String>,
    pub tray: Vec<os::tray::Icon>,
    /// What windows offer under their picture, such as mute and deafen in a call.
    pub app_buttons: HashMap<isize, Vec<os::buttons::Button>>,
    /// How far windows are with something, and the picture they want on their icon.
    pub marks: HashMap<isize, (os::buttons::Mark, Option<Rc<Bitmap>>)>,
    /// Process executable path for progress-reporting HWNDs (catches child/secondary progress dialogs).
    pub mark_exes: HashMap<isize, String>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub spaces: Vec<smooth_core::spaces::Space>,
    /// The workspace that was opened or saved last.
    pub space_now: Option<u64>,
    /// Live workspace restore progress: `(space_id, placed, total)`.
    pub space_bringing: Option<(u64, usize, usize)>,
    /// The one being renamed, and the one about to be deleted.
    pub space_edit: Option<u64>,
    pub space_doomed: Option<u64>,
    pub folders: Vec<smooth_core::folders::Folder>,
    pub active_folder: Option<u64>,
    /// The folder in `active_folder` whose contents its menu shows, if not its own.
    pub folder_at: Option<u64>,
    /// The folder that what is being dragged would go into.
    pub folder_into: Option<u64>,
    pub folder_page: usize,
    pub folder_selected: Option<usize>,
    pub folder_edit: Option<u64>,
    pub folder_item_edit: Option<u64>,
    pub folder_adding_item: bool,
    pub folder_manual_form: bool,
    pub folder_search_mode: smooth_core::folder_search::SearchMode,
    pub folder_index: Vec<smooth_core::folder_search::IndexedEntry>,
    pub folder_index_at: i64,
    pub folder_indexing: bool,
    pub folder_search_extra: Vec<smooth_core::folder_search::IndexedEntry>,
    pub folder_search_query: String,
    pub folder_search_selected: usize,
    /// The settings from before a part of them went back to default, the last ones at the end.
    pub before_reset: HashMap<Part, Vec<Config>>,
    /// Since when it is being asked whether to reset everything.
    pub reset_ask: Option<Instant>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    /// Which of them is on the desktop.
    pub wallpaper_now: String,
    pub films: crate::live::Films,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,
    pub shutdown: Option<Shutdown>,
    /// The PC can hibernate; an update waits for a restart. Looked at when a menu with them opens.
    pub can_hibernate: bool,
    pub update_waits: bool,
    /// The other clocks: what they are called, and how many seconds they are ahead of here.
    pub places: Vec<(String, i64)>,
    /// All time zones while one is being looked for, and those that fit what was typed.
    pub zones: Vec<(String, String)>,
    pub zone_hits: Vec<(usize, String)>,
    /// The time that is set in its panel, in minutes.
    pub shutdown_pick: i64,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// The AI tools on this computer.
    pub ai: Vec<smooth_core::ask::Tool>,
    /// The apps of those who make them, which are here but cannot answer.
    pub ai_apps: Vec<(smooth_core::ask::Tool, &'static str)>,
    /// Somebody has asked to look for them again, and wants to know what was found.
    pub ai_looked: bool,
    /// Active in-app CLI install / browser OAuth sign-in progress per tool.
    pub ai_setup: BTreeMap<smooth_core::ask::Tool, AiSetupState>,
    /// Live status of the optional persistent Warm AI session.
    pub warm_status: WarmStatus,
    pub chat: Option<Chat>,
    /// What is marked in it: from which character to which one.
    pub ask_mark: Option<(Said, usize, usize)>,
    /// The search shows the chat instead of results, or what belongs to it.
    pub chatting: bool,
    pub ask_view: AskView,
    /// The empty search offers to go back to what was answered last.
    pub last_answer: bool,
    pub only: Only,
    /// Files are being looked for, and there may be more.
    pub finding: bool,
    /// All that was asked before.
    pub talks: smooth_core::ask::Talks,
    /// Whether it is being asked to forget all of it.
    pub talks_doomed: bool,
    /// The privacy text that was accepted, and when.
    pub privacy: (u32, i64),
    /// Nothing has been answered yet, and nothing in Windows is touched.
    pub new_here: bool,
    /// The introduction: the pages of this round and of all those before, whether it is more than a chapter, whether it
    /// came with a new version, and how far the picture is.
    pub tour: Vec<&'static str>,
    pub seen: Vec<String>,
    pub tour_whole: bool,
    pub tour_new: bool,
    pub beat: u8,
    pub trying: Option<Trying>,
    /// Asked whether this may be deleted.
    pub wipe: Option<Wipe>,
    /// The models of the programs on this computer, for those that are running.
    pub models: BTreeMap<smooth_core::ask::Tool, Vec<String>>,
    /// Dynamic size/quant metadata per local model (from Ollama `/api/tags` & LM Studio `/api/v1/models`).
    pub model_meta: BTreeMap<smooth_core::ask::Tool, Vec<smooth_core::ask::ModelMeta>>,
    /// Live resident VRAM/RAM for currently warm Ollama models (from `/api/ps`).
    pub model_live: Vec<smooth_core::ask::LiveModelUsage>,
    /// Dedicated GPU VRAM in bytes (one-shot DXGI probe) for VRAM vs RAM classification.
    pub gpu_vram: u64,
    /// The search has taken the place of the open pill, and goes back to it.
    pub here: bool,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    /// StageFlow Alt+Tab entries (populated instead of `switch` when StageFlow is active).
    pub switch_stages: Vec<SwitchStage>,
    /// True for the entire lifetime of a StageFlow Alt+Tab session (even while a filter matches 0 stages).
    pub switch_stage_mode: bool,
    /// What Show Desktop has hidden, front to back.
    pub desktop_saved: Vec<os::wins::Snapshot>,
    /// Those that refused to be minimised.
    pub desktop_stubborn: Vec<isize>,
    /// Windows still to be placed again, and how many times.
    pub desktop_placing: Vec<os::wins::Snapshot>,
    pub desktop_snap_passes: u8,
    pub monitor: isize,
    pub claude_ready: bool,
    pub autostart: bool,
    /// Running outside `%LOCALAPPDATA%\Programs\Smoove\smoove.exe` and eligible to install there.
    pub can_install: bool,
    /// Selected on Welcome step 2: install to `%LOCALAPPDATA%\Programs\Smoove` when finishing setup.
    pub want_install: bool,
    pub win_locked: bool,
    pub color_picker: Option<ColorKind>,
    /// `(hue, sat, lit)` of each picker: black and white have no hue to read back.
    pub picker_hsl: [Option<(f32, f32, f32)>; 2],
    /// Local voice assistant live state & fluid wall-clock animation phase.
    pub voice_phase: VoicePhase,
    pub voice_level: f32,
    pub voice_glow: f32,
    pub voice_text: String,
    pub voice_started: Option<Instant>,
    pub voice_silent_since: Option<Instant>,
    pub voice_until: Option<Instant>,
    pub voice_download: VoiceDownload,
    pub voice_devices: (Vec<os::voice::AudioDevice>, Vec<os::voice::AudioDevice>),
    pub voice_ready: bool,
    pub voice_disk_bytes: u64,
    pub voice_warm: bool,
    pub voice_undo: Option<VoiceUndo>,
    /// Unified Clipboard tabs & extra picker state.
    pub clips_tab: ClipsTab,
    pub kaomoji_cat: smooth_core::emoji::KaomojiCat,
    pub symbol_cat: smooth_core::emoji::SymbolCat,
    pub clips_extra_sel: usize,
    /// The settings wait for new keys.
    pub recording: Option<Recording>,
    /// There is a touchpad that tells where the fingers are.
    pub touchpad: bool,
    /// The gesture whose list is open in the settings, and the one that waits for keys.
    pub gesture_open: Option<smooth_core::gestures::Gesture>,
    pub gesture_keys: Option<smooth_core::gestures::Gesture>,
    /// Every sound has its row in the settings, and this one shows what it could be.
    pub sound_rows: bool,
    pub sound_open: Option<smooth_core::sounds::SoundEvent>,
    pub pad_try: Option<crate::gestures::PadTry>,
    /// Real-time per-app Focus Time tracking (`focus_time.json`).
    pub focus_time: smooth_core::productivity::FocusTime,
    /// Goal tracking & deadline countdowns (`goals.json`).
    pub goals: smooth_core::productivity::GoalsStore,
    /// Current Pomodoro cycle phase (Focus / ShortBreak / LongBreak).
    pub pomodoro_phase: smooth_core::productivity::PomodoroPhase,
    /// Amphetamine-style Keep Awake active flag + optional countdown timer + slider pick (minutes).
    pub keep_awake: bool,
    pub keep_awake_until: Option<Instant>,
    pub keep_awake_total: u64,
    pub keep_awake_pick: i64,
    /// BoringNotch-style persistent File Shelf (`shelf.json`).
    pub shelf: smooth_core::shelf::Shelf,
    /// Something is held over it.
    pub shelf_drop: bool,
    /// Highlighted SmooveDrop or Phone drop target while dragging files over it.
    pub drop_target: Option<DropHighlight>,
    /// Section key currently highlighted inside Settings after jumping from a pill.
    pub settings_focus: Option<&'static str>,
    /// True until Settings has scrolled to `settings_focus` once.
    pub settings_focus_pending: bool,
    pub shelf_falls: Option<Falls>,
    /// How many drops are still being read out of another program.
    pub shelf_waits: usize,
    /// Auto-discovered Android 11+ Wireless Debugging devices (mDNS) & Phone Mirror UI toggles.
    pub adb_mdns: Vec<os::scrcpy::MdnsDevice>,
    pub phone_shortcuts_open: bool,
    pub phone_unlock_open: bool,
    pub phone_guide_open: bool,
    /// Explorer-style multi-select clipboard state (`Ctrl+Click` / `Shift+Click`).
    pub clip_selected: Vec<u64>,
    pub clip_anchor: Option<usize>,
    /// Optional Bulk Crap Uninstaller on-demand download/run progress `(app_name, fraction)`.
    pub bcu_progress: Option<(String, f32)>,
    /// Speaking (TTS) offline Piper voice download state & live speaking flag.
    pub tts_download: VoiceDownload,
    pub tts_ready: bool,
    pub tts_speaking: bool,
    /// One-time "What do you want on your bar?" prompt for upgrading users (5 s countdown on Choose now).
    pub bar_prompt_until: Option<Instant>,
    /// Periodic 2–3 hour hidden-feature & shortcut tips cursor + next schedule.
    pub tip_idx: usize,
    pub next_tip_at: Option<Instant>,
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            pin_try: None,
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            media_sources: vec![],
            media_controls: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            night_light: false,
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            net_top: None,
            net_apps: vec![],
            vpn: Default::default(),
            fans: Default::default(),
            admin_helper: false,
            stats_pill_hovered: false,
            frozen_proc_order: vec![],
            frozen_net_order: vec![],
            home_tab: HomeTab::Home,
            lan_peers: vec![],
            lan_staged: vec![],
            lan_offer: None,
            lan_transfer: None,
            lan_qr: None,
            lan_renaming: false,
            lan_error: String::new(),
            camera_devices: vec![],
            camera_index: 0,
            camera_frame: None,
            camera_error: String::new(),
            adb_devices: vec![],
            phone_wireless_open: false,
            phone_status: String::new(),
            controllers: vec![],
            active_downloads: vec![],
            progress_vel: Default::default(),
            note_store: Default::default(),
            notes: vec![],
            notes_denied: false,
            note_picks: Default::default(),
            notes_collapsed: Default::default(),
            toasts: vec![],
            toast_seq: 0,
            code: None,
            shot: None,
            playing: false,
            volume_until: None,
            lock_pill: None,
            winx: Vec::new(),
            run_history: Default::default(),
            run_selected: 0,
            run_error: String::new(),
            emoji_history: Default::default(),
            emoji_cat: 0,
            emoji_selected: 0,
            desktop_state: Default::default(),
            desktop_click: (0, 0),
            shell_click: (0, 0),
            explorer_files: Vec::new(),
            explorer_dir: String::new(),
            explorer_hwnd: 0,
            shell_verbs: Vec::new(),
            open_with_apps: Vec::new(),
            desktop_icon_selected: false,
            titlebar_topmost: false,
            preview: None,
            preview_image: None,
            preview_list: Vec::new(),
            preview_idx: 0,
            preview_zoom: 1.0,
            preview_pinned: false,
            preview_playing: false,
            preview_media_pos: 0,
            preview_media_dur: 0,
            preview_media_muted: false,
            preview_media_vol: 0.85,
            preview_media_error: None,
            quicklook: Default::default(),
            app_mixer: None,
            app_mixer_pending: None,
            jump_list: None,
            kbd_layouts: Vec::new(),
            kbd_current: None,
            primary_monitor: 0,
            named: vec![],
            bar_of: String::new(),
            monitor_count: 1,
            monitors: Vec::new(),
            pairs: Vec::new(),
            match_try: None,
            match_folders: 0,
            quick_edit: false,
            quick_drag: None,
            desk: 0,
            flat: false,
            sliding: None,
            lead: None,
            glide: None,
            often: vec![],
            strip_at: 0,
            report: Default::default(),
            inbox: Default::default(),
            about: vec![],
            tray: vec![],
            app_buttons: Default::default(),
            marks: Default::default(),
            mark_exes: Default::default(),
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            spaces: vec![],
            space_now: None,
            space_bringing: None,
            space_edit: None,
            space_doomed: None,
            folders: vec![],
            active_folder: None,
            folder_at: None,
            folder_into: None,
            folder_page: 0,
            folder_selected: None,
            folder_edit: None,
            folder_item_edit: None,
            folder_adding_item: false,
            folder_manual_form: false,
            folder_search_mode: smooth_core::folder_search::SearchMode::ProgramsOnly,
            folder_index: vec![],
            folder_index_at: 0,
            folder_indexing: false,
            folder_search_extra: vec![],
            folder_search_query: String::new(),
            folder_search_selected: 0,
            before_reset: HashMap::new(),
            reset_ask: None,
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            wallpaper_now: String::new(),
            films: Default::default(),
            recent: vec![],
            timer: None,
            shutdown: None,
            can_hibernate: false,
            update_waits: false,
            places: vec![],
            zones: vec![],
            zone_hits: vec![],
            shutdown_pick: 30,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            ai: vec![],
            chat: None,
            chatting: false,
            ai_apps: vec![],
            ai_looked: false,
            ai_setup: BTreeMap::new(),
            warm_status: WarmStatus::Off,
            last_answer: false,
            ask_view: AskView::Talk,
            ask_mark: None,
            only: Only::All,
            finding: false,
            talks: Default::default(),
            talks_doomed: false,
            privacy: (0, 0),
            new_here: false,
            tour: vec![],
            seen: vec![],
            tour_whole: false,
            tour_new: false,
            beat: 0,
            trying: None,
            wipe: None,
            models: Default::default(),
            model_meta: Default::default(),
            model_live: vec![],
            gpu_vram: 0,
            here: false,
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            switch_stages: vec![],
            switch_stage_mode: false,
            desktop_saved: vec![],
            desktop_stubborn: vec![],
            desktop_placing: vec![],
            desktop_snap_passes: 0,
            monitor: 0,
            claude_ready: false,
            autostart: false,
            can_install: false,
            want_install: false,
            win_locked: false,
            color_picker: None,
            picker_hsl: [None, None],
            voice_phase: VoicePhase::Idle,
            voice_level: 0.0,
            voice_glow: 0.0,
            voice_text: String::new(),
            voice_started: None,
            voice_silent_since: None,
            voice_until: None,
            voice_download: VoiceDownload::default(),
            voice_devices: (vec![], vec![]),
            voice_ready: false,
            voice_disk_bytes: 0,
            voice_warm: false,
            voice_undo: None,
            bar_prompt_until: None,
            tip_idx: 0,
            next_tip_at: None,
            clips_tab: ClipsTab::Clipboard,
            kaomoji_cat: smooth_core::emoji::KaomojiCat::Recent,
            symbol_cat: smooth_core::emoji::SymbolCat::Recent,
            clips_extra_sel: 0,
            recording: None,
            touchpad: false,
            gesture_open: None,
            gesture_keys: None,
            sound_rows: false,
            sound_open: None,
            pad_try: None,
            focus_time: smooth_core::productivity::FocusTime::default(),
            goals: smooth_core::productivity::GoalsStore::default(),
            pomodoro_phase: smooth_core::productivity::PomodoroPhase::Focus,
            keep_awake: false,
            keep_awake_until: None,
            keep_awake_total: 0,
            keep_awake_pick: 60,
            shelf: smooth_core::shelf::Shelf::default(),
            shelf_drop: false,
            drop_target: None,
            settings_focus: None,
            settings_focus_pending: false,
            shelf_falls: None,
            shelf_waits: 0,
            adb_mdns: vec![],
            phone_shortcuts_open: false,
            phone_unlock_open: false,
            phone_guide_open: false,
            clip_selected: vec![],
            clip_anchor: None,
            bcu_progress: None,
            tts_download: VoiceDownload::default(),
            tts_ready: false,
            tts_speaking: false,
        }
    }
    /// Whether Smoove animations are enabled (independent of Windows "Adjust for best performance").
    pub fn animations(&self) -> bool {
        !self.cfg.look.reduce_motion
    }
    /// How Start looks now. Out of the open pill it is always the full one.
    pub fn start_style(&self) -> smooth_core::config::StartStyle {
        if self.here {
            smooth_core::config::StartStyle::Panel
        } else {
            self.cfg.search.style
        }
    }
    /// Who answers when nobody is named.
    pub fn answers_usually(&self) -> Option<Who> {
        ask::usual(self.cfg.search.ai, &self.ai).map(|t| self.with_model(t))
    }
    /// What a screen is called in the settings.
    pub fn screen_name(&self, monitor: isize) -> &str {
        self.named.iter().find(|n| n.0 == monitor).map_or("", |n| &n.1)
    }
    /// The bar of a screen: its own, or the one of all.
    pub fn face(&self, monitor: isize) -> &smooth_core::config::Face {
        if self.cfg.bar.screens.is_empty() {
            return &self.cfg.bar.face;
        }
        self.cfg.bar.on(self.screen_name(monitor))
    }
    pub fn face_mut(&mut self, monitor: isize) -> &mut smooth_core::config::Face {
        let name = self.named.iter().find(|n| n.0 == monitor).map_or("", |n| &n.1);
        self.cfg.bar.on_mut(name)
    }
    /// The bars that can be seen on the screens that are there.
    pub fn faces(&self) -> impl Iterator<Item = &smooth_core::config::Face> {
        // Before the screens are known, and in tests, there is one.
        let none = self.named.is_empty().then_some(&self.cfg.bar.face);
        none.into_iter().chain(self.named.iter().filter(|n| self.has_bar(n.0)).map(|n| self.cfg.bar.on(&n.1)))
    }
    /// Is this on any of them?
    pub fn on_a_bar(&self, i: Island) -> bool {
        self.faces().any(|f| f.order.contains(&i))
    }
    /// What the screen that is used now is called, to change its bar.
    pub fn my_screen(&self) -> String {
        let on = if self.has_bar(self.monitor) { self.monitor } else { self.primary_monitor };
        self.screen_name(on).to_string()
    }
    pub fn my_face(&self) -> &smooth_core::config::Face {
        self.cfg.bar.on(&self.my_screen())
    }
    /// Is there a bar on this screen? Nobody is left without one: then it is on the main one.
    pub fn has_bar(&self, monitor: isize) -> bool {
        let wants = |m: isize| match self.cfg.bar.screens.get(self.screen_name(m)) {
            Some(own) => own.shown,
            None => self.cfg.bar.all_screens || m == self.primary_monitor,
        };
        wants(monitor) || monitor == self.primary_monitor && !self.named.iter().any(|n| wants(n.0))
    }
    pub fn stage_side(&self, monitor: isize) -> smooth_core::config::StageSide {
        self.face(monitor).stage_side(self.cfg.bar.stage.side)
    }
    pub fn any_floating(&self) -> bool {
        self.faces().any(|f| f.hide == smooth_core::config::Hide::Floating)
    }
    /// The bar lies over the apps and is folded by hand.
    pub fn floating(&self, monitor: isize) -> bool {
        self.face(monitor).hide == smooth_core::config::Hide::Floating
    }
    /// What was found, one line each. Without paths, because the name of the user is in them.
    pub fn ai_found(&self, say: fn(&'static str) -> &'static str) -> Vec<String> {
        let line = |name: &str, on: bool| format!("{name}: {}", say(if on { "found" } else { "not found" }));
        let mut v = vec![];
        for t in ask::Tool::ALL {
            let on = self.ai.contains(&t);
            if on || t != ask::Tool::GeminiCli {
                v.push(line(t.product(), on));
            }
            v.extend(self.ai_apps.iter().filter(|a| a.0 == t).map(|a| line(&say("{} app").replace("{}", a.1), true)));
        }
        v
    }
    /// A tool with the model that was chosen for it.
    pub fn with_model(&self, t: ask::Tool) -> Who {
        Who::of(t, self.cfg.search.models.get(&t).filter(|_| t.local()).map_or("", |m| m))
    }
    /// Dynamic idle resource estimate (or exact live `/api/ps` measurement when warm) for any local model.
    pub fn model_idle_estimate(&self, tool: smooth_core::ask::Tool, model: &str) -> Option<smooth_core::ask::IdleEstimate> {
        if !tool.local() || model.is_empty() {
            return None;
        }
        let meta = self.model_meta.get(&tool).and_then(|v| v.iter().find(|m| m.name.eq_ignore_ascii_case(model)));
        let live = if tool == smooth_core::ask::Tool::Ollama { self.model_live.iter().find(|l| l.name.eq_ignore_ascii_case(model)) } else { None };
        smooth_core::ask::estimate_idle_usage(meta, model, live, self.gpu_vram)
    }

    /// Everybody who can answer, one row each.
    pub fn answerers(&self) -> Vec<Who> {
        ask::answerers(&self.ai, &self.models)
    }
    /// Which of them does when nobody is named. A model that is gone is none of them.
    pub fn usual_row(&self) -> Option<usize> {
        let u = self.answers_usually()?;
        self.answerers().iter().position(|w| w.tool == u.tool && (w.model == u.model || w.model.is_empty() || u.model.is_empty()))
    }
    /// The command of one of them.
    pub fn command_of(&self, w: &Who) -> String {
        let key = ask::model_keys(&self.ai, &self.models).into_iter().find(|k| k.1 == *w).map(|k| k.0);
        format!("/{}", key.unwrap_or_else(|| w.tool.keys()[0].into()))
    }
    /// Enter asks an AI, and Shift + Enter searches the web. Without one it stays the other way round.
    pub fn enter_asks(&self) -> bool {
        self.cfg.search.enter == smooth_core::config::Enter::Ai && !self.ai.is_empty()
    }
    /// The keys that ask an AI and that search the web.
    pub fn search_keys(&self) -> (&'static str, &'static str) {
        let (one, other) = (tr("Enter"), tr("Shift + Enter"));
        if self.enter_asks() {
            (one, other)
        } else {
            (other, one)
        }
    }
    /// The same, short enough for a key on the screen.
    pub fn search_signs(&self) -> (&'static str, &'static str) {
        if self.enter_asks() {
            ("↵", "Shift + ↵")
        } else {
            ("Shift + ↵", "↵")
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    /// True while a Focus / Pomodoro focus session is actively running (not paused).
    pub fn focus_active(&self) -> bool {
        self.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// The time in the other places, with the day where it is another one.
    pub fn elsewhere(&self) -> Vec<(String, String)> {
        let one = |(name, ahead): &(String, i64)| {
            let there = self.now + ahead;
            let day = match smooth_core::zones::days_ahead(self.now, there) {
                0 => String::new(),
                d => format!(", {}", if d > 0 { tr("tomorrow") } else { tr("yesterday") }),
            };
            (name.clone(), self.clock(smooth_core::date::minutes(there)) + &day)
        };
        self.places.iter().map(one).collect()
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let id = n.aumid.trim();
        let name = n.app.trim();
        let under = |a: &str| {
            !a.is_empty() && id.len() > a.len() && id.as_bytes().get(..a.len()).is_some_and(|p| p.eq_ignore_ascii_case(a.as_bytes())) && matches!(id.as_bytes().get(a.len()), Some(b'.' | b'!'))
        };
        if !id.is_empty() {
            if let Some(a) = self.apps.iter().find(|a| a.id.eq_ignore_ascii_case(id)).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len())) {
                return a.id.clone();
            }
            // Match open windows directly by AUMID or owner id (covers Electron/browser profile AUMIDs).
            if let Some(w) = self.wins.iter().find(|w| w.aumid.eq_ignore_ascii_case(id)) {
                if let Some(o) = self.owner.get(&w.hwnd) {
                    return o.clone();
                }
            }
            if let Some(t) = self.tasks.iter().find(|t| t.id.eq_ignore_ascii_case(id) || under(&t.id)) {
                return t.id.clone();
            }
        }
        if !name.is_empty() {
            if let Some(a) = self.apps.iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
                return a.id.clone();
            }
            if let Some(t) = self.tasks.iter().find(|t| self.app_name(&t.id).eq_ignore_ascii_case(name)) {
                return t.id.clone();
            }
            if let Some(w) = self.wins.iter().find(|w| os::util::file_stem(&w.exe).eq_ignore_ascii_case(name)) {
                if let Some(o) = self.owner.get(&w.hwnd) {
                    return o.clone();
                }
            }
        }
        id.to_string()
    }
    pub fn app_name(&self, id: &str) -> String {
        let low = id.to_ascii_lowercase();
        if low.ends_with("smoove-mirror.exe") || low == "smoove-mirror" {
            return tr("Phone Mirroring").into();
        }
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn media_name(&self, id: &str) -> String {
        let base = id.rsplit(['\\', '/']).next().unwrap_or(id);
        if let Some(a) =
            self.apps.iter().find(|a| a.id.eq_ignore_ascii_case(id) || a.target.eq_ignore_ascii_case(id) || a.target.rsplit(['\\', '/']).next().is_some_and(|f| f.eq_ignore_ascii_case(base)))
        {
            return a.name.clone();
        }
        self.app_name(id)
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn folder(&self, id: u64) -> Option<&smooth_core::folders::Folder> {
        self.folders.iter().find(|f| f.id == id)
    }
    /// The folder that the menu of `root` shows: itself, or the one in it that was opened.
    pub fn folder_shown(&self, root: u64) -> u64 {
        self.folder_at.filter(|id| self.folder(*id).is_some() && smooth_core::folders::is_within(&self.folders, *id, root)).unwrap_or(root)
    }
    pub fn folder_item_name(&self, item: &smooth_core::folders::FolderItem) -> String {
        if !item.name.trim().is_empty() {
            return item.name.clone();
        }
        if let Some(a) = self.app(&item.target) {
            return a.name.clone();
        }
        smooth_core::folders::display_name_from_target(&item.target)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    pub fn push_toast(&mut self, note: os::notify::Note, until: Instant, to: To) -> &mut Toast {
        self.push_toast_inner(None, None, note, until, to)
    }
    /// Push a Smoove status/toggle/progress toast that replaces any existing toast with the same
    /// `key` in place rather than stacking duplicates.
    pub fn push_toast_keyed(&mut self, key: &'static str, progress: Option<f32>, note: os::notify::Note, until: Instant, to: To) -> &mut Toast {
        self.push_toast_inner(Some(key), progress, note, until, to)
    }
    fn push_toast_inner(&mut self, replace_key: Option<&'static str>, progress: Option<f32>, note: os::notify::Note, until: Instant, to: To) -> &mut Toast {
        if let Some(key) = replace_key {
            if let Some(idx) = self.toasts.iter().position(|t| t.replace_key == Some(key)) {
                self.toasts[idx].note = note;
                self.toasts[idx].until = until;
                self.toasts[idx].to = to;
                self.toasts[idx].progress = progress;
                return &mut self.toasts[idx];
            }
        }
        if note.id != 0 {
            self.toasts.retain(|t| t.note.id != note.id);
        }
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toasts.insert(0, Toast { seq, note, until, to, replace_key, progress });
        while self.toasts.len() > MAX_TOASTS {
            // The card of what is being tried stays until it is done.
            let last = self.toasts.iter().rposition(|t| t.to != To::Try).unwrap_or(0);
            self.toasts.remove(last);
        }
        &mut self.toasts[0]
    }
    pub fn toast_by_seq(&self, seq: u64) -> Option<&Toast> {
        self.toasts.iter().find(|t| t.seq == seq)
    }
    pub fn note_by_uid(&self, uid: u64) -> Option<&os::notify::Note> {
        self.notes.iter().find(|n| n.uid == uid).or_else(|| self.toasts.iter().find(|t| t.note.uid == uid).map(|t| &t.note))
    }
    pub fn note_pick(&self, uid: u64, input_id: &str, default: &str) -> String {
        self.note_picks.get(&(uid, input_id.to_string())).cloned().unwrap_or_else(|| default.to_string())
    }
    pub fn sync_notes_view(&mut self) {
        self.notes = self.note_store.items.clone();
    }
    /// What can be done about it right there, the most likely first.
    pub fn answers(&self, t: &Toast) -> Vec<(&'static str, Act)> {
        match &t.to {
            To::Sender => vec![],
            To::Clip(p) => vec![(tr("Watch"), Act::ToastOpen(t.seq)), (tr("Show in folder"), Act::Reveal(p.clone()))],
            To::Offer => vec![(tr("Update now"), Act::Update), (tr("What is new"), Act::ToastOpen(t.seq))],
            To::Update => vec![(tr("What is new"), Act::ToastOpen(t.seq)), (tr("Report a bug"), Act::ReportBug)],
            To::Crash => vec![(tr("Report a bug"), Act::ReportBug)],
            To::Users => vec![(tr("Read"), Act::ToastOpen(t.seq))],
            To::Shutdown => vec![(tr("Cancel the shutdown"), Act::ShutdownStop)],
            To::Hint(h) => vec![(tr("Show me"), Act::TourShow(h.id())), (tr("Never show again"), Act::HintNever(*h))],
            To::SelfToggle => vec![],
            To::VoiceUndo => vec![(tr("Undo"), Act::VoiceUndo)],
            To::VoiceSetup => vec![(tr("Open AI settings"), Act::Open(What::Settings(Page::Ai)))],
            To::Tip(idx) => vec![(tr("Check it out"), Act::TipOpen(*idx)), (tr("Never show again"), Act::TipNever)],
            To::BarPrompt => {
                let left = self.bar_prompt_until.map(|u| (u.saturating_duration_since(Instant::now()).as_millis() as u64).div_ceil(1000)).unwrap_or(0);
                let choose = match left {
                    5.. => tr("Choose now (5s)"),
                    4 => tr("Choose now (4s)"),
                    3 => tr("Choose now (3s)"),
                    2 => tr("Choose now (2s)"),
                    1 => tr("Choose now (1s)"),
                    0 => tr("Choose now"),
                };
                vec![(tr("Keep my current bar"), Act::BarPromptKeep), (choose, Act::BarPromptChoose)]
            }
            To::Try => {
                let done = self.trying.as_ref().is_some_and(|t| t.done);
                let mut v = vec![(if done { tr("Go on") } else { tr("Skip") }, Act::TryOn)];
                if done && self.try_changed() {
                    v.push((tr("Put it back"), Act::TryUndo));
                }
                v
            }
        }
    }
    /// How far the version it is about has come, and what is being done.
    pub fn progress(&self, t: &Toast) -> Option<(f32, &'static str)> {
        if let Some(p) = t.progress {
            return Some((p.clamp(0.0, 1.0), tr("Working…")));
        }
        match self.update.stage {
            _ if t.to != To::Offer => None,
            Stage::Fetching(v) => Some((v, tr("Fetching the new version"))),
            Stage::Ready => Some((1.0, tr("Starting it"))),
            _ => None,
        }
    }
    /// A bar on the side has no room for words, so messages meant for the pill are banners there.
    pub fn bannered(&self) -> bool {
        let a = self.cfg.alerts.place;
        a.is_banner() || a == smooth_core::config::AlertPlace::Pill && self.face(self.primary_monitor).edge.vertical()
    }
    pub fn pill_toast(&self) -> Option<&Toast> {
        if self.bannered() || self.cfg.alerts.place == smooth_core::config::AlertPlace::Off {
            return None;
        }
        let now = Instant::now();
        self.toasts.iter().find(|t| !matches!(t.to, To::Try | To::BarPrompt) && t.until > now)
    }
    /// Newest first.
    pub fn banner_ids(&self, now: Instant) -> Vec<u64> {
        // The card of what is being tried (and the one-time bar prompt) are never in the pill.
        // Clip-saved alerts during a game also show as a banner on the active game screen even when desktop alerts use the pill.
        let here = |t: &Toast| self.bannered() || matches!(t.to, To::Try | To::BarPrompt) || (self.playing && matches!(t.to, To::Clip(_)));
        // Only what the player asked for is worth showing beside a game.
        self.toasts.iter().filter(|t| t.until > now && here(t) && (!self.playing || matches!(t.to, To::Clip(_)))).map(|t| t.seq).collect()
    }
    /// Whether an active banner is a player-triggered game clip notification (`Win+Alt+G`).
    pub fn has_clip_banner(&self, now: Instant) -> bool {
        self.banner_ids(now).iter().any(|seq| self.toast_by_seq(*seq).is_some_and(|t| matches!(t.to, To::Clip(_))))
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.pill_toast().map(|t| t.until);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.lock_pill.is_some_and(|(_, _, t)| t > now) {
            Pill::Lock
        } else if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.shutdown.as_ref().is_some_and(|s| s.close()) {
            Pill::Shutdown
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some(i) = self.next_event() {
            Pill::Next(i)
        } else if self.shutdown.is_some() {
            Pill::Shutdown
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// Does a program want the user?
    /// Windows of `id` shown on `monitor` according to `bar.apps_on`.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        self.wins
            .iter()
            .filter(|w| {
                self.owner.get(&w.hwnd).is_some_and(|o| o == id)
                    && smooth_core::tasks::show_window_on(self.cfg.bar.apps_on, monitor, self.primary_monitor, w.monitor, self.monitor_count, self.cfg.bar.all_screens)
            })
            .collect()
    }
    /// The apps the bar shows on `monitor`.
    pub fn dock_on(&self, monitor: isize) -> Vec<&Task> {
        self.tasks
            .iter()
            .filter(|t| {
                let here = if self.monitor_count <= 1 || !self.cfg.bar.all_screens || monitor == 0 || self.cfg.bar.apps_on == smooth_core::config::AppsOn::Everywhere {
                    !t.windows.is_empty()
                } else {
                    !self.windows_on(&t.id, monitor).is_empty()
                };
                smooth_core::tasks::show_task_on(t.pinned, self.cfg.bar.launcher, here)
            })
            .collect()
    }
    /// The apps the bar shows on the main screen (used by keyboard shortcuts like Win+1..9 and Win+T).
    pub fn dock(&self) -> Vec<&Task> {
        self.dock_on(self.primary_monitor)
    }
    /// Active window pairs involving `id` on `monitor` (suppressed while StageFlow owns window grouping).
    pub fn pairs_for_app(&self, id: &str, monitor: isize) -> Vec<&smooth_core::pairs::Pair> {
        if !self.cfg.bar.window_pairs || self.cfg.bar.stage.enabled {
            return Vec::new();
        }
        self.pairs
            .iter()
            .filter(|p| {
                let both_live = self.wins.iter().any(|w| w.hwnd == p.a) && self.wins.iter().any(|w| w.hwnd == p.b);
                let belongs = self.owner.get(&p.a).is_some_and(|o| o == id) || self.owner.get(&p.b).is_some_and(|o| o == id);
                let on_screen = smooth_core::tasks::show_window_on(self.cfg.bar.apps_on, monitor, self.primary_monitor, p.monitor, self.monitor_count, self.cfg.bar.all_screens);
                both_live && belongs && on_screen
            })
            .collect()
    }
    /// True while Alt+Tab is operating in StageFlow stage-switching mode.
    pub fn stage_switcher_active(&self) -> bool {
        self.switch_stage_mode || !self.switch_stages.is_empty()
    }
    /// Up to 3 deduplicated app IDs for a StageFlow group's windows (frontmost first for headers).
    pub fn stage_app_ids(&self, windows: &[isize]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for &h in windows.iter().rev() {
            let id = self.owner.get(&h).cloned().or_else(|| self.wins.iter().find(|w| w.hwnd == h).map(|w| w.exe.clone())).unwrap_or_default();
            if !id.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                out.push(id);
                if out.len() >= 3 {
                    break;
                }
            }
        }
        out
    }
    /// Human-readable title for a StageFlow stage tile in Alt+Tab.
    pub fn stage_title(&self, windows: &[isize]) -> String {
        if windows.len() == 1 {
            if let Some(w) = self.wins.iter().find(|x| x.hwnd == windows[0]) {
                if !w.title.trim().is_empty() {
                    return w.title.clone();
                }
            }
        }
        let ids = self.stage_app_ids(windows);
        if ids.len() >= 2 {
            let names: Vec<String> = ids.iter().map(|id| self.app_name(id)).collect();
            return names.join(" + ");
        }
        let base = ids.first().map(|id| self.app_name(id)).unwrap_or_else(|| windows.last().and_then(|h| self.wins.iter().find(|w| w.hwnd == *h)).map(|w| w.title.clone()).unwrap_or_default());
        if windows.len() > 1 {
            format!("{base} · {}", windows.len())
        } else {
            base
        }
    }
    /// Active window pairs shown at the end of Alt + Tab (after all single windows, when StageFlow is off).
    pub fn switcher_pairs(&self) -> Vec<&smooth_core::pairs::Pair> {
        if !self.cfg.bar.window_pairs || self.stage_switcher_active() {
            return Vec::new();
        }
        let q = self.draft(Field::Filter).trim().to_lowercase();
        self.pairs
            .iter()
            .filter(|p| {
                let Some(wa) = self.wins.iter().find(|w| w.hwnd == p.a) else { return false };
                let Some(wb) = self.wins.iter().find(|w| w.hwnd == p.b) else { return false };
                if q.is_empty() {
                    return true;
                }
                let matches = |w: &os::wins::Win| w.title.to_lowercase().contains(&q) || self.owner.get(&w.hwnd).is_some_and(|id| self.app_name(id).to_lowercase().contains(&q));
                matches(wa) || matches(wb)
            })
            .collect()
    }
    /// Display title for a window pair: `"App A + App B"`.
    pub fn pair_title(&self, p: &smooth_core::pairs::Pair) -> String {
        let name = |h: isize| self.owner.get(&h).map(|id| self.app_name(id)).or_else(|| self.wins.iter().find(|w| w.hwnd == h).map(|w| w.title.clone())).unwrap_or_default();
        format!("{} + {}", name(p.a), name(p.b))
    }
    /// Progress, badge and what both are called, of an app.
    /// Matches direct task windows, child/secondary progress dialogs owned by the same executable,
    /// AND active growing partial files in Downloads so no downloading app is missed.
    pub fn mark(&self, t: &Task) -> (os::buttons::Progress, Option<Rc<Bitmap>>, String) {
        use os::buttons::Progress;
        if !self.cfg.bar.marks {
            return Default::default();
        }
        let task_exe = self.task_exe_lower(t);
        let exe_ref = task_exe.as_str();
        let direct = t.windows.iter().filter_map(|w| self.marks.get(w));
        let by_exe = self
            .marks
            .iter()
            .filter(move |(h, _)| !t.windows.contains(h) && !self.owner.contains_key(h) && !exe_ref.is_empty() && self.mark_exes.get(h).is_some_and(|e| e.eq_ignore_ascii_case(exe_ref)))
            .map(|(_, m)| m);
        let mut p = Progress::of(direct.clone().chain(by_exe.clone()).map(|m| m.0.progress));
        if !p.is_active() {
            p = Progress::None;
        }
        let has_real_prog = p.is_active();
        if p == Progress::None && !t.windows.is_empty() && self.matching_partial_download(t, &task_exe, has_real_prog).is_some_and(|d| d.growing) {
            p = Progress::Unknown;
        }
        // Of several windows the one used last comes first.
        let badge = direct.chain(by_exe).find(|m| m.1.is_some());
        let mut words = badge.map(|m| m.0.text.clone()).unwrap_or_default();
        if let Some(v) = p.part() {
            words = format!("{}{}{:.0}%", words, if words.is_empty() { "" } else { ", " }, v * 100.0);
        }
        (p, badge.and_then(|m| m.1.clone()), words)
    }

    fn task_exe_lower(&self, t: &Task) -> String {
        for &h in &t.windows {
            if let Some(w) = self.wins.iter().find(|w| w.hwnd == h && !w.exe.is_empty()) {
                return w.exe.to_ascii_lowercase();
            }
        }
        if let Some(a) = self.app(&t.id) {
            if !a.target.is_empty() {
                return a.target.to_ascii_lowercase();
            }
        }
        String::new()
    }

    fn task_has_real_progress(&self, t: &Task, exe: &str) -> bool {
        t.windows.iter().any(|h| self.marks.get(h).is_some_and(|m| m.0.progress.is_active()))
            || (!exe.is_empty() && self.marks.iter().any(|(h, m)| m.0.progress.is_active() && !self.owner.contains_key(h) && self.mark_exes.get(h).is_some_and(|e| e.eq_ignore_ascii_case(exe))))
    }

    fn matching_partial_download(&self, t: &Task, exe: &str, has_real_prog: bool) -> Option<&os::downloads::ActiveFileDownload> {
        // Closed pinned apps can never own an active partial download.
        if t.windows.is_empty() {
            return None;
        }
        let probe = if !exe.is_empty() { exe } else { t.id.as_str() };
        let is_net_top = self.net_top.as_ref().is_some_and(|n| !exe.is_empty() && n.exe.eq_ignore_ascii_case(exe));
        self.active_downloads.iter().find(|d| {
            if d.hint == smooth_core::downloads::PartialApp::Generic {
                // Only attach generic `.download` files to an app with real taskbar progress or active network attribution.
                return has_real_prog || is_net_top;
            }
            if !(smooth_core::downloads::app_matches_partial(probe, d.hint) || smooth_core::downloads::app_matches_partial(&t.id, d.hint)) {
                return false;
            }
            // If multiple running browsers of the same family (e.g. Brave + Edge + Chrome) are open,
            // only attach the partial file to the one reporting real progress or owning `net_top` (unless it's the sole running browser of that family).
            if has_real_prog || is_net_top {
                return true;
            }
            let same_family_running = self
                .tasks
                .iter()
                .filter(|other| {
                    if other.windows.is_empty() {
                        return false;
                    }
                    let oexe = self.task_exe_lower(other);
                    let oprobe = if !oexe.is_empty() { oexe.as_str() } else { other.id.as_str() };
                    smooth_core::downloads::app_matches_partial(oprobe, d.hint) || smooth_core::downloads::app_matches_partial(&other.id, d.hint)
                })
                .count();
            same_family_running <= 1
        })
    }

    /// Rich live download/progress telemetry for `app_id` (displayed when hovering the app on the bar).
    pub fn download_info(&self, app_id: &str) -> Option<smooth_core::downloads::DownloadInfo> {
        use os::buttons::Progress;
        use smooth_core::downloads::{estimate_total_bytes, extract_task_label_from_title, DownloadInfo, DownloadStatus};
        if !self.cfg.bar.marks {
            return None;
        }
        let task = self.tasks.iter().find(|t| t.id == app_id)?;
        if task.windows.is_empty() {
            return None;
        }
        let exe = self.task_exe_lower(task);
        let has_real_prog = self.task_has_real_progress(task, &exe);
        let (prog, _, _) = self.mark(task);
        let partial = self.matching_partial_download(task, &exe, has_real_prog);
        let net_speed = self.net_top.as_ref().filter(|n| !exe.is_empty() && n.exe.eq_ignore_ascii_case(&exe)).map(|n| n.rate_bps);

        if !prog.is_active() && !partial.is_some_and(|d| d.growing) {
            return None;
        }
        let (status, fraction) = match prog {
            Progress::Normal(v) => (DownloadStatus::Active, Some(v)),
            Progress::Paused(v) => (DownloadStatus::Paused, Some(v)),
            Progress::Error(v) => (DownloadStatus::Error, Some(v)),
            Progress::Unknown => (DownloadStatus::Indeterminate, None),
            Progress::None => (DownloadStatus::Indeterminate, None),
        };

        let app_name = self.app_name(app_id);
        let mut name = partial.map(|d| d.clean_name.clone()).filter(|n| !n.is_empty()).unwrap_or_default();
        if name.is_empty() {
            let mark_win = task.windows.iter().find(|h| self.marks.get(h).is_some_and(|m| m.0.progress != Progress::None)).copied().or_else(|| task.windows.first().copied());
            if let Some(h) = mark_win {
                if let Some(w) = self.wins.iter().find(|w| w.hwnd == h) {
                    if let Some(lbl) = extract_task_label_from_title(&w.title, &app_name) {
                        name = lbl;
                    }
                }
            }
        }

        let bytes_done = partial.map(|d| d.bytes_done).filter(|&b| b > 0);
        let bytes_total = bytes_done.zip(fraction).and_then(|(done, frac)| estimate_total_bytes(done, frac));
        let speed_bps = if matches!(status, DownloadStatus::Paused | DownloadStatus::Error) { None } else { partial.and_then(|d| d.speed_bps).or(net_speed) };
        let eta_secs = if matches!(status, DownloadStatus::Paused | DownloadStatus::Error) {
            None
        } else {
            match (bytes_done, bytes_total, speed_bps) {
                (Some(done), Some(tot), Some(spd)) if tot > done && spd >= 1024.0 => Some(((tot - done) as f64 / spd).round() as u64),
                _ => fraction.and_then(|f| self.progress_vel.get(app_id).and_then(|v| v.eta_secs(f))),
            }
        };

        Some(DownloadInfo { name, fraction, status, bytes_done, bytes_total, speed_bps, eta_secs })
    }
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w))
    }
    /// An event starting within the hour.
    fn next_event(&self) -> Option<usize> {
        self.events.iter().position(|e| !e.all_day && e.start >= self.now - 300 && e.start <= self.now + 3600)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn can_undo(&self, p: Part) -> bool {
        self.before_reset.get(&p).is_some_and(|v| !v.is_empty())
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Everything somebody could have changed. No `..` here: a new setting has to be given a page as well.
    fn changed() -> Config {
        use smooth_core::config::*;
        let mut c = Config::parse(
            r##"
[wallpaper]
folder = "D:/Wall"
[[wallpaper.films]]
path = "D:/Wall/sea.mp4"
[gestures]
enabled = true
quiet_windows = false
distance = 20.0
tap = 300
reversed = true
slide = true
[gestures.deeds]
3-tap = "mute"
[fans]
accepted = true
pc = "1"
guard = 80
warn = true
warn_cpu = 80
warn_gpu = 75
rules = [{ id = "nv:0", preset = "manual", percent = 60 }]
[phone]
max_size = 1920
bitrate_mbps = 20
max_fps = 120
audio = false
turn_screen_off = true
stay_awake = false
always_on_top = true
[vpn]
kind = "mullvad"
look_up = true
hide_address = false
show_country = false
favourites = [{ kind = "mullvad", place = { id = "se", name = "Sweden", code = "SE" } }]
[general]
language = "fr"
name = "Ola"
size = "large"
replace_taskbar = false
quiet_windows = false
win_key = false
alt_tab = false
media_keys = false
clips_key = false
fold_key = false
win_x_key = true
run_key = true
lock_keys = true
emoji_key = true
desktop_menu = true
file_menu = true
preview_key = true
clock = "h12"
seconds = true
clock_calendar = true
clocks = [{ zone = "Tokyo Standard Time", name = "Tokyo" }]
week_starts_monday = false
welcomed = true
updates = false
auto_update = true
soft_patches = false
suggest = false
[look]
theme = "light"
glass = "live"
tint = 0.5
accent = "#ff0000"
glass_colour = "#00ff00"
font = "Arial"
style = "calm"
speed = "snappy"
marquee = false
album_colour = false
corners = 0.25
[bar.screens.two]
edge = "right"
shown = false
apps_width = 300.0
[bar]
shown = false
edge = "top"
order = ["pill", "status", "network", "notifications"]
all_screens = false
hide = "never"
folded = true
reserve_space = false
magnify = false
magnify_style = "focused"
icon_highlight = true
marks = false
labels = false
show_desktop = false
space_hide_others = false
space_close_others = true
app_scroll_volume = false
app_recent = false
peek = false
apps_on = "own"
window_pairs = false
zones = true
zones_layout = "thirds"
pill_size = 1.2
pill_width = 300.0
apps_width = 400.0
gap = 20.0
free_pills = false
placed = ["pill"]
launcher = true
pins = ["a"]
hidden_apps = ["b"]
start_pins = ["c"]
[bar.spots]
pill = 0.5
[bar.folds]
a = 0.5
[bar.icons]
a = "x.png"
[bar.app_recent_pins]
a = ["C:/pinned.txt"]
[bar.app_recent_hidden]
a = ["C:/hidden.txt"]
[bar.stage]
enabled = true
shortcut = false
hide = "edge-only"
side = "right"
grouping = "single-window"
fit_maximized = false
nudge_clear = false
desktop_click = false
excluded = ["pip.exe"]
[home]
blocks = ["calendar", "music", "timer", "apps", "clipboard", "lists"]
apps = true
search = false
app_pins = ["a"]
app_often = false
app_skip = ["b"]
clips = true
clips_rows = 5
lists = false
media = false
media_disabled = ["chrome.exe"]
timer = false
stash = false
todo = false
notifications = false
calendar = false
focus_minutes = 45
[quick]
controls = ["volume"]
[weather]
units = "fahrenheit"
town = { name = "Rabat", region = "", lat = 34.0, lon = -6.8 }
show_on_bar = false
[search]
style = "panel"
from = "pill"
engine = "bing"
files = false
recent = false
recent_pins = ["C:/pinned.txt"]
recent_hidden = ["C:/hidden.txt"]
all_apps = false
ai = "claude"
big = false
talks = false
enter = "ai"
fast = false
[search.places]
claude = "D:/x/claude.exe"
[search.models]
ollama = "m"
[alerts]
do_not_disturb = true
place = "top-right"
center = "pill"
sort = "by-time"
swipe = false
codes = false
seconds = 10
shots = false
clips = false
muted = ["m"]
[sounds]
set = "calm"
quiet = false
[sounds.own]
mail = "silent"
[games]
step_aside = false
start_key = false
alt_tab = false
win_lock_key = true
auto_win_lock = true
exes = ["g.exe"]
[feeds]
calendars = ["https://a.b/c.ics"]
clipboard = false
[ai]
claude = false
antigravity = false
codex = false
sources = ["x.json"]
number = "week"
count = "used"
detail = "names"
warn = false
"##,
        );
        c.ai.accounts.insert("me".into(), Seat::Hidden);
        c.quick.sizes.insert(Control::Volume, ControlSize::Compact);
        c.look.match_win.enabled = true;
        c.look.match_win.accent = true;
        c.look.match_win.theme = true;
        c.look.match_win.borders = true;
        c.look.match_win.title_bars = true;
        c.look.match_win.corners = true;
        c.look.match_win.backdrop = true;
        c.look.widgets.enabled = true;
        c.look.widgets.clock.x = 120.0;
        c.look.reduce_motion = true;
        c.search.local_idle = LocalIdle::Long;
        c.search.warm = true;
        c.general.switcher_style = SwitcherStyle::Icons;
        c.general.win_x_key = false;
        c.general.run_key = false;
        c.general.lock_keys = false;
        c.general.emoji_key = false;
        c.general.desktop_menu = false;
        c.general.desktop_icons = false;
        c.general.file_menu = false;
        c.general.explorer_normal_click = false;
        c.general.titlebar_menu = true;
        c.general.preview_key = false;
        c.general.shortcuts_v12 = false;
        c.general.tips_enabled = false;
        c.home.tabs = vec![smooth_core::config::HomeTabId::Home, smooth_core::config::HomeTabId::Phone, smooth_core::config::HomeTabId::Shelf];
        c.home.focus_hide_pills = false;
        c.home.pomodoro = false;
        c.home.pomodoro_break_minutes = 10;
        c.home.show_deadlines = false;
        c.home.modes.enabled = true;
        c.home.modes.override_mode = smooth_core::productivity::DayMode::Work;
        c.alerts.monitor = smooth_core::config::AlertMonitor::Cursor;
        c.alerts.stay_on_primary = true;
        c.alerts.muted_categories = vec![smooth_core::notes::NoteCategory::Social];
        c.alerts.silent_rules = vec![smooth_core::notes::AppSilenceRule { app: "slack".into(), start_min: 18 * 60, end_min: 9 * 60, during_focus: true }];
        c.alerts.meeting_auto_dnd = false;
        c.general.start_key = StartKey::AltSpace;
        shortcuts::give(&mut c, Action::Quick, Combo::new(MOD_CTRL | MOD_ALT, 0x51));
        c.general.clips_extras = false;
        c.bar.stage.remember_sizes = true;
        c.bar.stage.disabled_monitors = vec![r"\\.\DISPLAY2".into()];
        c.bar.stage.live_previews = true;
        c.bar.face.edge_gap = 24.0;
        c.bar.face.apps_auto_fit = false;
        c.bar.locked = true;
        c.bar.pinned_tray = vec!["discord.exe|1".into()];
        c.bar.show_tray_chevron = false;
        c.lan_share.enabled = true;
        c.lan_share.alias = "Desk".into();
        c.lan_share.device_model = "PC".into();
        c.lan_share.device_type = "laptop".into();
        c.lan_share.fingerprint = "fp1".into();
        c.lan_share.port = 53318;
        c.lan_share.multicast_addr = "224.0.0.168".into();
        c.lan_share.https = false;
        c.lan_share.legacy_subnet_scan = true;
        c.lan_share.save_dir = "C:/Downloads".into();
        c.lan_share.auto_accept = true;
        c.lan_share.pin = "1234".into();
        c.lan_share.pause_in_games = false;
        c.lan_share.progress = smooth_core::lanshare::SmooveDropProgress::Both;
        c.qos = smooth_core::qos::QosCfg { unit: smooth_core::qos::NetSpeedUnit::Mbps, presets_bps: [1_000_000, 8_000_000, 50_000_000], two_lines: true };
        c.camera = smooth_core::config::CameraCfg { preferred_device: "USB Cam".into(), mirrored: false };
        c.voice = VoiceCfg {
            enabled: true,
            trigger: VoiceTrigger::WinHold,
            alt_space: true,
            wake_word: true,
            wake_phrase: "Smoove".into(),
            wake_in_fullscreen: false,
            model: VoiceModel::Accurate,
            language: VoiceLang::Fr,
            auto_send: false,
            smart_actions: false,
            duck_media: false,
            chime: false,
            read_answers: false,
            tts_backend: TtsBackend::Piper,
            input_device: "mic-1".into(),
            output_device: "spk-1".into(),
        };
        c
    }
    fn flat(c: &Config) -> std::collections::BTreeMap<String, String> {
        let v = serde_json::to_value(c).unwrap();
        let mut out = std::collections::BTreeMap::new();
        for (section, keys) in v.as_object().unwrap() {
            for (k, v) in keys.as_object().unwrap() {
                out.insert(format!("{section}.{k}"), v.to_string());
            }
        }
        out
    }
    #[test]
    fn whoever_is_chosen_answers_and_nobody_else() {
        use ask::Tool;
        for some in 0u32..64 {
            let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false });
            st.ai = Tool::ALL.into_iter().enumerate().filter(|(i, _)| some & 1 << i != 0).map(|t| t.1).collect();
            for full in [false, true] {
                if full {
                    st.models = [(Tool::Ollama, vec!["a:1b".into(), "b:latest".into()]), (Tool::LmStudio, vec!["b".into()])].into();
                }
                for (i, w) in st.answerers().into_iter().enumerate() {
                    st.cfg.search.ai = Some(w.tool);
                    st.cfg.search.models.remove(&w.tool);
                    if !w.model.is_empty() {
                        st.cfg.search.models.insert(w.tool, w.model.clone());
                    }
                    assert_eq!((st.usual_row(), st.answers_usually()), (Some(i), Some(w)));
                }
            }
            // A model that is gone is not quietly replaced by another.
            if st.ai.contains(&Tool::Ollama) {
                st.cfg.search.ai = Some(Tool::Ollama);
                st.cfg.search.models.insert(Tool::Ollama, "gone".into());
                assert_eq!((st.usual_row(), st.answers_usually().unwrap().model.as_str()), (None, "gone"));
            }
        }
    }
    #[test]
    fn the_changed_settings_are_all_changed() {
        let (a, b) = (flat(&changed()), flat(&Config::default()));
        let same: Vec<_> = a.iter().filter(|(k, v)| b.get(*k) == Some(v)).map(|(k, _)| k).collect();
        assert!(same.is_empty(), "add these to `changed`: {same:?}");
    }
    #[test]
    fn every_setting_belongs_to_a_page() {
        let mut c = changed();
        for p in Page::ALL {
            assert!(!Part::Page(p).is_default(&c), "{p:?}");
            p.copy(&Config::default(), &mut c);
            assert!(Part::Page(p).is_default(&c), "{p:?}");
        }
        // The quick settings have a button of their own.
        let (a, b) = (flat(&c), flat(&Config::default()));
        let left: Vec<_> = a.iter().filter(|(k, v)| b.get(*k) != Some(v)).map(|(k, _)| k.as_str()).collect();
        assert_eq!(left, ["general.welcomed", "quick.controls", "quick.sizes", "wallpaper.films"]);
    }
    #[test]
    fn a_reset_page_comes_back_whole() {
        for p in Page::ALL {
            let (was, mut c) = (changed(), changed());
            p.copy(&Config::default(), &mut c);
            assert_ne!(c, was, "{p:?}");
            p.copy(&was, &mut c);
            assert_eq!(c, was, "{p:?}");
        }
    }
    #[test]
    fn a_page_leaves_the_others_alone() {
        let mut c = changed();
        Page::Look.copy(&Config::default(), &mut c);
        let (now, was) = (flat(&c), flat(&changed()));
        for k in now.keys().filter(|k| now[*k] != was[*k]) {
            assert!(k.starts_with("look.") || k == "general.size" || k == "wallpaper.folder", "{k}");
        }
        // The apps stay in the pill when only the bar starts afresh.
        let mut c = changed();
        Page::Bar.copy(&Config::default(), &mut c);
        assert!(c.home.apps && !c.bar.face.order.contains(&Island::Apps));
    }
    #[test]
    fn everything_goes_back_but_the_welcome() {
        let mut c = changed();
        Part::All.copy(&Config::default(), &mut c);
        assert!(c.general.welcomed && Part::All.is_default(&c));
        c.general.welcomed = false;
        assert_eq!(c, Config::default());
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn a_launcher_shows_only_what_is_pinned() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Config::default(), look);
        st.tasks = [("mail", true, vec![1]), ("web", false, vec![2, 3]), ("notes", true, vec![])].map(|(id, pinned, windows)| Task { id: id.into(), windows, pinned }).into();
        let ids = |st: &State| st.dock().iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&st), ["mail", "web", "notes"]);
        st.cfg.bar.launcher = true;
        assert_eq!(ids(&st), ["mail", "notes"]);
    }
    #[test]
    fn top_right_banners_stay_out_of_the_pill_and_stack() {
        use smooth_core::config::AlertPlace;
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Config::default(), look);
        let soon = Instant::now() + Duration::from_secs(10);
        let note = |id| os::notify::Note { id, uid: id as u64, app: "Mail".into(), title: format!("Msg {id}"), body: "Hi".into(), ..Default::default() };
        for id in 1..=5 {
            st.push_toast(note(id), soon, To::Sender);
        }
        assert_eq!(st.toasts.len(), MAX_TOASTS);
        assert_eq!(st.toasts[0].note.id, 5);
        st.cfg.alerts.place = AlertPlace::TopRight;
        assert_eq!(st.pill(), Pill::Idle);
        assert_eq!(st.banner_ids(Instant::now()).len(), MAX_TOASTS);
        st.cfg.alerts.place = AlertPlace::Pill;
        assert_eq!(st.pill(), Pill::Toast);
        assert!(st.banner_ids(Instant::now()).is_empty());

        // During a game, a player-triggered clip notification surfaces as a banner even if desktop alerts use the pill.
        st.playing = true;
        st.push_toast(note(6), soon, To::Clip(r"C:\Videos\clip.mp4".into()));
        let now = Instant::now();
        assert_eq!(st.banner_ids(now).len(), 1);
        assert!(st.has_clip_banner(now));
    }
    #[test]
    fn sender_resolves_case_insensitive_aumids_prefixes_and_open_windows() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Config::default(), look);
        st.apps = vec![
            os::apps::App { id: "Brave".into(), name: "Brave".into(), ..Default::default() },
            os::apps::App { id: "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App".into(), name: "WhatsApp".into(), ..Default::default() },
        ];
        st.wins = vec![os::wins::Win {
            hwnd: 42,
            title: "Discord".into(),
            aumid: "com.squirrel.Discord.Discord".into(),
            exe: r"C:\Users\Me\AppData\Local\Discord\app-1.0\Discord.exe".into(),
            pid: 99,
            minimized: false,
            monitor: 1,
        }];
        st.owner.insert(42, r"C:\Users\Me\AppData\Local\Discord\app-1.0\Discord.exe".into());

        let note = |aumid: &str, app: &str| os::notify::Note { aumid: aumid.into(), app: app.into(), ..Default::default() };
        assert_eq!(st.sender(&note("brave.UserData.Default", "Brave")), "Brave");
        assert_eq!(st.sender(&note("5319275a.whatsappdesktop_cv1g1gvanyjgm!app", "")), "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App");
        assert_eq!(st.sender(&note("com.squirrel.discord.discord", "Discord")), r"C:\Users\Me\AppData\Local\Discord\app-1.0\Discord.exe");
        assert_eq!(st.sender(&note("", "Discord")), r"C:\Users\Me\AppData\Local\Discord\app-1.0\Discord.exe");
    }
    #[test]
    fn animations_stay_on_when_windows_performance_disables_system_animations() {
        // Simulates Windows Advanced System Settings -> Performance -> "Adjust for best performance"
        // (SPI_GETCLIENTAREAANIMATION = false, transparency = false).
        let perf_look = os::util::SystemLook { dark: true, transparency: false, animations: false, h24: true, french: false };
        let mut st = State::new(Config::default(), perf_look);
        assert!(st.animations(), "Smoove animations must stay enabled by default even when Windows disables client-area animations");
        st.cfg.look.reduce_motion = true;
        assert!(!st.animations(), "Smoove's own Reduce motion switch must disable animations");
    }
    #[test]
    fn pill_toast_skips_expired_head_and_respects_alerts_off() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: false, h24: true, french: false };
        let mut st = State::new(Config::default(), look);
        st.cfg.alerts.place = smooth_core::config::AlertPlace::Pill;
        let past = Instant::now() - Duration::from_secs(5);
        let future = Instant::now() + Duration::from_secs(30);
        st.push_toast(os::notify::Note { title: "live".into(), ..Default::default() }, future, To::Offer);
        st.push_toast(os::notify::Note { title: "expired".into(), ..Default::default() }, past, To::Sender);
        assert_eq!(st.pill_toast().map(|t| t.note.title.as_str()), Some("live"));
        st.cfg.alerts.place = smooth_core::config::AlertPlace::Off;
        assert!(st.pill_toast().is_none());
    }

    #[test]
    fn keyed_self_toasts_replace_in_place_while_app_toasts_stack() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: false, h24: true, french: false };
        let mut st = State::new(Config::default(), look);
        let soon = Instant::now() + Duration::from_secs(10);
        // Real incoming app notifications stack normally.
        st.push_toast(os::notify::Note { id: 1, title: "Alice".into(), ..Default::default() }, soon, To::Sender);
        st.push_toast(os::notify::Note { id: 2, title: "Bob".into(), ..Default::default() }, soon, To::Sender);
        assert_eq!(st.toasts.len(), 2);
        // Rapid Smoove self-toggles with the same replace_key update in place instead of stacking.
        st.push_toast_keyed("toggle-stage", None, os::notify::Note { title: "StageFlow on".into(), ..Default::default() }, soon, To::SelfToggle);
        st.push_toast_keyed("toggle-stage", None, os::notify::Note { title: "StageFlow off".into(), ..Default::default() }, soon, To::SelfToggle);
        st.push_toast_keyed("toggle-stage", None, os::notify::Note { title: "StageFlow on".into(), ..Default::default() }, soon, To::SelfToggle);
        assert_eq!(st.toasts.len(), 3);
        assert_eq!(st.toasts.iter().filter(|t| t.replace_key == Some("toggle-stage")).count(), 1);
    }
}
