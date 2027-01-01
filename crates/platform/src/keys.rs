//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::{winkey, Post};
use smooth_core::config::{MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
use smooth_core::shortcuts::{find, Action, Combo};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    /// Win+Alt+1…9: the menu of that app.
    AppMenu(usize),
    /// Win+Ctrl+Shift+1…9: it once more, as administrator.
    AppAdmin(usize),
    /// Win+Ctrl+1…9: the window of it that was used last.
    AppLast(usize),
    /// Win+T: through the apps on the bar; true goes backwards.
    Tasks(bool),
    Quick,
    Tray,
    Search,
    /// Win+V: what was copied.
    Clips,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Alt+Caps Lock pressed; same-app window switcher (true goes backwards).
    SwitchApp(bool),
    /// Ctrl+Alt+Tab: the switcher stays after letting go.
    SwitchStay,
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// Ctrl+Alt+Win toggled Windows key lock (mimics Fn+Win on gaming keyboards).
    WinLock(bool),
    /// Ctrl+Alt+B: fold the bar, or bring it back.
    Fold,
    /// Ctrl+Alt+S: toggle Stage Manager on or off (never touches Win+Tab).
    StageToggle,
    /// B1: Win+X power user menu.
    WinX,
    /// C2: Win+R Run dialog.
    Run,
    /// C1: Caps Lock toggled (bool = new active state). Never swallowed.
    CapsLock(bool),
    /// C1: Num Lock toggled (bool = new active state). Never swallowed.
    NumLock(bool),
    /// C3: Win+. or Win+; emoji picker.
    Emoji,
    /// C4: Spacebar pressed/released on a selected file in Explorer/Desktop for Smoove Preview.
    PreviewDown,
    PreviewUp,
    /// Voice assistant: Win held for 420 ms without another key.
    VoiceDown,
    /// Voice assistant: Win released after VoiceDown fired.
    VoiceUp,
    /// Voice assistant: another key was pressed after VoiceDown while Win was still held.
    VoiceCancel,
    /// Voice assistant: optional Alt+Space toggle.
    VoiceToggle,
    /// Pressed while the settings wait for a new shortcut.
    Recorded(Combo),
}

/// The Windows key on its own.
pub static START: AtomicBool = AtomicBool::new(false);
/// A game is in front, and its Windows key opens Smoove.
pub static IN_GAME: AtomicBool = AtomicBool::new(false);
/// The shortcuts that count now: `(action + 1) << 16 | mods << 8 | vk`, and 0 behind the last one. Read for every key, so
/// without a lock.
static TABLE: [AtomicU32; SHORTCUTS] = [const { AtomicU32::new(0) }; SHORTCUTS];
const SHORTCUTS: usize = 24;
/// The settings wait for a new shortcut. Only while a window of ours has the keyboard.
pub static RECORD: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static LOCK_KEYS: AtomicBool = AtomicBool::new(false);
pub static PREVIEW: AtomicBool = AtomicBool::new(false);
pub static PREVIEW_OPEN: AtomicBool = AtomicBool::new(false);
/// Enables Win-key hold-to-speak / hold-and-release (420 ms threshold).
pub static VOICE_WIN: AtomicBool = AtomicBool::new(false);
/// Set by the shell while a voice session is active so `Esc` can cancel hands-free voice without focus.
pub static VOICE_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_TYPING: AtomicU64 = AtomicU64::new(0);
static PREVIEW_EATEN: AtomicBool = AtomicBool::new(false);
/// Enables the Ctrl+Alt+Win shortcut that toggles Windows key lock.
pub static WIN_LOCK_KEY: AtomicBool = AtomicBool::new(false);
/// When true, plain Windows key presses are swallowed (zero SendInput).
pub static WIN_LOCKED: AtomicBool = AtomicBool::new(false);
/// Set by the shell while the window switcher is open.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
/// It stays open without Alt, until something is chosen.
pub static STAYING: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static STARTING: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

