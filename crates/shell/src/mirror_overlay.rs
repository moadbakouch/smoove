//! What goes along with the window of a mirrored phone, in the same glass as the rest:
//! - a button at its top right, which opens a panel beside it
//! - the panel: keys of the phone, sizes of the window, and shortcuts of `scrcpy` to click
//! - a place for the PIN when the phone is locked: type it once, press Enter, and the phone is open
//!
//! All of it exists only while a phone is mirrored.
use crate::jobs::{Link, Msg};
use crate::skin::{text, Pane, Skin};
use crate::ui::g;
use smooth_compose::{Align, Gfx, Painter};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::clipboard;
use smooth_platform::scrcpy::{self, MirrorSize};
use smooth_platform::util::hwnd;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;

const TIMER_TRACK: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// What `WM_CHAR` says for Ctrl + V.
const CTRL_V: u32 = 0x16;
/// The longest PIN or password, in bytes: room for it is made once, so that no copy of it stays behind.
const MOST: usize = 120;

const BURGER: f32 = 32.0;
const PAD: f32 = 14.0;
const ROW: f32 = 32.0;
const GAP: f32 = 6.0;
const DRAWER_W: f32 = 336.0;
const UNLOCK: (f32, f32) = (384.0, 104.0);
const RADIUS: f32 = 20.0;

/// Shortcuts that no button of the panel stands for: the keys, what they do, the key itself and whether Shift goes with it.
const SHORTCUTS: [(&str, &str, u8, bool); 7] = [
    ("Alt + F", "Toggle fullscreen", b'F', false),
    ("Alt + O", "Turn phone screen off", b'O', false),
    ("Alt + Shift + O", "Turn phone screen on", b'O', true),
    ("Alt + R", "Rotate device screen", b'R', false),
    ("Alt + G", "Resize window to 1:1", b'G', false),
    ("Alt + W", "Remove black borders", b'W', false),
    ("Alt + V", "Paste PC clipboard", b'V', false),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    Close,
    Key(u32),
    Notifications,
    SendFiles,
    Resize(MirrorSize),
    Topmost,
    Unlock,
    Shortcut(u16, bool),
}

#[derive(Clone)]
struct Item {
    r: Rect,
    label: &'static str,
    keys: &'static str,
    act: Do,
}

/// What is on the panel, and how high that makes it.
fn items() -> (Vec<Item>, f32) {
    let mut out = vec![Item { r: rect(DRAWER_W - 8.0 - ROW, 8.0, ROW, ROW), label: "", keys: "", act: Do::Close }];
    let mut a = rect(PAD, 48.0, DRAWER_W - PAD * 2.0, 2000.0);
    let rows = [
        [(tr("Back"), Do::Key(4)), (tr("Home"), Do::Key(3)), (tr("Apps"), Do::Key(187))],
        [(tr("Power"), Do::Key(26)), (tr("Shade"), Do::Notifications), (tr("Send file"), Do::SendFiles)],
        [("Vol -", Do::Key(25)), ("Vol +", Do::Key(24)), (tr("Unlock"), Do::Unlock)],
    ];
    for row in rows {
        for (r, (label, act)) in a.cut_top(ROW).columns(3, GAP).into_iter().zip(row) {
            out.push(Item { r, label, keys: "", act });
        }
        a.cut_top(GAP);
    }
    let mut row = a.cut_top(ROW);
    for (label, size) in [("S", MirrorSize::Compact), ("M", MirrorSize::Medium), ("L", MirrorSize::Large)] {
        out.push(Item { r: row.cut_left(46.0), label, keys: "", act: Do::Resize(size) });
        row.cut_left(GAP);
    }
    out.push(Item { r: row, label: tr("On top"), keys: "", act: Do::Topmost });
    a.cut_top(GAP * 2.0);
    for (keys, label, vk, shift) in SHORTCUTS {
        out.push(Item { r: a.cut_top(ROW), label: tr(label), keys, act: Do::Shortcut(vk as u16, shift) });
    }
    (out, a.y + PAD)
}
fn hit(items: &[Item], (x, y): (f32, f32)) -> Option<usize> {
    items.iter().position(|i| i.r.contains(x, y))
}

fn draw_burger(p: &Painter, skin: &Skin, open: bool, hovered: bool) {
    let c = &skin.pal;
    let a = p.area();
    if open || hovered {
        p.fill(a, 11.0, if open { c.accent } else { c.glow });
    }
    p.icon(g::MENU, a, 15.0, if open { c.on_accent } else { c.text });
}

