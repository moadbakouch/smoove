//! Workspaces: which windows were open and where, to have them back later.
use crate::layout::land;
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// Front to back.
    pub windows: Vec<Kept>,
}

/// One window, in pixels from the corner of its screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub app: String,
    /// Fallback executable path when `app` is an AUMID or changes between runs.
    pub exe: String,
    pub title: String,
    pub screen: String,
    /// How large that screen was.
    pub of: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

/// A screen that is there now.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub at: Rect,
    pub primary: bool,
}

impl Kept {
    pub fn new(app: &str, title: &str, place: Rect, maximized: bool, on: &Screen) -> Kept {
        Kept {
            app: app.into(),
            exe: String::new(),
            title: title.into(),
            screen: on.name.clone(),
            of: (on.at.w, on.at.h),
            x: place.x - on.at.x,
            y: place.y - on.at.y,
            w: place.w,
            h: place.h,
            maximized,
        }
    }
    pub fn with_exe(mut self, exe: &str) -> Kept {
        self.exe = exe.trim().into();
        self
    }
    /// The primary launch/match identifier: `app` when non-empty, else `exe`.
    pub fn identity(&self) -> &str {
        if !self.app.trim().is_empty() {
            self.app.trim()
        } else {
            self.exe.trim()
        }
    }
    /// Where it goes now. On a screen of another size it keeps its share of it, and if its screen is
    /// gone it comes to the main one.
    pub fn place(&self, screens: &[Screen]) -> Option<Rect> {
        let same = screens.iter().find(|s| s.name == self.screen);
        let s = same.or_else(|| screens.iter().find(|s| s.primary)).or(screens.first())?;
        let (kx, ky) = if self.of.0 > 0.0 && self.of.1 > 0.0 { (s.at.w / self.of.0, s.at.h / self.of.1) } else { (1.0, 1.0) };
        let r = rect((s.at.x + self.x * kx).round(), (s.at.y + self.y * ky).round(), (self.w * kx).round(), (self.h * ky).round());
        if self.maximized {
            // A maximized window's normal rect must still have its center on the target monitor so
            // `MonitorFromPoint(place.cx(), place.cy())` always picks the intended screen.
            if s.at.contains(r.cx(), r.cy()) {
                return Some(r);
            }
            return Some(fallback_normal_rect(s.at));
        }
        // It may have hung over an edge on purpose, but some of it has to be there to be grabbed.
        let seen = r.right() > s.at.x + 80.0 && r.x < s.at.right() - 80.0 && r.y >= s.at.y - 20.0 && r.y < s.at.bottom() - 40.0;
        Some(if seen { r } else { land((r.w, r.h), (s.at.cx(), s.at.cy()), s.at) })
    }
}

/// A sensible centered unmaximized rectangle inside `monitor`.
pub fn fallback_normal_rect(monitor: Rect) -> Rect {
    let w = (monitor.w * 0.78).round().clamp(320.0, monitor.w);
    let h = (monitor.h * 0.78).round().clamp(240.0, monitor.h);
    rect((monitor.cx() - w / 2.0).round(), (monitor.cy() - h / 2.0).round(), w, h)
}

/// Converts Windows' `WINDOWPLACEMENT.rcNormalPosition` (workspace coordinates, shifted by `work_offset`
/// relative to screen coordinates) to screen coordinates, ensuring a maximized window's saved rect stays
/// anchored on `active_monitor` (even when Windows kept `rcNormalPosition` on a different display).
pub fn normal_rect_from_work(work_normal: Rect, work_offset: (f32, f32), active_monitor: Rect) -> Rect {
    let screen_r = rect(work_normal.x + work_offset.0, work_normal.y + work_offset.1, work_normal.w, work_normal.h);
    if screen_r.w > 40.0 && screen_r.h > 40.0 && active_monitor.contains(screen_r.cx(), screen_r.cy()) {
        screen_r
    } else {
        fallback_normal_rect(active_monitor)
    }
}

