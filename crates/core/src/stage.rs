//! Smoove *Stage Manager* — pure per-monitor window grouping, stage switching,
//! drag-to-merge / Shift+click bundling, and auto-hide occlusion state machine.
use crate::config::{StageHide, StageSide};
use crate::Rect;
use std::collections::HashMap;

/// Maximum number of recent inactive stages shown on a monitor's edge strip (matches macOS).
pub const MAX_STRIP_GROUPS: usize = 5;

/// Snapshot of an eligible top-level window fed into `StageManager::sync_windows`.
#[derive(Clone, Debug, PartialEq)]
pub struct StageWindow {
    pub hwnd: isize,
    pub app_id: String,
    pub monitor: isize,
    pub minimized: bool,
    pub rect: Rect,
}

/// One stage (either a single app's windows or a user-combined group of multiple apps).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageGroup {
    pub id: u64,
    pub monitor: isize,
    /// Windows belonging to this stage (front-to-back or insertion order; never empty).
    pub windows: Vec<isize>,
    /// Last focused window inside this stage (focused again when switching back).
    pub last_active: isize,
    /// Monotonic recency counter so the left strip always shows most-recent stages at top.
    pub last_used: u64,
}

/// Side effects for the shell/platform layer to execute on Windows (`SW_SHOWMINNOACTIVE` / `SW_RESTORE`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StageActions {
    /// Windows to restore to center stage (without hiding anything else).
    pub restore: Vec<isize>,
    /// Window to bring to the foreground after restoring.
    pub focus: Option<isize>,
    /// Windows to safely tuck onto the strip via `SW_SHOWMINNOACTIVE` (never `SW_HIDE`).
    pub tuck: Vec<isize>,
}

