//! Smoove *Stage Manager v2* — per-monitor GPU 3D Stage Strip + Full-Monitor Sideways Animator.
//!
//! Architecture per monitor (created ONLY when Stage Manager is ON and never during games):
//! - `strip_bg_hwnd`: transparent `WS_EX_NOREDIRECTIONBITMAP` popup hosting `StageStripScene`
//!   (true 3D DirectComposition card subtrees: soft shadow + cropped live DWM thumbnails +
//!   3D-aligned glass/accent border + floating high-DPI App Icon badge + multi-window count pill).
//! - `strip_hit_hwnd`: invisible per-pixel alpha hit-test window (`alpha = 1` strictly inside cards,
//!   `alpha = 0` outside) handling hover, 1-click switch, Shift+click merge, live 3D drag-out,
//!   right-click menu, and OLE spring-loaded file drag (`IDropTarget`, properly revoked before destroy).
//! - `fx_hwnd`: full-monitor transparent `WS_EX_NOREDIRECTIONBITMAP` overlay hosting `StageTransitionScene`
//!   for 60–240Hz GPU 3D sideways fly-in/fly-out transitions & live 3D drag previews.
//!   **Explicitly `SW_HIDE`-d whenever idle** so Windows DirectFlip / MPO / VRR are 100% untouched at rest!
use smooth_compose::{Bitmap, DragPreviewSpec, Gfx, StageCardSpec, StageStripScene, StageTransitionScene, TransitionFlight};
use smooth_core::config::StageSide;
use smooth_core::stage::StripCardLayout;
use smooth_core::Rect;
use smooth_platform::util::{hwnd, id, Monitor};
use smooth_platform::Post;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, RegisterDragDrop, RevokeDragDrop, DROPEFFECT, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum StageUiEvent {
    Hover { monitor: isize, group_id: Option<u64> },
    Switch { monitor: isize, group_id: u64 },
    Merge { monitor: isize, group_id: u64 },
    DragMove { monitor: isize, group_id: u64, px: i32, py: i32, ready_to_merge: bool },
    DragDrop { monitor: isize, group_id: u64, px: i32, py: i32, ready_to_merge: bool, shift: bool },
    DragCancel { monitor: isize },
    SpringSwitch { monitor: isize, group_id: u64 },
    Context { monitor: isize, group_id: u64, px: i32, py: i32 },
    PointerLeft { monitor: isize },
}

#[derive(Clone)]
pub struct StripCard {
    pub layout: StripCardLayout,
    /// Up to 3 window handles in this stage (frontmost last) paired with optional visible source insets.
    pub windows: Vec<smooth_compose::stage3d::WindowThumb>,
    pub count: usize,
    pub dimmed: bool,
    pub landed: bool,
    /// Deduplicated app icons for this stage (up to 3 distinct apps, frontmost last).
    pub icons: Vec<Rc<Bitmap>>,
}

#[derive(Clone)]
pub struct MonitorStripSpec {
    pub monitor: Monitor,
    pub bar_hwnd: isize,
    pub side: StageSide,
    pub visible: bool,
    /// When desktop is revealed, slide cards almost off the outer bezel leaving a subtle click-through edge sliver.
    pub edge_peek: bool,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub radius: f32,
    pub reduce_motion: bool,
    pub keep_shown_if_empty: bool,
    pub hovered: Option<u64>,
    pub anim_dur: Duration,
    pub pose_dur: Duration,
    pub cards: Vec<StripCard>,
}

#[derive(Clone)]
struct HitCard {
    /// Card rectangle in `strip_hit_hwnd` client coordinates (physical pixels).
    rect: Rect,
    group_id: u64,
}

struct HitStripState {
    monitor_id: isize,
    side: StageSide,
    scale: f32,
    wx: i32,
    wy: i32,
    hits: Vec<HitCard>,
    last_hover: Option<u64>,
    drag_group: Option<u64>,
    /// Drag origin stored in screen coordinates so shifting `(wx, wy)` mid-drag never corrupts delta!
    drag_start: (i32, i32),
    dragging_moved: bool,
    dragging_ready: bool,
    /// Spring-loaded file drag hover tracking `(group_id, entered_at, fired)`.
    spring_hover: Option<(u64, Instant, bool)>,
}

thread_local! {
    static STRIPS: RefCell<HashMap<isize, HitStripState>> = RefCell::new(HashMap::new());
    static POST: RefCell<Option<Post<StageUiEvent>>> = const { RefCell::new(None) };
}

#[implement(IDropTarget)]
struct StripDropTarget {
    hit_hwnd: isize,
}

