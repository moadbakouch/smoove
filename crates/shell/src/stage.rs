//! Smoove *Stage Manager* — per-monitor floating 3D-tilted recent stages edge strip.
//!
//! Architecture per monitor (created ONLY when Stage Manager is ON and not in a game):
//! - `bg_hwnd`: transparent `WS_EX_NOREDIRECTIONBITMAP` popup holding GPU DirectComposition
//!   3D-tilted live DWM thumbnails (`Thumbs::show_tilted`), floating directly over the desktop.
//! - `ui_hwnd`: per-pixel alpha layered chrome directly above `bg_hwnd` (and strictly below Smoove's bar)
//!   drawing card rims, group count badges, app name badges, hover accent highlight, and drag-to-merge hint.
//! - Zero clicks are stolen outside the card column; completely destroyed when Stage Manager is OFF.
use smooth_compose::{Thumbs, TiltedThumb};
use smooth_core::config::StageSide;
use smooth_core::{rect, Rect};
use smooth_platform::util::{hwnd, id, Monitor};
use smooth_platform::Post;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Logical width of the floating Stage Manager strip along the screen edge.
pub const STRIP_W: f32 = 188.0;

#[derive(Clone, Debug, PartialEq)]
pub enum StageUiEvent {
    Hover { monitor: isize, group_id: Option<u64> },
    Switch { monitor: isize, group_id: u64 },
    Merge { monitor: isize, group_id: u64 },
    Context { monitor: isize, group_id: u64, px: i32, py: i32 },
    PointerLeft { monitor: isize },
}

#[derive(Clone, Debug)]
pub struct StripCard {
    pub group_id: u64,
    /// Up to 3 window handles in this stage (frontmost last, fanned into a mini-stack when > 1).
    pub windows: Vec<isize>,
    pub label: String,
    pub count: usize,
}

#[derive(Clone)]
pub struct MonitorStripSpec {
    pub monitor: Monitor,
    pub bar_hwnd: isize,
    pub side: StageSide,
    pub visible: bool,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub radius: f32,
    pub reduce_motion: bool,
    pub hovered: Option<u64>,
    pub cards: Vec<StripCard>,
}

#[derive(Clone)]
struct HitCard {
    rect: Rect,
    group_id: u64,
}

struct UiStripState {
    monitor_id: isize,
    side: StageSide,
    wx: i32,
    wy: i32,
    ww: i32,
    wh: i32,
    hits: Vec<HitCard>,
    last_hover: Option<u64>,
    drag_group: Option<u64>,
    drag_start: (i32, i32),
    dragging_out: bool,
}

thread_local! {
    static STRIPS: RefCell<HashMap<isize, UiStripState>> = RefCell::new(HashMap::new());
    static POST: RefCell<Option<Post<StageUiEvent>>> = const { RefCell::new(None) };
}

struct MonitorStrip {
    bg_hwnd: isize,
    ui_hwnd: isize,
    thumbs: Thumbs,
}

/// Manages all per-monitor floating Stage Manager edge strips.
#[derive(Default)]
pub struct StageStripHost {
    strips: HashMap<isize, MonitorStrip>,
}

impl StageStripHost {
    pub fn set_post(&self, post: Post<StageUiEvent>) {
        POST.set(Some(post));
    }

    pub fn is_own_window(&self, h: isize) -> bool {
        self.strips.values().any(|s| s.bg_hwnd == h || s.ui_hwnd == h)
    }

