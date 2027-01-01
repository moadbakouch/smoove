//! Smoove *Stage Manager* — pure per-monitor window grouping, proportional 3D card layout,
//! eye-line perspective math, center-stage framing, desktop-reveal, and stage transitions.
use crate::config::{StageConfig, StageGrouping, StageHide, StageSide};
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Maximum number of recent inactive stages shown on a monitor's edge strip (matches macOS).
pub const MAX_STRIP_GROUPS: usize = 5;

/// 16-byte Windows Virtual Desktop GUID (`[0; 16]` when only one desktop exists or unavailable).
pub type DesktopId = [u8; 16];

/// Snapshot of an eligible top-level window fed into `StageManager`.
#[derive(Clone, Debug, PartialEq)]
pub struct StageWindow {
    pub hwnd: isize,
    pub app_id: String,
    pub monitor: isize,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub is_game: bool,
    pub resizable: bool,
    /// Visible frame in physical screen pixels (from `DWMWA_EXTENDED_FRAME_BOUNDS`).
    pub rect: Rect,
}

/// Saved original window placement before Stage Manager fitted or nudged a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedPlacement {
    pub rect: Rect,
    pub maximized: bool,
}

/// One stage (either a single app's windows or a user-combined group of multiple apps).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageGroup {
    pub id: u64,
    pub monitor: isize,
    /// Windows belonging to this stage (never empty).
    pub windows: Vec<isize>,
    /// Last focused window inside this stage (focused again when switching back).
    pub last_active: isize,
    /// Monotonic recency counter so the strip always shows most-recent stages at top.
    pub last_used: u64,
}

/// Snapshot of one stage group on the current virtual desktop (for Workspace saving).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotStageGroup {
    pub monitor: isize,
    pub windows: Vec<isize>,
    pub last_active: isize,
    pub is_active: bool,
    pub last_used: u64,
    pub parked_to_bar: bool,
}

/// Side effects for the shell/platform layer to execute on Windows (`DWMWA_TRANSITIONS_FORCEDISABLED` + silent tuck/restore).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageActions {
    /// Windows to restore to center stage (animated sideways from the strip).
    pub restore: Vec<isize>,
    /// Window to bring to the foreground after restoring.
    pub focus: Option<isize>,
    /// Windows to safely tuck onto the strip via `SW_SHOWMINNOACTIVE` (never `SW_HIDE`).
    pub tuck: Vec<isize>,
    /// Active windows to gently fit/nudge into center stage (`(hwnd, target_visible_rect)`).
    pub place: Vec<(isize, Rect)>,
    /// Minimized windows whose `WINDOWPLACEMENT.rcNormalPosition` must be rehomed onto another monitor
    /// without un-minimizing them (cross-monitor strip-to-strip drag!).
    pub rehome: Vec<(isize, Rect)>,
    /// Windows that go onto the strip, with the size they will have in the middle later. They get it before they are put
    /// away, so that they come back ready.
    pub ready: Vec<(isize, Rect)>,
}

impl StageActions {
    pub fn is_empty(&self) -> bool {
        self.restore.is_empty() && self.focus.is_none() && self.tuck.is_empty() && self.place.is_empty() && self.rehome.is_empty() && self.ready.is_empty()
    }
}

/// Pure monitor-local 3D layout for one card on the Stage Strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripCardLayout {
    pub group_id: u64,
    /// Card rectangle in monitor-local physical pixels (`0..mon_w`, `0..mon_h`).
    pub rect: Rect,
    /// Clean uniform inward Y-axis 3D perspective angle (`+18°` on Left, `-18°` on Right, softens on hover).
    pub tilt_y_deg: f32,
    /// X-axis pitch (kept `0.0°` so cards align cleanly along one straight macOS-style vertical plane).
    pub tilt_x_deg: f32,
    /// Hover Z-lift scale (`1.0` at rest, `1.06` when hovered).
    pub scale: f32,
}

/// Responsive strip width in physical pixels (big, bold macOS proportions on landscape; compact on portrait).
pub fn strip_width(mon_w: f32, mon_h: f32, scale: f32) -> f32 {
    let s = scale.max(1.0);
    if mon_w >= mon_h {
        (mon_w * 0.145).clamp(236.0 * s, 286.0 * s).round()
    } else {
        (mon_w * 0.20).clamp(176.0 * s, 224.0 * s).round()
    }
}

/// Compute aspect-preserving, eye-centered 3D strip card layouts in monitor-local physical pixels.
/// `items` is `&[(group_id, aspect_ratio_w_over_h)]`.
pub fn layout_strip_cards(mon_w: f32, mon_h: f32, scale: f32, side: StageSide, items: &[(u64, f32)], hovered: Option<u64>, reduce_motion: bool) -> Vec<StripCardLayout> {
    if items.is_empty() || mon_w <= 0.0 || mon_h <= 0.0 {
        return Vec::new();
    }
    let s = scale.max(1.0);
    let sw = strip_width(mon_w, mon_h, s);
    let edge_margin = (16.0 * s).round();
    let pad_x = (14.0 * s).round();
    let card_w = (sw - pad_x * 2.0).max(120.0 * s);
    let gap = (20.0 * s).round();
    let top_bot_margin = (76.0 * s).round();
    let avail_h = (mon_h - top_bot_margin * 2.0).max(140.0 * s);

    // Compute natural aspect-preserving heights for each card, clamped to clean bounds.
    let min_h = (104.0 * s).round();
    let max_h = (176.0 * s).round();
    let mut heights: Vec<f32> = items
        .iter()
        .map(|&(_, aspect)| {
            let a = if aspect.is_finite() && aspect > 0.1 { aspect.clamp(0.75, 2.0) } else { 16.0 / 9.0 };
            (card_w / a).clamp(min_h, max_h).round()
        })
        .collect();

    // Scale heights uniformly if stacked total exceeds available vertical space.
    let total_gaps = gap * (items.len().saturating_sub(1) as f32);
    let sum_h: f32 = heights.iter().sum();
    if sum_h + total_gaps > avail_h && sum_h > 1.0 {
        let k = ((avail_h - total_gaps) / sum_h).clamp(0.5, 1.0);
        for h in &mut heights {
            *h = (*h * k).max(76.0 * s).round();
        }
    }

    let final_total: f32 = heights.iter().sum::<f32>() + total_gaps;
    let mut y = ((mon_h - final_total) * 0.5).max(top_bot_margin * 0.6).round();
    let x = match side {
        StageSide::Left => edge_margin + pad_x,
        StageSide::Right => (mon_w - edge_margin - pad_x - card_w).max(edge_margin),
    };
    let base_y_tilt = match side {
        StageSide::Left => 18.0,
        StageSide::Right => -18.0,
    };

    let mut out = Vec::with_capacity(items.len());
    for (&(gid, _), &h) in items.iter().zip(heights.iter()) {
        let is_hov = hovered == Some(gid);
        let r = rect(x, y, card_w, h);
        let (tilt_y_deg, tilt_x_deg, hover_scale) = if reduce_motion {
            (0.0, 0.0, if is_hov { 1.04 } else { 1.0 })
        } else if is_hov {
            // Smooth partial straighten + gentle Z-lift on hover (macOS feel).
            (base_y_tilt * 0.20, 0.0, 1.06)
        } else {
            // Clean architectural alignment: uniform inward Y-tilt, zero X-pitch!
            (base_y_tilt, 0.0, 1.0)
        };
        out.push(StripCardLayout { group_id: gid, rect: r, tilt_y_deg, tilt_x_deg, scale: hover_scale });
        y += h + gap;
    }
    out
}

/// Persisted StageFlow window placement for one `(app_id, monitor_work_resolution)` pair,
/// used when `StageConfig::remember_sizes` is enabled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedStageSize {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

/// Stable per-app + per-monitor-resolution lookup key so landscape and portrait screens never mix sizes.
pub fn app_size_key(app_id: &str, work: Rect) -> Option<String> {
    let id = app_id.trim();
    if id.is_empty() || work.w < 100.0 || work.h < 100.0 {
        return None;
    }
    Some(format!("{}|{}x{}", id.to_ascii_lowercase(), work.w.round() as i32, work.h.round() as i32))
}

fn clamp_saved_to_work(s: SavedStageSize, work: Rect) -> Rect {
    let w = s.w.clamp(240.0_f32.min(work.w), work.w);
    let h = s.h.clamp(180.0_f32.min(work.h), work.h);
    let x = s.x.clamp(work.x, (work.right() - w).max(work.x));
    let y = s.y.clamp(work.y, (work.bottom() - h).max(work.y));
    rect(x.round(), y.round(), w.round(), h.round())
}

/// Compute a gentle center-stage placement for an active window so the big 3D strip stays visible:
/// - If `frame_for_stage && fit_windows && resizable`: computes a balanced floating center-stage frame
///   beside the strip with generous breathing room on all 4 edges (landscape AND portrait monitors).
/// - Otherwise if `nudge_clear`: gently nudges a floating window clear of the strip ONLY if it fits,
///   without changing its width or height.
///
/// Returns `None` when the window should keep its current rect untouched.
#[allow(clippy::too_many_arguments)]
pub fn compute_stage_rect(mon_work: Rect, side: StageSide, strip_w: f32, scale: f32, win_rect: Rect, frame_for_stage: bool, resizable: bool, fit_windows: bool, nudge_clear: bool) -> Option<Rect> {
    if mon_work.w < 400.0 || mon_work.h < 300.0 {
        return None;
    }
    let s = scale.max(1.0);
    let pad = (18.0 * s).round();
    let strip_band = strip_w + (20.0 * s).round();
    let avail_w = (mon_work.w - strip_band - pad).max(320.0);
    let avail_h = (mon_work.h - pad * 2.0).max(240.0);
    let stage_x = match side {
        StageSide::Left => mon_work.x + strip_band,
        StageSide::Right => mon_work.x + pad,
    };
    let stage_y = mon_work.y + pad;

    if frame_for_stage {
        if !fit_windows || !resizable {
            return None;
        }
        // Balanced floating center-stage proportions clear of the 3D strip and all 4 screen edges.
        // Landscape (~84% avail W x ~83% avail H) matches the clean centered desktop frame;
        // Portrait (~86% avail W x ~78% avail H) floats comfortably in the middle without sticking to edges.
        let portrait = mon_work.h > mon_work.w;
        let (target_w, target_h) = if portrait {
            ((avail_w * 0.86).clamp((440.0 * s).min(avail_w), avail_w).round(), (avail_h * 0.78).clamp((520.0 * s).min(avail_h), avail_h).round())
        } else {
            ((avail_w * 0.84).clamp((560.0 * s).min(avail_w), avail_w).round(), (avail_h * 0.83).clamp((420.0 * s).min(avail_h), avail_h).round())
        };
        let cx = (stage_x + (avail_w - target_w) * 0.5).round();
        let cy = (stage_y + (avail_h - target_h) * 0.5).round();
        return Some(rect(cx, cy, target_w, target_h));
    }

    if !nudge_clear || win_rect.w <= 10.0 || win_rect.h <= 10.0 {
        return None;
    }
    // Only nudge if the window currently overlaps the strip band AND fits comfortably beside it.
    let overlaps = match side {
        StageSide::Left => win_rect.x < mon_work.x + strip_band - 6.0,
        StageSide::Right => win_rect.right() > mon_work.right() - strip_band + 6.0,
    };
    if !overlaps || win_rect.w > avail_w + 12.0 {
        return None;
    }
    let nx = match side {
        StageSide::Left => stage_x.min(mon_work.right() - win_rect.w - pad * 0.5),
        StageSide::Right => (mon_work.right() - strip_band - win_rect.w).max(mon_work.x + pad * 0.5),
    };
    if (nx - win_rect.x).abs() < 6.0 {
        return None;
    }
    let ny = win_rect.y.clamp(mon_work.y, (mon_work.bottom() - win_rect.h).max(mon_work.y));
    Some(rect(nx.round(), ny.round(), win_rect.w.round(), win_rect.h.round()))
}

/// Cached visible screen rect, invisible DWM border insets `(left, top, right, bottom)`,
/// and maximized state captured right before tucking a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowGeometry {
    pub rect: Rect,
    pub insets: (i32, i32, i32, i32),
    pub maximized: bool,
}

#[derive(Clone, Debug, Default)]
struct DesktopStageState {
    groups: Vec<StageGroup>,
    /// Currently active stage group id per monitor on this virtual desktop.
    active: HashMap<isize, u64>,
    /// Monitor -> optional group id temporarily tucked by clicking empty desktop ("Reveal Desktop").
    /// `Some(gid)` restores that stage on the next click; `None` hides only the side strip and restores it on the next click.
    desktop_revealed: HashMap<isize, Option<u64>>,
    /// Groups explicitly minimized to the menu bar ("Minimize to bar") so they stay off the 5-card side strip
    /// until opened/focused again from the bar or Alt+Tab.
    parked_to_bar: HashSet<u64>,
    /// True once this virtual desktop has been engaged during the current active Stage Manager session.
    engaged: bool,
}

#[derive(Clone, Debug, Default)]
pub struct StageManager {
    current_desktop: DesktopId,
    desktops: HashMap<DesktopId, DesktopStageState>,
    /// Windows tucked by Stage Manager itself across ALL desktops (restored cleanly when disabling Stage Manager).
    tucked_by_us: Vec<isize>,
    /// Original placement before Stage Manager fitted/nudged a window across ALL desktops (restored on disable).
    saved_rects: HashMap<isize, SavedPlacement>,
    /// Windows that the user manually moved/resized while Stage Manager was ON (don't fight them!).
    user_positioned: HashSet<isize>,
    /// Windows that have already been framed (or restored to remembered StageFlow size) during the
    /// **current active StageFlow session**. Always cleared on `disengage()`.
    session_framed: HashSet<isize>,
    /// Per-HWND remembered StageFlow placement (captured ONLY for windows in `session_framed` so
    /// normal-usage windows tucked during initial `engage()` never overwrite remembered StageFlow sizes).
    hwnd_stage_memory: HashMap<isize, SavedPlacement>,
    /// Persistent per-`(app_id, work_resolution)` StageFlow sizes used when `StageConfig::remember_sizes` is ON.
    app_stage_memory: BTreeMap<String, SavedStageSize>,
    /// Windows refused by UIPI (elevated admin windows) — treated as floating/unmanaged for this session.
    unmanaged: HashSet<isize>,
    /// Last known valid aspect ratio (`w / h`) per window so minimized/UWP cards keep true proportions.
    aspects: HashMap<isize, f32>,
    /// Exact last visible screen rect & invisible DWM border insets `(dl, dt, dr, db)` captured before tucking.
    last_geometry: HashMap<isize, WindowGeometry>,
    next_id: u64,
    clock: u64,
}

fn promote_last(g: &mut StageGroup, h: isize) {
    if let Some(pos) = g.windows.iter().position(|&x| x == h) {
        g.windows.remove(pos);
        g.windows.push(h);
    }
    g.last_active = h;
}

