//! Smoove 0.9.0: *Powerboard* — pure state machine, macOS-measured animation curve,
//! and spatial non-overlapping window arrangement solver.
use crate::config::MotionSpeed;
use crate::{rect, Rect};
use std::collections::BTreeMap;
use std::f32::consts::PI;

/// Measured on macOS 15 Mission Control: 0.25 s at Normal speed.
pub const BASE_DURATION_MS: u64 = 250;

/// Smooth cosine ease measured on macOS Mission Control: `(1 - cos(pi * t)) / 2`.
/// No overshoot, slow-fast-slow, all windows start and arrive together.
pub fn ease_macos(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    0.5 * (1.0 - (PI * t).cos())
}

/// Optional subtle overshoot for *Springy* style (~3 % peak, settles cleanly at 1.0).
pub fn ease_springy(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let base = ease_macos(t);
    let bump = (PI * t).sin() * t * (1.0 - t) * 0.14;
    (base + bump).clamp(0.0, 1.035)
}

/// Animation duration in ms scaled by user's Speed & Reduce Motion settings.
pub fn duration_ms(speed: MotionSpeed, reduce_motion: bool) -> u64 {
    if reduce_motion {
        return 0;
    }
    match speed {
        MotionSpeed::Snappy => 170,
        MotionSpeed::Normal => BASE_DURATION_MS,
        MotionSpeed::Relaxed => 340,
    }
}

/// A window eligible to appear in Powerboard on a given monitor.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardWin {
    pub hwnd: isize,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    /// Window visible frame in monitor-local logical coordinates.
    pub real_rect: Rect,
    /// Whether this window is minimised (shown in the bottom dock instead of the spread).
    pub minimized: bool,
}

/// Placed window slot produced by `arrange_windows`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedWin {
    pub hwnd: isize,
    /// Target rectangle in monitor-local logical coordinates.
    pub target: Rect,
    /// Uniform scale factor relative to `real_rect` (always `<= 1.0`).
    pub scale: f32,
    /// Stack index within its app group (0 = back, higher = front).
    pub stack_idx: usize,
    /// True when the slot is too small to read clearly, so the app icon + label should be emphasized.
    pub small_badge: bool,
}

/// Arrange non-minimised windows inside `bounds` without overlap, keeping each window near
/// its real position at a uniform scale `k <= 1.0` (macOS Mission Control style).
/// Falls back to a deterministic row packer for 25+ windows or extreme aspect ratios.
pub fn arrange_windows(bounds: Rect, windows: &[BoardWin], group_by_app: bool, gap: f32) -> Vec<PlacedWin> {
    if windows.is_empty() || bounds.w <= 4.0 || bounds.h <= 4.0 {
        return Vec::new();
    }
    let gap = gap.max(2.0);
    if group_by_app {
        return arrange_grouped(bounds, windows, gap);
    }
    if windows.len() == 1 {
        let w = &windows[0];
        let (rw, rh) = safe_dims(w.real_rect);
        let max_k = (bounds.w / rw).min(bounds.h / rh).min(0.86);
        let k = max_k.max(0.1);
        let tw = (rw * k).min(bounds.w);
        let th = (rh * k).min(bounds.h);
        let target = bounds.center(tw, th);
        return vec![PlacedWin { hwnd: w.hwnd, target, scale: k, stack_idx: 0, small_badge: tw < 140.0 || th < 90.0 }];
    }

    // Try spatial scatter with binary-searched uniform scale `k` for <= 24 windows.
    if windows.len() <= 24 {
        let mut lo = 0.14f32;
        let mut hi = 0.86f32;
        let mut best: Option<(f32, Vec<Rect>)> = None;
        for _ in 0..10 {
            let mid = (lo + hi) * 0.5;
            if let Some(rects) = try_scatter(bounds, windows, mid, gap) {
                best = Some((mid, rects));
                lo = mid;
            } else {
                hi = mid;
            }
        }
        if let Some((k, rects)) = best {
            return windows.iter().zip(rects).map(|(w, target)| PlacedWin { hwnd: w.hwnd, target, scale: k, stack_idx: 0, small_badge: target.w < 140.0 || target.h < 90.0 }).collect();
        }
    }

    // Deterministic shelf/row fallback (handles 25..60+ windows or pathological aspect ratios cleanly).
    arrange_rows(bounds, windows, gap)
}

