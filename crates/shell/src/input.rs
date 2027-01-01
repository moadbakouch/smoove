//! The mouse and the keyboard.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::layout::MARGIN;
use crate::overlay::{Cargo, Panel, Side, Slot, DESK};
use crate::state::*;
use crate::surface::{Place, Poke};
use crate::ui::Role;
use crate::uia::Ask;
use crate::views::{home::PILL_APP, start::START_APP, topic};
use crate::win::{self, Button, Ev};
use smooth_core::config::{Island, MAX_GAP};
use smooth_core::config::{MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
use smooth_core::edit::{Move, TextBox};
use smooth_core::i18n::tr;
use smooth_core::layout::{pin, pull};
use smooth_core::shortcuts::{self, Action, Combo, No};
use smooth_core::{rect, Rect};
use smooth_platform::{audio, clipboard, keys, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<Take>,
    },
    /// The slider and its box, and whether it is one of the thick ones.
    Slide(Slide, Rect, bool),
    Text(Field, Slot),
    /// Marking in a text of the chat.
    Said(Said, Slot, Place),
    /// An app being moved along the bar, or between it and the box with those that have no room there.
    App(Carried, isize),
    /// And how far from its middle it was taken.
    Island(Island, f32),
    /// The button of a folded bar, and how far from its middle it was taken.
    Folded(f32),
    /// A pill being resized by one of its edges.
    Edge(Edge),
    /// An app of the line in the pill.
    PillApp(String, Slot),
    /// A pinned app being rearranged inside Start.
    StartApp(String, Slot),
    Banner {
        seq: u64,
        win: isize,
        start_x: f32,
        width: f32,
        dx: f32,
    },
    QuickControl {
        ctrl: smooth_core::config::Control,
        slot: Slot,
        grab: (f32, f32),
        size: (f32, f32),
    },
    /// A system tray icon dragged between Control Center and the Status pill on the bar.
    Tray {
        key: String,
        before: Vec<String>,
        look: std::rc::Rc<smooth_compose::Bitmap>,
        at: (i32, i32),
        when: Instant,
        speed: f32,
        lean: f32,
        over: bool,
    },
    /// A window hanging on the pointer by its picture.
    Window,
    Desktop(isize),
    /// Something in the menu of a folder, by the key of its picture.
    FolderEntry(String, Slot),
}

/// An app under way, and in which order they all were before.
#[derive(Clone)]
pub struct Carried {
    id: String,
    row: Vec<String>,
}

/// Where a pill and the pointer were when the resizing began, and whether it is the right edge.
#[derive(Clone, Copy)]
pub struct Edge {
    island: Island,
    right: bool,
    x: f32,
    from: Rect,
}

/// How far into a pill its edge reaches, for the pointer. The first button of the apps begins right after it.
const EDGE: f32 = 8.0;
const EDGE_DRAG: f32 = 3.0;
/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const BANNER_DRAG: f32 = 8.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

/// The bar has the keyboard: what had it before, and whether the bar was folded.
pub struct Walk {
    before: isize,
    /// The screen whose bar was folded before.
    folded: Option<isize>,
}
/// The next one in a row that goes round. The first one if there was none.
fn next_of(now: Option<usize>, len: usize, back: bool) -> usize {
    match now {
        None if back => len - 1,
        None => 0,
        Some(i) if back => (i + len - 1) % len,
        Some(i) => (i + 1) % len,
    }
}
/// What a click means while Shift/Ctrl is down: a new window of the app (with Ctrl as admin), or multi-select in Clipboard.
fn with_keys(act: Act, shift: bool, ctrl: bool) -> Option<Act> {
    Some(match act {
        // Games come from their shop, which knows only one way to start them.
        Act::App(id) if shift && !id.starts_with("steam:") => {
            if ctrl {
                Act::Admin(id)
            } else {
                Act::NewWindow(id)
            }
        }
        Act::Paste(id) if ctrl || shift => Act::ClipSelect(id, ctrl, shift),
        a => a,
    })
}

/// The shortest time between two values of a slider that are passed on.
const SLIDE_PACE: Duration = Duration::from_millis(20);
/// How far along a slider at `r` a point is: its filled part ends exactly there. The numbers are those it is drawn with.
fn slide_value(s: &Slide, r: Rect, thick: bool, x: f32, y: f32) -> f32 {
    let (at, all, from, to) = match s {
        Slide::AppMixer(_) => (r.bottom() - y, r.h, 20.0, 0.0),
        _ if thick => (x - r.x, r.w, r.h, 0.0),
        Slide::App(_) => (x - r.x, r.w, 6.0, 6.0),
        Slide::Seek | Slide::PreviewSeek | Slide::PreviewVolume | Slide::FilmSeek | Slide::FilmX | Slide::FilmY => (x - r.x, r.w, 4.0, 0.0),
        Slide::ColorHue(_) | Slide::ColorSat(_) | Slide::ColorLit(_) => (x - r.x, r.w, 6.5, 6.5),
        _ => (x - r.x, r.w, 0.0, 0.0),
    };
    ((at - from) / (all - from - to).max(1.0)).clamp(0.0, 1.0)
}