impl StageManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_desktop(&self) -> DesktopId {
        self.current_desktop
    }

    fn desk(&self) -> Option<&DesktopStageState> {
        self.desktops.get(&self.current_desktop)
    }

    fn desk_mut(&mut self) -> &mut DesktopStageState {
        self.desktops.entry(self.current_desktop).or_default()
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    fn is_excluded(&self, w: &StageWindow, excluded: &[String]) -> bool {
        w.is_game || self.unmanaged.contains(&w.hwnd) || (!w.app_id.is_empty() && excluded.iter().any(|e| e.eq_ignore_ascii_case(&w.app_id)))
    }

    pub fn active_group_id(&self, monitor: isize) -> Option<u64> {
        self.desk()?.active.get(&monitor).copied()
    }

    pub fn active_group(&self, monitor: isize) -> Option<&StageGroup> {
        let d = self.desk()?;
        let gid = d.active.get(&monitor)?;
        d.groups.iter().find(|g| g.id == *gid)
    }

    pub fn group(&self, group_id: u64) -> Option<&StageGroup> {
        self.desk()?.groups.iter().find(|g| g.id == group_id)
    }

    /// Find the `(monitor, group_id)` containing `hwnd` on the current virtual desktop.
    pub fn group_for_hwnd(&self, hwnd: isize) -> Option<(isize, u64)> {
        self.desk()?.groups.iter().find(|g| g.windows.contains(&hwnd)).map(|g| (g.monitor, g.id))
    }

    pub fn aspect_of(&self, group: &StageGroup) -> f32 {
        group.windows.iter().rev().find_map(|h| self.aspects.get(h).copied()).filter(|a| a.is_finite() && *a > 0.1).unwrap_or(16.0 / 9.0)
    }

    pub fn is_desktop_revealed(&self, monitor: isize) -> bool {
        self.desk().is_some_and(|d| d.desktop_revealed.contains_key(&monitor))
    }

    pub fn revealed_group_id(&self, monitor: isize) -> Option<u64> {
        self.desk()?.desktop_revealed.get(&monitor).copied().flatten()
    }

    pub fn remember_geometry(&mut self, hwnd: isize, visible_rect: Rect, insets: (i32, i32, i32, i32), maximized: bool) {
        if visible_rect.w > 40.0 && visible_rect.h > 40.0 {
            self.last_geometry.insert(hwnd, WindowGeometry { rect: visible_rect, insets, maximized });
            self.aspects.insert(hwnd, (visible_rect.w / visible_rect.h).clamp(0.5, 2.5));
        }
    }

    pub fn remembered_geometry(&self, hwnd: isize) -> Option<WindowGeometry> {
        self.last_geometry.get(&hwnd).copied()
    }

    /// Load persistent per-app StageFlow sizes (used when `StageConfig::remember_sizes` is enabled).
    pub fn set_app_stage_memory(&mut self, map: BTreeMap<String, SavedStageSize>) {
        self.app_stage_memory = map;
    }

    /// Snapshot persistent per-app StageFlow sizes for saving to disk.
    pub fn app_stage_memory(&self) -> &BTreeMap<String, SavedStageSize> {
        &self.app_stage_memory
    }

    /// Record a window's live StageFlow geometry (only if it has actually been active on center stage
    /// during this session, so normal-usage windows tucked on initial `engage()` never clobber memory!).
    pub fn remember_stage_size(&mut self, hwnd: isize, app_id: &str, work: Rect, visible_rect: Rect, maximized: bool) {
        if !self.session_framed.contains(&hwnd) || (!maximized && (visible_rect.w < 120.0 || visible_rect.h < 80.0)) {
            return;
        }
        self.hwnd_stage_memory.insert(hwnd, SavedPlacement { rect: visible_rect, maximized });
        if let Some(key) = app_size_key(app_id, work) {
            if self.app_stage_memory.len() >= 96 && !self.app_stage_memory.contains_key(&key) {
                if let Some(first) = self.app_stage_memory.keys().next().cloned() {
                    self.app_stage_memory.remove(&first);
                }
            }
            self.app_stage_memory.insert(key, SavedStageSize { x: visible_rect.x, y: visible_rect.y, w: visible_rect.w, h: visible_rect.h, maximized });
        }
    }

    /// Release a window from StageFlow groups (e.g. when its monitor is disabled or it moves to a disabled monitor)
    /// without permanently marking it unmanaged so it can re-enter StageFlow later.
    pub fn release_window(&mut self, hwnd: isize) {
        for d in self.desktops.values_mut() {
            for g in &mut d.groups {
                g.windows.retain(|&h| h != hwnd);
                if g.last_active == hwnd {
                    g.last_active = g.windows.last().copied().unwrap_or(0);
                }
            }
            d.groups.retain(|g| !g.windows.is_empty());
            d.active.retain(|&mon, &mut gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon));
            d.desktop_revealed.retain(|&mon, opt| opt.is_none_or(|gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon)));
            d.parked_to_bar.retain(|gid| d.groups.iter().any(|g| g.id == *gid));
        }
        self.tucked_by_us.retain(|&h| h != hwnd);
        self.saved_rects.remove(&hwnd);
        self.session_framed.remove(&hwnd);
    }

    /// Mark an elevated/UIPI-protected window as unmanaged so Stage Manager never creates a phantom strip card.
    /// Put away by StageFlow, and not by the user.
    pub fn is_tucked(&self, hwnd: isize) -> bool {
        self.tucked_by_us.contains(&hwnd)
    }
    pub fn mark_unmanaged(&mut self, hwnd: isize) {
        self.unmanaged.insert(hwnd);
        for d in self.desktops.values_mut() {
            for g in &mut d.groups {
                g.windows.retain(|&h| h != hwnd);
                if g.last_active == hwnd {
                    g.last_active = g.windows.last().copied().unwrap_or(0);
                }
            }
            d.groups.retain(|g| !g.windows.is_empty());
            d.active.retain(|&mon, &mut gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon));
            d.desktop_revealed.retain(|&mon, opt| opt.is_none_or(|gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon)));
            d.parked_to_bar.retain(|gid| d.groups.iter().any(|g| g.id == *gid));
        }
        self.tucked_by_us.retain(|&h| h != hwnd);
        self.saved_rects.remove(&hwnd);
        self.session_framed.remove(&hwnd);
        self.hwnd_stage_memory.remove(&hwnd);
    }

    pub fn is_current_desktop_engaged(&self) -> bool {
        self.desk().is_some_and(|d| d.engaged)
    }

    /// Re-track windows whose in-flight restore was aborted (e.g. entering a game or switching virtual desktops
    /// mid-transition) so they remain known as tucked and are never orphaned minimized.
    pub fn revert_aborted_restore(&mut self, monitor: isize, hwnds: &[isize], prev_active_hint: Option<isize>) {
        for &h in hwnds {
            if !self.tucked_by_us.contains(&h) {
                self.tucked_by_us.push(h);
            }
        }
        // Only point `active[monitor]` back to `prev_active_hint` if it was NOT already tucked/minimized;
        // otherwise clear `active[monitor]` so the tucked app shows cleanly on the side strip instead of vanishing!
        let valid_prev = prev_active_hint
            .filter(|h| !self.tucked_by_us.contains(h))
            .and_then(|prev_h| self.desk().and_then(|d| d.groups.iter().find(|g| g.monitor == monitor && g.windows.contains(&prev_h)).map(|g| g.id)));
        if let Some(gid) = valid_prev {
            self.desk_mut().active.insert(monitor, gid);
        } else {
            self.desk_mut().active.remove(&monitor);
        }
    }

    /// Rebuild groups on the current desktop (e.g. after switching `StageGrouping` between `ByApp` and `SingleWindow`),
    /// returning `StageActions` to tuck newly split-out windows and restore newly combined active-group siblings!
    pub fn regroup_current_desktop(&mut self, wins: &[StageWindow], cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>) -> StageActions {
        let prev_focus = self.desk().and_then(|d| d.active.values().next().and_then(|gid| d.groups.iter().find(|g| g.id == *gid)).map(|g| g.last_active)).unwrap_or(0);
        let d = self.desk_mut();
        d.groups.clear();
        d.active.clear();
        d.desktop_revealed.clear();
        d.parked_to_bar.clear();
        let mut fx = self.engage(wins, prev_focus, cfg, work_areas);
        // Also restore any minimized sibling windows that now belong to an active group (e.g. SingleWindow -> ByApp).
        let active_wins: Vec<isize> =
            self.desk().map(|d| d.active.values().filter_map(|gid| d.groups.iter().find(|g| g.id == *gid)).flat_map(|g| g.windows.iter().copied()).collect()).unwrap_or_default();
        for h in active_wins {
            if wins.iter().any(|w| w.hwnd == h && w.minimized) && !fx.restore.contains(&h) {
                fx.restore.push(h);
                self.tucked_by_us.retain(|&x| x != h);
            }
        }
        fx
    }

    /// Release any tucked windows belonging to a newly excluded `app_id` across ALL desktops,
    /// returning `(windows_to_restore, saved_placements_to_restore)`.
    pub fn release_excluded(&mut self, app_id: &str, wins: &[StageWindow]) -> (Vec<isize>, Vec<(isize, SavedPlacement)>) {
        let mut restore = Vec::new();
        let mut saved = Vec::new();
        for w in wins {
            if !w.app_id.is_empty() && w.app_id.eq_ignore_ascii_case(app_id) {
                if self.tucked_by_us.contains(&w.hwnd) || w.minimized {
                    restore.push(w.hwnd);
                }
                self.tucked_by_us.retain(|&h| h != w.hwnd);
                if let Some(pl) = self.saved_rects.remove(&w.hwnd) {
                    saved.push((w.hwnd, pl));
                }
                self.session_framed.remove(&w.hwnd);
            }
        }
        (restore, saved)
    }

    /// True when `monitor` currently has a visible active stage (used by Alt+Tab to avoid skipping index 0 on an empty desktop).
    pub fn has_active_on(&self, monitor: isize) -> bool {
        self.desk().is_some_and(|d| d.active.contains_key(&monitor) && !d.desktop_revealed.contains_key(&monitor))
    }

    /// All managed window HWNDs across ALL virtual desktops (for clean shutdown snapshots).
    pub fn all_managed_hwnds(&self) -> Vec<isize> {
        self.desktops.values().flat_map(|d| d.groups.iter().flat_map(|g| g.windows.iter().copied())).collect()
    }

    /// Snapshot all managed groups on the current virtual desktop (both active center stage and
    /// parked side-strip / bar groups) in deterministic order (active groups first, then most-recent strip order).
    pub fn snapshot_current_desktop(&self) -> Vec<SnapshotStageGroup> {
        let Some(d) = self.desk() else { return Vec::new() };
        let mut out: Vec<SnapshotStageGroup> = d
            .groups
            .iter()
            .filter(|g| !g.windows.is_empty())
            .map(|g| SnapshotStageGroup {
                monitor: g.monitor,
                windows: g.windows.clone(),
                last_active: if g.last_active != 0 && g.windows.contains(&g.last_active) { g.last_active } else { g.windows.last().copied().unwrap_or(0) },
                is_active: d.active.get(&g.monitor).copied() == Some(g.id),
                last_used: g.last_used,
                parked_to_bar: d.parked_to_bar.contains(&g.id),
            })
            .collect();
        out.sort_by(|a, b| b.is_active.cmp(&a.is_active).then_with(|| b.last_used.cmp(&a.last_used)));
        out
    }

    /// Remember that the user manually moved or resized `hwnd` during Stage Manager so we don't fight them.
    pub fn mark_user_positioned(&mut self, hwnd: isize) {
        self.user_positioned.insert(hwnd);
    }

    /// Up to `MAX_STRIP_GROUPS` (5) most-recently-used inactive groups on `monitor` of the current virtual desktop,
    /// excluding any groups explicitly minimized to the bar (`parked_to_bar`).
    pub fn strip_groups(&self, monitor: isize) -> Vec<&StageGroup> {
        let Some(d) = self.desk() else { return Vec::new() };
        let active_id = d.active.get(&monitor).copied();
        let revealed = d.desktop_revealed.contains_key(&monitor);
        let mut list: Vec<&StageGroup> =
            d.groups.iter().filter(|g| g.monitor == monitor && !d.parked_to_bar.contains(&g.id) && (revealed || Some(g.id) != active_id) && !g.windows.is_empty()).collect();
        list.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| b.id.cmp(&a.id)));
        list.truncate(MAX_STRIP_GROUPS);
        list
    }

    /// All stages on the current virtual desktop in deterministic Alt+Tab MRU order:
    /// 1. Active stage on `primary_monitor` (index 0, so a quick Alt+Tab tap lands on index 1 — the previous stage!)
    /// 2. Inactive stages on `primary_monitor` sorted by `last_used` descending
    /// 3. Stages on other monitors sorted by `last_used` descending
    pub fn switcher_order(&self, primary_monitor: isize) -> Vec<(isize, u64)> {
        let Some(d) = self.desk() else { return Vec::new() };
        let mut out = Vec::new();
        let primary_active = d.active.get(&primary_monitor).copied().filter(|_| !d.desktop_revealed.contains_key(&primary_monitor));
        if let Some(aid) = primary_active {
            if d.groups.iter().any(|g| g.id == aid && g.monitor == primary_monitor && !g.windows.is_empty()) {
                out.push((primary_monitor, aid));
            }
        }
        let mut same_mon: Vec<&StageGroup> = d.groups.iter().filter(|g| g.monitor == primary_monitor && Some(g.id) != primary_active && !g.windows.is_empty()).collect();
        same_mon.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| b.id.cmp(&a.id)));
        for g in same_mon {
            out.push((g.monitor, g.id));
        }
        let mut other_mon: Vec<&StageGroup> = d.groups.iter().filter(|g| g.monitor != primary_monitor && !g.windows.is_empty()).collect();
        other_mon.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| b.id.cmp(&a.id)));
        for g in other_mon {
            out.push((g.monitor, g.id));
        }
        out
    }

    /// Group ID containing `hwnd` on the current virtual desktop, if managed.
    pub fn group_of(&self, hwnd: isize) -> Option<u64> {
        self.desk()?.groups.iter().find(|g| g.windows.contains(&hwnd)).map(|g| g.id)
    }

    /// All currently managed window HWNDs on the current virtual desktop (used for `DWMWA_TRANSITIONS_FORCEDISABLED`).
    pub fn managed_hwnds(&self) -> Vec<isize> {
        self.desk().map(|d| d.groups.iter().flat_map(|g| g.windows.iter().copied()).collect()).unwrap_or_default()
    }

    /// Prune truly closed HWNDs (`!is_alive(h)`) across ALL virtual desktops and remove deleted virtual desktops,
    /// without ever wiping cloaked windows sitting on inactive virtual desktops!
    pub fn prune_dead(&mut self, is_alive: impl Fn(isize) -> bool, valid_desktops: &[DesktopId]) {
        if !valid_desktops.is_empty() {
            let cur = self.current_desktop;
            self.desktops.retain(|id, _| *id == cur || valid_desktops.contains(id));
        }
        for d in self.desktops.values_mut() {
            for g in &mut d.groups {
                g.windows.retain(|&h| is_alive(h));
                if !g.windows.contains(&g.last_active) {
                    g.last_active = g.windows.last().copied().unwrap_or(0);
                }
            }
            d.groups.retain(|g| !g.windows.is_empty());
            d.active.retain(|&mon, &mut gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon));
            d.desktop_revealed.retain(|&mon, opt| opt.is_none_or(|gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon)));
            d.parked_to_bar.retain(|gid| d.groups.iter().any(|g| g.id == *gid));
        }
        self.tucked_by_us.retain(|&h| is_alive(h));
        self.saved_rects.retain(|&h, _| is_alive(h));
        self.user_positioned.retain(|&h| is_alive(h));
        self.session_framed.retain(|&h| is_alive(h));
        self.hwnd_stage_memory.retain(|&h, _| is_alive(h));
        self.aspects.retain(|&h, _| is_alive(h));
        self.last_geometry.retain(|&h, _| is_alive(h));
        self.unmanaged.retain(|&h| is_alive(h));
    }

    /// Switch to another Windows Virtual Desktop while keeping the previous desktop's stages & bundles
    /// 100% intact! When `enabled` is true and the entered desktop was not yet engaged in this session,
    /// automatically engages its remembered (or fresh) stages.
    pub fn set_desktop(&mut self, desktop: DesktopId, wins: &[StageWindow], focused: isize, cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>, enabled: bool) -> StageActions {
        self.current_desktop = desktop;
        if !enabled {
            return StageActions::default();
        }
        let already_engaged = self.desktops.get(&desktop).is_some_and(|d| d.engaged);
        if already_engaged {
            self.sync_windows(wins, &cfg.excluded, cfg.grouping);
            StageActions::default()
        } else {
            self.engage(wins, focused, cfg, work_areas)
        }
    }

    /// Synchronize tracked groups on the **current virtual desktop** with its live open windows.
    /// Other virtual desktops' remembered groups & bundles are left completely untouched, except
    /// migrating any window that moved from another desktop onto this one.
    pub fn sync_windows(&mut self, wins: &[StageWindow], excluded: &[String], grouping: StageGrouping) {
        self.sync_windows_with_pending(wins, excluded, grouping, &[], &[]);
    }

    /// Synchronize tracked groups while protecting in-flight StageFlow transitions:
    /// - Active stages whose windows are in `pending_restore` (mid-flight or waking up asynchronously)
    ///   are NEVER evicted from `active[mon]`, so returning miniatures NEVER flash back onto the strip
    ///   and rapid desktop/card clicks NEVER lose track of the active stage!
    /// - Groups whose windows are all in `pending_tuck` (asynchronously minimizing via `ShowWindowAsync`)
    ///   are NEVER re-promoted as `active[mon]` mid-tuck!
    pub fn sync_windows_with_pending(&mut self, wins: &[StageWindow], excluded: &[String], grouping: StageGrouping, pending_restore: &[isize], pending_tuck: &[isize]) {
        for w in wins {
            if !w.minimized && !w.is_game && w.rect.w > 40.0 && w.rect.h > 40.0 {
                self.aspects.insert(w.hwnd, (w.rect.w / w.rect.h).clamp(0.5, 2.5));
            }
        }
        let live: HashMap<isize, &StageWindow> = wins.iter().filter(|w| !self.is_excluded(w, excluded)).map(|w| (w.hwnd, w)).collect();

        // 0. If a window moved from another virtual desktop onto the current one, remove it from the old desktop.
        let cur = self.current_desktop;
        for (&did, d) in &mut self.desktops {
            if did == cur {
                continue;
            }
            for g in &mut d.groups {
                g.windows.retain(|h| !live.contains_key(h));
                if !g.windows.contains(&g.last_active) {
                    g.last_active = g.windows.last().copied().unwrap_or(0);
                }
            }
            d.groups.retain(|g| !g.windows.is_empty());
            d.active.retain(|&mon, &mut gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon));
            d.desktop_revealed.retain(|&mon, opt| opt.is_none_or(|gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon)));
            d.parked_to_bar.retain(|gid| d.groups.iter().any(|g| g.id == *gid));
        }

        // 1. Prune closed, excluded, game, or monitor-migrated windows on the current desktop.
        {
            let d = self.desk_mut();
            for g in &mut d.groups {
                g.windows.retain(|&h| live.get(&h).is_some_and(|w| w.monitor == g.monitor));
                if !g.windows.contains(&g.last_active) {
                    g.last_active = g.windows.last().copied().unwrap_or(0);
                }
            }
            d.groups.retain(|g| !g.windows.is_empty());
            d.active.retain(|&mon, &mut gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon));
            d.desktop_revealed.retain(|&mon, opt| opt.is_none_or(|gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon)));
            d.parked_to_bar.retain(|gid| d.groups.iter().any(|g| g.id == *gid));
        }

        // 2. Register any newly seen or monitor-migrated window on the current desktop.
        // Snapshot monitors that ALREADY have an active stage so launching a new app or dragging a window
        // across monitors does NOT silently overwrite `d.active[mon]` before `on_focus()` tucks the old stage!
        let had_active: HashSet<isize> = self.desk().map(|d| d.active.keys().copied().collect()).unwrap_or_default();
        // Iterate `wins` in reverse (back-to-front, since `wins` is front-to-back) so `g.windows.last()`
        // and `g.last_active` always correspond to the frontmost window!
        for w in wins.iter().rev() {
            if !live.contains_key(&w.hwnd) {
                continue;
            }
            if self.desk().is_some_and(|d| d.groups.iter().any(|g| g.windows.contains(&w.hwnd))) {
                continue;
            }
            let same_app_idx = if grouping == StageGrouping::ByApp && !w.app_id.is_empty() {
                self.desk().and_then(|d| d.groups.iter().position(|g| g.monitor == w.monitor && g.windows.iter().any(|h| live.get(h).is_some_and(|lw| lw.app_id.eq_ignore_ascii_case(&w.app_id)))))
            } else {
                None
            };
            if let Some(idx) = same_app_idx {
                let ts = self.tick();
                let g = &mut self.desk_mut().groups[idx];
                g.windows.push(w.hwnd);
                if !w.minimized {
                    g.last_active = w.hwnd;
                    g.last_used = ts;
                }
                continue;
            }
            let id = self.alloc_id();
            let ts = self.tick();
            let d = self.desk_mut();
            d.groups.push(StageGroup { id, monitor: w.monitor, windows: vec![w.hwnd], last_active: w.hwnd, last_used: ts });
            if !w.minimized && !d.desktop_revealed.contains_key(&w.monitor) && !had_active.contains(&w.monitor) {
                // Only seed `active[mon]` on monitors that didn't already have an active stage (initial sync):
                // since we walk back-to-front, the frontmost non-minimized window wins!
                d.active.insert(w.monitor, id);
            }
        }

        // 3. If a parked-to-bar group has a window restored externally, unpark it back into StageFlow;
        //    and if every window in a monitor's active group was manually minimized by the user (not via
        //    desktop reveal AND not currently pending restore in a StageFlow transition!), clear `active[mon]`
        //    so the app immediately appears as a card on the side strip!
        {
            let d = self.desk_mut();
            let unpark: Vec<u64> = d
                .parked_to_bar
                .iter()
                .copied()
                .filter(|gid| d.groups.iter().find(|g| g.id == *gid).is_some_and(|g| g.windows.iter().any(|h| !pending_tuck.contains(h) && live.get(h).is_some_and(|w| !w.minimized))))
                .collect();
            for gid in unpark {
                d.parked_to_bar.remove(&gid);
            }
            let minimized_active: Vec<isize> = d
                .active
                .iter()
                .filter(|&(&mon, &gid)| {
                    !d.desktop_revealed.contains_key(&mon)
                        && d.groups
                            .iter()
                            .find(|g| g.id == gid)
                            .is_some_and(|g| !g.windows.is_empty() && !g.windows.iter().any(|h| pending_restore.contains(h)) && g.windows.iter().all(|h| live.get(h).is_some_and(|w| w.minimized)))
                })
                .map(|(&mon, _)| mon)
                .collect();
            for mon in minimized_active {
                d.active.remove(&mon);
            }
        }

        // 4. If a monitor's active group closed, promote the most recent remaining visible group (if any),
        //    never re-promoting windows that are currently mid-tuck!
        let d = self.desk_mut();
        let mons: Vec<isize> = d.groups.iter().map(|g| g.monitor).collect();
        for mon in mons {
            if !d.active.contains_key(&mon) && !d.desktop_revealed.contains_key(&mon) {
                if let Some(best) = d
                    .groups
                    .iter()
                    .filter(|g| g.monitor == mon && g.windows.iter().any(|h| !pending_tuck.contains(h) && live.get(h).is_some_and(|w| !w.minimized)))
                    .max_by_key(|g| g.last_used)
                    .map(|g| g.id)
                {
                    d.active.insert(mon, best);
                }
            }
        }
    }

    /// Compute center-stage framing or nudging for the active stage's windows on `monitor`.
    /// - First time a resizable window enters center stage in this StageFlow session:
    ///   - If `cfg.remember_sizes` is ON and a StageFlow size was remembered (for this window or app+monitor),
    ///     restores that remembered StageFlow placement (or keeps it maximized if the user maximized it in StageFlow).
    ///   - Otherwise frames it cleanly to the neat centered floating size beside the strip (landscape & portrait).
    /// - Non-resizable windows (`!w.resizable`) are NEVER resized (only gently nudged clear of the strip if needed).
    /// - Once framed during this session (`session_framed`), any resize/move/maximize the user makes stays untouched
    ///   for the rest of the session.
    fn plan_framing(&mut self, monitor: isize, wins: &[StageWindow], mon_work: Option<(Rect, f32)>, cfg: &StageConfig, out_place: &mut Vec<(isize, Rect)>) {
        let Some(active) = self.active_group(monitor).cloned() else { return };
        self.frame(cfg.side_on(monitor), &active.windows, wins, mon_work, cfg, out_place);
    }
    fn frame(&mut self, side: StageSide, members: &[isize], wins: &[StageWindow], mon_work: Option<(Rect, f32)>, cfg: &StageConfig, out_place: &mut Vec<(isize, Rect)>) {
        let Some((work, scale)) = mon_work else { return };
        let sw = strip_width(work.w, work.h, scale);
        for &h in members {
            let Some(w) = wins.iter().find(|x| x.hwnd == h) else { continue };
            if w.fullscreen || w.is_game {
                continue;
            }
            let (cur_rect, cur_max) = if w.minimized {
                match self.remembered_geometry(h) {
                    Some(g) => (g.rect, g.maximized),
                    None => (w.rect, w.maximized),
                }
            } else {
                (w.rect, w.maximized)
            };

            // Already framed during this active StageFlow session: respect whatever size/state the user chose!
            if self.session_framed.contains(&h) {
                continue;
            }
            self.session_framed.insert(h);

            // Non-resizable windows: NEVER resize! Only gently nudge clear of strip if overlapping and it fits.
            if !w.resizable {
                if !cur_max && !self.user_positioned.contains(&h) {
                    if let Some(target) = compute_stage_rect(work, side, sw, scale, cur_rect, false, false, false, cfg.nudge_clear) {
                        if cur_rect.w > 40.0 && cur_rect.h > 40.0 {
                            self.saved_rects.entry(h).or_insert(SavedPlacement { rect: cur_rect, maximized: false });
                        }
                        out_place.push((h, target));
                    }
                }
                continue;
            }

            if !cfg.fit_maximized {
                if !cur_max && !self.user_positioned.contains(&h) {
                    if let Some(target) = compute_stage_rect(work, side, sw, scale, cur_rect, false, true, false, cfg.nudge_clear) {
                        if cur_rect.w > 40.0 && cur_rect.h > 40.0 {
                            self.saved_rects.entry(h).or_insert(SavedPlacement { rect: cur_rect, maximized: false });
                        }
                        out_place.push((h, target));
                    }
                }
                continue;
            }

            // Remember-sizes mode: restore the user's saved StageFlow placement if we have one.
            if cfg.remember_sizes {
                let remembered = self.hwnd_stage_memory.get(&h).copied().or_else(|| {
                    app_size_key(&w.app_id, work).and_then(|k| self.app_stage_memory.get(&k).copied()).map(|s| SavedPlacement { rect: clamp_saved_to_work(s, work), maximized: s.maximized })
                });
                if let Some(mem) = remembered {
                    if mem.maximized {
                        // User explicitly kept this window maximized inside StageFlow.
                        continue;
                    }
                    let target = clamp_saved_to_work(SavedStageSize { x: mem.rect.x, y: mem.rect.y, w: mem.rect.w, h: mem.rect.h, maximized: false }, work);
                    if cur_max || cur_rect.w > 40.0 && cur_rect.h > 40.0 {
                        self.saved_rects.entry(h).or_insert(SavedPlacement { rect: cur_rect, maximized: cur_max });
                    }
                    out_place.push((h, target));
                    continue;
                }
            }

            // First time in this StageFlow session (or reset-each-time mode): neat floating center-stage size!
            if let Some(target) = compute_stage_rect(work, side, sw, scale, cur_rect, true, true, true, cfg.nudge_clear) {
                if cur_max || (cur_rect.w > 40.0 && cur_rect.h > 40.0) {
                    self.saved_rects.entry(h).or_insert(SavedPlacement { rect: cur_rect, maximized: cur_max });
                }
                out_place.push((h, target));
            }
        }
    }

    /// Activate Stage Manager on the current virtual desktop (reusing any remembered groups & bundles!):
    /// - Keeps the focused window's group (or remembered active stage) on center stage on each monitor.
    /// - Tucks every other non-minimized, non-fullscreen, non-game window onto the strip.
    /// - Hard invariant: NEVER tucks or resizes a fullscreen window or game window!
    pub fn engage(&mut self, wins: &[StageWindow], focused: isize, cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>) -> StageActions {
        self.sync_windows(wins, &cfg.excluded, cfg.grouping);
        self.desk_mut().desktop_revealed.clear();
        self.desk_mut().engaged = true;
        let mut fx = StageActions::default();

        let focused_idx = self.desk().and_then(|d| d.groups.iter().position(|g| g.windows.contains(&focused)));
        // A monitor is left alone while a game or fullscreen app is what is being looked at there. One that sits behind
        // other windows is only skipped itself (`wins` is front-to-back).
        let mut seen: HashSet<isize> = HashSet::new();
        let mut protected_mons: HashSet<isize> = wins.iter().filter(|w| !w.minimized && seen.insert(w.monitor) && is_protected(w)).map(|w| w.monitor).collect();
        // An always-on-top game comes first in the list even when a window of this monitor has the focus.
        if let Some(f) = wins.iter().find(|w| w.hwnd == focused && focused_idx.is_some() && !is_protected(w)) {
            protected_mons.remove(&f.monitor);
        }

        if let Some(idx) = focused_idx {
            let ts = self.tick();
            let d = self.desk_mut();
            let (gid, mon) = (d.groups[idx].id, d.groups[idx].monitor);
            if !protected_mons.contains(&mon) {
                promote_last(&mut d.groups[idx], focused);
                d.groups[idx].last_used = ts;
                d.active.insert(mon, gid);
            }
        }

        let live_map: HashMap<isize, &StageWindow> = wins.iter().map(|w| (w.hwnd, w)).collect();
        let groups_snapshot: Vec<(isize, u64, Vec<isize>)> = self.desk().map(|d| d.groups.iter().map(|g| (g.monitor, g.id, g.windows.clone())).collect()).unwrap_or_default();
        for (mon, gid, gwins) in groups_snapshot {
            if protected_mons.contains(&mon) {
                continue;
            }
            let is_active = self.desk().and_then(|d| d.active.get(&mon).copied()) == Some(gid);
            for h in gwins {
                let Some(w) = live_map.get(&h) else { continue };
                if w.minimized || w.fullscreen || w.is_game {
                    continue;
                }
                if !is_active {
                    fx.tuck.push(h);
                    if !self.tucked_by_us.contains(&h) {
                        self.tucked_by_us.push(h);
                    }
                }
            }
        }

        let mons: Vec<isize> = self.desk().map(|d| d.active.keys().copied().collect()).unwrap_or_default();
        for mon in mons {
            if !protected_mons.contains(&mon) {
                self.plan_framing(mon, wins, work_areas.get(&mon).copied(), cfg, &mut fx.place);
            }
        }
        // The others get their size now as well, while nobody is looking at them.
        for h in fx.tuck.clone() {
            let mon = live_map.get(&h).map_or(0, |w| w.monitor);
            self.frame(cfg.side_on(mon), &[h], wins, work_areas.get(&mon).copied(), cfg, &mut fx.ready);
        }
        fx
    }

    /// Called when an external window gains foreground focus while Stage Manager is active.
    pub fn on_focus(&mut self, hwnd: isize, wins: &[StageWindow], cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>) -> StageActions {
        self.sync_windows(wins, &cfg.excluded, cfg.grouping);
        // Never touch a monitor whose fullscreen app or game has just been given the focus.
        if wins.iter().any(|w| w.hwnd == hwnd && (w.fullscreen || w.is_game)) {
            return StageActions::default();
        }
        let found = self.desk().and_then(|d| d.groups.iter().position(|g| g.windows.contains(&hwnd)).map(|idx| (idx, d.groups[idx].id, d.groups[idx].monitor)));
        let Some((idx, gid, mon)) = found else {
            return StageActions::default();
        };
        // A game or fullscreen app behind this window is no reason to stop: it is skipped window by window.
        self.desk_mut().desktop_revealed.remove(&mon);
        if self.desk().and_then(|d| d.active.get(&mon).copied()) == Some(gid) {
            let ts = self.tick();
            let g = &mut self.desk_mut().groups[idx];
            promote_last(g, hwnd);
            g.last_used = ts;
            return StageActions::default();
        }
        let mut fx = self.switch_to_inner(mon, gid, Some(hwnd), false, wins, cfg, work_areas);
        fx.restore.retain(|&h| h != hwnd);
        fx.focus = None;
        fx
    }

    /// 1-click switch to `group_id` on `monitor`: tucks previous active stage sideways and restores every window in `group_id`.
    pub fn switch_to(&mut self, monitor: isize, group_id: u64, wins: &[StageWindow], cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>) -> StageActions {
        self.switch_to_inner(monitor, group_id, None, true, wins, cfg, work_areas)
    }

    /// Switch to `group_id` on `monitor` and specifically focus `target_hwnd` inside that stage (e.g. clicking
    /// a specific window from a taskbar preview or Start Search).
    pub fn switch_to_hwnd(&mut self, monitor: isize, group_id: u64, target_hwnd: isize, wins: &[StageWindow], cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>) -> StageActions {
        self.switch_to_inner(monitor, group_id, Some(target_hwnd), true, wins, cfg, work_areas)
    }

    #[allow(clippy::too_many_arguments)]
    fn switch_to_inner(
        &mut self,
        monitor: isize,
        group_id: u64,
        prefer_focus: Option<isize>,
        allow_slot_swap: bool,
        wins: &[StageWindow],
        cfg: &StageConfig,
        work_areas: &HashMap<isize, (Rect, f32)>,
    ) -> StageActions {
        let mut fx = StageActions::default();
        let Some(target_idx) = self.desk().and_then(|d| d.groups.iter().position(|g| g.id == group_id && g.monitor == monitor)) else {
            return fx;
        };
        let prev_id = self.desk().and_then(|d| d.active.get(&monitor).copied());
        let revealed = self.desk_mut().desktop_revealed.remove(&monitor).is_some();
        if prev_id == Some(group_id) && !revealed {
            let focus = prefer_focus.unwrap_or_else(|| self.desk().map_or(0, |d| d.groups[target_idx].last_active));
            fx.focus = (focus != 0).then_some(focus);
            return fx;
        }

        // Only swap outgoing stage directly into `clicked_rank` when the clicked card was actually visible
        // among the 5 recent cards on the side strip! When switching to an overflow app (6th+ open app,
        // chosen from the taskbar/menu bar like macOS), promote the outgoing stage to the TOP of the 5-card
        // strip so the app you just left stays immediately accessible while the oldest 5th retires to the bar.
        let was_on_strip = self.strip_groups(monitor).iter().any(|g| g.id == group_id);
        let clicked_rank = self.desk().map_or(0, |d| d.groups[target_idx].last_used);
        let swap_in_place = allow_slot_swap && was_on_strip;

        // Tuck every non-game/non-fullscreen window in the previous active stage on this monitor.
        let prev_ts = if swap_in_place { clicked_rank } else { self.tick() };
        let mut to_tuck = Vec::new();
        if let Some(pid) = prev_id {
            if pid != group_id {
                if let Some(prev) = self.desk_mut().groups.iter_mut().find(|g| g.id == pid) {
                    prev.last_used = prev_ts;
                    to_tuck.extend(prev.windows.iter().copied());
                }
            }
        }
        for h in to_tuck {
            if wins.iter().any(|w| w.hwnd == h && (w.is_game || w.fullscreen)) {
                continue;
            }
            fx.tuck.push(h);
            if !self.tucked_by_us.contains(&h) {
                self.tucked_by_us.push(h);
            }
        }

        // Activate target group and restore all windows bundled in it (back-to-front so `focus` is last/on top).
        let ts = self.tick();
        let d = self.desk_mut();
        d.parked_to_bar.remove(&group_id);
        let g = &mut d.groups[target_idx];
        if let Some(pf) = prefer_focus {
            if g.windows.contains(&pf) {
                promote_last(g, pf);
            }
        } else if g.last_active != 0 && g.windows.contains(&g.last_active) {
            let la = g.last_active;
            promote_last(g, la);
        }
        g.last_used = ts;
        let focus = if g.last_active != 0 { g.last_active } else { g.windows.last().copied().unwrap_or(0) };
        let members = g.windows.clone();
        // What is still fullscreen on the screen only needs the focus: restoring it would change its size.
        fx.restore = members.iter().copied().filter(|h| !visibly_protected(wins, *h)).collect();
        fx.focus = (focus != 0).then_some(focus);
        d.active.insert(monitor, group_id);
        self.tucked_by_us.retain(|h| !members.contains(h));
        self.plan_framing(monitor, wins, work_areas.get(&monitor).copied(), cfg, &mut fx.place);
        fx
    }

    /// Drag from strip into center stage (or `Shift + click`): merges all windows of `group_id`
    /// into the currently active stage on `monitor` so they stay bundled together!
    pub fn merge_into_active(&mut self, monitor: isize, group_id: u64, wins: &[StageWindow], cfg: &StageConfig, work_areas: &HashMap<isize, (Rect, f32)>) -> StageActions {
        let mut fx = StageActions::default();
        let revealed = self.desk_mut().desktop_revealed.remove(&monitor);
        let Some(active_id) = self.desk().and_then(|d| d.active.get(&monitor).copied()) else {
            return self.switch_to(monitor, group_id, wins, cfg, work_areas);
        };
        if active_id == group_id {
            if revealed == Some(Some(group_id)) {
                self.desk_mut().desktop_revealed.insert(monitor, Some(group_id));
                return self.switch_to(monitor, group_id, wins, cfg, work_areas);
            }
            return fx;
        }
        let Some(src_pos) = self.desk().and_then(|d| d.groups.iter().position(|g| g.id == group_id && g.monitor == monitor)) else {
            return fx;
        };
        let ts = self.tick();
        let d = self.desk_mut();
        d.parked_to_bar.remove(&group_id);
        d.parked_to_bar.remove(&active_id);
        let src = d.groups.remove(src_pos);
        let Some(dst) = d.groups.iter_mut().find(|g| g.id == active_id && g.monitor == monitor) else {
            d.groups.push(src);
            return fx;
        };
        let mut restore = if revealed.is_some() { dst.windows.clone() } else { Vec::new() };
        let focus = if src.last_active != 0 { src.last_active } else { src.windows.last().copied().unwrap_or(0) };
        for h in &src.windows {
            if !dst.windows.contains(h) {
                dst.windows.push(*h);
            }
            if !restore.contains(h) {
                restore.push(*h);
            }
        }
        if focus != 0 {
            promote_last(dst, focus);
        }
        dst.last_used = ts;
        self.tucked_by_us.retain(|h| !restore.contains(h));
        fx.restore = restore.into_iter().filter(|h| !visibly_protected(wins, *h)).collect();
        fx.focus = (focus != 0).then_some(focus);
        self.plan_framing(monitor, wins, work_areas.get(&monitor).copied(), cfg, &mut fx.place);
        fx
    }

    /// Split a single window out of a multi-window active stage back onto the side strip.
    pub fn split_window(&mut self, hwnd: isize) -> StageActions {
        let mut fx = StageActions::default();
        let Some(pos) = self.desk().and_then(|d| d.groups.iter().position(|g| g.windows.contains(&hwnd))) else {
            return fx;
        };
        if self.desk().is_none_or(|d| d.groups[pos].windows.len() <= 1) {
            return fx;
        }
        let new_id = self.alloc_id();
        let ts = self.tick();
        let d = self.desk_mut();
        let mon = d.groups[pos].monitor;
        d.groups[pos].windows.retain(|&h| h != hwnd);
        if d.groups[pos].last_active == hwnd {
            d.groups[pos].last_active = d.groups[pos].windows.last().copied().unwrap_or(0);
        }
        d.groups.push(StageGroup { id: new_id, monitor: mon, windows: vec![hwnd], last_active: hwnd, last_used: ts });
        fx.tuck.push(hwnd);
        if !self.tucked_by_us.contains(&hwnd) {
            self.tucked_by_us.push(hwnd);
        }
        fx
    }

    /// Drag ANY active window back to the Stage Manager strip:
    /// - If part of a multi-window group: splits just `hwnd` out onto the strip while siblings stay active.
    /// - If it is the sole active window on its monitor: parks it onto the strip and leaves center stage clear.
    pub fn park_window(&mut self, hwnd: isize) -> StageActions {
        let Some(pos) = self.desk().and_then(|d| d.groups.iter().position(|g| g.windows.contains(&hwnd))) else {
            return StageActions::default();
        };
        if self.desk().is_some_and(|d| d.groups[pos].windows.len() > 1) {
            return self.split_window(hwnd);
        }
        let ts = self.tick();
        let d = self.desk_mut();
        let (gid, mon) = (d.groups[pos].id, d.groups[pos].monitor);
        d.groups[pos].last_used = ts;
        if d.active.get(&mon).copied() == Some(gid) {
            d.active.remove(&mon);
        }
        if !self.tucked_by_us.contains(&hwnd) {
            self.tucked_by_us.push(hwnd);
        }
        StageActions { tuck: vec![hwnd], ..Default::default() }
    }

    /// Minimize a stage group out of the side strip priority queue and leave it quietly in the menu bar
    /// until the user opens or clicks it again.
    pub fn minimize_to_bar(&mut self, group_id: u64) -> StageActions {
        let mut fx = StageActions::default();
        let Some(g) = self.desk().and_then(|d| d.groups.iter().find(|g| g.id == group_id)).cloned() else {
            return fx;
        };
        let was_active = {
            let d = self.desk_mut();
            d.parked_to_bar.insert(group_id);
            if d.desktop_revealed.get(&g.monitor).copied() == Some(Some(group_id)) {
                d.desktop_revealed.insert(g.monitor, None);
            }
            if d.active.get(&g.monitor).copied() == Some(group_id) {
                d.active.remove(&g.monitor);
                true
            } else {
                false
            }
        };
        if was_active {
            for h in g.windows {
                fx.tuck.push(h);
                if !self.tucked_by_us.contains(&h) {
                    self.tucked_by_us.push(h);
                }
            }
        }
        fx
    }

    /// Move a stage group onto `dest_monitor` (used when dragging a card from one screen's side strip
    /// onto another monitor!).
    /// - `park_only = true`: parks the group directly onto `dest_monitor`'s side strip (updating its target placement).
    /// - `merge_into_dest = true`: merges the group into `dest_monitor`'s current active stage (when Shift is held).
    /// - Otherwise: brings the group to `dest_monitor`'s center stage, tucking `dest_monitor`'s previous stage to its strip.
    #[allow(clippy::too_many_arguments)]
    pub fn move_group_to_monitor(
        &mut self,
        group_id: u64,
        dest_monitor: isize,
        park_only: bool,
        merge_into_dest: bool,
        wins: &[StageWindow],
        cfg: &StageConfig,
        work_areas: &HashMap<isize, (Rect, f32)>,
    ) -> StageActions {
        let Some((src_mon, g_wins, g_focus)) = self.desk().and_then(|d| d.groups.iter().find(|g| g.id == group_id).map(|g| (g.monitor, g.windows.clone(), g.last_active))) else {
            return StageActions::default();
        };
        if src_mon == dest_monitor {
            return if park_only { StageActions::default() } else { self.merge_into_active(dest_monitor, group_id, wins, cfg, work_areas) };
        }

        // Compute a clean visible target rect on `dest_monitor` for each moved window BEFORE mutating `self`,
        // so `restore_silent` moves them cleanly onto the destination screen!
        let places: Vec<_> = g_wins
            .iter()
            .filter_map(|&h| {
                let (work, scale) = work_areas.get(&dest_monitor).copied()?;
                let w = wins.iter().find(|x| x.hwnd == h);
                if w.is_some_and(|x| x.fullscreen || x.is_game) {
                    return None;
                }
                let geom = self.remembered_geometry(h);
                let cur_r = geom.map(|g| g.rect).or_else(|| w.map(|x| x.rect)).unwrap_or_default();
                let insets = geom.map_or((7, 0, 7, 7), |g| g.insets);
                let was_max = geom.is_some_and(|g| g.maximized) || w.is_some_and(|x| x.maximized);
                let resizable = w.is_none_or(|x| x.resizable);
                let sw = strip_width(work.w, work.h, scale);
                let dst_r = if resizable { compute_stage_rect(work, cfg.side_on(dest_monitor), sw, scale, cur_r, true, true, true, cfg.nudge_clear) } else { None }.unwrap_or_else(|| {
                    let pad = (18.0 * scale.max(1.0)).round();
                    let strip_band = sw + (20.0 * scale.max(1.0)).round();
                    let avail_w = (work.w - strip_band - pad).max(240.0);
                    let avail_h = (work.h - pad * 2.0).max(180.0);
                    let target_w = if cur_r.w > 80.0 { cur_r.w.min(avail_w) } else { (avail_w * 0.80).round() };
                    let target_h = if cur_r.h > 80.0 { cur_r.h.min(avail_h) } else { (avail_h * 0.80).round() };
                    let stage_x = match cfg.side_on(dest_monitor) {
                        StageSide::Left => work.x + strip_band,
                        StageSide::Right => work.x + pad,
                    };
                    let cx = (stage_x + (avail_w - target_w) * 0.5).clamp(work.x, (work.right() - target_w).max(work.x)).round();
                    let cy = (work.y + pad + (avail_h - target_h) * 0.5).clamp(work.y, (work.bottom() - target_h).max(work.y)).round();
                    rect(cx, cy, target_w.round(), target_h.round())
                });
                Some((h, dst_r, insets, was_max))
            })
            .collect();

        let ts = self.tick();
        {
            let d = self.desk_mut();
            d.parked_to_bar.remove(&group_id);
            if d.active.get(&src_mon).copied() == Some(group_id) {
                d.active.remove(&src_mon);
            }
            if d.desktop_revealed.get(&src_mon).copied() == Some(Some(group_id)) {
                d.desktop_revealed.insert(src_mon, None);
            }
            if let Some(g) = d.groups.iter_mut().find(|g| g.id == group_id) {
                g.monitor = dest_monitor;
                g.last_used = ts;
            }
        }

        // Update remembered geometry & mark framed for the destination screen (preserving maximized flag when parked).
        for &(h, dst_r, insets, was_max) in &places {
            self.remember_geometry(h, dst_r, insets, park_only && was_max);
        }
        for &h in &g_wins {
            self.session_framed.insert(h);
        }

        if park_only {
            let mut fx = StageActions::default();
            for (h, dst_r, _, _) in places {
                let is_min = wins.iter().find(|w| w.hwnd == h).is_none_or(|w| w.minimized);
                if is_min {
                    fx.rehome.push((h, dst_r));
                } else if wins.iter().any(|w| w.hwnd == h && !w.fullscreen && !w.is_game) {
                    fx.rehome.push((h, dst_r));
                    fx.tuck.push(h);
                    if !self.tucked_by_us.contains(&h) {
                        self.tucked_by_us.push(h);
                    }
                }
            }
            return fx;
        }

        let mut fx = if merge_into_dest && self.active_group_id(dest_monitor).is_some() {
            self.merge_into_active(dest_monitor, group_id, wins, cfg, work_areas)
        } else {
            self.switch_to_inner(dest_monitor, group_id, (g_focus != 0).then_some(g_focus), false, wins, cfg, work_areas)
        };
        // Ensure every moved window lands explicitly on `dest_monitor`!
        for (h, dst_r, _, _) in places {
            if let Some(slot) = fx.place.iter_mut().find(|(ph, _)| *ph == h) {
                slot.1 = dst_r;
            } else {
                fx.place.push((h, dst_r));
            }
        }
        fx
    }

    /// Click empty desktop wallpaper: tuck the active stage sideways AND hide the side strip to reveal
    /// desktop icons, or restore both on the next click on free desktop space.
    pub fn toggle_desktop_reveal(&mut self, monitor: isize) -> StageActions {
        let mut fx = StageActions::default();
        if let Some(prev_opt) = self.desk_mut().desktop_revealed.remove(&monitor) {
            if let Some(prev_gid) = prev_opt {
                if let Some(g) = self.desk().and_then(|d| d.groups.iter().find(|g| g.id == prev_gid && g.monitor == monitor)).cloned() {
                    fx.restore = g.windows.clone();
                    fx.focus = (g.last_active != 0).then_some(g.last_active).or_else(|| g.windows.first().copied());
                    self.tucked_by_us.retain(|h| !fx.restore.contains(h));
                    self.desk_mut().active.insert(monitor, prev_gid);
                    self.desk_mut().parked_to_bar.remove(&prev_gid);
                }
            }
            return fx;
        }
        if let Some(active_id) = self.desk().and_then(|d| d.active.get(&monitor).copied()) {
            if let Some(g) = self.desk().and_then(|d| d.groups.iter().find(|g| g.id == active_id && g.monitor == monitor)).cloned() {
                for h in g.windows {
                    fx.tuck.push(h);
                    if !self.tucked_by_us.contains(&h) {
                        self.tucked_by_us.push(h);
                    }
                }
                self.desk_mut().desktop_revealed.insert(monitor, Some(active_id));
                return fx;
            }
        }
        // Even if no active window is currently open on this monitor, clicking empty desktop still slides
        // the side strip out of the way so files underneath the strip are freely clickable!
        if !self.strip_groups(monitor).is_empty() {
            self.desk_mut().desktop_revealed.insert(monitor, None);
        }
        fx
    }

    /// Turn Stage Manager OFF across **ALL** virtual desktops at once:
    /// - Returns every tucked window and every saved original window placement across all desktops to restore cleanly.
    /// - **Remembers every desktop's stages, multi-app bundles, and active group IDs** so turning Stage Manager
    ///   back ON restores every desktop's exact setup!
    /// - Always clears `session_framed`; when `!remember_sizes`, also clears per-window StageFlow size memory so
    ///   turning StageFlow back ON resets resizable windows neatly to their small floating size.
    pub fn disengage(&mut self, remember_sizes: bool) -> (Vec<isize>, Vec<(isize, SavedPlacement)>) {
        let tucked = std::mem::take(&mut self.tucked_by_us);
        let saved: Vec<(isize, SavedPlacement)> = self.saved_rects.drain().collect();
        for d in self.desktops.values_mut() {
            d.engaged = false;
            d.desktop_revealed.clear();
            d.parked_to_bar.clear();
        }
        self.session_framed.clear();
        if !remember_sizes {
            self.hwnd_stage_memory.clear();
        }
        self.user_positioned.clear();
        self.unmanaged.clear();
        (tucked, saved)
    }

    /// Rebuild `DesktopStageState` on the current virtual desktop from a saved `SpaceStage` snapshot,
    /// seeding pre-tuck geometries and `session_framed`, resolving monitor collisions, and returning
    /// the exact `StageActions` needed to present center stages and tuck strip/unrelated windows.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_workspace_stage(
        &mut self,
        stage: &crate::spaces::SpaceStage,
        resolved: &[Option<isize>],
        target_geoms: &[Option<WindowGeometry>],
        wins: &[StageWindow],
        cfg: &StageConfig,
        work_areas: &HashMap<isize, (Rect, f32)>,
        hide_others: bool,
    ) -> StageActions {
        let live_map: HashMap<isize, &StageWindow> = wins.iter().map(|w| (w.hwnd, w)).collect();

        // Collect all valid resolved HWNDs claimed by the saved workspace groups and seed pre-tuck geometries.
        let mut claimed = HashSet::new();
        let mut geom_by_hwnd: HashMap<isize, WindowGeometry> = HashMap::new();
        for sg in &stage.groups {
            for &idx in &sg.windows {
                let Some(h) = resolved.get(idx).copied().flatten().filter(|&h| h != 0) else { continue };
                if self.unmanaged.contains(&h) || live_map.get(&h).is_some_and(|w| self.is_excluded(w, &cfg.excluded)) {
                    continue;
                }
                if claimed.insert(h) {
                    if let Some(geom) = target_geoms.get(idx).copied().flatten() {
                        self.remember_geometry(h, geom.rect, geom.insets, geom.maximized);
                        geom_by_hwnd.insert(h, geom);
                    }
                    self.session_framed.insert(h);
                }
            }
        }

        // Remove claimed windows from any other virtual desktop and reset the current desktop's stage state.
        let cur = self.current_desktop;
        for (&did, d) in &mut self.desktops {
            if did == cur {
                continue;
            }
            for g in &mut d.groups {
                g.windows.retain(|h| !claimed.contains(h));
                if !g.windows.contains(&g.last_active) {
                    g.last_active = g.windows.last().copied().unwrap_or(0);
                }
            }
            d.groups.retain(|g| !g.windows.is_empty());
            d.active.retain(|&mon, &mut gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon));
            d.desktop_revealed.retain(|&mon, opt| opt.is_none_or(|gid| d.groups.iter().any(|g| g.id == gid && g.monitor == mon)));
            d.parked_to_bar.retain(|gid| d.groups.iter().any(|g| g.id == *gid));
        }
        {
            let d = self.desk_mut();
            d.groups.clear();
            d.active.clear();
            d.desktop_revealed.clear();
            d.parked_to_bar.clear();
            d.engaged = true;
        }

        // Register unrelated already-open windows on `current_desktop` FIRST so workspace strip groups
        // naturally rank ahead of unrelated windows in `last_used` ordering.
        for w in wins.iter().rev() {
            if claimed.contains(&w.hwnd) || self.is_excluded(w, &cfg.excluded) {
                continue;
            }
            let same_app_idx = if cfg.grouping == StageGrouping::ByApp && !w.app_id.is_empty() {
                self.desk().and_then(|d| d.groups.iter().position(|g| g.monitor == w.monitor && g.windows.iter().any(|h| live_map.get(h).is_some_and(|lw| lw.app_id.eq_ignore_ascii_case(&w.app_id)))))
            } else {
                None
            };
            if let Some(idx) = same_app_idx {
                let ts = self.tick();
                let g = &mut self.desk_mut().groups[idx];
                g.windows.push(w.hwnd);
                if !w.minimized {
                    g.last_active = w.hwnd;
                    g.last_used = ts;
                }
            } else {
                let gid = self.alloc_id();
                let ts = self.tick();
                let d = self.desk_mut();
                d.groups.push(StageGroup { id: gid, monitor: w.monitor, windows: vec![w.hwnd], last_active: w.hwnd, last_used: ts });
                if hide_others {
                    d.parked_to_bar.insert(gid);
                }
            }
        }

        // Preserve exact relative `last_used` strip ordering using monotonic ranks above unrelated windows.
        let mut ranks: Vec<u64> = stage.groups.iter().map(|g| g.last_used).collect();
        ranks.sort_unstable();
        ranks.dedup();
        let base_clock = self.clock;
        self.clock = base_clock.saturating_add(ranks.len() as u64 + 1);
        let rank_ts = |raw: u64| -> u64 { base_clock + 1 + ranks.binary_search(&raw).unwrap_or(0) as u64 };

        let pick_monitor = |group_wins: &[isize], last_active: isize| -> isize {
            if let Some(w) = live_map.get(&last_active) {
                return w.monitor;
            }
            if let Some(w) = group_wins.iter().find_map(|h| live_map.get(h)) {
                return w.monitor;
            }
            let sample_rect = geom_by_hwnd.get(&last_active).or_else(|| group_wins.iter().find_map(|h| geom_by_hwnd.get(h))).map(|g| g.rect);
            if let Some(r) = sample_rect {
                let (cx, cy) = (r.cx(), r.cy());
                if let Some((&mon, _)) = work_areas.iter().find(|(_, (work, _))| work.contains(cx, cy)) {
                    return mon;
                }
            }
            work_areas.keys().min().copied().unwrap_or(1)
        };

        let mut seen_hwnds = HashSet::new();
        let mut active_candidates: HashMap<isize, (u64, u64)> = HashMap::new();
        for sg in &stage.groups {
            let mut win_vec = Vec::new();
            for &idx in &sg.windows {
                let Some(h) = resolved.get(idx).copied().flatten().filter(|&h| h != 0) else { continue };
                if claimed.contains(&h) && seen_hwnds.insert(h) {
                    win_vec.push(h);
                }
            }
            if win_vec.is_empty() {
                continue;
            }
            let active_w = sg.active_window.and_then(|idx| resolved.get(idx).copied().flatten()).filter(|h| win_vec.contains(h));
            let last_active = active_w.or_else(|| win_vec.last().copied()).unwrap_or(0);
            let mon = pick_monitor(&win_vec, last_active);
            let gid = self.alloc_id();
            let lu = rank_ts(sg.last_used);
            let mut group = StageGroup { id: gid, monitor: mon, windows: win_vec, last_active, last_used: lu };
            if last_active != 0 {
                promote_last(&mut group, last_active);
            }
            let d = self.desk_mut();
            d.groups.push(group);
            if sg.parked_to_bar {
                d.parked_to_bar.insert(gid);
            } else if sg.active {
                let replace = active_candidates.get(&mon).is_none_or(|&(_, prev_lu)| lu > prev_lu);
                if replace {
                    active_candidates.insert(mon, (gid, lu));
                }
            }
        }
        {
            let d = self.desk_mut();
            for (mon, (gid, _)) in active_candidates {
                d.active.insert(mon, gid);
            }
        }

        // Ensure no monitor with managed or unrelated groups is left with an empty center stage
        // (e.g. if `stage.groups` was empty or all saved active windows on `mon` failed to match).
        let mons: Vec<isize> = {
            let mut seen_m = HashSet::new();
            self.desk().map(|d| d.groups.iter().map(|g| g.monitor).filter(|m| seen_m.insert(*m)).collect()).unwrap_or_default()
        };
        // What the user minimized stays that way. Better no stage on a screen than one nobody asked for.
        let open: HashSet<isize> = wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).chain(claimed.iter().copied()).chain(self.tucked_by_us.iter().copied()).collect();
        for mon in mons {
            let d = self.desk_mut();
            if d.active.contains_key(&mon) {
                continue;
            }
            let fallback_gid = d
                .groups
                .iter()
                .filter(|g| g.monitor == mon && !d.parked_to_bar.contains(&g.id) && g.windows.iter().any(|h| open.contains(h)))
                .max_by_key(|g| (g.last_used, g.id))
                .or_else(|| d.groups.iter().filter(|g| g.monitor == mon && g.windows.iter().any(|h| open.contains(h))).max_by_key(|g| (g.last_used, g.id)))
                .map(|g| g.id);
            if let Some(gid) = fallback_gid {
                d.parked_to_bar.remove(&gid);
                d.active.insert(mon, gid);
            }
        }

        // Build StageActions: decide tuck by `d.active.get(&mon) != Some(&gid)` so displaced groups
        // (e.g. after monitor unplug) and parked/unrelated windows are cleanly tucked and tracked.
        let mut fx = StageActions::default();
        let snapshot_groups: Vec<StageGroup> = self.desk().map(|d| d.groups.clone()).unwrap_or_default();
        let active_map: HashMap<isize, u64> = self.desk().map(|d| d.active.clone()).unwrap_or_default();
        let mut best_focus: Option<(u64, isize)> = None;

        for g in &snapshot_groups {
            let is_active = active_map.get(&g.monitor).copied() == Some(g.id);
            if is_active {
                self.tucked_by_us.retain(|h| !g.windows.contains(h));
                if g.last_active != 0 && best_focus.is_none_or(|(lu, _)| g.last_used > lu) {
                    best_focus = Some((g.last_used, g.last_active));
                }
                for &h in &g.windows {
                    let live = live_map.get(&h);
                    if live.is_some_and(|w| w.fullscreen || w.is_game) {
                        continue;
                    }
                    if live.is_some_and(|w| w.minimized) {
                        fx.restore.push(h);
                    }
                    if let Some(geom) = geom_by_hwnd.get(&h) {
                        if !geom.maximized {
                            let needs_place = live.is_none_or(|w| {
                                w.minimized
                                    || w.maximized
                                    || (w.rect.x - geom.rect.x).abs() > 2.0
                                    || (w.rect.y - geom.rect.y).abs() > 2.0
                                    || (w.rect.w - geom.rect.w).abs() > 2.0
                                    || (w.rect.h - geom.rect.h).abs() > 2.0
                            });
                            if needs_place {
                                fx.place.push((h, geom.rect));
                            }
                        }
                    }
                }
            } else {
                for &h in &g.windows {
                    let live = live_map.get(&h);
                    if live.is_some_and(|w| w.fullscreen || w.is_game) {
                        continue;
                    }
                    if live.is_none_or(|w| !w.minimized) {
                        fx.tuck.push(h);
                        if !self.tucked_by_us.contains(&h) {
                            self.tucked_by_us.push(h);
                        }
                    }
                }
            }
        }
        fx.focus = best_focus.map(|(_, h)| h).filter(|&h| h != 0);
        fx
    }
}