type Table = [u32; SHORTCUTS];
fn pack(list: &[(Combo, Action)]) -> Table {
    debug_assert!(list.len() <= SHORTCUTS);
    let mut t = [0; SHORTCUTS];
    for (to, (k, a)) in t.iter_mut().zip(list) {
        *to = (*a as u32 + 1) << 16 | (k.mods as u32) << 8 | (k.vk as u32 & 0xFF);
    }
    t
}
/// Listen for these from now on.
pub fn set_table(list: &[(Combo, Action)]) {
    for (to, x) in TABLE.iter().zip(pack(list)) {
        to.store(x, Relaxed);
    }
}
/// What the keyboard of the user has on that key.
pub fn name(vk: u16) -> Option<String> {
    let c = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0x7FFF_FFFF;
    char::from_u32(c).filter(|c| !c.is_control() && !c.is_whitespace()).map(|c| c.to_uppercase().to_string())
}

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// By a finger, not by a program.
    by_hand: bool,
    /// Windows itself has seen a Win key held during this press.
    win_async: bool,
    /// When `win` became true, as the keyboard has it.
    win_at: u32,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Voice hold timer fired during this Win press.
    voice_win_active: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
    /// The last one that was pressed while the settings waited for keys.
    recorded: u16,
}
impl Default for Machine {
    fn default() -> Self {
        Self {
            win: false,
            by_hand: false,
            win_async: false,
            win_at: 0,
            used: false,
            kept: false,
            voice_win_active: false,
            alt: false,
            shift: false,
            alt_kept: false,
            down: [false; 256],
            eaten: [false; 256],
            recorded: 0,
        }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
#[derive(Default)]
struct On {
    start: bool,
    table: Table,
    record: bool,
    alt_tab: bool,
    volume: bool,
    lock_keys: bool,
    switching: bool,
    staying: bool,
    win_lock_key: bool,
    win_locked: bool,
    voice_win: bool,
}

/// The modifiers as Windows sees them.
#[derive(Clone, Copy)]
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held, now: u32) {
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL | VK_CONTROL) {
            // These change with this very event.
            return;
        }
        // PowerToys and others keep Win to themselves at first and send it again later, so for a while it is no
        // surprise that Windows has not seen it.
        if self.win {
            if h.win {
                self.win_async = true;
            } else if self.win_async || self.used || now.wrapping_sub(self.win_at) >= 2000 {
                self.used = true;
                self.win = false;
                self.win_async = false;
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        }
        if !h.alt {
            // Preserve `alt_kept` when an eaten switcher key-up (Tab / Caps Lock) arrives just after Alt released.
            let keep_alt = self.eaten[vk as usize & 255] && matches!(VIRTUAL_KEY(vk), VK_TAB | VK_CAPITAL);
            self.alt = false;
            if !keep_alt {
                self.alt_kept = false;
            }
            self.down[VK_LMENU.0 as usize] = false;
            self.down[VK_RMENU.0 as usize] = false;
            self.down[VK_MENU.0 as usize] = false;
        }
        if !h.shift {
            self.shift = false;
            self.down[VK_LSHIFT.0 as usize] = false;
            self.down[VK_RSHIFT.0 as usize] = false;
            self.down[VK_SHIFT.0 as usize] = false;
        }
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
            self.down[VK_CONTROL.0 as usize] = false;
        }
    }
    /// Win went down where we could not see it. From here on it is a press like any other.
    fn adopt(&mut self, vk: u16, now: u32) {
        (self.win, self.by_hand, self.win_async, self.used, self.kept, self.win_at) = (true, true, true, false, false, now);
        self.down[vk as usize & 255] = true;
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On, now: u32, injected: bool) -> Verdict {
        let i = vk as usize & 255;
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) && !on.win_locked {
            // Whoever keeps Win back for a moment sends it again while the finger is still on it. Without a finger on it,
            // it is a press like any other: from a remote desktop, or the button of a mouse.
            if injected && (self.win && self.by_hand || !down && !self.down[i]) {
                return Verdict::default();
            }
            if down && !self.win {
                self.by_hand = !injected;
            }
        }
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on, now);
        if !was && down {
            self.recorded = if on.record && out.swallow { vk } else { 0 };
        }
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if was && self.recorded == vk {
            // Pressed for the settings: none of it is for anybody else, however long the finger stays.
            out.swallow = true;
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On, now: u32) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
                if on.win_lock_key && !on.record && ctrl && self.alt && !self.shift {
                    self.win = false;
                    self.alt_kept = true;
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::WinLock(!on.win_locked)) };
                }
                if on.win_locked {
                    self.win = false;
                    return Verdict { swallow: true, mask: false, key: None };
                }
                if down {
                    if !was && !self.win {
                        (self.win, self.win_async, self.used, self.kept, self.voice_win_active, self.win_at) = (true, false, false, false, false, now);
                    }
                } else if !self.down[VK_LWIN.0 as usize] && !self.down[VK_RWIN.0 as usize] {
                    self.win_async = false;
                    let active = std::mem::replace(&mut self.win, false);
                    let was_voice = std::mem::take(&mut self.voice_win_active);
                    let used = std::mem::take(&mut self.used);
                    let kept = std::mem::take(&mut self.kept);
                    if was_voice {
                        out.mask = true;
                        out.key = Some(Key::VoiceUp);
                    } else if active && (kept || !used && (on.start || on.record)) {
                        out.mask = true;
                        if !kept {
                            out.key = Some(if on.record { Key::Recorded(Action::Start.usual()) } else { Key::Win });
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching && !on.staying {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                }
                self.alt = self.down[VK_LMENU.0 as usize] || self.down[VK_RMENU.0 as usize] || self.down[VK_MENU.0 as usize];
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = self.down[VK_LSHIFT.0 as usize] || self.down[VK_RSHIFT.0 as usize] || self.down[VK_SHIFT.0 as usize];
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
        let right = self.down[VK_RMENU.0 as usize];
        // AltGr is Ctrl and the right Alt to Windows, and writes a letter on many keyboards.
        let writes = right && self.down[VK_LCONTROL.0 as usize];
        let held = [(ctrl, MOD_CTRL), (self.alt, MOD_ALT), (self.shift, MOD_SHIFT), (self.win, MOD_WIN)];
        let pressed = Combo::new(held.iter().filter(|h| h.0).map(|h| h.1).sum(), vk);
        if on.record {
            self.kept |= self.win;
            self.alt_kept |= self.alt;
            // With AltGr it would be kept as Ctrl + Alt, which AltGr never is when it is pressed again.
            let pressed = if writes { Combo::new(pressed.mods & MOD_SHIFT, vk) } else { pressed };
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Recorded(pressed)) };
        }
        // What is typed while the switcher is open belongs to it.
        if !writes && !(on.switching && (self.alt || on.staying && !self.win)) {
            if let Some(a) = find(on.shortcuts(), pressed) {
                self.kept |= self.win;
                self.alt_kept |= self.alt;
                return Verdict { swallow: true, mask: false, key: (down && !was).then_some(key_of(a, vk, self.shift)) };
            }
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if on.lock_keys && down && !was && !self.win && !self.alt && !ctrl {
            if v == VK_CAPITAL {
                let active = unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 };
                return Verdict { swallow: false, mask: false, key: Some(Key::CapsLock(!active)) };
            }
            if v == VK_NUMLOCK {
                let active = unsafe { GetKeyState(VK_NUMLOCK.0 as i32) & 1 != 0 };
                return Verdict { swallow: false, mask: false, key: Some(Key::NumLock(!active)) };
            }
        }
        if v == VK_TAB && (self.alt && on.alt_tab || on.staying) && !self.win {
            self.alt_kept |= self.alt;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        // Alt + Caps Lock: same-app window switcher (never toggles Caps Lock).
        if v == VK_CAPITAL && (self.alt && on.alt_tab || on.staying) && !self.win && !ctrl && !right {
            self.alt_kept |= self.alt;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchApp(self.shift)) };
        }
        if on.switching && (self.alt || on.staying && !self.win) {
            self.alt_kept |= self.alt;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        if self.win && down {
            self.used = true;
        }
        out
    }
}