impl App {
    /// Wait for new keys, or stop that.
    pub fn record_keys(&mut self, r: Option<Recording>) {
        if r.is_some() {
            // Only one of them can wait for keys.
            self.st.gesture_keys = None;
        }
        let was = std::mem::replace(&mut self.st.recording, r);
        if was.is_some() != r.is_some() {
            self.sync_keys();
        }
        if was != r {
            self.dirty |= topic::VIEW;
        }
    }
    /// Pressed while the settings wait for new keys.
    pub(crate) fn recorded(&mut self, k: Combo) {
        if self.gesture_recorded(k) {
            return;
        }
        let Some(Recording { action, .. }) = self.st.recording else { return };
        let k = match (k.mods, VIRTUAL_KEY(k.vk)) {
            (0, VK_ESCAPE) => return self.record_keys(None),
            // Start is always there, at least with the Windows key.
            (0, VK_BACK | VK_DELETE) if action == Action::Start => action.usual(),
            (0, VK_BACK | VK_DELETE) => Combo::NONE,
            _ => k,
        };
        let lock = self.st.cfg.games.win_lock_key && k.mods == MOD_CTRL | MOD_ALT | MOD_WIN;
        let trouble = k.refused(action).or(lock.then_some(No::Lock)).map(Trouble::Refused).or_else(|| shortcuts::taken(&self.st.cfg, action, k).map(Trouble::Taken));
        if let Some(t) = trouble {
            return self.record_keys(Some(Recording { action, about: Some((k, t)) }));
        }
        self.record_keys(None);
        self.act(Act::Set(std::rc::Rc::new(move |c| shortcuts::give(c, action, k))), self.keyboard());
    }
    pub fn index(&self, win: isize) -> Option<usize> {
        self.screens.number(win)
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Leave(h) => {
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off && self.carry.is_none() {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                    if self.revealed.is_some() {
                        self.after(Tick::Leave, 0);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => {
                self.let_go();
                // Whatever took the mouse may have moved it as well: nothing is pointed at until it moves here again.
                if let Some(n) = self.hover.and_then(|h| self.index(h.0)) {
                    // That says nothing about whether it has left the dots.
                    let shut = self.dots_shut;
                    self.point(n, None);
                    self.dots_shut = shut;
                }
            }
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    pub fn at_the_edge(&mut self, n: usize, dragging_file: bool) {
        if n == DESK || self.game || self.st.floating(self.screens[n].m.id) || self.screens[n].side == Side::Here || self.played.contains(&self.screens[n].m.id) || self.waiting(Tick::Reveal) {
            return;
        }
        // Like Windows' native auto-hide, don't pop up while dragging a scrollbar/selection in another app.
        if !dragging_file && (win::down(VK_LBUTTON) || win::down(VK_RBUTTON)) {
            return;
        }
        if !self.at_edge(&self.screens[n]) {
            return;
        }
        let (ux, uy) = self.screens[n].point(self.last.0 - self.screens[n].m.x, self.last.1 - self.screens[n].m.y);
        if self.screens[n].desktop_rect(&self.st).is_some_and(|r| r.contains(ux, uy)) || matches!(self.screens[n].hit(&self.st, ux, uy), Some((Slot::Desktop | Slot::Banner(_), _))) {
            return;
        }
        let touch = if self.st.face(self.screens[n].m.id).edge.vertical() { uy } else { ux };
        self.screens[n].touched(&self.st, self.motion, touch);
        let delay = if self.covered.contains(&self.screens[n].m.id) { 60 } else { 15 };
        self.after(Tick::Reveal, delay);
    }
    fn moved(&mut self, h: isize, sx: i32, sy: i32) {
        // Windows tells a window about the pointer when something under it changes, also in the middle of a drag that
        // belongs to another one.
        if !matches!(self.grab, Grab::None) && ![0, h].contains(&win::holder()) {
            return;
        }
        let Some(n) = self.index(h) else { return };
        let pos = (sx, sy);
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Sheet, _))) {
            // Re-evaluate hover if a synthetic move already cached the spot under the still cursor.
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            self.end_peek();
            return self.haul();
        }
        self.at_the_edge(n, false);
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
            }
            Grab::Press { slot, place, x: px, y: py, button: Button::Left, .. } if self.edge_at(n, *slot, *px, *py).is_some() => {
                let (slot, place, px, py) = (*slot, *place, *px, *py);
                let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
                let (cur, start) = if vertical { (y, py) } else { (x, px) };
                if (cur - start).abs() > EDGE_DRAG {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.take_edge(n, slot, px, py);
                    self.drag_edge(n, x, y);
                }
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(what), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (what, slot, place, scale) = (what.clone(), *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(what, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    (_, Some(key)) if key.starts_with("tray:") && far > APP_DRAG && (matches!(self.panel(), Some(What::Quick(_))) || !self.st.cfg.bar.locked) => {
                        let tray_key = key[5..].to_string();
                        let (slot, place) = (*slot, *place);
                        let scale = self.screens[n].scale;
                        self.hide_tip();
                        self.squeeze(n, slot, false);
                        self.feel(n, slot, place, None);
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                        // Paint a crisp 34x34 floating glass badge for GPU Overlay::hold physics.
                        let badge_sz = 34.0f32;
                        let px = (badge_sz * scale).ceil() as u32;
                        let icon = self.st.tray.iter().position(|t| t.pin_key() == tray_key).and_then(|idx| self.st.icon(&format!("tray:{idx}")));
                        let pal = self.st.pal;
                        let bgra = self
                            .gfx
                            .offscreen(px, px, scale, |p| {
                                let a = p.area();
                                p.fill(a, 10.0, pal.card);
                                p.stroke(a.inset(0.5, 0.5), 10.0, 1.0, pal.line);
                                match &icon {
                                    Some(b) => p.image(b, a.center(18.0, 18.0), 0.0, 1.0),
                                    None => p.icon(crate::ui::g::APPS, a.center(16.0, 16.0), 14.0, pal.dim),
                                }
                            })
                            .unwrap_or_else(|_| vec![0u8; (px * px * 4) as usize]);
                        if matches!(self.panel(), Some(What::Quick(_))) {
                            self.close(false);
                        }
                        let sprite_key = format!("tray:{tray_key}");
                        for s in &mut self.screens {
                            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Status), |_, surf| surf.page.held = Some(sprite_key.clone()));
                        }
                        let before = self.st.cfg.bar.pinned_tray.clone();
                        let was_over = before.iter().any(|k| k == &tray_key);
                        self.grab =
                            Grab::Tray { key: tray_key.clone(), before, look: smooth_compose::Bitmap::new(px, px, bgra), at: self.last, when: Instant::now(), speed: 0.0, lean: 0.0, over: was_over };
                        self.drag_tray(n, &tray_key, x, y);
                    }
                    (_, Some(key)) if key.starts_with("qc:") && far > APP_DRAG && self.st.quick_edit => {
                        if let Some(ctrl) = smooth_core::config::Control::from_key(&key[3..]) {
                            let (slot, place, px, py) = (*slot, *place, *px, *py);
                            if let Some((_, r)) = self.screens[n].spot(slot, place) {
                                let grab = (px - r.x, py - r.y);
                                let size = (r.w, r.h);
                                self.hide_tip();
                                self.feel(n, slot, place, None);
                                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                                self.grab = Grab::QuickControl { ctrl, slot, grab, size };
                                self.drag_quick(n, slot, ctrl, grab, size, (x, y));
                            }
                        }
                    }
                    (s, Some(key)) if self.in_folder(*s) && crate::views::folders::entry_of(&key).is_some() => {
                        if far > APP_DRAG {
                            let (slot, place) = (*slot, *place);
                            self.hide_tip();
                            self.feel(n, slot, place, None);
                            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                            self.grab = Grab::FolderEntry(key, slot);
                            self.drag_folder_entry(n, x, y);
                        }
                    }
                    (_, Some(key)) if key.starts_with(PILL_APP) => {
                        if far > APP_DRAG {
                            let (slot, place) = (*slot, *place);
                            self.hide_tip();
                            self.feel(n, slot, place, None);
                            self.grab = Grab::PillApp(key, slot);
                            self.drag_pill_app(n, x);
                        }
                    }
                    (_, Some(key)) if key.starts_with(START_APP) => {
                        if far > APP_DRAG {
                            let (slot, place) = (*slot, *place);
                            self.hide_tip();
                            self.feel(n, slot, place, None);
                            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                            self.grab = Grab::StartApp(key, slot);
                            self.drag_start_app(n, x, y);
                        }
                    }
                    (Slot::Bar(Island::Apps) | Slot::Pop, Some(key)) if far > APP_DRAG && (*slot != Slot::Pop || self.box_open(n)) => {
                        let (slot, place) = (*slot, *place);
                        self.hide_tip();
                        self.feel(n, slot, place, None);
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                        // Nothing is under the pointer but what it carries. It looks again when that is let go.
                        self.hover = None;
                        self.screens[n].magnify(None, self.motion);
                        // The box it comes out of stays for as long as it is carried, also one that opened by pointing.
                        self.cancel(Tick::Unhover);
                        let row = self.st.dock_on(self.screens[n].m.id).iter().map(|t| t.id.clone()).collect();
                        self.grab = Grab::App(Carried { id: key, row }, h);
                        self.drag_app(n, x, y);
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && !self.st.cfg.bar.locked && self.screens[n].folded(&self.st) => {
                        let (i, place) = (*i, *place);
                        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
                        let cur = if vertical { y } else { x };
                        let off = cur - self.screens[n].island(i).map_or(cur, |r| if vertical { r.cy() } else { r.cx() });
                        self.hide_tip();
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Folded(off);
                        self.drag_button(n, cur - off);
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && !self.st.cfg.bar.locked && self.is_island(n, *slot) => {
                        let (i, place) = (*i, *place);
                        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
                        let cur = if vertical { y } else { x };
                        // From where it is, so it does not jump.
                        let off = cur - self.screens[n].island(i).map_or(cur, |r| if vertical { r.cy() } else { r.cx() });
                        self.hide_tip();
                        if self.panel().is_some_and(|p| !crate::overlay::in_the_middle(&self.st, p)) {
                            self.close(false);
                        }
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island(i, off);
                        self.drag_island(n, i, cur - off);
                    }
                    (Slot::Banner(i), None) if self.st.cfg.alerts.swipe && (x - px).abs() > BANNER_DRAG => {
                        let (i, place, px) = (*i, *place, *px);
                        if let Some((seq, width)) = self.screens[n].banner_info(i) {
                            self.feel(n, Slot::Banner(i), place, None);
                            let _ = self.screens[n].with(&self.st, self.motion, Slot::Banner(i), |cx, s| s.page.hover(cx, None));
                            let dx = x - px;
                            self.grab = Grab::Banner { seq, win: h, start_x: px, width, dx };
                            self.screens[n].drag_banner(seq, dx, width);
                        }
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, thick) => {
                let (s, r, thick) = (s.clone(), *r, *thick);
                let v = slide_value(&s, r, thick, x, y);
                // What is under the pointer moves at once, by itself. The rest, like the number beside it and the sound, takes work and
                // comes a little later. The last place always counts: see `slide_on`.
                for o in self.screens.every_mut() {
                    o.slide(&self.st, self.motion, &s, v);
                }
                let soon = self.slid.is_some_and(|t| t.elapsed() < SLIDE_PACE);
                self.st.sliding = Some((s, v));
                if !soon {
                    self.slide_on();
                } else if !self.waiting(Tick::Slide) {
                    self.after(Tick::Slide, SLIDE_PACE.as_millis() as u64);
                }
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, (x, y), true);
            }
            Grab::Said(t, slot, place) => {
                let (t, slot, place) = (*t, *slot, *place);
                self.mark_said(n, t, slot, place, (x, y));
            }
            Grab::App(..) => self.drag_app(n, x, y),
            Grab::PillApp(..) => self.drag_pill_app(n, x),
            Grab::StartApp(..) => self.drag_start_app(n, x, y),
            Grab::FolderEntry(..) => self.drag_folder_entry(n, x, y),
            Grab::Island(i, off) => {
                let (i, off) = (*i, *off);
                let cur = if self.st.face(self.screens[n].m.id).edge.vertical() { y } else { x };
                self.drag_island(n, i, cur - off);
            }
            Grab::Folded(off) => {
                let off = *off;
                let cur = if self.st.face(self.screens[n].m.id).edge.vertical() { y } else { x };
                self.drag_button(n, cur - off);
            }
            Grab::Edge(_) => self.drag_edge(n, x, y),
            Grab::Banner { seq, start_x, width, .. } => {
                let (seq, width, delta) = (*seq, *width, x - *start_x);
                if let Grab::Banner { dx, .. } = &mut self.grab {
                    *dx = delta;
                }
                self.screens[n].drag_banner(seq, delta, width);
            }
            Grab::QuickControl { ctrl, slot, grab, size } => {
                let (ctrl, slot, grab, size) = (*ctrl, *slot, *grab, *size);
                self.drag_quick(n, slot, ctrl, grab, size, (x, y));
            }
            Grab::Tray { key, .. } => {
                let key = key.clone();
                self.drag_tray(n, &key, x, y);
            }
            Grab::Window | Grab::Desktop(_) => {}
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).filter(|(s, _)| self.shown.menu.is_none() || *s == Slot::Menu).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
        win::edge_cursor_axis(at.zip(hit).is_some_and(|((x, y), (_, slot, _))| self.edge_at(n, slot, x, y).is_some()), vertical);
        // While something is dragged the icons keep their size: a ring fills around the one it rests on.
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _))) && self.carry.is_none();
        self.dots_shut &= hit.is_some_and(|h| self.on_dots(h));
        if hit == self.hover {
            if self.panel() == Some(&What::Switcher) && self.switch_cursor.is_none() {
                let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.act.clone());
                self.select_switcher_act(spot.as_ref());
            }
            if let (true, Some((x, _))) = (over_apps, at) {
                self.screens[n].lens_to(x);
            }
            // Whoever has called the bar and come away from the edge is no longer on the way to it.
            if self.waiting(Tick::Tip) && self.shown.panel.is_none() && hit.is_some_and(|h| self.on_dots(h)) && !self.at_edge(&self.screens[n]) {
                self.after(Tick::Tip, self.motion.dwell().as_millis() as u64);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // Freeze CPU / Memory / Network row ordering while the cursor is inside the pill so `× End` never jumps away.
        let over_stats = matches!(hit, Some((_, Slot::Pop, _))) && matches!(self.panel(), Some(What::Widget(Island::Cpu | Island::Memory | Island::Network)));
        if over_stats && !self.st.stats_pill_hovered {
            self.st.stats_pill_hovered = true;
            match self.panel() {
                Some(What::Widget(Island::Memory)) => {
                    self.st.frozen_proc_order = crate::views::widgets::ordered_top_processes(&self.st, true).into_iter().map(|p| p.exe.to_ascii_lowercase()).collect();
                }
                Some(What::Widget(Island::Cpu)) => {
                    self.st.frozen_proc_order = crate::views::widgets::ordered_top_processes(&self.st, false).into_iter().map(|p| p.exe.to_ascii_lowercase()).collect();
                }
                Some(What::Widget(Island::Network)) => {
                    self.st.frozen_net_order = crate::views::widgets::ordered_network_apps(&self.st).into_iter().map(|a| a.exe.to_ascii_lowercase()).collect();
                }
                _ => {}
            }
        } else if !over_stats && self.st.stats_pill_hovered {
            self.st.stats_pill_hovered = false;
            self.st.frozen_proc_order.clear();
            self.st.frozen_net_order.clear();
            if matches!(self.panel(), Some(What::Widget(Island::Cpu | Island::Memory | Island::Network))) {
                self.dirty |= topic::VIEW;
            }
        }
        if matches!(hit, Some((_, Slot::Tip, _))) {
            if let Some(m) = &mut self.st.app_mixer {
                m.until = Instant::now() + Duration::from_millis(1600);
            }
        } else if matches!(was, Some((_, Slot::Tip, _))) {
            if let Some(m) = &mut self.st.app_mixer {
                m.until = Instant::now() + Duration::from_millis(1000);
            }
        }
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(None, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(at.map(|a| a.0), self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, r)| (s.clone(), r));
        win::text_cursor(spot.as_ref().is_some_and(|(s, _)| matches!(s.role, Role::Field | Role::Text)));
        // Pointing chooses in the switcher only after the cursor has moved.
        if self.panel() == Some(&What::Switcher) && self.switch_cursor.is_none() {
            self.select_switcher_act(spot.as_ref().map(|(s, _)| &s.act));
        }
        let peek_win = if matches!(self.panel(), Some(What::Windows(_))) {
            match spot.as_ref().map(|(s, _)| &s.act) {
                Some(Act::Window(w)) => Some(*w),
                _ => None,
            }
        } else {
            None
        };
        self.hover_peek(peek_win);
        self.previews(hit, spot.map(|(s, _)| (s.act, s.tip)));
    }

    /// Map a hovered switcher spot's action to its selectable index (supports single windows, StageFlow groups, and paired window groups).
    fn select_switcher_act(&mut self, act: Option<&Act>) {
        let hit_i = match act {
            Some(Act::Window(w) | Act::CloseWindow(w)) => {
                if self.st.stage_switcher_active() {
                    self.st.switch_stages.iter().position(|s| matches!(s, SwitchStage::Floating(h) if h == w))
                } else {
                    self.st.switch.iter().position(|x| x == w)
                }
            }
            Some(Act::StageSwitch(_, gid) | Act::StageCloseGroup(gid)) if self.st.stage_switcher_active() => {
                self.st.switch_stages.iter().position(|s| matches!(s, SwitchStage::Group { group_id, .. } if group_id == gid))
            }
            Some(Act::Pair(a, b)) if !self.st.stage_switcher_active() => self.st.switcher_pairs().iter().position(|p| p.same_windows(*a, *b)).map(|k| self.st.switch.len() + k),
            _ => None,
        };
        if let Some(i) = hit_i.filter(|i| *i != self.st.selected) {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }

    /// Tooltips, and pictures of an app's windows when pointing at it.
    fn previews(&mut self, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<(Act, Option<String>)>) {
        if self.carry.is_some() {
            return self.carry_over();
        }
        self.hide_tip();
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if calling { 1000 } else { 450 };
        let windows = match &spot {
            Some((Act::App(id), _)) if matches!(hit, Some((_, Slot::Bar(_), _))) => {
                let mon = hit.and_then(|h| self.index(h.0)).map(|i| self.screens[i].m.id).unwrap_or(self.st.primary_monitor);
                (!self.st.windows_on(id, mon).is_empty()).then(|| id.clone())
            }
            _ => None,
        };
        let wants_tip = spot.as_ref().is_some_and(|s| s.1.is_some());
        let dots = hit.is_some_and(|h| self.on_dots(h));
        if dots {
            let wait = self.motion.dwell().as_millis() as u64;
            match hit.and_then(|h| self.index(h.0)) {
                // It floats beside them, so nothing else says that they belong together.
                Some(n) if self.box_open(n) => self.cancel(Tick::Unhover),
                _ if self.dots_shut => {}
                // From an app to the dots without waiting.
                _ if self.soft => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, wait.min(60));
                }
                _ if self.shown.panel.is_none() => self.after(Tick::Tip, if calling { wait.max(450) } else { wait }),
                _ => {}
            }
        } else if self.soft {
            let over_it = matches!(
                hit,
                Some((_, s, _)) if s == Slot::Pop
                    || matches!(s, Slot::Bar(i) if self.shown.panel.as_ref().is_some_and(|p| crate::overlay::grows_from(&self.st, &p.what, p.monitor) == Some(i)))
            );
            match (&windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                // From one app to the next without waiting.
                (Some(_), Some(What::Windows(_) | What::Widget(Island::Apps))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 60);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 140),
            }
            if windows.is_none() && wants_tip {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && matches!(spot, Some((Act::Open(What::Shot), _))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() || windows.is_none() && wants_tip {
            self.after(Tick::Tip, rest);
        }
    }
    /// Whether this is the button with the dots.
    fn on_dots(&self, hit: (isize, Slot, Option<Place>)) -> bool {
        let (win, slot @ Slot::Bar(_), Some(place)) = hit else { return false };
        self.index(win).and_then(|n| self.screens[n].spot(slot, place)).is_some_and(|(s, _)| matches!(s.act, Act::Toggle(What::Widget(Island::Apps))))
    }
    pub(crate) fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let (Act::Toggle(What::Widget(Island::Apps)), Slot::Bar(_)) = (&s.act, slot) {
            if !self.dots_shut && !self.box_open(n) && (self.soft || self.shown.panel.is_none()) {
                self.open_soft(What::Widget(Island::Apps), mon, r);
            }
            return;
        }
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if !self.st.windows_on(id, mon).is_empty() {
                if self.soft || self.shown.panel.is_none() {
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            // One that only the pointer holds open makes way, unless this is something on it.
            if self.soft && self.panel_slot() != Some(slot) {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
            self.dirty |= topic::VIEW;
        }
    }

    fn press(&mut self, h: isize, button: Button, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        if n == DESK {
            // What is open on the bar closes when somebody clicks elsewhere, except a pinned Preview.
            if self.panel().is_some_and(crate::app::closes_on_blur) && !(self.panel() == Some(&What::Preview) && self.st.preview_pinned) {
                self.close(false);
            }
            self.desk_active = true;
        }
        if matches!(self.grab, Grab::Window | Grab::Island(..) | Grab::Folded(..) | Grab::Edge(..)) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it. The right button on the bar asks
            // for the menu of another pill, though, and gets it.
            if button != Button::Right || !matches!(hit, Some((Slot::Bar(_), _))) {
                return;
            }
        }
        let Some((slot, place)) = hit else { return };
        if slot == Slot::Desktop {
            if button == Button::Left {
                win::capture(Some(h));
                self.grab = Grab::Desktop(h);
            }
            return;
        }
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            if button == Button::Left && self.edge_at(n, slot, x, y).is_some() {
                win::capture(Some(h));
                self.take_edge(n, slot, x, y);
                return;
            }
            // On an empty part of the bar the right button still means the bar's menu.
            let inside = self.in_folder(slot).then_some(self.st.active_folder).flatten().map(|root| self.st.folder_shown(root));
            if let Some(id) = inside.filter(|_| button == Button::Right) {
                self.open_menu(What::Menu(Menu::FolderInside(id)), self.screens[n].m.id, x, y);
            } else if self.is_island(n, slot) && button == Button::Right {
                let menu = self.menu_of(n, slot);
                self.open_menu(What::Menu(menu), self.screens[n].m.id, x, y);
            } else {
                self.set_field(self.home_field());
            }
            return;
        };
        let place = place.unwrap();
        // A tray right-click hands focus over on release, after the click is confirmed.
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        if button == Button::Right && !win::held(VK_SHIFT) {
            if let Act::Open(What::Menu(Menu::App(id))) = &spot.alt {
                self.prefetch_app_menu(id);
            }
        } else if button == Button::Left {
            self.cancel_app_menu();
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && (button == Button::Left && matches!(spot.act, Act::Field(_) | Act::AskText(_)) || button == Button::Right && slot == Slot::Pop) {
            self.keep_open(h);
        }
        if button == Button::Left && slot != Slot::Menu && !matches!(spot.act, Act::AskText(_)) {
            self.ask_mark(None);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::AskText(t), Button::Left) => self.take_said(n, *t, slot, place, (x, y)),
            (Act::Slide(s), Button::Left) => {
                let thick = spot.r.h > 26.0;
                // Held from the start, so that it does not set out slowly for the pointer.
                self.st.sliding = Some((s.clone(), slide_value(s, r, thick, x, y)));
                self.slide_on();
                Grab::Slide(s.clone(), r, thick)
            }
            (Act::Field(f), Button::Left) => {
                if matches!(slot, Slot::Banner(_)) && !self.run.hands_off {
                    win::focus(h);
                }
                self.set_field(Some(*f));
                let now = Instant::now();
                let clicks = match self.last_text_click {
                    Some((t, pf, px, c)) if pf == *f && t.elapsed() < Duration::from_millis(450) && (x - px).abs() < 6.0 => (c % 3) + 1,
                    _ => 1,
                };
                self.last_text_click = Some((now, *f, x, clicks));
                self.place_caret(n, slot, *f, (x, y), win::held(VK_SHIFT));
                if clicks == 2 {
                    if let Some(t) = self.st.drafts.get_mut(f) {
                        t.select_word();
                        self.dirty |= topic::EDIT;
                    }
                    Grab::None
                } else if clicks == 3 {
                    if let Some(t) = self.st.drafts.get_mut(f) {
                        t.select_all();
                        self.dirty |= topic::EDIT;
                    }
                    Grab::None
                } else {
                    Grab::Text(*f, slot)
                }
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                Grab::Press { win: h, slot, place, label: spot.label.clone(), button, x, y, drag: spot.drag.clone(), take: spot.take.clone() }
            }
        };
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)))?;
            match s.page.spot(place).and_then(|p| p.pic.clone()) {
                Some(key) => s.page.poke(cx, &key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn release(&mut self, h: isize, button: Button, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            self.moved(h, sx, sy);
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, label, button: b, .. } if win == h && b == button => self.pressed(n, slot, place, &label, button, (x, y)),
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(..) => self.drop_app(n),
            Grab::PillApp(_, slot) => {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.page.held = None);
                self.dirty |= topic::VIEW;
            }
            Grab::StartApp(_, slot) => {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.page.held = None);
                self.dirty |= topic::SEARCH;
            }
            Grab::FolderEntry(_, slot) => self.drop_folder_entry(slot, true),
            Grab::Island(..) => self.drop_island(Some(n)),
            Grab::Folded(..) => self.drop_button(),
            Grab::Edge(e) => self.drop_edge(n, e),
            Grab::Banner { seq, width, dx, .. } => {
                if dx > width * 0.28 {
                    let at = At { monitor, slot: Slot::Banner(0), from: Rect::default(), x, y };
                    self.act(Act::ToastDismiss(seq), at);
                } else {
                    self.screens[n].snap_banner(seq, self.motion);
                }
            }
            Grab::QuickControl { .. } => {
                self.st.quick_drag = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Tray { before, over, .. } => {
                for s in &mut self.screens {
                    let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Status), |_, surf| {
                        surf.page.held = None;
                        surf.page.held_at.set(None);
                    });
                    s.let_go(self.motion, !over);
                }
                if self.st.cfg.bar.pinned_tray != before {
                    self.keep_config();
                }
                self.dirty |= topic::TRAY | topic::VIEW;
            }
            Grab::Window => self.drop_window(),
            Grab::Desktop(win) if win == h && button == Button::Left && self.screens[n].desktop_rect(&self.st).is_some_and(|r| r.contains(x, y)) => {
                let at = At { monitor, slot: Slot::Desktop, from: Rect::default(), x, y };
                self.act(Act::ShowDesktop, at);
            }
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.number_of(monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button came up again where it went down.
    fn pressed(&mut self, n: usize, slot: Slot, place: Place, label: &str, button: Button, (x, y): (f32, f32)) {
        self.squeeze(n, slot, false);
        self.feel(n, slot, place, None);
        let hit = self.screens[n].hit(&self.st, x, y);
        let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        // The page may have changed in the meantime; then this is a different button.
        if hit != Some((slot, Some(place))) || spot.label != label {
            return;
        }
        let at = At { monitor: self.screens[n].m.id, slot, from, x, y };
        match button {
            // As on the taskbar of Windows.
            Button::Left => {
                if let Some(act) = with_keys(spot.act, win::held(VK_SHIFT), win::held(VK_CONTROL)) {
                    self.act(act, at);
                }
            }
            Button::Right => {
                // The menu is about this one, so the card next to the results should be too.
                if let Act::Result(i) = spot.act {
                    self.st.selected = i;
                    self.dirty |= topic::SEARCH;
                }
                let act = match (&spot.alt, slot) {
                    (Act::Open(What::Menu(Menu::App(id))), _) if win::held(VK_SHIFT) => match self.windows_of(id) {
                        v if v.is_empty() => spot.alt,
                        v => Act::Open(What::Menu(Menu::Windows(v))),
                    },
                    (Act::None, _) if self.is_island(n, slot) => Act::Open(What::Menu(self.menu_of(n, slot))),
                    (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => match self.st.tray.get(*i) {
                        Some(t) => Act::Open(What::Menu(Menu::Tray(smooth_platform::tray::owner_pid(t), t.pin_key()))),
                        None => spot.alt,
                    },
                    _ => spot.alt,
                };
                self.act(act, at);
            }
            Button::Middle => match spot.act {
                Act::App(id) => self.act(Act::NewWindow(id), at),
                Act::Window(w) => self.act(Act::CloseWindow(w), at),
                Act::Tray(i) => self.tray_icon(i, at, smooth_platform::tray::Click::Middle),
                _ => {}
            },
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(_, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n);
                }
            }
            Grab::FolderEntry(_, slot) => self.drop_folder_entry(slot, false),
            Grab::Island(..) => self.drop_island(None),
            Grab::Folded(..) => self.drop_button(),
            Grab::Edge(e) => {
                win::edge_cursor(false);
                if let Some(n) = self.screens.iter().position(|s| s.island(e.island).is_some()) {
                    self.drop_edge(n, e);
                }
            }
            Grab::Banner { seq, win, .. } => {
                if let Some(n) = self.index(win) {
                    self.screens[n].snap_banner(seq, self.motion);
                }
            }
            Grab::QuickControl { .. } => {
                self.st.quick_drag = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Tray { before, .. } => {
                for s in &mut self.screens {
                    let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Status), |_, surf| surf.page.held = None);
                    s.let_go(self.motion, true);
                }
                self.st.cfg.bar.pinned_tray = before;
                self.dirty |= topic::TRAY | topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::PillApp(_, slot) => {
                for s in &mut self.screens {
                    let _ = s.with(&self.st, self.motion, slot, |_, s| s.page.held = None);
                }
                self.dirty |= topic::VIEW;
            }
            Grab::StartApp(_, slot) => {
                for s in &mut self.screens {
                    let _ = s.with(&self.st, self.motion, slot, |_, s| s.page.held = None);
                }
                self.dirty |= topic::SEARCH;
            }
            Grab::Text(..) | Grab::Said(..) | Grab::Desktop(..) => {}
        }
    }

    /// Bring what the slider sets to where the pointer has taken it.
    pub fn slide_on(&mut self) {
        self.cancel(Tick::Slide);
        if let Some((s, v)) = self.st.sliding.clone() {
            self.slid = Some(Instant::now());
            self.slide_to(&s, v);
        }
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                let v = (v * 50.0).round() / 50.0;
                let muted = v <= 0.001;
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe.eq_ignore_ascii_case(exe)) {
                    x.volume = v;
                    x.muted = muted;
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::AppMixer(exe) => {
                let v = (v * 50.0).round() / 50.0;
                let muted = v <= 0.001;
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe.eq_ignore_ascii_case(exe)) {
                    x.volume = v;
                    x.muted = muted;
                }
                if let Some(m) = self.st.app_mixer.as_mut() {
                    m.volume = v;
                    m.muted = muted;
                    m.until = Instant::now() + Duration::from_millis(1600);
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND | topic::VIEW;
            }
            Slide::Brightness(m) => {
                for x in self.st.screens.iter_mut().filter(|x| x.monitor == *m) {
                    x.level = v;
                }
                let _ = self.to.light.send(smooth_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Seek => {
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.sought = Some(t.title.clone());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::PreviewSeek => {
                let pos = (self.st.preview_media_dur as f64 * v as f64).round() as u64;
                self.st.preview_media_pos = pos;
                self.preview_media_send(smooth_platform::preview_media::MediaCmd::Seek(v));
                self.dirty |= topic::VIEW;
            }
            Slide::PreviewVolume => {
                self.st.preview_media_vol = v;
                if self.st.preview_media_muted && v > 0.0 {
                    self.st.preview_media_muted = false;
                }
                self.preview_media_send(smooth_platform::preview_media::MediaCmd::SetVolume(v));
                self.dirty |= topic::VIEW;
            }
            Slide::FilmSeek | Slide::FilmZoom | Slide::FilmX | Slide::FilmY | Slide::FilmVolume => self.film_slide(s, v),
            Slide::PillSize => self.set_bar(move |f| f.pill_size = 0.8 + 0.55 * v),
            Slide::Corners => self.set(|c| c.look.corners = (v * 20.0).round() / 20.0),
            Slide::Tint => self.set(|c| c.look.tint = (0.15 + 0.85 * v).clamp(0.15, 1.0)),
            Slide::Shutdown => {
                // What was typed no longer counts.
                self.st.drafts.remove(&Field::Shutdown);
                if self.st.field == Some(Field::Shutdown) {
                    self.st.field = None;
                }
                self.st.shutdown_pick = smooth_core::shutdown::from_slider(v);
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Slide::KeepAwake => {
                self.st.drafts.remove(&Field::KeepAwake);
                if self.st.field == Some(Field::KeepAwake) {
                    self.st.field = None;
                }
                self.st.keep_awake_pick = smooth_core::shutdown::from_slider(v);
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Slide::FanSpeed(_) | Slide::CurveHeat(_) | Slide::CurveSpeed(_) | Slide::FanGuard | Slide::WarnCpu | Slide::WarnGpu => self.fan_slide(s.clone(), v),
            Slide::GestureDistance => {
                let (a, b) = smooth_core::gestures::GestureConfig::DISTANCE;
                self.set(|c| c.gestures.distance = (a + (b - a) * v).round());
            }
            Slide::GestureTap => {
                let (a, b) = smooth_core::gestures::GestureConfig::TAP;
                self.set(|c| c.gestures.tap = a + ((b - a) as f32 * v / 10.0).round() as u32 * 10);
            }
            Slide::Gap => self.set_bar(move |f| f.gap = (MAX_GAP * v).round()),
            Slide::EdgeGap => self.set_bar(move |f| f.edge_gap = (smooth_core::config::MAX_EDGE_GAP * v).round()),
            Slide::ColorHue(kind) | Slide::ColorSat(kind) | Slide::ColorLit(kind) => {
                let base = match kind {
                    ColorKind::Accent => smooth_core::color::Color::parse(&self.st.cfg.look.accent).unwrap_or(self.st.accent),
                    ColorKind::Glass => smooth_core::color::Color::parse(&self.st.cfg.look.glass_colour).unwrap_or(self.st.pal.solid),
                };
                let (mut h, mut sat, mut lit) = self.st.picker_hsl[kind.index()].unwrap_or_else(|| base.hsl());
                match s {
                    Slide::ColorHue(_) => h = (v * 360.0).clamp(0.0, 359.5),
                    Slide::ColorSat(_) => sat = v.clamp(0.0, 1.0),
                    Slide::ColorLit(_) => lit = v.clamp(0.02, 0.98),
                    _ => {}
                }
                self.st.picker_hsl[kind.index()] = Some((h, sat, lit));
                let hex = smooth_core::color::Color::from_hsl(h, sat, lit).hex();
                match kind {
                    ColorKind::Accent => self.set(|c| c.look.accent = hex),
                    ColorKind::Glass => self.set(|c| c.look.glass_colour = hex),
                }
            }
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        if self.waiting(Tick::Slide) {
            self.slide_on();
        }
        self.st.sliding = None;
        self.dirty |= topic::SOUND | topic::MEDIA | topic::VIEW;
        // What was reported before the last value was set is still on its way.
        self.later(Tick::Slid, 250);
        if matches!(s, Slide::App(_)) {
            self.long(smooth_core::habits::Habit::Volume);
        }
        // A song is moved once, when the finger lifts.
        if let (Slide::Seek, Some(t)) = (s, &self.st.track) {
            let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(t.position));
        }
        // Flush Match Windows once after an accent/glass slider drag ends (never at 30 Hz during drag!).
        if matches!(s, Slide::ColorHue(_) | Slide::ColorSat(_) | Slide::ColorLit(_)) && self.st.cfg.look.match_win.enabled {
            self.sync_match_windows(true);
        }
    }

    /// Whether the box with the apps that have no room on the bar is open on this screen.
    fn box_open(&self, n: usize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.what == What::Widget(Island::Apps) && p.monitor == self.screens[n].m.id)
    }
    fn drag_app(&mut self, n: usize, x: f32, y: f32) {
        let Grab::App(c, _) = &self.grab else { return };
        let (id, mut row) = (c.id.clone(), c.row.clone());
        // Resting on the button with the dots opens the box.
        let dots = self.screens[n].surface(Slot::Bar(Island::Apps)).and_then(|s| {
            let p = s.page.out.spots.iter().find(|p| matches!(p.act, Act::Toggle(What::Widget(Island::Apps))))?;
            Some(p.r.offset(s.rect.x, s.rect.y)).filter(|r| r.contains(x, y))
        });
        if dots.is_some() && !self.box_open(n) {
            self.open(What::Widget(Island::Apps), Some(self.screens[n].m.id), dots);
        }
        let (scale, both, vertical) = (self.screens[n].scale, self.box_open(n), self.st.face(self.screens[n].m.id).edge.vertical());
        for slot in [Slot::Bar(Island::Apps), Slot::Pop].into_iter().take(1 + both as usize) {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| {
                s.page.held = Some(id.clone());
                if both {
                    s.let_out();
                    s.page.carry_to(&id, (x - s.rect.x, y - s.rect.y), scale)
                } else if vertical {
                    s.page.carry_y(&id, y - s.rect.y, scale)
                } else {
                    s.page.carry(&id, x - s.rect.x, scale)
                }
            });
        }
        // The others make room.
        let now: Vec<String> = self.st.dock_on(self.screens[n].m.id).iter().map(|t| t.id.clone()).collect();
        if now.len() != row.len() || now.iter().any(|a| !row.contains(a)) {
            // One was opened or closed in the meantime.
            row.clone_from(&now);
            if let Grab::App(c, _) = &mut self.grab {
                c.row.clone_from(&now);
            }
        }
        let places = |slot: Slot| -> Option<(Rect, Vec<(f32, f32)>)> {
            let s = self.screens[n].surface(slot)?;
            Some((s.rect, s.page.out.spots.iter().filter(|p| p.drag.is_some()).map(|p| (p.r.cx() + s.rect.x, p.r.cy() + s.rect.y)).collect()))
        };
        let (Some((bar, on)), Some(at), Some(from)) = (places(Slot::Bar(Island::Apps)), now.iter().position(|a| *a == id), row.iter().position(|a| *a == id)) else { return };
        let rest = both.then(|| places(Slot::Pop)).flatten();
        let near = |v: &[(f32, f32)]| (0..v.len()).min_by(|a, b| (v[*a].0 - x).hypot(v[*a].1 - y).total_cmp(&(v[*b].0 - x).hypot(v[*b].1 - y)));
        let seen = on.len();
        let to = match rest {
            Some((r, places)) if r.contains(x, y) => near(&places).map(|i| seen + i),
            // It is on the bar, or comes to it.
            _ if at < seen && vertical => (0..seen).min_by(|a, b| (on[*a].1 - y).abs().total_cmp(&(on[*b].1 - y).abs())),
            _ if at < seen => (0..seen).min_by(|a, b| (on[*a].0 - x).abs().total_cmp(&(on[*b].0 - x).abs())),
            _ if bar.inset(-8.0, -8.0).contains(x, y) => near(&on),
            _ => None,
        };
        let Some(to) = to else { return };
        smooth_core::tasks::trade(&mut row, seen, from, to);
        if row != now {
            smooth_core::tasks::rearrange(&mut self.st.order, &row);
            // No window came or went, so there is no need to ask Windows for all of them.
            let order = &self.st.order;
            self.st.tasks.sort_by_key(|t| order.iter().position(|o| *o == t.id).unwrap_or(order.len()));
            self.dirty |= topic::APPS;
        }
    }
    /// Among the pinned ones it takes its place, and an app that was not pinned is from then on.
    fn drag_pill_app(&mut self, n: usize, x: f32) {
        let Grab::PillApp(key, slot) = &self.grab else { return };
        let (key, slot, scale) = (key.clone(), *slot, self.screens[n].scale);
        let at = self.st.strip_at.min(crate::views::home::strip_end(&self.st));
        let to = self.screens[n].with(&self.st, self.motion, slot, |_, s| {
            s.let_out();
            s.page.held = Some(key.clone());
            let _ = s.page.carry(&key, x - s.rect.x, scale);
            s.page.out.strip.map(|(r, w)| at + ((x - s.rect.x - r.x) / w).floor().max(0.0) as usize)
        });
        let (Some(Some(to)), Some(id)) = (to, key.strip_prefix(PILL_APP)) else { return };
        let mut pins = self.st.cfg.home.app_pins.clone();
        let was = pins.iter().position(|p| p == id);
        if was.is_none() && to >= pins.len().max(1) {
            return;
        }
        pins.retain(|p| p != id);
        pins.insert(to.min(pins.len()), id.to_string());
        if pins != self.st.cfg.home.app_pins {
            self.set_dragged(topic::VIEW | topic::APPS, |c| c.home.app_pins = pins);
        }
    }
    /// Rearrange a pinned app in Start by dragging it over another pinned tile.
    fn drag_start_app(&mut self, n: usize, x: f32, y: f32) {
        let Grab::StartApp(key, slot) = &self.grab else { return };
        let (key, slot) = (key.clone(), *slot);
        let Some(id) = key.strip_prefix(START_APP).map(str::to_string) else { return };
        let target_id = self.screens[n].with(&self.st, self.motion, slot, |_, s| {
            let (bx, by) = s.page.body_point(x - s.rect.x, y - s.rect.y)?;
            s.page
                .body_spots()
                .iter()
                .filter_map(|p| p.drag.as_deref()?.strip_prefix(START_APP).map(|aid| (aid, p.r)))
                .min_by(|(_, a), (_, b)| {
                    let da = (bx - a.cx()).hypot(by - a.cy());
                    let db = (bx - b.cx()).hypot(by - b.cy());
                    da.total_cmp(&db)
                })
                .map(|(aid, _)| aid.to_string())
        });
        let Some(Some(target_id)) = target_id else { return };
        if target_id == id {
            return;
        }
        let mut pins = crate::views::start::pinned(&self.st);
        let (Some(from), Some(to)) = (pins.iter().position(|p| p == &id), pins.iter().position(|p| p == &target_id)) else {
            return;
        };
        if from != to {
            smooth_core::layout::move_item(&mut pins, from, to);
            self.set_dragged(topic::SEARCH | topic::APPS, |c| c.bar.start_pins = Some(pins));
            crate::search::pins_changed(&mut self.st);
        }
    }
    /// The pointer has rested on a folder in the menu.
    /// Whether the open folder is there: in its island, or floating where that has no room.
    fn in_folder(&self, slot: Slot) -> bool {
        let Some(p) = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::FolderMenu(_))) else { return false };
        self.screen(p.monitor).and_then(|s| s.surface(slot)).is_some_and(|s| s.what == p.what)
    }
    /// Among the others it takes the place of the one under the pointer. In the middle of a folder, or on the way
    /// back, it would go in there instead.
    fn drag_folder_entry(&mut self, n: usize, x: f32, y: f32) {
        use smooth_core::folders::{is_within, move_entry, EntryId};
        let (Grab::FolderEntry(key, slot), Some(What::FolderMenu(root))) = (&self.grab, self.panel()) else { return };
        let (key, slot, root, scale) = (key.clone(), *slot, *root, self.screens[n].scale);
        let Some(id) = crate::views::folders::entry_of(&key) else { return };
        let under = self.screens[n].with(&self.st, self.motion, slot, |_, s| {
            let (x, y) = (x - s.rect.x, y - s.rect.y);
            s.let_out();
            s.page.held = Some(key.clone());
            let _ = s.page.carry_to(&key, (x, y), scale);
            s.page.out.spots.iter().find(|p| p.r.contains(x, y)).map(|p| (p.act.clone(), p.drag.clone(), ((x - p.r.x) / p.r.w, (y - p.r.y) / p.r.h)))
        });
        let ctx = self.screens[n].ctx;
        let Some(page) = crate::views::folders::menu_page(&self.st, &ctx, root) else { return };
        let (folder, slice, per_page, grid) = (page.folder.id, page.slice, page.per_page, page.cols.is_some());
        let order: Vec<EntryId> = page.entries.iter().map(|e| e.id()).collect();
        let Some(from) = order.iter().position(|e| *e == id) else { return };
        let (mut into, mut to) = (None, None);
        match under.flatten() {
            Some((Act::FolderPage(p), ..)) if p != slice.page => {
                self.st.folder_page = p;
                to = Some(p * per_page);
            }
            Some((Act::FolderEnter(back), None, _)) => into = Some(back),
            Some((_, Some(other), at)) if other != key => {
                let place = crate::views::folders::entry_of(&other).and_then(|o| order.iter().position(|e| *e == o));
                let along = if grid { at.0 } else { at.1 };
                match (place, crate::views::folders::entry_of(&other)) {
                    // Only past the middle of a folder, or nothing could ever be dropped into it.
                    (Some(at), Some(EntryId::Folder(f))) => {
                        if along > 0.75 && at > from || along < 0.25 && at < from {
                            to = Some(at);
                        } else if (0.2..=0.8).contains(&along) {
                            into = Some(f);
                        }
                    }
                    (at, _) => to = at,
                }
            }
            _ => {}
        }
        // Not into itself or what is in it.
        let into = into.filter(|f| !matches!(id, EntryId::Folder(own) if is_within(&self.st.folders, *f, own)));
        if into != self.st.folder_into {
            self.st.folder_into = into;
            self.dirty |= topic::VIEW;
        }
        if to.is_some_and(|to| move_entry(&mut self.st.folders, folder, id, to)) {
            self.st.folder_selected = None;
            self.folders_changed();
        }
    }
    fn drop_folder_entry(&mut self, slot: Slot, done: bool) {
        let (into, key) = (self.st.folder_into.take(), self.screens.iter_mut().find_map(|s| s.with(&self.st, self.motion, slot, |_, s| s.page.held.take()).flatten()));
        self.dirty |= topic::VIEW;
        let (Some(What::FolderMenu(root)), Some(id)) = (self.panel(), key.and_then(|k| crate::views::folders::entry_of(&k))) else { return };
        let folder = self.st.folder_shown(*root);
        if into.filter(|_| done).is_some_and(|to| smooth_core::folders::move_into(&mut self.st.folders, folder, id, to)) {
            self.folders_changed();
        }
    }
    fn drop_app(&mut self, n: usize) {
        for slot in [Slot::Bar(Island::Apps), Slot::Pop] {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.page.held = None);
        }
        self.dirty |= topic::APPS;
        if self.soft {
            // Then the box goes, unless the pointer is still in it.
            self.after(Tick::Unhover, 400);
        }
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    fn drag_quick(&mut self, n: usize, slot: Slot, ctrl: smooth_core::config::Control, grab: (f32, f32), size: (f32, f32), (x, y): (f32, f32)) {
        let Some(s) = self.screens[n].surface(slot) else { return };
        let Some((bx, by)) = s.page.body_point(x - s.rect.x, y - s.rect.y) else { return };
        let ctx = self.screens[n].ctx;
        if self.st.quick_drag.replace(QuickDrag { ctrl, pos: (bx, by), grab }).is_none() {
            // It has just been taken: its place shows where it would go.
            self.dirty |= topic::VIEW;
        }
        let center = (bx - grab.0 + size.0 / 2.0, by - grab.1 + size.1 / 2.0);
        if let Some(target) = crate::views::quick::drop_index(&self.st, ctx, ctrl, center) {
            if let Some(from) = self.st.cfg.quick.controls.iter().position(|c| *c == ctrl) {
                if target != from {
                    // Not through `set`: that looks at every setting, in the middle of a drag.
                    let all = &mut self.st.cfg.quick.controls;
                    let item = all.remove(from);
                    all.insert(target.min(all.len()), item);
                    self.keep_config();
                    self.dirty |= topic::VIEW;
                }
            }
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.carry_card(cx, &what)
        });
    }

    /// The button has a place of its own on every screen, and the pill keeps its own. `x`: where its middle would be.
    fn drag_button(&mut self, n: usize, x: f32) {
        let s = &self.screens[n];
        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
        let (name, span, d) = (s.m.name.clone(), if vertical { s.ctx.h } else { s.ctx.w }, crate::views::bar::pill_h(&self.st, self.screens[n].m.id));
        self.shown.held = Some((crate::overlay::home_island(&self.st, self.screens[n].m.id), x));
        self.st.face_mut(self.screens[n].m.id).folds.insert(name, pin(x - d / 2.0, d, span, MARGIN));
        self.dirty |= topic::PLACE;
    }
    fn drop_button(&mut self) {
        self.shown.held = None;
        self.dirty |= topic::VIEW;
        self.keep_config();
    }

    /// `x`: where the middle of the island would be along the bar's main axis (horizontal X or vertical Y).
    fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((i, x));
        self.dirty |= topic::PLACE;
        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
        if self.st.face(self.screens[n].m.id).free {
            let (id, mut ctx) = (self.screens[n].m.id, self.screens[n].ctx);
            let new = self.st.glide.as_ref().is_none_or(|g| g.0 != id || g.1.who != i);
            if new {
                crate::layout::take(&mut self.st, &self.gfx.shared, ctx, i);
            }
            // It may have been a panel until now.
            let r = if new { crate::layout::islands(&self.st, &self.gfx.shared, &mut ctx).into_iter().find(|p| p.0 == i).map(|p| p.1) } else { self.screens[n].island(i) };
            let Some(r) = r else { return };
            let (span, len) = if vertical { (ctx.h, r.h) } else { (ctx.w, r.w) };
            let left = x - len / 2.0;
            let to = pull(left, len, span, MARGIN);
            let gap = self.st.face(self.screens[n].m.id).gap;
            if let Some((_, g)) = &mut self.st.glide {
                g.step(left, len, to.to, span, gap, MARGIN);
                self.shown.centred = (to.middle && g.to.is_some()).then_some(id);
            }
            return;
        }
        // Anti-jump hysteresis for wide pills: require crossing neighbor midpoint by >= 18 px before swapping order.
        let cur_idx = self.st.face(self.screens[n].m.id).order.iter().position(|o| *o == i).unwrap_or(0);
        let hyst = 18.0f32;
        let next = self.screens[n]
            .bar
            .iter()
            .filter(|b| {
                if b.0 == i {
                    return false;
                }
                let mid = if vertical { b.1.rect.cy() } else { b.1.rect.cx() };
                let b_idx = self.st.face(self.screens[n].m.id).order.iter().position(|o| *o == b.0).unwrap_or(0);
                if b_idx > cur_idx {
                    mid + hyst > x
                } else {
                    mid - hyst > x
                }
            })
            .min_by(|a, b| (if vertical { a.1.rect.y } else { a.1.rect.x }).total_cmp(&(if vertical { b.1.rect.y } else { b.1.rect.x })))
            .map(|b| b.0);
        let mut order = self.st.face(self.screens[n].m.id).order.clone();
        order.retain(|o| *o != i);
        let at = next.and_then(|k| order.iter().position(|o| *o == k)).unwrap_or(order.len());
        order.insert(at, i);
        if order != self.st.face(self.screens[n].m.id).order {
            let on = self.st.screen_name(self.screens[n].m.id).to_string();
            self.set_dragged(topic::PLACE, |c| c.bar.on_mut(&on).order = order);
        }
    }

    /// Only the dropped island gets a new place. Whoever steps aside for it, or for one that has grown, keeps
    /// its own and goes back there when there is room, and a narrow display does not move them on the others.
    fn drop_island(&mut self, n: Option<usize>) {
        let held = self.shown.held.take();
        if held.is_some() && n.is_some() {
            self.way("move");
        }
        self.shown.centred = None;
        self.dirty |= topic::VIEW;
        if self.st.glide.is_none() {
            return;
        }
        match n {
            Some(n) => {
                crate::layout::put_down(&mut self.st, &self.gfx.shared, self.screens[n].ctx);
                self.keep_config();
            }
            None => self.st.glide = None,
        }
    }

    /// Whether `(x, y)` is on an edge by which this pill can be resized, and whether that is the far one (right or bottom).
    /// For a place on a pill that has no menu of its own.
    fn menu_of(&self, n: usize, slot: Slot) -> Menu {
        match slot {
            Slot::Bar(Island::Folders) => Menu::FoldersBar,
            Slot::Bar(i) => crate::views::menu::of(&self.st, i, self.screens[n].m.id),
            _ => Menu::Home,
        }
    }
    /// Drag a tray icon between Control Center and the Status pill on the bar (Bottom, Top, Left, or Right).
    /// Renders a GPU floating glass badge with velocity lean (`Overlay::hold`) and boundary hysteresis so
    /// sibling GPU `Sprite` icons glide smoothly with zero choppiness.
    fn drag_tray(&mut self, n: usize, key: &str, x: f32, y: f32) {
        let calm = self.motion.flight().is_zero();
        let cur_at = self.last;
        let mut was_over = false;
        let mut lean_now = 0.0f32;
        if let Grab::Tray { at, when, speed, lean, over, .. } = &mut self.grab {
            was_over = *over;
            let secs = when.elapsed().as_secs_f32().max(0.001);
            *speed += ((cur_at.0 - at.0) as f32 / secs - *speed) * (secs / 0.05).min(1.0);
            let target_lean = if calm { 0.0 } else { (*speed * -0.006).clamp(-10.0, 10.0) };
            if (target_lean - *lean).abs() > 1.0 {
                *lean = target_lean;
            }
            (*at, *when) = (cur_at, Instant::now());
            lean_now = *lean;
        }
        if let Grab::Tray { look, .. } = &self.grab {
            let look = look.clone();
            for s in &mut self.screens {
                let _ = s.hold(self.motion, &look, (34.0, 34.0), cur_at, lean_now);
            }
        }
        let r = if self.is_island(n, Slot::Bar(Island::Status)) {
            self.screens[n].island(Island::Status)
        } else {
            let mut ctx = self.screens[n].ctx;
            crate::layout::islands(&self.st, &self.gfx.shared, &mut ctx).into_iter().find(|(i, _)| *i == Island::Status).map(|(_, r)| r)
        };
        let Some(r) = r else { return };
        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
        // Narrow the pinned-tray drop region to the actual tray sub-zone of the Status pill so dragging
        // sideways onto the Quick Settings icons (Control Center) or outside the tray strip smoothly unpins it!
        let pinned_n = crate::views::bar::pinned_tray_indices(&self.st).len().max(1);
        let pad = if was_over { 18.0 } else { 14.0 };
        let (tray_x0, tray_y0, over_status) = if vertical {
            let y0 = r.y + 8.0;
            let y1 = y0 + (pinned_n as f32 * 28.0).max(34.0);
            let over = x >= r.x - pad && x <= r.right() + pad && y >= y0 - pad && y <= y1 + pad;
            (r.x, y0, over)
        } else {
            // Estimate exact left offset of pinned tray icons (after Weather + Keyboard indicator if shown).
            let mut left = r.x + 6.0;
            if self.st.cfg.weather.show_on_bar && self.st.weather.is_some() {
                left += 62.0;
            }
            if smooth_core::kbd::active(&self.st.kbd_layouts, self.st.kbd_current).is_some() {
                left += 38.0;
            }
            let tray_w = (pinned_n as f32 * 28.0).max(36.0);
            let right = (left + tray_w).min(r.right() - 72.0).max(left + 32.0);
            let over = x >= left - pad && x <= right + (if was_over { 8.0 } else { pad }) && y >= r.y - pad && y <= r.bottom() + pad;
            (left, r.y, over)
        };
        let _ = tray_y0;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Status), |_, surf| {
            surf.page.held_at.set(Some((x - r.x, y - r.y)));
        });
        if let Grab::Tray { over, .. } = &mut self.grab {
            *over = over_status;
        }
        let before = self.st.cfg.bar.pinned_tray.clone();
        if over_status {
            let mut list: Vec<String> = self.st.cfg.bar.pinned_tray.iter().filter(|k| k.as_str() != key).cloned().collect();
            let slot_sz = 28.0;
            let rel = if vertical { (y - (r.y + 8.0)).max(0.0) } else { (x - tray_x0).max(0.0) };
            let idx = ((rel / slot_sz).round() as usize).min(list.len());
            list.insert(idx, key.to_string());
            self.st.cfg.bar.pinned_tray = list;
        } else {
            self.st.cfg.bar.pinned_tray.retain(|k| k != key);
        }
        if self.st.cfg.bar.pinned_tray != before {
            self.dirty |= topic::TRAY | topic::VIEW;
        }
    }

    fn edge_at(&self, n: usize, slot: Slot, x: f32, y: f32) -> Option<bool> {
        if self.st.cfg.bar.locked {
            return None;
        }
        let Slot::Bar(i @ (Island::Apps | Island::Pill)) = slot else { return None };
        let r = self.screens[n].island(i).filter(|_| self.is_island(n, slot) && !self.screens[n].folded(&self.st))?;
        if self.st.face(self.screens[n].m.id).edge.vertical() {
            if y < r.y + EDGE {
                Some(false)
            } else {
                (y > r.bottom() - EDGE).then_some(true)
            }
        } else if x < r.x + EDGE {
            Some(false)
        } else {
            (x > r.right() - EDGE).then_some(true)
        }
    }
    fn take_edge(&mut self, n: usize, slot: Slot, x: f32, y: f32) {
        let (Slot::Bar(island), Some(right)) = (slot, self.edge_at(n, slot, x, y)) else { return };
        let Some(from) = self.screens[n].island(island) else { return };
        let vertical = self.st.face(self.screens[n].m.id).edge.vertical();
        let pos = if vertical { y } else { x };
        self.hide_tip();
        if self.panel().is_some_and(|p| !crate::overlay::in_the_middle(&self.st, p)) {
            self.close(false);
        }
        // The icons rest while the glass around them moves.
        self.point(n, None);
        win::edge_cursor_axis(true, vertical);
        if self.st.face(self.screens[n].m.id).free {
            crate::layout::settle(&mut self.st, &self.gfx.shared, self.screens[n].ctx);
        }
        self.grab = Grab::Edge(Edge { island, right, x: pos, from });
    }
    fn drag_edge(&mut self, n: usize, x: f32, y: f32) {
        let Grab::Edge(e) = self.grab else { return };
        let cur = if self.st.face(self.screens[n].m.id).edge.vertical() { y } else { x };
        let by = if e.right { cur - e.x } else { e.x - cur };
        crate::layout::resize(&mut self.st, &self.gfx.shared, self.screens[n].ctx, e.island, e.right, e.from, by);
        self.shown.sized = Some(e.island);
        self.dirty |= topic::VIEW;
    }
    fn drop_edge(&mut self, n: usize, e: Edge) {
        if self.shown.sized.take().is_none() {
            return;
        }
        self.way("resize");
        self.dirty |= topic::VIEW;
        self.keep_config();
        crate::layout::resized(&mut self.st, &self.gfx.shared, self.screens[n].ctx, e.island);
    }

    fn wheel(&mut self, h: isize, delta: i32, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let Some((slot, place)) = self.screens[n].hit(&self.st, x, y) else { return };
        if matches!(slot, Slot::Pop | Slot::Sheet)
            && self.panel() == Some(&What::Preview)
            && matches!(self.st.preview.as_ref().map(|p| &p.content), Some(smooth_core::preview::PreviewContent::Image { .. } | smooth_core::preview::PreviewContent::Pdf { .. }))
        {
            self.turned += delta;
            let steps = self.turned / 120;
            if steps != 0 {
                self.turned -= steps * 120;
                self.act(Act::PreviewZoom(steps), self.keyboard());
            }
            return;
        }
        if slot == Slot::Tip {
            if let Some(m) = self.st.app_mixer.clone() {
                self.turned += delta;
                let notches = self.turned / 120;
                if notches != 0 {
                    self.turned -= notches * 120;
                    let by = notches * 2;
                    let base = if m.muted && by > 0 { 0.0 } else { m.volume };
                    let next_v = ((((base * 100.0).round() + by as f32) / 2.0).round() * 2.0 / 100.0).clamp(0.0, 1.0);
                    let muted = next_v <= 0.001;
                    self.st.app_mixer_pending = Some((m.app.clone(), m.exe.clone(), m.from, m.monitor));
                    if let Some(cur) = self.st.app_mixer.as_mut() {
                        cur.volume = next_v;
                        cur.muted = muted;
                        cur.until = Instant::now() + Duration::from_millis(1600);
                    }
                    self.dirty |= topic::SOUND | topic::VIEW;
                    let _ = self.to.audio.send(audio::Cmd::StepApp(m.exe, by));
                }
                return;
            }
        }
        if slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.app_scroll_volume {
            if let Some((spot, from)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) {
                if let Act::App(id) = spot.act {
                    let exe = self
                        .st
                        .wins
                        .iter()
                        .find(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == &id) && !w.exe.is_empty())
                        .map(|w| w.exe.clone())
                        .or_else(|| self.st.app(&id).filter(|a| !a.target.is_empty()).map(|a| a.target.clone()));
                    if let Some(exe) = exe {
                        self.turned += delta;
                        let notches = self.turned / 120;
                        if notches != 0 {
                            self.turned -= notches * 120;
                            let by = notches * 2;
                            self.before_volume(&exe);
                            self.way("volume");
                            self.hide_tip();
                            if self.soft && matches!(self.panel(), Some(What::Windows(_))) {
                                self.close(false);
                            }
                            let monitor = self.screens[n].m.id;
                            self.st.app_mixer_pending = Some((id.clone(), exe.clone(), from, monitor));
                            // Shown at once, before Windows confirms it.
                            if let Some(m) = self.st.app_mixer.as_mut().filter(|m| m.app == id) {
                                let base = if m.muted && by > 0 { 0.0 } else { m.volume };
                                m.volume = ((((base * 100.0).round() + by as f32) / 2.0).round() * 2.0 / 100.0).clamp(0.0, 1.0);
                                m.muted = m.volume <= 0.001;
                                m.until = Instant::now() + Duration::from_millis(1600);
                                m.from = from;
                                m.monitor = monitor;
                                self.dirty |= topic::SOUND | topic::VIEW;
                            }
                            let _ = self.to.audio.send(audio::Cmd::StepApp(exe, by));
                        }
                        return;
                    }
                }
            }
        }
        let on_strip = self.screens[n].surface(slot).is_some_and(|s| s.page.out.strip.is_some_and(|(r, _)| r.inset(-20.0, 0.0).contains(x - s.rect.x, y - s.rect.y)));
        if on_strip {
            self.turned += delta;
            let steps = self.turned / 120;
            if steps != 0 {
                self.turned -= steps * 120;
                self.hide_tip();
                self.strip(-steps);
            }
            return;
        }
        let bar = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(Island::Pill | Island::Status)));
        if bar {
            // Fine wheels send many small steps.
            self.turned += delta;
            let steps = self.turned / 60;
            if steps != 0 {
                self.turned -= steps * 60;
                self.volume(steps);
            }
            return;
        }
        if self.in_folder(slot) {
            if let Some(What::FolderMenu(root)) = self.panel().cloned() {
                let slice = crate::views::folders::menu_page(&self.st, &self.screens[n].ctx, root).map(|p| p.slice);
                if let Some(slice) = slice.filter(|s| s.total_pages > 1) {
                    self.turned += delta;
                    let steps = self.turned / 120;
                    if steps != 0 {
                        self.turned -= steps * 120;
                        let next = smooth_core::folders::step_page(slice.page, -steps as isize, slice.total_pages);
                        if next != self.st.folder_page {
                            self.st.folder_page = next;
                            self.st.folder_selected = None;
                            self.dirty |= topic::VIEW;
                        }
                    }
                }
                return;
            }
        }
        let rolls = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            let rolls = s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)?;
            if rolls && !cx.motion.content_in().is_zero() {
                s.page.roll(cx, true)?;
            }
            Ok::<_, windows::core::Error>(rolls)
        });
        if !matches!(rolls, Some(Ok(true))) {
            return;
        }
        // About as long as it takes to come to rest.
        self.later(Tick::Rolled, self.motion.content_in().as_millis() as u64 + 90);
        self.hover = None;
        self.point(n, Some((x, y)));
        crate::uia::publish(self);
        self.point_clip();
    }
    fn scroll_panel(&mut self, by: f32) {
        let Some((n, slot)) = self.front() else { return };
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, by)
        });
        crate::uia::publish(self);
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    fn volume_shown(&mut self) {
        self.st.volume_until = Some(Instant::now() + Duration::from_millis(1500));
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        if self.at_desk() {
            return Some(Field::SettingsSearch);
        }
        match self.panel()? {
            What::Start => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            What::Run => Some(Field::Run),
            What::Emoji => Some(Field::Emoji),
            What::StartApps => Some(Field::PillApps),
            What::Shutdown => Some(Field::Shutdown),
            What::Widget(Island::KeepAwake) => Some(Field::KeepAwake),
            _ => None,
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            self.record_keys(None);
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    /// Which character of a text in the chat is at that point.
    fn said_at(&self, n: usize, t: Said, slot: Slot, place: Place, (x, y): (f32, f32)) -> Option<(usize, String)> {
        let (spot, r) = self.screens[n].spot(slot, place)?;
        if !matches!(spot.act, Act::AskText(s) if s == t) {
            return None;
        }
        let text = crate::views::start::said(&self.st, t)?.into_owned();
        let size = crate::views::start::size_of(t);
        Some((self.gfx.shared.char_in(&text, size, 400, r.w, (x - r.x, y - r.y)), text))
    }
    /// Pressed on a text in the chat: once to begin marking, twice for a word, three times for all of it.
    fn take_said(&mut self, n: usize, t: Said, slot: Slot, place: Place, (x, y): (f32, f32)) -> Grab {
        let Some((at, text)) = self.said_at(n, t, slot, place, (x, y)) else { return Grab::None };
        let clicks = match self.last_said_click {
            Some((when, s, px, py, c)) if s == t && when.elapsed() < Duration::from_millis(450) && (x - px).abs() < 6.0 && (y - py).abs() < 6.0 => (c % 3) + 1,
            _ => 1,
        };
        self.last_said_click = Some((Instant::now(), t, x, y, clicks));
        let mut b = TextBox::new(&text);
        b.place(at, false);
        match clicks {
            2 => b.select_word(),
            3 => b.select_all(),
            _ => {
                let from = self.st.ask_mark.filter(|m| m.0 == t && win::held(VK_SHIFT)).map_or(at, |m| m.1);
                self.ask_mark(Some((t, from, at)));
                return Grab::Said(t, slot, place);
            }
        }
        self.ask_mark(Some((t, b.anchor, b.caret)));
        Grab::None
    }
    fn mark_said(&mut self, n: usize, t: Said, slot: Slot, place: Place, (x, y): (f32, f32)) {
        // Past the edge the text comes along.
        let past = self.screens[n].surface(slot).and_then(|s| s.page.view().map(|v| v.offset(s.rect.x, s.rect.y))).map_or(0.0, |v| (y - v.bottom()).max(0.0) + (y - v.y).min(0.0));
        if past != 0.0 {
            self.scroll_panel(past.clamp(-NOTCH, NOTCH) * 0.5);
        }
        let Some((at, _)) = self.said_at(n, t, slot, place, (x, y)) else { return };
        if let Some((_, from, _)) = self.st.ask_mark.filter(|m| m.0 == t) {
            self.ask_mark(Some((t, from, at)));
        }
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, (x, y): (f32, f32), select: bool) {
        let Some((r, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.offset(s.rect.x, s.rect.y), q))) else { return };
        let left = r.x;
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if f.is_secret() { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(if f.lines().is_some() { sh.char_in(&shown, size, 400, r.w, (x - left, y - r.y)) } else { sh.char_at(&shown, size, 400, x - left) }, select);
        self.dirty |= topic::EDIT;
    }
    /// The keys that mean something else where there are several lines; `None` when this is not one of them.
    fn line_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Option<bool> {
        let most = f.lines()?;
        match k {
            VK_RETURN if ctrl => {
                self.submit(f);
                return Some(false);
            }
            VK_RETURN => self.st.drafts.entry(f).or_default().insert_lines("\n", most),
            VK_V if ctrl => match clipboard::read(self.link_host()) {
                Some(clipboard::Clip::Text(s)) => self.st.drafts.entry(f).or_default().insert_lines(&s, most),
                _ => return Some(false),
            },
            VK_UP | VK_DOWN | VK_HOME | VK_END if !(ctrl && matches!(k, VK_HOME | VK_END)) => {
                let (n, slot) = self.front()?;
                let (r, size) = self.screens[n].surface(slot)?.page.edit(f)?;
                let sh = self.gfx.shared.clone();
                let t = self.st.drafts.entry(f).or_default();
                let at = sh.caret_in(&t.text, size, 400, r.w, t.caret);
                let (x, y) = match k {
                    VK_UP => (at.x, at.y - at.h * 0.5),
                    VK_DOWN => (at.x, at.bottom() + at.h * 0.5),
                    VK_HOME => (0.0, at.cy()),
                    _ => (r.w * 2.0, at.cy()),
                };
                let all = sh.measure(&t.text, size, 400, Some(r.w)).1;
                let to = if y < 0.0 {
                    0
                } else if k == VK_DOWN && y > all && !t.text.ends_with('\n') {
                    t.len()
                } else {
                    sh.char_in(&t.text, size, 400, r.w, (x, y))
                };
                t.place(to, shift);
                self.reveal = true;
                self.dirty |= topic::EDIT;
                return Some(false);
            }
            _ => return None,
        }
        self.dirty |= topic::EDIT;
        Some(true)
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_Z if ctrl && shift => {
                t.redo();
            }
            VK_Z if ctrl => {
                t.undo();
            }
            VK_Y if ctrl => {
                t.redo();
            }
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // A password is never copied out.
                if !s.is_empty() && !f.is_secret() {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            // Typing in the open pill is a search too.
            if self.panel() == Some(&What::Home) && self.st.cfg.home.search && !self.at_desk() && !c.is_whitespace() {
                return self.search_here(c.encode_utf8(&mut [0; 4]));
            }
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        let t = self.st.drafts.entry(f).or_default();
        match f.lines() {
            Some(most) => t.insert_lines(c.encode_utf8(&mut [0; 4]), most),
            None => t.insert(c.encode_utf8(&mut [0; 4])),
        }
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            // Here it is the next question, not something to look for.
            Field::Search if self.st.chatting => {
                if self.st.ask_view == AskView::Past {
                    self.st.selected = 0;
                }
                self.dirty |= topic::VIEW;
            }
            Field::Search => {
                let old = std::mem::take(&mut self.st.results);
                self.st.results = crate::search::narrowed(&self.st, self.st.draft(f), old);
                (self.st.selected, self.st.finding) = (0, self.st.only.files().is_some());
                self.just_first = None;
                self.later(Tick::Files, 120);
                self.dirty |= topic::SEARCH;
            }
            Field::Shutdown => {
                if let Some(m) = smooth_core::shutdown::minutes(self.st.draft(f)) {
                    self.st.shutdown_pick = m;
                }
                self.dirty |= topic::VIEW;
            }
            Field::KeepAwake => {
                if let Some(m) = smooth_core::shutdown::minutes(self.st.draft(f)) {
                    self.st.keep_awake_pick = m;
                }
                self.dirty |= topic::VIEW;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Zone => {
                if self.st.zones.is_empty() {
                    self.st.zones = smooth_platform::zones::all();
                }
                self.st.zone_hits = smooth_core::zones::find(&self.st.zones, self.st.draft(f));
                self.dirty |= topic::VIEW;
            }
            // The page grows with it, and the button wakes up.
            Field::ReportText => {
                self.reveal = true;
                self.dirty |= topic::VIEW;
            }
            Field::Accent => {
                let t = self.st.draft(f).trim().to_string();
                if t.is_empty() {
                    self.set(|c| c.look.accent.clear());
                } else if let Some(col) = smooth_core::color::Color::parse(&t) {
                    let hex = col.hex();
                    self.set(|c| c.look.accent = hex);
                }
            }
            Field::GlassColour => {
                let t = self.st.draft(f).trim().to_string();
                if t.is_empty() {
                    self.set(|c| c.look.glass_colour.clear());
                } else if let Some(col) = smooth_core::color::Color::parse(&t) {
                    let hex = col.hex();
                    self.set(|c| c.look.glass_colour = hex);
                }
            }
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            Field::Run => {
                self.st.run_selected = 0;
                self.st.run_error.clear();
                self.dirty |= topic::VIEW;
            }
            Field::Emoji => {
                self.st.emoji_selected = 0;
                self.dirty |= topic::VIEW;
            }
            Field::SettingsSearch | Field::VpnSearch => self.dirty |= topic::VIEW,
            Field::FolderName => {
                if let Some(id) = self.st.folder_edit {
                    let t = self.st.draft(Field::FolderName).trim().to_string();
                    if !t.is_empty() && smooth_core::folders::rename_folder(&mut self.st.folders, id, &t) {
                        self.folders_changed();
                    }
                }
                self.dirty |= topic::VIEW;
            }
            Field::FolderAppSearch => {
                self.st.folder_search_selected = 0;
                if self.st.draft(f).trim().chars().count() < 2 {
                    self.st.folder_search_extra.clear();
                    self.st.folder_search_query.clear();
                    self.cancel(Tick::FolderSearch);
                } else {
                    self.later(Tick::FolderSearch, 140);
                }
                self.dirty |= topic::VIEW;
            }
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16) {
        let k = VIRTUAL_KEY(k);
        let (ctrl, shift, alt) = (win::held(VK_CONTROL), win::held(VK_SHIFT), win::held(VK_MENU));
        let desk = self.at_desk();
        let replying_banner = matches!(self.st.field, Some(Field::NoteReply(_, _)));
        if self.shown.panel.is_none() && self.shown.menu.is_none() && !desk && !replying_banner && self.walking.is_none() {
            return;
        }
        let menu = self.shown.menu.is_some();
        if (self.st.recording.is_some() || self.st.gesture_keys.is_some()) && desk {
            // The hook is faster; this is for when Windows gave it no chance.
            if !shortcuts::is_modifier(k.0) {
                let held = [(ctrl, MOD_CTRL), (alt, MOD_ALT), (shift, MOD_SHIFT), (win::held(VK_LWIN) || win::held(VK_RWIN), MOD_WIN)];
                self.recorded(Combo::new(held.iter().filter(|h| h.0).map(|h| h.1).sum(), k.0));
            }
            return;
        }
        if self.walking.is_some() && !menu && self.shown.panel.is_none() {
            return self.walk_key(k, shift);
        }
        let chatting = self.st.chatting && self.panel() == Some(&What::Start) && !menu;
        let searching = self.panel() == Some(&What::Start) && !chatting && !self.st.draft(Field::Search).trim().is_empty();
        // Those that go through a list instead of an answer.
        let asked = if chatting { self.ask_rows() } else { 0 };
        match k {
            VK_ESCAPE if self.st.tts_speaking => return self.tts_stop(),
            VK_ESCAPE if self.st.voice_phase.active() => return self.voice_cancel(),
            VK_ESCAPE if menu => return self.close_menu(),
            VK_ESCAPE if chatting && self.st.ask_view == AskView::Who => return self.ask_leave(),
            VK_ESCAPE => {
                match self.st.field {
                    Some(f)
                        if !self.st.draft(f).is_empty()
                            && matches!(f, Field::Search | Field::Filter | Field::Clips | Field::Run | Field::Emoji | Field::SettingsSearch | Field::FolderAppSearch | Field::PillApps) =>
                    {
                        self.st.drafts.entry(f).or_default().clear();
                        self.dirty |= topic::EDIT | topic::VIEW;
                        self.edited(f);
                    }
                    _ if chatting => self.ask_leave(),
                    // Where they were chosen from.
                    _ if self.panel() == Some(&What::StartApps) && !desk => {
                        let monitor = self.shown.panel.as_ref().map(|p| p.monitor);
                        self.open(What::Start, monitor, None);
                    }
                    // The search came out of the open pill, and goes back into it.
                    _ if self.st.here && self.panel() == Some(&What::Start) && !desk => self.back_home(),
                    Some(Field::SpaceRename) => {
                        self.space_rename(None);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    Some(Field::NoteReply(_, _)) if self.shown.panel.is_none() => {
                        self.set_field(None);
                        self.dirty |= topic::EDIT | topic::NOTES;
                    }
                    // Cancel an in-progress folder item form before clearing focus.
                    _ if self.folders_open() && (self.st.folder_adding_item || self.st.folder_item_edit.is_some()) => {
                        self.st.folder_adding_item = false;
                        self.st.folder_item_edit = None;
                        self.st.folder_manual_form = false;
                        if matches!(self.st.field, Some(Field::FolderAppSearch | Field::FolderItemName | Field::FolderItemTarget | Field::FolderItemArgs)) {
                            self.set_field(None);
                        }
                        self.dirty |= topic::VIEW | topic::EDIT;
                    }
                    // A window is closed by its own button, or with Alt+F4.
                    _ if desk => {
                        self.set_field(None);
                        self.show_focus(None);
                    }
                    _ => self.close(true),
                }
                return;
            }
            VK_F if ctrl && desk => {
                self.show_focus(None);
                self.set_field(Some(Field::SettingsSearch));
                if let Some(t) = self.st.drafts.get_mut(&Field::SettingsSearch) {
                    t.select_all();
                }
                self.dirty |= topic::EDIT | topic::VIEW;
                return;
            }
            _ if self.clips_key(k, ctrl) => return,
            VK_1 | VK_2 | VK_3 | VK_4 if ctrl && searching && !win::held(VK_MENU) => {
                self.way("filters");
                return self.act(Act::Only(Only::ALL[(k.0 - VK_1.0) as usize]), self.keyboard());
            }
            VK_TAB if !shift && !ctrl && !alt && self.focus.is_none() && self.st.field == Some(Field::Search) && self.panel() == Some(&What::Start) => {
                let query = self.st.draft(Field::Search).to_string();
                let next = if chatting && self.st.ask_view == AskView::Talk {
                    smooth_core::ask::commands(&query, &self.st.ai, &self.st.models).first().and_then(|(key, _)| smooth_core::search::tab_complete(&query, &format!("/{key}"), true, false))
                } else if searching {
                    self.st.results.get(self.st.selected).and_then(|h| {
                        let is_ai = matches!(h.act, Act::Ask(..) | Act::AskUsual(..));
                        let web_fallback = h.kind == tr("Web") && h.sub.starts_with(tr("Search with"));
                        smooth_core::search::tab_complete(&query, &h.title, is_ai, web_fallback)
                    })
                } else {
                    None
                };
                if let Some(completed) = next {
                    self.st.drafts.insert(Field::Search, TextBox::new(&completed));
                    self.edited(Field::Search);
                    self.dirty |= topic::EDIT | topic::VIEW;
                    return;
                }
                return self.step(1);
            }
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if asked > 0 && self.focus.is_none() => {
                self.st.selected = (self.st.selected.min(asked - 1) + if k == VK_UP { asked - 1 } else { 1 }) % asked;
                (self.reveal, self.dirty) = (true, self.dirty | topic::VIEW);
                return;
            }
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT if chatting && self.focus.is_none() => {
                let by = if matches!(k, VK_UP | VK_DOWN) { NOTCH * 0.6 } else { NOTCH * 3.0 };
                return self.scroll_panel(if matches!(k, VK_UP | VK_PRIOR) { -by } else { by });
            }
            VK_C if chatting && self.st.ask_view == AskView::Talk && ctrl && self.st.drafts.get(&Field::Search).is_none_or(|t| t.selected().is_empty()) => {
                return if crate::views::start::marked(&self.st).is_some() { self.ask_copy_marked() } else { self.ask_copy() };
            }
            // All of the text that was clicked last, as long as nothing is typed.
            VK_A if chatting && self.st.ask_view == AskView::Talk && ctrl && !alt && self.st.ask_mark.is_some() && self.st.draft(Field::Search).is_empty() => {
                if let Some((t, ..)) = self.st.ask_mark {
                    self.ask_mark_all(t);
                }
                return;
            }
            VK_UP | VK_DOWN if menu => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_LEFT | VK_RIGHT if self.focus.is_none() && !desk && self.panel() == Some(&What::Preview) && !menu => {
                self.act(Act::PreviewStep(if k == VK_LEFT { -1 } else { 1 }), self.keyboard());
                return;
            }
            VK_PRIOR | VK_NEXT if self.focus.is_none() && !desk && self.panel() == Some(&What::Preview) && !menu => {
                self.act(Act::PreviewPdfPage(if k == VK_PRIOR { -1 } else { 1 }), self.keyboard());
                return;
            }
            VK_SPACE if alt && !ctrl && !shift && !menu => {
                if searching {
                    if let Some(Act::Url(p)) = self.st.results.get(self.st.selected).map(|h| &h.act) {
                        if std::path::Path::new(p).exists() {
                            let path = p.clone();
                            self.open_preview_for(path, self.keyboard().monitor);
                            return;
                        }
                    }
                } else if self.panel() == Some(&What::Clips) {
                    if let Some(item) = self.st.clips.get(self.st.selected).and_then(|id| self.st.stash.get(*id)) {
                        let path = match &item.kind {
                            smooth_core::stash::StashKind::Image(p) => Some(p.clone()),
                            smooth_core::stash::StashKind::Files(f) => f.first().cloned(),
                            _ => None,
                        };
                        if let Some(p) = path.filter(|p| std::path::Path::new(p).exists()) {
                            self.open_preview_for(p, self.keyboard().monitor);
                            return;
                        }
                    }
                }
            }
            VK_C if ctrl && !desk && self.panel() == Some(&What::Preview) && !menu => {
                if let Some(p) = self.st.preview.as_ref().map(|pv| pv.path.clone()) {
                    let _ = smooth_platform::shell_menu::clipboard_files(self.link_host(), &[p], false);
                }
                return;
            }
            VK_RETURN if self.focus.is_none() && !desk && self.panel() == Some(&What::Preview) && !menu => {
                self.act(Act::PreviewOpen, self.keyboard());
                return;
            }
            VK_K if self.focus.is_none() && !desk && self.panel() == Some(&What::Preview) && !menu && !ctrl => {
                if matches!(self.st.preview.as_ref().map(|p| &p.content), Some(smooth_core::preview::PreviewContent::Media { .. })) {
                    self.act(Act::PreviewMediaToggle, self.keyboard());
                }
                return;
            }
            VK_M if self.focus.is_none() && !desk && self.panel() == Some(&What::Preview) && !menu && !ctrl => {
                if matches!(self.st.preview.as_ref().map(|p| &p.content), Some(smooth_core::preview::PreviewContent::Media { .. })) {
                    self.act(Act::PreviewMediaMute, self.keyboard());
                }
                return;
            }
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT if self.focus.is_none() && self.panel() == Some(&What::Emoji) && !menu => {
                let n = crate::views::emoji::hits(&self.st).len();
                if n > 0 {
                    let cols = crate::views::emoji::COLS;
                    let cur = self.st.emoji_selected.min(n - 1);
                    self.st.emoji_selected = match k {
                        VK_LEFT => cur.saturating_sub(1),
                        VK_RIGHT => (cur + 1).min(n - 1),
                        VK_UP => cur.saturating_sub(cols),
                        VK_DOWN => (cur + cols).min(n - 1),
                        _ => cur,
                    };
                    self.dirty |= topic::VIEW;
                }
                return;
            }
            VK_UP | VK_DOWN if self.focus.is_none() && self.panel() == Some(&What::Run) && !menu => {
                let list = crate::views::run::suggestions(&self.st);
                let n = list.len();
                if n > 0 {
                    self.st.run_selected = (self.st.run_selected.min(n - 1) + if k == VK_UP { n - 1 } else { 1 }) % n;
                    if let Some(cmd) = list.get(self.st.run_selected) {
                        self.st.drafts.insert(Field::Run, TextBox::new(cmd));
                        self.st.run_error.clear();
                    }
                    self.dirty |= topic::VIEW | topic::EDIT;
                }
                return;
            }
            VK_UP | VK_DOWN if searching && self.focus.is_none() => {
                let n = self.st.results.len().min(crate::views::start::ROWS);
                if n > 0 {
                    self.st.selected = (self.st.selected + if k == VK_UP { n - 1 } else { 1 }) % n;
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_UP | VK_DOWN if self.focus.is_none() && self.st.field == Some(Field::FolderAppSearch) && self.folders_open() && self.st.folder_adding_item => {
                let fid = self.st.folder_edit.or_else(|| self.st.folders.first().map(|f| f.id));
                if let Some(folder) = fid.and_then(|id| self.st.folder(id)) {
                    let n = crate::views::folders::search_hits(&self.st, folder).len().min(crate::views::folders::MAX_SEARCH_ROWS);
                    if n > 0 {
                        self.st.folder_search_selected = (self.st.folder_search_selected.min(n - 1) + if k == VK_UP { n - 1 } else { 1 }) % n;
                        self.dirty |= topic::VIEW;
                    }
                }
                return;
            }
            VK_LEFT | VK_RIGHT if self.focus.is_none() && matches!(self.panel(), Some(What::Tour(_))) => {
                if let Some(&What::Tour(n)) = self.panel() {
                    if k == VK_LEFT && n > 0 {
                        self.act(Act::Open(What::Tour(n - 1)), self.keyboard());
                    } else if k == VK_RIGHT && (n == 0 || (n as usize) < self.st.tour.len()) {
                        self.act(crate::views::tour::next(&self.st, n), self.keyboard());
                    }
                }
                return;
            }
            VK_RETURN if self.focus.is_none() && self.panel() == Some(&What::Emoji) && !menu => {
                let list = crate::views::emoji::hits(&self.st);
                if let Some(hit) = list.get(self.st.emoji_selected.min(list.len().saturating_sub(1))) {
                    self.act(Act::EmojiPick(hit.glyph.clone()), self.keyboard());
                }
                return;
            }
            VK_RETURN if self.focus.is_none() && self.panel() == Some(&What::Run) && !menu => {
                self.act(Act::RunExec(ctrl && shift), self.keyboard());
                return;
            }
            // Enter does what the results say, and with Shift an AI answers, or the web where Enter asks already.
            VK_RETURN if shift && self.focus.is_none() && self.panel() == Some(&What::Start) && !chatting && !menu && !desk => return self.other_enter(),
            VK_RETURN if self.focus.is_none() && self.st.field.is_none_or(|f| f.lines().is_none()) => {
                if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    // Files come a moment later. Whoever presses Enter just then means what was there before.
                    let before = self.just_first.take().filter(|b| self.st.selected == 0 && b.0.elapsed() < Duration::from_millis(350)).map(|b| b.1);
                    if let Some(h) = before.or(hit) {
                        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                        self.search_used();
                    }
                } else if self.st.field == Some(Field::FolderAppSearch) && self.folders_open() && self.st.folder_adding_item {
                    let fid = self.st.folder_edit.or_else(|| self.st.folders.first().map(|f| f.id));
                    if let Some((fid, hit)) = fid.and_then(|id| {
                        let folder = self.st.folder(id)?;
                        let hits = crate::views::folders::search_hits(&self.st, folder);
                        let shown = hits.len().min(crate::views::folders::MAX_SEARCH_ROWS);
                        if shown == 0 {
                            return None;
                        }
                        let sel = self.st.folder_search_selected.min(shown - 1);
                        Some((id, hits[sel].clone()))
                    }) {
                        if !hit.added {
                            self.act(Act::FolderItemAddTarget(fid, hit.name, hit.target), self.keyboard());
                        }
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::FolderMenu(root)) = self.panel().cloned().filter(|_| !menu) {
                    self.folder_key(root, k, ctrl);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = if *n < 3 { Act::Open(What::Welcome(n + 1)) } else { Act::Close };
                    self.act(next, self.keyboard());
                } else if let Some(&What::Tour(n)) = self.panel() {
                    self.act(crate::views::tour::next(&self.st, n), self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => return self.press_focus(false),
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            match self.line_key(f, k, ctrl, shift) {
                Some(changed) => {
                    if changed {
                        self.edited(f);
                    }
                    return;
                }
                None => {
                    if self.edit_key(f, k, ctrl, shift) {
                        self.edited(f);
                    }
                }
            }
            if f.lines().is_some() {
                self.reveal = true;
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        if !menu {
            if let Some(What::FolderMenu(root)) = self.panel().cloned() {
                if self.folder_key(root, k, ctrl) {
                    return;
                }
            }
        }
        match k {
            VK_LEFT | VK_RIGHT if self.nudge(if k == VK_LEFT { -0.05 } else { 0.05 }) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let home = crate::overlay::home_island(&self.st, monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.island(home)).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        if self.at_desk() {
            return Some((DESK, Slot::Sheet));
        }
        let p = self.shown.menu.as_ref().or(self.shown.panel.as_ref())?;
        let n = self.screens.number_of(p.monitor)?;
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&self.st, &p.what, self.screens[n].m.id).map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        // Text to read is nothing to go to.
        let all: Vec<Place> = s.page.order().into_iter().filter(|p| s.page.spot(*p).is_some_and(|s| s.role != Role::Text)).collect();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter(|p| s.page.spot(*p).is_some_and(|s| s.role != Role::Text)).filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { s.alt } else { s.act };
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, by: f32) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.every_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Quick(Quick::Main)) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32 - s.input_bounds.0, r.y as i32 - s.input_bounds.1, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What, any: bool| {
            let here = a.here();
            let open = a.shown.panel.as_ref().filter(|_| !a.soft).map(|p| (&p.what, p.monitor));
            match answer(open, &w, here, any) {
                Answer::Close => a.close(true),
                Answer::Open => a.open(w, Some(here), None),
                Answer::Move => {
                    // The keyboard goes back to the same window as before.
                    let before = a.before;
                    a.close(false);
                    a.before = before;
                    a.open(w, Some(here), None)
                }
            }
        };
        match k {
            Key::Win => {
                self.called_in_game();
                toggle(self, What::Start, true)
            }
            // What is being moved or written is finished first.
            Key::Fold => {
                if matches!(self.grab, Grab::None) && self.st.field.is_none() {
                    self.way("floating");
                    let here = self.here();
                    let on = if self.st.floating(here) { Some(here) } else { self.screens.iter().map(|s| s.m.id).find(|m| self.st.floating(*m)) };
                    if let Some(on) = on {
                        self.fold(on);
                    }
                }
            }
            Key::StageToggle => self.stage_toggle(),
            Key::Recorded(k) => self.recorded(k),
            Key::Search => toggle(self, What::Start, false),
            Key::Clips => {
                self.st.clips_tab = ClipsTab::Clipboard;
                toggle(self, What::Clips, false);
            }
            Key::Run => toggle(self, What::Run, false),
            Key::Emoji => {
                if self.st.cfg.general.clips_extras {
                    if self.panel() == Some(&What::Clips) && self.st.clips_tab == ClipsTab::Emoji {
                        self.close(true);
                    } else {
                        self.st.clips_tab = ClipsTab::Emoji;
                        self.st.clips_extra_sel = 0;
                        if self.panel() != Some(&What::Clips) {
                            let here = self.here();
                            self.open(What::Clips, Some(here), None);
                        } else {
                            self.st.drafts.insert(Field::Clips, TextBox::default());
                            self.dirty |= topic::VIEW | topic::LISTS;
                        }
                    }
                } else {
                    toggle(self, What::Emoji, false);
                }
            }
            Key::PreviewDown => self.preview_space_down(),
            Key::PreviewUp => self.preview_space_up(),
            Key::VoiceDown | Key::VoiceUp | Key::VoiceCancel | Key::VoiceToggle => self.on_voice_key(k),
            Key::WinX => {
                let here = self.here();
                if matches!(self.shown.menu.as_ref().map(|m| &m.what), Some(What::Menu(Menu::WinX))) {
                    self.close_menu();
                } else {
                    self.st.winx = smooth_platform::winx::load();
                    self.open_menu_at_start(Menu::WinX, here);
                }
            }
            Key::CapsLock(on) | Key::NumLock(on) => {
                if !self.game && !smooth_platform::wins::is_password_focus() {
                    let is_caps = matches!(k, Key::CapsLock(_));
                    self.st.lock_pill = Some((is_caps, on, Instant::now() + Duration::from_millis(1600)));
                    self.dirty |= topic::PILL;
                    self.demand();
                }
            }
            Key::Quick => toggle(self, What::Quick(Quick::Main), false),
            Key::Tray => {
                self.open(What::Quick(Quick::Main), Some(self.here()), None);
                // The icons only have places once Quick settings has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                if let Some(id) = self.st.dock().get(n).map(|t| t.id.clone()) {
                    self.act(if new { Act::NewWindow(id) } else { Act::App(id) }, self.keyboard());
                }
            }
            Key::AppMenu(n) => {
                if let Some((id, at)) = self.nth_app(n) {
                    self.way("keys");
                    self.act(Act::Open(What::Menu(Menu::App(id))), at);
                }
            }
            Key::AppAdmin(n) => {
                if let Some((id, at)) = self.nth_app(n) {
                    self.way("keys");
                    self.act(if id.starts_with("steam:") { Act::Launch(id) } else { Act::Admin(id) }, at);
                }
            }
            Key::AppLast(n) => {
                if let Some((id, at)) = self.nth_app(n) {
                    self.way("keys");
                    // They are listed from front to back.
                    let last = self.windows_of(&id).first().copied();
                    self.act(last.map_or(Act::App(id), Act::Window), at);
                }
            }
            Key::Tasks(back) => self.walk(back),
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::WinLock(locked) => {
                if self.game {
                    self.game_win_override = Some(locked);
                } else {
                    self.manual_win_locked = locked;
                }
                self.sync_keys();
                if !self.game {
                    if locked {
                        self.notify_self("toggle-winlock", tr("Windows key locked"), tr("Press Ctrl+Alt+Win again to unlock"), 4, To::SelfToggle, None);
                    } else {
                        self.notify_self("toggle-winlock", tr("Windows key unlocked"), "", 3, To::SelfToggle, None);
                    }
                }
                self.dirty |= topic::VIEW;
            }
            Key::Switch(back) => {
                let mut first_stage_step = true;
                if self.switch_all.is_empty() && !self.st.switch_stage_mode {
                    self.windows_for_switcher();
                    let stage_mode = self.st.cfg.bar.stage.enabled && !self.game && !self.run.trial && !self.run.hands_off;
                    if stage_mode {
                        let primary = self.here();
                        let order = self.stage_mgr.switcher_order(primary);
                        let mut grouped: std::collections::HashSet<isize> = std::collections::HashSet::new();
                        let mut stages = Vec::new();
                        for (mon, gid) in order {
                            if let Some(g) = self.stage_mgr.group(gid) {
                                let live: Vec<isize> = g.windows.iter().copied().filter(|h| self.st.wins.iter().any(|w| w.hwnd == *h)).collect();
                                if !live.is_empty() {
                                    grouped.extend(&live);
                                    stages.push(SwitchStage::Group { monitor: mon, group_id: gid, windows: live });
                                }
                            }
                        }
                        // Append any floating/excluded windows at the end so nothing is ever unreachable.
                        for w in &self.st.wins {
                            if w.hwnd != self.st.desk && !grouped.contains(&w.hwnd) {
                                stages.push(SwitchStage::Floating(w.hwnd));
                            }
                        }
                        if !stages.is_empty() {
                            self.switch_stages_all = stages.clone();
                            self.st.switch_stages = stages;
                            self.st.switch_stage_mode = true;
                            self.switch_all.clear();
                            self.st.switch.clear();
                            self.st.selected = 0;
                            self.st.drafts.remove(&Field::Filter);
                            // If center stage is empty / desktop revealed, index 0 IS the most recent tucked stage:
                            // don't skip past it on the first forward Alt+Tab tap (but still wrap on Alt+Shift+Tab).
                            // Neither when a game is in front of it: then the first one is where to go.
                            first_stage_step = back || self.stage_mgr.has_active_on(primary) && !self.stage_outside_in_front(primary);
                            // Quick tap switches whole stages immediately without flashing the overlay!
                            self.after(Tick::Switcher, 90);
                        } else {
                            self.st.switch_stage_mode = false;
                            self.switch_all = self.st.wins.iter().map(|w| w.hwnd).collect();
                            self.st.switch = self.switch_all.clone();
                            self.st.selected = 0;
                            self.st.drafts.remove(&Field::Filter);
                            self.after(Tick::Switcher, 90);
                        }
                    } else {
                        self.st.switch_stage_mode = false;
                        self.switch_stages_all.clear();
                        self.st.switch_stages.clear();
                        let fg = self.switcher_fg_hwnd();
                        self.switch_all = self.mru_switcher_windows_for(fg);
                        self.st.switch = self.switch_all.clone();
                        self.st.selected = 0;
                        self.st.drafts.remove(&Field::Filter);
                        // If the current foreground window isn't at index 0 (e.g. desktop or unlisted game focused), don't skip index 0.
                        if self.st.switch.first().copied() != fg && !back {
                            first_stage_step = false;
                        }
                        // A quick press switches at once, without showing anything.
                        self.after(Tick::Switcher, 90);
                    }
                }
                if first_stage_step {
                    self.choose(if back { -1 } else { 1 });
                } else {
                    self.dirty |= topic::VIEW;
                }
            }
            Key::SwitchApp(back) => {
                let mut step = true;
                if self.switch_all.is_empty() && !self.st.switch_stage_mode {
                    self.windows_for_switcher();
                    self.st.switch_stage_mode = false;
                    self.switch_stages_all.clear();
                    self.st.switch_stages.clear();
                    let fg = self.switcher_fg_hwnd();
                    let all_mru = self.mru_switcher_windows_for(fg);
                    let fg_h = fg.unwrap_or_else(|| wins::root_owner(wins::foreground()));
                    let fg_owner = self.st.owner.get(&fg_h).cloned();
                    let fg_exe = self.st.wins.iter().find(|w| w.hwnd == fg_h).map(|w| smooth_platform::util::file_stem(&w.exe).to_ascii_lowercase()).filter(|s| !s.is_empty());
                    let same: Vec<isize> = all_mru
                        .into_iter()
                        .filter(|&h| {
                            if fg_owner.as_ref().is_some_and(|o| !o.is_empty() && self.st.owner.get(&h) == Some(o)) {
                                return true;
                            }
                            fg_exe.as_ref().is_some_and(|e| self.st.wins.iter().find(|w| w.hwnd == h).is_some_and(|w| smooth_platform::util::file_stem(&w.exe).eq_ignore_ascii_case(e)))
                        })
                        .collect();
                    if same.is_empty() {
                        self.end_switch();
                        return;
                    }
                    self.switch_all = same;
                    self.st.switch = self.switch_all.clone();
                    self.st.selected = 0;
                    self.st.drafts.remove(&Field::Filter);
                    if self.st.switch.first().copied() != fg && !back {
                        step = false;
                    }
                    self.after(Tick::Switcher, 90);
                }
                if step {
                    self.choose(if back { -1 } else { 1 });
                } else {
                    self.dirty |= topic::VIEW;
                }
            }
            Key::SwitchStay => {
                self.key(Key::Switch(false));
                self.cancel(Tick::Switcher);
                self.open_switcher();
                self.staying = self.panel() == Some(&What::Switcher);
                if !self.staying {
                    self.end_switch();
                }
            }
            Key::SwitchKey(k) => self.switch_key(VIRTUAL_KEY(k)),
            Key::SwitchDone => {
                let from_game = self.game;
                let prev_fg = wins::root_owner(wins::foreground());
                if self.st.stage_switcher_active() {
                    let picked = self.st.switch_stages.get(self.st.selected).cloned();
                    self.end_switch();
                    match picked {
                        Some(SwitchStage::Group { monitor, group_id, .. }) => self.stage_switch_group(monitor, group_id),
                        Some(SwitchStage::Floating(h)) => {
                            self.restore_stage_offscreen(h);
                            wins::switch_to(h, from_game);
                        }
                        None => {}
                    }
                    return;
                }
                let single = self.st.switch.get(self.st.selected).copied();
                let pair = if single.is_none() {
                    let idx = self.st.selected.saturating_sub(self.st.switch.len());
                    self.st.switcher_pairs().get(idx).map(|p| (*p).clone())
                } else {
                    None
                };
                self.end_switch();
                if let Some(h) = single {
                    self.restore_stage_offscreen(h);
                    // Synchronously record the chosen window at the front of MRU so rapid back-to-back
                    // Alt+Tab taps toggle A <-> B deterministically before Win32 focus events arrive.
                    self.mru_wins.retain(|&x| x != h);
                    self.mru_wins.insert(0, h);
                    self.st.active = h;
                    self.last_switch = Some((prev_fg, h, Instant::now()));
                    wins::switch_to(h, from_game);
                } else if let Some(p) = pair {
                    self.restore_pair_like_workspace(p);
                }
                if from_game {
                    self.after(Tick::Look, 40);
                }
            }
        }
    }
    /// The app with that number on the bar, and where it is.
    fn nth_app(&self, n: usize) -> Option<(String, At)> {
        let id = self.st.dock().get(n).map(|t| t.id.clone())?;
        let mut at = self.keyboard();
        let s = self.screens.number_of(self.here()).map(|n| &self.screens[n]).filter(|s| s.side == Side::Here);
        if let Some((s, r)) = s.and_then(|s| {
            let slot = Slot::Bar(Island::Apps);
            let p = s.surface(slot)?.page.order().into_iter().find(|p| matches!(s.spot(slot, *p), Some((x, _)) if matches!(&x.act, Act::App(a) if *a == id)))?;
            Some((s, s.spot(slot, p)?.1))
        }) {
            (at.monitor, at.slot, at.from) = (s.m.id, Slot::Bar(Island::Apps), r);
            (at.x, at.y) = (r.cx(), r.y);
        }
        Some((id, at))
    }
    /// Through the apps on the bar with the keyboard. The bar comes out for it, and stays while it has the focus.
    fn walk(&mut self, back: bool) {
        let id = self.here();
        let Some(n) = self.screens.number_of(id).filter(|_| !self.game && !self.covered.contains(&id)) else { return };
        if self.walking.is_none() {
            if self.shown.panel.is_some() || self.shown.menu.is_some() {
                self.close(false);
            }
            let folded = self.st.floating(self.screens[n].m.id) && self.st.face(self.screens[n].m.id).folded;
            if folded {
                self.st.face_mut(id).folded = false;
                self.dirty |= topic::VIEW;
            }
            let mine = wins::foreground();
            self.walking = Some(Walk { before: if self.screens.iter().any(|s| s.input == mine) { 0 } else { mine }, folded: folded.then_some(id) });
            if self.screens[n].side != Side::Here && !self.st.floating(self.screens[n].m.id) {
                self.reveal_on(id);
            }
            self.aside();
            if !self.run.hands_off {
                win::focus(self.screens[n].input);
            }
        }
        let slot = Slot::Bar(Island::Apps);
        let Some(s) = self.screens[n].surface(slot) else { return self.stop_walking(true) };
        let all: Vec<Place> = s.page.order().into_iter().filter(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::App(_) | Act::Toggle(What::Widget(Island::Apps))))).collect();
        if all.is_empty() {
            return self.stop_walking(true);
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        self.focus_on(n, slot, all[next_of(now, all.len(), back)]);
    }
    /// The keyboard leaves the bar. `back`: to the window it came from.
    pub fn stop_walking(&mut self, back: bool) {
        let Some(w) = self.walking.take() else { return };
        self.show_focus(None);
        if let Some(on) = w.folded.filter(|on| self.st.floating(*on)) {
            self.st.face_mut(on).folded = true;
            self.dirty |= topic::VIEW;
        }
        if self.revealed.is_some() {
            self.after(Tick::Leave, 40);
        }
        if back && w.before != 0 && wins::exists(w.before) && !self.run.hands_off {
            wins::front(w.before);
        }
    }
    fn walk_key(&mut self, k: VIRTUAL_KEY, shift: bool) {
        match k {
            VK_LEFT | VK_UP => self.walk(true),
            VK_RIGHT | VK_DOWN => self.walk(false),
            VK_TAB => self.walk(shift),
            VK_RETURN | VK_SPACE => {
                self.press_focus(false);
                self.stop_walking(false);
            }
            VK_APPS => {
                self.press_focus(true);
                self.stop_walking(false);
            }
            VK_F10 if shift => {
                self.press_focus(true);
                self.stop_walking(false);
            }
            VK_ESCAPE => self.stop_walking(true),
            _ => {}
        }
    }
    fn choose(&mut self, by: isize) {
        let n = if self.st.stage_switcher_active() { self.st.switch_stages.len() } else { self.st.switch.len() + self.st.switcher_pairs().len() };
        if n > 0 {
            self.coach.steps += 1;
            self.st.selected = (self.st.selected as isize + by).rem_euclid(n as isize) as usize;
            self.dirty |= topic::VIEW;
        }
    }
    /// Resolve the effective foreground taskbar window for Alt+Tab (handling games whose active
    /// HWND is an auxiliary window of the same PID, and rapid back-to-back taps before Win32 updates focus).
    fn switcher_fg_hwnd(&self) -> Option<isize> {
        let fg = wins::root_owner(wins::foreground());
        let fg_pid = if fg != 0 { wins::pid_of(fg) } else { 0 };
        let own: Vec<isize> = self.screens.iter().map(|s| s.input).collect();
        let recent = self.last_switch.filter(|(_, _, at)| at.elapsed() < Duration::from_millis(350)).map(|(from, to, _)| (from, to));
        let wins: Vec<(isize, u32)> = self.st.wins.iter().map(|w| (w.hwnd, w.pid)).collect();
        resolve_switcher_fg(fg, fg_pid, &own, recent, &wins)
    }
    /// Build the non-StageFlow switcher list in true MRU order (with current foreground first if live,
    /// followed by MRU history, then any remaining live windows in Z-order). Prevents `WS_EX_TOPMOST`
    /// windows from sitting at index 0 and breaking fast Alt+Tab.
    fn mru_switcher_windows_for(&self, fg: Option<isize>) -> Vec<isize> {
        let mut out = Vec::with_capacity(self.st.wins.len());
        if let Some(fg) = fg.filter(|&fg| fg != 0 && self.st.wins.iter().any(|w| w.hwnd == fg)) {
            out.push(fg);
        }
        for &h in &self.mru_wins {
            if !out.contains(&h) && self.st.wins.iter().any(|w| w.hwnd == h) {
                out.push(h);
            }
        }
        for w in &self.st.wins {
            if !out.contains(&w.hwnd) {
                out.push(w.hwnd);
            }
        }
        out
    }
    pub fn open_switcher(&mut self) {
        if keys::SWITCHING.load(Relaxed) && (!self.switch_all.is_empty() || !self.switch_stages_all.is_empty()) {
            self.open(What::Switcher, Some(self.here()), None);
        }
    }
    pub fn end_switch(&mut self) {
        self.end_switch_back(false);
    }
    fn end_switch_back(&mut self, back: bool) {
        self.cancel(Tick::Switcher);
        keys::STAYING.store(false, Relaxed);
        keys::SWITCHING.store(false, Relaxed);
        self.staying = false;
        self.switched();
        self.st.switch.clear();
        self.switch_all.clear();
        self.st.switch_stages.clear();
        self.switch_stages_all.clear();
        self.st.switch_stage_mode = false;
        if self.panel() == Some(&What::Switcher) {
            self.close(back);
        }
        if self.game {
            self.after(Tick::Look, 40);
        }
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => {
                // The program that drags does not hear of the key. A drag of ours ends with it.
                crate::take::GIVEN_UP.store(self.carry.as_ref().is_some_and(|c| c.ours), Relaxed);
                return self.end_switch_back(self.game);
            }
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_DELETE => {
                if self.st.stage_switcher_active() {
                    match self.st.switch_stages.get(self.st.selected).cloned() {
                        Some(SwitchStage::Group { group_id, .. }) => self.act(Act::StageCloseGroup(group_id), self.keyboard()),
                        Some(SwitchStage::Floating(h)) => self.act(Act::CloseWindow(h), self.keyboard()),
                        None => {}
                    }
                } else if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    self.act(Act::CloseWindow(h), self.keyboard());
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                let count = if self.st.stage_switcher_active() { self.st.switch_stages.len() } else { self.st.switch.len() + self.st.switcher_pairs().len() };
                if i < count {
                    self.st.selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
                self.way("type");
            }
        }
        self.filter_switcher();
    }
    /// A window that is being closed is no choice any more. The one that was chosen stays so.
    pub fn leave_switcher(&mut self, h: isize) {
        if self.st.stage_switcher_active() {
            let remove_win = |list: &mut Vec<SwitchStage>| {
                for s in list.iter_mut() {
                    if let SwitchStage::Group { windows, .. } = s {
                        windows.retain(|x| *x != h);
                    }
                }
                list.retain(|s| match s {
                    SwitchStage::Group { windows, .. } => !windows.is_empty(),
                    SwitchStage::Floating(fh) => *fh != h,
                });
            };
            remove_win(&mut self.switch_stages_all);
            let old_len = self.st.switch_stages.len();
            remove_win(&mut self.st.switch_stages);
            if self.st.switch_stages.len() != old_len {
                self.st.selected = self.st.selected.min(self.st.switch_stages.len().saturating_sub(1));
                self.dirty |= topic::VIEW;
            }
            return;
        }
        self.switch_all.retain(|x| *x != h);
        let Some(i) = self.st.switch.iter().position(|x| *x == h) else { return };
        self.st.switch.remove(i);
        let total = self.st.switch.len() + self.st.switcher_pairs().len();
        if total == 0 {
            self.end_switch();
            return;
        }
        self.st.selected = after_closing(self.st.selected, i, total);
        self.dirty |= topic::VIEW;
    }
    /// One row up or down.
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        // Only the tiles: their buttons are spots too.
        let tiles: Vec<(usize, Rect)> = if self.st.stage_switcher_active() {
            self.st
                .switch_stages
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    s.page
                        .out
                        .spots
                        .iter()
                        .find(|sp| match (item, &sp.act) {
                            (SwitchStage::Group { group_id, .. }, Act::StageSwitch(_, gid)) => gid == group_id,
                            (SwitchStage::Floating(h), Act::Window(w)) => w == h,
                            _ => false,
                        })
                        .map(|sp| (i, sp.r))
                })
                .collect()
        } else {
            let mut v: Vec<(usize, Rect)> =
                self.st.switch.iter().enumerate().filter_map(|(i, h)| s.page.out.spots.iter().find(|sp| matches!(sp.act, Act::Window(w) if w == *h)).map(|sp| (i, sp.r))).collect();
            let base = self.st.switch.len();
            for (k, p) in self.st.switcher_pairs().into_iter().enumerate() {
                if let Some(sp) = s.page.out.spots.iter().find(|sp| matches!(sp.act, Act::Pair(a, b) if p.same_windows(a, b))) {
                    v.push((base + k, sp.r));
                }
            }
            v
        };
        let Some(here) = tiles.iter().find(|t| t.0 == self.st.selected).map(|t| t.1) else { return };
        let best = tiles.iter().filter(|(_, r)| (r.y - here.y) * dy > 1.0).min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1).total_cmp(&d(&b.1))
        });
        if let Some(&(i, _)) = best {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let st = &self.st;
        let fits_win = |h: &isize| {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return false };
            let app = st.owner.get(h).map(|o| st.app_name(o)).unwrap_or_default();
            q.is_empty() || smooth_core::search::score(&q, &app).max(smooth_core::search::score(&q, &w.title)).is_some()
        };
        if !self.switch_stages_all.is_empty() {
            let v: Vec<SwitchStage> = self
                .switch_stages_all
                .iter()
                .filter(|item| match item {
                    SwitchStage::Group { windows, .. } => q.is_empty() || windows.iter().any(fits_win),
                    SwitchStage::Floating(h) => fits_win(h),
                })
                .cloned()
                .collect();
            self.st.switch_stages = v;
        } else {
            let v: Vec<isize> = self.switch_all.iter().filter(|h| fits_win(h)).copied().collect();
            self.st.switch = v;
        }
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    /// A key while the menu of a folder is open. Says whether it was for the menu.
    fn folder_key(&mut self, root: u64, k: VIRTUAL_KEY, admin: bool) -> bool {
        use smooth_core::folders::{paginate, step_in_grid, step_page, Step};
        let screen = self.shown.panel.as_ref().and_then(|p| self.screen(p.monitor)).or_else(|| self.screen(self.st.monitor)).or(self.screens.first());
        let ctx = screen.map_or(crate::ui::Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 }, |s| s.ctx);
        let selected = self.st.folder_selected;
        let Some(p) = crate::views::folders::menu_page(&self.st, &ctx, root) else { return false };
        let (slice, per_page, total, cols, back) = (p.slice, p.per_page, p.entries.len(), p.cols, p.back);
        let chosen = p.act(selected.unwrap_or(0), admin);
        let here = slice.end - slice.start;
        match k {
            VK_BACK => {
                let Some(back) = back else { return false };
                self.act(Act::FolderEnter(back), self.keyboard());
            }
            VK_RETURN | VK_SPACE if self.focus.is_none() => {
                let Some(act) = chosen else { return false };
                // So that the keyboard goes on inside a folder.
                self.st.folder_selected = Some(selected.unwrap_or(0));
                self.act(act, self.keyboard());
            }
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT if cols.is_some() && total > 0 => {
                self.show_focus(None);
                let step = match k {
                    VK_UP => Step::Up,
                    VK_DOWN => Step::Down,
                    VK_LEFT => Step::Left,
                    _ => Step::Right,
                };
                let next = selected.map_or(slice.start, |i| step_in_grid(Some(slice.start + i), step, cols.unwrap_or(1), total));
                (self.st.folder_page, self.st.folder_selected) = (next / per_page, Some(next % per_page));
                self.dirty |= topic::VIEW;
            }
            VK_UP | VK_DOWN if here > 0 => {
                self.show_focus(None);
                self.st.folder_selected = Some(match selected {
                    Some(i) if k == VK_UP => (i + here - 1) % here,
                    Some(i) => (i + 1) % here,
                    None if k == VK_UP => here - 1,
                    None => 0,
                });
                self.dirty |= topic::VIEW;
            }
            VK_LEFT | VK_RIGHT if slice.total_pages > 1 => {
                self.show_focus(None);
                let next = paginate(total, step_page(slice.page, if k == VK_LEFT { -1 } else { 1 }, slice.total_pages), per_page);
                self.st.folder_page = next.page;
                self.st.folder_selected = selected.map(|i| i.min((next.end - next.start).saturating_sub(1)));
                self.dirty |= topic::VIEW;
            }
            _ => return false,
        }
        true
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            win::focus(h);
        }
    }

    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from: rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0) });
        self.dirty |= topic::VIEW;
    }
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

