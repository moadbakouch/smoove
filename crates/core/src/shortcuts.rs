//! What the keys do, and which keys. Only what differs from the usual is kept in the settings.
use crate::config::{Config, StartKey, MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const VK_WIN: u16 = 0x5B;
const TAB: u16 = 0x09;
const SPACE: u16 = 0x20;

/// A key with others held down. Without a key: nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Combo {
    pub mods: u8,
    pub vk: u16,
}

/// Why keys cannot be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// Ctrl, Alt or Win has to be held, or they would be gone for writing.
    Alone,
    /// Windows never gives them away, or nobody should take them.
    Windows,
    /// Ctrl and a letter: copying, saving and the like.
    Programs,
    /// Here the key has to be a number.
    Number,
    /// Ctrl, Alt and Win together lock the Windows key, while that is switched on.
    Lock,
}

/// What can have other keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Action {
    Start,
    Search,
    Quick,
    Tray,
    Tasks,
    /// These five go with a number from 1 to 9.
    App,
    AppNew,
    AppLast,
    AppMenu,
    AppAdmin,
    Clips,
    Emoji,
    Run,
    WinX,
    SwitchStay,
    Fold,
    Stage,
    Voice,
}

/// The circumstances that decide whether a shortcut counts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    /// A game is in front: only what was allowed there.
    pub game: bool,
    /// The bar floats, so it can be folded.
    pub floating: bool,
    pub voice: bool,
}

/// What a key is called on the keyboard of the user, for the ones that are not the same everywhere.
pub static NAME: OnceLock<fn(u16) -> Option<String>> = OnceLock::new();

pub fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}
fn is_number(vk: u16) -> bool {
    (0x31..=0x39).contains(&vk)
}

const NAMED: [(u16, &str); 24] = [
    (SPACE, "Space"),
    (TAB, "Tab"),
    (0x0D, "Enter"),
    (0x1B, "Esc"),
    (0x08, "Backspace"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x24, "Home"),
    (0x23, "End"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2C, "PrintScreen"),
    (0x13, "Pause"),
    (0x14, "CapsLock"),
    (0x5D, "Menu"),
    (0x6A, "Num*"),
    (0x6B, "NumPlus"),
    (0x6D, "Num-"),
    (0x6E, "Num."),
    (0x6F, "Num/"),
];

/// The same on every keyboard, so that it can be kept.
fn plain_name(vk: u16) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x60..=0x69 => Some(format!("Num{}", vk - 0x60)),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0xC0 => Some("`".into()),
        _ => NAMED.iter().find(|n| n.0 == vk).map(|n| n.1.to_string()),
    }
}
/// What is written on the key.
fn key_label(vk: u16) -> String {
    let own = || NAME.get().and_then(|f| f(vk)).filter(|s| !s.trim().is_empty());
    match vk {
        0x25..=0x28 => ["←", "↑", "→", "↓"][vk as usize - 0x25].into(),
        0xBA..=0xE2 => own().unwrap_or_else(|| {
            const US: [(u16, &str); 11] = [(0xBA, ";"), (0xBB, "="), (0xBC, ","), (0xBD, "-"), (0xBE, "."), (0xBF, "/"), (0xC0, "`"), (0xDB, "["), (0xDC, "\\"), (0xDD, "]"), (0xDE, "'")];
            US.iter().find(|n| n.0 == vk).map_or_else(|| format!("VK{vk:02X}"), |n| n.1.into())
        }),
        _ => plain_name(vk).or_else(own).unwrap_or_else(|| format!("VK{vk:02X}")),
    }
}
fn key_of(s: &str) -> Option<u16> {
    match s {
        "return" => return Some(0x0D),
        "backquote" | "grave" => return Some(0xC0),
        _ => {}
    }
    (1..0xFF).find(|vk| plain_name(*vk).is_some_and(|n| n.eq_ignore_ascii_case(s))).or_else(|| s.strip_prefix("vk").and_then(|h| u16::from_str_radix(h, 16).ok()).filter(|v| (1..0xFF).contains(v)))
}