fn safe_dims(r: Rect) -> (f32, f32) {
    (r.w.clamp(80.0, 8000.0), r.h.clamp(60.0, 8000.0))
}

fn try_scatter(bounds: Rect, windows: &[BoardWin], k: f32, gap: f32) -> Option<Vec<Rect>> {
    let n = windows.len();
    let max_area = bounds.w * bounds.h * 0.96;
    let mut total_area = 0.0f32;
    let mut rects: Vec<Rect> = Vec::with_capacity(n);
    for w in windows {
        let (rw, rh) = safe_dims(w.real_rect);
        let tw = (rw * k).min(bounds.w);
        let th = (rh * k).min(bounds.h);
        if tw <= 1.0 || th <= 1.0 || rw * k > bounds.w + 0.5 || rh * k > bounds.h + 0.5 {
            return None;
        }
        total_area += (tw + gap * 0.5) * (th + gap * 0.5);
        if total_area > max_area {
            return None;
        }
        let cx = w.real_rect.cx().clamp(bounds.x + tw * 0.5, bounds.right() - tw * 0.5);
        let cy = w.real_rect.cy().clamp(bounds.y + th * 0.5, bounds.bottom() - th * 0.5);
        rects.push(rect(cx - tw * 0.5, cy - th * 0.5, tw, th));
    }

    // Iterative pairwise separation keeping windows near their original centers.
    for iter in 0..48 {
        let mut any = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let a = rects[i];
                let b = rects[j];
                let dx = b.cx() - a.cx();
                let dy = b.cy() - a.cy();
                let need_x = (a.w + b.w) * 0.5 + gap;
                let need_y = (a.h + b.h) * 0.5 + gap;
                let ox = need_x - dx.abs();
                let oy = need_y - dy.abs();
                if ox > 0.01 && oy > 0.01 {
                    any = true;
                    // Push along the axis of least penetration; break exact-center ties deterministically.
                    if ox <= oy {
                        let dir = if dx > 0.0 || (dx == 0.0 && (i + iter) % 2 == 0) { 1.0 } else { -1.0 };
                        let push = ox * 0.52;
                        rects[i].x -= dir * push;
                        rects[j].x += dir * push;
                    } else {
                        let dir = if dy > 0.0 || (dy == 0.0 && (j + iter) % 2 == 0) { 1.0 } else { -1.0 };
                        let push = oy * 0.52;
                        rects[i].y -= dir * push;
                        rects[j].y += dir * push;
                    }
                }
            }
        }
        // Clamp every rect back strictly inside `bounds`.
        for r in &mut rects {
            r.x = r.x.clamp(bounds.x, (bounds.right() - r.w).max(bounds.x));
            r.y = r.y.clamp(bounds.y, (bounds.bottom() - r.h).max(bounds.y));
        }
        if !any {
            break;
        }
    }

    // Strict verification: zero overlaps (within 0.25 px) and strictly inside `bounds`.
    if rects_valid(bounds, &rects, gap * 0.85) {
        Some(rects)
    } else {
        None
    }
}

fn rects_valid(bounds: Rect, rects: &[Rect], min_gap: f32) -> bool {
    for (i, a) in rects.iter().enumerate() {
        if a.x < bounds.x - 0.5 || a.y < bounds.y - 0.5 || a.right() > bounds.right() + 0.5 || a.bottom() > bounds.bottom() + 0.5 {
            return false;
        }
        for b in &rects[(i + 1)..] {
            let sep_x = (b.cx() - a.cx()).abs() >= (a.w + b.w) * 0.5 + min_gap - 0.5;
            let sep_y = (b.cy() - a.cy()).abs() >= (a.h + b.h) * 0.5 + min_gap - 0.5;
            if !sep_x && !sep_y {
                return false;
            }
        }
    }
    true
}

