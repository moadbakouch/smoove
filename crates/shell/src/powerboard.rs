//! Smoove 0.9.0: *Powerboard* — per-monitor GPU-composited live window spread host.
//!
//! Architecture per monitor (created lazily on open, destroyed on close -> 0 MB / 0% CPU at rest):
//! - `bg_hwnd`: sharp, undarkened desktop wallpaper + `Thumbs` (`IDCompositionVisual2` GPU glides).
//! - `ui_hwnd`: per-pixel alpha layered chrome directly above `bg_hwnd` (and strictly below Smoove's bar)
//!   rendering the top Desktops/Workspaces strip, accent hover border + title + X, live search pill,
//!   and bottom Minimized windows dock.
//! - `BoardWatchdog`: independent thread that hides all Powerboard windows if the UI thread ever
//!   freezes for > 1 second (Rule 3: impossible to get stuck in front of the screen).
use smooth_compose::{GlideItem, Thumbs};
use smooth_core::powerboard::{BoardWin, PlacedWin};
use smooth_core::{rect, Rect};
use smooth_platform::desktops::DesktopInfo;
use smooth_platform::image::Pixels;
use smooth_platform::util::{hwnd, id, Monitor};
use smooth_platform::Post;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Events raised from any monitor's Powerboard chrome window back to `App`.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardAction {
    Hover { monitor: isize, hwnd: Option<isize> },
    ClickWindow(isize),
    CloseWindow(isize),
    ClickMinimized(isize),
    ClickEmpty,
    DesktopSwitch(usize),
    DesktopNew,
    DesktopClose,
    WorkspaceOpen(u64),
    WorkspaceSave,
    DragDrop { hwnd: isize, px: i32, py: i32 },
    KeyDown(u16),
    Char(char),
}

/// Snapshot of data rendered on one monitor's Powerboard overlay.
#[derive(Clone)]
pub struct ScreenBoardData {
    pub monitor: Monitor,
    pub bar_hwnd: isize,
    pub bar_top: bool,
    pub bar_px: i32,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub radius: f32,
    pub windows: Vec<BoardWin>,
    pub placed: Vec<PlacedWin>,
    pub minimized: Vec<BoardWin>,
    pub desktops: Vec<DesktopInfo>,
    pub workspaces: Vec<(u64, String)>, // (id, name)
    pub hovered: Option<isize>,
    pub selected: Option<isize>,
    pub zoomed: Option<isize>,
    pub filter: String,
    pub app_only: Option<String>,
    pub matches: Vec<bool>,
}

#[derive(Clone, Debug)]
enum HitTarget {
    Window(isize),
    CloseWin(isize),
    Minimized(isize),
    Desktop(usize),
    DesktopNew,
    DesktopClose,
    Workspace(u64),
    WorkspaceSave,
}

#[derive(Clone)]
struct HitZone {
    rect: Rect,
    target: HitTarget,
}

struct UiWindowState {
    monitor_id: isize,
    hits: Vec<HitZone>,
    last_hover_win: Option<isize>,
    // Cross-monitor drag state.
    drag_win: Option<isize>,
    drag_start: (i32, i32),
    dragging: bool,
}

struct BgWindowState {
    pixels: Pixels,
}

thread_local! {
    static UI_MAP: RefCell<HashMap<isize, UiWindowState>> = RefCell::new(HashMap::new());
    static BG_MAP: RefCell<HashMap<isize, BgWindowState>> = RefCell::new(HashMap::new());
    static POST: RefCell<Option<Post<BoardAction>>> = const { RefCell::new(None) };
}

fn epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

struct MonitorHost {
    bg_hwnd: isize,
    ui_hwnd: isize,
    thumbs: Thumbs,
}

/// Manages all per-monitor Powerboard overlays and the 1-second safety watchdog.
pub struct PowerboardHost {
    screens: HashMap<isize, MonitorHost>,
    watchdog_active: Arc<AtomicBool>,
    watchdog_beat: Arc<AtomicU64>,
    watchdog_handles: Arc<Mutex<Vec<isize>>>,
}