const MODS: [(u8, &str); 4] = [(MOD_CTRL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")];

impl Combo {
    pub const NONE: Combo = Combo { mods: 0, vk: 0 };
    pub const fn new(mods: u8, vk: u16) -> Self {
        Self { mods, vk }
    }
    pub fn is_none(self) -> bool {
        self.vk == 0
    }
    fn written(self, key: String, between: &str) -> String {
        // Windows itself says Win + Shift + S, but Ctrl + Alt + Win.
        let win_first = self.mods & MOD_WIN != 0;
        let mut v: Vec<&str> = if win_first { vec!["Win"] } else { vec![] };
        v.extend(MODS.iter().filter(|m| self.mods & m.0 != 0 && m.0 != MOD_WIN).map(|m| m.1));
        v.push(&key);
        v.join(between)
    }
    /// As it is shown.
    pub fn label(self) -> String {
        match self.vk {
            0 => String::new(),
            VK_WIN => self.written("Win".into(), " + "),
            vk => self.written(key_label(vk), " + "),
        }
    }
    pub fn parse(s: &str) -> Option<Combo> {
        let low = s.trim().to_ascii_lowercase();
        if low.is_empty() {
            return Some(Combo::NONE);
        }
        let mut c = Combo::NONE;
        for part in low.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "ctrl" | "control" => c.mods |= MOD_CTRL,
                "alt" => c.mods |= MOD_ALT,
                "shift" => c.mods |= MOD_SHIFT,
                "win" | "super" | "meta" => c.mods |= MOD_WIN,
                _ => c.vk = key_of(part)?,
            }
        }
        (c.vk != 0).then_some(c)
    }
    /// As it is kept.
    pub fn id(self) -> String {
        if self.is_none() {
            return String::new();
        }
        let mut v: Vec<String> = MODS.iter().filter(|m| self.mods & m.0 != 0).map(|m| m.1.to_ascii_lowercase()).collect();
        v.push(plain_name(self.vk).map_or_else(|| format!("vk{:02x}", self.vk), |n| n.to_ascii_lowercase()));
        v.join("+")
    }
    /// Keys that `a` must not have.
    pub fn refused(self, a: Action) -> Option<No> {
        let m = self.mods;
        if self.is_none() || a == Action::Start && self == Combo::new(0, VK_WIN) {
            return None;
        }
        let strong = m & (MOD_CTRL | MOD_ALT | MOD_WIN) != 0;
        let f = (0x70..=0x87).contains(&self.vk);
        if is_modifier(self.vk) || !strong && !(f && (m != 0 || self.vk >= 0x7C)) {
            return Some(No::Alone);
        }
        let windows = match self.vk {
            // Win+L, Win+Tab and Win+Shift+S
            0x4C => m & MOD_WIN != 0,
            TAB => m & MOD_WIN != 0 || m & MOD_CTRL == 0,
            0x53 => m == MOD_WIN | MOD_SHIFT,
            // Ctrl+Alt+Del, Alt+F4, the task manager, and the windows of one app
            0x2E => m & (MOD_CTRL | MOD_ALT) == MOD_CTRL | MOD_ALT,
            0x73 => m == MOD_ALT,
            0x1B => m == MOD_ALT || m == MOD_CTRL | MOD_SHIFT,
            0x14 => m & MOD_ALT != 0,
            _ => false,
        };
        // Shift more walks through the apps backwards, and that must not be anything of Windows either.
        let back = a == Action::Tasks && m & MOD_SHIFT == 0 && Combo::new(m | MOD_SHIFT, self.vk).refused(a) == Some(No::Windows);
        if windows || back {
            return Some(No::Windows);
        }
        if m == MOD_CTRL && matches!(self.vk, 0x30..=0x5A | TAB | 0x0D | 0x08 | 0x2E | 0x25..=0x28) {
            return Some(No::Programs);
        }
        (a.numbered() && !is_number(self.vk)).then_some(No::Number)
    }
}