/// Pure check: should the Stage Strip step aside on a monitor because Smoove's bar has a popup,
/// hover preview (`What::Windows`), flyout, or non-Stage-Manager right-click menu open there?
pub fn strip_yields_for_ui(panel_on_monitor: bool, non_stage_menu_on_monitor: bool, tray_menu_on_monitor: bool) -> bool {
    panel_on_monitor || non_stage_menu_on_monitor || tray_menu_on_monitor
}

/// A game or fullscreen window is never tucked, framed, moved or minimized.
pub fn is_protected(w: &StageWindow) -> bool {
    w.fullscreen || w.is_game
}

/// Is this window on the screen as a game or fullscreen app?
fn visibly_protected(wins: &[StageWindow], h: isize) -> bool {
    wins.iter().any(|w| w.hwnd == h && !w.minimized && is_protected(w))
}

/// Unified fullscreen & game respect gate for a monitor's Stage Strip:
/// hides the strip and disables edge-reveal on any monitor hosting an exclusive/borderless game
/// OR any fullscreen app/video, as well as whenever Smoove's bar UI is open there.
pub fn strip_blocked_on_monitor(global_game: bool, mon_played: bool, mon_covered: bool, yielded_for_bar_ui: bool) -> bool {
    global_game || mon_played || mon_covered || yielded_for_bar_ui
}