    pub fn sync(&mut self, specs: &[MonitorStripSpec]) {
        let keep: Vec<isize> = specs.iter().filter(|s| s.visible && !s.cards.is_empty()).map(|s| s.monitor.id).collect();
        let drop_ids: Vec<isize> = self.strips.keys().copied().filter(|id| !keep.contains(id)).collect();
        for mid in drop_ids {
            if let Some(mut st) = self.strips.remove(&mid) {
                destroy_strip(&mut st);
            }
        }

        for spec in specs {
            if !spec.visible || spec.cards.is_empty() {
                continue;
            }
            let m = &spec.monitor;
            let scale = m.scale.max(1.0);
            let sw = (STRIP_W * scale).round() as i32;
            let card_h = (104.0 * scale).round() as i32;
            let gap = (14.0 * scale).round() as i32;
            let pad_y = (16.0 * scale).round() as i32;
            let n = spec.cards.len() as i32;
            let sh = (n * card_h + (n - 1).max(0) * gap + pad_y * 2).min(m.h - (100.0 * scale) as i32).max(card_h + pad_y * 2);
            let sx = match spec.side {
                StageSide::Left => m.x + (8.0 * scale).round() as i32,
                StageSide::Right => m.x + m.w - sw - (8.0 * scale).round() as i32,
            };
            let sy = m.y + (m.h - sh) / 2;

            let host = self.strips.entry(m.id).or_insert_with(|| create_strip(m.id, spec.side, (sx, sy, sw, sh), spec.bar_hwnd));

            // Keep z-order strictly below Smoove's bar when visible, or topmost when bar is hidden.
            unsafe {
                let below = if spec.bar_hwnd != 0 && IsWindowVisible(hwnd(spec.bar_hwnd)).as_bool() { Some(hwnd(spec.bar_hwnd)) } else { Some(HWND_TOPMOST) };
                let _ = SetWindowPos(hwnd(host.ui_hwnd), below, sx, sy, sw, sh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let _ = SetWindowPos(hwnd(host.bg_hwnd), Some(hwnd(host.ui_hwnd)), sx, sy, sw, sh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }

            // Compute stacked card rects & DirectComposition 3D-tilted thumbnails.
            let pad_x = (12.0 * scale).round() as i32;
            let base_w = (sw - pad_x * 2) as f32;
            let eff_card_h = ((sh - pad_y * 2 - (n - 1).max(0) * gap) / n.max(1)).max(64) as f32;
            let mut thumbs: Vec<TiltedThumb> = Vec::new();
            let mut hits: Vec<HitCard> = Vec::new();
            let base_tilt = if spec.reduce_motion {
                0.0
            } else {
                match spec.side {
                    StageSide::Left => 12.0,
                    StageSide::Right => -12.0,
                }
            };

            let mut cy = pad_y as f32;
            for card in &spec.cards {
                let is_hov = spec.hovered == Some(card.group_id);
                let grow = if is_hov { 4.0 * scale } else { 0.0 };
                let card_r = rect(pad_x as f32 - grow * 0.5, cy - grow * 0.5, base_w + grow, eff_card_h + grow);
                let tilt = if is_hov { 0.0 } else { base_tilt };

                // Fan up to 3 windows for bundled multi-window groups (back-to-front).
                let show_wins: Vec<isize> = card.windows.iter().rev().take(3).rev().copied().collect();
                let layers = show_wins.len();
                let fan_x = if layers > 1 { 8.0 * scale } else { 0.0 };
                let fan_y = if layers > 1 { 6.0 * scale } else { 0.0 };
                let w_each = (card_r.w - fan_x * (layers - 1) as f32).max(40.0);
                let h_each = (card_r.h - fan_y * (layers - 1) as f32).max(32.0);
                for (li, &win_h) in show_wins.iter().enumerate() {
                    let fx = card_r.x + (li as f32) * fan_x;
                    let fy = card_r.y + ((layers - 1 - li) as f32) * fan_y;
                    let op = if li + 1 == layers { 1.0 } else { 0.82 };
                    thumbs.push(TiltedThumb { source: win_h, at: rect(fx, fy, w_each, h_each), tilt_deg: tilt, opacity: op });
                }
                hits.push(HitCard { rect: card_r, group_id: card.group_id });
                cy += eff_card_h + gap as f32;
            }

            host.thumbs.show_tilted(&thumbs, (spec.radius * scale).clamp(6.0, 14.0));
            let dragging_group = STRIPS.with_borrow(|map| map.get(&host.ui_hwnd).filter(|s| s.dragging_out).and_then(|s| s.drag_group));
            paint_strip_ui(hwnd(host.ui_hwnd), spec, (sx, sy, sw, sh), &hits, dragging_group);

            STRIPS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&host.ui_hwnd) {
                    st.side = spec.side;
                    st.wx = sx;
                    st.wy = sy;
                    st.ww = sw;
                    st.wh = sh;
                    st.hits = hits;
                }
            });
        }
    }

    pub fn hide_all(&mut self) {
        let all: Vec<MonitorStrip> = self.strips.drain().map(|(_, s)| s).collect();
        for mut st in all {
            destroy_strip(&mut st);
        }
    }
}