impl Default for PowerboardHost {
    fn default() -> Self {
        Self { screens: HashMap::new(), watchdog_active: Arc::new(AtomicBool::new(false)), watchdog_beat: Arc::new(AtomicU64::new(0)), watchdog_handles: Arc::new(Mutex::new(Vec::new())) }
    }
}

impl PowerboardHost {
    pub fn set_post(&self, post: Post<BoardAction>) {
        POST.set(Some(post));
    }

    pub fn is_active(&self) -> bool {
        !self.screens.is_empty()
    }

    pub fn is_own_window(&self, h: isize) -> bool {
        self.screens.values().any(|s| s.bg_hwnd == h || s.ui_hwnd == h)
    }

    /// Update heartbeat so the 1-second safety watchdog knows the UI thread is healthy.
    pub fn heartbeat(&self) {
        self.watchdog_beat.store(epoch_ms(), Relaxed);
    }

    /// Show or update Powerboard across all monitors, gliding live thumbnails on the GPU.
    pub fn present(&mut self, boards: &[ScreenBoardData], time: Duration, springy: bool, focus_monitor: isize, closing: bool) {
        self.heartbeat();
        let was_empty = self.screens.is_empty();

        // Remove any monitor no longer present.
        let keep: Vec<isize> = boards.iter().map(|b| b.monitor.id).collect();
        let drop_ids: Vec<isize> = self.screens.keys().copied().filter(|id| !keep.contains(id)).collect();
        for mid in drop_ids {
            if let Some(mut host) = self.screens.remove(&mid) {
                destroy_monitor_host(&mut host);
            }
        }

        let mut focus_ui = 0isize;
        for data in boards {
            let m = &data.monitor;
            let host = self.screens.entry(m.id).or_insert_with(|| create_monitor_host(m, data.bar_hwnd));

            // Keep z-order strictly below Smoove's taskbar window so the bar remains clickable.
            unsafe {
                let below = if data.bar_hwnd != 0 { Some(hwnd(data.bar_hwnd)) } else { Some(HWND_TOPMOST) };
                let _ = SetWindowPos(hwnd(host.ui_hwnd), below, m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let _ = SetWindowPos(hwnd(host.bg_hwnd), Some(hwnd(host.ui_hwnd)), m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }

            if m.id == focus_monitor || focus_ui == 0 {
                focus_ui = host.ui_hwnd;
            }

            // Build per-window GPU glide targets in monitor-local physical pixels.
            let scale = m.scale.max(1.0);
            let mut glides: Vec<GlideItem> = Vec::with_capacity(data.placed.len());
            for (i, placed) in data.placed.iter().enumerate() {
                let Some(win) = data.windows.iter().find(|w| w.hwnd == placed.hwnd) else { continue };
                let matched = data.matches.get(i).copied().unwrap_or(true);
                let from_px = rect(win.real_rect.x * scale, win.real_rect.y * scale, win.real_rect.w * scale, win.real_rect.h * scale);
                let target_logical = if closing {
                    win.real_rect
                } else if data.zoomed == Some(placed.hwnd) {
                    enlarged_rect(m, data.bar_top, data.bar_px, win.real_rect)
                } else {
                    placed.target
                };
                let to_px = rect(target_logical.x * scale, target_logical.y * scale, target_logical.w * scale, target_logical.h * scale);
                let opacity = if closing {
                    1.0
                } else if data.zoomed.is_some() {
                    if data.zoomed == Some(placed.hwnd) {
                        1.0
                    } else {
                        0.2
                    }
                } else if matched {
                    1.0
                } else {
                    0.22
                };
                glides.push(GlideItem { source: placed.hwnd, from: from_px, to: to_px, opacity });
            }
            host.thumbs.glide(&glides, (data.radius * scale).clamp(4.0, 16.0), time, springy);

            // Repaint glass chrome overlay (top bar, hover border + title + X, search pill, minimized dock).
            let hits = paint_chrome(hwnd(host.ui_hwnd), data, closing);
            UI_MAP.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&host.ui_hwnd) {
                    st.hits = hits;
                }
            });
        }

