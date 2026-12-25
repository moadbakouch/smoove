//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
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

choice!(Edge { Bottom, Top });
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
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
choice!(AlertPlace { TopRight, Pill, Off });
choice!(
    /// The notification centre: its own island, or a tab of the home panel.
    NotesPlace { Pill, Home }
);
choice!(
    /// How far the growing of an icon spreads to its neighbours.
    MagnifyStyle { Focused, Wide }
);
choice!(
    /// Start as a search field in the middle of the screen, or as the full panel.
    StartStyle { Pill, Panel }
);
choice!(ControlSize { Normal, Wide, Compact });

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
    ShowDesktop,
    Settings,
    Tray,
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
        Control::ShowDesktop,
        Control::Settings,
        Control::Tray,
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
            Control::ShowDesktop => "show-desktop",
            Control::Settings => "settings",
            Control::Tray => "tray",
        }
    }
    pub fn from_key(k: &str) -> Option<Control> {
        Self::ALL.iter().copied().find(|c| c.key() == k)
    }
}
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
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
choice!(Lang { Auto, En, Pl });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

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
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Notifications,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
    ];
    /// These cannot be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Notifications | Island::Apps | Island::Status)
    }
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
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
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    pub magnify: bool,
    pub magnify_style: MagnifyStyle,
    pub icon_hover: bool,
    pub labels: bool,
    pub show_desktop: bool,
    /// The wheel over a running app changes its volume.
    pub app_scroll_volume: bool,
    /// 0.8 – 1.35.
    pub pill_size: f32,
    /// 0.75 – 1.6.
    pub pill_width: f32,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    /// Players the pill ignores: app ids, file names or parts of them.
    pub media_disabled: Vec<String>,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub style: StartStyle,
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub place: AlertPlace,
    pub center: NotesPlace,
    pub swipe: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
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

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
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
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Notifications, Apps, Ai],
            all_screens: true,
            hide: Hide::Never,
            reserve_space: true,
            magnify: true,
            magnify_style: MagnifyStyle::Wide,
            icon_hover: true,
            labels: true,
            show_desktop: true,
            app_scroll_volume: true,
            pill_size: 1.0,
            pill_width: 1.0,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, media_disabled: vec![], timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        use Control::*;
        Self { controls: vec![Network, Bluetooth, Sound, Power, Brightness, Volume, Quiet, Focus, Theme, Screenshot, ColorPicker, NightLight, Cast, Accessibility, Tray], sizes: BTreeMap::new() }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { style: StartStyle::Panel, engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, place: AlertPlace::Pill, center: NotesPlace::Home, swipe: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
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
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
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
        };
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        let mut seen_ctrl = std::collections::HashSet::new();
        self.quick.controls.retain(|c| seen_ctrl.insert(*c));
        for (must, at) in [(Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        if !self.bar.order.contains(&Island::Notifications) {
            let after = self.bar.order.iter().position(|i| *i == Island::Pill).or_else(|| self.bar.order.iter().position(|i| *i == Island::Status)).map_or(self.bar.order.len(), |p| p + 1);
            self.bar.order.insert(after.min(self.bar.order.len()), Island::Notifications);
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.05, 0.95) } else { 0.95 };
        self.bar.pill_size = if self.bar.pill_size.is_finite() { self.bar.pill_size.clamp(0.8, 1.35) } else { 1.0 };
        self.bar.pill_width = if self.bar.pill_width.is_finite() { self.bar.pill_width.clamp(0.75, 1.6) } else { 1.0 };
        if !self.look.accent.is_empty() && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        if !self.look.glass_colour.is_empty() && Color::parse(&self.look.glass_colour).is_none() {
            self.look.glass_colour.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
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

#[cfg(test)]
mod tests {
    use super::*;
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
        for must in [Island::Notifications, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert!(!c.bar.order.contains(&Island::Pill), "pill can be turned off in bar.order");
        assert_eq!(Config::parse("not toml ["), Config::default());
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
        assert_eq!(Config::load(&p), Config::default());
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
        assert_eq!(Config::parse("[alerts]\nplace = \"invalid\"\n").alerts.place, AlertPlace::Pill);
    }
    #[test]
    fn custom_shell_options_default_and_round_trip() {
        let def = Config::default();
        assert_eq!((def.alerts.center, def.alerts.swipe, def.search.style, def.bar.icon_hover, def.bar.show_desktop), (NotesPlace::Home, true, StartStyle::Panel, true, true));
        let c =
            Config::parse("[look]\ntint = 0.08\nglass_colour = \"#0f172a\"\n[bar]\nicon_hover = false\nshow_desktop = false\n[alerts]\ncenter = \"pill\"\nswipe = false\n[search]\nstyle = \"pill\"\n");
        assert_eq!((c.look.tint, c.look.glass_colour.as_str(), c.bar.icon_hover, c.bar.show_desktop), (0.08, "#0f172a", false, false));
        assert_eq!((c.alerts.center, c.alerts.swipe, c.search.style), (NotesPlace::Pill, false, StartStyle::Pill));
    }
}