impl Action {
    pub const ALL: [Action; 18] = {
        use Action::*;
        [Start, Search, Quick, Tray, Tasks, App, AppNew, AppLast, AppMenu, AppAdmin, Clips, Emoji, Run, WinX, SwitchStay, Fold, Stage, Voice]
    };
    /// It is kept under this name; never change one.
    pub fn id(self) -> &'static str {
        use Action::*;
        match self {
            Start => "start",
            Search => "search",
            Quick => "quick-settings",
            Tray => "background-apps",
            Tasks => "walk-apps",
            App => "app",
            AppNew => "app-new-window",
            AppLast => "app-last-window",
            AppMenu => "app-menu",
            AppAdmin => "app-admin",
            Clips => "clipboard",
            Emoji => "emoji",
            Run => "run",
            WinX => "power-menu",
            SwitchStay => "switcher-stays",
            Fold => "fold-bar",
            Stage => "stageflow",
            Voice => "voice",
        }
    }
    pub fn from_index(i: u8) -> Option<Action> {
        Self::ALL.get(i as usize).copied()
    }
    /// It goes with every number from 1 to 9.
    pub fn numbered(self) -> bool {
        matches!(self, Action::App | Action::AppNew | Action::AppLast | Action::AppMenu | Action::AppAdmin)
    }
    pub fn usual(self) -> Combo {
        use Action::*;
        let (mods, vk) = match self {
            Start => (0, VK_WIN),
            Search => (MOD_WIN, 0x53),
            Quick => (MOD_WIN, 0x41),
            Tray => (MOD_WIN, 0x42),
            Tasks => (MOD_WIN, 0x54),
            App => (MOD_WIN, 0x31),
            AppNew => (MOD_WIN | MOD_SHIFT, 0x31),
            AppLast => (MOD_WIN | MOD_CTRL, 0x31),
            AppMenu => (MOD_WIN | MOD_ALT, 0x31),
            AppAdmin => (MOD_WIN | MOD_CTRL | MOD_SHIFT, 0x31),
            Clips => (MOD_WIN, 0x56),
            Emoji => (MOD_WIN, 0xBE),
            Run => (MOD_WIN, 0x52),
            WinX => (MOD_WIN, 0x58),
            SwitchStay => (MOD_CTRL | MOD_ALT, TAB),
            Fold => (MOD_CTRL | MOD_ALT, 0x42),
            Stage => (MOD_CTRL | MOD_ALT, 0x53),
            Voice => (MOD_ALT, SPACE),
        };
        Combo { mods, vk }
    }
    /// A second one that goes with the usual keys, unless something else has it.
    fn second(self) -> Option<Combo> {
        match self {
            Action::Search => Some(Combo::new(MOD_WIN, 0x51)),
            Action::Emoji => Some(Combo::new(MOD_WIN, 0xBA)),
            _ => None,
        }
    }
    fn of(self, c: &Config) -> Combo {
        match self {
            Action::Start => c.general.start_key.combo(),
            _ => c.shortcuts.0.get(&self).copied().unwrap_or(self.usual()),
        }
    }
    /// Would anybody notice if it was pressed? Those that belong to the Windows key follow its switch, unless they
    /// have keys without it by now.
    fn counts(self, c: &Config, now: Now) -> bool {
        use Action::*;
        let g = &c.general;
        if now.game {
            return match self {
                Start => c.games.start_key && !g.start_key.is_plain_win(),
                SwitchStay => g.alt_tab && c.games.alt_tab,
                _ => false,
            };
        }
        match self {
            Start => !g.start_key.is_plain_win(),
            _ if self.follows_win() => g.win_key || self.of(c).mods & MOD_WIN == 0,
            Clips => g.clips_key && c.feeds.clipboard,
            Emoji => g.emoji_key,
            Run => g.run_key,
            WinX => g.win_x_key,
            SwitchStay => g.alt_tab,
            Fold => g.fold_key && now.floating,
            Stage => c.bar.stage.shortcut,
            Voice => now.voice && c.voice.enabled && c.voice.alt_space,
            _ => true,
        }
    }
    /// With the Windows key in them, they are off when that belongs to Windows.
    pub fn follows_win(self) -> bool {
        use Action::*;
        matches!(self, Search | Quick | Tray | Tasks | App | AppNew | AppLast | AppMenu | AppAdmin)
    }
}

/// Other keys than the usual ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcuts(BTreeMap<Action, Combo>);

impl Shortcuts {
    pub fn is_usual(&self) -> bool {
        self.0.is_empty()
    }
}
impl Serialize for Shortcuts {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(a, c)| (a.id(), c.id())))
    }
}
impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = BTreeMap::<String, String>::deserialize(d)?;
        // Written by hand or by a newer version: what makes no sense stays as usual.
        let one = |(k, v): (String, String)| {
            let a = *Action::ALL.iter().find(|a| a.id() == k && **a != Action::Start)?;
            let c = Combo::parse(&v).filter(|c| c.refused(a).is_none())?;
            let c = if a.numbered() && !c.is_none() { Combo::new(c.mods, 0x31) } else { c };
            (c != a.usual()).then_some((a, c))
        };
        Ok(Self(raw.into_iter().filter_map(one).collect()))
    }
}