        // Update watchdog handle list and start watchdog thread once on open.
        if let Ok(mut list) = self.watchdog_handles.lock() {
            list.clear();
            for s in self.screens.values() {
                list.push(s.bg_hwnd);
                list.push(s.ui_hwnd);
            }
        }
        if was_empty && !self.screens.is_empty() {
            self.start_watchdog();
            if focus_ui != 0 && !closing {
                unsafe {
                    let _ = SetForegroundWindow(hwnd(focus_ui));
                    let _ = SetFocus(Some(hwnd(focus_ui)));
                }
            }
        }
    }

    /// Tear down every Powerboard overlay window immediately and release all DWM thumbnails & memory.
    pub fn hide_all(&mut self) {
        self.watchdog_active.store(false, Relaxed);
        if let Ok(mut list) = self.watchdog_handles.lock() {
            list.clear();
        }
        let all: Vec<MonitorHost> = self.screens.drain().map(|(_, h)| h).collect();
        for mut host in all {
            destroy_monitor_host(&mut host);
        }
    }

    fn start_watchdog(&self) {
        if self.watchdog_active.swap(true, Relaxed) {
            return;
        }
        let active = self.watchdog_active.clone();
        let beat = self.watchdog_beat.clone();
        let handles = self.watchdog_handles.clone();
        std::thread::Builder::new()
            .name("powerboard-watchdog".into())
            .spawn(move || {
                while active.load(Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    if !active.load(Relaxed) {
                        break;
                    }
                    let stale = epoch_ms().saturating_sub(beat.load(Relaxed));
                    if stale > 1000 {
                        // Rule 3: UI thread unresponsive for > 1 s -> hide cover immediately!
                        smooth_platform::keys::POWERBOARD_OPEN.store(false, Relaxed);
                        if let Ok(hs) = handles.lock() {
                            for &h in hs.iter() {
                                if h != 0 {
                                    unsafe {
                                        let _ = ShowWindow(hwnd(h), SW_HIDE);
                                    }
                                }
                            }
                        }
                        active.store(false, Relaxed);
                        break;
                    }
                }
            })
            .ok();
    }
}

impl Drop for PowerboardHost {
    fn drop(&mut self) {
        self.hide_all();
    }
}

fn enlarged_rect(m: &Monitor, bar_top: bool, bar_px: i32, real: Rect) -> Rect {
    let scale = m.scale.max(1.0);
    let lw = m.w as f32 / scale;
    let lh = m.h as f32 / scale;
    let top_pad = 72.0 + if bar_top { bar_px as f32 / scale } else { 0.0 };
    let bot_pad = 36.0 + if !bar_top { bar_px as f32 / scale } else { 0.0 };
    let avail = rect(lw * 0.08, top_pad, lw * 0.84, (lh - top_pad - bot_pad).max(160.0));
    let rw = real.w.max(200.0);
    let rh = real.h.max(140.0);
    let k = (avail.w / rw).min(avail.h / rh).min(1.0);
    avail.center(rw * k, rh * k)
}