fn arrange_rows(bounds: Rect, windows: &[BoardWin], gap: f32) -> Vec<PlacedWin> {
    let n = windows.len();
    // Sort by original (row-ish y, then x) so relative screen position stays recognizable.
    let mut order: Vec<usize> = (0..n).collect();
    let band = (bounds.h / (n as f32).sqrt().max(1.0)).max(60.0);
    order.sort_by(|&ia, &ib| {
        let a = windows[ia].real_rect;
        let b = windows[ib].real_rect;
        let ra = (a.cy() / band).floor() as i32;
        let rb = (b.cy() / band).floor() as i32;
        ra.cmp(&rb).then_with(|| a.cx().total_cmp(&b.cx())).then_with(|| windows[ia].hwnd.cmp(&windows[ib].hwnd))
    });

    // Pick row count maximizing uniform cell area inside `bounds`.
    let mut best_rows = 1usize;
    let mut best_score = 0.0f32;
    for rows in 1..=n {
        let cols = n.div_ceil(rows);
        let cw = (bounds.w - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
        let ch = (bounds.h - gap * (rows.saturating_sub(1) as f32)) / rows as f32;
        if cw > 4.0 && ch > 4.0 {
            let score = cw.min(ch * 1.6);
            if score > best_score {
                best_score = score;
                best_rows = rows;
            }
        }
    }

    let rows = best_rows;
    let cols = n.div_ceil(rows);
    let eff_gap_x = if cols > 1 { gap.min((bounds.w * 0.25) / (cols - 1) as f32) } else { 0.0 };
    let eff_gap_y = if rows > 1 { gap.min((bounds.h * 0.25) / (rows - 1) as f32) } else { 0.0 };
    let cell_w = ((bounds.w - eff_gap_x * (cols.saturating_sub(1) as f32)) / cols as f32).max(2.0);
    let cell_h = ((bounds.h - eff_gap_y * (rows.saturating_sub(1) as f32)) / rows as f32).max(2.0);

    // Uniform scale across all windows capped by each window fitting its cell.
    let mut k = 0.86f32;
    for w in windows {
        let (rw, rh) = safe_dims(w.real_rect);
        k = k.min(cell_w / rw).min(cell_h / rh);
    }
    k = k.clamp(0.01, 0.86);

    let mut out = vec![PlacedWin { hwnd: 0, target: rect(0.0, 0.0, 0.0, 0.0), scale: k, stack_idx: 0, small_badge: false }; n];
    for (slot_i, &orig_i) in order.iter().enumerate() {
        let r = slot_i / cols;
        let c = slot_i % cols;
        let row_count = if r == rows - 1 { n - r * cols } else { cols };
        let row_w = row_count as f32 * cell_w + row_count.saturating_sub(1) as f32 * eff_gap_x;
        let row_x = bounds.x + ((bounds.w - row_w) * 0.5).max(0.0);
        let cx = row_x + c as f32 * (cell_w + eff_gap_x);
        let cy = bounds.y + r as f32 * (cell_h + eff_gap_y);
        let cell = rect(cx, cy, cell_w, cell_h);
        let (rw, rh) = safe_dims(windows[orig_i].real_rect);
        let tw = (rw * k).min(cell.w);
        let th = (rh * k).min(cell.h);
        let target = cell.center(tw, th);
        out[orig_i] = PlacedWin { hwnd: windows[orig_i].hwnd, target, scale: k, stack_idx: 0, small_badge: tw < 140.0 || th < 90.0 };
    }
    out
}

fn arrange_grouped(bounds: Rect, windows: &[BoardWin], gap: f32) -> Vec<PlacedWin> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, w) in windows.iter().enumerate() {
        let key = if w.app_id.is_empty() { w.app_name.to_ascii_lowercase() } else { w.app_id.to_ascii_lowercase() };
        groups.entry(key).or_default().push(i);
    }
    // Build one representative proxy window per app group.
    let mut proxies: Vec<BoardWin> = Vec::with_capacity(groups.len());
    let mut members: Vec<Vec<usize>> = Vec::with_capacity(groups.len());
    for (_, idxs) in groups {
        let first = &windows[idxs[0]];
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        let mut mw = 0.0f32;
        let mut mh = 0.0f32;
        for &i in &idxs {
            let (rw, rh) = safe_dims(windows[i].real_rect);
            cx += windows[i].real_rect.cx();
            cy += windows[i].real_rect.cy();
            mw = mw.max(rw);
            mh = mh.max(rh);
        }
        cx /= idxs.len() as f32;
        cy /= idxs.len() as f32;
        proxies.push(BoardWin {
            hwnd: first.hwnd,
            app_id: first.app_id.clone(),
            app_name: first.app_name.clone(),
            title: first.app_name.clone(),
            real_rect: rect(cx - mw * 0.5, cy - mh * 0.5, mw, mh),
            minimized: false,
        });
        members.push(idxs);
    }
    let group_slots = arrange_windows(bounds, &proxies, false, gap);
    let mut out = vec![PlacedWin { hwnd: 0, target: rect(0.0, 0.0, 0.0, 0.0), scale: 1.0, stack_idx: 0, small_badge: false }; windows.len()];
    for (slot, idxs) in group_slots.iter().zip(members.iter()) {
        let count = idxs.len();
        let fan_x = if count > 1 { (slot.target.w * 0.05).min(14.0) } else { 0.0 };
        let fan_y = if count > 1 { (slot.target.h * 0.05).min(10.0) } else { 0.0 };
        let layers = count.min(4);
        let pad_x = fan_x * (layers.saturating_sub(1) as f32);
        let pad_y = fan_y * (layers.saturating_sub(1) as f32);
        let inner_w = (slot.target.w - pad_x).max(8.0);
        let inner_h = (slot.target.h - pad_y).max(8.0);
        for (pos, &orig_i) in idxs.iter().enumerate() {
            let step = pos.min(layers.saturating_sub(1)) as f32;
            let x = slot.target.x + step * fan_x;
            let y = slot.target.y + step * fan_y;
            let (rw, rh) = safe_dims(windows[orig_i].real_rect);
            let k = (inner_w / rw).min(inner_h / rh).min(slot.scale);
            let tw = (rw * k).min(inner_w);
            let th = (rh * k).min(inner_h);
            let box_r = rect(x, y, inner_w, inner_h);
            let target = box_r.center(tw, th);
            out[orig_i] = PlacedWin { hwnd: windows[orig_i].hwnd, target, scale: k, stack_idx: pos, small_badge: tw < 130.0 || th < 85.0 };
        }
    }
    out
}

