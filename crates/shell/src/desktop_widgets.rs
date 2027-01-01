//! Widgets on the desktop (clock, weather, music), under all windows. They can be dragged, and made larger in the
//! bottom right corner. In games, and when they are switched off, there are none at all.
use crate::skin::{text, Pane, Skin};
use crate::ui::g;
use smooth_compose::{Align, Gfx, Painter};
use smooth_core::rect;
use smooth_platform::util::{hwnd, id};
use smooth_platform::Post;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    Clock,
    Weather,
    Music,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEvent {
    Moved(WidgetKind, f32, f32, f32, f32),
    MediaPrev,
    MediaToggle,
    MediaNext,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSpec {
    pub kind: WidgetKind,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub skin: Skin,
    pub title: String,
    pub subtitle: String,
    pub detail: String,
    pub playing: bool,
}

struct WinState {
    pane: Rc<Pane>,
    kind: WidgetKind,
    rect: (i32, i32, i32, i32),
    drag_mode: u8, // 0 = none, 1 = move, 2 = resize
    drag_origin_cursor: (i32, i32),
    drag_origin_rect: (i32, i32, i32, i32),
    last_spec: Option<WidgetSpec>,
}

thread_local! {
    static WIDGETS: RefCell<HashMap<isize, WinState>> = RefCell::new(HashMap::new());
    static POST: RefCell<Option<Post<WidgetEvent>>> = const { RefCell::new(None) };
}

/// Manages up to three desktop-layer widget windows (`Clock`, `Weather`, `Music`).
#[derive(Default)]
pub struct DesktopWidgetHost {
    handles: HashMap<WidgetKind, isize>,
}

impl DesktopWidgetHost {
    pub fn set_post(&self, post: Post<WidgetEvent>) {
        POST.set(Some(post));
    }

    pub fn sync(&mut self, gfx: &Rc<Gfx>, specs: &[WidgetSpec]) {
        // Destroy any widgets that are no longer enabled.
        let keep: Vec<WidgetKind> = specs.iter().map(|s| s.kind).collect();
        let drop_kinds: Vec<WidgetKind> = self.handles.keys().copied().filter(|k| !keep.contains(k)).collect();
        for k in drop_kinds {
            if let Some(h) = self.handles.remove(&k) {
                destroy_widget(h);
            }
        }
        for spec in specs {
            let mut clamped = spec.clone();
            clamp_to_virtual_desktop(&mut clamped);
            let spec = &clamped;
            let h = if let Some(&existing) = self.handles.get(&spec.kind) {
                existing
            } else if let Some(created) = create_widget(gfx, spec) {
                self.handles.insert(spec.kind, created);
                created
            } else {
                continue;
            };
            let changed = WIDGETS.with_borrow_mut(|map| {
                let st = map.get_mut(&h)?;
                if st.drag_mode != 0 || st.last_spec.as_ref() == Some(spec) && !st.pane.stale() {
                    return None;
                }
                st.rect = (spec.x, spec.y, spec.w, spec.h);
                Some((st.pane.clone(), st.last_spec.replace(spec.clone())))
            });
            if let Some((pane, was)) = changed {
                paint_widget(&pane, spec, was.as_ref());
            }
        }
    }

    pub fn hide_all(&mut self) {
        let all: Vec<isize> = self.handles.drain().map(|(_, h)| h).collect();
        for h in all {
            destroy_widget(h);
        }
    }
}

impl Drop for DesktopWidgetHost {
    fn drop(&mut self) {
        self.hide_all();
    }
}

fn destroy_widget(h: isize) {
    // The window goes with it, and sends messages while it does.
    let gone = WIDGETS.with_borrow_mut(|m| m.remove(&h));
    drop(gone);
}

fn create_widget(gfx: &Rc<Gfx>, spec: &WidgetSpec) -> Option<isize> {
    let pane = Rc::new(Pane::new(gfx, w!("SmooveDesktopWidget"), Some(widget_proc), WS_EX_NOACTIVATE, (spec.w, spec.h)).ok()?);
    let rect = (spec.x, spec.y, spec.w, spec.h);
    let state = WinState { pane: pane.clone(), kind: spec.kind, rect, drag_mode: 0, drag_origin_cursor: (0, 0), drag_origin_rect: rect, last_spec: Some(spec.clone()) };
    WIDGETS.with_borrow_mut(|m| m.insert(pane.win, state));
    paint_widget(&pane, spec, None);
    crate::win::visible(pane.win, true);
    Some(pane.win)
}

unsafe extern "system" fn widget_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hid = id(h);
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_WINDOWPOSCHANGING => {
            // Keep desktop widgets strictly below all normal windows at all times.
            unsafe {
                let wp = &mut *(l.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let mut media_evt = None;
            let mut capture = false;
            WIDGETS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                let (_, _, rw, rh) = st.rect;
                // Music transport buttons along the bottom row.
                if st.kind == WidgetKind::Music && py >= rh - 36 && px < rw - 24 {
                    if px < rw / 3 {
                        media_evt = Some(WidgetEvent::MediaPrev);
                    } else if px < (rw * 2) / 3 {
                        media_evt = Some(WidgetEvent::MediaToggle);
                    } else {
                        media_evt = Some(WidgetEvent::MediaNext);
                    }
                    return;
                }
                st.drag_mode = if px >= rw - 20 && py >= rh - 20 { 2 } else { 1 };
                st.drag_origin_cursor = (pt.x, pt.y);
                st.drag_origin_rect = st.rect;
                capture = true;
            });
            if let Some(ev) = media_evt {
                POST.with_borrow(|p| {
                    if let Some(p) = p {
                        p(ev);
                    }
                });
            } else if capture {
                unsafe {
                    SetCapture(h);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let mut repaint = None;
            WIDGETS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if st.drag_mode == 0 {
                    return;
                }
                let dx = pt.x - st.drag_origin_cursor.0;
                let dy = pt.y - st.drag_origin_cursor.1;
                let (ox, oy, ow, oh) = st.drag_origin_rect;
                if st.drag_mode == 1 {
                    st.rect = (ox + dx, oy + dy, ow, oh);
                } else {
                    st.rect = (ox, oy, (ow + dx).clamp(180, 560), (oh + dy).clamp(84, 340));
                }
                if let Some(spec) = st.last_spec.as_mut() {
                    let was = spec.clone();
                    (spec.x, spec.y, spec.w, spec.h) = st.rect;
                    clamp_to_virtual_desktop(spec);
                    st.rect = (spec.x, spec.y, spec.w, spec.h);
                    repaint = Some((st.pane.clone(), spec.clone(), was));
                }
            });
            if let Some((pane, spec, was)) = repaint {
                paint_widget(&pane, &spec, Some(&was));
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let mut done = None;
            WIDGETS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    if st.drag_mode != 0 {
                        st.drag_mode = 0;
                        let (x, y, w, h_px) = st.rect;
                        done = Some(WidgetEvent::Moved(st.kind, x as f32, y as f32, w as f32, h_px as f32));
                    }
                }
            });
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(ev) = done {
                POST.with_borrow(|p| {
                    if let Some(p) = p {
                        p(ev);
                    }
                });
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            let mut done = None;
            WIDGETS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    if st.drag_mode != 0 {
                        st.drag_mode = 0;
                        let (x, y, w, h_px) = st.rect;
                        done = Some(WidgetEvent::Moved(st.kind, x as f32, y as f32, w as f32, h_px as f32));
                    }
                }
            });
            if let Some(ev) = done {
                POST.with_borrow(|p| {
                    if let Some(p) = p {
                        p(ev);
                    }
                });
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}