impl IDropTarget_Impl for StripDropTarget_Impl {
    fn DragEnter(&self, _data: Ref<'_, IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.on_drag(pt, effect);
        Ok(())
    }
    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.on_drag(pt, effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        STRIPS.with_borrow_mut(|map| {
            if let Some(st) = map.get_mut(&self.hit_hwnd) {
                st.spring_hover = None;
            }
        });
        Ok(())
    }
    fn Drop(&self, _data: Ref<'_, IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        STRIPS.with_borrow_mut(|map| {
            if let Some(st) = map.get_mut(&self.hit_hwnd) {
                st.spring_hover = None;
            }
        });
        if !effect.is_null() {
            unsafe {
                *effect = DROPEFFECT_NONE;
            }
        }
        Ok(())
    }
}

impl StripDropTarget {
    fn on_drag(&self, pt: &POINTL, effect: *mut DROPEFFECT) {
        let mut emit = None;
        let mut on_card = false;
        STRIPS.with_borrow_mut(|map| {
            let Some(st) = map.get_mut(&self.hit_hwnd) else { return };
            let lx = (pt.x - st.wx) as f32;
            let ly = (pt.y - st.wy) as f32;
            let card = st.hits.iter().find(|c| lx >= c.rect.x && lx <= c.rect.right() && ly >= c.rect.y && ly <= c.rect.bottom()).map(|c| c.group_id);
            match (card, &mut st.spring_hover) {
                (Some(gid), Some((cur, since, fired))) if *cur == gid => {
                    on_card = true;
                    if !*fired && since.elapsed() >= Duration::from_millis(550) {
                        *fired = true;
                        emit = Some(StageUiEvent::SpringSwitch { monitor: st.monitor_id, group_id: gid });
                    }
                }
                (Some(gid), slot) => {
                    on_card = true;
                    *slot = Some((gid, Instant::now(), false));
                }
                (None, slot) => {
                    *slot = None;
                }
            }
        });
        if !effect.is_null() {
            unsafe {
                // Spring-load only switches stages on hover; never promise a copy drop that won't happen.
                let _ = on_card;
                *effect = DROPEFFECT_NONE;
            }
        }
        if let Some(ev) = emit {
            post(ev);
        }
    }
}

struct MonitorStage {
    strip_bg_hwnd: isize,
    strip_hit_hwnd: isize,
    fx_hwnd: isize,
    strip_scene: StageStripScene,
    fx_scene: StageTransitionScene,
    strip_shown: bool,
    hide_after: Option<Instant>,
    fx_visible: bool,
    drop_registered: bool,
    last_mon: (i32, i32, i32, i32),
    last_origin: Option<(i32, i32)>,
}

/// Manages all per-monitor floating GPU 3D Stage Manager strips & full-monitor sideways transition overlays.
#[derive(Default)]
pub struct StageStripHost {
    strips: HashMap<isize, MonitorStage>,
}

impl StageStripHost {
    pub fn set_post(&self, post: Post<StageUiEvent>) {
        POST.set(Some(post));
    }

    pub fn is_own_window(&self, h: isize) -> bool {
        self.strips.values().any(|s| s.strip_bg_hwnd == h || s.strip_hit_hwnd == h || s.fx_hwnd == h)
    }