fn draw_drawer(p: &Painter, skin: &Skin, items: &[Item], hovered: Option<usize>, topmost: bool) {
    let c = &skin.pal;
    text(p, tr("Phone Mirroring"), rect(PAD + 2.0, 8.0, DRAWER_W - 80.0, ROW), 14.0, 600, Align::Left, c.text);
    for (n, i) in items.iter().enumerate() {
        let on = i.act == Do::Topmost && topmost;
        if i.keys.is_empty() && i.act != Do::Close {
            p.fill(i.r, 11.0, if on { c.accent } else { c.track });
        }
        if hovered == Some(n) {
            p.fill(i.r, 11.0, c.glow);
        }
        if i.act == Do::Close {
            p.icon(g::CLOSE, i.r, 12.0, c.dim);
        } else if i.keys.is_empty() {
            text(p, i.label, i.r.inset(4.0, 0.0), 12.0, 600, Align::Center, if on { c.on_accent } else { c.text });
        } else {
            let mut r = i.r.inset(6.0, 0.0);
            let key = r.cut_left(104.0);
            let w = p.measure(i.keys, 11.5, 600) + 14.0;
            p.fill(rect(key.x, key.cy() - 11.0, w, 22.0), 7.0, c.well);
            text(p, i.keys, rect(key.x, key.y, w, key.h), 11.5, 600, Align::Center, c.accent);
            text(p, i.label, r, 12.5, 400, Align::Left, c.text);
        }
    }
}

/// The places of the cross, the field and the button.
fn unlock_places(button: f32) -> [Rect; 3] {
    let mut row = rect(PAD, 56.0, UNLOCK.0 - PAD * 2.0, 34.0);
    let send = row.cut_right(button);
    row.cut_right(GAP);
    [rect(UNLOCK.0 - 8.0 - ROW, 8.0, ROW, ROW), row, send]
}
/// `typed`: how many signs; what they are is never shown.
fn draw_unlock(p: &Painter, skin: &Skin, places: &[Rect; 3], typed: usize, hovered: Option<usize>) {
    let c = &skin.pal;
    let [cross, field, send] = *places;
    p.icon(g::LOCK, rect(PAD, 14.0, 18.0, 20.0), 15.0, c.accent);
    text(p, tr("Locked"), rect(PAD + 26.0, 8.0, UNLOCK.0 - 90.0, ROW), 14.0, 600, Align::Left, c.text);
    p.fill(field, 11.0, c.well);
    p.stroke(field, 11.0, 1.5, c.accent);
    let inner = field.inset(12.0, 0.0);
    if typed == 0 {
        text(p, tr("PIN or password (never saved)"), rect(inner.x + 4.0, inner.y, inner.w, inner.h), 12.0, 400, Align::Left, c.faint);
    }
    let step = 11.0;
    let fits = ((inner.w - 6.0) / step) as usize;
    for n in 0..typed.min(fits) {
        p.circle(inner.x + 4.0 + n as f32 * step, inner.cy(), 3.2, c.text);
    }
    let caret = if typed == 0 { inner.x - 2.0 } else { inner.x + 1.0 + typed.min(fits) as f32 * step };
    p.fill(rect(caret, inner.cy() - 8.0, 1.5, 16.0), 0.7, c.accent);
    p.fill(send, 11.0, c.accent);
    text(p, tr("Unlock"), send.inset(6.0, 0.0), 12.5, 600, Align::Center, c.on_accent);
    for (n, r) in [(0, cross), (2, send)] {
        if hovered == Some(n) {
            p.fill(r, 11.0, c.glow);
        }
    }
    p.icon(g::CLOSE, cross, 12.0, c.dim);
}

/// For pictures of it: its size, and what is on it, drawn at `to`.
pub fn sample(p: Option<&mut Painter>, skin: &Skin, name: &str, to: Option<Rect>) -> (f32, f32) {
    let (list, h) = items();
    let size = match name {
        "mirror-button" => (BURGER, BURGER),
        "mirror-panel" => (DRAWER_W, h),
        _ => UNLOCK,
    };
    if let (Some(p), Some(r)) = (p, to) {
        p.inner(r, |p| match name {
            "mirror-button" => draw_burger(p, skin, false, false),
            "mirror-panel" => draw_drawer(p, skin, &list, Some(3), true),
            _ => draw_unlock(p, skin, &unlock_places(p.measure(tr("Unlock"), 12.5, 600) + 26.0), if name == "mirror-typed" { 6 } else { 0 }, None),
        });
    }
    size
}

