//! Detecting and tracking pairs of windows tiled side by side (or stacked) on one screen.
use crate::Rect;

/// Maximum number of window pairs kept in memory.
pub const MAX_PAIRS: usize = 5;

/// How two windows share the work area of a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    SideBySide,
    Stacked,
}

/// Snapshot of a top-level window's visible geometry on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub hwnd: isize,
    pub monitor: isize,
    pub rect: Rect,
    pub minimized: bool,
    pub maximized: bool,
}

/// Two windows that stood side by side or stacked together on one screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub a: isize,
    pub b: isize,
    pub rect_a: Rect,
    pub rect_b: Rect,
    pub monitor: isize,
    pub split: Split,
    pub last_used: isize,
}

impl Pair {
    pub fn contains(&self, hwnd: isize) -> bool {
        self.a == hwnd || self.b == hwnd
    }
    pub fn same_windows(&self, x: isize, y: isize) -> bool {
        (self.a == x && self.b == y) || (self.a == y && self.b == x)
    }
}

/// Check whether two visible window frames share an edge and together fill `work` within `tol` pixels.
pub fn are_paired(a: Rect, b: Rect, work: Rect, tol: f32) -> Option<Split> {
    if work.w <= 0.0 || work.h <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || b.w <= 0.0 || b.h <= 0.0 {
        return None;
    }
    let min_w = work.w * 0.15;
    let min_h = work.h * 0.15;

    // Side by side (left + right).
    let (l, r) = if a.x <= b.x { (a, b) } else { (b, a) };
    if l.w >= min_w
        && r.w >= min_w
        && (l.x - work.x).abs() <= tol
        && (r.right() - work.right()).abs() <= tol
        && (r.x - l.right()).abs() <= tol
        && (l.y - work.y).abs() <= tol
        && (l.bottom() - work.bottom()).abs() <= tol
        && (r.y - work.y).abs() <= tol
        && (r.bottom() - work.bottom()).abs() <= tol
    {
        return Some(Split::SideBySide);
    }

    // Stacked (top + bottom, e.g. on a vertical monitor).
    let (t, bot) = if a.y <= b.y { (a, b) } else { (b, a) };
    if t.h >= min_h
        && bot.h >= min_h
        && (t.y - work.y).abs() <= tol
        && (bot.bottom() - work.bottom()).abs() <= tol
        && (bot.y - t.bottom()).abs() <= tol
        && (t.x - work.x).abs() <= tol
        && (t.right() - work.right()).abs() <= tol
        && (bot.x - work.x).abs() <= tol
        && (bot.right() - work.right()).abs() <= tol
    {
        return Some(Split::Stacked);
    }

    None
}