fn create_monitor_host(m: &Monitor, bar_hwnd: isize) -> MonitorHost {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let bg_cls = w!("SmoovePowerboardBg");
        let ui_cls = w!("SmoovePowerboardUi");
        let wc_bg = WNDCLASSW { lpfnWndProc: Some(bg_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: bg_cls, ..Default::default() };
        let wc_ui = WNDCLASSW { lpfnWndProc: Some(ui_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: ui_cls, ..Default::default() };
        RegisterClassW(&wc_bg);
        RegisterClassW(&wc_ui);

        let bg = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, bg_cls, w!("Smoove Powerboard"), WS_POPUP, m.x, m.y, m.w, m.h, None, None, Some(hinst.into()), None).unwrap_or_default();
        let ui = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, ui_cls, w!("Smoove Powerboard UI"), WS_POPUP, m.x, m.y, m.w, m.h, None, None, Some(hinst.into()), None).unwrap_or_default();

        let bg_id = id(bg);
        let ui_id = id(ui);

        // Load sharp, undarkened wallpaper for this monitor.
        let pic = smooth_platform::wallpaper::current(m.x + m.w / 2, m.y + m.h / 2);
        let pixels = smooth_platform::wallpaper::pixels(&pic, m.w.max(1) as u32, m.h.max(1) as u32);
        BG_MAP.with_borrow_mut(|map| {
            map.insert(bg_id, BgWindowState { pixels });
        });
        UI_MAP.with_borrow_mut(|map| {
            map.insert(ui_id, UiWindowState { monitor_id: m.id, hits: Vec::new(), last_hover_win: None, drag_win: None, drag_start: (0, 0), dragging: false });
        });

        let below = if bar_hwnd != 0 { Some(hwnd(bar_hwnd)) } else { Some(HWND_TOPMOST) };
        let _ = SetWindowPos(ui, below, m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = SetWindowPos(bg, Some(ui), m.x, m.y, m.w, m.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(bg), None, false);

        MonitorHost { bg_hwnd: bg_id, ui_hwnd: ui_id, thumbs: Thumbs::new(bg_id) }
    }
}

fn destroy_monitor_host(host: &mut MonitorHost) {
    host.thumbs.clear();
    UI_MAP.with_borrow_mut(|m| {
        m.remove(&host.ui_hwnd);
    });
    BG_MAP.with_borrow_mut(|m| {
        m.remove(&host.bg_hwnd);
    });
    unsafe {
        if host.ui_hwnd != 0 {
            let _ = DestroyWindow(hwnd(host.ui_hwnd));
        }
        if host.bg_hwnd != 0 {
            let _ = DestroyWindow(hwnd(host.bg_hwnd));
        }
    }
}

fn post(ev: BoardAction) {
    POST.with_borrow(|p| {
        if let Some(f) = p {
            f(ev);
        }
    });
}

