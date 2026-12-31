//! The buttons that programs put under their picture on the taskbar, such as mute and deafen in a call.
//!
//! `ITaskbarList` sends everything to the window that the first `Shell_TrayWnd` names as its list of tasks. This one stands in
//! front of Explorer's, keeps a copy of the buttons, and passes every message on, so that Explorer still knows them when
//! it gets its taskbar back.
use crate::image::{self, Pixels};
use crate::tray::{explorer_tasks, sh_shared};
use crate::util::{hwnd, id, text};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub id: u32,
    pub tip: String,
    pub image: Option<Arc<Pixels>>,
    flags: u32,
}
impl Button {
    /// Is there anything to show? One whose picture we cannot read would be an empty place.
    pub fn visible(&self) -> bool {
        self.flags & THBF_HIDDEN.0 as u32 == 0 && self.image.is_some()
    }
    pub fn enabled(&self) -> bool {
        self.flags & (THBF_DISABLED.0 | THBF_NONINTERACTIVE.0) as u32 == 0
    }
    /// The preview goes away once it is pressed.
    pub fn dismisses(&self) -> bool {
        self.flags & THBF_DISMISSONCLICK.0 as u32 != 0
    }
}

/// How far a window says it is with something, and the small picture it wants on its icon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub progress: Progress,
    pub badge: Option<Arc<Pixels>>,
    /// What the picture means, for screen readers.
    pub text: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    None,
    /// Nobody knows how long it will take.
    Unknown,
    Normal(f32),
    Paused(f32),
    Error(f32),
}
impl Progress {
    /// Of several windows of one app: what needs somebody first, and then the one that has the longest way to go.
    pub fn of(all: impl Iterator<Item = Progress>) -> Progress {
        let rank = |p: &Progress| match p {
            Progress::Error(v) => (4, 1.0 - v),
            Progress::Paused(v) => (3, 1.0 - v),
            Progress::Normal(v) => (2, 1.0 - v),
            Progress::Unknown => (1, 0.0),
            Progress::None => (0, 0.0),
        };
        all.max_by(|a, b| rank(a).0.cmp(&rank(b).0).then(rank(a).1.total_cmp(&rank(b).1))).unwrap_or_default()
    }
    pub fn part(self) -> Option<f32> {
        match self {
            Progress::Normal(v) | Progress::Paused(v) | Progress::Error(v) => Some(v),
            _ => None,
        }
    }
    /// True when the window reports real active progress (ignores Electron/Spotify stuck `Normal(0.0)`).
    pub fn is_active(self) -> bool {
        match self {
            Progress::None => false,
            Progress::Normal(v) => v > 0.0001,
            Progress::Paused(_) | Progress::Error(_) | Progress::Unknown => true,
        }
    }
    /// The value and the state come in messages of their own, in any order.
    fn value(self, v: f32) -> Progress {
        match self {
            Progress::Paused(_) => Progress::Paused(v),
            Progress::Error(_) => Progress::Error(v),
            Progress::None if v <= 0.0001 => Progress::None,
            _ => Progress::Normal(v),
        }
    }
    fn state(self, flags: isize) -> Progress {
        let v = self.part().unwrap_or(0.0);
        match flags {
            f if f & 4 != 0 => Progress::Error(v),
            f if f & 8 != 0 => Progress::Paused(v),
            f if f & 2 != 0 => {
                if v > 0.0001 {
                    Progress::Normal(v)
                } else {
                    Progress::None
                }
            }
            f if f & 1 != 0 => Progress::Unknown,
            _ => Progress::None,
        }
    }
}
/// What is new about a window.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Buttons(Vec<Button>),
    Mark(Mark),
}

// What `ITaskbarList` sends. Not documented; measured on Windows 11 with `examples/progress.rs`.
const VALUE: u32 = WM_USER + 64;
const STATE: u32 = WM_USER + 65;
const OVERLAY: u32 = WM_USER + 79;
const ADD: u32 = WM_USER + 76;
const UPDATE: u32 = WM_USER + 77;
const IMAGES: u32 = WM_USER + 78;
const TOOLTIP: u32 = WM_USER + 80;
const CLIP: u32 = WM_USER + 81;
const OVERLAY_TEXT: u32 = WM_USER + 85;
/// These come with a block of memory that only the process they were sent to can open.
fn has_block(m: u32) -> bool {
    matches!(m, ADD | UPDATE | IMAGES | TOOLTIP | CLIP | OVERLAY_TEXT)
}
/// As many as Windows allows.
const MOST: usize = 7;
/// One button on its way: four numbers of 32 bits, the text and the flags.
const SIZE: usize = 16 + 260 * 2 + 4;
/// Nothing that is sent here has a reason to be bigger.
const LARGEST: usize = 1 << 20;