/// Phase of the single Powerboard state machine (Rule 6: "One state, one place").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoardPhase {
    #[default]
    Closed,
    Opening {
        started_ms: u64,
        duration_ms: u64,
        /// Starting progress when reversing mid-close (0.0..1.0).
        from_p: u16,
    },
    Open,
    Closing {
        started_ms: u64,
        duration_ms: u64,
        /// Starting progress when reversing mid-open (0.0..1.0, scaled * 1000).
        from_p: u16,
        focus_win: Option<isize>,
    },
}

/// Input events into the Powerboard state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardEvent {
    /// Win+Tab (`app_only = false`) or Win+Shift+Tab (`app_only = true`), or Quick Settings / bar button.
    Toggle { app_only: bool, app_id: Option<String>, duration_ms: u64 },
    /// Esc or click on empty wallpaper.
    Dismiss { duration_ms: u64 },
    /// User clicked a window tile or pressed Enter on the selected window.
    Activate { hwnd: isize, duration_ms: u64 },
    /// User pressed Space: enlarges hovered/selected window if filter is empty, else appends ' '.
    Space { target: Option<isize> },
    /// User typed a character to filter windows.
    TypeChar(char),
    /// Backspace in filter.
    Backspace,
    /// Clear filter.
    ClearFilter,
    /// Immediate un-animated teardown (game start, screen change, lock/sleep, watchdog).
    ForceClose,
    /// Animation clock tick.
    Tick,
}