struct Frame {
    gfx: Rc<Gfx>,
    skin: Skin,
    scale: f32,
    mirror: HWND,
    serial: String,
    burger: Pane,
    drawer: Pane,
    unlock: Pane,
    items: Vec<Item>,
    height: f32,
    places: [Rect; 3],
    /// What was typed. Wiped as soon as it is used.
    pin: String,
    drawer_open: bool,
    topmost: bool,
    locked: Arc<AtomicBool>,
    /// The PIN is not wanted while the phone stays locked this time.
    dismissed: bool,
    forced: bool,
    unlock_shown: bool,
    hover_burger: bool,
    hover_drawer: Option<usize>,
    hover_unlock: Option<usize>,
    /// Ends the thread that asks whether the phone is locked.
    ended: Arc<AtomicBool>,
}
impl Drop for Frame {
    fn drop(&mut self) {
        self.ended.store(true, Relaxed);
        wipe(&mut self.pin);
    }
}

thread_local! {
    static STATE: RefCell<Option<Frame>> = const { RefCell::new(None) };
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
    static ASKED: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Frame) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}
/// Nothing stays behind, not even what was taken back with the Backspace key.
fn wipe(s: &mut String) {
    s.clear();
    wipe_rest(s);
}
fn wipe_rest(s: &mut String) {
    let room = unsafe { s.as_mut_vec() }.spare_capacity_mut();
    room.iter_mut().for_each(|b| unsafe { std::ptr::write_volatile(b, std::mem::MaybeUninit::new(0)) });
}

impl Frame {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }
    fn size(&self, (w, h): (f32, f32)) -> (i32, i32) {
        (self.px(w), self.px(h))
    }
    fn paint_burger(&self) {
        let _ = self.burger.paint(self.size((BURGER, BURGER)), 11.0 * self.skin.corners * self.scale, self.scale, |p| draw_burger(p, &self.skin, self.drawer_open, self.hover_burger));
    }
    fn paint_drawer(&self) {
        let _ =
            self.drawer.paint(self.size((DRAWER_W, self.height)), RADIUS * self.skin.corners * self.scale, self.scale, |p| draw_drawer(p, &self.skin, &self.items, self.hover_drawer, self.topmost));
    }
    fn paint_unlock(&self) {
        let _ = self.unlock.paint(self.size(UNLOCK), RADIUS * self.skin.corners * self.scale, self.scale, |p| draw_unlock(p, &self.skin, &self.places, self.pin.chars().count(), self.hover_unlock));
    }
    /// The language, the colours or the size may have changed.
    fn restyle(&mut self) {
        (self.items, self.height) = items();
        self.places = unlock_places(self.gfx.shared.measure(tr("Unlock"), 12.5, 600, None).0 + 26.0);
        for w in [&self.burger, &self.drawer, &self.unlock] {
            let _ = w.style(&self.skin);
        }
        self.paint_burger();
        self.paint_drawer();
        self.paint_unlock();
    }
    fn at(&self, l: LPARAM) -> (f32, f32) {
        let (x, y) = ((l.0 & 0xffff) as i16 as f32, ((l.0 >> 16) & 0xffff) as i16 as f32);
        (x / self.scale, y / self.scale)
    }
}

/// How large Smoove is on the screen with that window.
fn scale_at(r: &RECT) -> f32 {
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let all = smooth_platform::util::monitors();
    all.iter().find(|m| x >= m.x && x < m.x + m.w && y >= m.y && y < m.y + m.h).or(all.first()).map_or(1.0, |m| m.scale)
}