/// The keys of `a` now; nothing if they were taken away.
pub fn of(c: &Config, a: Action) -> Combo {
    a.of(c)
}
/// What is shown for it, like `Win + 1…9`.
pub fn label(c: &Config, a: Action) -> String {
    let k = a.of(c);
    if a.numbered() && !k.is_none() {
        return format!("{}…9", k.label());
    }
    k.label()
}
pub fn is_changed(c: &Config, a: Action) -> bool {
    a.of(c) != a.usual()
}
/// Who has these keys already.
pub fn taken(c: &Config, a: Action, k: Combo) -> Option<Action> {
    if k.is_none() {
        return None;
    }
    Action::ALL.into_iter().filter(|b| *b != a && (*b != Action::Voice || c.voice.enabled && c.voice.alt_space)).find(|b| {
        let has = b.of(c);
        !has.is_none() && has.mods == k.mods && (has.vk == k.vk || is_number(k.vk) && (b.numbered() || a.numbered() && is_number(has.vk)))
    })
}
/// Give `a` these keys. Whoever had them has none afterwards, and Start goes back to the Windows key.
pub fn give(c: &mut Config, a: Action, k: Combo) {
    while let Some(b) = taken(c, a, k) {
        put(c, b, if b == Action::Start { b.usual() } else { Combo::NONE });
    }
    put(c, a, k);
}
fn put(c: &mut Config, a: Action, k: Combo) {
    if a == Action::Start {
        c.general.start_key = StartKey::of(k);
    } else if k == a.usual() {
        c.shortcuts.0.remove(&a);
    } else {
        c.shortcuts.0.insert(a, if a.numbered() && !k.is_none() { Combo::new(k.mods, 0x31) } else { k });
    }
}
pub fn reset(c: &mut Config) {
    c.shortcuts = Shortcuts::default();
    c.general.start_key = StartKey::Win;
}

/// Everything to listen for, the most important first.
pub fn table(c: &Config, now: Now) -> Vec<(Combo, Action)> {
    let on: Vec<Action> = Action::ALL.into_iter().filter(|a| a.counts(c, now)).collect();
    let mut v: Vec<(Combo, Action)> = on.iter().map(|a| (a.of(c), *a)).filter(|x| !x.0.is_none()).collect();
    for a in on.iter().filter(|a| !is_changed(c, **a)) {
        if let Some(k) = a.second().filter(|k| !v.iter().any(|x| x.0 == *k)) {
            v.push((k, *a));
        }
    }
    v
}
/// Which of them is pressed. Shift more than there should be counts for walking through apps and windows: backwards.
pub fn find(table: impl Iterator<Item = (Combo, Action)> + Clone, k: Combo) -> Option<Action> {
    let hit = |x: &(Combo, Action), mods: u8| x.0.mods == mods && (x.0.vk == k.vk || x.1.numbered() && is_number(k.vk));
    let back = (k.mods & MOD_SHIFT != 0).then_some(k.mods & !MOD_SHIFT);
    table.clone().find(|x| hit(x, k.mods)).or_else(|| table.clone().find(|x| matches!(x.1, Action::Tasks | Action::SwitchStay) && back.is_some_and(|m| hit(x, m)))).map(|x| x.1)
}