/// Compute exact back-to-front layer rectangles for a single or stacked StageFlow card
/// (clamped to `1..=3` visible layers when `layers > 0`, matching `StageStripScene`).
pub fn stacked_layer_rects(base: Rect, layers: usize, scale: f32) -> Vec<Rect> {
    if layers == 0 {
        return Vec::new();
    }
    let n = layers.clamp(1, 3);
    if n == 1 {
        return vec![base];
    }
    let s = scale.max(1.0);
    let fan_x = 20.0 * s;
    let fan_y = 14.0 * s;
    let w_each = (base.w - fan_x * ((n - 1) as f32)).max(64.0);
    let h_each = (base.h - fan_y * ((n - 1) as f32)).max(48.0);
    (0..n).map(|li| rect(base.x + (li as f32) * fan_x, base.y + ((n - 1 - li) as f32) * fan_y, w_each, h_each)).collect()
}

/// True when two screen-space rectangles overlap by more than `tol` pixels.
pub fn rects_overlap(a: Rect, b: Rect, tol: f32) -> bool {
    a.w > 0.0 && a.h > 0.0 && b.w > 0.0 && b.h > 0.0 && a.x < b.right() - tol && a.right() > b.x + tol && a.y < b.bottom() - tol && a.bottom() > b.y + tol
}