/// Update tracked pairs after a window was moved or activated.
/// `works` lists `(monitor_id, work_area_px, dpi_scale)` for each monitor.
pub fn update(pairs: &mut Vec<Pair>, frames: &[Frame], works: &[(isize, Rect, f32)], active: isize) {
    let find_frame = |h: isize| frames.iter().find(|f| f.hwnd == h);
    let find_work = |m: isize| works.iter().find(|w| w.0 == m).map(|w| (w.1, (20.0 * w.2).max(16.0)));

    // 1. Keep, update, or forget existing pairs.
    pairs.retain_mut(|p| {
        let (Some(fa), Some(fb)) = (find_frame(p.a), find_frame(p.b)) else {
            return false; // Closed.
        };
        if fa.maximized || fb.maximized {
            return false; // Maximised.
        }
        if fa.hwnd == active || fb.hwnd == active {
            p.last_used = active;
        }
        if fa.minimized || fb.minimized {
            return true; // Minimised: keep remembered geometry.
        }
        // Both visible: keep if still paired (including resized together), forget if moved apart.
        if fa.monitor != fb.monitor {
            return false;
        }
        let Some((work, tol)) = find_work(fa.monitor) else {
            return false;
        };
        if let Some(split) = are_paired(fa.rect, fb.rect, work, tol) {
            p.rect_a = fa.rect;
            p.rect_b = fb.rect;
            p.monitor = fa.monitor;
            p.split = split;
            true
        } else {
            false
        }
    });

    // 2. Notice newly paired visible windows on each monitor.
    let visible: Vec<&Frame> = frames.iter().filter(|f| !f.minimized && !f.maximized).collect();
    for i in 0..visible.len() {
        for j in (i + 1)..visible.len() {
            let (fi, fj) = (visible[i], visible[j]);
            if fi.monitor != fj.monitor {
                continue;
            }
            if pairs.iter().any(|p| p.same_windows(fi.hwnd, fj.hwnd)) {
                continue;
            }
            let Some((work, tol)) = find_work(fi.monitor) else {
                continue;
            };
            if let Some(split) = are_paired(fi.rect, fj.rect, work, tol) {
                pairs.retain(|p| !p.contains(fi.hwnd) && !p.contains(fj.hwnd));
                let last_used = if active == fj.hwnd { fj.hwnd } else { fi.hwnd };
                pairs.insert(0, Pair { a: fi.hwnd, b: fj.hwnd, rect_a: fi.rect, rect_b: fj.rect, monitor: fi.monitor, split, last_used });
            }
        }
    }

    pairs.truncate(MAX_PAIRS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[test]
    fn detects_side_by_side_with_borders_and_gap() {
        let work = rect(0.0, 0.0, 1920.0, 1040.0);
        // 50/50 with 4px gap and 2px border tolerance.
        let a = rect(2.0, 0.0, 956.0, 1038.0);
        let b = rect(962.0, 0.0, 956.0, 1040.0);
        assert_eq!(are_paired(a, b, work, 20.0), Some(Split::SideBySide));

        // 60/40 split also counts.
        let a2 = rect(0.0, 0.0, 1152.0, 1040.0);
        let b2 = rect(1152.0, 0.0, 768.0, 1040.0);
        assert_eq!(are_paired(a2, b2, work, 20.0), Some(Split::SideBySide));
    }

    #[test]
    fn detects_stacked_on_vertical_screen() {
        let work = rect(1920.0, 0.0, 1080.0, 1880.0);
        let top = rect(1920.0, 0.0, 1080.0, 940.0);
        let bot = rect(1920.0, 940.0, 1080.0, 940.0);
        assert_eq!(are_paired(top, bot, work, 20.0), Some(Split::Stacked));
    }

    #[test]
    fn three_windows_are_not_paired() {
        let work = rect(0.0, 0.0, 1920.0, 1040.0);
        let w1 = rect(0.0, 0.0, 640.0, 1040.0);
        let w2 = rect(640.0, 0.0, 640.0, 1040.0);
        let w3 = rect(1280.0, 0.0, 640.0, 1040.0);
        assert_eq!(are_paired(w1, w2, work, 20.0), None);
        assert_eq!(are_paired(w2, w3, work, 20.0), None);
        assert_eq!(are_paired(w1, w3, work, 20.0), None);
    }

    #[test]
    fn lifecycle_keep_resize_minimize_and_forget() {
        let works = [(1, rect(0.0, 0.0, 1920.0, 1040.0), 1.0), (2, rect(1920.0, 0.0, 1080.0, 1880.0), 1.5)];
        let mut pairs = Vec::new();
        let f = |hwnd, monitor, r, minimized, maximized| Frame { hwnd, monitor, rect: r, minimized, maximized };

        // Detect pair on monitor 1.
        let frames = vec![f(10, 1, rect(0.0, 0.0, 960.0, 1040.0), false, false), f(20, 1, rect(960.0, 0.0, 960.0, 1040.0), false, false)];
        update(&mut pairs, &frames, &works, 20);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].last_used, 20);

        // Kept when resized together.
        let resized = vec![f(10, 1, rect(0.0, 0.0, 1200.0, 1040.0), false, false), f(20, 1, rect(1200.0, 0.0, 720.0, 1040.0), false, false)];
        update(&mut pairs, &resized, &works, 10);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].rect_a.w, 1200.0);
        assert_eq!(pairs[0].last_used, 10);

        // Kept when one is minimised.
        let minimized = vec![f(10, 1, rect(-32000.0, -32000.0, 160.0, 28.0), true, false), f(20, 1, rect(1200.0, 0.0, 720.0, 1040.0), false, false)];
        update(&mut pairs, &minimized, &works, 20);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].rect_a.w, 1200.0);

        // Forgotten when one is maximised.
        let maxed = vec![f(10, 1, rect(0.0, 0.0, 1920.0, 1040.0), false, true), f(20, 1, rect(1200.0, 0.0, 720.0, 1040.0), false, false)];
        update(&mut pairs, &maxed, &works, 10);
        assert!(pairs.is_empty());

        // Re-detect, then forget when one moves away.
        update(&mut pairs, &frames, &works, 10);
        assert_eq!(pairs.len(), 1);
        let moved = vec![f(10, 1, rect(100.0, 100.0, 800.0, 600.0), false, false), f(20, 1, rect(960.0, 0.0, 960.0, 1040.0), false, false)];
        update(&mut pairs, &moved, &works, 10);
        assert!(pairs.is_empty());

        // Re-detect, then forget when one is closed.
        update(&mut pairs, &frames, &works, 10);
        assert_eq!(pairs.len(), 1);
        update(&mut pairs, &frames[..1], &works, 10);
        assert!(pairs.is_empty());
    }
}