/// Put it where it belongs and paint it again.
fn paint_widget(pane: &Pane, spec: &WidgetSpec, was: Option<&WidgetSpec>) {
    if was.is_none_or(|w| w.skin != spec.skin) {
        let _ = pane.style(&spec.skin);
    }
    unsafe {
        let _ = SetWindowPos(hwnd(pane.win), Some(HWND_BOTTOM), spec.x, spec.y, spec.w, spec.h, SWP_NOACTIVATE | SWP_NOREDRAW);
    }
    // Moving alone changes nothing in it.
    let moved = was.is_some_and(|w| WidgetSpec { x: spec.x, y: spec.y, ..w.clone() } == *spec);
    if !moved || pane.stale() {
        let _ = pane.paint((spec.w, spec.h), RADIUS * spec.skin.corners, 1.0, |p| draw(p, spec));
    }
}

pub const RADIUS: f32 = 22.0;
/// The row of buttons under the music.
const BUTTONS: f32 = 36.0;

pub fn draw(p: &Painter, spec: &WidgetSpec) {
    let c = &spec.skin.pal;
    let mut a = p.area().inset(18.0, 0.0);
    a.cut_top(14.0);
    let size = match spec.kind {
        WidgetKind::Clock => (spec.h as f32 * 0.44).clamp(24.0, 54.0),
        WidgetKind::Weather => (spec.h as f32 * 0.36).clamp(22.0, 42.0),
        WidgetKind::Music => 18.0,
    };
    text(p, &spec.title, a.cut_top(size + 8.0), size, 700, Align::Left, c.text);
    if !spec.subtitle.is_empty() {
        text(p, &spec.subtitle, a.cut_top(22.0), 15.0, 400, Align::Left, c.dim);
    }
    if !spec.detail.is_empty() {
        text(p, &spec.detail, a.cut_top(20.0), 13.0, 600, Align::Left, c.accent);
    }
    let all = p.area();
    if spec.kind == WidgetKind::Music {
        let row = rect(0.0, all.h - BUTTONS, all.w, BUTTONS - 6.0);
        for (r, (glyph, col)) in row.columns(3, 0.0).into_iter().zip([(g::PREV, c.text), (if spec.playing { g::PAUSE } else { g::PLAY }, c.accent), (g::NEXT, c.text)]) {
            p.icon(glyph, r, 16.0, col);
        }
    }
    // Here it is made larger.
    for n in 0..3 {
        let d = 4.0 * n as f32;
        p.circle(all.w - 9.0 - d, all.h - 17.0 + d, 1.1, c.faint);
    }
}

fn clamp_to_virtual_desktop(spec: &mut WidgetSpec) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw > 0 && vh > 0 {
            let max_x = (vx + vw - spec.w.min(vw)).max(vx);
            let max_y = (vy + vh - spec.h.min(vh)).max(vy);
            spec.x = spec.x.clamp(vx, max_x);
            spec.y = spec.y.clamp(vy, max_y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_widget_far_away_comes_back_onto_the_desktop() {
        let pal = smooth_core::color::Palette::new(true, smooth_core::color::rgb(0x7aa2f7), 0.7);
        let mut off = WidgetSpec {
            kind: WidgetKind::Clock,
            x: -99_999,
            y: 99_999,
            w: 240,
            h: 110,
            skin: Skin { pal, corners: 1.0, solid: false, font: 0 },
            title: String::new(),
            subtitle: String::new(),
            detail: String::new(),
            playing: false,
        };
        clamp_to_virtual_desktop(&mut off);
        assert!(off.x > -50_000 && off.y < 50_000);
    }
}