/// Per-window higher-Z occlusion check for frozen snapshot capture (`BitBlt`).
/// `wins_front_to_back` lists visible, non-minimized, non-own desktop windows in front-to-back Z-order.
/// Returns `true` when `hwnd` appears in `wins_front_to_back` and no higher-Z window,
/// visible Stage Strip band (`strip_visible_band`), or always-on-top overlay overlaps `vis_r`.
pub fn is_window_unobstructed_for_snapshot(hwnd: isize, vis_r: Rect, wins_front_to_back: &[(isize, Rect)], strip_visible_band: Option<Rect>, topmost_rects: &[(isize, Rect)]) -> bool {
    if vis_r.w < 40.0 || vis_r.h < 40.0 {
        return false;
    }
    if strip_visible_band.is_some_and(|b| rects_overlap(vis_r, b, 2.0)) {
        return false;
    }
    if topmost_rects.iter().any(|&(th, br)| th != hwnd && rects_overlap(vis_r, br, 2.0)) {
        return false;
    }
    for &(wh, br) in wins_front_to_back {
        if wh == hwnd {
            return true;
        }
        if rects_overlap(vis_r, br, 2.0) {
            return false;
        }
    }
    false
}

/// Compute `(sibling, above)` pairs (walking front-to-back starting behind `focus`)
/// so non-activating `stack_behind(sibling, above)` keeps multi-window / split-screen
/// siblings stacked together immediately behind `focus`.
pub fn stack_behind_pairs(hwnds_back_to_front: &[isize], focus: isize) -> Vec<(isize, isize)> {
    if focus == 0 || hwnds_back_to_front.len() <= 1 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(hwnds_back_to_front.len().saturating_sub(1));
    let mut above = focus;
    for &h in hwnds_back_to_front.iter().rev() {
        if h == 0 || h == focus || out.iter().any(|&(s, _)| s == h) {
            continue;
        }
        out.push((h, above));
        above = h;
    }
    out
}

/// Pure auto-hide check: should the Stage Strip step aside because an active window covers its edge?
pub fn strip_occluded(hide: StageHide, side: StageSide, mon_rect: Rect, strip_w: f32, active_rects: &[Rect]) -> bool {
    match hide {
        StageHide::Always => false,
        StageHide::EdgeOnly => true,
        StageHide::Auto => {
            let edge_band = match side {
                StageSide::Left => (mon_rect.x, mon_rect.x + strip_w),
                StageSide::Right => (mon_rect.right() - strip_w, mon_rect.right()),
            };
            active_rects.iter().any(|r| r.w > 10.0 && r.h > 10.0 && r.x < edge_band.1 - 8.0 && r.right() > edge_band.0 + 8.0)
        }
    }
}

/// True when `side` of `mon` borders another monitor (a shared multi-monitor seam with no physical screen stop).
pub fn edge_is_shared_seam(mon: Rect, all_mons: &[Rect], side: StageSide) -> bool {
    const TOL: f32 = 8.0;
    all_mons.iter().any(|other| {
        if (*other == mon) || other.w <= 0.0 || other.h <= 0.0 {
            return false;
        }
        let y_overlap = other.y < mon.bottom() - 4.0 && other.bottom() > mon.y + 4.0;
        if !y_overlap {
            return false;
        }
        match side {
            StageSide::Left => (other.right() - mon.x).abs() <= TOL,
            StageSide::Right => (other.x - mon.right()).abs() <= TOL,
        }
    })
}

/// Outcome of testing whether the cursor `(cx, cy)` is asking to reveal an occluded Stage Strip on `mon`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeTrigger {
    /// Cursor is not in the edge/corner trigger zone.
    None,
    /// Reveal immediately (outer screen bezel, or sticky top/bottom corner pocket on any monitor).
    Instant,
    /// Cursor is resting inside a wider shared multi-monitor seam band: reveal after a short dwell (`~85 ms`)
    /// so casual fast monitor-crossing never pops the strip accidentally, while pausing at the seam reveals cleanly!
    Dwell,
}