impl StageActions {
    pub fn is_empty(&self) -> bool {
        self.restore.is_empty() && self.focus.is_none() && self.tuck.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct StageManager {
    groups: Vec<StageGroup>,
    /// Currently active stage group id per monitor.
    active: HashMap<isize, u64>,
    /// Windows tucked by Stage Manager itself (so disabling Stage Manager restores them cleanly).
    tucked_by_us: Vec<isize>,
    next_id: u64,
    clock: u64,
}

impl StageManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    fn is_excluded(app_id: &str, excluded: &[String]) -> bool {
        !app_id.is_empty() && excluded.iter().any(|e| e.eq_ignore_ascii_case(app_id))
    }

    pub fn active_group_id(&self, monitor: isize) -> Option<u64> {
        self.active.get(&monitor).copied()
    }

    pub fn active_group(&self, monitor: isize) -> Option<&StageGroup> {
        let gid = self.active.get(&monitor)?;
        self.groups.iter().find(|g| g.id == *gid)
    }

    pub fn group(&self, group_id: u64) -> Option<&StageGroup> {
        self.groups.iter().find(|g| g.id == group_id)
    }

    /// Up to `MAX_STRIP_GROUPS` (5) most-recently-used inactive groups on `monitor`.
    pub fn strip_groups(&self, monitor: isize) -> Vec<&StageGroup> {
        let active_id = self.active.get(&monitor).copied();
        let mut list: Vec<&StageGroup> = self.groups.iter().filter(|g| g.monitor == monitor && Some(g.id) != active_id && !g.windows.is_empty()).collect();
        list.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| b.id.cmp(&a.id)));
        list.truncate(MAX_STRIP_GROUPS);
        list
    }

    /// Synchronize tracked groups with the live list of open windows.
    /// - Removes closed or excluded windows and prunes empty groups.
    /// - Migrates windows that moved to a different monitor.
    /// - Places brand-new windows into a matching same-app group on that monitor, or a new stage.
    pub fn sync_windows(&mut self, wins: &[StageWindow], excluded: &[String]) {
        let live: HashMap<isize, &StageWindow> = wins.iter().filter(|w| !Self::is_excluded(&w.app_id, excluded)).map(|w| (w.hwnd, w)).collect();

        // 1. Prune closed/excluded windows and windows that moved to another monitor.
        let mut moved: Vec<isize> = Vec::new();
        for g in &mut self.groups {
            g.windows.retain(|&h| match live.get(&h) {
                Some(w) if w.monitor == g.monitor => true,
                Some(_) => {
                    moved.push(h);
                    false
                }
                None => false,
            });
            if !g.windows.contains(&g.last_active) {
                g.last_active = g.windows.first().copied().unwrap_or(0);
            }
        }
        self.groups.retain(|g| !g.windows.is_empty());
        self.tucked_by_us.retain(|h| live.contains_key(h));

        // Ensure active pointers still reference valid groups on the right monitor.
        self.active.retain(|&mon, &mut gid| self.groups.iter().any(|g| g.id == gid && g.monitor == mon));

        // 2. Register any newly seen or monitor-migrated window.
        for w in wins {
            if !live.contains_key(&w.hwnd) {
                continue;
            }
            if self.groups.iter().any(|g| g.windows.contains(&w.hwnd)) {
                continue;
            }
            // Prefer joining an existing group on the same monitor that already contains this app.
            let same_app = !w.app_id.is_empty()
                && self
                    .groups
                    .iter()
                    .position(|g| g.monitor == w.monitor && g.windows.iter().any(|h| live.get(h).is_some_and(|lw| lw.app_id.eq_ignore_ascii_case(&w.app_id))))
                    .map(|idx| {
                        let ts = self.tick();
                        let g = &mut self.groups[idx];
                        g.windows.push(w.hwnd);
                        if !w.minimized {
                            g.last_active = w.hwnd;
                            g.last_used = ts;
                        }
                    })
                    .is_some();
            if same_app {
                continue;
            }
            let id = self.alloc_id();
            let ts = self.tick();
            self.groups.push(StageGroup { id, monitor: w.monitor, windows: vec![w.hwnd], last_active: w.hwnd, last_used: ts });
            // If this monitor has no active stage yet and the window is visible, make it active.
            if !w.minimized && !self.active.contains_key(&w.monitor) {
                self.active.insert(w.monitor, id);
            }
        }

        // If a monitor's active group closed, promote the most recent remaining visible group (if any).
        let mons: Vec<isize> = self.groups.iter().map(|g| g.monitor).collect();
        for mon in mons {
            if !self.active.contains_key(&mon) {
                if let Some(best) = self.groups.iter().filter(|g| g.monitor == mon && g.windows.iter().any(|h| live.get(h).is_some_and(|w| !w.minimized))).max_by_key(|g| g.last_used).map(|g| g.id) {
                    self.active.insert(mon, best);
                }
            }
        }
    }

    /// Activate Stage Manager on current windows: keep the focused window's group on center stage
    /// on each monitor, and tuck every other non-minimized window safely onto the strip.
    pub fn engage(&mut self, wins: &[StageWindow], focused: isize, excluded: &[String]) -> StageActions {
        self.sync_windows(wins, excluded);
        let mut fx = StageActions::default();
        // If `focused` belongs to a group, make that group active on its monitor.
        if let Some(idx) = self.groups.iter().position(|g| g.windows.contains(&focused)) {
            let (gid, mon) = (self.groups[idx].id, self.groups[idx].monitor);
            let ts = self.tick();
            self.groups[idx].last_active = focused;
            self.groups[idx].last_used = ts;
            self.active.insert(mon, gid);
        }
        let live_visible: HashMap<isize, bool> = wins.iter().map(|w| (w.hwnd, !w.minimized)).collect();
        for g in &self.groups {
            let is_active = self.active.get(&g.monitor).copied() == Some(g.id);
            if !is_active {
                for &h in &g.windows {
                    if live_visible.get(&h).copied().unwrap_or(false) {
                        fx.tuck.push(h);
                        if !self.tucked_by_us.contains(&h) {
                            self.tucked_by_us.push(h);
                        }
                    }
                }
            }
        }
        fx
    }

    /// Called when an external window gains foreground focus while Stage Manager is active.
    /// Automatically switches that window's stage to center stage and tucks the previous stage.
    pub fn on_focus(&mut self, hwnd: isize, wins: &[StageWindow], excluded: &[String]) -> StageActions {
        self.sync_windows(wins, excluded);
        let Some(idx) = self.groups.iter().position(|g| g.windows.contains(&hwnd)) else {
            return StageActions::default();
        };
        let (gid, mon) = (self.groups[idx].id, self.groups[idx].monitor);
        if self.active.get(&mon).copied() == Some(gid) {
            let ts = self.tick();
            self.groups[idx].last_active = hwnd;
            self.groups[idx].last_used = ts;
            return StageActions::default();
        }
        let mut fx = self.switch_to_inner(mon, gid, Some(hwnd));
        // `hwnd` already has focus; only restore its sibling windows in the group.
        fx.restore.retain(|&h| h != hwnd);
        fx.focus = None;
        fx
    }

    /// 1-click switch to `group_id` on `monitor`: tucks previous active stage and restores every window in `group_id`.
    pub fn switch_to(&mut self, monitor: isize, group_id: u64) -> StageActions {
        self.switch_to_inner(monitor, group_id, None)
    }

    fn switch_to_inner(&mut self, monitor: isize, group_id: u64, prefer_focus: Option<isize>) -> StageActions {
        let mut fx = StageActions::default();
        let Some(target_idx) = self.groups.iter().position(|g| g.id == group_id && g.monitor == monitor) else {
            return fx;
        };
        let prev_id = self.active.get(&monitor).copied();
        if prev_id == Some(group_id) {
            let focus = prefer_focus.unwrap_or(self.groups[target_idx].last_active);
            fx.focus = (focus != 0).then_some(focus);
            return fx;
        }

        // Tuck every window in the previous active stage on this monitor.
        if let Some(pid) = prev_id {
            if let Some(prev) = self.groups.iter().find(|g| g.id == pid) {
                for &h in &prev.windows {
                    fx.tuck.push(h);
                    if !self.tucked_by_us.contains(&h) {
                        self.tucked_by_us.push(h);
                    }
                }
            }
        }

        // Activate target group and restore all windows bundled in it.
        let ts = self.tick();
        let g = &mut self.groups[target_idx];
        if let Some(pf) = prefer_focus {
            if g.windows.contains(&pf) {
                g.last_active = pf;
            }
        }
        g.last_used = ts;
        let focus = if g.last_active != 0 { g.last_active } else { g.windows.first().copied().unwrap_or(0) };
        fx.restore = g.windows.clone();
        fx.focus = (focus != 0).then_some(focus);
        self.tucked_by_us.retain(|h| !fx.restore.contains(h));
        self.active.insert(monitor, group_id);
        fx
    }

    /// Drag from left strip into center stage (or `Shift + click`): merges all windows of `group_id`
    /// into the currently active stage on `monitor` so they stay bundled together!
    pub fn merge_into_active(&mut self, monitor: isize, group_id: u64) -> StageActions {
        let mut fx = StageActions::default();
        let Some(active_id) = self.active.get(&monitor).copied() else {
            return self.switch_to(monitor, group_id);
        };
        if active_id == group_id {
            return fx;
        }
        let Some(src_pos) = self.groups.iter().position(|g| g.id == group_id && g.monitor == monitor) else {
            return fx;
        };
        let src = self.groups.remove(src_pos);
        let Some(dst) = self.groups.iter_mut().find(|g| g.id == active_id && g.monitor == monitor) else {
            // Shouldn't happen, but recover safely by reinserting.
            self.groups.push(src);
            return fx;
        };
        let focus = if src.last_active != 0 { src.last_active } else { src.windows.first().copied().unwrap_or(0) };
        for h in &src.windows {
            if !dst.windows.contains(h) {
                dst.windows.push(*h);
            }
        }
        if focus != 0 {
            dst.last_active = focus;
        }
        dst.last_used = self.clock.saturating_add(1);
        self.clock = dst.last_used;
        fx.restore = src.windows;
        fx.focus = (focus != 0).then_some(focus);
        self.tucked_by_us.retain(|h| !fx.restore.contains(h));
        fx
    }

    /// Split a single window out of a multi-window active stage back onto the left strip.
    pub fn split_window(&mut self, hwnd: isize) -> StageActions {
        let mut fx = StageActions::default();
        let Some(pos) = self.groups.iter().position(|g| g.windows.contains(&hwnd)) else {
            return fx;
        };
        if self.groups[pos].windows.len() <= 1 {
            return fx;
        }
        let mon = self.groups[pos].monitor;
        self.groups[pos].windows.retain(|&h| h != hwnd);
        if self.groups[pos].last_active == hwnd {
            self.groups[pos].last_active = self.groups[pos].windows.first().copied().unwrap_or(0);
        }
        let new_id = self.alloc_id();
        let ts = self.tick();
        self.groups.push(StageGroup { id: new_id, monitor: mon, windows: vec![hwnd], last_active: hwnd, last_used: ts });
        fx.tuck.push(hwnd);
        if !self.tucked_by_us.contains(&hwnd) {
            self.tucked_by_us.push(hwnd);
        }
        fx
    }

    /// Turn Stage Manager OFF: return all windows tucked by Stage Manager so they can be restored cleanly.
    pub fn disengage(&mut self) -> Vec<isize> {
        let out = std::mem::take(&mut self.tucked_by_us);
        self.groups.clear();
        self.active.clear();
        out
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    fn win(hwnd: isize, app: &str, monitor: isize, minimized: bool) -> StageWindow {
        StageWindow { hwnd, app_id: app.into(), monitor, minimized, rect: rect(300.0, 100.0, 1000.0, 700.0) }
    }

    #[test]
    fn drag_or_shift_click_merges_two_apps_and_keeps_them_bundled_on_switch() {
        let mut sm = StageManager::new();
        let wins = vec![win(1, "vscode", 1, false), win(2, "brave", 1, false), win(3, "discord", 1, false)];
        let fx = sm.engage(&wins, 1, &[]);
        assert_eq!(fx.tuck, vec![2, 3]);
        assert_eq!(sm.strip_groups(1).len(), 2);

        // Drag Brave (hwnd 2) from the left strip into the active VS Code stage!
        let brave_gid = sm.strip_groups(1).iter().find(|g| g.windows.contains(&2)).unwrap().id;
        let mfx = sm.merge_into_active(1, brave_gid);
        assert_eq!(mfx.restore, vec![2]);
        assert_eq!(mfx.focus, Some(2));
        assert!(mfx.tuck.is_empty());
        // Active group now bundles BOTH VS Code (1) and Brave (2)!
        let active = sm.active_group(1).unwrap();
        assert_eq!(active.windows, vec![1, 2]);
        // Only Discord (3) remains on the left strip.
        assert_eq!(sm.strip_groups(1).len(), 1);

        // Click Discord (3) on the left strip -> BOTH VS Code and Brave tuck together into one group!
        let disc_gid = sm.strip_groups(1)[0].id;
        let sfx = sm.switch_to(1, disc_gid);
        assert_eq!(sfx.tuck, vec![1, 2]);
        assert_eq!(sfx.restore, vec![3]);
        assert_eq!(sfx.focus, Some(3));

        // Click the bundled VS Code + Brave card on the strip -> BOTH come back together!
        let bundle_gid = sm.strip_groups(1)[0].id;
        let bfx = sm.switch_to(1, bundle_gid);
        assert_eq!(bfx.tuck, vec![3]);
        assert_eq!(bfx.restore, vec![1, 2]);
        assert_eq!(bfx.focus, Some(2));
    }

    #[test]
    fn split_window_and_disengage_restore_cleanly() {
        let mut sm = StageManager::new();
        let wins = vec![win(10, "a", 1, false), win(20, "b", 1, false)];
        sm.engage(&wins, 10, &[]);
        let b_gid = sm.strip_groups(1)[0].id;
        sm.merge_into_active(1, b_gid);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![10, 20]);

        let sp = sm.split_window(20);
        assert_eq!(sp.tuck, vec![20]);
        assert_eq!(sm.active_group(1).unwrap().windows, vec![10]);
        assert_eq!(sm.strip_groups(1).len(), 1);

        let restored = sm.disengage();
        assert_eq!(restored, vec![20]);
        assert!(sm.strip_groups(1).is_empty());
    }

    #[test]
    fn auto_hide_detects_left_and_right_strip_occlusion() {
        let mon = rect(0.0, 0.0, 1920.0, 1080.0);
        let centered = [rect(240.0, 80.0, 1440.0, 900.0)];
        let covering_left = [rect(0.0, 0.0, 1920.0, 1040.0)];
        assert!(!strip_occluded(StageHide::Auto, StageSide::Left, mon, 180.0, &centered));
        assert!(strip_occluded(StageHide::Auto, StageSide::Left, mon, 180.0, &covering_left));
        assert!(!strip_occluded(StageHide::Always, StageSide::Left, mon, 180.0, &covering_left));
        assert!(strip_occluded(StageHide::EdgeOnly, StageSide::Left, mon, 180.0, &centered));
    }

    #[test]
    fn fuzz_10000_random_stage_events_never_duplicates_or_orphans_windows() {
        let mut seed = 0x57A6_E001u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            seed
        };
        let mut sm = StageManager::new();
        let mut live: Vec<StageWindow> = (1..=8).map(|i| win(i, &format!("app{}", i % 5), (i % 2) + 1, false)).collect();
        sm.engage(&live, 1, &["excluded_app".into()]);

        for _ in 0..10_000 {
            match (next() % 7) as u8 {
                0 => {
                    let h = ((next() % 12) + 1) as isize;
                    if !live.iter().any(|w| w.hwnd == h) {
                        live.push(win(h, &format!("app{}", h % 5), ((next() % 2) + 1) as isize, false));
                    }
                    sm.sync_windows(&live, &[]);
                }
                1 => {
                    if live.len() > 1 {
                        let idx = (next() as usize) % live.len();
                        live.remove(idx);
                        sm.sync_windows(&live, &[]);
                    }
                }
                2 => {
                    if !live.is_empty() {
                        let h = live[(next() as usize) % live.len()].hwnd;
                        let _ = sm.on_focus(h, &live, &[]);
                    }
                }
                3 => {
                    let mon = ((next() % 2) + 1) as isize;
                    let gids: Vec<u64> = sm.strip_groups(mon).iter().map(|g| g.id).collect();
                    if let Some(&gid) = gids.first() {
                        let _ = sm.switch_to(mon, gid);
                    }
                }
                4 => {
                    let mon = ((next() % 2) + 1) as isize;
                    let gids: Vec<u64> = sm.strip_groups(mon).iter().map(|g| g.id).collect();
                    if let Some(&gid) = gids.first() {
                        let _ = sm.merge_into_active(mon, gid);
                    }
                }
                5 => {
                    if !live.is_empty() {
                        let h = live[(next() as usize) % live.len()].hwnd;
                        let _ = sm.split_window(h);
                    }
                }
                _ => {
                    // Move a window to the other monitor.
                    if !live.is_empty() {
                        let idx = (next() as usize) % live.len();
                        live[idx].monitor = if live[idx].monitor == 1 { 2 } else { 1 };
                        sm.sync_windows(&live, &[]);
                    }
                }
            }
            // Invariant: every tracked hwnd appears in AT MOST ONE group and exists in `live`.
            let mut seen = std::collections::HashSet::new();
            for g in &sm.groups {
                assert!(!g.windows.is_empty());
                for &h in &g.windows {
                    assert!(seen.insert(h), "duplicate window {h} across groups");
                    assert!(live.iter().any(|w| w.hwnd == h), "closed window {h} still tracked");
                }
            }
        }
    }
}
