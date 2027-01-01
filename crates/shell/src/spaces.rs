//! Saving a workspace, and bringing one back: what is open moves to its place, what is not is started
//! and goes there once its window has come.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::state::*;
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::spaces::{assign, fresh_name, Kept, Screen, Space, SpaceStage, SpaceStageGroup};
use smooth_platform::{apps, util, wins};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// How long to wait for windows that do not come.
const PATIENCE: Duration = Duration::from_secs(35);
/// Programs that had several windows often open them all by themselves, so the next is asked for after a brief pause.
const AGAIN: Duration = Duration::from_millis(1500);
/// Fast settle tick while locking already-open windows into place.
const LOOK_FAST: u64 = 80;
/// Poll tick while waiting for newly launched apps to open.
const LOOK_LAUNCH: u64 = 180;
/// Max settle checks for already-open windows (early-exits on the first check once bounds match).
const PASSES_OPEN: u8 = 4;
/// Newly launched apps sometimes override their own startup rect, so verify them a bit longer.
const PASSES_NEW: u8 = 8;

pub struct Bringing {
    space: Space,
    pub(crate) stage: Option<SpaceStage>,
    desktop: wins::DesktopId,
    got: Vec<Option<isize>>,
    asked: HashMap<String, (usize, Instant)>,
    /// `hwnd -> (remaining_passes, was_already_open)`
    settling: HashMap<isize, (u8, bool)>,
    /// Windows whose DWM transitions we temporarily disabled during the restore burst.
    suppressed: HashSet<isize>,
    /// Initial snapshot of windows present when `space_open` began so `space_hide_others` never minimizes newly opened user apps.
    initial_wins: HashSet<isize>,
    /// Small on the side of StageFlow, which is open all the same.
    strip: HashSet<isize>,
    refused: Vec<String>,
    failed_launch: HashSet<String>,
    hid_others: u8,
    /// Apps that were asked to close. They are not put away as well: one of them may have a question.
    closing: Option<HashSet<isize>>,
    raised_open: bool,
    until: Instant,
}
impl Drop for Bringing {
    fn drop(&mut self) {
        for h in self.suppressed.drain() {
            wins::set_transitions_disabled(h, false);
        }
    }
}

/// Active split-pair restore state using the exact same visible-frame settle & Z-stacking flow as Workspaces.
pub struct PairRestore {
    back: (isize, smooth_core::Rect),
    front: (isize, smooth_core::Rect),
    passes_left: u8,
    suppressed: HashSet<isize>,
}
impl Drop for PairRestore {
    fn drop(&mut self) {
        for h in self.suppressed.drain() {
            wins::set_transitions_disabled(h, false);
        }
    }
}

fn screens() -> Vec<Screen> {
    util::monitors()
        .into_iter()
        .map(|m| {
            let (work, device_id) = util::monitor_details(&m);
            Screen { name: m.name, device_id, at: rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), work, primary: m.primary }
        })
        .collect()
}