#[derive(Debug, PartialEq)]
struct Sent {
    mask: u32,
    id: u32,
    icon: isize,
    tip: String,
    flags: u32,
}
fn parse(b: &[u8]) -> Vec<Sent> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let n = (u(0).unwrap_or(0) as usize).min(MOST);
    (0..n)
        .map_while(|i| {
            let at = 4 + i * SIZE;
            let one = b.get(at..at + SIZE)?;
            Some(Sent {
                mask: u(at)?,
                id: u(at + 4)?,
                // Handles travel as 32 bits and are sign-extended.
                icon: u(at + 12)? as i32 as isize,
                tip: text(&one[16..SIZE - 4].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
                flags: u(at + SIZE - 4)?,
            })
        })
        .collect()
}
/// What is not in the mask stays as it was. Returns whether anything changed.
fn apply(list: &mut Vec<Button>, add: bool, sent: Vec<Sent>, image: impl Fn(isize) -> Option<Pixels>) -> bool {
    let before = list.clone();
    if add {
        // A window sends all of them at once, and again after Explorer started again.
        list.clear();
    }
    for s in sent {
        // One that was never added: the window did that before we were there, and only sends changes since.
        let at = list.iter().position(|b| b.id == s.id).unwrap_or_else(|| {
            list.push(Button { id: s.id, tip: String::new(), image: None, flags: 0 });
            list.len() - 1
        });
        let b = &mut list[at];
        if s.mask & THB_ICON.0 as u32 != 0 {
            b.image = image(s.icon).map(|p| match &b.image {
                Some(old) if **old == p => old.clone(),
                _ => p.into(),
            });
        }
        if s.mask & THB_TOOLTIP.0 as u32 != 0 {
            b.tip = s.tip;
        }
        if s.mask & THB_FLAGS.0 as u32 != 0 {
            b.flags = s.flags;
        }
    }
    *list != before
}

/// The buttons and the marks of every window that has some.
#[derive(Default)]
pub struct Known(HashMap<isize, Vec<Button>>, HashMap<isize, Mark>);
impl Known {
    /// The messages that come without a block of memory.
    fn sign(&mut self, m: u32, window: isize, l: isize, image: impl Fn(isize) -> Option<Pixels>) -> Option<(isize, News)> {
        let mut k = self.1.get(&window).cloned().unwrap_or_default();
        match m {
            VALUE => k.progress = k.progress.value((l.clamp(0, 0xfffe) as f32) / 65534.0),
            STATE => k.progress = k.progress.state(l),
            OVERLAY => {
                k.badge = if l == 0 { None } else { image(l as i32 as isize).map(Arc::new) };
                k.text.clear();
            }
            _ => return None,
        }
        self.marked(window, k)
    }
    fn marked(&mut self, window: isize, k: Mark) -> Option<(isize, News)> {
        if self.1.get(&window).map_or(k == Mark::default(), |o| *o == k) {
            return None;
        }
        self.1.insert(window, k.clone());
        Some((window, News::Mark(k)))
    }
    /// Take in what a message brought. Returns the window whose buttons are different now.
    fn note(&mut self, m: u32, window: isize, b: &[u8]) -> Option<(isize, News)> {
        if m == OVERLAY_TEXT {
            let c: Vec<u16> = b.as_chunks::<2>().0.iter().take(260).map(|c| u16::from_le_bytes(*c)).collect();
            let k = Mark { text: text(&c), ..self.1.get(&window).filter(|k| k.badge.is_some())?.clone() };
            return self.marked(window, k);
        }
        if !matches!(m, ADD | UPDATE) {
            return None;
        }
        let list = self.0.entry(window).or_default();
        apply(list, m == ADD, parse(b), |i| image::from_hicon(HICON(i as _))).then(|| (window, News::Buttons(list.clone())))
    }
    /// Forget windows that are gone.
    pub fn tidy(&mut self) {
        self.0.retain(|h, _| unsafe { IsWindow(Some(hwnd(*h))).as_bool() });
        self.1.retain(|h, _| unsafe { IsWindow(Some(hwnd(*h))).as_bool() });
    }
}