    fn ensure_monitor(&mut self, m: &Monitor, side: StageSide, bar_hwnd: isize) -> &mut MonitorStage {
        let mon_box = (m.x, m.y, m.w, m.h);
        let entry = self.strips.entry(m.id).or_insert_with(|| create_monitor_stage(m.id, side, mon_box, bar_hwnd));
        if entry.last_mon != mon_box {
            entry.last_mon = mon_box;
            unsafe {
                let _ = SetWindowPos(hwnd(entry.fx_hwnd), None, m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
        entry
    }

    /// Sync all monitor strips; returns `true` when any strip started a slide-out animation needing `complete_hides()`.
    pub fn sync(&mut self, gfx: &Gfx, specs: &[MonitorStripSpec]) -> bool {
        let keep_mons: Vec<isize> = specs.iter().map(|s| s.monitor.id).collect();
        let gone: Vec<isize> = self.strips.keys().copied().filter(|id| !keep_mons.contains(id)).collect();
        for mid in gone {
            if let Some(mut st) = self.strips.remove(&mid) {
                destroy_monitor_stage(&mut st);
            }
        }

        let mut pending_hide = false;
        for spec in specs {
            let m = &spec.monitor;
            let scale = m.scale.max(1.0);
            let slide_px = match spec.side {
                StageSide::Left => -(110.0 * scale),
                StageSide::Right => 110.0 * scale,
            };

            if !spec.visible || spec.cards.is_empty() {
                if let Some(st) = self.strips.get_mut(&m.id) {
                    // Disable click interception when idle, but never cancel an active drag capture mid-click.
                    let dragging = STRIPS.with_borrow(|map| map.get(&st.strip_hit_hwnd).is_some_and(|h| h.drag_group.is_some()));
                    if !dragging && !(spec.visible && spec.keep_shown_if_empty && !spec.edge_peek) {
                        unsafe {
                            let _ = ShowWindow(hwnd(st.strip_hit_hwnd), SW_HIDE);
                        }
                        STRIPS.with_borrow_mut(|map| {
                            if let Some(h) = map.get_mut(&st.strip_hit_hwnd) {
                                h.hits.clear();
                                h.last_hover = None;
                            }
                        });
                    }
                    // During a 2-app switch flight (NOT desktop reveal), `spec.cards` is transiently empty while the
                    // outgoing card flies into the strip: keep `strip_shown = true` so the landing card doesn't double-slide!
                    // For desktop reveal (`spec.edge_peek`), let the empty strip clear so the landed card snaps straight
                    // into its bezel-peek pose without sliding out from `x = 0.0`!
                    if spec.visible && spec.keep_shown_if_empty && !spec.edge_peek {
                        st.strip_scene.sync(gfx, &[], (0.0, 0.0), Duration::ZERO);
                        continue;
                    }
                    if st.strip_shown {
                        st.strip_shown = false;
                        st.last_origin = None;
                        // When the last miniature just flew back to center stage (`spec.cards.is_empty()`),
                        // clear it IMMEDIATELY so the miniature never lingers sliding off-screen while the window is already back!
                        // Keep the smooth 170ms slide-out only when hiding a non-empty strip (auto-hide / bar yield).
                        let hide_dur = if spec.reduce_motion || spec.cards.is_empty() { Duration::ZERO } else { Duration::from_millis(170) };
                        if hide_dur.is_zero() {
                            st.hide_after = None;
                            st.strip_scene.clear();
                            unsafe {
                                let _ = ShowWindow(hwnd(st.strip_bg_hwnd), SW_HIDE);
                            }
                        } else {
                            // Smooth GPU slide & fade out before hiding the HWND!
                            st.strip_scene.animate_pose(false, slide_px, slide_px, 0.0, hide_dur);
                            st.hide_after = Some(Instant::now() + hide_dur + Duration::from_millis(16));
                            pending_hide = true;
                        }
                    } else if st.hide_after.is_some() {
                        pending_hide = true;
                    }
                }
                continue;
            }

            // Compute tight strip bounding window in screen coords with generous padding for 3D shadow + hover Z-lift!
            let pad = (44.0 * scale).round() as i32;
            let min_x = spec.cards.iter().map(|c| c.layout.rect.x).fold(f32::INFINITY, f32::min).floor() as i32;
            let min_y = spec.cards.iter().map(|c| c.layout.rect.y).fold(f32::INFINITY, f32::min).floor() as i32;
            let max_x = spec.cards.iter().map(|c| c.layout.rect.right()).fold(0.0f32, f32::max).ceil() as i32;
            let max_y = spec.cards.iter().map(|c| c.layout.rect.bottom()).fold(0.0f32, f32::max).ceil() as i32;
            let wx = (m.x + min_x - pad).max(m.x);
            let wy = (m.y + min_y - pad).max(m.y);
            let wx2 = (m.x + max_x + pad).min(m.x + m.w);
            let wy2 = (m.y + max_y + pad).min(m.y + m.h);
            let ww = (wx2 - wx).max(64);
            let wh = (wy2 - wy).max(64);

            let host = self.ensure_monitor(m, spec.side, spec.bar_hwnd);
            if host.hide_after.is_some() && !host.strip_shown {
                // Re-showing after slide-out cleared `last_origin`: reset origin smoothly without destroying thumbnails.
                host.last_origin = None;
            }
            let was_shown = host.strip_shown && host.strip_scene.is_shown();
            let window_shift = match host.last_origin {
                Some((px, py)) if was_shown => ((wx - px) as f32, (wy - py) as f32),
                _ => (0.0, 0.0),
            };
            host.last_origin = Some((wx, wy));
            host.strip_shown = true;
            host.hide_after = None;

            // Always enforce strict Z-order: `s.show (bar/menus/previews) > fx_hwnd (drag/flight) > strip_hit > strip_bg`!
            // While `edge_peek` (desktop reveal), hide `strip_hit_hwnd` so the subtle bezel sliver is 100% click-through!
            let below = z_below(spec.bar_hwnd);
            let strip_below = if host.fx_visible { Some(hwnd(host.fx_hwnd)) } else { below };
            unsafe {
                if host.fx_visible {
                    let _ = SetWindowPos(hwnd(host.fx_hwnd), below, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                if spec.edge_peek {
                    let _ = ShowWindow(hwnd(host.strip_hit_hwnd), SW_HIDE);
                    let _ = SetWindowPos(hwnd(host.strip_bg_hwnd), strip_below, wx, wy, ww, wh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                } else {
                    let _ = SetWindowPos(hwnd(host.strip_hit_hwnd), strip_below, wx, wy, ww, wh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    let _ = SetWindowPos(hwnd(host.strip_bg_hwnd), Some(hwnd(host.strip_hit_hwnd)), wx, wy, ww, wh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            }

            // Convert monitor-local card rects into strip-window-local coordinates.
            let ox = (wx - m.x) as f32;
            let oy = (wy - m.y) as f32;
            let mut card_specs = Vec::with_capacity(spec.cards.len());
            let mut hits = Vec::with_capacity(spec.cards.len());
            let pivot_x = match spec.side {
                StageSide::Left => 0.0,
                StageSide::Right => 1.0,
            };
            for c in &spec.cards {
                let local_r = Rect { x: c.layout.rect.x - ox, y: c.layout.rect.y - oy, w: c.layout.rect.w, h: c.layout.rect.h };
                hits.push(HitCard { rect: local_r, group_id: c.layout.group_id });
                card_specs.push(StageCardSpec {
                    group_id: c.layout.group_id,
                    windows: c.windows.clone(),
                    rect: local_r,
                    tilt_y_deg: c.layout.tilt_y_deg,
                    tilt_x_deg: c.layout.tilt_x_deg,
                    pivot_x,
                    hover_scale: c.layout.scale,
                    hovered: spec.hovered == Some(c.layout.group_id),
                    dimmed: c.dimmed,
                    landed: c.landed,
                    count: c.count,
                    radius: (spec.radius * scale).clamp(8.0, 16.0),
                    scale,
                    dark: spec.dark,
                    accent: spec.accent,
                    icons: c.icons.clone(),
                });
            }

            let dur = if spec.reduce_motion { Duration::ZERO } else { spec.anim_dur };
            host.strip_scene.sync(gfx, &card_specs, window_shift, dur);
            let all_landed = !spec.cards.is_empty() && spec.cards.iter().all(|c| c.landed);
            let (target_x, target_op, enter_x) = if spec.edge_peek {
                let card_poses: Vec<(Rect, f32)> = spec.cards.iter().map(|c| (c.layout.rect, c.layout.tilt_y_deg)).collect();
                let peek_x = smooth_compose::stage3d::strip_peek_offset(m.w as f32, scale, spec.side == StageSide::Right, &card_poses);
                let from_bezel = match spec.side {
                    StageSide::Left => peek_x - 36.0 * scale,
                    StageSide::Right => peek_x + 36.0 * scale,
                };
                (peek_x, 0.72, from_bezel)
            } else {
                (0.0, 1.0, slide_px)
            };
            // When every card on the strip just landed at its bezel-peek position from an outgoing flight,
            // snap the strip pose atomically (`Duration::ZERO`) so it never jumps back to `0.0` and re-slides!
            let pose_dur = if spec.reduce_motion || (spec.edge_peek && all_landed) { Duration::ZERO } else { spec.pose_dur };
            host.strip_scene.animate_pose(true, enter_x, target_x, target_op, pose_dur);

            if spec.edge_peek {
                STRIPS.with_borrow_mut(|map| {
                    if let Some(st) = map.get_mut(&host.strip_hit_hwnd) {
                        st.hits.clear();
                        st.last_hover = None;
                    }
                });
            } else {
                paint_hit_mask(hwnd(host.strip_hit_hwnd), (wx, wy, ww, wh), &hits);
                STRIPS.with_borrow_mut(|map| {
                    if let Some(st) = map.get_mut(&host.strip_hit_hwnd) {
                        st.side = spec.side;
                        st.scale = scale;
                        st.wx = wx;
                        st.wy = wy;
                        st.hits = hits;
                    }
                });
            }
        }
        pending_hide
    }

    /// Hide any strip `bg_hwnd` whose smooth slide-out animation has completed.
    /// Returns `Some(ms)` if another strip hide is still finishing so the caller can re-arm the timer.
    pub fn complete_hides(&mut self) -> Option<u64> {
        let now = Instant::now();
        let mut next_wait: Option<u64> = None;
        for st in self.strips.values_mut() {
            if !st.strip_shown {
                if let Some(t) = st.hide_after {
                    if now >= t {
                        st.hide_after = None;
                        st.strip_scene.clear();
                        unsafe {
                            let _ = ShowWindow(hwnd(st.strip_bg_hwnd), SW_HIDE);
                        }
                    } else {
                        let rem = t.saturating_duration_since(now).as_millis() as u64 + 8;
                        next_wait = Some(next_wait.map_or(rem, |w| w.min(rem)));
                    }
                }
            }
        }
        next_wait
    }

    /// Smoothly crossfade landed transition visuals (`1.0 -> 0.0`) right after the real window appears!
    pub fn fade_out_fx(&mut self, monitor_id: Option<isize>, dur: Duration) {
        for (&mid, host) in &mut self.strips {
            if monitor_id.is_some_and(|want| want != mid) {
                continue;
            }
            if host.fx_visible {
                host.fx_scene.fade_out_flights(dur);
            }
        }
    }

    /// Phase 1 of a zero-flash sideways 3D transition: show `fx_hwnd` strictly below `s.show` and above the strip!
    pub fn prepare_transition(&mut self, gfx: &Gfx, m: &Monitor, side: StageSide, bar_hwnd: isize, flights: &[TransitionFlight]) -> bool {
        let host = self.ensure_monitor(m, side, bar_hwnd);
        if !host.fx_scene.prepare_frame_zero(gfx, flights) {
            if host.fx_visible {
                unsafe {
                    let _ = ShowWindow(hwnd(host.fx_hwnd), SW_HIDE);
                }
                host.fx_visible = false;
            }
            return false;
        }
        host.fx_visible = true;
        place_fx_above_strip(host, m, bar_hwnd);
        true
    }

    /// Phase 2: Launch the GPU 3D keyframe flight on `monitor_id`.
    pub fn launch_transition(&mut self, monitor_id: isize, duration: Duration) {
        if let Some(host) = self.strips.get_mut(&monitor_id) {
            host.fx_scene.launch_flight(duration);
        }
    }

    /// Freeze any remaining live-DWM flight visuals into immutable bitmaps right before `restore_silent` runs.
    pub fn freeze_transition_flights(&mut self, monitor_id: isize, captures: &[(isize, Rc<Bitmap>)]) {
        if let Some(host) = self.strips.get_mut(&monitor_id) {
            host.fx_scene.freeze_flights(captures);
        }
    }

    /// Clear any active floating drag preview on monitors other than `keep_monitor` (when dragging across screens!).
    pub fn clear_drag_except(&mut self, keep_monitor: isize) {
        for (&mid, host) in &mut self.strips {
            if mid == keep_monitor {
                continue;
            }
            host.fx_scene.clear_drag();
            host.fx_scene.clear_drop_zone();
            if host.fx_visible && !host.fx_scene.is_busy() {
                unsafe {
                    let _ = ShowWindow(hwnd(host.fx_hwnd), SW_HIDE);
                }
                host.fx_visible = false;
            }
        }
    }

    /// Show live 3D floating card following the cursor while dragging a card out of the strip toward center stage or another monitor.
    pub fn show_drag_preview(&mut self, gfx: &Gfx, m: &Monitor, side: StageSide, bar_hwnd: isize, spec: &DragPreviewSpec) {
        let host = self.ensure_monitor(m, side, bar_hwnd);
        let was_visible = host.fx_visible;
        host.fx_scene.show_drag_card(gfx, spec);
        host.fx_visible = true;
        if !was_visible {
            place_fx_above_strip(host, m, bar_hwnd);
        }
    }

    /// Show live glowing drop zone along the Stage Strip while dragging any active window toward the edge.
    #[allow(clippy::too_many_arguments)]
    pub fn show_drop_zone(&mut self, gfx: &Gfx, m: &Monitor, side: StageSide, bar_hwnd: isize, zone: Rect, radius: f32, accent: (u8, u8, u8), dark: bool) {
        let host = self.ensure_monitor(m, side, bar_hwnd);
        let was_visible = host.fx_visible;
        host.fx_scene.show_drop_zone(gfx, zone, radius, m.scale.max(1.0), accent, dark);
        host.fx_visible = true;
        if !was_visible {
            place_fx_above_strip(host, m, bar_hwnd);
        }
    }

    /// Release any active mouse capture & clear drag/hover state on strip hit windows (e.g. on VD switch or Esc).
    pub fn cancel_drag_capture(&mut self) {
        let mut had_cap = false;
        STRIPS.with_borrow_mut(|map| {
            for st in map.values_mut() {
                if st.drag_group.take().is_some() {
                    had_cap = true;
                }
                st.dragging_moved = false;
                st.dragging_ready = false;
                st.last_hover = None;
            }
        });
        if had_cap {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    /// Clear drop zone highlight and `SW_HIDE` `fx_hwnd` only if no flight/drag is currently active.
    pub fn clear_drop_zone(&mut self) {
        for host in self.strips.values_mut() {
            host.fx_scene.clear_drop_zone();
            if host.fx_visible && !host.fx_scene.is_busy() {
                unsafe {
                    let _ = ShowWindow(hwnd(host.fx_hwnd), SW_HIDE);
                }
                host.fx_visible = false;
            }
        }
    }

    /// Immediately remove landed outgoing flight visuals (so real 3D strip cards appear with zero 200ms ghost linger!).
    pub fn finish_outgoing_flights(&mut self, monitor_id: Option<isize>) {
        for (&mid, host) in &mut self.strips {
            if monitor_id.is_some_and(|want| want != mid) {
                continue;
            }
            host.fx_scene.clear_outgoing_flights();
            if host.fx_visible && !host.fx_scene.is_busy() {
                unsafe {
                    let _ = ShowWindow(hwnd(host.fx_hwnd), SW_HIDE);
                }
                host.fx_visible = false;
            }
        }
    }

    /// Clear ONLY finished transition flights without interrupting an active card drag or drop zone!
    pub fn finish_flights(&mut self, monitor_id: Option<isize>) {
        for (&mid, host) in &mut self.strips {
            if monitor_id.is_some_and(|want| want != mid) {
                continue;
            }
            host.fx_scene.clear_flights();
            if host.fx_visible && !host.fx_scene.is_busy() {
                unsafe {
                    let _ = ShowWindow(hwnd(host.fx_hwnd), SW_HIDE);
                }
                host.fx_visible = false;
            }
        }
    }

    /// Clear transition/drag visuals and explicitly `SW_HIDE` `fx_hwnd` so DirectFlip/MPO/VRR are 100% restored at rest!
    pub fn finish_fx(&mut self, monitor_id: Option<isize>) {
        for (&mid, host) in &mut self.strips {
            if monitor_id.is_some_and(|want| want != mid) {
                continue;
            }
            host.fx_scene.clear();
            if host.fx_visible {
                unsafe {
                    let _ = ShowWindow(hwnd(host.fx_hwnd), SW_HIDE);
                }
                host.fx_visible = false;
            }
        }
    }

    pub fn hide_all(&mut self) {
        let all: Vec<MonitorStage> = self.strips.drain().map(|(_, s)| s).collect();
        for mut st in all {
            destroy_monitor_stage(&mut st);
        }
    }
}

impl Drop for StageStripHost {
    fn drop(&mut self) {
        self.hide_all();
    }
}

fn z_below(bar_hwnd: isize) -> Option<HWND> {
    unsafe {
        if bar_hwnd != 0 && IsWindowVisible(hwnd(bar_hwnd)).as_bool() {
            Some(hwnd(bar_hwnd))
        } else {
            Some(HWND_TOPMOST)
        }
    }
}

/// Strictly enforce `bar_show > fx_hwnd > strip_hit_hwnd > strip_bg_hwnd` so floating drag cards,
/// drop zones, and 3D flights NEVER sink behind strip cards, and NO StageFlow window EVER covers Smoove menus/previews!
fn place_fx_above_strip(host: &MonitorStage, m: &Monitor, bar_hwnd: isize) {
    let below = z_below(bar_hwnd);
    unsafe {
        let _ = SetWindowPos(hwnd(host.fx_hwnd), below, m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        if host.strip_shown {
            let _ = SetWindowPos(hwnd(host.strip_hit_hwnd), Some(hwnd(host.fx_hwnd)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetWindowPos(hwnd(host.strip_bg_hwnd), Some(hwnd(host.strip_hit_hwnd)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

fn stage_dcomp_ex_style() -> WINDOW_EX_STYLE {
    // `WS_EX_TRANSPARENT` only passes mouse/cursor events through to OTHER processes when paired
    // with `WS_EX_LAYERED` (+ `SetLayeredWindowAttributes(..., 255, LWA_ALPHA)`), matching `win.rs::pair`.
    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP
}

fn create_monitor_stage(monitor_id: isize, side: StageSide, mon_box: (i32, i32, i32, i32), bar_hwnd: isize) -> MonitorStage {
    let (mx, my, mw, mh) = mon_box;
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let bg_cls = w!("SmooveStageBg");
        let ui_cls = w!("SmooveStageHit");
        let fx_cls = w!("SmooveStageFx");
        let cur = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(bg_proc), hInstance: hinst.into(), hCursor: cur, lpszClassName: bg_cls, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hit_proc), hInstance: hinst.into(), hCursor: cur, lpszClassName: ui_cls, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(bg_proc), hInstance: hinst.into(), hCursor: cur, lpszClassName: fx_cls, ..Default::default() });

        let dcomp_ex = stage_dcomp_ex_style();
        let bg = CreateWindowExW(dcomp_ex, bg_cls, w!("Smoove Stage"), WS_POPUP, mx, my, 64, 64, None, None, Some(hinst.into()), None).unwrap_or_default();
        if !bg.is_invalid() {
            let _ = SetLayeredWindowAttributes(bg, COLORREF(0), 255, LWA_ALPHA);
        }
        let hit = CreateWindowExW(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, ui_cls, w!("Smoove Stage Hit"), WS_POPUP, mx, my, 64, 64, None, None, Some(hinst.into()), None)
            .unwrap_or_default();
        // `fx_hwnd` starts HIDDEN (`!WS_VISIBLE`) so it never touches DirectFlip/MPO when idle!
        let fx = CreateWindowExW(dcomp_ex, fx_cls, w!("Smoove Stage FX"), WS_POPUP, mx, my, mw, mh, None, None, Some(hinst.into()), None).unwrap_or_default();
        if !fx.is_invalid() {
            let _ = SetLayeredWindowAttributes(fx, COLORREF(0), 255, LWA_ALPHA);
        }

        for w in [bg, hit, fx] {
            let yes = 1u32;
            let _ = DwmSetWindowAttribute(w, DWMWA_EXCLUDED_FROM_PEEK, &yes as *const u32 as _, 4);
        }

        let (bg_id, hit_id, fx_id) = (id(bg), id(hit), id(fx));
        STRIPS.with_borrow_mut(|map| {
            map.insert(
                hit_id,
                HitStripState {
                    monitor_id,
                    side,
                    scale: 1.0,
                    wx: mx,
                    wy: my,
                    hits: Vec::new(),
                    last_hover: None,
                    drag_group: None,
                    drag_start: (0, 0),
                    dragging_moved: false,
                    dragging_ready: false,
                    spring_hover: None,
                },
            );
        });
        let target: IDropTarget = StripDropTarget { hit_hwnd: hit_id }.into();
        let drop_registered = RegisterDragDrop(hit, &target).is_ok();
        let below = z_below(bar_hwnd);
        let _ = SetWindowPos(hit, below, mx, my, 64, 64, SWP_NOACTIVATE);
        let _ = SetWindowPos(bg, Some(hit), mx, my, 64, 64, SWP_NOACTIVATE);
        MonitorStage {
            strip_bg_hwnd: bg_id,
            strip_hit_hwnd: hit_id,
            fx_hwnd: fx_id,
            strip_scene: StageStripScene::new(bg_id),
            fx_scene: StageTransitionScene::new(fx_id),
            strip_shown: false,
            hide_after: None,
            fx_visible: false,
            drop_registered,
            last_mon: mon_box,
            last_origin: None,
        }
    }
}

fn destroy_monitor_stage(st: &mut MonitorStage) {
    st.strip_scene.clear();
    st.fx_scene.clear();
    STRIPS.with_borrow_mut(|m| {
        m.remove(&st.strip_hit_hwnd);
    });
    unsafe {
        // CRITICAL: Always revoke OLE drop target BEFORE destroying the HWND!
        if st.drop_registered && st.strip_hit_hwnd != 0 {
            let _ = RevokeDragDrop(hwnd(st.strip_hit_hwnd));
            st.drop_registered = false;
        }
        if st.strip_hit_hwnd != 0 {
            let _ = DestroyWindow(hwnd(st.strip_hit_hwnd));
        }
        if st.strip_bg_hwnd != 0 {
            let _ = DestroyWindow(hwnd(st.strip_bg_hwnd));
        }
        if st.fx_hwnd != 0 {
            let _ = DestroyWindow(hwnd(st.fx_hwnd));
        }
    }
}

fn post(ev: StageUiEvent) {
    POST.with_borrow(|p| {
        if let Some(f) = p {
            f(ev);
        }
    });
}

unsafe extern "system" fn bg_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}

unsafe extern "system" fn hit_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hid = id(h);
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let ready = STRIPS.with_borrow(|map| map.get(&hid).is_some_and(|st| st.drag_group.is_some() && st.dragging_ready));
            unsafe {
                if let Ok(cur) = LoadCursorW(None, if ready { IDC_SIZEALL } else { IDC_ARROW }) {
                    SetCursor(Some(cur));
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let lx = (l.0 & 0xFFFF) as i16 as i32;
            let ly = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut emit = None;
            STRIPS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if let Some(gid) = st.drag_group {
                    let sx = st.wx + lx;
                    let sy = st.wy + ly;
                    let dx = match st.side {
                        StageSide::Left => sx - st.drag_start.0,
                        StageSide::Right => st.drag_start.0 - sx,
                    };
                    let dy = (sy - st.drag_start.1).abs();
                    let move_thresh = (10.0 * st.scale.max(1.0)).round() as i32;
                    let merge_thresh = (110.0 * st.scale.max(1.0)).round() as i32;
                    if dx.abs() > move_thresh || dy > move_thresh {
                        st.dragging_moved = true;
                    }
                    if st.dragging_moved {
                        let ready = dx > merge_thresh;
                        st.dragging_ready = ready;
                        emit = Some(StageUiEvent::DragMove { monitor: st.monitor_id, group_id: gid, px: sx, py: sy, ready_to_merge: ready });
                    }
                    return;
                }
                let hov = st.hits.iter().find(|c| lx as f32 >= c.rect.x && lx as f32 <= c.rect.right() && ly as f32 >= c.rect.y && ly as f32 <= c.rect.bottom()).map(|c| c.group_id);
                if hov != st.last_hover {
                    if st.last_hover.is_none() && hov.is_some() {
                        let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                        unsafe {
                            let _ = TrackMouseEvent(&mut tme);
                        }
                    }
                    st.last_hover = hov;
                    emit = Some(StageUiEvent::Hover { monitor: st.monitor_id, group_id: hov });
                }
            });
            if let Some(ev) = emit {
                post(ev);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let lx = (l.0 & 0xFFFF) as i16 as f32;
            let ly = ((l.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut captured = false;
            STRIPS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if let Some(card) = st.hits.iter().find(|c| lx >= c.rect.x && lx <= c.rect.right() && ly >= c.rect.y && ly <= c.rect.bottom()) {
                    st.drag_group = Some(card.group_id);
                    st.drag_start = (st.wx + lx as i32, st.wy + ly as i32);
                    st.dragging_moved = false;
                    st.dragging_ready = false;
                    captured = true;
                }
            });
            if captured {
                unsafe {
                    SetCapture(h);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let lx = (l.0 & 0xFFFF) as i16 as i32;
            let ly = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut emit = None;
            let mut had_cap = false;
            let shift = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
            STRIPS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if let Some(gid) = st.drag_group.take() {
                    had_cap = true;
                    let sx = st.wx + lx;
                    let sy = st.wy + ly;
                    let dx = match st.side {
                        StageSide::Left => sx - st.drag_start.0,
                        StageSide::Right => st.drag_start.0 - sx,
                    };
                    let merge_thresh = (110.0 * st.scale.max(1.0)).round() as i32;
                    let moved = std::mem::take(&mut st.dragging_moved);
                    let ready = std::mem::take(&mut st.dragging_ready);
                    st.last_hover = None;
                    if moved {
                        emit = Some(StageUiEvent::DragDrop { monitor: st.monitor_id, group_id: gid, px: sx, py: sy, ready_to_merge: ready || dx > merge_thresh, shift });
                    } else if shift {
                        emit = Some(StageUiEvent::Merge { monitor: st.monitor_id, group_id: gid });
                    } else {
                        emit = Some(StageUiEvent::Switch { monitor: st.monitor_id, group_id: gid });
                    }
                }
            });
            if had_cap {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            if let Some(ev) = emit {
                post(ev);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            let mut cancel = None;
            STRIPS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    if st.drag_group.take().is_some() {
                        st.dragging_moved = false;
                        st.dragging_ready = false;
                        st.last_hover = None;
                        cancel = Some(StageUiEvent::DragCancel { monitor: st.monitor_id });
                    }
                }
            });
            if let Some(ev) = cancel {
                post(ev);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let lx = (l.0 & 0xFFFF) as i16 as f32;
            let ly = ((l.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut emit = None;
            let mut cancel_cap = false;
            STRIPS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    // Right-clicking mid-drag cancels the active drag cleanly instead of opening a menu on top of it!
                    if st.drag_group.take().is_some() {
                        st.dragging_moved = false;
                        st.dragging_ready = false;
                        st.last_hover = None;
                        cancel_cap = true;
                        emit = Some(StageUiEvent::DragCancel { monitor: st.monitor_id });
                        return;
                    }
                    if let Some(card) = st.hits.iter().find(|c| lx >= c.rect.x && lx <= c.rect.right() && ly >= c.rect.y && ly <= c.rect.bottom()) {
                        emit = Some(StageUiEvent::Context { monitor: st.monitor_id, group_id: card.group_id, px: st.wx + lx as i32, py: st.wy + ly as i32 });
                    }
                }
            });
            if cancel_cap {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            if let Some(ev) = emit {
                post(ev);
            }
            LRESULT(0)
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            let mut emit = None;
            STRIPS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    if st.last_hover.take().is_some() {
                        emit = Some(StageUiEvent::PointerLeft { monitor: st.monitor_id });
                    }
                }
            });
            if let Some(ev) = emit {
                post(ev);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

/// Paint an invisible 1-alpha hit-test mask strictly inside card rects (0-alpha click-through everywhere else).
/// All visual rendering (shadows, 3D rims, live thumbnails, App Icons) happens inside DirectComposition 3D!
fn paint_hit_mask(h: HWND, (wx, wy, ww, wh): (i32, i32, i32, i32), hits: &[HitCard]) {
    if ww <= 0 || wh <= 0 {
        return;
    }
    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: ww, biHeight: -wh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(screen_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return;
        };
        let old_bmp = SelectObject(mem_dc, bmp.into());
        let buf = std::slice::from_raw_parts_mut(bits as *mut u8, (ww as usize) * (wh as usize) * 4);
        buf.fill(0);

        for c in hits {
            let x0 = (c.rect.x.floor() as i32).max(0);
            let y0 = (c.rect.y.floor() as i32).max(0);
            let x1 = (c.rect.right().ceil() as i32).min(ww);
            let y1 = (c.rect.bottom().ceil() as i32).min(wh);
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = ((y as usize) * (ww as usize) + (x as usize)) * 4;
                    buf[off + 3] = 1;
                }
            }
        }

        let pt_src = POINT { x: 0, y: 0 };
        let pt_dst = POINT { x: wx, y: wy };
        let sz = SIZE { cx: ww, cy: wh };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(h, Some(screen_dc), Some(&pt_dst), Some(&sz), Some(mem_dc), Some(&pt_src), COLORREF(0), Some(&blend), ULW_ALPHA);

        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_dcomp_windows_are_cross_process_click_through() {
        let ex = stage_dcomp_ex_style();
        assert!(ex.contains(WS_EX_LAYERED | WS_EX_TRANSPARENT));
        assert!(ex.contains(WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW));
    }
}