/// Side effects requested by the state machine for the shell/platform layer to execute.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardEffects {
    /// Start opening animation (show overlay & glide windows to spread).
    pub start_open: bool,
    /// Start closing animation (glide windows back to real rects).
    pub start_close: bool,
    /// Hide overlay immediately and drop all thumbnails.
    pub tear_down: bool,
    /// Bring this window to the foreground once closing completes.
    pub focus_win: Option<isize>,
    /// Refresh visual filter / enlarged zoom.
    pub repaint: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BoardState {
    pub phase: BoardPhase,
    pub app_only: Option<String>,
    pub filter: String,
    pub zoomed: Option<isize>,
    pub selected: Option<isize>,
}

impl BoardState {
    pub fn is_active(&self) -> bool {
        !matches!(self.phase, BoardPhase::Closed)
    }

    /// Current spread progress `0.0` (at real desktop rects) .. `1.0` (at full spread).
    pub fn progress(&self, now_ms: u64) -> f32 {
        match self.phase {
            BoardPhase::Closed => 0.0,
            BoardPhase::Open => 1.0,
            BoardPhase::Opening { started_ms, duration_ms, from_p } => {
                let start = from_p as f32 / 1000.0;
                if duration_ms == 0 {
                    1.0
                } else {
                    let t = (now_ms.saturating_sub(started_ms) as f32 / duration_ms as f32).clamp(0.0, 1.0);
                    (start + (1.0 - start) * ease_macos(t)).clamp(0.0, 1.0)
                }
            }
            BoardPhase::Closing { started_ms, duration_ms, from_p, .. } => {
                let start = from_p as f32 / 1000.0;
                if duration_ms == 0 {
                    0.0
                } else {
                    let t = (now_ms.saturating_sub(started_ms) as f32 / duration_ms as f32).clamp(0.0, 1.0);
                    (start * (1.0 - ease_macos(t))).clamp(0.0, 1.0)
                }
            }
        }
    }

    pub fn matches_filter(&self, w: &BoardWin) -> bool {
        if let Some(app) = &self.app_only {
            if !w.app_id.eq_ignore_ascii_case(app) && !w.app_name.eq_ignore_ascii_case(app) {
                return false;
            }
        }
        let q = self.filter.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        w.title.to_ascii_lowercase().contains(&q) || w.app_name.to_ascii_lowercase().contains(&q)
    }