impl On {
    fn shortcuts(&self) -> impl Iterator<Item = (Combo, Action)> + Clone + '_ {
        self.table.iter().take_while(|x| **x != 0).filter_map(|x| Some((Combo::new((x >> 8) as u8, *x as u16 & 0xFF), Action::from_index((x >> 16) as u8 - 1)?)))
    }
}
fn key_of(a: Action, vk: u16, shift: bool) -> Key {
    let n = (vk as usize).saturating_sub(0x31);
    match a {
        Action::Start => Key::Win,
        Action::Search => Key::Search,
        Action::Quick => Key::Quick,
        Action::Tray => Key::Tray,
        Action::Tasks => Key::Tasks(shift),
        Action::App => Key::App(n, false),
        Action::AppNew => Key::App(n, true),
        Action::AppLast => Key::AppLast(n),
        Action::AppMenu => Key::AppMenu(n),
        Action::AppAdmin => Key::AppAdmin(n),
        Action::Clips => Key::Clips,
        Action::Emoji => Key::Emoji,
        Action::Run => Key::Run,
        Action::WinX => Key::WinX,
        Action::SwitchStay => Key::SwitchStay,
        Action::Fold => Key::Fold,
        Action::Stage => Key::StageToggle,
        Action::Voice => Key::VoiceToggle,
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
    static VOICE_TIMER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn disarm_voice_timer() {
    VOICE_TIMER.with(|t| {
        let id = t.replace(0);
        if id != 0 {
            unsafe {
                let _ = KillTimer(None, id);
            }
        }
    });
}

unsafe extern "system" fn voice_hold_timer(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    unsafe {
        let _ = KillTimer(None, id);
    }
    VOICE_TIMER.with(|t| {
        if t.get() == id {
            t.set(0);
        }
    });
    if !VOICE_WIN.load(Relaxed) || WIN_LOCKED.load(Relaxed) {
        return;
    }
    let post = STATE.with_borrow_mut(|(m, post)| {
        let ctrl = m.down[VK_LCONTROL.0 as usize] || m.down[VK_RCONTROL.0 as usize];
        if m.win && !m.used && !m.kept && !m.voice_win_active && !m.alt && !m.shift && !ctrl {
            m.voice_win_active = true;
            m.kept = true;
            post.clone()
        } else {
            None
        }
    });
    if let Some(p) = post {
        p(Key::VoiceDown);
    }
}

const OURS: usize = 0x534d_4f4f;

/// Release a key together with a dummy one, in a single batch. If Windows saw Win go up alone, it would open its own Start.
fn mask_and_release(release: VIRTUAL_KEY) {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe {
        SendInput(&[press(NOTHING, false), press(NOTHING, true), press(release, true)], size_of::<INPUT>() as i32);
    }
}

/// Press a key that means nothing, so that a Win key that is down does not count as pressed alone.
pub(crate) fn nothing() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe {
        SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32);
    }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { Default::default() };
    if matches!(v, VK_LWIN | VK_RWIN | VK_RMENU | VK_RCONTROL) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = unsafe { MapVirtualKeyW(v.0 as u32, MAPVK_VK_TO_VSC) as u16 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, wScan: scan, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press these keys for the user, for a gesture that stands for them.
pub fn send(c: smooth_core::shortcuts::Combo) {
    if !smooth_core::gestures::sendable(c) {
        return;
    }
    use smooth_core::config::{MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
    let held: Vec<VIRTUAL_KEY> = [(MOD_CTRL, VK_LCONTROL), (MOD_SHIFT, VK_LSHIFT), (MOD_ALT, VK_LMENU), (MOD_WIN, VK_LWIN)].iter().filter(|m| c.mods & m.0 != 0).map(|m| m.1).collect();
    let extended = matches!(c.vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5D | 0x6F);
    let key = |up| {
        let mut i = press(VIRTUAL_KEY(c.vk), up);
        if extended {
            unsafe { i.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
        }
        i
    };
    let list: Vec<INPUT> = held.iter().map(|v| press(*v, false)).chain([key(false), key(true)]).chain(held.iter().rev().map(|v| press(*v, true))).collect();
    unsafe {
        SendInput(&list, size_of::<INPUT>() as i32);
    }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Forward a Space press marked `OURS` back to Windows if Explorer had no selected file.
pub fn send_space() {
    unsafe {
        SendInput(&[press(VK_SPACE, false), press(VK_SPACE, true)], size_of::<INPUT>() as i32);
    }
}
/// Send a hardware media key (`VK_MEDIA_PLAY_PAUSE = 0xB3`, `VK_MEDIA_NEXT_TRACK = 0xB0`,
/// `VK_MEDIA_PREV_TRACK = 0xB1`, `VK_MEDIA_STOP = 0xB2`) so third-party media players
/// (VLC, mpv, browsers, foobar2000, etc.) respond even without Windows SMTC.
pub fn send_media_key(vk: u16) {
    let v = VIRTUAL_KEY(vk);
    unsafe {
        SendInput(&[press(v, false), press(v, true)], size_of::<INPUT>() as i32);
    }
}
/// Type Unicode text directly into the foreground window without touching the clipboard.
/// Handles full UTF-16 surrogate pairs (emoji, ZWJ sequences, skin tones, symbols).
pub fn type_unicode(text: &str) {
    let mut inputs: Vec<INPUT> = Vec::new();
    for unit in text.encode_utf16() {
        inputs.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE, dwExtraInfo: OURS, ..Default::default() } } });
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, dwExtraInfo: OURS, ..Default::default() } },
        });
    }
    if !inputs.is_empty() {
        unsafe {
            SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        // One that is on its way out leaves the keys to the next one.
        if code == HC_ACTION as i32 && THREAD.load(Relaxed) == GetCurrentThreadId() {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo == OURS {
                winkey::ALIVE.store(true, Relaxed);
            } else {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let injected = k.flags.contains(LLKHF_INJECTED);
                if !injected && VIRTUAL_KEY(k.vkCode as u16) == VK_SPACE && !down && !PREVIEW.load(Relaxed) {
                    PREVIEW_EATEN.store(false, Relaxed);
                }
                if PREVIEW.load(Relaxed) && !injected {
                    let vk = VIRTUAL_KEY(k.vkCode as u16);
                    let mods = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 || GetAsyncKeyState(VK_MENU.0 as i32) < 0 || GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0;
                    if down && !mods && matches!(vk, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_PRIOR | VK_NEXT) {
                        // Moving selection with arrow/navigation keys ends any jump-to-name typing grace window.
                        LAST_TYPING.store(0, Relaxed);
                    } else if down && !mods && (matches!(k.vkCode, 0x30..=0x5A | 0x60..=0x6F | 0xBA..=0xDF) || vk == VK_BACK) {
                        LAST_TYPING.store(GetTickCount64(), Relaxed);
                    } else if vk == VK_SPACE && !down && PREVIEW_EATEN.swap(false, Relaxed) {
                        STATE.with_borrow(|(_, post)| {
                            if let Some(p) = post {
                                p(Key::PreviewUp);
                            }
                        });
                        return LRESULT(1);
                    } else if vk == VK_SPACE && down && !mods && GetAsyncKeyState(VK_SHIFT.0 as i32) >= 0 {
                        let win_held_machine = STATE.with_borrow(|(m, _)| m.win);
                        let open = PREVIEW_OPEN.load(Relaxed);
                        let in_explorer = crate::preview::is_explorer_file_list_focused();
                        let typed_recently = GetTickCount64().saturating_sub(LAST_TYPING.load(Relaxed)) < smooth_core::preview::TYPING_GRACE_MS;
                        // When Preview is open (and unpinned), only intercept Space if Smoove's Preview panel or Explorer's file list is focused;
                        // never hijack deferred Win+Space (PowerToys) or steal Space from Notepad/Discord/browsers while pinned.
                        if !win_held_machine && ((open && (crate::wins::is_own_foreground() || in_explorer)) || (!open && !typed_recently && in_explorer)) {
                            let repeat = PREVIEW_EATEN.swap(true, Relaxed);
                            if !repeat {
                                STATE.with_borrow(|(_, post)| {
                                    if let Some(p) = post {
                                        p(Key::PreviewDown);
                                    }
                                });
                            }
                            return LRESULT(1);
                        }
                        // Clear stale PREVIEW_EATEN (e.g. if previous key-up was missed over an elevated window).
                        PREVIEW_EATEN.store(false, Relaxed);
                    } else if vk == VK_SPACE && down {
                        PREVIEW_EATEN.store(false, Relaxed);
                    }
                }
                let is_win = matches!(VIRTUAL_KEY(k.vkCode as u16), VK_LWIN | VK_RWIN);
                let adopted = winkey::ADOPT.swap(0, Relaxed) as u16;
                if is_win && down && adopted == 0 {
                    winkey::SEEN.store(k.time.max(1), Relaxed);
                }
                let mut on = On {
                    start: START.load(Relaxed),
                    table: std::array::from_fn(|i| TABLE[i].load(Relaxed)),
                    // Should it ever be forgotten, all other programs keep their keys.
                    record: RECORD.load(Relaxed) && crate::wins::is_own_foreground(),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    lock_keys: LOCK_KEYS.load(Relaxed),
                    switching: SWITCHING.load(Relaxed),
                    staying: STAYING.load(Relaxed),
                    win_lock_key: WIN_LOCK_KEY.load(Relaxed),
                    win_locked: WIN_LOCKED.load(Relaxed),
                    voice_win: VOICE_WIN.load(Relaxed),
                };
                if ((is_win && down && !injected) || adopted != 0) && on.voice_win && !on.win_locked {
                    let mods_held = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 || GetAsyncKeyState(VK_MENU.0 as i32) < 0 || GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
                    let should_arm = !mods_held && STATE.with_borrow(|(m, _)| !m.win);
                    if should_arm {
                        disarm_voice_timer();
                        let id = SetTimer(None, 0, 420, Some(voice_hold_timer));
                        VOICE_TIMER.with(|t| t.set(id));
                    }
                } else if !is_win && down {
                    disarm_voice_timer();
                    let esc_cancel = !injected && VIRTUAL_KEY(k.vkCode as u16) == VK_ESCAPE && VOICE_ACTIVE.load(Relaxed);
                    let cancel_post = STATE.with_borrow_mut(|(m, post)| {
                        if m.voice_win_active || esc_cancel {
                            m.voice_win_active = false;
                            post.clone()
                        } else {
                            None
                        }
                    });
                    if let Some(p) = cancel_post {
                        p(Key::VoiceCancel);
                        if esc_cancel {
                            return LRESULT(1);
                        }
                    }
                } else if is_win && !down {
                    disarm_voice_timer();
                }
                let (v, post) = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    if adopted != 0 {
                        m.adopt(adopted, k.time);
                    }
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) }, k.time);
                    let is_alt_event = matches!(v, VK_LMENU | VK_RMENU | VK_MENU);
                    if on.switching && !on.staying && !is_alt_event && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        on.switching = false;
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on, k.time, injected);
                    if let Some(Key::WinLock(locked)) = v.key {
                        // Flip immediately so any Win press milliseconds later is already blocked/unblocked.
                        WIN_LOCKED.store(locked, Relaxed);
                    }
                    if let Some(Key::SwitchStay) = v.key {
                        STAYING.store(true, Relaxed);
                    }
                    if let Some(Key::Switch(_) | Key::SwitchApp(_) | Key::SwitchStay) = v.key {
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        SWITCHING.store(true, Relaxed);
                    }
                    if let Some(Key::SwitchDone) = v.key {
                        // Clear immediately on the hook thread so a rapid next Alt+Tab or typed key never sees stale SWITCHING.
                        SWITCHING.store(false, Relaxed);
                        STAYING.store(false, Relaxed);
                    }
                    (v, post.clone())
                });
                if is_win && !down && v.key != Some(Key::Win) {
                    winkey::released_with_others();
                }
                // Before waking the interface: it takes the focus, and the dummy key has to come first.
                if v.mask {
                    mask_and_release(VIRTUAL_KEY(k.vkCode as u16));
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        p(key);
                    }
                    return LRESULT(1);
                }
                if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                    p(key);
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Install the hook asynchronously without blocking startup. Does nothing if already running or starting.
pub fn start(post: Post<Key>) {
    WANTED.store(true, Relaxed);
    if THREAD.load(Relaxed) != 0 || STARTING.swap(true, Relaxed) {
        return;
    }
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let h = if WANTED.load(Relaxed) { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).ok() } else { None };
        let tid = GetCurrentThreadId();
        let keep = h.is_some() && WANTED.load(Relaxed);
        if keep {
            THREAD.store(tid, Relaxed);
        }
        STARTING.store(false, Relaxed);
        if keep {
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = DispatchMessageW(&m);
            }
        }
        disarm_voice_timer();
        if let Some(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        STATE.set((Machine::default(), None));
        // Unless there is a new one by now.
        let _ = THREAD.compare_exchange(tid, 0, Relaxed, Relaxed);
    });
}
/// Remove the hook entirely, for example while a game runs.
pub fn stop() {
    WANTED.store(false, Relaxed);
    PREVIEW_EATEN.store(false, Relaxed);
    for _ in 0..50 {
        if !STARTING.load(Relaxed) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Forgotten at once: a busy computer may take its time to end it, and `start` must not take it for a living one.
    let t = THREAD.swap(0, Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        SWITCHING.store(false, Relaxed);
        STAYING.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The switches of the settings, and what they mean for the keys.
    #[derive(Default)]
    struct Switches {
        win: bool,
        start: bool,
        start_hotkey: &'static str,
        alt_tab: bool,
        volume: bool,
        clips: bool,
        fold: bool,
        stage: bool,
        win_x: bool,
        run: bool,
        lock_keys: bool,
        emoji: bool,
        switching: bool,
        staying: bool,
        win_lock_key: bool,
        win_locked: bool,
        voice_win: bool,
        voice_alt_space: bool,
    }
    impl Switches {
        fn on(&self) -> On {
            use smooth_core::{config, shortcuts};
            let mut c = config::Config::default();
            (c.general.win_key, c.general.clips_key, c.general.win_x_key, c.general.run_key) = (self.win, self.clips, self.win_x, self.run);
            (c.general.emoji_key, c.general.fold_key, c.general.alt_tab) = (self.emoji, self.fold, self.alt_tab);
            (c.voice.enabled, c.voice.alt_space, c.bar.stage.shortcut, c.feeds.clipboard) = (self.voice_alt_space, self.voice_alt_space, self.stage, true);
            c.general.start_key = config::StartKey::parse(self.start_hotkey);
            self.with(&shortcuts::table(&c, shortcuts::Now { game: false, floating: true, voice: true }))
        }
        fn with(&self, list: &[(Combo, Action)]) -> On {
            On {
                start: self.start || self.win && self.start_hotkey.is_empty(),
                table: pack(list),
                record: false,
                alt_tab: self.alt_tab,
                volume: self.volume,
                lock_keys: self.lock_keys,
                switching: self.switching,
                staying: self.staying,
                win_lock_key: self.win_lock_key,
                win_locked: self.win_locked,
                voice_win: self.voice_win,
            }
        }
    }
    impl Machine {
        fn press(&mut self, vk: u16, down: bool, on: &Switches, now: u32, injected: bool) -> Verdict {
            self.step(vk, down, &on.on(), now, injected)
        }
    }
    const ALL: Switches = Switches {
        win: true,
        start: false,
        start_hotkey: "",
        alt_tab: true,
        volume: true,
        clips: true,
        fold: false,
        stage: false,
        win_x: false,
        run: false,
        lock_keys: false,
        emoji: false,
        switching: false,
        staying: false,
        win_lock_key: false,
        win_locked: false,
        voice_win: false,
        voice_alt_space: false,
    };
    fn run(m: &mut Machine, on: &Switches, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.press(k.0, k.1, on, 0, false)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn ctrl_alt_b_folds_and_altgr_writes() {
        let on = Switches { fold: true, ..ALL };
        let (ctrl, right, b) = (VK_LCONTROL.0, VK_RMENU.0, 0x42);
        let v = run(&mut Machine::default(), &on, &[(ctrl, true), (ALT, true), (b, true), (b, true), (b, false), (ALT, false), (ctrl, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Fold) });
        assert!(v[3].swallow && v[3].key.is_none() && v[4].swallow, "held down it is still one press");
        assert!(v[5].mask, "Alt alone would open a menu");
        // AltGr comes as Ctrl and the right Alt.
        assert!(run(&mut Machine::default(), &on, &[(ctrl, true), (right, true), (b, true), (b, false)]).iter().all(|v| !v.swallow && v.key.is_none()));
        for keys in [&[(ctrl, true), (b, true)][..], &[(ALT, true), (b, true)], &[(ctrl, true), (ALT, true), (VK_LSHIFT.0, true), (b, true)]] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| !v.swallow && v.key.is_none()));
        }
        let v = run(&mut Machine::default(), &ALL, &[(ctrl, true), (ALT, true), (b, true)]);
        assert!(!v[2].swallow && v[2].key.is_none(), "it belongs to others while nothing floats");
    }
    #[test]
    fn win_and_a_number_with_others() {
        let (ctrl, shift, right, two) = (VK_LCONTROL.0, VK_LSHIFT.0, VK_RMENU.0, 0x32);
        for (with, key) in [(&[ALT][..], Key::AppMenu(1)), (&[ctrl, shift], Key::AppAdmin(1)), (&[ctrl], Key::AppLast(1)), (&[shift], Key::App(1, true)), (&[], Key::App(1, false))] {
            let mut keys = vec![(LWIN, true)];
            keys.extend(with.iter().map(|k| (*k, true)));
            keys.extend([(two, true), (two, true), (two, false)]);
            keys.extend(with.iter().map(|k| (*k, false)));
            keys.push((LWIN, false));
            let v = run(&mut Machine::default(), &ALL, &keys);
            let at = 1 + with.len();
            assert_eq!(v[at], Verdict { swallow: true, mask: false, key: Some(key) });
            assert!(v[at + 1].swallow && v[at + 1].key.is_none() && v[at + 2].swallow);
            assert!(!v.iter().any(|v| v.key == Some(Key::Win)), "Start stays closed");
            assert!(v.last().unwrap().mask || with.contains(&ALT) && v[at + 3].mask, "Windows must not think that Win was alone");
        }
        // AltGr writes a sign on many keyboards.
        assert!(run(&mut Machine::default(), &ALL, &[(LWIN, true), (ctrl, true), (right, true), (two, true)]).iter().all(|v| !v.swallow && v.key.is_none()));
        let off = Switches { win: false, ..ALL };
        assert!(run(&mut Machine::default(), &off, &[(LWIN, true), (ctrl, true), (two, true), (0x54, true)]).iter().all(|v| !v.swallow && v.key.is_none()));
    }
    #[test]
    fn win_t_goes_through_the_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x54, true), (0x54, false), (0x54, true), (VK_LSHIFT.0, true), (0x54, false), (0x54, true), (LWIN, false)]);
        assert_eq!([&v[1].key, &v[3].key, &v[6].key], [&Some(Key::Tasks(false)), &Some(Key::Tasks(false)), &Some(Key::Tasks(true))]);
        assert!(v[7].key.is_none() && v[7].mask);
    }
    #[test]
    fn the_switcher_can_stay() {
        let (ctrl, right) = (VK_LCONTROL.0, VK_RMENU.0);
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ctrl, true), (ALT, true), (TAB, true)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::SwitchStay) });
        let on = Switches { switching: true, staying: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (ALT, false), (ctrl, false), (TAB, true), (TAB, false), (VK_RETURN.0, true), (VK_RETURN.0, false)]);
        assert!(v[1].key.is_none() && v[1].mask, "letting go of Alt chooses nothing, and opens no menu");
        assert_eq!((&v[3].key, &v[5].key), (&Some(Key::Switch(false)), &Some(Key::SwitchKey(VK_RETURN.0))));
        assert!(v[3].swallow && v[4].swallow && v[5].swallow && v[6].swallow);
        // The Windows key still belongs to Start.
        assert_eq!(run(&mut m, &on, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
        // AltGr and Tab are an Alt+Tab like before.
        assert_eq!(run(&mut Machine::default(), &ALL, &[(ctrl, true), (right, true), (TAB, true)])[2].key, Some(Key::Switch(false)));
    }
    /// French and Polish keyboards write these with AltGr, which is Ctrl and the right Alt.
    #[test]
    fn altgr_only_writes() {
        let all = Switches { fold: true, ..ALL };
        for k in (0x30..=0x5A).chain(0xBA..=0xE2) {
            for shift in [false, true] {
                let mut keys = vec![(VK_LCONTROL.0, true), (VK_RMENU.0, true), (k, true), (k, false), (VK_RMENU.0, false), (VK_LCONTROL.0, false)];
                if shift {
                    keys.insert(0, (VK_LSHIFT.0, true));
                }
                assert!(run(&mut Machine::default(), &all, &keys).iter().all(|v| *v == Verdict::default()), "{k:#x}");
            }
        }
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, Switches { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(Switches { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &Switches { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = Switches { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = Switches { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false }, 100);
        assert_eq!(m.press(0x41, true, &ALL, 100, false), Verdict::default(), "just the letter a");
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_space() {
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        assert_eq!(m.press(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 110);
        assert_eq!(m.press(VK_SPACE.0, true, &ALL, 110, false), Verdict::default());
        // A downstream hook (e.g. PowerToys) re-injects Win down.
        assert_eq!(m.press(LWIN, true, &ALL, 110, true), Verdict::default());
        assert_eq!(m.press(LWIN, false, &ALL, 220, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 236);
        assert_eq!(m.press(VK_SPACE.0, false, &ALL, 236, false), Verdict::default());
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_v_passthrough_and_kept() {
        const V: u16 = 0x56;
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };

        // Passthrough (clips: false): system Win+V opens and releasing Win neither masks nor opens Start.
        let mut m = Machine::default();
        let off = Switches { clips: false, ..ALL };
        assert_eq!(m.press(LWIN, true, &off, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.press(V, true, &off, 200, false), Verdict::default());
        assert_eq!(m.press(LWIN, true, &off, 200, true), Verdict::default());
        assert_eq!(m.press(V, false, &off, 300, false), Verdict::default());
        assert_eq!(m.press(LWIN, false, &off, 360, false), Verdict::default());

        // Kept (clips: true): Win+V is swallowed and emits Key::Clips; releasing Win only masks.
        let mut m = Machine::default();
        assert_eq!(m.press(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.press(V, true, &ALL, 200, false), Verdict { swallow: true, mask: false, key: Some(Key::Clips) });
        assert_eq!(m.press(LWIN, true, &ALL, 200, true), Verdict::default());
        assert_eq!(m.press(V, false, &ALL, 300, false), Verdict { swallow: true, mask: false, key: None });
        assert_eq!(m.press(LWIN, false, &ALL, 360, false), Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn stray_win_release_does_not_open_start() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
    }
    #[test]
    fn agree_clearing_win_suppresses_start_on_release() {
        let mut m = Machine::default();
        assert_eq!(m.press(LWIN, true, &ALL, 0, false), Verdict::default());
        // After 2s without Windows reporting Win held, agree() clears win and marks used.
        m.agree(VK_SPACE.0, Held { win: false, alt: false, shift: false, ctrl: false }, 2500);
        assert_eq!(m.press(VK_SPACE.0, true, &ALL, 2500, false), Verdict::default());
        assert_eq!(m.press(VK_SPACE.0, false, &ALL, 2510, false), Verdict::default());
        assert_eq!(m.press(LWIN, false, &ALL, 2520, false), Verdict::default());
    }
    #[test]
    fn both_win_keys_held() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(LWIN, true), (VK_RWIN.0, true), (0x33, true), (VK_RWIN.0, false), (LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
        assert_eq!(v[1], Verdict::default());
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::App(2, false)) });
        assert_eq!(v[3], Verdict::default());
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn a_win_key_sent_by_a_program() {
        let mut m = Machine::default();
        let mut sent = |vk, down| m.press(vk, down, &ALL, 0, true);
        assert_eq!(sent(LWIN, true), Verdict::default());
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        sent(LWIN, true);
        assert_eq!(sent(0x56, true), Verdict { swallow: true, mask: false, key: Some(Key::Clips) });
        sent(0x56, false);
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: None });
        // The next one is by hand again, and only the finger ends it.
        assert_eq!(m.press(LWIN, true, &ALL, 0, false), Verdict::default());
        assert_eq!(m.press(LWIN, false, &ALL, 0, true), Verdict::default());
        assert_eq!(m.press(LWIN, false, &ALL, 0, false).key, Some(Key::Win));
    }
    #[test]
    fn a_win_key_that_went_down_unseen() {
        const GAME: Switches = Switches {
            win: false,
            start: true,
            start_hotkey: "",
            alt_tab: false,
            volume: false,
            clips: false,
            fold: false,
            stage: false,
            win_x: false,
            run: false,
            lock_keys: false,
            emoji: false,
            switching: false,
            staying: false,
            win_lock_key: false,
            win_locked: false,
            voice_win: false,
            voice_alt_space: false,
        };
        let win = Held { win: true, alt: false, shift: false, ctrl: false };
        for on in [ALL, GAME] {
            for vk in [LWIN, VK_RWIN.0] {
                // Released: ours opens. The key may repeat before that.
                let mut m = Machine::default();
                m.adopt(vk, 5000);
                assert_eq!(m.press(vk, true, &on, 5000, false), Verdict::default());
                assert_eq!(m.press(vk, false, &on, 5010, false), Verdict { swallow: false, mask: true, key: Some(Key::Win) });
                // Win+E stays with Windows, and nothing opens afterwards.
                m.adopt(vk, 9000);
                m.agree(0x45, win, 9000);
                for (k, down) in [(0x45, true), (0x45, false), (vk, false)] {
                    assert_eq!(m.press(k, down, &on, 9010, false), Verdict::default());
                }
            }
        }
    }
    #[test]
    fn a_locked_win_key_stays_locked_for_programs_too() {
        let mut m = Machine::default();
        let on = Switches { win_lock_key: true, win_locked: true, ..ALL };
        for injected in [false, true] {
            for down in [true, false] {
                assert_eq!(m.press(LWIN, down, &on, 0, injected), Verdict { swallow: true, mask: false, key: None });
            }
        }
    }
    #[test]
    fn in_a_game_only_the_windows_key_alone_is_ours() {
        const GAME: Switches = Switches {
            win: false,
            start: true,
            start_hotkey: "",
            alt_tab: false,
            volume: false,
            clips: false,
            fold: false,
            stage: false,
            win_x: false,
            run: false,
            lock_keys: false,
            emoji: false,
            switching: false,
            staying: false,
            win_lock_key: false,
            win_locked: false,
            voice_win: false,
            voice_alt_space: false,
        };
        let mut m = Machine::default();
        assert_eq!(run(&mut m, &GAME, &[(LWIN, true), (LWIN, false)])[1], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        // Win+1, Win+A, Win+G and Win+V, Alt+Tab, the volume and the keys of the game itself.
        for k in [0x31, 0x41, 0x47, 0x56] {
            assert!(run(&mut m, &GAME, &[(LWIN, true), (k, true), (k, false), (LWIN, false)]).iter().all(|v| *v == Verdict::default()), "{k:x}");
        }
        assert!(run(&mut m, &GAME, &[(ALT, true), (TAB, true), (TAB, false), (ALT, false), (VK_VOLUME_UP.0, true), (0x57, true), (0x57, false)]).iter().all(|v| *v == Verdict::default()));
        // A locked key stays locked.
        let locked = Switches { win_locked: true, ..GAME };
        assert!(run(&mut m, &locked, &[(LWIN, true), (LWIN, false)]).iter().all(|v| v.swallow && v.key.is_none()));
    }
    #[test]
    fn in_a_game_alt_tab_works_when_enabled() {
        const GAME_ALT_TAB: Switches = Switches {
            win: false,
            start: true,
            start_hotkey: "",
            alt_tab: true,
            volume: false,
            clips: false,
            fold: false,
            stage: false,
            win_x: false,
            run: false,
            lock_keys: false,
            emoji: false,
            switching: false,
            staying: false,
            win_lock_key: false,
            win_locked: false,
            voice_win: false,
            voice_alt_space: false,
        };
        let mut m = Machine::default();
        // Alt+Tab triggers our switcher and masks Alt release.
        let v = run(&mut m, &GAME_ALT_TAB, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Switch(false)) });
        let switching = Switches { switching: true, ..GAME_ALT_TAB };
        let v = run(&mut m, &switching, &[(TAB, false), (ALT, false)]);
        assert_eq!(v[0], Verdict { swallow: true, mask: false, key: None });
        assert_eq!(v[1], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
        // Other game keys (WASD, Win+G, volume) still pass straight through untouched.
        assert!(run(&mut m, &GAME_ALT_TAB, &[(0x57, true), (0x57, false), (VK_VOLUME_UP.0, true), (LWIN, true), (0x47, true), (0x47, false), (LWIN, false)]).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = Switches::default();
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn ctrl_alt_win_toggles_win_lock_and_swallows_win_keys() {
        const CTRL: u16 = VK_LCONTROL.0;
        let mut m = Machine::default();
        let mut on = Switches { win_lock_key: true, ..Switches::default() };
        // Hold Ctrl + Alt and tap Win -> toggles Win lock ON without letting Win through.
        let v = run(&mut m, &on, &[(CTRL, true), (ALT, true), (LWIN, true), (LWIN, true), (CTRL, false), (ALT, false), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::WinLock(true)) });
        assert_eq!(v[3], Verdict { swallow: true, mask: false, key: None }, "repeats do not re-toggle");
        assert_eq!(v[6], Verdict { swallow: true, mask: false, key: None }, "release stays swallowed even after Ctrl+Alt are released");
        // While locked, plain Win presses are completely swallowed (no mask, no Start).
        on.win_locked = true;
        let v = run(&mut m, &on, &[(LWIN, true), (LWIN, false)]);
        assert_eq!(v, [Verdict { swallow: true, mask: false, key: None }, Verdict { swallow: true, mask: false, key: None }]);
        // Ctrl + Alt + Win again unlocks it.
        let v = run(&mut m, &on, &[(CTRL, true), (ALT, true), (LWIN, true), (LWIN, false), (ALT, false), (CTRL, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::WinLock(false)) });
        assert!(v[3].swallow);
    }
    #[test]
    fn win_x_run_and_lock_keys_work_only_when_enabled() {
        const X: u16 = 0x58;
        const R: u16 = 0x52;
        let on = Switches { win_x: true, run: true, lock_keys: true, ..Switches::default() };
        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (X, true), (X, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::WinX) });
        assert!(v[3].mask && !v[3].swallow);

        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (R, true), (R, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Run) });
        assert!(v[3].mask && !v[3].swallow);

        // When disabled, Win+X and Win+R pass straight through to Windows.
        let off = Switches::default();
        assert!(run(&mut Machine::default(), &off, &[(LWIN, true), (X, true), (X, false), (LWIN, false)]).iter().all(|v| v.key.is_none() && !v.swallow));
        assert!(run(&mut Machine::default(), &off, &[(LWIN, true), (R, true), (R, false), (LWIN, false)]).iter().all(|v| v.key.is_none() && !v.swallow));

        // Caps Lock & Num Lock are NEVER swallowed, only observed.
        let v = run(&mut Machine::default(), &on, &[(VK_CAPITAL.0, true), (VK_CAPITAL.0, false), (VK_NUMLOCK.0, true), (VK_NUMLOCK.0, false)]);
        assert!(!v[0].swallow && matches!(v[0].key, Some(Key::CapsLock(_))));
        assert!(!v[2].swallow && matches!(v[2].key, Some(Key::NumLock(_))));

        // Win+. (emoji) only triggers when enabled; Win+Shift+S always stays with Windows.
        let on2 = Switches { emoji: true, ..Switches::default() };
        let v = run(&mut Machine::default(), &on2, &[(LWIN, true), (0xBE, true), (0xBE, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Emoji) });
        assert!(run(&mut Machine::default(), &off, &[(LWIN, true), (0xBE, true), (0xBE, false), (LWIN, false)]).iter().all(|v| v.key.is_none() && !v.swallow));
        assert!(run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)])
            .iter()
            .all(|v| v.key.is_none() && !v.swallow));

        // Ctrl+Alt+S toggles Stage Manager only when enabled; Win+Tab always stays with Windows.
        let on_stage = Switches { stage: true, ..Switches::default() };
        let v = run(&mut Machine::default(), &on_stage, &[(VK_LCONTROL.0, true), (ALT, true), (0x53, true), (0x53, false), (ALT, false), (VK_LCONTROL.0, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::StageToggle) });
        assert!(run(&mut Machine::default(), &on_stage, &[(LWIN, true), (TAB, true), (TAB, false), (LWIN, false)]).iter().all(|v| v.key.is_none() && !v.swallow));
        assert!(run(&mut Machine::default(), &off, &[(VK_LCONTROL.0, true), (ALT, true), (0x53, true), (0x53, false), (ALT, false), (VK_LCONTROL.0, false)])
            .iter()
            .all(|v| v.key.is_none() && !v.swallow));

        // Voice Alt+Space toggle when enabled, pass-through when disabled.
        let on_voice = Switches { voice_win: true, voice_alt_space: true, ..ALL };
        let v = run(&mut Machine::default(), &on_voice, &[(ALT, true), (VK_SPACE.0, true), (VK_SPACE.0, false), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::VoiceToggle) });
        assert!(v[3].mask);
        assert!(run(&mut Machine::default(), &ALL, &[(ALT, true), (VK_SPACE.0, true), (VK_SPACE.0, false), (ALT, false)]).iter().all(|v| v.key.is_none() && !v.swallow));

        // Voice Win hold active masks Win release and emits VoiceUp instead of Key::Win.
        let mut mv = Machine::default();
        assert_eq!(mv.press(LWIN, true, &on_voice, 0, false), Verdict::default());
        mv.voice_win_active = true;
        mv.kept = true;
        assert_eq!(mv.press(LWIN, false, &on_voice, 500, false), Verdict { swallow: false, mask: true, key: Some(Key::VoiceUp) });

        // Alt+Shift and Shift+Alt (Windows keyboard layout switch) must never be swallowed or masked.
        for seq in [
            [(ALT, true), (VK_LSHIFT.0, true), (VK_LSHIFT.0, false), (ALT, false)],
            [(VK_LSHIFT.0, true), (ALT, true), (ALT, false), (VK_LSHIFT.0, false)],
            [(VK_RMENU.0, true), (VK_RSHIFT.0, true), (VK_RSHIFT.0, false), (VK_RMENU.0, false)],
        ] {
            let v = run(&mut Machine::default(), &on_voice, &seq);
            assert!(v.iter().all(|x| !x.swallow && !x.mask && x.key.is_none()), "Alt+Shift must pass through: {v:?}");
        }
    }

    #[test]
    fn fast_alt_tab_and_alt_caps_same_app_switcher() {
        let mut m = Machine::default();
        // Rapid Alt+Tab where Alt releases BEFORE Tab up: Tab up is still swallowed and SwitchDone fires on Alt up.
        assert_eq!(m.press(ALT, true, &ALL, 0, false), Verdict::default());
        assert_eq!(m.press(TAB, true, &ALL, 5, false), Verdict { swallow: true, mask: false, key: Some(Key::Switch(false)) });
        let switching = Switches { switching: true, ..ALL };
        assert_eq!(m.press(ALT, false, &switching, 25, false), Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
        assert_eq!(m.press(TAB, false, &ALL, 30, false), Verdict { swallow: true, mask: false, key: None });

        // Alt + Caps Lock triggers SwitchApp and swallows Caps Lock so LED state never toggles.
        let mut mc = Machine::default();
        assert_eq!(mc.press(ALT, true, &ALL, 0, false), Verdict::default());
        assert_eq!(mc.press(VK_CAPITAL.0, true, &ALL, 10, false), Verdict { swallow: true, mask: false, key: Some(Key::SwitchApp(false)) });
        assert_eq!(mc.press(VK_CAPITAL.0, false, &switching, 20, false), Verdict { swallow: true, mask: false, key: None });
        assert_eq!(mc.press(ALT, false, &switching, 30, false), Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });

        // Custom start_hotkey (Alt + Space) keeps plain Win 100% native while Win+1 still follows on.win.
        let alt_space = "alt+space";
        let custom_on = Switches { start_hotkey: alt_space, ..ALL };
        let v_win = run(&mut Machine::default(), &custom_on, &[(LWIN, true), (LWIN, false)]);
        assert!(v_win.iter().all(|x| !x.swallow && !x.mask && x.key.is_none()), "plain Win must stay native when start_hotkey is custom");
        let v_win1 = run(&mut Machine::default(), &custom_on, &[(LWIN, true), (0x31, true), (0x31, false), (LWIN, false)]);
        assert_eq!(v_win1[1].key, Some(Key::App(0, false)));
    }

    #[test]
    fn other_keys_for_a_shortcut() {
        let (q, ctrl) = (0x51, VK_LCONTROL.0);
        let on = ALL.with(&[(Combo::new(MOD_CTRL | MOD_ALT, q), Action::Quick), (Combo::new(MOD_ALT, q), Action::Tray), (Combo::new(MOD_CTRL | MOD_ALT, 0x31), Action::App)]);
        let go = |keys: &[(u16, bool)]| {
            let mut m = Machine::default();
            keys.iter().map(|k| m.step(k.0, k.1, &on, 0, false)).collect::<Vec<_>>()
        };
        let v = go(&[(ctrl, true), (ALT, true), (q, true), (q, false), (ALT, false), (ctrl, false)]);
        assert_eq!((v[2].key, v[2].swallow, v[3].swallow, v[4].mask), (Some(Key::Quick), true, true, true));
        // The right Alt is an Alt where it does not write, and nothing at all where it does.
        assert_eq!(go(&[(VK_RMENU.0, true), (q, true)])[1].key, Some(Key::Tray));
        assert_eq!(go(&[(VK_RCONTROL.0, true), (VK_RMENU.0, true), (q, true)])[2].key, Some(Key::Quick));
        assert!(go(&[(ctrl, true), (VK_RMENU.0, true), (q, true), (q, false)]).iter().all(|v| *v == Verdict::default()));
        assert_eq!(go(&[(ctrl, true), (ALT, true), (0x34, true)])[2].key, Some(Key::App(3, false)));
        // What had been the keys of it goes to Windows again.
        assert!(go(&[(LWIN, true), (0x41, true), (0x41, false), (LWIN, false)])[1..3].iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn a_shortcut_is_recorded_and_does_nothing_else() {
        let on = On { record: true, ..ALL.on() };
        let go = |keys: &[(u16, bool)]| {
            let mut m = Machine::default();
            keys.iter().map(|k| m.step(k.0, k.1, &on, 0, false)).collect::<Vec<_>>()
        };
        let v = go(&[(LWIN, true), (0x56, true), (0x56, true), (0x56, false), (LWIN, false)]);
        assert_eq!((v[1].key, v[1].swallow), (Some(Key::Recorded(Combo::new(MOD_WIN, 0x56))), true));
        assert_eq!((v[2].key, v[3].swallow, v[4].mask, v[4].key), (None, true, true, None), "and no Start afterwards");
        let v = go(&[(LWIN, true), (LWIN, false)]);
        assert_eq!((v[1].mask, v[1].key), (true, Some(Key::Recorded(Action::Start.usual()))));
        let v = go(&[(ALT, true), (TAB, true), (TAB, false), (ALT, false)]);
        assert_eq!((v[1].key, v[3].mask), (Some(Key::Recorded(Combo::new(MOD_ALT, TAB))), true));
        assert_eq!(go(&[(VK_ESCAPE.0, true)])[0].key, Some(Key::Recorded(Combo::new(0, VK_ESCAPE.0))));
        // AltGr + E is no Ctrl + Alt + E when it is pressed again.
        let v = go(&[(VK_LCONTROL.0, true), (VK_RMENU.0, true), (0x45, true)]);
        assert_eq!(v[2].key, Some(Key::Recorded(Combo::new(0, 0x45))));
        // The keys that lock Win do not lock it here.
        let lock = On { record: true, win_lock_key: true, ..ALL.on() };
        let mut m = Machine::default();
        let v: Vec<_> = [VK_LCONTROL.0, ALT, LWIN, 0x4B].iter().map(|k| m.step(*k, true, &lock, 0, false)).collect();
        assert_eq!((v[2].key, v[3].key), (None, Some(Key::Recorded(Combo::new(MOD_CTRL | MOD_ALT | MOD_WIN, 0x4B)))));
        // Held until after it was taken: Windows hears nothing of it.
        let mut m = Machine::default();
        let _ = (m.step(LWIN, true, &on, 0, false), m.step(0x44, true, &on, 0, false));
        let after = ALL.with(&[]);
        assert!(m.step(0x44, true, &after, 0, false).swallow && m.step(0x44, false, &after, 0, false).swallow);
    }
    #[test]
    fn there_is_room_for_all_of_them() {
        let list: Vec<_> = Action::ALL.iter().map(|a| (a.usual(), *a)).chain([(Combo::new(MOD_WIN, 0x51), Action::Search), (Combo::new(MOD_WIN, 0xBA), Action::Emoji)]).collect();
        assert!(list.len() < SHORTCUTS);
        assert_eq!(ALL.with(&list).shortcuts().collect::<Vec<_>>(), list);
    }
}