/// Colours, glass or corners have changed.
pub fn restyle(skin: Skin) {
    with(|s| {
        s.skin = skin;
        s.restyle();
    });
}
pub fn stop() {
    ASKED.set(None);
    let gone = STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.take()));
    // Its windows send messages while they go.
    drop(gone);
}
/// The window of the phone is on its way; `Msg::Mirror` says when it is there.
pub fn wait(link: &Link, serial: String) {
    LINK.set(Some(link.clone()));
    ASKED.set(Some(Instant::now()));
    look_for_it(link.clone(), serial);
}
fn look_for_it(link: Link, serial: String) {
    smooth_platform::util::thread("mirror-wait", move || {
        for _ in 0..45 {
            if let Some(h) = scrcpy::find_mirror_of(&serial) {
                return link.send(Msg::Mirror(serial, h));
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    });
}

/// It is there. `serial` is a guess if the window was not started by this Smoove; empty: nobody knows.
pub fn open(gfx: &Rc<Gfx>, skin: Skin, serial: String, mirror: isize) {
    // Keys, files and the PIN must never go to another phone than the one in the window.
    let before = with(|s| (s.mirror == hwnd(mirror) && !s.serial.is_empty()).then(|| s.serial.clone())).flatten();
    let serial = scrcpy::serial_of(mirror).filter(|s| !s.is_empty()).or(before).unwrap_or(serial);
    let same = with(|s| {
        let same = s.mirror == hwnd(mirror) && s.serial == serial;
        if same {
            s.skin = skin;
            s.restyle();
        }
        same
    });
    if same == Some(true) {
        return;
    }
    let asked = ASKED.get();
    stop();
    ASKED.set(asked);
    let made = (|| -> Result<Frame> {
        let quiet = WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        Ok(Frame {
            gfx: gfx.clone(),
            skin,
            scale: 1.0,
            mirror: hwnd(mirror),
            burger: Pane::new(gfx, w!("SmooveMirrorBurger"), Some(burger_proc), quiet, (1, 1))?,
            drawer: Pane::new(gfx, w!("SmooveMirrorDrawer"), Some(drawer_proc), quiet, (1, 1))?,
            unlock: Pane::new(gfx, w!("SmooveMirrorUnlock"), Some(unlock_proc), WS_EX_TOPMOST, (1, 1))?,
            items: vec![],
            height: 0.0,
            places: unlock_places(0.0),
            pin: String::with_capacity(MOST * 4),
            drawer_open: false,
            topmost: false,
            locked: Default::default(),
            dismissed: false,
            forced: false,
            unlock_shown: false,
            hover_burger: false,
            hover_drawer: None,
            hover_unlock: None,
            ended: Default::default(),
            serial: serial.clone(),
        })
    })();
    let mut s = match made {
        Ok(s) => s,
        Err(e) => return eprintln!("no frame for the phone: {e}"),
    };
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(s.mirror, &mut r);
    }
    s.scale = scale_at(&r);
    s.restyle();
    if !serial.is_empty() {
        let (locked, ended) = (s.locked.clone(), s.ended.clone());
        smooth_platform::util::thread("mirror-lock-watch", move || {
            while !ended.load(Relaxed) {
                locked.store(scrcpy::is_device_locked(&serial), Relaxed);
                for _ in 0..12 {
                    if ended.load(Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
    }
    let burger = hwnd(s.burger.win);
    STATE.set(Some(s));
    unsafe {
        SetTimer(Some(burger), TIMER_TRACK, 60, None);
    }
    sync_positions();
}

struct Plan {
    wins: [HWND; 3],
    burger: Option<(i32, i32)>,
    drawer: Option<(i32, i32)>,
    /// `None`: leave it as it is.
    unlock: Option<Option<(i32, i32)>>,
    opened: bool,
}

fn sync_positions() {
    // Nothing is borrowed while windows are moved: that sends messages back here.
    let plan = with(|s| unsafe {
        if !IsWindow(Some(s.mirror)).as_bool() {
            return Err(s.serial.clone());
        }
        let wins = [hwnd(s.burger.win), hwnd(s.drawer.win), hwnd(s.unlock.win)];
        let minimized = IsIconic(s.mirror).as_bool() || !IsWindowVisible(s.mirror).as_bool();
        let front = GetForegroundWindow();
        let ours = front == s.mirror || wins.contains(&front);
        let mut r = RECT::default();
        if minimized || (!ours && !s.topmost && !s.drawer_open && !s.unlock_shown) || GetWindowRect(s.mirror, &mut r).is_err() {
            s.unlock_shown &= !minimized;
            if minimized && !s.pin.is_empty() {
                wipe(&mut s.pin);
                s.paint_unlock();
            }
            return Ok(Plan { wins, burger: None, drawer: None, unlock: minimized.then_some(None), opened: false });
        }
        let scale = scale_at(&r);
        if scale != s.scale || [&s.burger, &s.drawer, &s.unlock].iter().any(|p| p.stale()) {
            s.scale = scale;
            s.restyle();
        }
        let (size, gap) = (s.px(BURGER), s.px(8.0));
        let burger = ((r.right - size - s.px(14.0)).max(r.left + gap), r.top + s.px(38.0));
        let drawer = s.drawer_open.then(|| {
            let (w, h) = s.size((DRAWER_W, s.height));
            let (mid, all) = ((r.left + r.right) / 2, smooth_platform::util::monitors());
            let m = all.iter().find(|m| mid >= m.x && mid < m.x + m.w && r.top < m.y + m.h && r.bottom > m.y);
            let (left, right, top, bottom) = m.map_or((i32::MIN / 2, i32::MAX / 2, 0, i32::MAX / 2), |m| (m.x, m.x + m.w, m.y, m.y + m.h));
            // Beside the phone, or on it when there is no room.
            let x = match r.right + gap + w <= right {
                true => r.right + gap,
                false if r.left - gap - w >= left => r.left - gap - w,
                false => right - gap - w,
            };
            (x, r.top.min(bottom - gap - h).max(top + gap))
        });
        let locked = s.locked.load(Relaxed);
        s.dismissed &= locked;
        let want = (locked && !s.dismissed) || s.forced;
        let was = std::mem::replace(&mut s.unlock_shown, want);
        let unlock = match want {
            true => {
                let (w, h) = s.size(UNLOCK);
                Some(Some((r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) / 2)))
            }
            false => was.then_some(None),
        };
        if was && !want {
            wipe(&mut s.pin);
            s.paint_unlock();
        }
        Ok(Plan { wins, burger: Some(burger), drawer, unlock, opened: want && !was })
    });
    let plan = match plan {
        Some(Ok(p)) => p,
        Some(Err(serial)) => {
            let asked = ASKED.get();
            stop();
            // A new one may be on its way: the old one goes first when the phone is mirrored again.
            if let Some(link) = LINK.with_borrow(|l| l.clone()).filter(|_| asked.is_some_and(|t| t.elapsed() < Duration::from_secs(8))) {
                look_for_it(link, serial);
            }
            return;
        }
        None => return,
    };
    let [burger, drawer, unlock] = plan.wins;
    let put = |h: HWND, at: Option<(i32, i32)>, flags: SET_WINDOW_POS_FLAGS| unsafe {
        match at {
            Some((x, y)) => {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW | flags);
            }
            None if IsWindowVisible(h).as_bool() => {
                let _ = ShowWindow(h, SW_HIDE);
            }
            None => {}
        }
    };
    put(burger, plan.burger, SWP_NOACTIVATE);
    put(drawer, plan.drawer, SWP_NOACTIVATE);
    if let Some(at) = plan.unlock {
        put(unlock, at, if plan.opened { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOACTIVATE });
    }
    if plan.opened {
        unsafe {
            let _ = SetForegroundWindow(unlock);
        }
    }
}

/// The PIN is not wanted now.
fn dismiss() {
    with(|s| {
        (s.dismissed, s.forced) = (true, false);
    });
    sync_positions();
}

/// Send it to the phone, and forget it.
fn submit() {
    let Some(Some((mut pin, serial, mirror))) = with(|s| {
        if s.pin.trim().is_empty() {
            return None;
        }
        let pin = std::mem::replace(&mut s.pin, String::with_capacity(MOST * 4));
        (s.dismissed, s.forced) = (true, false);
        Some((pin, s.serial.clone(), s.mirror.0 as isize))
    }) else {
        return;
    };
    sync_positions();
    unsafe {
        let _ = SetForegroundWindow(hwnd(mirror));
    }
    smooth_platform::util::thread("mirror-unlock-send", move || {
        let _ = scrcpy::unlock_with_pin(&serial, pin.trim());
        wipe(&mut pin);
        unsafe {
            let _ = SetForegroundWindow(hwnd(mirror));
        }
    });
}

fn run(act: Do) {
    let Some((serial, mirror, topmost)) = with(|s| {
        match act {
            Do::Close => s.drawer_open = false,
            Do::Topmost => s.topmost ^= true,
            Do::Unlock => (s.forced, s.dismissed) = (true, false),
            _ => {}
        }
        if act == Do::Close {
            s.paint_burger();
        }
        s.paint_drawer();
        (s.serial.clone(), s.mirror.0 as isize, s.topmost)
    }) else {
        return;
    };
    let phone = |f: fn(&str, u32), code: u32| {
        if !serial.is_empty() {
            let serial = serial.clone();
            smooth_platform::util::thread("mirror-key", move || f(&serial, code));
        }
    };
    match act {
        Do::Close | Do::Unlock => {}
        Do::Topmost => {
            scrcpy::set_mirror_topmost(mirror, topmost);
        }
        Do::Key(code) => phone(|s, code| drop(scrcpy::send_keyevent(s, code)), code),
        Do::Notifications => phone(|s, _| drop(scrcpy::expand_notifications(s)), 0),
        Do::SendFiles if serial.is_empty() => {}
        Do::SendFiles => smooth_platform::util::thread_sta("mirror-files", move || {
            let paths = smooth_platform::files::pick_any_files();
            if !paths.is_empty() {
                let _ = scrcpy::push_files(&serial, &paths);
            }
        }),
        Do::Resize(size) => {
            let _ = scrcpy::resize_mirror_window(mirror, size);
        }
        Do::Shortcut(vk, shift) => smooth_platform::util::thread("mirror-key", move || {
            scrcpy::send_scrcpy_shortcut(mirror, vk, shift);
            unsafe {
                let _ = SetForegroundWindow(hwnd(mirror));
            }
        }),
    }
    sync_positions();
}

/// Say when the pointer leaves.
fn follow(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

unsafe extern "system" fn burger_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if w.0 == TIMER_TRACK => sync_positions(),
        WM_LBUTTONUP => {
            with(|s| {
                s.drawer_open ^= true;
                s.paint_burger();
            });
            sync_positions();
        }
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            let on = msg == WM_MOUSEMOVE;
            let new = with(|s| {
                let new = std::mem::replace(&mut s.hover_burger, on) != on;
                if new {
                    s.paint_burger();
                }
                new
            });
            if on && new == Some(true) {
                follow(h);
            }
        }
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    LRESULT(0)
}

unsafe extern "system" fn drawer_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            let new = with(|s| {
                let on = if msg == WM_MOUSEMOVE { hit(&s.items, s.at(l)) } else { None };
                let new = std::mem::replace(&mut s.hover_drawer, on) != on;
                if new {
                    s.paint_drawer();
                }
                new && on.is_some()
            });
            if new == Some(true) {
                follow(h);
            }
        }
        WM_LBUTTONUP => {
            if let Some(Some(act)) = with(|s| hit(&s.items, s.at(l)).map(|n| s.items[n].act)) {
                run(act);
            }
        }
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    LRESULT(0)
}

unsafe extern "system" fn unlock_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = |s: &Frame| {
        s.places.iter().position(|r| {
            let (x, y) = s.at(l);
            r.contains(x, y)
        })
    };
    match msg {
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            let new = with(|s| {
                let on = if msg == WM_MOUSEMOVE { at(s) } else { None };
                let new = std::mem::replace(&mut s.hover_unlock, on) != on;
                if new {
                    s.paint_unlock();
                }
                new && on.is_some()
            });
            if new == Some(true) {
                follow(h);
            }
        }
        WM_LBUTTONUP => match with(|s| at(s)).flatten() {
            Some(0) => dismiss(),
            Some(2) => submit(),
            _ => {}
        },
        WM_KEYDOWN if w.0 as u16 == VK_RETURN.0 => submit(),
        WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 => dismiss(),
        WM_CHAR => {
            let c = w.0 as u32;
            let mut pasted = match c {
                // From a password manager, for example.
                CTRL_V => match clipboard::paste(h.0 as isize) {
                    Some(s) => s,
                    None => return LRESULT(0),
                },
                _ => char::from_u32(c).filter(|c| !c.is_control()).map_or(String::new(), |c| c.to_string()),
            };
            with(|s| {
                if c == VK_BACK.0 as u32 {
                    s.pin.pop();
                    wipe_rest(&mut s.pin);
                }
                let room = MOST.saturating_sub(s.pin.len());
                s.pin.extend(pasted.trim_end_matches(['\r', '\n']).chars().filter(|c| !c.is_control()).take(room));
                s.paint_unlock();
            });
            wipe(&mut pasted);
        }
        WM_CLOSE => dismiss(),
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_left_of_a_pin() {
        let mut pin = String::with_capacity(16);
        pin.extend("4711".chars());
        pin.pop();
        wipe_rest(&mut pin);
        let all = |s: &String| unsafe { std::slice::from_raw_parts(s.as_ptr(), 4) }.to_vec();
        assert_eq!(all(&pin), b"471\0");
        wipe(&mut pin);
        assert!(pin.is_empty() && pin.capacity() >= 16 && all(&pin) == [0; 4]);
    }
}