impl App {
    fn open_now(&self) -> Vec<Kept> {
        let monitors = util::monitors();
        let details: Vec<(smooth_core::Rect, String)> = monitors.iter().map(util::monitor_details).collect();
        let kept = |w: &wins::Win| {
            // What fills the screen is a game or a video, and neither is a place to come back to.
            // The settings are no part of it either.
            if w.hwnd == self.st.desk || w.minimized || wins::fullscreen(w.hwnd).is_some() || wins::is_topmost(w.hwnd) {
                return None;
            }
            let app = self.st.owner.get(&w.hwnd).map(|s| s.trim()).unwrap_or("");
            let exe = w.exe.trim();
            if app.is_empty() && exe.is_empty() {
                return None;
            }
            let slot = monitors.iter().position(|m| m.id == w.monitor)?;
            let m = &monitors[slot];
            let (work, device_id) = &details[slot];
            let on = Screen { name: m.name.clone(), device_id: device_id.clone(), at: rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), work: *work, primary: m.primary };
            let (place, maximized) = wins::place_of(w.hwnd)?;
            let visible = if maximized { place } else { wins::visible_frame(w.hwnd).unwrap_or(place) };
            let primary_id = if !app.is_empty() { app } else { exe };
            Some(Kept::new(primary_id, &w.title, place, maximized, &on).with_exe(exe).with_visible(visible, &on, slot))
        };
        self.st.wins.iter().filter_map(kept).enumerate().map(|(idx, k)| k.with_z_order(idx as u32)).collect()
    }
    fn open_now_with_stage(&self) -> (Vec<Kept>, Option<SpaceStage>) {
        if !self.st.cfg.bar.stage.enabled {
            return (self.open_now(), None);
        }
        let monitors = util::monitors();
        let details: Vec<(smooth_core::Rect, String)> = monitors.iter().map(util::monitor_details).collect();
        let screen_at = |slot: usize| {
            let m = &monitors[slot];
            let (work, device_id) = &details[slot];
            Screen { name: m.name.clone(), device_id: device_id.clone(), at: rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), work: *work, primary: m.primary }
        };

        let mut out_windows: Vec<Kept> = Vec::new();
        let mut hwnd_to_idx: HashMap<isize, usize> = HashMap::new();
        let mut stage_groups: Vec<SpaceStageGroup> = Vec::new();

        for sg in self.stage_mgr.snapshot_current_desktop() {
            for &h in sg.windows.iter().rev() {
                let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) else { continue };
                let is_offscreen = self.stage_offscreen.contains_key(&h);
                if !w.minimized && !is_offscreen && (wins::fullscreen(h).is_some() || wins::is_topmost(h)) {
                    continue;
                }
                let app = self.st.owner.get(&h).map(|s| s.trim()).unwrap_or("");
                let exe = w.exe.trim();
                if app.is_empty() && exe.is_empty() {
                    continue;
                }
                let target_mon = self.stage_offscreen.get(&h).map(|&(m, _, _)| m).unwrap_or(w.monitor);
                let Some(slot) = monitors.iter().position(|m| m.id == target_mon).or_else(|| monitors.iter().position(|m| m.id == sg.monitor)) else {
                    continue;
                };
                let on = screen_at(slot);
                let work_r = on.work_area();
                let (vis, maximized, place) = if let Some(&(_, off_vis, off_max)) = self.stage_offscreen.get(&h) {
                    (off_vis, off_max, off_vis)
                } else if !w.minimized && !wins::is_parked_offscreen(h) {
                    let Some((vis_r, max)) = wins::frame_info(h).or_else(|| wins::place_of(h)) else { continue };
                    let place_r = wins::place_of(h).map(|(p, _)| p).unwrap_or(vis_r);
                    (vis_r, max, place_r)
                } else if let Some(gm) = self.stage_mgr.remembered_geometry(h) {
                    (gm.rect, gm.maximized, gm.rect)
                } else {
                    let (r, max) = wins::target_restore_rect(h, work_r);
                    (r, max, r)
                };
                let primary_id = if !app.is_empty() { app } else { exe };
                let idx = out_windows.len();
                out_windows.push(Kept::new(primary_id, &w.title, place, maximized, &on).with_exe(exe).with_visible(vis, &on, slot).with_z_order(idx as u32));
                hwnd_to_idx.insert(h, idx);
            }
            let win_indices: Vec<usize> = sg.windows.iter().filter_map(|h| hwnd_to_idx.get(h).copied()).collect();
            if !win_indices.is_empty() {
                let active_window = hwnd_to_idx.get(&sg.last_active).copied().or_else(|| win_indices.last().copied());
                stage_groups.push(SpaceStageGroup { windows: win_indices, active_window, active: sg.is_active, last_used: sg.last_used, parked_to_bar: sg.parked_to_bar });
            }
        }

        // Also include remaining visible non-managed windows (e.g. on disabled monitors or excluded apps,
        // or when StageFlow has not engaged on the current desktop yet).
        let mut fallback_stage_wins: Vec<(usize, isize, String, bool)> = Vec::new();
        for w in &self.st.wins {
            if hwnd_to_idx.contains_key(&w.hwnd) {
                continue;
            }
            if w.hwnd == self.st.desk || w.minimized || wins::fullscreen(w.hwnd).is_some() || wins::is_topmost(w.hwnd) {
                continue;
            }
            let app = self.st.owner.get(&w.hwnd).map(|s| s.trim()).unwrap_or("");
            let exe = w.exe.trim();
            if app.is_empty() && exe.is_empty() {
                continue;
            }
            let Some(slot) = monitors.iter().position(|m| m.id == w.monitor) else { continue };
            let on = screen_at(slot);
            let Some((place, maximized)) = wins::place_of(w.hwnd) else { continue };
            let visible = if maximized { place } else { wins::visible_frame(w.hwnd).unwrap_or(place) };
            let primary_id = if !app.is_empty() { app } else { exe };
            let idx = out_windows.len();
            out_windows.push(Kept::new(primary_id, &w.title, place, maximized, &on).with_exe(exe).with_visible(visible, &on, slot).with_z_order(idx as u32));
            let mon_enabled = !self.st.cfg.bar.stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&on.name));
            let excluded = self.st.cfg.bar.stage.excluded.iter().any(|e| e.eq_ignore_ascii_case(primary_id));
            if stage_groups.is_empty() && mon_enabled && !excluded {
                fallback_stage_wins.push((idx, w.monitor, primary_id.to_string(), w.hwnd == self.st.active));
            }
        }

        if stage_groups.is_empty() && !fallback_stage_wins.is_empty() {
            let by_app = self.st.cfg.bar.stage.grouping == smooth_core::config::StageGrouping::ByApp;
            let mut rank = 0u64;
            let mut keys: Vec<(isize, String)> = Vec::new();
            for (idx, mon, app_id, is_focused) in fallback_stage_wins.into_iter().rev() {
                rank += 1;
                let existing = if by_app { keys.iter().position(|(m, a)| *m == mon && a.eq_ignore_ascii_case(&app_id)) } else { None };
                if let Some(pos) = existing {
                    let g = &mut stage_groups[pos];
                    g.windows.push(idx);
                    g.active_window = Some(idx);
                    g.last_used = rank;
                    if is_focused {
                        g.active = true;
                    }
                } else {
                    keys.push((mon, app_id));
                    stage_groups.push(SpaceStageGroup { windows: vec![idx], active_window: Some(idx), active: is_focused, last_used: rank, parked_to_bar: false });
                }
            }
            // Ensure each monitor represented in `stage_groups` has at least one active center-stage group.
            let mut mons_with_active = HashSet::new();
            for (g, &(mon, _)) in stage_groups.iter().zip(&keys) {
                if g.active {
                    mons_with_active.insert(mon);
                }
            }
            let mut best_per_mon: HashMap<isize, (usize, u64)> = HashMap::new();
            for (pos, (g, &(mon, _))) in stage_groups.iter().zip(&keys).enumerate() {
                if !mons_with_active.contains(&mon) && best_per_mon.get(&mon).is_none_or(|&(_, lu)| g.last_used > lu) {
                    best_per_mon.insert(mon, (pos, g.last_used));
                }
            }
            for (_, (pos, _)) in best_per_mon {
                stage_groups[pos].active = true;
            }
            stage_groups.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| b.last_used.cmp(&a.last_used)));
        }

        (out_windows, Some(SpaceStage { enabled: true, groups: stage_groups }))
    }
    pub fn spaces_changed(&mut self) {
        self.unsaved.spaces = true;
        self.after(Tick::Save, 300);
        self.dirty |= topic::VIEW | topic::LISTS;
    }
    pub fn space_save(&mut self, name: &str) {
        self.windows();
        let (windows, stage) = self.open_now_with_stage();
        if windows.is_empty() {
            return self.say(tr("There is no window to save"), tr("Open and arrange your apps first."));
        }
        let clean = name.trim();
        let name = if clean.is_empty() { fresh_name(tr("Workspace"), &self.st.spaces) } else { clean.to_string() };
        let id = self.st.spaces.iter().map(|s| s.id).max().unwrap_or(0).wrapping_add(1).max(1);
        self.st.spaces.push(Space { id, name, windows, stage });
        self.st.space_now = Some(id);
        self.spaces_changed();
    }
    pub fn space_update(&mut self, id: u64) {
        self.windows();
        let (windows, stage) = self.open_now_with_stage();
        if windows.is_empty() {
            return self.say(tr("There is no window to save"), tr("Open and arrange your apps first."));
        }
        if let Some(s) = self.st.spaces.iter_mut().find(|s| s.id == id) {
            s.windows = windows;
            s.stage = stage;
            let name = s.name.clone();
            self.st.space_now = Some(id);
            self.say(&name, tr("Now remembers what is open"));
            self.spaces_changed();
        }
    }
    pub fn space_rename(&mut self, id: Option<u64>) {
        (self.st.space_edit, self.st.space_doomed) = (id, None);
        if let Some(s) = id.and_then(|id| self.st.spaces.iter().find(|s| s.id == id)) {
            self.st.drafts.insert(Field::SpaceRename, TextBox::new(&s.name));
            self.set_field(Some(Field::SpaceRename));
        } else if self.st.field == Some(Field::SpaceRename) {
            self.set_field(None);
        }
        self.dirty |= topic::VIEW;
    }
    pub fn space_renamed(&mut self, name: &str) {
        let id = self.st.space_edit.take();
        self.set_field(None);
        let clean = name.trim();
        if let Some(s) = self.st.spaces.iter_mut().find(|s| Some(s.id) == id && !clean.is_empty()) {
            s.name = clean.into();
            self.spaces_changed();
        } else {
            self.dirty |= topic::VIEW;
        }
    }
    /// The first time it only asks.
    pub fn space_delete(&mut self, id: u64, sure: bool) {
        self.st.space_edit = None;
        self.st.space_doomed = (!sure).then_some(id);
        self.dirty |= topic::VIEW;
        if sure {
            if self.bringing.as_ref().is_some_and(|b| b.space.id == id) {
                self.space_cancel();
                self.stage_unfinished();
            }
            self.st.spaces.retain(|s| s.id != id);
            self.st.space_now = self.st.space_now.filter(|n| *n != id);
            self.spaces_changed();
        }
    }
    /// StageFlow was turned on for a workspace that did not come to arranging it.
    pub(crate) fn stage_unfinished(&mut self) {
        if self.st.cfg.bar.stage.enabled && !self.stage_mgr.is_current_desktop_engaged() {
            self.stage_engage();
        }
    }
    /// Cancel an in-progress workspace restore immediately.
    pub fn space_cancel(&mut self) {
        self.bringing = None;
        self.st.space_bringing = None;
        self.cancel(Tick::Spaces);
        self.dirty |= topic::VIEW | topic::LISTS;
    }
    /// Called when a background launch thread reports an app failed to start.
    pub fn space_launch_failed(&mut self, space_id: u64, key: String) {
        if let Some(b) = &mut self.bringing {
            if b.space.id == space_id {
                b.failed_launch.insert(key.to_ascii_lowercase());
                self.later(Tick::Spaces, 10);
            }
        }
    }

    pub fn space_open(&mut self, id: u64) {
        let Some(space) = self.st.spaces.iter().find(|s| s.id == id).cloned() else { return };
        self.way("spaces");
        if space.windows.is_empty() {
            return self.say(&space.name, tr("This workspace has no saved windows"));
        }
        let want_stage = space.stage.as_ref().is_some_and(|s| s.enabled);
        // Before StageFlow is turned off or arranged anew.
        let strip: HashSet<isize> = self.stage_mgr.managed_hwnds().into_iter().filter(|h| self.stage_mgr.is_tucked(*h)).collect();
        let was_stage = !want_stage && self.st.cfg.bar.stage.enabled;
        if want_stage {
            // A switch that is under way would put its windows away after this. And the groups belong to the desktop of now,
            // which StageFlow does not know while it is off.
            self.stage_abort_pending();
            let (cfg, work) = (self.stage_config(), self.stage_work_areas());
            self.stage_mgr.set_desktop(wins::current_desktop_id(), &[], 0, &cfg, &work, false);
            if !self.st.cfg.bar.stage.enabled {
                self.stage_for_workspace = true;
                self.set(|c| c.bar.stage.enabled = true);
            }
        } else if self.st.cfg.bar.stage.enabled {
            // Legacy non-StageFlow workspace — cleanly turn off StageFlow first.
            self.stage_off_for_workspace = true;
            self.set(|c| c.bar.stage.enabled = false);
        }
        self.close(false);
        self.windows_for_switcher();
        self.st.space_now = Some(id);
        let total = space.windows.len();
        self.st.space_bringing = Some((id, 0, total));
        self.dirty |= topic::VIEW | topic::LISTS;
        let got = vec![None; total];
        let initial_wins: HashSet<isize> = self.st.wins.iter().map(|w| w.hwnd).collect();
        let stage = space.stage.clone().filter(|s| s.enabled);
        self.bringing = Some(Bringing {
            space,
            stage,
            desktop: wins::current_desktop_id(),
            got,
            asked: HashMap::new(),
            settling: HashMap::new(),
            suppressed: HashSet::new(),
            initial_wins,
            strip,
            refused: vec![],
            failed_launch: HashSet::new(),
            hid_others: if was_stage { 2 } else { 1 },
            closing: None,
            raised_open: false,
            until: Instant::now() + PATIENCE,
        });
        self.bring();
    }
    /// Ask the apps that have no part in the workspace to close, the way their own X does. What is a game, fills a screen,
    /// stays on top, is minimized or stands on a screen the workspace does not use is left alone, and with StageFlow also
    /// what its rules leave out. Apps in the tray have no window here.
    fn space_close_strangers(&self, b: &Bringing) -> HashSet<isize> {
        let stage = &self.st.cfg.bar.stage;
        let monitors = util::monitors();
        let ruled_out = |w: &wins::Win, app: &str| {
            b.stage.is_some()
                && (stage.excluded.iter().any(|e| e.eq_ignore_ascii_case(app) || e.eq_ignore_ascii_case(&w.exe))
                    || monitors.iter().find(|m| m.id == w.monitor).is_some_and(|m| stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&m.name))))
        };
        let all = screens();
        let used: HashSet<&str> = b.space.windows.iter().filter_map(|k| k.target_screen(&all)).map(|s| s.name.as_str()).collect();
        let here = |w: &wins::Win| monitors.iter().find(|m| m.id == w.monitor).is_none_or(|m| used.contains(m.name.as_str()));
        let owner = |w: &wins::Win| self.st.owner.get(&w.hwnd).map(|s| s.as_str()).unwrap_or("");
        let open: Vec<(isize, &str, &str)> = self
            .st
            .wins
            .iter()
            .filter(|w| b.initial_wins.contains(&w.hwnd) && w.hwnd != self.st.desk && !b.got.contains(&Some(w.hwnd)) && !ruled_out(w, owner(w)))
            .filter(|w| here(w) && (!w.minimized || b.strip.contains(&w.hwnd)))
            .filter(|w| {
                let full = wins::fullscreen(w.hwnd).is_some();
                !full && !wins::listed_game(&w.exe.to_lowercase()) && !wins::is_topmost(w.hwnd) && !smooth_core::anticheat::is_anticheat(&w.exe) && !self.plays(w.hwnd, full).2
            })
            .map(|w| (w.hwnd, owner(w), w.exe.as_str()))
            .collect();
        let out = smooth_core::spaces::strangers(&b.space, &open);
        out.iter().for_each(|h| wins::close(*h));
        out.into_iter().collect()
    }
    /// Another look: place what has come, start what is missing.
    pub fn bring(&mut self) {
        let Some(mut b) = self.bringing.take() else {
            self.st.space_bringing = None;
            return;
        };
        if wins::current_desktop_id() != b.desktop {
            // User switched Virtual Desktops mid-launch — cancel cleanly instead of relaunching duplicates onto the new desktop.
            self.st.space_bringing = None;
            self.cancel(Tick::Spaces);
            self.dirty |= topic::VIEW | topic::LISTS;
            drop(b);
            return;
        }
        if b.stage.is_some() && !self.st.cfg.bar.stage.enabled {
            // User manually turned StageFlow OFF mid-restore: fall back cleanly to normal workspace restore.
            b.stage = None;
            b.raised_open = false;
            for g in &mut b.got {
                if g.is_some_and(wins::is_iconic) {
                    *g = None;
                }
            }
        }
        let first = b.asked.is_empty() && b.got.iter().all(|g| g.is_none());
        let active_indices: HashSet<usize> = b.stage.as_ref().map(|st| st.groups.iter().filter(|g| g.active && !g.parked_to_bar).flat_map(|g| g.windows.iter().copied()).collect()).unwrap_or_default();
        if b.stage.is_some() {
            self.windows_for_switcher();
        } else {
            self.windows();
        }
        // A splash screen or hidden helper window leaves `st.wins` even while its HWND still exists.
        // Release any slot whose window is no longer a live taskbar window.
        let live_wins: HashSet<isize> = self.st.wins.iter().map(|w| w.hwnd).collect();
        b.got.iter_mut().for_each(|g| *g = g.filter(|h| live_wins.contains(h)));
        b.settling.retain(|h, _| b.got.contains(&Some(*h)));

        let missing: Vec<usize> = (0..b.got.len()).filter(|i| b.got[*i].is_none()).collect();
        let wanted: Vec<Kept> = missing.iter().map(|i| b.space.windows[*i].clone()).collect();
        let st = &self.st;
        let open: Vec<_> = st
            .wins
            .iter()
            .filter(|w| w.hwnd != st.desk && !b.got.contains(&Some(w.hwnd)))
            .map(|w| {
                let owner = st.owner.get(&w.hwnd).map(|s| s.as_str()).unwrap_or("");
                (w.hwnd, owner, w.exe.as_str(), w.title.as_str())
            })
            .collect();
        let screens = screens();
        let mut fresh = vec![];
        // From the back, so that the first one ends up on top.
        for (i, h) in missing.into_iter().zip(assign(&wanted, &open)).rev() {
            let Some(h) = h else { continue };
            b.got[i] = Some(h);
            let k = &b.space.windows[i];
            let stage_parked = b.stage.is_some() && !active_indices.contains(&i);
            if stage_parked && wins::is_iconic(h) {
                if !k.maximized {
                    if let Some((r, true)) = k.place_visible(&screens) {
                        let _ = wins::set_minimized_placement(h, r, Some((7, 0, 7, 7)));
                    }
                }
                continue;
            }
            if b.suppressed.insert(h) {
                wins::set_transitions_disabled(h, true);
            }
            if !stage_parked && b.stage.is_some() {
                self.stage_offscreen.remove(&h);
            }
            let already_ok = k.place_visible(&screens).is_some_and(|(r, vis)| wins::is_in_place(h, r, vis, k.maximized));
            let placed = already_ok || k.place_visible(&screens).is_none_or(|(r, vis)| if vis { wins::put_visible(h, r, k.maximized) } else { wins::put(h, r, k.maximized) });
            if placed {
                // Already-open windows that already match need zero extra settle passes; otherwise run
                // fast 80 ms early-exit checks so split-screen / un-maximizing / cross-DPI windows lock smoothly.
                if !already_ok || !first {
                    b.settling.insert(h, (if first { PASSES_OPEN } else { PASSES_NEW }, first));
                }
                fresh.push(h);
                if !stage_parked {
                    wins::raise(h);
                }
            } else {
                let id = k.identity().to_string();
                if !b.refused.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                    b.refused.push(id);
                }
            }
        }
        if b.closing.is_none() {
            b.closing = Some(if self.st.cfg.bar.space_close_others && !self.run.hands_off { self.space_close_strangers(&b) } else { HashSet::new() });
        }
        // Optionally minimize unrelated windows from the initial snapshot (once normally, or twice when
        // disengaging StageFlow so async-restored tucked windows are caught — never minimizing newly opened user apps).
        // When restoring a StageFlow workspace, defer hiding unrelated windows to `apply_workspace_stage` so
        // `tucked_by_us` and `parked_to_bar` track them properly.
        if self.st.cfg.bar.space_hide_others && !self.run.hands_off && b.stage.is_none() && b.hid_others > 0 {
            b.hid_others -= 1;
            let claimed: HashSet<isize> = b.got.iter().flatten().copied().collect();
            for w in &self.st.wins {
                let asked = b.closing.as_ref().is_some_and(|c| c.contains(&w.hwnd));
                if !asked && !w.minimized && b.initial_wins.contains(&w.hwnd) && w.hwnd != self.st.desk && !claimed.contains(&w.hwnd) && wins::fullscreen(w.hwnd).is_none() && !wins::is_topmost(w.hwnd)
                {
                    if b.suppressed.insert(w.hwnd) {
                        wins::set_transitions_disabled(w.hwnd, true);
                    }
                    wins::minimize_quiet(w.hwnd);
                }
            }
        }
        for (i, h) in b.got.iter().enumerate().filter_map(|(i, g)| Some((i, (*g)?))) {
            let Some((left, already_open)) = b.settling.get_mut(&h).filter(|_| !fresh.contains(&h)) else { continue };
            let target = b.space.windows[i].place_visible(&screens);
            let matched = target.is_some_and(|(r, vis)| wins::is_in_place(h, r, vis, b.space.windows[i].maximized));
            if *already_open && matched {
                b.settling.remove(&h);
                continue;
            }
            *left -= 1;
            if *left == 0 {
                b.settling.remove(&h);
            }
            if !matched {
                if let Some((r, vis)) = target {
                    if vis {
                        wins::settle_visible(h, r, b.space.windows[i].maximized);
                    } else {
                        wins::settle(h, r, b.space.windows[i].maximized);
                    }
                }
            }
        }
        if first && b.settling.is_empty() && !b.raised_open && !self.run.hands_off {
            b.raised_open = true;
            let stack: Vec<isize> = b.got.iter().enumerate().filter(|(i, _)| b.stage.is_none() || active_indices.contains(i)).filter_map(|(_, g)| *g).rev().collect();
            wins::bring_stack_to_front(&stack);
        } else if first {
            if let Some(h) = b.got.iter().enumerate().filter(|(i, _)| b.stage.is_none() || active_indices.contains(i)).filter_map(|(_, g)| *g).next().filter(|_| !self.run.hands_off) {
                wins::front(h);
            }
        }

        // Collect unique missing apps `(identity_key, app, exe)`.
        let mut short: Vec<(String, String, String)> = vec![];
        for (k, _) in b.space.windows.iter().zip(&b.got).filter(|(_, g)| g.is_none()) {
            let key = k.identity().to_ascii_lowercase();
            if !key.is_empty() && !short.iter().any(|x| x.0 == key) {
                short.push((key, k.app.clone(), k.exe.clone()));
            }
        }
        let mut waiting_on_launch = false;
        for (key, app, exe) in &short {
            if b.failed_launch.contains(key) {
                continue;
            }
            waiting_on_launch = true;
            let need = b.space.windows.iter().zip(&b.got).filter(|(k, g)| k.identity().eq_ignore_ascii_case(key) && g.is_none()).count();
            let had = b.space.windows.iter().filter(|k| k.identity().eq_ignore_ascii_case(key)).count();
            let (times, last) = b.asked.get(key).copied().unwrap_or((had - need, Instant::now() - AGAIN));
            if times < had && last.elapsed() >= AGAIN {
                b.asked.insert(key.clone(), (times + 1, Instant::now()));
                let primary = if !app.is_empty() { app.clone() } else { exe.clone() };
                self.starts(&primary);
                let (link, space_id, key_c, app_c, exe_c, extra_win) = (self.link.clone(), b.space.id, key.clone(), app.clone(), exe.clone(), times >= 1);
                util::thread("launch", move || {
                    let ok = if extra_win {
                        apps::launch_new_window(&app_c, &exe_c)
                    } else {
                        (!app_c.is_empty() && apps::launch(&app_c, false)) || (!exe_c.is_empty() && !exe_c.eq_ignore_ascii_case(&app_c) && apps::launch(&exe_c, false))
                    };
                    if !ok {
                        link.send(Msg::SpaceLaunchFailed(space_id, key_c));
                    }
                });
            }
        }

        // If already-open windows just finished settling while other apps are still launching, raise them right away.
        if !b.raised_open && b.settling.is_empty() && !b.got.iter().all(|g| g.is_none()) && !self.run.hands_off {
            b.raised_open = true;
            let stack: Vec<isize> = b.got.iter().enumerate().filter(|(i, _)| b.stage.is_none() || active_indices.contains(i)).filter_map(|(_, g)| *g).rev().collect();
            wins::bring_stack_to_front(&stack);
        }

        let placed = b.got.iter().filter(|g| g.is_some()).count();
        let total = b.got.len();
        let done = (!waiting_on_launch && b.settling.is_empty()) || Instant::now() > b.until;
        if done {
            if b.stage.is_some() && !self.st.cfg.bar.stage.enabled {
                b.stage = None;
            }
            self.st.space_bringing = None;
            self.dirty |= topic::VIEW | topic::LISTS;
            let stage_snap = b.stage.take();
            let got = std::mem::take(&mut b.got);
            let space_windows = std::mem::take(&mut b.space.windows);
            let refused = std::mem::take(&mut b.refused);
            if stage_snap.is_none() && !self.run.hands_off {
                // Re-stack in saved back-to-front order using `bring_stack_to_front` (which transfers foreground
                // as it walks back-to-front so BOTH sides of a split screen reliably rise above any background
                // maximized window — unlike `SWP_NOACTIVATE` which Windows 11 ignores behind the foreground window!).
                let stack: Vec<isize> = got.iter().flatten().rev().copied().collect();
                wins::bring_stack_to_front(&stack);
            }
            // Asked to close, or opened in the meantime: not for the workspace to put away.
            let mut apart = b.closing.take().unwrap_or_default();
            apart.extend(self.st.wins.iter().map(|w| w.hwnd).filter(|h| !b.initial_wins.contains(h) && !got.contains(&Some(*h))));
            // Drop `b` now so its `Drop` impl restores `DWMWA_TRANSITIONS_FORCEDISABLED` cleanly.
            drop(b);
            if let Some(stage_snap) = stage_snap {
                self.windows_for_switcher();
                if self.st.cfg.bar.stage.enabled && !self.game && !self.run.trial && !self.run.hands_off {
                    let target_geoms: Vec<Option<smooth_core::stage::WindowGeometry>> = space_windows
                        .iter()
                        .map(|k| {
                            let (r, _vis) = k.place_visible(&screens)?;
                            let work =
                                screens.iter().find(|s| s.at.contains(r.cx(), r.cy())).or_else(|| screens.iter().find(|s| s.primary)).or_else(|| screens.first()).map(|s| s.work_area()).unwrap_or(r);
                            let (geom_r, insets) = if k.maximized { (work, (8, 8, 8, 8)) } else { (r, (7, 0, 7, 7)) };
                            Some(smooth_core::stage::WindowGeometry { rect: geom_r, insets, maximized: k.maximized })
                        })
                        .collect();
                    self.apply_workspace_stage_actions(&stage_snap, &got, &target_geoms, &apart);
                }
            } else {
                // Refresh window list and split-pair tracking after workspace settle completes.
                self.windows();
            }
            let names = |ids: &[String]| ids.iter().map(|a| self.st.app_name(a)).collect::<Vec<_>>().join(", ");
            if !short.is_empty() {
                let missing_ids: Vec<String> = short.iter().map(|(_, a, e)| if !a.is_empty() { a.clone() } else { e.clone() }).collect();
                let who = names(&missing_ids);
                self.say(tr("Some windows did not come"), &who);
            } else if !refused.is_empty() {
                let who = names(&refused);
                self.say(tr("Windows did not allow it"), &who);
            }
            return;
        }
        let progress = Some((b.space.id, placed, total));
        if self.st.space_bringing != progress {
            self.st.space_bringing = progress;
            self.dirty |= topic::VIEW | topic::LISTS;
        }
        let next_tick = if !b.settling.is_empty() { LOOK_FAST } else { LOOK_LAUNCH };
        self.bringing = Some(b);
        self.later(Tick::Spaces, next_tick);
    }

    /// Restore a paired split-screen group cleanly using the same visible-rect settle & back-to-front
    /// Z-stacking as workspace mode so both halves always land side-by-side above background windows.
    pub fn restore_pair_like_workspace(&mut self, p: smooth_core::pairs::Pair) {
        self.pair_restore = None;
        self.cancel(Tick::PairSettle);
        let (back, front) = if p.last_used == p.b { ((p.a, p.rect_a), (p.b, p.rect_b)) } else { ((p.b, p.rect_b), (p.a, p.rect_a)) };
        let mut suppressed = HashSet::new();
        let mut needs_settle = false;
        for (h, vis) in [back, front] {
            if !wins::exists(h) {
                continue;
            }
            if suppressed.insert(h) {
                wins::set_transitions_disabled(h, true);
            }
            let already_ok = wins::is_in_place(h, vis, true, false);
            if !already_ok {
                if !wins::put_visible(h, vis, false) && wins::is_iconic(h) {
                    // Elevated (admin) windows refuse SetWindowPlacement/ShowWindowAsync from non-elevated Smoove.
                    wins::activate(h);
                }
                needs_settle = true;
            }
            wins::raise(h);
        }
        if !needs_settle {
            if !self.run.hands_off {
                wins::bring_stack_to_front(&[back.0, front.0]);
            }
            for h in suppressed {
                wins::set_transitions_disabled(h, false);
            }
            return;
        }
        if !self.run.hands_off {
            wins::bring_stack_to_front(&[back.0, front.0]);
        }
        self.pair_restore = Some(PairRestore { back, front, passes_left: PASSES_OPEN, suppressed });
        self.later(Tick::PairSettle, LOOK_FAST);
    }

    /// Fast settle pass for a restored window pair (un-minimizing / un-maximizing / cross-DPI split halves).
    pub fn pair_settle(&mut self) {
        let Some(mut pr) = self.pair_restore.take() else { return };
        let mut all_matched = true;
        for (h, vis) in [pr.back, pr.front] {
            if !wins::exists(h) {
                continue;
            }
            if !wins::is_in_place(h, vis, true, false) {
                all_matched = false;
                wins::settle_visible(h, vis, false);
            }
        }
        pr.passes_left = pr.passes_left.saturating_sub(1);
        if all_matched || pr.passes_left == 0 {
            if !self.run.hands_off {
                wins::bring_stack_to_front(&[pr.back.0, pr.front.0]);
            }
            drop(pr);
            self.windows();
        } else {
            self.pair_restore = Some(pr);
            self.later(Tick::PairSettle, LOOK_FAST);
        }
    }
}

/// The apps of a workspace, each one once.
pub fn apps_of(s: &Space) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for k in &s.windows {
        let id = k.identity();
        if !id.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(id)) {
            out.push(id);
        }
    }
    out
}
