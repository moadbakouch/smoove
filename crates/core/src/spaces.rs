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
    /// StageFlow layout snapshot (center stage + parked side-strip groups) when saved with StageFlow active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<SpaceStage>,
}

/// One StageFlow group saved inside a Workspace (indices reference `Space::windows`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpaceStageGroup {
    /// Indices into `Space::windows`.
    pub windows: Vec<usize>,
    /// Index into `Space::windows` for `StageGroup::last_active`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_window: Option<usize>,
    /// True if this group was the active center stage on its monitor.
    #[serde(default)]
    pub active: bool,
    /// Relative recency rank (higher = closer to top of side strip).
    #[serde(default)]
    pub last_used: u64,
    /// True if minimized to bar (`parked_to_bar`).
    #[serde(default)]
    pub parked_to_bar: bool,
}

/// Persisted StageFlow layout metadata attached to a saved `Space`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpaceStage {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SpaceStageGroup>,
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
    /// Stable hardware monitor identifier (`EnumDisplayDevicesW` `DeviceID`) so unplugging/replugging
    /// or `\\.\DISPLAYn` renumbering still maps back to the exact physical monitor.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub monitor_id: String,
    /// Sorted monitor slot when saved (`0` = primary, `1` = first secondary, …), used when the
    /// saved physical monitor was replaced by another external display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor_slot: Option<usize>,
    /// How large that screen was.
    pub of: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
    /// Visible window frame (`DWMWA_EXTENDED_FRAME_BOUNDS`) normalized to the saved screen's work
    /// area (`[x, y, w, h]` fractions in `0.0..1.0`), so split screens stay flush across DPI, bar height, and monitor changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<[f32; 4]>,
    /// Whether the saved screen was upright (portrait, `work.h > work.w`), so full-span split screens
    /// adapt between portrait and landscape displays.
    #[serde(default)]
    pub upright: bool,
    /// Explicit front-to-back focus/Z-order index captured when saved (`0` = frontmost focused window).
    #[serde(default)]
    pub z_order: u32,
}

/// Per-app window placement rule applied once when a new window of `app` launches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    pub app: String,
    pub screen: String,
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
    /// Stable hardware monitor identifier, if available.
    pub device_id: String,
    /// Full monitor bounds (`rcMonitor`).
    pub at: Rect,
    /// Usable work area (`rcWork`, excluding taskbar/Smoove strip). Falls back to `at` when empty.
    pub work: Rect,
    pub primary: bool,
}

impl Screen {
    pub fn work_area(&self) -> Rect {
        if self.work.w > 0.0 && self.work.h > 0.0 {
            self.work
        } else {
            self.at
        }
    }
}

/// Whether normalized work-area rect `f` is a full-span split tile (fills one axis and shares the other).
fn is_split_span(f: Rect) -> bool {
    let horiz_split = f.h >= 0.90 && f.w <= 0.85 && f.x >= -0.02 && f.x + f.w <= 1.02;
    let vert_split = f.w >= 0.90 && f.h <= 0.85 && f.y >= -0.02 && f.y + f.h <= 1.02;
    horiz_split || vert_split
}