/// What a key for a panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Open,
    Close,
    /// What is open is on another screen than the pointer.
    Move,
}
/// `open`: the panel that is open and its screen. `any`: the key closes every panel, not only its own.
fn answer(open: Option<(&What, isize)>, key: &What, here: isize, any: bool) -> Answer {
    match open {
        Some((w, _)) if !any && w != key => Answer::Open,
        Some((_, screen)) if screen == here => Answer::Close,
        Some(_) => Answer::Move,
        None => Answer::Open,
    }
}

/// Which one is chosen once `gone` has left and `left` are there: the same window, or the one that takes its place.
fn after_closing(chosen: usize, gone: usize, left: usize) -> usize {
    (chosen - (gone < chosen) as usize).min(left.saturating_sub(1))
}
fn resolve_switcher_fg(fg: isize, fg_pid: u32, own_hwnds: &[isize], recent_switch: Option<(isize, isize)>, wins: &[(isize, u32)]) -> Option<isize> {
    if let Some((from_fg, to_h)) = recent_switch {
        if (fg == from_fg || fg == 0 || own_hwnds.contains(&fg)) && wins.iter().any(|w| w.0 == to_h) {
            return Some(to_h);
        }
    }
    if fg == 0 || own_hwnds.contains(&fg) {
        return None;
    }
    if wins.iter().any(|w| w.0 == fg) {
        return Some(fg);
    }
    (fg_pid != 0).then(|| wins.iter().find(|w| w.1 == fg_pid).map(|w| w.0)).flatten()
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_slider_is_where_the_pointer_is() {
        let r = rect(100.0, 0.0, 360.0, 40.0);
        // The filled part ends under the pointer.
        for (x, w) in [(100.0, 40.0), (180.0, 80.0), (300.0, 200.0), (460.0, 360.0), (900.0, 360.0)] {
            assert_eq!(r.h + (r.w - r.h) * slide_value(&Slide::Volume, r, true, x, 20.0), w);
        }
        let up = rect(0.0, 0.0, 36.0, 120.0);
        assert_eq!(20.0 + 100.0 * slide_value(&Slide::AppMixer("a".into()), up, false, 10.0, 50.0), 70.0);
        assert_eq!(slide_value(&Slide::AppMixer("a".into()), up, false, 10.0, -50.0), 1.0);
    }

    #[test]
    fn walking_goes_round() {
        assert_eq!([next_of(None, 3, false), next_of(None, 3, true), next_of(Some(2), 3, false), next_of(Some(0), 3, true), next_of(Some(0), 1, false)], [0, 2, 0, 2, 0]);
    }
    #[test]
    fn shift_on_an_app_means_a_new_window() {
        let of = |id: &str, shift, ctrl| match with_keys(Act::App(id.into()), shift, ctrl) {
            Some(Act::App(_)) => "app",
            Some(Act::NewWindow(_)) => "new",
            Some(Act::Admin(_)) => "admin",
            _ => "?",
        };
        assert_eq!([of("a", false, false), of("a", true, false), of("a", true, true), of("a", false, true)], ["app", "new", "admin", "app"]);
        assert_eq!(of("steam:1", true, true), "app");
        assert!(matches!(with_keys(Act::None, true, true), Some(Act::None)));
    }
    #[test]
    fn closing_a_window_keeps_the_chosen_one() {
        for n in 1..7usize {
            for chosen in 0..n {
                for gone in 0..n {
                    let mut v: Vec<usize> = (0..n).collect();
                    v.remove(gone);
                    let now = after_closing(chosen, gone, v.len());
                    if v.is_empty() {
                        assert_eq!(now, 0);
                    } else if gone != chosen {
                        assert_eq!(v[now], chosen);
                    } else {
                        assert_eq!(v[now], if gone + 1 < n { gone + 1 } else { gone - 1 });
                    }
                }
            }
        }
    }
    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }

    #[test]
    fn a_key_opens_its_panel_where_the_pointer_is() {
        let (start, home, clips) = (What::Start, What::Home, What::Clips);
        assert_eq!(answer(None, &start, 1, true), Answer::Open);
        assert_eq!(answer(Some((&start, 1)), &start, 1, true), Answer::Close);
        assert_eq!(answer(Some((&start, 1)), &start, 2, true), Answer::Move);
        // The Windows key closes whatever is open, but only on its own screen.
        assert_eq!(answer(Some((&home, 1)), &start, 1, true), Answer::Close);
        assert_eq!(answer(Some((&home, 1)), &start, 2, true), Answer::Move);
        assert_eq!(answer(Some((&start, 1)), &clips, 1, false), Answer::Open);
        assert_eq!(answer(Some((&clips, 1)), &clips, 2, false), Answer::Move);
    }

    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }

    #[test]
    fn switcher_fg_matches_same_pid_game_window_and_recent_switch() {
        let wins = [(100, 42), (200, 99), (300, 77)];
        let own = [900];
        // Auxiliary/child foreground HWND sharing a game's PID maps to the taskbar game window so index 0 is stepped past.
        assert_eq!(resolve_switcher_fg(105, 42, &own, None, &wins), Some(100));
        // Rapid second tap before Win32 updates foreground keeps the just-switched target as foreground so A <-> B toggles cleanly.
        assert_eq!(resolve_switcher_fg(100, 42, &own, Some((100, 200)), &wins), Some(200));
        // Once Windows focuses a genuinely different window, the recent switch hint no longer overrides it.
        assert_eq!(resolve_switcher_fg(300, 77, &own, Some((100, 200)), &wins), Some(300));
        // Unlisted desktop / Smoove overlay returns None so index 0 is not skipped.
        assert_eq!(resolve_switcher_fg(900, 1, &own, None, &wins), None);
        assert_eq!(resolve_switcher_fg(555, 555, &own, None, &wins), None);
    }
}