/// Converts a screen-coordinate rectangle into Windows `WINDOWPLACEMENT.rcNormalPosition` work-area coordinates.
pub fn work_rect_from_screen(screen_r: Rect, work_offset: (f32, f32)) -> Rect {
    rect(screen_r.x - work_offset.0, screen_r.y - work_offset.1, screen_r.w, screen_r.h)
}

/// Whether an open window `(app, exe)` belongs to kept window `k` (case-insensitive, with exe fallback).
pub fn matches_app(k: &Kept, open_app: &str, open_exe: &str) -> bool {
    let same = |a: &str, b: &str| !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b);
    same(&k.app, open_app) || same(&k.exe, open_exe) || same(&k.app, open_exe) || same(&k.exe, open_app)
}

/// Which open window takes the place of which kept one: of the same app (or exe), preferring exact title,
/// then shared title prefix/word, then any remaining window of that app.
/// `open` are `(hwnd, app, exe, title)`, front to back.
pub fn assign(kept: &[Kept], open: &[(isize, &str, &str, &str)]) -> Vec<Option<isize>> {
    let mut out = vec![None; kept.len()];
    let mut used = HashSet::new();
    for pass in 0..3u8 {
        for (k, slot) in kept.iter().zip(&mut out) {
            if slot.is_some() {
                continue;
            }
            *slot = open
                .iter()
                .find(|o| {
                    if used.contains(&o.0) || !matches_app(k, o.1, o.2) {
                        return false;
                    }
                    match pass {
                        0 => !k.title.is_empty() && o.3.eq_ignore_ascii_case(&k.title),
                        1 => {
                            let kt = k.title.trim().to_ascii_lowercase();
                            let ot = o.3.trim().to_ascii_lowercase();
                            kt.len() >= 4 && ot.len() >= 4 && (ot.contains(&kt) || kt.contains(&ot))
                        }
                        _ => true,
                    }
                })
                .map(|o| o.0);
            used.extend(*slot);
        }
    }
    out
}

/// Ensures workspace IDs are non-zero and unique, trims names, and drops empty window entries.
pub fn repair(spaces: &mut [Space]) {
    let mut next_id = spaces.iter().map(|s| s.id).max().unwrap_or(0);
    let mut seen = HashSet::new();
    for s in spaces.iter_mut() {
        if s.id == 0 || !seen.insert(s.id) {
            loop {
                next_id = next_id.wrapping_add(1).max(1);
                if seen.insert(next_id) {
                    s.id = next_id;
                    break;
                }
            }
        }
        s.name = s.name.trim().to_string();
        if s.name.is_empty() {
            s.name = format!("Workspace {}", s.id);
        }
        s.windows.retain(|w| !w.app.trim().is_empty() || !w.exe.trim().is_empty());
        for w in &mut s.windows {
            w.app = w.app.trim().to_string();
            w.exe = w.exe.trim().to_string();
        }
    }
}