impl Kept {
    pub fn new(app: &str, title: &str, place: Rect, maximized: bool, on: &Screen) -> Kept {
        Kept {
            app: app.into(),
            exe: String::new(),
            title: title.into(),
            screen: on.name.clone(),
            monitor_id: on.device_id.clone(),
            monitor_slot: None,
            of: (on.at.w, on.at.h),
            x: place.x - on.at.x,
            y: place.y - on.at.y,
            w: place.w,
            h: place.h,
            maximized,
            frame: None,
            upright: on.work_area().h > on.work_area().w,
            z_order: 0,
        }
    }
    pub fn with_z_order(mut self, z: u32) -> Kept {
        self.z_order = z;
        self
    }
    pub fn with_exe(mut self, exe: &str) -> Kept {
        self.exe = exe.trim().into();
        self
    }
    /// Record the window's visible frame normalized to `on`'s work area and its monitor slot so
    /// split-screen layouts restore cleanly even after monitors are added, removed, or renumbered.
    pub fn with_visible(mut self, visible: Rect, on: &Screen, slot: usize) -> Kept {
        self.monitor_id = on.device_id.clone();
        self.monitor_slot = Some(slot);
        let work = on.work_area();
        self.upright = work.h > work.w;
        if !self.maximized && work.w > 0.0 && work.h > 0.0 && visible.w > 20.0 && visible.h > 20.0 {
            let rx = ((visible.x - work.x) / work.w).clamp(-0.25, 1.0);
            let ry = ((visible.y - work.y) / work.h).clamp(-0.25, 1.0);
            let rw = (visible.w / work.w).clamp(0.05, 1.25);
            let rh = (visible.h / work.h).clamp(0.05, 1.25);
            self.frame = Some([rx, ry, rw, rh]);
        }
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
    /// Pick the best current screen for this window:
    /// 1. Same physical monitor (`device_id`)
    /// 2. Same Windows device name (`\\.\DISPLAYn`)
    /// 3. Same sorted monitor slot (e.g. swapped secondary monitor)
    /// 4. Primary screen (when its original monitor was removed), or first available.
    pub fn target_screen<'a>(&self, screens: &'a [Screen]) -> Option<&'a Screen> {
        if !self.monitor_id.is_empty() {
            if let Some(s) = screens.iter().find(|s| !s.device_id.is_empty() && s.device_id.eq_ignore_ascii_case(&self.monitor_id)) {
                return Some(s);
            }
        }
        if !self.screen.is_empty() {
            if let Some(s) = screens.iter().find(|s| s.name == self.screen) {
                return Some(s);
            }
        }
        if let Some(slot) = self.monitor_slot {
            if let Some(s) = screens.get(slot) {
                return Some(s);
            }
        }
        screens.iter().find(|s| s.primary).or(screens.first())
    }
    /// Where it goes now, plus whether the returned rectangle is a visible frame (`true`, needs DWM
    /// invisible-border compensation) or a legacy raw `GetWindowRect` (`false`).
    pub fn place_visible(&self, screens: &[Screen]) -> Option<(Rect, bool)> {
        let s = self.target_screen(screens)?;
        if !self.maximized {
            if let Some([fx, fy, fw, fh]) = self.frame {
                let mut f = rect(fx, fy, fw, fh);
                let work = s.work_area();
                let target_upright = work.h > work.w;
                if self.upright != target_upright && is_split_span(f) {
                    f = rect(f.y, f.x, f.h, f.w);
                }
                let x = (work.x + f.x * work.w).round();
                let y = (work.y + f.y * work.h).round();
                let right = (work.x + (f.x + f.w) * work.w).round();
                let bottom = (work.y + (f.y + f.h) * work.h).round();
                let mut r = rect(x, y, (right - x).max(120.0), (bottom - y).max(90.0));
                if f.x >= -0.02 && f.y >= -0.02 && f.x + f.w <= 1.02 && f.y + f.h <= 1.02 {
                    let nx = r.x.clamp(work.x, (work.right() - 120.0).max(work.x));
                    let ny = r.y.clamp(work.y, (work.bottom() - 90.0).max(work.y));
                    let nr = r.right().clamp(nx + 120.0, work.right());
                    let nb = r.bottom().clamp(ny + 90.0, work.bottom());
                    r = rect(nx, ny, (nr - nx).max(120.0), (nb - ny).max(90.0));
                    return Some((r, true));
                }
                let seen = r.right() > work.x + 80.0 && r.x < work.right() - 80.0 && r.y >= work.y - 20.0 && r.y < work.bottom() - 40.0;
                return Some((if seen { r } else { land((r.w.min(work.w), r.h.min(work.h)), (work.cx(), work.cy()), work) }, true));
            }
        }
        let (kx, ky) = if self.of.0 > 0.0 && self.of.1 > 0.0 { (s.at.w / self.of.0, s.at.h / self.of.1) } else { (1.0, 1.0) };
        let r = rect((s.at.x + self.x * kx).round(), (s.at.y + self.y * ky).round(), (self.w * kx).round(), (self.h * ky).round());
        if self.maximized {
            // A maximized window's normal rect must still have its center on the target monitor so
            // `MonitorFromPoint(place.cx(), place.cy())` always picks the intended screen.
            if s.at.contains(r.cx(), r.cy()) {
                return Some((r, false));
            }
            return Some((fallback_normal_rect(s.at), false));
        }
        // It may have hung over an edge on purpose, but some of it has to be there to be grabbed.
        let seen = r.right() > s.at.x + 80.0 && r.x < s.at.right() - 80.0 && r.y >= s.at.y - 20.0 && r.y < s.at.bottom() - 40.0;
        Some((if seen { r } else { land((r.w, r.h), (s.at.cx(), s.at.cy()), s.at) }, false))
    }
    /// Where it goes now. On a screen of another size it keeps its share of it, and if its screen is
    /// gone it comes to the main one.
    pub fn place(&self, screens: &[Screen]) -> Option<Rect> {
        self.place_visible(screens).map(|(r, _)| r)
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
        let mut remap = vec![None; s.windows.len()];
        let mut kept = Vec::with_capacity(s.windows.len());
        for (old_idx, mut w) in std::mem::take(&mut s.windows).into_iter().enumerate() {
            if !w.app.trim().is_empty() || !w.exe.trim().is_empty() {
                w.app = w.app.trim().to_string();
                w.exe = w.exe.trim().to_string();
                remap[old_idx] = Some(kept.len());
                kept.push(w);
            }
        }
        s.windows = kept;
        if let Some(st) = &mut s.stage {
            for g in &mut st.groups {
                let mut seen_idx = HashSet::new();
                g.windows = g.windows.iter().filter_map(|&idx| remap.get(idx).copied().flatten()).filter(|&idx| seen_idx.insert(idx)).collect();
                let had_active = g.active_window.is_some();
                let remapped_active = g.active_window.and_then(|idx| remap.get(idx).copied().flatten()).filter(|idx| g.windows.contains(idx));
                g.active_window = remapped_active.or_else(|| had_active.then(|| g.windows.last().copied()).flatten());
            }
            st.groups.retain(|g| !g.windows.is_empty());
        }
    }
}