/// One message for the list of tasks: `known` gets to look at it, then Explorer gets it.
/// While Explorer answers, other messages can come in here, so nothing may be borrowed by then.
pub fn relay(m: u32, w: WPARAM, l: LPARAM, known: impl FnOnce(&dyn Fn(&mut Known) -> Option<(isize, News)>)) -> LRESULT {
    if matches!(m, VALUE | STATE | OVERLAY) {
        // The picture belongs to Explorer once it has it, so it is copied before.
        known(&|k| k.sign(m, w.0 as isize, l.0, |i| image::from_hicon(HICON(i as _))));
        return pass_on(m, w, l);
    }
    if !has_block(m) || l.0 == 0 {
        return pass_on(m, w, l);
    }
    with_block(l.0, |b| {
        // Before Explorer gets it: the pictures belong to it from then on.
        known(&|k| k.note(m, w.0 as isize, b));
        pass_block(m, w, b)
    })
    .unwrap_or(LRESULT(0))
}

fn pass_on(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer_tasks() else { return LRESULT(0) };
    let mut out = 0usize;
    unsafe { SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out)) };
    LRESULT(out as isize)
}
/// Open the memory that came with a message.
fn with_block<T>(l: isize, f: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let sh = sh_shared()?;
    unsafe {
        let p = (sh.lock)(l as *mut c_void, std::process::id());
        if p.is_null() {
            return None;
        }
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let out = (VirtualQuery(Some(p), &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) != 0).then(|| {
            // Nobody says how long it is, but it ends where the mapped memory does.
            let room = (mbi.BaseAddress as usize + mbi.RegionSize).saturating_sub(p as usize);
            f(std::slice::from_raw_parts(p as *const u8, room.min(LARGEST)))
        });
        let _ = (sh.unlock)(p);
        out
    }
}
/// The same memory again, but for Explorer.
fn pass_block(m: u32, w: WPARAM, b: &[u8]) -> LRESULT {
    let (Some(h), Some(sh)) = (explorer_tasks(), sh_shared()) else { return LRESULT(0) };
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let copy = (sh.alloc)(b.as_ptr() as *const c_void, b.len() as u32, pid);
        if pid == 0 || copy.is_null() {
            return LRESULT(0);
        }
        let out = pass_on(m, w, LPARAM(copy as isize));
        let _ = (sh.free)(copy, pid);
        out
    }
}