/// A name nobody has yet.
pub fn fresh_name(base: &str, list: &[Space]) -> String {
    (1..).map(|n| format!("{base} {n}")).find(|n| list.iter().all(|s| !s.name.eq_ignore_ascii_case(n))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(name: &str, x: f32, w: f32, h: f32) -> Screen {
        Screen { name: name.into(), at: rect(x, 0.0, w, h), primary: x == 0.0 }
    }
    fn kept(app: &str, exe: &str, title: &str) -> Kept {
        Kept { app: app.into(), exe: exe.into(), title: title.into(), ..Default::default() }
    }
    #[test]
    fn windows_come_back_to_their_screen() {
        let (a, b) = (screen("A", 0.0, 1920.0, 1080.0), screen("B", -1080.0, 1080.0, 1920.0));
        let r = rect(-1000.0, 300.0, 800.0, 600.0);
        let k = Kept::new("x", "t", r, false, &b);
        assert_eq!(k.place(&[a.clone(), b.clone()]), Some(r));
        // The screen moved to the other side: the window goes along.
        assert_eq!(k.place(&[a.clone(), screen("B", 1920.0, 1080.0, 1920.0)]).unwrap().x, 2000.0);
        // Without it, the main one, in full view.
        let p = k.place(std::slice::from_ref(&a)).unwrap();
        assert!(p.x >= 0.0 && p.right() <= 1920.0 && p.y >= -20.0 && p.bottom() <= 1080.0, "{p:?}");
        // Twice the pixels, twice the size.
        let half = Kept::new("x", "t", rect(960.0, 0.0, 960.0, 1080.0), false, &a);
        assert_eq!(half.place(&[screen("A", 0.0, 3840.0, 2160.0)]), Some(rect(1920.0, 0.0, 1920.0, 2160.0)));
        // Snapped windows stick out by their invisible edges.
        let snapped = rect(-7.0, 0.0, 974.0, 1087.0);
        assert_eq!(Kept::new("x", "t", snapped, false, &a).place(&[a]), Some(snapped));
        assert_eq!(k.place(&[]), None);
    }
    #[test]
    fn maximized_work_area_conversion_keeps_window_on_active_monitor() {
        let mon_a = rect(0.0, 0.0, 1920.0, 1080.0);
        let mon_b = rect(1920.0, 0.0, 1920.0, 1080.0);
        // Top bar offsets work area by +56px vertically.
        let converted = normal_rect_from_work(rect(100.0, 0.0, 900.0, 700.0), (0.0, 56.0), mon_a);
        assert_eq!(converted, rect(100.0, 56.0, 900.0, 700.0));
        assert_eq!(work_rect_from_screen(converted, (0.0, 56.0)), rect(100.0, 0.0, 900.0, 700.0));

        // Window maximized on Monitor B while Windows kept rcNormalPosition on Monitor A:
        // must anchor on Monitor B instead of inheriting Monitor A's coordinates.
        let fixed = normal_rect_from_work(rect(100.0, 100.0, 800.0, 600.0), (0.0, 0.0), mon_b);
        assert!(mon_b.contains(fixed.cx(), fixed.cy()), "expected on mon_b, got {fixed:?}");
    }
    #[test]
    fn every_window_is_used_once_with_case_insensitive_and_exe_fallback() {
        let k = [kept("Web", r"C:\Apps\web.exe", "Mail"), kept("Web", r"C:\Apps\web.exe", "News"), kept("Code", r"C:\Apps\code.exe", "main.rs"), kept(r"c:\apps\chat.exe", r"C:\Apps\chat.exe", "")];
        let open = [
            (1, "web", r"C:\Apps\web.exe", "Something else"),
            (2, "WEB", r"C:\Apps\web.exe", "mail"),
            (3, "Code.AUMID", r"C:\Apps\code.exe", "main.rs - Smoove"),
            (4, "Chat.App", r"C:\Apps\chat.exe", "Chat"),
        ];
        assert_eq!(assign(&k, &open), [Some(2), Some(1), Some(3), Some(4)]);
        assert_eq!(assign(&k, &[]), [None; 4]);
    }
    #[test]
    fn repair_cleans_duplicate_ids_and_empty_windows() {
        let mut list =
            vec![Space { id: 0, name: "  ".into(), windows: vec![kept("", "", "Ghost"), kept("Code", "", "App")] }, Space { id: 1, name: " Work ".into(), windows: vec![kept("Web", "", "Tab")] }];
        repair(&mut list);
        assert_ne!(list[0].id, 0);
        assert_ne!(list[0].id, list[1].id);
        assert_eq!(list[0].windows.len(), 1);
        assert_eq!(list[1].name, "Work");
    }
    #[test]
    fn names_are_not_given_twice() {
        let s = |n: &str| Space { name: n.into(), ..Default::default() };
        assert_eq!(fresh_name("Workspace", &[s("Workspace 1"), s("Games")]), "Workspace 2");
    }
}