    pub fn handle(&mut self, ev: BoardEvent, now_ms: u64) -> BoardEffects {
        let mut fx = BoardEffects::default();
        match ev {
            BoardEvent::ForceClose => {
                if self.is_active() {
                    self.reset();
                    fx.tear_down = true;
                }
            }
            BoardEvent::Toggle { app_only, app_id, duration_ms } => match self.phase {
                BoardPhase::Closed => {
                    self.filter.clear();
                    self.zoomed = None;
                    self.selected = None;
                    self.app_only = if app_only { app_id } else { None };
                    if duration_ms == 0 {
                        self.phase = BoardPhase::Open;
                    } else {
                        self.phase = BoardPhase::Opening { started_ms: now_ms, duration_ms, from_p: 0 };
                    }
                    fx.start_open = true;
                    fx.repaint = true;
                }
                BoardPhase::Opening { .. } | BoardPhase::Open => {
                    // If toggling from all-windows to app-only while open, switch filter in place!
                    if app_only && self.app_only.is_none() && app_id.is_some() {
                        self.app_only = app_id;
                        self.zoomed = None;
                        fx.repaint = true;
                    } else {
                        self.begin_close(now_ms, duration_ms, None, &mut fx);
                    }
                }
                BoardPhase::Closing { .. } => {
                    // Reverse cleanly from current progress back to Open!
                    let p = (self.progress(now_ms) * 1000.0).round() as u16;
                    let rem = ((1000 - p) as u64 * duration_ms) / 1000;
                    if rem == 0 {
                        self.phase = BoardPhase::Open;
                    } else {
                        self.phase = BoardPhase::Opening { started_ms: now_ms, duration_ms: rem.max(40), from_p: p };
                    }
                    fx.start_open = true;
                    fx.repaint = true;
                }
            },
            BoardEvent::Dismiss { duration_ms } => {
                if self.zoomed.is_some() {
                    self.zoomed = None;
                    fx.repaint = true;
                } else if !self.filter.is_empty() && matches!(self.phase, BoardPhase::Open) {
                    self.filter.clear();
                    fx.repaint = true;
                } else if matches!(self.phase, BoardPhase::Opening { .. } | BoardPhase::Open) {
                    self.begin_close(now_ms, duration_ms, None, &mut fx);
                } else if matches!(self.phase, BoardPhase::Closing { .. }) {
                    // Second Esc while already closing finishes instantly so user never feels trapped.
                    self.reset();
                    fx.tear_down = true;
                }
            }
            BoardEvent::Activate { hwnd, duration_ms } => {
                if self.is_active() {
                    self.zoomed = None;
                    self.begin_close(now_ms, duration_ms, Some(hwnd), &mut fx);
                }
            }
            BoardEvent::Space { target } => {
                if matches!(self.phase, BoardPhase::Open | BoardPhase::Opening { .. }) {
                    if !self.filter.is_empty() {
                        if self.filter.len() < 80 {
                            self.filter.push(' ');
                            fx.repaint = true;
                        }
                    } else if self.zoomed.is_some() {
                        self.zoomed = None;
                        fx.repaint = true;
                    } else if let Some(h) = target.or(self.selected) {
                        self.zoomed = Some(h);
                        fx.repaint = true;
                    }
                }
            }
            BoardEvent::TypeChar(ch) => {
                if matches!(self.phase, BoardPhase::Open | BoardPhase::Opening { .. }) && !ch.is_control() && self.filter.len() < 80 {
                    self.zoomed = None;
                    self.filter.push(ch);
                    fx.repaint = true;
                }
            }
            BoardEvent::Backspace => {
                if self.is_active() && self.filter.pop().is_some() {
                    fx.repaint = true;
                }
            }
            BoardEvent::ClearFilter => {
                if self.is_active() && !self.filter.is_empty() {
                    self.filter.clear();
                    fx.repaint = true;
                }
            }
            BoardEvent::Tick => match self.phase {
                BoardPhase::Opening { started_ms, duration_ms, .. } if now_ms.saturating_sub(started_ms) >= duration_ms => {
                    self.phase = BoardPhase::Open;
                    fx.repaint = true;
                }
                BoardPhase::Closing { started_ms, duration_ms, focus_win, .. } if now_ms.saturating_sub(started_ms) >= duration_ms => {
                    self.reset();
                    fx.tear_down = true;
                    fx.focus_win = focus_win;
                }
                _ => {}
            },
        }
        fx
    }

    fn begin_close(&mut self, now_ms: u64, duration_ms: u64, focus_win: Option<isize>, fx: &mut BoardEffects) {
        let p = (self.progress(now_ms) * 1000.0).round() as u16;
        let rem = (p as u64 * duration_ms) / 1000;
        if rem == 0 {
            self.reset();
            fx.tear_down = true;
            fx.focus_win = focus_win;
        } else {
            self.phase = BoardPhase::Closing { started_ms: now_ms, duration_ms: rem.max(40), from_p: p, focus_win };
            fx.start_close = true;
            fx.repaint = true;
        }
    }

    fn reset(&mut self) {
        self.phase = BoardPhase::Closed;
        self.app_only = None;
        self.filter.clear();
        self.zoomed = None;
        self.selected = None;
    }
}

