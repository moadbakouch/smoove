//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{AlertPlace, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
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
    Home,
    /// Which apps are in there.
    PillApps,
    /// The same for the bar.
    BarApps,
    Notifications,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    /// The volume of one app, above its icon.
    AppVolume,
    Banner(u64),
    Settings(Page),
    Welcome(u8),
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
    StartApp(String),
    PillApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Apps,
    Search,
    Alerts,
    Keys,
    Games,
    Ai,
    Feeds,
    Privacy,
    About,
}
impl Page {
    pub const ALL: [Page; 13] = [Page::General, Page::Look, Page::Bar, Page::Home, Page::Apps, Page::Search, Page::Alerts, Page::Keys, Page::Games, Page::Ai, Page::Feeds, Page::Privacy, Page::About];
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
    WifiPassword,
    Town,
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
    SettingsSearch,
    /// The name for a new workspace, and another one for an old.
    SpaceName,
    /// The search among all apps, for those in the pill.
    PillApps,
    SpaceRename,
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
    PillSize,
    PillWidth,
    Corners,
    Gap,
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
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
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
    Window(isize),
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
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
    NoteOpen(u32),
    NoteDismiss(u32),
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
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    /// Ask for a new version now.
    LookForUpdate,
    ReportBug,
    Update,
    ColorPicker,
    ToggleColorPicker(ColorKind),
    PickScreenColor(ColorKind),
    SettingsQuery(String),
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
    pub size: (f32, f32),
}

/// Something the pill or a banner says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub seq: u64,
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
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
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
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
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Media,
    Next(usize),
    Idle,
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
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub media_sources: Vec<String>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toasts: Vec<Toast>,
    toast_seq: u64,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub app_mixer: Option<AppMixer>,
    pub app_mixer_pending: Option<(String, String, Rect, isize)>,
    pub quick_edit: bool,
    pub quick_drag: Option<QuickDrag>,
    /// For a picture: nothing is left to the compositor.
    pub flat: bool,
    /// A slider is being dragged.
    pub sliding: bool,
    /// The island on the pointer, for which the others make room.
    pub lead: Option<Island>,
    /// The apps used the most, and how far the line of apps in the pill has been scrolled.
    pub often: Vec<String>,
    pub strip_at: usize,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub spaces: Vec<smooth_core::spaces::Space>,
    /// The workspace that was opened or saved last.
    pub space_now: Option<u64>,
    /// The one being renamed, and the one about to be deleted.
    pub space_edit: Option<u64>,
    pub space_doomed: Option<u64>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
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
    pub win_locked: bool,
    pub color_picker: Option<ColorKind>,
    /// `(hue, sat, lit)` of each picker: black and white have no hue to read back.
    pub picker_hsl: [Option<(f32, f32, f32)>; 2],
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
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            media_sources: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toasts: vec![],
            toast_seq: 0,
            code: None,
            shot: None,
            volume_until: None,
            app_mixer: None,
            app_mixer_pending: None,
            quick_edit: false,
            quick_drag: None,
            flat: false,
            sliding: false,
            lead: None,
            often: vec![],
            strip_at: 0,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            spaces: vec![],
            space_now: None,
            space_edit: None,
            space_doomed: None,
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            desktop_saved: vec![],
            desktop_stubborn: vec![],
            desktop_placing: vec![],
            desktop_snap_passes: 0,
            monitor: 0,
            claude_ready: false,
            autostart: false,
            win_locked: false,
            color_picker: None,
            picker_hsl: [None, None],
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
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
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
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    pub fn push_toast(&mut self, note: os::notify::Note, until: Instant, to: To) -> &mut Toast {
        if note.id != 0 {
            self.toasts.retain(|t| t.note.id != note.id);
        }
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toasts.insert(0, Toast { seq, note, until, to });
        self.toasts.truncate(MAX_TOASTS);
        &mut self.toasts[0]
    }
    pub fn toast_by_seq(&self, seq: u64) -> Option<&Toast> {
        self.toasts.iter().find(|t| t.seq == seq)
    }
    /// What can be done about it right there, the most likely first.
    pub fn answers(&self, t: &Toast) -> Vec<(&'static str, Act)> {
        match t.to {
            To::Sender => vec![],
            To::Offer => vec![(tr("Update now"), Act::Update), (tr("What is new"), Act::ToastOpen(t.seq))],
            To::Update => vec![(tr("What is new"), Act::ToastOpen(t.seq)), (tr("Report a bug"), Act::ReportBug)],
            To::Crash => vec![(tr("Report a bug"), Act::ReportBug)],
        }
    }
    /// How far the version it is about has come, and what is being done.
    pub fn progress(&self, t: &Toast) -> Option<(f32, &'static str)> {
        match self.update.stage {
            _ if t.to != To::Offer => None,
            Stage::Fetching(v) => Some((v, tr("Fetching the new version"))),
            Stage::Ready => Some((1.0, tr("Starting it"))),
            _ => None,
        }
    }
    pub fn pill_toast(&self) -> Option<&Toast> {
        if self.cfg.alerts.place == AlertPlace::TopRight {
            return None;
        }
        let now = Instant::now();
        self.toasts.first().filter(|t| t.until > now)
    }
    /// Newest first.
    pub fn banner_ids(&self, now: Instant) -> Vec<u64> {
        if self.cfg.alerts.place != AlertPlace::TopRight {
            return vec![];
        }
        self.toasts.iter().filter(|t| t.until > now).map(|t| t.seq).collect()
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.pill_toast().map(|t| t.until);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some(i) = self.next_event() {
            Pill::Next(i)
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// Does a program want the user?
    /// The apps the bar shows.
    pub fn dock(&self) -> Vec<&Task> {
        self.tasks.iter().filter(|t| t.pinned || !self.cfg.bar.launcher).collect()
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
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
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
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false };
        let mut st = State::new(Config::default(), look);
        st.tasks = [("mail", true, vec![1]), ("web", false, vec![2, 3]), ("notes", true, vec![])].map(|(id, pinned, windows)| Task { id: id.into(), windows, pinned }).into();
        let ids = |st: &State| st.dock().iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&st), ["mail", "web", "notes"]);
        st.cfg.bar.launcher = true;
        assert_eq!(ids(&st), ["mail", "notes"]);
    }
    #[test]
    fn top_right_banners_stay_out_of_the_pill_and_stack() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false };
        let mut st = State::new(Config::default(), look);
        let soon = Instant::now() + Duration::from_secs(10);
        let note = |id| os::notify::Note { id, app: "Mail".into(), aumid: String::new(), title: format!("Msg {id}"), body: "Hi".into(), at: 0, face: None, link: None };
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
    }
}