/// A name nobody has yet.
pub fn fresh_name(base: &str, list: &[Space]) -> String {
    (1..).map(|n| format!("{base} {n}")).find(|n| list.iter().all(|s| !s.name.eq_ignore_ascii_case(n))).unwrap_or_default()
}

/// The open windows `(window, app, program)` of apps that have no part in this workspace at all. Another window of an app that
/// does belong to it is not one of them.
pub fn strangers(space: &Space, open: &[(isize, &str, &str)]) -> Vec<isize> {
    let same = |a: &str, b: &str| !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim());
    let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or("").trim().to_string();
    let belongs = |app: &str, exe: &str| space.windows.iter().any(|k| same(&k.app, app) || same(&k.exe, exe) || same(&k.app, exe) || same(&file(&k.exe), &file(exe)));
    open.iter().filter(|(_, app, exe)| !(app.trim().is_empty() && exe.trim().is_empty()) && !belongs(app, exe)).map(|w| w.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(name: &str, x: f32, w: f32, h: f32) -> Screen {
        let r = rect(x, 0.0, w, h);
        Screen { name: name.into(), device_id: String::new(), at: r, work: r, primary: x == 0.0 }
    }
    fn screen_with(name: &str, device_id: &str, at: Rect, work: Rect, primary: bool) -> Screen {
        Screen { name: name.into(), device_id: device_id.into(), at, work, primary }
    }
    fn kept(app: &str, exe: &str, title: &str) -> Kept {
        Kept { app: app.into(), exe: exe.into(), title: title.into(), ..Default::default() }
    }
    #[test]
    fn only_apps_outside_the_workspace_are_strangers() {
        let s = Space { id: 1, name: "2".into(), windows: vec![kept("Discord", r"C:\D\app-1.0\Discord.exe", "d"), kept("Brave", r"C:\B\brave.exe", "b")], stage: None };
        let open = [
            (1, "Spotify", r"C:\S\Spotify.exe"),
            (2, "Claude", r"C:\C\claude.exe"),
            // The same app after an update, and a second window of one that belongs.
            (3, "", r"C:\D\app-1.1\discord.exe"),
            (4, "brave", r"C:\B\brave.exe"),
            // Nobody knows what this is.
            (5, "", " "),
        ];
        assert_eq!(strangers(&s, &open), vec![1, 2]);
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
        let mut list = vec![
            Space { id: 0, name: "  ".into(), windows: vec![kept("", "", "Ghost"), kept("Code", "", "App")], stage: None },
            Space { id: 1, name: " Work ".into(), windows: vec![kept("Web", "", "Tab")], stage: None },
        ];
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
    #[test]
    fn split_screens_survive_monitor_renumber_removal_swap_and_orientation_change() {
        let mon1 = screen_with(r"\\.\DISPLAY1", "PNP#MON1", rect(0.0, 0.0, 1920.0, 1080.0), rect(0.0, 0.0, 1920.0, 1024.0), true);
        let mon2 = screen_with(r"\\.\DISPLAY2", "PNP#MON2", rect(1920.0, 0.0, 1080.0, 1920.0), rect(1920.0, 0.0, 1080.0, 1920.0), false);

        // Save a side-by-side split on mon1 and a stacked split on vertical mon2.
        let left = Kept::new("Browser", "B", rect(-7.0, 0.0, 974.0, 1031.0), false, &mon1).with_visible(rect(0.0, 0.0, 960.0, 1024.0), &mon1, 0);
        let right = Kept::new("Code", "C", rect(953.0, 0.0, 974.0, 1031.0), false, &mon1).with_visible(rect(960.0, 0.0, 960.0, 1024.0), &mon1, 0);
        let top = Kept::new("Discord", "D", rect(1913.0, 0.0, 1094.0, 967.0), false, &mon2).with_visible(rect(1920.0, 0.0, 1080.0, 960.0), &mon2, 1);
        let bot = Kept::new("Spotify", "S", rect(1913.0, 960.0, 1094.0, 967.0), false, &mon2).with_visible(rect(1920.0, 960.0, 1080.0, 960.0), &mon2, 1);

        // 1. Reconnect mon2 with a new Windows display number (`DISPLAY4`) and moved to the left: matches by `device_id`.
        let mon2_replugged = screen_with(r"\\.\DISPLAY4", "PNP#MON2", rect(-1080.0, 0.0, 1080.0, 1920.0), rect(-1080.0, 0.0, 1080.0, 1920.0), false);
        let both = [mon1.clone(), mon2_replugged];
        assert_eq!(left.place_visible(&both), Some((rect(0.0, 0.0, 960.0, 1024.0), true)));
        assert_eq!(right.place_visible(&both), Some((rect(960.0, 0.0, 960.0, 1024.0), true)));
        assert_eq!(top.place_visible(&both), Some((rect(-1080.0, 0.0, 1080.0, 960.0), true)));
        assert_eq!(bot.place_visible(&both), Some((rect(-1080.0, 960.0, 1080.0, 960.0), true)));

        // 2. Remove mon2 completely: top+bottom portrait split adapts cleanly into left+right split inside mon1's work area.
        let solo = [mon1.clone()];
        assert_eq!(top.place_visible(&solo), Some((rect(0.0, 0.0, 960.0, 1024.0), true)));
        assert_eq!(bot.place_visible(&solo), Some((rect(960.0, 0.0, 960.0, 1024.0), true)));

        // 3. Plug in a DIFFERENT landscape secondary monitor (2560x1440 with top bar offset): uses monitor_slot=1 and adapts split.
        let mon2_other = screen_with(r"\\.\DISPLAY5", "PNP#OTHER", rect(1920.0, 0.0, 2560.0, 1440.0), rect(1920.0, 56.0, 2560.0, 1384.0), false);
        let swapped = [mon1, mon2_other];
        assert_eq!(top.place_visible(&swapped), Some((rect(1920.0, 56.0, 1280.0, 1384.0), true)));
        assert_eq!(bot.place_visible(&swapped), Some((rect(3200.0, 56.0, 1280.0, 1384.0), true)));
    }

    #[test]
    fn stage_workspace_json_roundtrip_and_legacy_backwards_compat() {
        let mon = screen_with(r"\\.\DISPLAY1", "PNP#MON1", rect(0.0, 0.0, 1920.0, 1080.0), rect(0.0, 0.0, 1920.0, 1024.0), true);
        let w_active_a = Kept::new("Code", "main.rs", rect(360.0, 40.0, 740.0, 940.0), false, &mon).with_visible(rect(367.0, 40.0, 726.0, 933.0), &mon, 0);
        let w_active_b = Kept::new("Terminal", "pwsh", rect(1100.0, 40.0, 760.0, 940.0), false, &mon).with_visible(rect(1107.0, 40.0, 746.0, 933.0), &mon, 0);
        let w_parked = Kept::new("Brave", "Docs", rect(420.0, 90.0, 1100.0, 820.0), false, &mon).with_visible(rect(427.0, 90.0, 1086.0, 813.0), &mon, 0);
        let space = Space {
            id: 7,
            name: "Stage Coding".into(),
            windows: vec![w_active_a, w_active_b, w_parked],
            stage: Some(SpaceStage {
                enabled: true,
                groups: vec![
                    SpaceStageGroup { windows: vec![0, 1], active_window: Some(1), active: true, last_used: 42, parked_to_bar: false },
                    SpaceStageGroup { windows: vec![2], active_window: Some(2), active: false, last_used: 18, parked_to_bar: false },
                ],
            }),
        };

        let json = serde_json::to_string(&space).unwrap();
        let decoded: Space = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, space);
        assert_eq!(decoded.windows[2].place_visible(&[mon]), Some((rect(427.0, 90.0, 1086.0, 813.0), true)));

        // Legacy workspaces without `stage` deserialize cleanly with `stage: None`, and skip serializing `stage`.
        let legacy_json = r#"{"id":3,"name":"Legacy","windows":[{"app":"Code","exe":"","title":"","screen":"A","of":[1920,1080],"x":0,"y":0,"w":800,"h":600,"maximized":false}]}"#;
        let legacy: Space = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.stage, None);
        assert!(!serde_json::to_string(&legacy).unwrap().contains("\"stage\""));
    }

    #[test]
    fn repair_remaps_stage_group_indices_and_drops_empty_groups() {
        let mut spaces = vec![Space {
            id: 1,
            name: "S".into(),
            windows: vec![kept("", "", "Invalid0"), kept("Code", "", "A"), kept("", "", "Invalid2"), kept("Brave", "", "B"), kept("Notes", "", "C")],
            stage: Some(SpaceStage {
                enabled: true,
                groups: vec![
                    // Only invalid window -> group must be dropped.
                    SpaceStageGroup { windows: vec![0], active_window: Some(0), active: false, last_used: 5, parked_to_bar: false },
                    // Mix of valid (1 -> 0, 3 -> 1) and invalid (2), with active_window pointing to removed index 2 -> falls back to 1.
                    SpaceStageGroup { windows: vec![1, 2, 3], active_window: Some(2), active: true, last_used: 20, parked_to_bar: false },
                    // Valid window (4 -> 2).
                    SpaceStageGroup { windows: vec![4], active_window: Some(4), active: false, last_used: 10, parked_to_bar: true },
                ],
            }),
        }];

        repair(&mut spaces);
        assert_eq!(spaces[0].windows.len(), 3);
        let st = spaces[0].stage.as_ref().unwrap();
        assert_eq!(st.groups.len(), 2);
        assert_eq!(st.groups[0].windows, vec![0, 1]);
        assert_eq!(st.groups[0].active_window, Some(1));
        assert!(st.groups[0].active);
        assert_eq!(st.groups[1].windows, vec![2]);
        assert_eq!(st.groups[1].active_window, Some(2));
        assert!(st.groups[1].parked_to_bar);
    }
}