impl Drop for StageStripHost {
    fn drop(&mut self) {
        self.hide_all();
    }
}

fn create_strip(monitor_id: isize, side: StageSide, (x, y, w, h): (i32, i32, i32, i32), bar_hwnd: isize) -> MonitorStrip {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let bg_cls = w!("SmooveStageBg");
        let ui_cls = w!("SmooveStageUi");
        let wc_bg = WNDCLASSW { lpfnWndProc: Some(bg_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: bg_cls, ..Default::default() };
        let wc_ui = WNDCLASSW { lpfnWndProc: Some(ui_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: ui_cls, ..Default::default() };
        RegisterClassW(&wc_bg);
        RegisterClassW(&wc_ui);

        // `WS_EX_NOREDIRECTIONBITMAP` makes the background host 100% transparent outside DirectComposition thumbnails!
        let bg = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
            bg_cls,
            w!("Smoove Stage"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default();
        let ui = CreateWindowExW(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, ui_cls, w!("Smoove Stage UI"), WS_POPUP, x, y, w, h, None, None, Some(hinst.into()), None)
            .unwrap_or_default();

        let (bg_id, ui_id) = (id(bg), id(ui));
        STRIPS.with_borrow_mut(|map| {
            map.insert(ui_id, UiStripState { monitor_id, side, wx: x, wy: y, ww: w, wh: h, hits: Vec::new(), last_hover: None, drag_group: None, drag_start: (0, 0), dragging_out: false });
        });
        let below = if bar_hwnd != 0 && IsWindowVisible(hwnd(bar_hwnd)).as_bool() { Some(hwnd(bar_hwnd)) } else { Some(HWND_TOPMOST) };
        let _ = SetWindowPos(ui, below, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = SetWindowPos(bg, Some(ui), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        MonitorStrip { bg_hwnd: bg_id, ui_hwnd: ui_id, thumbs: Thumbs::new(bg_id) }
    }
}

fn destroy_strip(st: &mut MonitorStrip) {
    st.thumbs.clear();
    STRIPS.with_borrow_mut(|m| {
        m.remove(&st.ui_hwnd);
    });
    unsafe {
        if st.ui_hwnd != 0 {
            let _ = DestroyWindow(hwnd(st.ui_hwnd));
        }
        if st.bg_hwnd != 0 {
            let _ = DestroyWindow(hwnd(st.bg_hwnd));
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
    unsafe { DefWindowProcW(h, msg, w, l) }
}

unsafe extern "system" fn ui_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hid = id(h);
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let lx = (l.0 & 0xFFFF) as i16 as i32;
            let ly = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut emit = None;
            STRIPS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if let Some(gid) = st.drag_group {
                    let dx = match st.side {
                        StageSide::Left => lx - st.drag_start.0,
                        StageSide::Right => st.drag_start.0 - lx,
                    };
                    let out = dx > 48;
                    if out != st.dragging_out {
                        st.dragging_out = out;
                        emit = Some(StageUiEvent::Hover { monitor: st.monitor_id, group_id: Some(gid) });
                    }
                    if out {
                        unsafe {
                            if let Ok(cur) = LoadCursorW(None, IDC_SIZEALL) {
                                SetCursor(Some(cur));
                            }
                        }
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
                    st.drag_start = (lx as i32, ly as i32);
                    st.dragging_out = false;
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
            let mut emit = None;
            let mut had_cap = false;
            let shift = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
            STRIPS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if let Some(gid) = st.drag_group.take() {
                    had_cap = true;
                    let dx = match st.side {
                        StageSide::Left => lx - st.drag_start.0,
                        StageSide::Right => st.drag_start.0 - lx,
                    };
                    let merged = shift || st.dragging_out || dx > 48;
                    st.dragging_out = false;
                    emit = Some(if merged { StageUiEvent::Merge { monitor: st.monitor_id, group_id: gid } } else { StageUiEvent::Switch { monitor: st.monitor_id, group_id: gid } });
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
        WM_RBUTTONDOWN => {
            let lx = (l.0 & 0xFFFF) as i16 as f32;
            let ly = ((l.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut emit = None;
            STRIPS.with_borrow(|map| {
                if let Some(st) = map.get(&hid) {
                    if let Some(card) = st.hits.iter().find(|c| lx >= c.rect.x && lx <= c.rect.right() && ly >= c.rect.y && ly <= c.rect.bottom()) {
                        emit = Some(StageUiEvent::Context { monitor: st.monitor_id, group_id: card.group_id, px: st.wx + lx as i32, py: st.wy + ly as i32 });
                    }
                }
            });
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

fn paint_strip_ui(h: HWND, spec: &MonitorStripSpec, (wx, wy, ww, wh): (i32, i32, i32, i32), hits: &[HitCard], dragging_group: Option<u64>) {
    let scale = spec.monitor.scale.max(1.0);
    let fr = smooth_core::i18n::french();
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
        buf.fill(0); // 100% click-through transparent outside card areas!

        let (ar, ag, ab) = spec.accent;
        let pill_bg = if spec.dark { (20u8, 20u8, 26u8, 218u8) } else { (246u8, 246u8, 250u8, 226u8) };
        let pill_bd = if spec.dark { (255u8, 255u8, 255u8, 46u8) } else { (0u8, 0u8, 0u8, 36u8) };
        let fg_ref = if spec.dark { 0x00F4_F4F6 } else { 0x0016_161A };

        let ui_font = CreateFontW(-(11.5 * scale).round() as i32, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let old_font = SelectObject(mem_dc, ui_font.into());
        SetBkMode(mem_dc, TRANSPARENT);

        for (hit, card) in hits.iter().zip(spec.cards.iter()) {
            let r = hit.rect;
            let (rx, ry, rw, rh) = (r.x.round() as i32, r.y.round() as i32, r.w.round() as i32, r.h.round() as i32);
            let is_hov = spec.hovered == Some(card.group_id);
            let is_drag = dragging_group == Some(card.group_id);
            let rad = (spec.radius * scale).clamp(6.0, 14.0) as i32;

            // Invisible alpha=1 hit surface strictly inside each card rect so clicks/hovers hit the whole thumbnail cleanly.
            fill_hit_area(buf, (ww, wh), (rx, ry, rw, rh));

            // Crisp border rim (accent when hovered/dragging, subtle glass rim at rest).
            if is_hov || is_drag {
                draw_rounded_outline(buf, (ww, wh), (rx - 2, ry - 2, rw + 4, rh + 4), rad + 2, (2.5 * scale).round() as i32, (ar, ag, ab, 240));
            } else {
                draw_rounded_outline(buf, (ww, wh), (rx, ry, rw, rh), rad, 1, pill_bd);
            }

            // Group count pill in top-right when 2+ windows are bundled in this stage.
            if card.count > 1 {
                let bsz = (22.0 * scale).round() as i32;
                let bx = (rx + rw - bsz - (4.0 * scale) as i32).clamp(2, ww - bsz - 2);
                let by = (ry + (4.0 * scale) as i32).clamp(2, wh - bsz - 2);
                fill_rounded_rect(buf, (ww, wh), (bx, by, bsz, bsz), bsz / 2, (ar, ag, ab, 238), (255, 255, 255, 90));
                draw_text_opaque(mem_dc, buf, ww, wh, &card.count.to_string(), RECT { left: bx, top: by, right: bx + bsz, bottom: by + bsz }, 0x0010_1014);
            }

            // Bottom floating pill: either "+ Add to stage" during outward drag, or app/group name.
            let label = if is_drag {
                if fr {
                    "+ Ajouter à la scène".to_string()
                } else {
                    "+ Add to stage".to_string()
                }
            } else {
                truncate(&card.label, 18)
            };
            let ph = (22.0 * scale).round() as i32;
            let pw = ((label.chars().count() as f32 * 6.8 + 18.0) * scale).clamp(56.0 * scale, (rw - 8).max(56) as f32) as i32;
            let px = (rx + (rw - pw) / 2).clamp(4, (ww - pw - 4).max(4));
            let py = (ry + rh - ph - (5.0 * scale) as i32).clamp(4, (wh - ph - 4).max(4));
            let bg = if is_drag { (ar, ag, ab, 240) } else { pill_bg };
            let txt_col = if is_drag { 0x0010_1014 } else { fg_ref };
            fill_rounded_rect(buf, (ww, wh), (px, py, pw, ph), ph / 2, bg, pill_bd);
            draw_text_opaque(mem_dc, buf, ww, wh, &label, RECT { left: px + 6, top: py, right: px + pw - 6, bottom: py + ph }, txt_col);
        }

        SelectObject(mem_dc, old_font);
        let _ = DeleteObject(ui_font.into());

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

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn fill_hit_area(buf: &mut [u8], (w, h): (i32, i32), (rx, ry, rw, rh): (i32, i32, i32, i32)) {
    let x0 = rx.max(0);
    let y0 = ry.max(0);
    let x1 = (rx + rw).min(w);
    let y1 = (ry + rh).min(h);
    for y in y0..y1 {
        for x in x0..x1 {
            let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
            if buf[off + 3] == 0 {
                buf[off + 3] = 1;
            }
        }
    }
}

fn premul((r, g, b, a): (u8, u8, u8, u8)) -> [u8; 4] {
    let af = a as u16;
    [((b as u16 * af) / 255) as u8, ((g as u16 * af) / 255) as u8, ((r as u16 * af) / 255) as u8, a]
}

fn blend_over(dst: &mut [u8], src: [u8; 4]) {
    let sa = src[3] as u16;
    if sa == 255 {
        dst.copy_from_slice(&src);
        return;
    }
    let inv = 255 - sa;
    dst[0] = (src[0] as u16 + (dst[0] as u16 * inv) / 255).min(255) as u8;
    dst[1] = (src[1] as u16 + (dst[1] as u16 * inv) / 255).min(255) as u8;
    dst[2] = (src[2] as u16 + (dst[2] as u16 * inv) / 255).min(255) as u8;
    dst[3] = (sa + (dst[3] as u16 * inv) / 255).min(255) as u8;
}

fn fill_rounded_rect(buf: &mut [u8], (w, h): (i32, i32), (rx, ry, rw, rh): (i32, i32, i32, i32), rad: i32, fill: (u8, u8, u8, u8), border: (u8, u8, u8, u8)) {
    if rw <= 0 || rh <= 0 {
        return;
    }
    let rad = rad.min(rw / 2).min(rh / 2).max(0);
    let x0 = rx.max(0);
    let y0 = ry.max(0);
    let x1 = (rx + rw).min(w);
    let y1 = (ry + rh).min(h);
    let pf = premul(fill);
    let pb = premul(border);
    let r2 = (rad * rad) as f32;
    let r_in2 = ((rad - 1).max(0) * (rad - 1).max(0)) as f32;
    for y in y0..y1 {
        let ly = y - ry;
        let cy = if ly < rad {
            rad - 1 - ly
        } else if ly >= rh - rad {
            ly - (rh - rad)
        } else {
            0
        };
        for x in x0..x1 {
            let lx = x - rx;
            let cx = if lx < rad {
                rad - 1 - lx
            } else if lx >= rw - rad {
                lx - (rw - rad)
            } else {
                0
            };
            let on_edge = lx == 0 || lx == rw - 1 || ly == 0 || ly == rh - 1;
            let px = if cx > 0 && cy > 0 {
                let d2 = (cx * cx + cy * cy) as f32;
                if d2 > r2 {
                    continue;
                }
                if d2 >= r_in2 {
                    pb
                } else {
                    pf
                }
            } else if on_edge {
                pb
            } else {
                pf
            };
            let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
            blend_over(&mut buf[off..off + 4], px);
        }
    }
}

fn draw_rounded_outline(buf: &mut [u8], (w, h): (i32, i32), (rx, ry, rw, rh): (i32, i32, i32, i32), rad: i32, thick: i32, col: (u8, u8, u8, u8)) {
    if rw <= 0 || rh <= 0 || thick <= 0 {
        return;
    }
    let rad = rad.min(rw / 2).min(rh / 2).max(0);
    let x0 = rx.max(0);
    let y0 = ry.max(0);
    let x1 = (rx + rw).min(w);
    let y1 = (ry + rh).min(h);
    let pc = premul(col);
    let r2 = (rad * rad) as f32;
    let r_in = (rad - thick).max(0);
    let r_in2 = (r_in * r_in) as f32;
    for y in y0..y1 {
        let ly = y - ry;
        let cy = if ly < rad {
            rad - 1 - ly
        } else if ly >= rh - rad {
            ly - (rh - rad)
        } else {
            0
        };
        for x in x0..x1 {
            let lx = x - rx;
            let cx = if lx < rad {
                rad - 1 - lx
            } else if lx >= rw - rad {
                lx - (rw - rad)
            } else {
                0
            };
            let inside = if cx > 0 && cy > 0 {
                let d2 = (cx * cx + cy * cy) as f32;
                d2 <= r2 && d2 >= r_in2
            } else {
                lx < thick || lx >= rw - thick || ly < thick || ly >= rh - thick
            };
            if inside {
                let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
                buf[off..off + 4].copy_from_slice(&pc);
            }
        }
    }
}

unsafe fn draw_text_opaque(dc: HDC, buf: &mut [u8], w: i32, h: i32, text: &str, mut rc: RECT, color_ref: u32) {
    let x0 = rc.left.max(0);
    let y0 = rc.top.max(0);
    let x1 = rc.right.min(w);
    let y1 = rc.bottom.min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let mut before = vec![0u8; rw * rh * 4];
    for row in 0..rh {
        let src_off = ((y0 as usize + row) * (w as usize) + (x0 as usize)) * 4;
        before[row * rw * 4..(row + 1) * rw * 4].copy_from_slice(&buf[src_off..src_off + rw * 4]);
    }
    unsafe {
        SetTextColor(dc, COLORREF(color_ref));
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let _ = DrawTextW(dc, &mut wide, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
    for row in 0..rh {
        let base = ((y0 as usize + row) * (w as usize) + (x0 as usize)) * 4;
        for col in 0..rw {
            let off = base + col * 4;
            let boff = (row * rw + col) * 4;
            if buf[off..off + 3] != before[boff..boff + 3] {
                buf[off + 3] = 255;
            }
            let a = buf[off + 3];
            buf[off] = buf[off].min(a);
            buf[off + 1] = buf[off + 1].min(a);
            buf[off + 2] = buf[off + 2].min(a);
        }
    }
}