/// Stands for keys that are not there any more, until the sentence is gone.
const GONE: char = '\u{0}';
/// A text that names the usual keys, with the ones they are now. A sentence about keys that are gone is left out.
pub fn reworded<'a>(c: &Config, text: &'a str) -> Cow<'a, str> {
    let usual = |a: Action| match a {
        Action::Emoji => "Win + .".to_string(),
        _ => a.usual().label(),
    };
    let list: Vec<(String, String)> = (Action::ALL.into_iter().filter(|a| *a != Action::Start))
        .map(|a| (usual(a), a.of(c)))
        .filter(|(was, k)| *was != k.label())
        .flat_map(|(was, k)| {
            let now = if k.is_none() { GONE.to_string() } else { k.label() };
            [(was.replace(' ', ""), now.replace(" + ", "+")), (was, now)]
        })
        .collect();
    if list.is_empty() || !list.iter().any(|x| text.contains(&x.0)) {
        return Cow::Borrowed(text);
    }
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(first) = rest.chars().next() {
        let begins = !out.trim_end().ends_with('+') && !out.ends_with(char::is_alphanumeric);
        let hit = list.iter().find(|x| begins && rest.strip_prefix(x.0.as_str()).is_some_and(|r| !r.starts_with(char::is_alphanumeric) && !r.trim_start().starts_with('+')));
        if let Some(x) = hit {
            out.push_str(&x.1);
            rest = &rest[x.0.len()..];
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    if out.contains(GONE) {
        out = without_gone(&out.replace(&format!(" ({GONE})"), ""));
    }
    Cow::Owned(out)
}
fn without_gone(text: &str) -> String {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let (mut kept, mut from) = (vec![], 0);
    for w in chars.windows(4) {
        // The dot of `Win + .` ends no sentence.
        if !w[0].1.is_whitespace() && matches!(w[1].1, '.' | '!' | '?') && w[2].1 == ' ' && (w[3].1.is_uppercase() || w[3].1 == GONE) {
            kept.push(&text[from..w[2].0]);
            from = w[3].0;
        }
    }
    kept.push(&text[from..]);
    kept.retain(|s| !s.contains(GONE));
    kept.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn k(s: &str) -> Combo {
        Combo::parse(s).unwrap()
    }
    #[test]
    fn walking_backwards_never_takes_what_belongs_to_windows() {
        assert_eq!((k("win+s").refused(Action::Tasks), k("ctrl+esc").refused(Action::Tasks), k("win+s").refused(Action::Quick)), (Some(No::Windows), Some(No::Windows), None));
        let t = table(&Config::default(), Now::default());
        assert_eq!(find(t.iter().copied(), k("ctrl+alt+shift+tab")), Some(Action::SwitchStay));
    }
    #[test]
    fn a_start_key_chosen_long_ago_stays() {
        for s in ["ctrl+k", "ctrl+e", "ctrl+enter", "shift+space"] {
            assert_eq!(StartKey::parse(s).combo(), k(s), "{s}");
        }
        assert_eq!((StartKey::parse("win+l"), StartKey::parse("k"), StartKey::parse("")), (StartKey::Win, StartKey::Win, StartKey::Win));
    }
    #[test]
    fn keys_are_kept_as_they_are() {
        for vk in (1..0xFF).filter(|v| !is_modifier(*v)) {
            for mods in 0..16 {
                let c = Combo::new(mods, vk);
                assert_eq!(Combo::parse(&c.id()), Some(c), "{}", c.id());
                assert!(!c.label().is_empty());
            }
        }
        assert_eq!((k("ctrl + alt+b").label(), k("win+shift+1").label(), k("").is_none()), ("Ctrl + Alt + B".into(), "Win + Shift + 1".into(), true));
        assert!(Combo::parse("ctrl").is_none() && Combo::parse("win+nonsense").is_none());
    }
    #[test]
    fn nothing_usual_collides_or_is_refused() {
        let c = Config::default();
        for a in Action::ALL {
            assert_eq!((a.usual().refused(a), taken(&c, a, a.usual()), is_changed(&c, a)), (None, None, false), "{a:?}");
            assert_eq!(Action::from_index(a as u8), Some(a));
        }
    }
    #[test]
    fn some_keys_are_never_given() {
        for (s, why) in [
            ("win+l", No::Windows),
            ("win+tab", No::Windows),
            ("win+ctrl+tab", No::Windows),
            ("ctrl+alt+delete", No::Windows),
            ("alt+tab", No::Windows),
            ("alt+f4", No::Windows),
            ("win+shift+s", No::Windows),
            ("ctrl+c", No::Programs),
            ("shift+a", No::Alone),
            ("a", No::Alone),
            ("f5", No::Alone),
        ] {
            assert_eq!(k(s).refused(Action::Quick), Some(why), "{s}");
        }
        for s in ["ctrl+alt+q", "win+f1", "f13", "shift+f2", "ctrl+space", "alt+space", "win+e", "ctrl+shift+a"] {
            assert_eq!(k(s).refused(Action::Quick), None, "{s}");
        }
        assert_eq!((k("win+a").refused(Action::App), k("ctrl+alt+3").refused(Action::App)), (Some(No::Number), None));
    }
    #[test]
    fn keys_go_from_one_to_the_other() {
        let mut c = Config::default();
        assert_eq!(taken(&c, Action::Quick, k("win+v")), Some(Action::Clips));
        give(&mut c, Action::Quick, k("win+v"));
        assert_eq!((label(&c, Action::Quick), of(&c, Action::Clips).is_none()), ("Win + V".into(), true));
        give(&mut c, Action::Clips, k("win+a"));
        assert!(taken(&c, Action::Clips, k("win+a")).is_none());
        // Numbers belong to the five as a whole.
        assert_eq!(taken(&c, Action::Quick, k("win+7")), Some(Action::App));
        give(&mut c, Action::App, k("ctrl+alt+4"));
        assert_eq!((label(&c, Action::App), taken(&c, Action::App, k("win+shift+2"))), ("Ctrl + Alt + 1…9".into(), Some(Action::AppNew)));
        // One with a number does not keep the five from having another.
        give(&mut c, Action::Quick, k("win+7"));
        assert_eq!(taken(&c, Action::App, k("win+1")), Some(Action::Quick));
        // Kept, and read again.
        let text = toml::to_string(&c).unwrap();
        let again = Config::parse(&text);
        assert_eq!((&again.shortcuts, again.general.start_key), (&c.shortcuts, c.general.start_key));
        give(&mut c, Action::Start, k("ctrl+space"));
        give(&mut c, Action::Quick, k("ctrl+space"));
        assert!(c.general.start_key.is_plain_win(), "Start always has a key");
        reset(&mut c);
        assert!(c.shortcuts.is_usual() && Action::ALL.iter().all(|a| !is_changed(&c, *a)));
    }
    #[test]
    fn nonsense_in_the_file_is_left_out() {
        let c = Config::parse(
            "[general]\nstart_key = \"alt+space\"\n[shortcuts]\nquick-settings = \"ctrl+alt+q\"\nclipboard = \"win+l\"\nrun = \"\"\nlater = \"win+k\"\nemoji = \"hm\"\napp = \"ctrl+alt+5\"\n",
        );
        assert_eq!(c.general.start_key, StartKey::AltSpace);
        assert_eq!((label(&c, Action::Quick), label(&c, Action::Clips), label(&c, Action::App)), ("Ctrl + Alt + Q".into(), "Win + V".into(), "Ctrl + Alt + 1…9".into()));
        assert!(of(&c, Action::Run).is_none() && !is_changed(&c, Action::Emoji));
    }
    #[test]
    fn what_counts_and_when() {
        let mut c = Config::default();
        let press = |c: &Config, now: Now, s: &str| find(table(c, now).into_iter(), k(s));
        let desk = Now { floating: true, ..Now::default() };
        assert_eq!((press(&c, desk, "win+a"), press(&c, desk, "win+q"), press(&c, desk, "win+shift+6")), (Some(Action::Quick), Some(Action::Search), Some(Action::AppNew)));
        assert_eq!((press(&c, desk, "win+shift+t"), press(&c, desk, "win+shift+a"), press(&c, desk, "win+e")), (Some(Action::Tasks), None, None));
        assert_eq!((press(&c, desk, "ctrl+alt+b"), press(&c, Now::default(), "ctrl+alt+b")), (Some(Action::Fold), None));
        give(&mut c, Action::Quick, k("win+q"));
        give(&mut c, Action::Tray, k("ctrl+alt+t"));
        assert_eq!((press(&c, desk, "win+q"), press(&c, desk, "win+s"), press(&c, desk, "win+a")), (Some(Action::Quick), Some(Action::Search), None));
        // Without the Windows key, what does not need it stays.
        c.general.win_key = false;
        assert_eq!((press(&c, desk, "win+q"), press(&c, desk, "ctrl+alt+t")), (None, Some(Action::Tray)));
        // In games next to nothing.
        give(&mut c, Action::Start, k("alt+space"));
        let game = Now { game: true, ..desk };
        assert_eq!(table(&c, game).iter().map(|x| x.1).collect::<Vec<_>>(), [Action::Start, Action::SwitchStay]);
    }
    #[test]
    fn texts_name_the_keys_there_are() {
        let mut c = Config::default();
        assert!(matches!(reworded(&c, "Press Win + V"), Cow::Borrowed(_)));
        give(&mut c, Action::Clips, k("win+x"));
        give(&mut c, Action::WinX, k("win+v"));
        give(&mut c, Action::App, k("ctrl+alt+1"));
        give(&mut c, Action::Tasks, Combo::NONE);
        let say = |s: &str| reworded(&c, s).into_owned();
        assert_eq!(say("Win + V, Win+X; Win + Volume"), "Win + X, Win+V; Win + Volume");
        assert_eq!(say("Win + 1…9 and Win + 1 to 9, Win + Shift + 1…9"), "Ctrl + Alt + 1…9 and Ctrl + Alt + 1 to 9, Win + Shift + 1…9");
        assert_eq!(say("Win + T, never Win + Tab"), "");
        assert_eq!(say("Walk (Win + T)"), "Walk");
        assert_eq!(say("Emoji on Win + . or Win + Tab. Win + T walks. Écrire."), "Emoji on Win + . or Win + Tab. Écrire.");
    }
}