/// Pure multi-monitor edge & corner detector for revealing an occluded Stage Strip:
/// - **Outer bezel (hard wall):** `10 px` edge band + `28 × 28 px` top/bottom corner pockets -> `Instant`.
/// - **Shared monitor seam (between two screens):** `36 × 36 px` sticky corner pockets -> `Instant`,
///   and a wider `18 px` edge band along the seam -> `Dwell` (so moving across screens fast doesn't misfire,
///   while pausing along the seam or hitting either corner reveals effortlessly!).
pub fn edge_trigger_hit(mon: Rect, all_mons: &[Rect], side: StageSide, scale: f32, (cx, cy): (f32, f32)) -> EdgeTrigger {
    if cx < mon.x || cx >= mon.right() || cy < mon.y || cy >= mon.bottom() {
        return EdgeTrigger::None;
    }
    let s = scale.max(1.0);
    let dist_x = match side {
        StageSide::Left => cx - mon.x,
        StageSide::Right => mon.right() - cx,
    };
    let dist_top = cy - mon.y;
    let dist_bot = mon.bottom() - cy;
    let shared = edge_is_shared_seam(mon, all_mons, side);

    if shared {
        let corner = 36.0 * s;
        if dist_x <= corner && (dist_top <= corner || dist_bot <= corner) {
            return EdgeTrigger::Instant;
        }
        if dist_x <= 18.0 * s {
            return EdgeTrigger::Dwell;
        }
        EdgeTrigger::None
    } else {
        let corner = 28.0 * s;
        if dist_x <= corner && (dist_top <= corner || dist_bot <= corner) {
            return EdgeTrigger::Instant;
        }
        if dist_x <= (10.0 * s).max(8.0) {
            return EdgeTrigger::Instant;
        }
        EdgeTrigger::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    fn win(hwnd: isize, app: &str, monitor: isize, minimized: bool) -> StageWindow {
        StageWindow { hwnd, app_id: app.into(), monitor, minimized, maximized: false, fullscreen: false, is_game: false, resizable: true, rect: rect(300.0, 100.0, 1000.0, 700.0) }
    }

    fn cfg() -> StageConfig {
        StageConfig { enabled: true, ..Default::default() }
    }

    #[test]
    fn drag_or_shift_click_merges_two_apps_and_keeps_them_bundled_on_switch() {
        let mut sm = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins = vec![win(1, "vscode", 1, false), win(2, "brave", 1, false), win(3, "discord", 1, false)];
        let fx = sm.engage(&wins, 1, &c, &work);
        assert_eq!(fx.tuck, vec![3, 2]);
        assert_eq!(sm.strip_groups(1).len(), 2);

        let brave_gid = sm.strip_groups(1).iter().find(|g| g.windows.contains(&2)).unwrap().id;
        let mfx = sm.merge_into_active(1, brave_gid, &wins, &c, &work);
        assert_eq!(mfx.restore, vec![2]);
        assert_eq!(mfx.focus, Some(2));
        assert!(mfx.tuck.is_empty());
        assert_eq!(sm.active_group(1).unwrap().windows, vec![1, 2]);
        assert_eq!(sm.strip_groups(1).len(), 1);

        let disc_gid = sm.strip_groups(1)[0].id;
        let sfx = sm.switch_to(1, disc_gid, &wins, &c, &work);
        assert_eq!(sfx.tuck, vec![1, 2]);
        assert_eq!(sfx.restore, vec![3]);
        assert_eq!(sfx.focus, Some(3));

        let bundle_gid = sm.strip_groups(1)[0].id;
        let bfx = sm.switch_to(1, bundle_gid, &wins, &c, &work);
        assert_eq!(bfx.tuck, vec![3]);
        assert_eq!(bfx.restore, vec![1, 2]);
        assert_eq!(bfx.focus, Some(2));
    }

    #[test]
    fn proportional_card_layout_preserves_aspect_and_eye_line_fan() {
        // Landscape 1920x1080 @ 1.0x
        let items = vec![(1, 16.0 / 9.0), (2, 1.0), (3, 16.0 / 10.0), (4, 0.8), (5, 16.0 / 9.0)];
        let cards = layout_strip_cards(1920.0, 1080.0, 1.0, StageSide::Left, &items, Some(3), false);
        assert_eq!(cards.len(), 5);
        // Strip is significantly wider than v1's 188px.
        assert!(cards[0].rect.w >= 200.0);
        // Square/tall window (2 & 4) gets a taller card than wide 16:9 window (1).
        assert!(cards[1].rect.h > cards[0].rect.h);
        // Clean macOS-style uniform alignment: zero X-pitch on all cards, identical Y-tilt on non-hovered cards!
        assert!(cards.iter().all(|c| c.tilt_x_deg == 0.0));
        assert!((cards[0].tilt_y_deg - 18.0).abs() < 0.01 && (cards[4].tilt_y_deg - 18.0).abs() < 0.01);
        assert!((cards[0].rect.x - cards[4].rect.x).abs() < 0.01);
        // Hovered card (3) straightens and lifts forward.
        assert!(cards[2].tilt_y_deg.abs() < cards[0].tilt_y_deg.abs());
        assert!(cards[2].scale > 1.05);
        // Cards never overlap or leave the monitor.
        for w in cards.windows(2) {
            assert!(w[0].rect.bottom() < w[1].rect.y);
        }
        assert!(cards[0].rect.y >= 0.0 && cards[4].rect.bottom() <= 1080.0);

        // Portrait 1080x1920 second monitor stays compact and inside bounds.
        let pcards = layout_strip_cards(1080.0, 1920.0, 1.0, StageSide::Right, &items, None, false);
        assert!(pcards[0].rect.right() <= 1080.0 && pcards[0].tilt_y_deg < 0.0);
    }

    #[test]
    fn fullscreen_and_game_windows_are_protected_while_maximized_desktop_windows_fit() {
        let mut sm = StageManager::new();
        let c = cfg();
        let mut work = HashMap::new();
        work.insert(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0));
        work.insert(2, (rect(1920.0, 0.0, 1080.0, 1920.0), 1.0));

        // Monitor 1 has a borderless fullscreen game; Monitor 2 has normal desktop apps.
        let mut game_win = win(10, "rocketleague", 1, false);
        game_win.fullscreen = true;
        game_win.is_game = true;
        game_win.rect = rect(0.0, 0.0, 1920.0, 1080.0);
        let mut max_win = win(1, "vscode", 2, false);
        max_win.maximized = true;
        max_win.rect = rect(1920.0, 0.0, 1080.0, 1880.0);
        let side_win = win(2, "discord", 2, false);

        let fx = sm.engage(&[game_win.clone(), max_win.clone(), side_win.clone()], 1, &c, &work);
        // Monitor 1 game is NEVER tucked or placed; Monitor 2 desktop apps work normally!
        assert!(!fx.tuck.contains(&10));
        assert!(!fx.place.iter().any(|(h, _)| *h == 10));
        assert_eq!(fx.tuck, vec![2]);
        assert_eq!(fx.place.len(), 1);
        assert_eq!(fx.place[0].0, 1);

        // Even an unrecognized non-game fullscreen window on Monitor 1 is NEVER force-tucked!
        let mut sm2 = StageManager::new();
        let mut fs_video = win(20, "vlc", 1, false);
        fs_video.fullscreen = true;
        let fx2 = sm2.engage(&[fs_video], 20, &c, &work);
        assert!(fx2.tuck.is_empty());

        // Fullscreen/game blocking helper blocks any monitor in played OR covered OR global game.
        assert!(strip_blocked_on_monitor(true, false, false, false));
        assert!(strip_blocked_on_monitor(false, true, false, false));
        assert!(strip_blocked_on_monitor(false, false, true, false));
        assert!(strip_blocked_on_monitor(false, false, false, true));
        assert!(!strip_blocked_on_monitor(false, false, false, false));

        // Disengaging restores tucked windows AND original maximized placement while REMEMBERING groups!
        let (tucked, saved) = sm.disengage(false);
        assert_eq!(tucked, vec![2]);
        // The one on the strip got its size as well, so its old one comes back too.
        assert_eq!(saved.len(), 2);
        assert!(saved.iter().find(|s| s.0 == 1).unwrap().1.maximized);
    }

    fn game(hwnd: isize, monitor: isize) -> StageWindow {
        StageWindow { fullscreen: true, is_game: true, rect: rect(0.0, 0.0, 1920.0, 1080.0), ..win(hwnd, "game", monitor, false) }
    }

    fn touches(fx: &StageActions, h: isize) -> bool {
        fx.tuck.contains(&h) || fx.restore.contains(&h) || fx.focus == Some(h) || fx.place.iter().any(|(x, _)| *x == h) || fx.rehome.iter().any(|(x, _)| *x == h)
    }

    #[test]
    fn a_game_in_the_background_does_not_stop_switching() {
        let c = cfg();
        let mut work = HashMap::new();
        work.insert(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0));
        let mut sm = StageManager::new();
        let g = game(10, 1);
        // The game is being played: nothing on its screen moves.
        let fx = sm.engage(&[g.clone(), win(1, "code", 1, false), win(2, "brave", 1, false)], 10, &c, &work);
        assert!(fx.is_empty());
        // The other window gets the focus over the game: it takes the stage, the old one goes to the strip.
        let fx = sm.on_focus(2, &[win(2, "brave", 1, false), g.clone(), win(1, "code", 1, false)], &c, &work);
        assert_eq!(fx.tuck, vec![1]);
        assert!(!touches(&fx, 10));
        assert!(sm.active_group(1).unwrap().windows.contains(&2));
        // Back by its card.
        let gid = sm.strip_groups(1)[0].id;
        let fx = sm.switch_to(1, gid, &[win(2, "brave", 1, false), g.clone(), win(1, "code", 1, true)], &c, &work);
        assert_eq!((fx.tuck.clone(), fx.restore.clone(), fx.focus), (vec![2], vec![1], Some(1)));
        assert!(!touches(&fx, 10));
        // The focus on the game itself changes nothing.
        assert!(sm.on_focus(10, &[g, win(1, "code", 1, false), win(2, "brave", 1, true)], &c, &work).is_empty());
        assert!(sm.active_group(1).unwrap().windows.contains(&1));
    }

    #[test]
    fn engaging_arranges_in_front_of_a_game_even_one_that_is_always_on_top() {
        let c = cfg();
        let work = HashMap::new();
        for wins in [vec![win(1, "code", 1, false), game(10, 1), win(2, "brave", 1, false)], vec![game(10, 1), win(1, "code", 1, false), win(2, "brave", 1, false)]] {
            let fx = StageManager::new().engage(&wins, 1, &c, &work);
            assert_eq!(fx.tuck, vec![2]);
            assert!(!touches(&fx, 10));
        }
    }

    #[test]
    fn a_switch_that_is_cut_off_over_a_game_leaves_every_window_on_the_strip() {
        let c = cfg();
        let work = HashMap::new();
        let mut sm = StageManager::new();
        sm.engage(&[win(1, "code", 1, false), win(2, "brave", 1, false), game(10, 1)], 1, &c, &work);
        let gid = sm.strip_groups(1)[0].id;
        let now = [win(1, "code", 1, false), game(10, 1), win(2, "brave", 1, true)];
        let fx = sm.switch_to(1, gid, &now, &c, &work);
        sm.revert_aborted_restore(1, &fx.restore, fx.tuck.last().copied());
        sm.sync_windows(&[game(10, 1), win(1, "code", 1, true), win(2, "brave", 1, true)], &c.excluded, c.grouping);
        let mut on_strip: Vec<isize> = sm.strip_groups(1).iter().flat_map(|g| g.windows.clone()).collect();
        on_strip.sort_unstable();
        assert_eq!(on_strip, vec![1, 2]);
    }

    #[test]
    fn a_fullscreen_video_is_brought_forward_without_being_resized() {
        let c = cfg();
        let work = HashMap::new();
        let mut sm = StageManager::new();
        let video = StageWindow { fullscreen: true, ..win(3, "vlc", 1, false) };
        sm.engage(&[win(1, "code", 1, false), video.clone()], 1, &c, &work);
        let gid = sm.strip_groups(1)[0].id;
        let now = [win(1, "code", 1, false), video];
        // Also when it joins the stage.
        let mut merged = StageManager::new();
        merged.engage(&now, 1, &c, &work);
        let card = merged.strip_groups(1)[0].id;
        let fx = merged.merge_into_active(1, card, &now, &c, &work);
        assert_eq!((fx.restore, fx.focus), (vec![], Some(3)));
        assert!(fx.place.iter().all(|(h, _)| *h != 3));

        let fx = sm.switch_to(1, gid, &now, &c, &work);
        assert_eq!((fx.tuck, fx.restore, fx.focus), (vec![1], vec![], Some(3)));
        assert!(fx.place.is_empty());
    }

    #[test]
    fn per_virtual_desktop_stages_and_global_toggle_remember_everything() {
        let mut sm = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let d1: DesktopId = [1; 16];
        let d2: DesktopId = [2; 16];
        let d3: DesktopId = [3; 16];

        let w_d1 = vec![win(101, "brave", 1, false), win(102, "vscode", 1, false), win(103, "terminal", 1, false)];
        let w_d2 = vec![win(201, "spotify", 1, false), win(202, "discord", 1, false), win(203, "figma", 1, false)];
        let w_d3 = vec![win(301, "notes", 1, false), win(302, "mail", 1, false)];

        // Desktop 1: merge Brave + VSCode into a 2-app stage, leave Terminal on strip.
        let _ = sm.set_desktop(d1, &w_d1, 101, &c, &work, true);
        let vs_gid = sm.strip_groups(1).iter().find(|g| g.windows.contains(&102)).unwrap().id;
        let _ = sm.merge_into_active(1, vs_gid, &w_d1, &c, &work);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![101, 102]);

        // Switch to Desktop 2 -> Desktop 1's 2-app bundle stays untouched; Desktop 2 builds its own stages!
        let fx2 = sm.set_desktop(d2, &w_d2, 201, &c, &work, true);
        assert_eq!(fx2.tuck.len(), 2);
        let disc_gid = sm.strip_groups(1).iter().find(|g| g.windows.contains(&202)).unwrap().id;
        let _ = sm.merge_into_active(1, disc_gid, &w_d2, &c, &work);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![201, 202]);

        // Switch to Desktop 3 -> Desktop 3 has its own independent stage!
        let fx3 = sm.set_desktop(d3, &w_d3, 301, &c, &work, true);
        assert_eq!(fx3.tuck, vec![302]);

        // Switch back to Desktop 1 -> exact 2-app bundle [101, 102] is STILL remembered!
        let _ = sm.set_desktop(d1, &w_d1, 101, &c, &work, true);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![101, 102]);
        assert_eq!(sm.strip_groups(1).len(), 1);

        // Global OFF -> restores tucked windows across ALL 3 desktops at once AND remembers all bundles!
        let (restored, _) = sm.disengage(false);
        assert!(restored.contains(&103) && restored.contains(&203) && restored.contains(&302));

        // Global ON -> Desktop 1 STILL remembers [101, 102] bundle (focused 101 promoted last), and Desktop 2 STILL remembers [201, 202]!
        let re1 = sm.engage(&w_d1, 101, &c, &work);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![102, 101]);
        assert_eq!(re1.tuck, vec![103]);

        let re2 = sm.set_desktop(d2, &w_d2, 201, &c, &work, true);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![202, 201]);
        assert_eq!(re2.tuck, vec![203]);
    }

    #[test]
    fn single_window_grouping_desktop_reveal_and_unmanaged_work_cleanly() {
        let mut sm = StageManager::new();
        let mut c = cfg();
        c.grouping = StageGrouping::SingleWindow;
        let work = HashMap::new();
        let wins = vec![win(1, "brave", 1, false), win(2, "brave", 1, false)];
        let fx = sm.engage(&wins, 1, &c, &work);
        // Same app in SingleWindow mode gets separate stages!
        assert_eq!(fx.tuck, vec![2]);
        assert_eq!(sm.strip_groups(1).len(), 1);

        // Desktop reveal tucks active stage sideways, then restores on second click.
        let r1 = sm.toggle_desktop_reveal(1);
        assert_eq!(r1.tuck, vec![1]);
        assert!(sm.is_desktop_revealed(1));
        assert_eq!(sm.strip_groups(1).len(), 2);

        let r2 = sm.toggle_desktop_reveal(1);
        assert_eq!(r2.restore, vec![1]);
        assert!(!sm.is_desktop_revealed(1));

        // Marking an elevated window unmanaged removes it cleanly without phantom cards.
        sm.mark_unmanaged(2);
        assert!(sm.strip_groups(1).is_empty());
    }

    #[test]
    fn split_window_and_disengage_restore_cleanly() {
        let mut sm = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins = vec![win(10, "a", 1, false), win(20, "b", 1, false)];
        sm.engage(&wins, 10, &c, &work);
        let b_gid = sm.strip_groups(1)[0].id;
        sm.merge_into_active(1, b_gid, &wins, &c, &work);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![10, 20]);

        let sp = sm.split_window(20);
        assert_eq!(sp.tuck, vec![20]);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![10]);
        assert_eq!(sm.strip_groups(1).len(), 1);

        let (restored, _) = sm.disengage(false);
        assert_eq!(restored, vec![20]);
        // Remembered bundles survive disengage so turning Stage Manager back on keeps your stages!
        assert_eq!(sm.strip_groups(1).len(), 1);
    }

    #[test]
    fn auto_hide_detects_left_and_right_strip_occlusion() {
        let mon = rect(0.0, 0.0, 1920.0, 1080.0);
        let centered = [rect(300.0, 80.0, 1440.0, 900.0)];
        let covering_left = [rect(0.0, 0.0, 1920.0, 1040.0)];
        assert!(!strip_occluded(StageHide::Auto, StageSide::Left, mon, 260.0, &centered));
        assert!(strip_occluded(StageHide::Auto, StageSide::Left, mon, 260.0, &covering_left));
        assert!(!strip_occluded(StageHide::Always, StageSide::Left, mon, 260.0, &covering_left));
        assert!(strip_occluded(StageHide::EdgeOnly, StageSide::Left, mon, 260.0, &centered));
    }

    #[test]
    fn multi_monitor_seam_and_corner_detection_handles_dual_screens() {
        // Left upright monitor (-1080..0) + Right main landscape monitor (0..2560).
        let left_mon = rect(-1080.0, -300.0, 1080.0, 1920.0);
        let main_mon = rect(0.0, 0.0, 2560.0, 1440.0);
        let all = [left_mon, main_mon];

        // Main monitor's LEFT edge is a shared seam; left monitor's LEFT edge is an outer bezel.
        assert!(edge_is_shared_seam(main_mon, &all, StageSide::Left));
        assert!(!edge_is_shared_seam(main_mon, &all, StageSide::Right));
        assert!(!edge_is_shared_seam(left_mon, &all, StageSide::Left));
        assert!(edge_is_shared_seam(left_mon, &all, StageSide::Right));

        // On main monitor's shared left seam:
        // - Top-left & bottom-left corners trigger Instant (even 30px in!).
        assert_eq!(edge_trigger_hit(main_mon, &all, StageSide::Left, 1.0, (24.0, 16.0)), EdgeTrigger::Instant);
        assert_eq!(edge_trigger_hit(main_mon, &all, StageSide::Left, 1.0, (24.0, 1420.0)), EdgeTrigger::Instant);
        // - Mid-seam within 18px triggers Dwell (so fast cross-monitor movement won't misfire).
        assert_eq!(edge_trigger_hit(main_mon, &all, StageSide::Left, 1.0, (12.0, 720.0)), EdgeTrigger::Dwell);
        // - Farther inside triggers None.
        assert_eq!(edge_trigger_hit(main_mon, &all, StageSide::Left, 1.0, (40.0, 720.0)), EdgeTrigger::None);

        // On left monitor's outer left bezel: mid-edge & corner both trigger Instant.
        assert_eq!(edge_trigger_hit(left_mon, &all, StageSide::Left, 1.0, (-1075.0, 600.0)), EdgeTrigger::Instant);
        assert_eq!(edge_trigger_hit(left_mon, &all, StageSide::Left, 1.0, (-1058.0, -285.0)), EdgeTrigger::Instant);
    }

    #[test]
    fn switch_swaps_outgoing_into_clicked_card_exact_slot() {
        let mut sm = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins = vec![win(1, "brave", 1, false), win(2, "vscode", 1, false), win(3, "spotify", 1, false), win(4, "discord", 1, false), win(5, "files", 1, false)];
        sm.engage(&wins, 1, &c, &work);
        let before_ids: Vec<u64> = sm.strip_groups(1).iter().map(|g| g.id).collect();
        assert_eq!(before_ids.len(), 4);
        let brave_gid = sm.active_group_id(1).unwrap();
        let clicked_gid = before_ids[2];

        // Click slot #2 -> Brave swaps directly into slot #2 while slots 0, 1, 3 stay untouched!
        let _ = sm.switch_to(1, clicked_gid, &wins, &c, &work);
        let after_ids: Vec<u64> = sm.strip_groups(1).iter().map(|g| g.id).collect();
        assert_eq!(after_ids[0], before_ids[0]);
        assert_eq!(after_ids[1], before_ids[1]);
        assert_eq!(after_ids[2], brave_gid);
        assert_eq!(after_ids[3], before_ids[3]);
    }

    #[test]
    fn park_window_handles_both_single_and_multi_window_stages_and_caches_geometry() {
        let mut sm = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins = vec![win(1, "brave", 1, false), win(2, "vscode", 1, false)];
        sm.engage(&wins, 1, &c, &work);

        // Remember exact rect, DWM border insets & maximized state.
        sm.remember_geometry(1, rect(320.0, 90.0, 1280.0, 820.0), (7, 0, 7, 7), false);
        assert_eq!(sm.remembered_geometry(1), Some(WindowGeometry { rect: rect(320.0, 90.0, 1280.0, 820.0), insets: (7, 0, 7, 7), maximized: false }));
        // Bar popups / hover previews / bar right-click menus yield Stage Strip cleanly.
        assert!(strip_yields_for_ui(true, false, false));
        assert!(strip_yields_for_ui(false, true, false));
        assert!(strip_yields_for_ui(false, false, true));
        assert!(!strip_yields_for_ui(false, false, false));

        // Park a SINGLE active window -> tucks cleanly onto strip and leaves center stage clear!
        let fx = sm.park_window(1);
        assert_eq!(fx.tuck, vec![1]);
        assert_eq!(sm.active_group_id(1), None);
        assert_eq!(sm.strip_groups(1).len(), 2);

        // Switch back to Brave (1), merge VS Code (2), then park VS Code (2) -> Brave stays active!
        let brave_gid = sm.strip_groups(1).iter().find(|g| g.windows.contains(&1)).unwrap().id;
        sm.switch_to(1, brave_gid, &wins, &c, &work);
        let vs_gid = sm.strip_groups(1).iter().find(|g| g.windows.contains(&2)).unwrap().id;
        sm.merge_into_active(1, vs_gid, &wins, &c, &work);
        let fx2 = sm.park_window(2);
        assert_eq!(fx2.tuck, vec![2]);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![1]);
        assert_eq!(sm.strip_groups(1).len(), 1);
    }

    #[test]
    fn fuzz_10000_random_stage_events_never_duplicates_or_orphans_windows() {
        let mut seed = 0x57A6_E001u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            seed
        };
        let mut sm = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let mut live: Vec<StageWindow> = (1..=8).map(|i| win(i, &format!("app{}", i % 5), (i % 2) + 1, false)).collect();
        sm.engage(&live, 1, &c, &work);

        for _ in 0..10_000 {
            match (next() % 8) as u8 {
                0 => {
                    let h = ((next() % 12) + 1) as isize;
                    if !live.iter().any(|w| w.hwnd == h) {
                        live.push(win(h, &format!("app{}", h % 5), ((next() % 2) + 1) as isize, false));
                    }
                    sm.sync_windows(&live, &[], c.grouping);
                }
                1 => {
                    if live.len() > 1 {
                        let idx = (next() as usize) % live.len();
                        live.remove(idx);
                        sm.sync_windows(&live, &[], c.grouping);
                    }
                }
                2 => {
                    if !live.is_empty() {
                        let h = live[(next() as usize) % live.len()].hwnd;
                        let _ = sm.on_focus(h, &live, &c, &work);
                    }
                }
                3 => {
                    let mon = ((next() % 2) + 1) as isize;
                    let gids: Vec<u64> = sm.strip_groups(mon).iter().map(|g| g.id).collect();
                    if let Some(&gid) = gids.first() {
                        let _ = sm.switch_to(mon, gid, &live, &c, &work);
                    }
                }
                4 => {
                    let mon = ((next() % 2) + 1) as isize;
                    let gids: Vec<u64> = sm.strip_groups(mon).iter().map(|g| g.id).collect();
                    if let Some(&gid) = gids.first() {
                        let _ = sm.merge_into_active(mon, gid, &live, &c, &work);
                    }
                }
                5 => {
                    if !live.is_empty() {
                        let h = live[(next() as usize) % live.len()].hwnd;
                        let _ = sm.split_window(h);
                    }
                }
                6 => {
                    let mon = ((next() % 2) + 1) as isize;
                    let _ = sm.toggle_desktop_reveal(mon);
                }
                _ => {
                    if !live.is_empty() {
                        let idx = (next() as usize) % live.len();
                        live[idx].monitor = if live[idx].monitor == 1 { 2 } else { 1 };
                        sm.sync_windows(&live, &[], c.grouping);
                    }
                }
            }
            let mut seen = HashSet::new();
            for g in &sm.desk().unwrap().groups {
                assert!(!g.windows.is_empty());
                for &h in &g.windows {
                    assert!(seen.insert(h), "duplicate window {h} across groups");
                    assert!(live.iter().any(|w| w.hwnd == h), "closed window {h} still tracked");
                }
            }
        }
    }

    #[test]
    fn desktop_reveal_switch_and_merge_restore_all_windows() {
        let mut mgr = StageManager::default();
        let cfg = StageConfig { enabled: true, ..Default::default() };
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1080.0), 1.0))]);
        let w1 =
            StageWindow { hwnd: 10, app_id: "code".into(), monitor: 1, minimized: false, maximized: false, fullscreen: false, is_game: false, resizable: true, rect: rect(200.0, 100.0, 800.0, 600.0) };
        let w2 =
            StageWindow { hwnd: 11, app_id: "code".into(), monitor: 1, minimized: false, maximized: false, fullscreen: false, is_game: false, resizable: true, rect: rect(240.0, 120.0, 800.0, 600.0) };
        let w3 = StageWindow {
            hwnd: 20,
            app_id: "brave".into(),
            monitor: 1,
            minimized: false,
            maximized: false,
            fullscreen: false,
            is_game: false,
            resizable: true,
            rect: rect(260.0, 120.0, 800.0, 600.0),
        };
        let wins = vec![w1.clone(), w2.clone(), w3.clone()];

        mgr.engage(&wins, 10, &cfg, &work);
        let g_code = mgr.active_group_id(1).unwrap();
        // Frontmost `w1` (10) sits last in `windows` (back-to-front invariant!).
        assert_eq!(mgr.group(g_code).unwrap().windows, vec![11, 10]);
        assert_eq!(mgr.group(g_code).unwrap().last_active, 10);

        // Reveal desktop tucks both code windows.
        let rev = mgr.toggle_desktop_reveal(1);
        assert_eq!(rev.tuck, vec![11, 10]);
        assert!(mgr.is_desktop_revealed(1));

        // Clicking the desktop-revealed card `g_code` must restore BOTH windows!
        let back = mgr.switch_to(1, g_code, &wins, &cfg, &work);
        assert_eq!(back.restore, vec![11, 10]);
        assert_eq!(back.focus, Some(10));
        assert!(!mgr.is_desktop_revealed(1));

        // Reveal desktop again, then merge `brave` into `g_code` -> restores BOTH `g_code` AND `brave`!
        let _ = mgr.toggle_desktop_reveal(1);
        let g_brave = mgr.strip_groups(1).into_iter().find(|g| g.windows.contains(&20)).unwrap().id;
        let merged = mgr.merge_into_active(1, g_brave, &wins, &cfg, &work);
        assert!(merged.restore.contains(&10) && merged.restore.contains(&11) && merged.restore.contains(&20));
    }

    #[test]
    fn on_focus_keeps_focused_window_last_and_regroup_rebuilds() {
        let mut mgr = StageManager::default();
        let cfg = StageConfig { enabled: true, grouping: StageGrouping::ByApp, ..Default::default() };
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1080.0), 1.0))]);
        let w1 =
            StageWindow { hwnd: 10, app_id: "code".into(), monitor: 1, minimized: false, maximized: false, fullscreen: false, is_game: false, resizable: true, rect: rect(200.0, 100.0, 800.0, 600.0) };
        let w2 =
            StageWindow { hwnd: 11, app_id: "code".into(), monitor: 1, minimized: false, maximized: false, fullscreen: false, is_game: false, resizable: true, rect: rect(240.0, 120.0, 800.0, 600.0) };
        let wins = vec![w1, w2];

        mgr.engage(&wins, 10, &cfg, &work);
        let gid = mgr.active_group_id(1).unwrap();
        assert_eq!(mgr.group(gid).unwrap().windows, vec![11, 10]);

        // Focusing sibling 11 promotes 11 to the end so stacked previews/icons put it on top!
        let _ = mgr.on_focus(11, &wins, &cfg, &work);
        assert_eq!(mgr.group(gid).unwrap().windows, vec![10, 11]);
        assert_eq!(mgr.group(gid).unwrap().last_active, 11);

        // Switching grouping to SingleWindow rebuilds into 2 separate groups and tucks the split-out sibling!
        let mut cfg_single = cfg.clone();
        cfg_single.grouping = StageGrouping::SingleWindow;
        let rfx = mgr.regroup_current_desktop(&wins, &cfg_single, &work);
        assert_eq!(rfx.tuck.len(), 1, "switching to SingleWindow must tuck the split-out sibling");
        let total_groups = mgr.strip_groups(1).len() + usize::from(mgr.active_group(1).is_some());
        assert_eq!(total_groups, 2);
    }

    #[test]
    fn new_app_launch_tucks_previous_stage_and_manual_minimize_shows_card_on_strip() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1080.0), 1.0))]);
        let w1 = win(1, "brave", 1, false);
        let w2 = win(2, "code", 1, false);
        mgr.engage(&[w1.clone(), w2.clone()], 1, &c, &work);

        // Launching a brand-new app (3) must NOT overwrite `active[1]` inside `sync_windows` before `on_focus` tucks (1)!
        let w3 = win(3, "discord", 1, false);
        let wins3 = vec![w3.clone(), w1.clone(), w2.clone()];
        mgr.sync_windows(&wins3, &c.excluded, c.grouping);
        assert_eq!(mgr.active_group(1).unwrap().windows, vec![1]);
        let fx = mgr.on_focus(3, &wins3, &c, &work);
        assert_eq!(fx.tuck, vec![1], "launching and focusing new app must tuck previous active app");
        assert!(fx.place.iter().any(|(h, _)| *h == 3), "new resizable app must be neatly framed");

        // Manually minimizing the active window (3) while (1) & (2) are tucked must make (3) appear on the strip instead of vanishing!
        let (mut w1_min, mut w2_min, mut w3_min) = (w1, w2, w3);
        w1_min.minimized = true;
        w2_min.minimized = true;
        w3_min.minimized = true;
        mgr.sync_windows(&[w3_min, w1_min, w2_min], &c.excluded, c.grouping);
        assert_eq!(mgr.active_group_id(1), None);
        assert!(mgr.strip_groups(1).iter().any(|g| g.windows.contains(&3)), "manually minimized active window must show on strip");
    }

    #[test]
    fn switcher_order_puts_active_first_then_mru_strip_then_other_monitors() {
        let mut mgr = StageManager::default();
        let cfg = StageConfig { enabled: true, ..Default::default() };
        let work = HashMap::new();
        let wins = vec![win(1, "code", 1, false), win(2, "brave", 1, false), win(3, "discord", 1, false), win(4, "spotify", 2, false)];
        mgr.engage(&wins, 1, &cfg, &work);
        let g1 = mgr.active_group_id(1).unwrap();
        let g4 = mgr.active_group_id(2).unwrap();
        let order = mgr.switcher_order(1);
        // Active stage on monitor 1 is index 0, followed by monitor 1's 2 inactive stages, then monitor 2's stage.
        assert_eq!(order.len(), 4);
        assert_eq!(order[0], (1, g1));
        assert_eq!(order[1].0, 1);
        assert_eq!(order[2].0, 1);
        assert_eq!(order[3], (2, g4));
    }

    #[test]
    fn first_use_frames_resizable_windows_cleanly_on_landscape_and_portrait_and_respects_remember_mode() {
        let mut mgr = StageManager::new();
        let mut c = cfg();
        c.remember_sizes = false; // Default: reset to neat size each time StageFlow turns on.
        let land_work = rect(0.0, 0.0, 1920.0, 1080.0);
        let port_work = rect(1920.0, 0.0, 1080.0, 1920.0);
        let work = HashMap::from([(1, (land_work, 1.0)), (2, (port_work, 1.0))]);

        let mut w1 = win(1, "brave", 1, false);
        w1.maximized = true;
        w1.rect = land_work;
        // Already-windowed resizable app stuck to the left edge should ALSO get framed nicely on first use!
        let mut w2 = win(2, "code", 1, false);
        w2.rect = rect(0.0, 0.0, 960.0, 1080.0);
        // Non-resizable fixed-size app must NEVER be resized!
        let mut w_fixed = win(3, "calc", 1, false);
        w_fixed.resizable = false;
        w_fixed.rect = rect(500.0, 300.0, 340.0, 500.0);
        // Portrait vertical monitor window stuck to edges should float cleanly away from all 4 edges!
        let mut w_port = win(4, "discord", 2, false);
        w_port.maximized = true;
        w_port.rect = port_work;

        let wins = vec![w1.clone(), w2.clone(), w_fixed.clone(), w_port.clone()];

        // 1. First engage frames active landscape (1) and active portrait (4) cleanly with margins on all 4 sides!
        let fx1 = mgr.engage(&wins, 1, &c, &work);
        let r1 = fx1.place.iter().find(|(h, _)| *h == 1).unwrap().1;
        assert!(r1.x > 350.0 && r1.right() < 1850.0, "landscape window must float clear of strip & right edge: {r1:?}");
        assert!(r1.y > 60.0 && r1.bottom() < 1020.0, "landscape window must float clear of top & bottom edges: {r1:?}");
        let r4 = fx1.place.iter().find(|(h, _)| *h == 4).unwrap().1;
        assert!(r4.x > 1920.0 + 240.0 && r4.right() < 1920.0 + 1040.0, "portrait window must float clear of strip & right edge: {r4:?}");
        assert!(r4.y > 100.0 && r4.bottom() < 1820.0, "portrait window must float clear of top & bottom edges: {r4:?}");

        // 2. Switching to edge-stuck windowed app (2) frames it nicely; switching to non-resizable (3) keeps its exact size!
        let g2 = mgr.strip_groups(1).iter().find(|g| g.windows.contains(&2)).unwrap().id;
        let sfx2 = mgr.switch_to(1, g2, &wins, &c, &work);
        // It had that size already when it went onto the strip, so that nothing has to change when it comes back.
        assert!(sfx2.place.is_empty() && !fx1.ready.iter().any(|(h, _)| *h == 3));
        let r2 = fx1.ready.iter().find(|(h, _)| *h == 2).unwrap().1;
        assert!(r2.x > 350.0 && r2.y > 60.0 && (r2.w - r1.w).abs() < 1.0, "edge-stuck resizable window gets neat stage frame: {r2:?}");

        let g3 = mgr.strip_groups(1).iter().find(|g| g.windows.contains(&3)).unwrap().id;
        let sfx3 = mgr.switch_to(1, g3, &wins, &c, &work);
        assert!(!sfx3.place.iter().any(|(h, _)| *h == 3), "non-resizable window clear of strip must not be resized");

        // 3. During the SAME StageFlow session, user resizes/maximizes (1): switching back MUST preserve it!
        mgr.remember_geometry(1, land_work, (0, 0, 0, 0), true);
        mgr.remember_stage_size(1, "brave", land_work, land_work, true);
        mgr.remember_geometry(2, rect(420.0, 120.0, 900.0, 700.0), (7, 0, 7, 7), false);
        mgr.remember_stage_size(2, "code", land_work, rect(420.0, 120.0, 900.0, 700.0), false);
        let g1 = mgr.strip_groups(1).iter().find(|g| g.windows.contains(&1)).unwrap().id;
        let back1 = mgr.switch_to(1, g1, &wins, &c, &work);
        assert!(!back1.place.iter().any(|(h, _)| *h == 1), "within active session, user-changed window stays as user set it");

        // 4. Default mode (`remember_sizes = false`): turning StageFlow OFF and back ON resets (1) to neat floating size!
        let (_, saved) = mgr.disengage(false);
        assert!(saved.iter().any(|(h, s)| *h == 1 && s.maximized));
        let re_reset = mgr.engage(&wins, 1, &c, &work);
        let rr1 = re_reset.place.iter().find(|(h, _)| *h == 1).unwrap().1;
        assert!((rr1.w - r1.w).abs() < 1.0, "with remember_sizes=false, re-enabling resets back to neat floating size");

        // 5. Remember mode (`remember_sizes = true`): user resizes (1) to custom size -> persists across OFF/ON AND restarts!
        c.remember_sizes = true;
        let custom_r = rect(460.0, 130.0, 1120.0, 760.0);
        mgr.remember_stage_size(1, "brave", land_work, custom_r, false);
        let persisted = mgr.app_stage_memory().clone();
        let _ = mgr.disengage(true);

        // Re-enable on same StageManager -> restores custom size!
        let re_mem = mgr.engage(&wins, 1, &c, &work);
        let rm1 = re_mem.place.iter().find(|(h, _)| *h == 1).unwrap().1;
        assert_eq!(rm1, custom_r, "with remember_sizes=true, re-enabling restores user's custom size");

        // Brand-new StageManager (simulating Smoove restart) with loaded `app_stage_memory` -> STILL restores custom size!
        let mut fresh = StageManager::new();
        fresh.set_app_stage_memory(persisted);
        let re_restart = fresh.engage(&wins, 1, &c, &work);
        let rs1 = re_restart.place.iter().find(|(h, _)| *h == 1).unwrap().1;
        assert_eq!(rs1, custom_r, "remember_sizes=true persists custom StageFlow sizes across restarts");
    }

    #[test]
    fn overflow_apps_beyond_five_stay_off_strip_and_promote_previous_stage_on_switch() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        // 8 open apps on monitor 1: app 1 active, apps 2..=6 on the 5-card strip, apps 7 & 8 overflow onto taskbar.
        let wins: Vec<StageWindow> = (1..=8).map(|i| win(i, &format!("app{i}"), 1, false)).collect();
        mgr.engage(&wins, 1, &c, &work);

        let strip_before = mgr.strip_groups(1);
        assert_eq!(strip_before.len(), MAX_STRIP_GROUPS, "strip must strictly cap at 5 recent stages like macOS");
        let g1 = mgr.active_group_id(1).unwrap();
        let (m8, g8) = mgr.group_for_hwnd(8).unwrap();
        assert_eq!(m8, 1);
        assert!(!strip_before.iter().any(|g| g.id == g8), "oldest overflow app 8 should wait on the taskbar, not crowd the strip");

        // Clicking overflow app 8 from the taskbar switches to 8 and places the previous active stage (1)
        // right at the TOP (#0) of the 5-card strip (retiring the oldest 5th card to the taskbar)!
        let fx = mgr.switch_to(1, g8, &wins, &c, &work);
        assert_eq!(fx.tuck, vec![1]);
        assert_eq!(fx.restore, vec![8]);
        assert_eq!(mgr.active_group_id(1), Some(g8));
        let strip_after = mgr.strip_groups(1);
        assert_eq!(strip_after.len(), MAX_STRIP_GROUPS);
        assert_eq!(strip_after[0].id, g1, "previous stage must appear at top of the 5-card strip, never vanish off it");
    }

    #[test]
    fn minimize_to_bar_parks_off_strip_and_restores_on_reopen() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins = vec![win(1, "brave", 1, false), win(2, "code", 1, false), win(3, "notes", 1, false)];
        mgr.engage(&wins, 1, &c, &work);
        let (_, g2) = mgr.group_for_hwnd(2).unwrap();
        assert!(mgr.strip_groups(1).iter().any(|g| g.id == g2));

        // Minimize to bar: leaves side strip immediately!
        let _ = mgr.minimize_to_bar(g2);
        assert!(!mgr.strip_groups(1).iter().any(|g| g.id == g2), "minimized-to-bar app must leave side strip");

        // Opening it again from the bar restores it to center stage and clears parked state.
        let fx = mgr.switch_to(1, g2, &wins, &c, &work);
        assert_eq!(fx.restore, vec![2]);
        assert_eq!(mgr.active_group_id(1), Some(g2));

        // Switching back to 1 puts 2 back on the side strip normally.
        let (_, g1) = mgr.group_for_hwnd(1).unwrap();
        let _ = mgr.switch_to(1, g1, &wins, &c, &work);
        assert!(mgr.strip_groups(1).iter().any(|g| g.id == g2), "reopened app returns to strip priority normally");
    }

    #[test]
    fn desktop_reveal_hides_strip_even_without_active_stage_and_toggles_back() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins = vec![win(1, "brave", 1, false), win(2, "code", 1, false)];
        mgr.engage(&wins, 1, &c, &work);
        // Park active window 1 -> no active stage, only strip cards remain.
        let _ = mgr.park_window(1);
        assert_eq!(mgr.active_group_id(1), None);
        assert!(!mgr.is_desktop_revealed(1));

        // Clicking empty desktop hides the side strip so desktop icons underneath are clickable.
        let fx1 = mgr.toggle_desktop_reveal(1);
        assert!(fx1.is_empty());
        assert!(mgr.is_desktop_revealed(1));

        // Clicking empty desktop again restores the strip cleanly.
        let fx2 = mgr.toggle_desktop_reveal(1);
        assert!(fx2.is_empty());
        assert!(!mgr.is_desktop_revealed(1));
    }

    #[test]
    fn move_group_to_monitor_transfers_across_screens() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let mut work = HashMap::new();
        work.insert(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0));
        work.insert(2, (rect(1920.0, 0.0, 1080.0, 1880.0), 1.0));
        let wins = vec![win(1, "brave", 1, false), win(2, "code", 1, false), win(3, "discord", 2, false)];
        mgr.engage(&wins, 1, &c, &work);
        let (_, g2) = mgr.group_for_hwnd(2).unwrap();

        // Dragging code (g2) from monitor 1's strip onto monitor 2 activates it on monitor 2,
        // tucks discord onto monitor 2's strip, and places code inside monitor 2's work area!
        let fx = mgr.move_group_to_monitor(g2, 2, false, false, &wins, &c, &work);
        assert_eq!(fx.restore, vec![2]);
        assert_eq!(fx.tuck, vec![3]);
        assert_eq!(mgr.active_group_id(2), Some(g2));
        let dst_r = fx.place.iter().find(|(h, _)| *h == 2).unwrap().1;
        assert!(dst_r.x >= 1920.0 && dst_r.right() <= 3000.0, "moved window must land on monitor 2: {dst_r:?}");

        // Dragging a minimized card directly from monitor 1's strip into monitor 2's strip (`park_only = true`)
        // emits `fx.rehome` so Windows updates `rcNormalPosition` onto monitor 2 without un-minimizing it!
        let wins_min = vec![win(1, "brave", 1, true), win(2, "code", 2, false), win(3, "discord", 2, true)];
        mgr.sync_windows(&wins_min, &c.excluded, c.grouping);
        let (_, g1) = mgr.group_for_hwnd(1).unwrap();
        let fx_park = mgr.move_group_to_monitor(g1, 2, true, false, &wins_min, &c, &work);
        assert!(fx_park.restore.is_empty(), "strip-to-strip park must keep window minimized");
        assert_eq!(fx_park.rehome.len(), 1, "strip-to-strip park must rehome WINDOWPLACEMENT onto monitor 2");
        assert_eq!(fx_park.rehome[0].0, 1);
        assert!(fx_park.rehome[0].1.x >= 1920.0, "rehomed rect must lie on monitor 2");
        assert!(mgr.strip_groups(2).iter().any(|g| g.id == g1), "parked card must now appear on monitor 2's strip");
        assert!(!mgr.strip_groups(1).iter().any(|g| g.id == g1), "parked card must leave monitor 1's strip");
    }

    #[test]
    fn mid_flight_sync_never_evicts_pending_restore_or_resurrects_returning_miniature() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins_init = vec![win(1, "brave", 1, false), win(2, "code", 1, false), win(3, "notes", 1, false)];
        mgr.engage(&wins_init, 1, &c, &work);
        let (_, g1) = mgr.group_for_hwnd(1).unwrap();
        let (_, g2) = mgr.group_for_hwnd(2).unwrap();

        // Switch from 1 -> 2: 1 is tucking, 2 is STILL minimized during the 280 ms flight!
        let fx = mgr.switch_to(1, g2, &wins_init, &c, &work);
        assert_eq!(fx.tuck, vec![1]);
        assert_eq!(fx.restore, vec![2]);
        assert_eq!(mgr.active_group_id(1), Some(g2));

        // Mid-flight Windows Change::List arrives while 2 is STILL minimized and 1 just finished minimizing!
        let wins_mid = vec![win(1, "brave", 1, true), win(2, "code", 1, true), win(3, "notes", 1, true)];
        mgr.sync_windows_with_pending(&wins_mid, &c.excluded, c.grouping, &[2], &[1]);
        assert_eq!(mgr.active_group_id(1), Some(g2), "pending_restore must protect active[mon] from eviction!");
        assert!(!mgr.strip_groups(1).iter().any(|g| g.id == g2), "returning window miniature must NEVER pop back onto the strip mid-flight!");

        // Even if 1 has NOT finished minimizing yet, pending_tuck must prevent 1 from being re-promoted!
        let wins_lag = vec![win(1, "brave", 1, false), win(2, "code", 1, true), win(3, "notes", 1, true)];
        mgr.sync_windows_with_pending(&wins_lag, &c.excluded, c.grouping, &[2], &[1]);
        assert_eq!(mgr.active_group_id(1), Some(g2));
        assert!(mgr.strip_groups(1).iter().any(|g| g.id == g1));
    }

    #[test]
    fn rapid_desktop_reveal_toggles_with_interleaved_syncs_never_corrupt_state() {
        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::new();
        let wins_open = vec![win(1, "brave", 1, false), win(2, "code", 1, true)];
        let wins_all_min = vec![win(1, "brave", 1, true), win(2, "code", 1, true)];
        mgr.engage(&wins_open, 1, &c, &work);
        let (_, g1) = mgr.group_for_hwnd(1).unwrap();

        // Simulate 6 rapid clicks back and forth on empty desktop with interleaved Windows Change::List syncs!
        for _ in 0..3 {
            // Click A: Reveal desktop -> tucks 1
            let fx_hide = mgr.toggle_desktop_reveal(1);
            assert_eq!(fx_hide.tuck, vec![1]);
            assert!(mgr.is_desktop_revealed(1));
            assert_eq!(mgr.revealed_group_id(1), Some(g1));
            mgr.sync_windows_with_pending(&wins_all_min, &c.excluded, c.grouping, &[], &[1]);
            assert_eq!(mgr.revealed_group_id(1), Some(g1));

            // Click B (rapid, mid-flight!): Restore 1 while 1 is STILL minimized in Windows!
            let fx_show = mgr.toggle_desktop_reveal(1);
            assert_eq!(fx_show.restore, vec![1]);
            assert!(!mgr.is_desktop_revealed(1));
            assert_eq!(mgr.active_group_id(1), Some(g1));
            // Interleaved Change::List arrives while 1 is STILL minimized!
            mgr.sync_windows_with_pending(&wins_all_min, &c.excluded, c.grouping, &[1], &[]);
            assert_eq!(mgr.active_group_id(1), Some(g1), "active[mon] must survive rapid desktop restore before restore completes");
            assert!(!mgr.strip_groups(1).iter().any(|g| g.id == g1));
        }
    }

    #[test]
    fn snapshot_and_apply_workspace_stage_rebuilds_center_strip_pre_tuck_rects_and_order() {
        use crate::spaces::{SpaceStage, SpaceStageGroup};

        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0))]);

        let r_code = rect(360.0, 40.0, 740.0, 940.0);
        let r_term = rect(1100.0, 40.0, 760.0, 940.0);
        let r_brave = rect(420.0, 90.0, 1080.0, 820.0);
        let r_notes = rect(500.0, 140.0, 700.0, 620.0);
        let r_slack = rect(480.0, 120.0, 900.0, 700.0);

        let stage = SpaceStage {
            enabled: true,
            groups: vec![
                // Active 2-app center-stage bundle [code, terminal] with terminal last_active.
                SpaceStageGroup { windows: vec![0, 1], active_window: Some(1), active: true, last_used: 100, parked_to_bar: false },
                // Higher-ranked parked strip group [brave] (should sit at strip[0]).
                SpaceStageGroup { windows: vec![2], active_window: Some(2), active: false, last_used: 60, parked_to_bar: false },
                // Lower-ranked parked strip group [notes] (should sit at strip[1]).
                SpaceStageGroup { windows: vec![3], active_window: Some(3), active: false, last_used: 20, parked_to_bar: false },
                // Minimized-to-bar group [slack] (excluded from strip).
                SpaceStageGroup { windows: vec![4], active_window: Some(4), active: false, last_used: 40, parked_to_bar: true },
            ],
        };

        let geom = |r: Rect| Some(WindowGeometry { rect: r, insets: (7, 0, 7, 7), maximized: false });
        let geoms = vec![geom(r_code), geom(r_term), geom(r_brave), geom(r_notes), geom(r_slack)];
        // code (101) & term (102) are currently minimized/misplaced; brave (103) is un-minimized; notes (104) & slack (105) are open; unrelated (106) is open.
        let wins = vec![
            StageWindow { minimized: true, rect: rect(10.0, 10.0, 500.0, 400.0), ..win(101, "code", 1, true) },
            StageWindow { minimized: false, rect: rect(0.0, 0.0, 1920.0, 1040.0), ..win(102, "terminal", 1, false) },
            win(103, "brave", 1, false),
            win(104, "notes", 1, false),
            win(105, "slack", 1, false),
            win(106, "spotify", 1, false),
        ];
        let resolved = vec![Some(101), Some(102), Some(103), Some(104), Some(105)];

        // Test with hide_others = false: unrelated window 106 stays on the side strip and is tucked.
        let fx = mgr.apply_workspace_stage(&stage, &resolved, &geoms, &wins, &c, &work, false);
        assert!(mgr.is_current_desktop_engaged());
        assert_eq!(mgr.active_group(1).unwrap().windows, vec![101, 102]);
        assert_eq!(mgr.active_group(1).unwrap().last_active, 102);
        assert_eq!(fx.restore, vec![101]);
        assert_eq!(fx.focus, Some(102));
        assert!(fx.place.contains(&(101, r_code)) && fx.place.contains(&(102, r_term)));
        for h in [103, 104, 105, 106] {
            assert!(fx.tuck.contains(&h), "non-active/unrelated window {h} must be tucked");
        }
        assert!(!fx.tuck.contains(&101) && !fx.tuck.contains(&102));

        // Strip order must put brave (60) -> notes (20) -> unrelated spotify, while parked_to_bar slack stays off strip!
        let strip = mgr.strip_groups(1);
        assert_eq!(strip.len(), 3);
        assert_eq!(strip[0].windows, vec![103]);
        assert_eq!(strip[1].windows, vec![104]);
        assert_eq!(strip[2].windows, vec![106]);

        // Pre-tuck geometries must be remembered for parked windows so clicking Brave restores to r_brave!
        assert_eq!(mgr.remembered_geometry(103).unwrap().rect, r_brave);
        assert_eq!(mgr.remembered_geometry(104).unwrap().rect, r_notes);

        // Snapshot round-trip captures the active + parked + bar groups cleanly.
        let snap = mgr.snapshot_current_desktop();
        assert_eq!(snap[0].windows, vec![101, 102]);
        assert!(snap[0].is_active);
        assert_eq!(snap[0].last_active, 102);
        assert!(snap.iter().any(|g| g.windows == vec![105] && g.parked_to_bar));

        // Disengaging restores tucked windows (including workspace-parked and unrelated) cleanly.
        let (tucked, _) = mgr.disengage(false);
        for h in [103, 104, 105, 106] {
            assert!(tucked.contains(&h), "tucked_by_us must track {h}");
        }
    }

    #[test]
    fn apply_workspace_stage_handles_unplug_collision_missing_apps_and_hide_others() {
        use crate::spaces::{SpaceStage, SpaceStageGroup};

        let mut mgr = StageManager::new();
        let c = cfg();
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0))]);

        // Two groups that were both `active: true` on different monitors, now both resolving onto monitor 1 after unplug;
        // plus a missing app (`None` in resolved) inside a multi-window group and a completely missing group.
        let stage = SpaceStage {
            enabled: true,
            groups: vec![
                SpaceStageGroup { windows: vec![0, 1], active_window: Some(0), active: true, last_used: 90, parked_to_bar: false },
                SpaceStageGroup { windows: vec![2], active_window: Some(2), active: true, last_used: 40, parked_to_bar: false },
                SpaceStageGroup { windows: vec![3], active_window: Some(3), active: false, last_used: 10, parked_to_bar: false },
            ],
        };
        let geom = |r: Rect| Some(WindowGeometry { rect: r, insets: (7, 0, 7, 7), maximized: false });
        let geoms = vec![geom(rect(400.0, 80.0, 900.0, 800.0)), None, geom(rect(450.0, 90.0, 900.0, 800.0)), None];
        let wins = vec![win(201, "code", 1, false), win(202, "brave", 1, false), win(203, "spotify", 1, false)];
        let resolved = vec![Some(201), None, Some(202), None];

        // hide_others = true -> unrelated 203 (spotify) is marked parked_to_bar and tucked.
        let fx = mgr.apply_workspace_stage(&stage, &resolved, &geoms, &wins, &c, &work, true);
        // Group 0 (last_used=90) wins active[1]; Group 1 (last_used=40) is displaced and MUST be tucked!
        assert_eq!(mgr.active_group(1).unwrap().windows, vec![201]);
        assert!(fx.tuck.contains(&202), "displaced active group on monitor unplug must be tucked");
        assert!(fx.tuck.contains(&203), "unrelated window must be tucked when hide_others = true");
        // Displaced 202 appears on strip; parked_to_bar 203 does NOT appear on strip!
        let strip = mgr.strip_groups(1);
        assert_eq!(strip.len(), 1);
        assert_eq!(strip[0].windows, vec![202]);

        let (tucked, _) = mgr.disengage(false);
        assert!(tucked.contains(&202) && tucked.contains(&203));
    }

    #[test]
    fn stacked_layer_rects_computes_exact_offsets_and_clamps_layers() {
        let base = rect(10.0, 20.0, 260.0, 160.0);
        assert!(stacked_layer_rects(base, 0, 1.0).is_empty());
        assert_eq!(stacked_layer_rects(base, 1, 1.5), vec![base]);

        let two = stacked_layer_rects(base, 2, 1.0);
        assert_eq!(two, vec![rect(10.0, 34.0, 240.0, 146.0), rect(30.0, 20.0, 240.0, 146.0)]);

        let three = stacked_layer_rects(base, 3, 1.5);
        // scale 1.5 -> fan_x = 30, fan_y = 21 -> w_each = 200, h_each = 118
        assert_eq!(three, vec![rect(10.0, 62.0, 200.0, 118.0), rect(40.0, 41.0, 200.0, 118.0), rect(70.0, 20.0, 200.0, 118.0)]);

        // Overflow (>3 layers) clamps cleanly to 3 layers.
        let clamped = stacked_layer_rects(base, 5, 1.5);
        assert_eq!(clamped, three);
    }

    #[test]
    fn split_screen_higher_z_and_hidden_strip_occlusion_allows_both_snapshots() {
        let left = rect(0.0, 0.0, 960.0, 1040.0);
        let right = rect(960.0, 0.0, 960.0, 1040.0);
        let bg = rect(0.0, 0.0, 1920.0, 1040.0);
        let strip_band = rect(0.0, 0.0, 260.0, 1080.0);

        // Front-to-back order: right (active), left (sibling), bg (behind both).
        let z = [(2, right), (1, left), (3, bg)];

        // With auto-hidden strip (`strip_visible_band = None`), BOTH split-screen halves are unobstructed!
        assert!(is_window_unobstructed_for_snapshot(2, right, &z, None, &[]));
        assert!(is_window_unobstructed_for_snapshot(1, left, &z, None, &[]));
        // Background window behind them IS occluded.
        assert!(!is_window_unobstructed_for_snapshot(3, bg, &z, None, &[]));

        // When the strip IS visible on screen, only the overlapping left half is blocked; right half still captures!
        assert!(!is_window_unobstructed_for_snapshot(1, left, &z, Some(strip_band), &[]));
        assert!(is_window_unobstructed_for_snapshot(2, right, &z, Some(strip_band), &[]));

        // Overlapping multi-window stack: front window (11) blocks back window (10) from baking 11 into its snapshot.
        let overlap_front = rect(200.0, 100.0, 900.0, 700.0);
        let overlap_back = rect(100.0, 50.0, 900.0, 700.0);
        let z_overlap = [(11, overlap_front), (10, overlap_back)];
        assert!(is_window_unobstructed_for_snapshot(11, overlap_front, &z_overlap, None, &[]));
        assert!(!is_window_unobstructed_for_snapshot(10, overlap_back, &z_overlap, None, &[]));

        // Topmost PiP over right half blocks only right half.
        let pip = (99, rect(1500.0, 700.0, 320.0, 180.0));
        assert!(is_window_unobstructed_for_snapshot(1, left, &z, None, &[pip]));
        assert!(!is_window_unobstructed_for_snapshot(2, right, &z, None, &[pip]));
    }

    #[test]
    fn stack_behind_pairs_chains_non_focus_siblings_behind_focus() {
        assert!(stack_behind_pairs(&[10], 10).is_empty());
        assert_eq!(stack_behind_pairs(&[10, 20], 20), vec![(10, 20)]);
        assert_eq!(stack_behind_pairs(&[10, 20, 30], 30), vec![(20, 30), (10, 20)]);
        assert_eq!(stack_behind_pairs(&[10, 20, 30], 20), vec![(30, 20), (10, 30)]);
    }

    #[test]
    fn a_workspace_leaves_minimized_windows_of_other_screens_alone() {
        let c = cfg();
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0)), (2, (rect(1920.0, 0.0, 1920.0, 1040.0), 1.0))]);
        let stage =
            crate::spaces::SpaceStage { enabled: true, groups: vec![crate::spaces::SpaceStageGroup { windows: vec![0], active_window: Some(0), active: true, last_used: 9, parked_to_bar: false }] };
        let wins = vec![win(1, "code", 1, false), win(2, "spotify", 2, true)];
        let mut m = StageManager::new();
        let fx = m.apply_workspace_stage(&stage, &[Some(1)], &[None], &wins, &c, &work, true);
        assert!(!fx.restore.contains(&2) && m.active_group(2).is_none(), "{fx:?}");
    }
    #[test]
    fn apply_workspace_stage_never_leaves_empty_center_stage_when_groups_empty_or_active_missing() {
        use crate::spaces::{SpaceStage, SpaceStageGroup};

        let c = cfg();
        let work = HashMap::from([(1, (rect(0.0, 0.0, 1920.0, 1040.0), 1.0))]);

        // Case 1: `stage.groups` is empty while non-excluded windows are open on monitor 1.
        let mut mgr_empty = StageManager::new();
        let empty_stage = SpaceStage { enabled: true, groups: vec![] };
        let wins_open = vec![win(301, "code", 1, false), win(302, "brave", 1, false)];
        let fx1 = mgr_empty.apply_workspace_stage(&empty_stage, &[], &[], &wins_open, &c, &work, false);
        assert_eq!(mgr_empty.active_group(1).unwrap().windows, vec![301], "frontmost open window must stay on center stage");
        assert!(!fx1.tuck.contains(&301), "activated fallback group must not be tucked");
        assert_eq!(fx1.tuck, vec![302]);

        // Even with hide_others = true and empty `stage.groups`, center stage must still keep one active group.
        let mut mgr_empty_hide = StageManager::new();
        let fx1_hide = mgr_empty_hide.apply_workspace_stage(&empty_stage, &[], &[], &wins_open, &c, &work, true);
        assert_eq!(mgr_empty_hide.active_group(1).unwrap().windows, vec![301]);
        assert!(!fx1_hide.tuck.contains(&301));
        assert_eq!(fx1_hide.tuck, vec![302]);

        // Case 2: All saved `active: true` windows on monitor 1 failed to match (`None` in resolved),
        // while a saved strip group `[303]` did resolve.
        let mut mgr_missing = StageManager::new();
        let stage_missing_active = SpaceStage {
            enabled: true,
            groups: vec![
                SpaceStageGroup { windows: vec![0], active_window: Some(0), active: true, last_used: 100, parked_to_bar: false },
                SpaceStageGroup { windows: vec![1], active_window: Some(1), active: false, last_used: 50, parked_to_bar: false },
            ],
        };
        let resolved = vec![None, Some(303)];
        let geoms = vec![None, Some(WindowGeometry { rect: rect(400.0, 80.0, 900.0, 800.0), insets: (7, 0, 7, 7), maximized: false })];
        let wins_sub = vec![win(303, "brave", 1, true)];
        let fx2 = mgr_missing.apply_workspace_stage(&stage_missing_active, &resolved, &geoms, &wins_sub, &c, &work, false);
        assert_eq!(mgr_missing.active_group(1).unwrap().windows, vec![303], "surviving strip group must promote to center stage when saved active is missing");
        assert!(!fx2.tuck.contains(&303));
        assert_eq!(fx2.restore, vec![303]);
    }
}