unsafe extern "system" fn bg_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                BG_MAP.with_borrow(|map| {
                    if let Some(st) = map.get(&id(h)) {
                        let (pw, ph) = (st.pixels.w as i32, st.pixels.h as i32);
                        let bi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: pw,
                                biHeight: -ph,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        let _ = StretchDIBits(dc, 0, 0, pw, ph, 0, 0, pw, ph, Some(st.pixels.bgra.as_ptr() as _), &bi, DIB_RGB_COLORS, SRCCOPY);
                    }
                });
                let _ = EndPaint(h, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

unsafe extern "system" fn ui_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hid = id(h);
    match msg {
        WM_MOUSEMOVE => {
            let px = (l.0 & 0xFFFF) as i16 as f32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut emit_hover = None;
            UI_MAP.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if st.drag_win.is_some() {
                    let dx = px as i32 - st.drag_start.0;
                    let dy = py as i32 - st.drag_start.1;
                    if dx * dx + dy * dy > 64 {
                        st.dragging = true;
                        unsafe {
                            if let Ok(cur) = LoadCursorW(None, IDC_SIZEALL) {
                                SetCursor(Some(cur));
                            }
                        }
                    }
                    return;
                }
                let hov = hit_test(&st.hits, px, py).and_then(|t| match t {
                    HitTarget::Window(hw) | HitTarget::CloseWin(hw) => Some(hw),
                    _ => None,
                });
                if hov != st.last_hover_win {
                    st.last_hover_win = hov;
                    emit_hover = Some((st.monitor_id, hov));
                }
            });
            if let Some((monitor, hwnd)) = emit_hover {
                post(BoardAction::Hover { monitor, hwnd });
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (l.0 & 0xFFFF) as i16 as f32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut action = None;
            let mut start_drag = false;
            UI_MAP.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                match hit_test(&st.hits, px, py) {
                    Some(HitTarget::CloseWin(hw)) => action = Some(BoardAction::CloseWindow(hw)),
                    Some(HitTarget::Minimized(hw)) => action = Some(BoardAction::ClickMinimized(hw)),
                    Some(HitTarget::Desktop(i)) => action = Some(BoardAction::DesktopSwitch(i)),
                    Some(HitTarget::DesktopNew) => action = Some(BoardAction::DesktopNew),
                    Some(HitTarget::DesktopClose) => action = Some(BoardAction::DesktopClose),
                    Some(HitTarget::Workspace(wid)) => action = Some(BoardAction::WorkspaceOpen(wid)),
                    Some(HitTarget::WorkspaceSave) => action = Some(BoardAction::WorkspaceSave),
                    Some(HitTarget::Window(hw)) => {
                        st.drag_win = Some(hw);
                        st.drag_start = (px as i32, py as i32);
                        st.dragging = false;
                        start_drag = true;
                    }
                    None => action = Some(BoardAction::ClickEmpty),
                }
            });
            if start_drag {
                unsafe {
                    SetCapture(h);
                }
            }
            if let Some(ev) = action {
                post(ev);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut ev = None;
            let mut had_capture = false;
            UI_MAP.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if let Some(hw) = st.drag_win.take() {
                    had_capture = true;
                    let dragged = st.dragging;
                    st.dragging = false;
                    if dragged {
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        ev = Some(BoardAction::DragDrop { hwnd: hw, px: pt.x, py: pt.y });
                    } else {
                        ev = Some(BoardAction::ClickWindow(hw));
                    }
                }
            });
            if had_capture {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            if let Some(action) = ev {
                post(action);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            post(BoardAction::ClickEmpty);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            post(BoardAction::KeyDown(w.0 as u16));
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(w.0 as u32) {
                if !ch.is_control() && ch != ' ' {
                    post(BoardAction::Char(ch));
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

fn hit_test(hits: &[HitZone], x: f32, y: f32) -> Option<HitTarget> {
    // Search in reverse so frontmost hit targets (close X, top bar buttons) win over window bodies.
    hits.iter().rev().find(|z| x >= z.rect.x && x <= z.rect.right() && y >= z.rect.y && y <= z.rect.bottom()).map(|z| z.target.clone())
}

/// Paint the per-pixel alpha layered glass chrome onto `ui_hwnd` and return physical-pixel hit zones.
fn paint_chrome(h: HWND, data: &ScreenBoardData, closing: bool) -> Vec<HitZone> {
    let m = &data.monitor;
    let (w, h_px) = (m.w.max(1), m.h.max(1));
    let scale = m.scale.max(1.0);
    let mut hits: Vec<HitZone> = Vec::new();
    let fr = smooth_core::i18n::french();

    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h_px, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(screen_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return hits;
        };
        let old_bmp = SelectObject(mem_dc, bmp.into());
        let len = (w as usize) * (h_px as usize) * 4;
        let buf = std::slice::from_raw_parts_mut(bits as *mut u8, len);

        // Fill invisible 1/255 alpha so mouse hits on empty wallpaper are captured cleanly with zero darkening!
        for px in buf.as_chunks_mut::<4>().0 {
            *px = [0, 0, 0, 1];
        }

        if !closing {
            let (ar, ag, ab) = data.accent;
            let pill_bg = if data.dark { (22u8, 22u8, 28u8, 212u8) } else { (245u8, 245u8, 250u8, 220u8) };
            let pill_border = if data.dark { (255u8, 255u8, 255u8, 42u8) } else { (0u8, 0u8, 0u8, 36u8) };
            let fg_ref = if data.dark { 0x00F4_F4F6 } else { 0x0016_161A };
            let dim_ref = if data.dark { 0x00B8_B8C4 } else { 0x0058_5866 };

            let ui_font = CreateFontW(-(13.0 * scale).round() as i32, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let old_font = SelectObject(mem_dc, ui_font.into());
            SetBkMode(mem_dc, TRANSPARENT);

            // 1. Register window hit zones and draw accent frame + title + X on hovered/selected window.
            let active_win = data.hovered.or(data.selected);
            for (i, placed) in data.placed.iter().enumerate() {
                let matched = data.matches.get(i).copied().unwrap_or(true);
                if !matched && data.zoomed != Some(placed.hwnd) {
                    continue;
                }
                let r = if data.zoomed == Some(placed.hwnd) {
                    let lr = enlarged_rect(m, data.bar_top, data.bar_px, data.windows.iter().find(|w| w.hwnd == placed.hwnd).map_or(placed.target, |w| w.real_rect));
                    rect(lr.x * scale, lr.y * scale, lr.w * scale, lr.h * scale)
                } else {
                    rect(placed.target.x * scale, placed.target.y * scale, placed.target.w * scale, placed.target.h * scale)
                };
                hits.push(HitZone { rect: r, target: HitTarget::Window(placed.hwnd) });

                let is_active = active_win == Some(placed.hwnd);
                let win_info = data.windows.iter().find(|w| w.hwnd == placed.hwnd);

                if is_active {
                    // Crisp accent border frame (3 px) around hovered/selected window.
                    let bw = (3.0 * scale).round() as i32;
                    let rad = (data.radius * scale).clamp(6.0, 16.0) as i32;
                    draw_rounded_outline(buf, (w, h_px), (r.x as i32 - bw, r.y as i32 - bw, r.w as i32 + bw * 2, r.h as i32 + bw * 2), rad + bw, bw, (ar, ag, ab, 245));

                    // Floating title badge centered along the bottom edge of the window.
                    if let Some(wi) = win_info {
                        let title = if wi.title.is_empty() { &wi.app_name } else { &wi.title };
                        let short = truncate_text(title, 44);
                        let tw = ((short.chars().count() as f32 * 7.6 + 26.0) * scale).min(r.w.max(180.0 * scale)).max(90.0 * scale) as i32;
                        let th = (28.0 * scale).round() as i32;
                        let tx = (r.cx() as i32 - tw / 2).clamp(12, (w - tw - 12).max(12));
                        let ty = (r.bottom() as i32 - th - (10.0 * scale) as i32).clamp(12, (h_px - th - 12).max(12));
                        fill_rounded_rect(buf, (w, h_px), (tx, ty, tw, th), th / 2, pill_bg, pill_border);
                        draw_text_opaque(mem_dc, buf, w, h_px, &short, RECT { left: tx + 10, top: ty, right: tx + tw - 10, bottom: ty + th }, fg_ref);
                    }

                    // Circular X close button in the top-right corner of the hovered window.
                    let sz = (28.0 * scale).round() as i32;
                    let cx_btn = (r.right() as i32 - sz / 2 - (4.0 * scale) as i32).clamp(8, w - sz - 8);
                    let cy_btn = (r.y as i32 - sz / 2 + (4.0 * scale) as i32).clamp(8, h_px - sz - 8);
                    fill_rounded_rect(buf, (w, h_px), (cx_btn, cy_btn, sz, sz), sz / 2, (205, 52, 62, 240), (255, 255, 255, 90));
                    draw_text_opaque(mem_dc, buf, w, h_px, "×", RECT { left: cx_btn, top: cy_btn - 1, right: cx_btn + sz, bottom: cy_btn + sz }, 0x00FF_FFFF);
                    hits.push(HitZone { rect: rect(cx_btn as f32, cy_btn as f32, sz as f32, sz as f32), target: HitTarget::CloseWin(placed.hwnd) });
                } else if placed.small_badge {
                    if let Some(wi) = win_info {
                        let short = truncate_text(&wi.app_name, 18);
                        let tw = ((short.chars().count() as f32 * 7.5 + 22.0) * scale).min(r.w.max(80.0 * scale)) as i32;
                        let th = (24.0 * scale).round() as i32;
                        let tx = r.cx() as i32 - tw / 2;
                        let ty = r.cy() as i32 - th / 2;
                        fill_rounded_rect(buf, (w, h_px), (tx, ty, tw, th), th / 2, pill_bg, pill_border);
                        draw_text_opaque(mem_dc, buf, w, h_px, &short, RECT { left: tx + 6, top: ty, right: tx + tw - 6, bottom: ty + th }, fg_ref);
                    }
                }
            }

            // 2. Top strip: Windows Virtual Desktops + Smoove Workspaces.
            let top_y = (14.0 * scale).round() as i32 + if data.bar_top { data.bar_px } else { 0 };
            let btn_h = (34.0 * scale).round() as i32;
            let gap = (8.0 * scale).round() as i32;
            let mut top_items: Vec<(String, i32, bool, HitTarget)> = Vec::new();
            for (idx, d) in data.desktops.iter().enumerate() {
                let bw = ((d.name.chars().count() as f32 * 7.6 + 26.0) * scale).clamp(84.0 * scale, 180.0 * scale) as i32;
                top_items.push((d.name.clone(), bw, d.current, HitTarget::Desktop(idx)));
            }
            if !data.desktops.is_empty() {
                top_items.push(("+".into(), (34.0 * scale).round() as i32, false, HitTarget::DesktopNew));
                if data.desktops.len() > 1 {
                    top_items.push(("×".into(), (34.0 * scale).round() as i32, false, HitTarget::DesktopClose));
                }
            }
            for (wid, wname) in &data.workspaces {
                let lbl = truncate_text(wname, 18);
                let bw = ((lbl.chars().count() as f32 * 7.6 + 26.0) * scale).clamp(80.0 * scale, 170.0 * scale) as i32;
                top_items.push((lbl, bw, false, HitTarget::Workspace(*wid)));
            }
            let save_lbl = if fr { "+ Espace" } else { "+ Save space" };
            top_items.push((save_lbl.into(), (98.0 * scale).round() as i32, false, HitTarget::WorkspaceSave));

            let pad_x = (10.0 * scale).round() as i32;
            let pad_y = (6.0 * scale).round() as i32;
            let inner_w: i32 = top_items.iter().map(|x| x.1).sum::<i32>() + gap * (top_items.len().saturating_sub(1) as i32);
            let strip_w = (inner_w + pad_x * 2).min(w - 24);
            let strip_x = (w - strip_w) / 2;
            fill_rounded_rect(buf, (w, h_px), (strip_x, top_y, strip_w, btn_h + pad_y * 2), (btn_h + pad_y * 2) / 2, pill_bg, pill_border);

            let mut cx = strip_x + pad_x;
            for (lbl, bw, active, target) in top_items {
                if cx + bw > strip_x + strip_w - pad_x {
                    break;
                }
                let by = top_y + pad_y;
                let bg = if active {
                    (ar, ag, ab, 235)
                } else if data.dark {
                    (255, 255, 255, 22)
                } else {
                    (0, 0, 0, 16)
                };
                let bd = if active { (ar, ag, ab, 255) } else { pill_border };
                fill_rounded_rect(buf, (w, h_px), (cx, by, bw, btn_h), btn_h / 2, bg, bd);
                let txt_col = if active { 0x0010_1014 } else { fg_ref };
                draw_text_opaque(mem_dc, buf, w, h_px, &lbl, RECT { left: cx + 6, top: by, right: cx + bw - 6, bottom: by + btn_h }, txt_col);
                hits.push(HitZone { rect: rect(cx as f32, by as f32, bw as f32, btn_h as f32), target });
                cx += bw + gap;
            }

            // 3. Search filter / App-only pill when active.
            if !data.filter.is_empty() || data.app_only.is_some() {
                let text = if !data.filter.is_empty() {
                    format!("🔍  {}", data.filter)
                } else {
                    let app = data.app_only.as_deref().unwrap_or("");
                    if fr {
                        format!("Fenêtres de {app}")
                    } else {
                        format!("{app} windows")
                    }
                };
                let sw = ((text.chars().count() as f32 * 8.2 + 36.0) * scale).clamp(160.0 * scale, 420.0 * scale) as i32;
                let sh = (34.0 * scale).round() as i32;
                let sx = (w - sw) / 2;
                let sy = top_y + btn_h + pad_y * 2 + (10.0 * scale).round() as i32;
                fill_rounded_rect(buf, (w, h_px), (sx, sy, sw, sh), sh / 2, pill_bg, (ar, ag, ab, 200));
                draw_text_opaque(mem_dc, buf, w, h_px, &text, RECT { left: sx + 12, top: sy, right: sx + sw - 12, bottom: sy + sh }, fg_ref);
            }

            // 4. Bottom minimized-windows dock row (when enabled & non-empty).
            if !data.minimized.is_empty() {
                let dock_h = (36.0 * scale).round() as i32;
                let dock_y = h_px - dock_h - pad_y * 2 - (16.0 * scale).round() as i32 - if !data.bar_top { data.bar_px } else { 0 };
                let mut items: Vec<(String, i32, isize)> = Vec::new();
                for mw in data.minimized.iter().take(10) {
                    let lbl = truncate_text(if mw.title.is_empty() { &mw.app_name } else { &mw.title }, 22);
                    let bw = ((lbl.chars().count() as f32 * 7.4 + 26.0) * scale).clamp(90.0 * scale, 190.0 * scale) as i32;
                    items.push((lbl, bw, mw.hwnd));
                }
                let inner_w: i32 = items.iter().map(|x| x.1).sum::<i32>() + gap * (items.len().saturating_sub(1) as i32);
                let dock_w = (inner_w + pad_x * 2).min(w - 32);
                let dock_x = (w - dock_w) / 2;
                fill_rounded_rect(buf, (w, h_px), (dock_x, dock_y, dock_w, dock_h + pad_y * 2), (dock_h + pad_y * 2) / 2, pill_bg, pill_border);
                let mut mx = dock_x + pad_x;
                for (lbl, bw, hw) in items {
                    if mx + bw > dock_x + dock_w - pad_x {
                        break;
                    }
                    let my = dock_y + pad_y;
                    let bg = if data.dark { (255, 255, 255, 20) } else { (0, 0, 0, 14) };
                    fill_rounded_rect(buf, (w, h_px), (mx, my, bw, dock_h), dock_h / 2, bg, pill_border);
                    draw_text_opaque(mem_dc, buf, w, h_px, &lbl, RECT { left: mx + 8, top: my, right: mx + bw - 8, bottom: my + dock_h }, dim_ref);
                    hits.push(HitZone { rect: rect(mx as f32, my as f32, bw as f32, dock_h as f32), target: HitTarget::Minimized(hw) });
                    mx += bw + gap;
                }
            }

            SelectObject(mem_dc, old_font);
            let _ = DeleteObject(ui_font.into());
        }

        let pt_src = POINT { x: 0, y: 0 };
        let pt_dst = POINT { x: m.x, y: m.y };
        let sz = SIZE { cx: w, cy: h_px };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(h, Some(screen_dc), Some(&pt_dst), Some(&sz), Some(mem_dc), Some(&pt_src), COLORREF(0), Some(&blend), ULW_ALPHA);

        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }

    hits
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Premultiplied alpha rounded rectangle fill + 1 px crisp border directly into BGRA buffer.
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

/// Draw a thick rounded accent ring strictly outside/around a window rectangle.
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
            let inside_border = if cx > 0 && cy > 0 {
                let d2 = (cx * cx + cy * cy) as f32;
                d2 <= r2 && d2 >= r_in2
            } else {
                lx < thick || lx >= rw - thick || ly < thick || ly >= rh - thick
            };
            if inside_border {
                let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
                buf[off..off + 4].copy_from_slice(&pc);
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

/// Draw crisp GDI text into a premultiplied layered DIB and fix GDI's zeroed alpha byte safely.
unsafe fn draw_text_opaque(dc: HDC, buf: &mut [u8], w: i32, h: i32, text: &str, mut rc: RECT, color_ref: u32) {
    let x0 = rc.left.max(0);
    let y0 = rc.top.max(0);
    let x1 = rc.right.min(w);
    let y1 = rc.bottom.min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    // Snapshot pre-text pixels inside the text rect so we know exactly which pixels GDI touched.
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