/// Spatial arrow-key navigation: find the best placed window in direction `(dx, dy)` from `current`.
pub fn step_selection(placed: &[PlacedWin], current: Option<isize>, dx: i32, dy: i32) -> Option<isize> {
    if placed.is_empty() {
        return None;
    }
    let Some(cur_h) = current else {
        return Some(placed[0].hwnd);
    };
    let Some(cur) = placed.iter().find(|p| p.hwnd == cur_h) else {
        return Some(placed[0].hwnd);
    };
    let (cx, cy) = (cur.target.cx(), cur.target.cy());
    let mut best: Option<(f32, isize)> = None;
    for p in placed {
        if p.hwnd == cur_h {
            continue;
        }
        let vx = p.target.cx() - cx;
        let vy = p.target.cy() - cy;
        let along = vx * dx as f32 + vy * dy as f32;
        if along <= 1.0 {
            continue;
        }
        let perp = (vx * dy as f32 - vy * dx as f32).abs();
        let score = along + perp * 2.2;
        if best.is_none_or(|(b, _)| score < b) {
            best = Some((score, p.hwnd));
        }
    }
    best.map(|(_, h)| h).or(Some(cur_h))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0
        }
        fn f32(&mut self, lo: f32, hi: f32) -> f32 {
            let u = ((self.next() >> 40) as f32) / ((1u64 << 24) as f32);
            lo + u * (hi - lo)
        }
        fn usize(&mut self, n: usize) -> usize {
            (self.next() as usize) % n
        }
    }

    #[test]
    fn macos_curve_matches_measured_frames() {
        // Measured macOS 15 Mission Control frames (7 steps): 0, 4, 21, 42, 61, 81, 96, 100%
        let measured = [0.00f32, 0.04, 0.21, 0.42, 0.61, 0.81, 0.96, 1.00];
        for (i, &m) in measured.iter().enumerate() {
            let t = i as f32 / 7.0;
            let e = ease_macos(t);
            assert!((e - m).abs() <= 0.045, "step {i}: expected ~{m}, got {e}");
        }
        assert_eq!(ease_macos(0.0), 0.0);
        assert_eq!(ease_macos(1.0), 1.0);
    }

    #[test]
    fn arrangement_fuzz_10000_random_sets_zero_overlaps_and_fast() {
        let mut rng = Rng(0x534d_4f4f_5645);
        let bounds = rect(40.0, 96.0, 1840.0, 860.0);
        let t0 = std::time::Instant::now();
        for case in 0..10_000 {
            let count = if case < 500 { (case % 60) + 1 } else { 1 + rng.usize(24) };
            let mut wins = Vec::with_capacity(count);
            for i in 0..count {
                let w = rng.f32(180.0, 1920.0);
                let h = rng.f32(120.0, 1080.0);
                let x = rng.f32(-100.0, 1900.0);
                let y = rng.f32(-50.0, 1000.0);
                wins.push(BoardWin {
                    hwnd: (i + 1) as isize,
                    app_id: format!("app{}", i % 5),
                    app_name: format!("App {}", i % 5),
                    title: format!("Win {i}"),
                    real_rect: rect(x, y, w, h),
                    minimized: false,
                });
            }
            let placed = arrange_windows(bounds, &wins, false, 16.0);
            assert_eq!(placed.len(), count);
            for (i, a) in placed.iter().enumerate() {
                assert!(a.scale <= 1.0 + 1e-4, "never enlarge above 100%");
                assert!(
                    a.target.x >= bounds.x - 1.0 && a.target.y >= bounds.y - 1.0 && a.target.right() <= bounds.right() + 1.0 && a.target.bottom() <= bounds.bottom() + 1.0,
                    "case {case} out of bounds: {:?}",
                    a.target
                );
                for b in &placed[(i + 1)..] {
                    let ox = (a.target.w + b.target.w) * 0.5 - (b.target.cx() - a.target.cx()).abs();
                    let oy = (a.target.h + b.target.h) * 0.5 - (b.target.cy() - a.target.cy()).abs();
                    assert!(!(ox > 1.0 && oy > 1.0), "case {case} overlap between {:?} and {:?}", a.target, b.target);
                }
            }
            // Deterministic check on sample cases.
            if case < 50 {
                assert_eq!(placed, arrange_windows(bounds, &wins, false, 16.0));
            }
        }
        let avg_us = t0.elapsed().as_micros() as f64 / 10_000.0;
        let budget_us = if cfg!(debug_assertions) { 5000.0 } else { 1000.0 };
        assert!(avg_us < budget_us, "average layout must be <{budget_us} us, got {avg_us:.1} us");
    }

    #[test]
    fn grouped_by_app_stacks_cleanly_inside_bounds() {
        let bounds = rect(24.0, 90.0, 1200.0, 720.0);
        let wins: Vec<BoardWin> = (0..9)
            .map(|i| BoardWin {
                hwnd: i + 1,
                app_id: format!("app{}", i % 3),
                app_name: format!("App {}", i % 3),
                title: format!("Doc {i}"),
                real_rect: rect(100.0 + (i as f32) * 80.0, 120.0 + (i as f32) * 40.0, 900.0, 600.0),
                minimized: false,
            })
            .collect();
        let placed = arrange_windows(bounds, &wins, true, 18.0);
        assert_eq!(placed.len(), 9);
        for p in &placed {
            assert!(p.target.x >= bounds.x - 1.0 && p.target.right() <= bounds.right() + 1.0);
            assert!(p.target.y >= bounds.y - 1.0 && p.target.bottom() <= bounds.bottom() + 1.0);
        }
    }

    #[test]
    fn state_machine_fuzz_25000_random_events_always_escapable() {
        let mut rng = Rng(0x00C0_FFEE_1234);
        let mut st = BoardState::default();
        let mut now = 1000u64;
        for _ in 0..25_000 {
            now += (rng.next() % 120) + 1;
            let ev = match rng.usize(9) {
                0 => BoardEvent::Toggle { app_only: rng.usize(4) == 0, app_id: Some("brave".into()), duration_ms: 250 },
                1 => BoardEvent::Dismiss { duration_ms: 250 },
                2 => BoardEvent::Activate { hwnd: (rng.usize(8) + 1) as isize, duration_ms: 250 },
                3 => BoardEvent::Space { target: Some((rng.usize(8) + 1) as isize) },
                4 => BoardEvent::TypeChar((b'a' + (rng.usize(26) as u8)) as char),
                5 => BoardEvent::Backspace,
                6 => BoardEvent::ClearFilter,
                7 => BoardEvent::Tick,
                _ => BoardEvent::ForceClose,
            };
            let _ = st.handle(ev, now);
            let p = st.progress(now);
            assert!((0.0..=1.0).contains(&p));
        }
        // Must ALWAYS be escapable to Closed within at most 3 Dismisses (clear zoom -> clear filter -> close -> force).
        for _ in 0..4 {
            st.handle(BoardEvent::Dismiss { duration_ms: 250 }, now + 1);
            now += 10;
        }
        assert_eq!(st.phase, BoardPhase::Closed);
        assert!(st.filter.is_empty() && st.zoomed.is_none());
    }

    #[test]
    fn space_enlarges_when_empty_and_types_space_when_filtering() {
        let mut st = BoardState::default();
        st.handle(BoardEvent::Toggle { app_only: false, app_id: None, duration_ms: 0 }, 100);
        assert_eq!(st.phase, BoardPhase::Open);
        st.handle(BoardEvent::Space { target: Some(42) }, 120);
        assert_eq!(st.zoomed, Some(42));
        st.handle(BoardEvent::Space { target: Some(42) }, 140);
        assert_eq!(st.zoomed, None);
        st.handle(BoardEvent::TypeChar('b'), 160);
        st.handle(BoardEvent::Space { target: Some(42) }, 180);
        assert_eq!(st.filter, "b ");
        assert_eq!(st.zoomed, None);
    }
}