/// Press one, the way the taskbar of Windows does.
pub fn press(window: isize, button: u32) {
    let h = hwnd(window);
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM((THBN_CLICKED as usize) << 16 | button as usize & 0xFFFF), LPARAM(id(h)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block(all: &[(u32, u32, i32, &str, u32)]) -> Vec<u8> {
        let mut b = (all.len() as u32).to_le_bytes().to_vec();
        for (mask, id, icon, tip, flags) in all {
            for v in [*mask, *id, 0, *icon as u32] {
                b.extend(v.to_le_bytes());
            }
            let mut t: Vec<u16> = tip.encode_utf16().collect();
            t.resize(260, 0);
            b.extend(t.iter().flat_map(|c| c.to_le_bytes()));
            b.extend(flags.to_le_bytes());
        }
        b
    }
    fn picture(i: isize) -> Option<Pixels> {
        (i != 0).then(|| Pixels { w: 1, h: 1, bgra: vec![i as u8; 4] })
    }

    #[test]
    fn read_as_windows_sends_them() {
        let mut b = block(&[(0xE, 0xA029, 0x425D_0207, "Mute", 0), (0xE, 0xA02A, -5, "Deafen", 1)]);
        // The second one began at 544 when it was measured, and rubbish follows the last.
        assert_eq!(b[544..552], [0x0E, 0, 0, 0, 0x2A, 0xA0, 0, 0]);
        b.extend([0xAF; 600]);
        let v = parse(&b);
        assert_eq!(v[0], Sent { mask: 0xE, id: 0xA029, icon: 0x425D_0207, tip: "Mute".into(), flags: 0 });
        assert_eq!((v[1].icon, v[1].tip.as_str(), v[1].flags), (-5, "Deafen", 1));
        assert_eq!(v.len(), 2);
    }
    #[test]
    fn progress_and_badges_of_a_window() {
        let mut k = Known::default();
        let new = |n: Option<(isize, News)>| match n {
            Some((7, News::Mark(m))) => m,
            n => panic!("{n:?}"),
        };
        assert!(k.sign(STATE, 7, 0, picture).is_none(), "nothing is no news");
        // A value alone counts as a normal one.
        assert_eq!(new(k.sign(VALUE, 7, 0x7fff, picture)).progress, Progress::Normal(0.5));
        assert!(k.sign(VALUE, 7, 0x7fff, picture).is_none() && k.sign(STATE, 7, 2, picture).is_none(), "the same again");
        assert_eq!(new(k.sign(STATE, 7, 4, picture)).progress, Progress::Error(0.5));
        assert_eq!(new(k.sign(VALUE, 7, 0xfffe, picture)).progress, Progress::Error(1.0));
        assert_eq!(new(k.sign(STATE, 7, 8, picture)).progress, Progress::Paused(1.0));
        assert_eq!(new(k.sign(STATE, 7, 1, picture)).progress, Progress::Unknown);
        assert_eq!(new(k.sign(STATE, 7, 0, picture)).progress, Progress::None);
        let words: Vec<u8> = "3 new\0rubbish".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        assert!(k.note(OVERLAY_TEXT, 7, &words).is_none(), "no picture, no text");
        assert!(new(k.sign(OVERLAY, 7, 5, picture)).badge.is_some());
        assert_eq!(new(k.note(OVERLAY_TEXT, 7, &words)).text, "3 new");
        assert_eq!(new(k.sign(OVERLAY, 7, 0, picture)), Mark::default());
        // No window has this number any more.
        k.tidy();
        assert!(k.1.is_empty());
    }
    #[test]
    fn several_windows_show_one_progress() {
        use Progress::*;
        let of = |v: &[Progress]| Progress::of(v.iter().copied());
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[Normal(0.9), Unknown, Normal(0.2), None]), Normal(0.2));
        assert_eq!(of(&[Normal(0.1), Paused(0.8)]), Paused(0.8));
        assert_eq!(of(&[Error(0.5), Paused(0.1), Normal(0.0)]), Error(0.5));
        assert_eq!((None.part(), Unknown.part(), Paused(0.3).part()), (Option::None, Option::None, Some(0.3)));
        assert!(!Normal(0.0).is_active());
        assert!(Normal(0.05).is_active());
        assert_eq!(None.value(0.0), None);
        assert_eq!(None.state(2), None);
    }
    #[test]
    fn nonsense_is_no_button() {
        assert!(parse(&[]).is_empty());
        assert!(parse(&[9, 0, 0, 0, 1, 2]).is_empty());
        // More than there is memory for.
        assert_eq!(parse(&[&u32::MAX.to_le_bytes()[..], &block(&[(8, 1, 0, "", 0)])[4..]].concat()).len(), 1);
    }
    #[test]
    fn an_update_changes_only_what_it_names() {
        let mut list = vec![];
        assert!(apply(&mut list, true, parse(&block(&[(0xE, 1, 10, "Mute", 0), (0xE, 2, 20, "Deafen", 0)])), picture));
        assert!(!apply(&mut list, false, parse(&block(&[(0xE, 1, 10, "Mute", 0)])), picture), "the same again");
        assert!(apply(&mut list, false, parse(&block(&[(4, 1, 0, "Unmute", 1)])), picture));
        assert_eq!((list[0].tip.as_str(), list[0].enabled(), list[0].visible()), ("Unmute", true, true));
        assert!(apply(&mut list, false, parse(&block(&[(8, 2, 0, "", THBF_HIDDEN.0 as u32)])), picture));
        assert!(!list[1].visible() && list[0].visible());
        // One that was added before we were there.
        assert!(apply(&mut list, false, parse(&block(&[(0xE, 3, 30, "Camera", 0)])), picture));
        assert_eq!((list.len(), list[2].tip.as_str(), list[2].visible()), (3, "Camera", true));
        // All of them again, after Explorer started again.
        assert!(apply(&mut list, true, parse(&block(&[(0xE, 7, 10, "Play", 1)])), picture));
        assert_eq!((list.len(), list[0].enabled()), (1, false));
    }
}
