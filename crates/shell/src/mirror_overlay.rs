//! Attached companion overlay for the live `"Phone Mirroring"` (`smoove-mirror.exe`) window:
//! - Floating top-right burger button (`☰`) anchored to the mirror window
//! - Slide-out companion sidebar with mouse-clickable remote controls, view toggles, resize snaps,
//!   and all official `Genymobile/scrcpy` keyboard shortcuts (clickable too!)
//! - Automatic single-entry Lockscreen Passcode overlay when Android locks / goes black
//!   (type PIN/password once → press Enter → wakes, swipes, sends directly to Android, and swaps straight to the live unlocked screen).
//!
//! Runs on a dedicated lightweight Win32 thread ONLY while `"Phone Mirroring"` is open — 0% CPU and 0 RAM at rest.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::*;

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP_REQ: AtomicBool = AtomicBool::new(false);
static DARK_MODE: AtomicBool = AtomicBool::new(true);
static ACCENT_BGR: AtomicU32 = AtomicU32::new(0x00FF_840A); // BGR

const CLASS_BURGER: PCWSTR = w!("SmooveMirrorBurger");
const CLASS_DRAWER: PCWSTR = w!("SmooveMirrorDrawer");
const CLASS_UNLOCK: PCWSTR = w!("SmooveMirrorUnlock");
const TIMER_TRACK: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const ID_PIN_EDIT: usize = 101;
const ID_PIN_BTN: usize = 102;
const ID_PIN_CLOSE: usize = 103;

const BURGER_SZ: i32 = 30;
const DRAWER_W: i32 = 276;
const DRAWER_H: i32 = 556;
const UNLOCK_W: i32 = 286;
const UNLOCK_H: i32 = 122;

#[derive(Clone)]
struct HitAction {
    rect: RECT,
    label: &'static str,
    keys: &'static str,
    kind: ActionKind,
}

#[derive(Clone, Copy)]
enum ActionKind {
    CloseDrawer,
    AdbKey(u32),
    Notifications,
    SendFiles,
    Resize(smooth_platform::scrcpy::MirrorSize),
    ToggleTopmost,
    OpenUnlock,
    Shortcut(u16, bool),
}

struct OverlayState {
    mirror: HWND,
    serial: String,
    burger: HWND,
    drawer: HWND,
    unlock: HWND,
    pin_edit: HWND,
    orig_edit_proc: isize,
    drawer_open: bool,
    topmost: bool,
    locked_now: Arc<AtomicBool>,
    unlock_dismissed_for_cycle: bool,
    unlock_forced: bool,
    unlock_shown: bool,
    hover_burger: bool,
    hover_drawer_idx: Option<usize>,
    drawer_items: Vec<HitAction>,
    last_rect: RECT,
    font_ui: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    bg_brush: HBRUSH,
}

thread_local! {
    static STATE: RefCell<Option<OverlayState>> = const { RefCell::new(None) };
}

fn pack_bgr((r, g, b): (u8, u8, u8)) -> u32 {
    (b as u32) << 16 | (g as u32) << 8 | (r as u32)
}

fn theme_colors() -> (COLORREF, COLORREF, COLORREF, COLORREF, COLORREF, COLORREF) {
    let dark = DARK_MODE.load(Ordering::Relaxed);
    let accent = COLORREF(ACCENT_BGR.load(Ordering::Relaxed));
    if dark {
        (
            COLORREF(0x001E_1C1A), // bg
            COLORREF(0x002B_2826), // card/well
            COLORREF(0x003B_3734), // hover
            COLORREF(0x00F6_F6F8), // text
            COLORREF(0x00A8_A4A0), // dim
            accent,
        )
    } else {
        (
            COLORREF(0x00F6_F6F8), // bg
            COLORREF(0x00E8_E8EC), // card/well
            COLORREF(0x00DC_DCE2), // hover
            COLORREF(0x0018_181B), // text
            COLORREF(0x0060_6068), // dim
            accent,
        )
    }
}

/// Update live theme & accent colors used by the companion overlay.
pub fn update_theme(dark: bool, accent_rgb: (u8, u8, u8)) {
    DARK_MODE.store(dark, Ordering::Relaxed);
    ACCENT_BGR.store(pack_bgr(accent_rgb), Ordering::Relaxed);
}

/// Signal the companion overlay thread (if running) to shut down cleanly.
pub fn stop() {
    STOP_REQ.store(true, Ordering::Relaxed);
}

/// Ensure the attached burger-menu + single-entry Lockscreen overlay is running for the live `"Phone Mirroring"` window.
pub fn ensure_attached(serial: String, dark: bool, accent_rgb: (u8, u8, u8)) {
    update_theme(dark, accent_rgb);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP_REQ.store(false, Ordering::Relaxed);
    let _ = std::thread::Builder::new().name("mirror-overlay".into()).spawn(move || {
        run_overlay_thread(serial);
        RUNNING.store(false, Ordering::SeqCst);
    });
}

fn run_overlay_thread(serial: String) {
    // Wait briefly for scrcpy to create its `"Phone Mirroring"` window.
    let mut mirror_raw = None;
    for _ in 0..45 {
        if STOP_REQ.load(Ordering::Relaxed) {
            return;
        }
        if let Some(h) = smooth_platform::scrcpy::find_mirror_hwnd() {
            mirror_raw = Some(h);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    let Some(mirror_id) = mirror_raw else { return };
    let mirror = HWND(mirror_id as _);

    let locked_flag = Arc::new(AtomicBool::new(false));
    let poller_stop = Arc::new(AtomicBool::new(false));
    // Background lock-state monitor ONLY while Phone Mirroring window is alive!
    {
        let lf = locked_flag.clone();
        let ps = poller_stop.clone();
        let ser = serial.clone();
        let _ = std::thread::Builder::new().name("mirror-lock-watch".into()).spawn(move || {
            while !ps.load(Ordering::Relaxed) && !STOP_REQ.load(Ordering::Relaxed) {
                if smooth_platform::scrcpy::find_mirror_hwnd().is_none() {
                    break;
                }
                let locked = if ser.is_empty() { false } else { smooth_platform::scrcpy::is_device_locked(&ser) };
                lf.store(locked, Ordering::Relaxed);
                for _ in 0..12 {
                    if ps.load(Ordering::Relaxed) || STOP_REQ.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        });
    }

    unsafe {
        let hi = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(_) => {
                poller_stop.store(true, Ordering::Relaxed);
                return;
            }
        };

        register_class(hi.into(), CLASS_BURGER, Some(burger_proc));
        register_class(hi.into(), CLASS_DRAWER, Some(drawer_proc));
        register_class(hi.into(), CLASS_UNLOCK, Some(unlock_proc));

        let ex_noact = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let ex_act = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let Ok(burger) = CreateWindowExW(ex_noact, CLASS_BURGER, w!(""), WS_POPUP, 0, 0, BURGER_SZ, BURGER_SZ, None, None, Some(hi.into()), None) else {
            poller_stop.store(true, Ordering::Relaxed);
            return;
        };
        let Ok(drawer) = CreateWindowExW(ex_noact, CLASS_DRAWER, w!(""), WS_POPUP, 0, 0, DRAWER_W, DRAWER_H, None, None, Some(hi.into()), None) else {
            let _ = DestroyWindow(burger);
            poller_stop.store(true, Ordering::Relaxed);
            return;
        };
        let Ok(unlock) = CreateWindowExW(ex_act, CLASS_UNLOCK, w!(""), WS_POPUP, 0, 0, UNLOCK_W, UNLOCK_H, None, None, Some(hi.into()), None) else {
            let _ = DestroyWindow(burger);
            let _ = DestroyWindow(drawer);
            poller_stop.store(true, Ordering::Relaxed);
            return;
        };

        for w in [burger, drawer, unlock] {
            let round = DWMWCP_ROUND.0 as u32;
            let _ = DwmSetWindowAttribute(w, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
            let dark = DARK_MODE.load(Ordering::Relaxed) as u32;
            let _ = DwmSetWindowAttribute(w, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        }

        let font_ui = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, FONT_CHARSET(0), FONT_OUTPUT_PRECISION(0), FONT_CLIP_PRECISION(0), CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let font_bold = CreateFontW(-13, 0, 0, 0, 600, 0, 0, 0, FONT_CHARSET(0), FONT_OUTPUT_PRECISION(0), FONT_CLIP_PRECISION(0), CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let font_small = CreateFontW(-11, 0, 0, 0, 600, 0, 0, 0, FONT_CHARSET(0), FONT_OUTPUT_PRECISION(0), FONT_CLIP_PRECISION(0), CLEARTYPE_QUALITY, 0, w!("Segoe UI"));

        // Native masked password input + Unlock + Close controls inside the single-entry Unlock overlay.
        let pin_edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            w!(""),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_PASSWORD as u32 | ES_AUTOHSCROLL as u32),
            16,
            52,
            174,
            28,
            Some(unlock),
            Some(HMENU(ID_PIN_EDIT as _)),
            Some(hi.into()),
            None,
        )
        .unwrap_or(HWND::default());
        let _ = SendMessageW(pin_edit, WM_SETFONT, Some(WPARAM(font_ui.0 as usize)), Some(LPARAM(1)));
        let orig_edit_proc = SetWindowLongPtrW(pin_edit, GWLP_WNDPROC, pin_edit_proc as *const () as usize as isize);

        let unlock_btn = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            w!("Unlock"),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32),
            198,
            51,
            72,
            30,
            Some(unlock),
            Some(HMENU(ID_PIN_BTN as _)),
            Some(hi.into()),
            None,
        )
        .unwrap_or(HWND::default());
        let _ = SendMessageW(unlock_btn, WM_SETFONT, Some(WPARAM(font_bold.0 as usize)), Some(LPARAM(1)));

        let close_btn = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            w!("×"),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | BS_PUSHBUTTON as u32),
            UNLOCK_W - 32,
            8,
            22,
            22,
            Some(unlock),
            Some(HMENU(ID_PIN_CLOSE as _)),
            Some(hi.into()),
            None,
        )
        .unwrap_or(HWND::default());
        let _ = SendMessageW(close_btn, WM_SETFONT, Some(WPARAM(font_bold.0 as usize)), Some(LPARAM(1)));

        let (bg, ..) = theme_colors();
        let bg_brush = CreateSolidBrush(bg);

        let items = build_drawer_layout();
        STATE.with(|s| {
            *s.borrow_mut() = Some(OverlayState {
                mirror,
                serial,
                burger,
                drawer,
                unlock,
                pin_edit,
                orig_edit_proc,
                drawer_open: false,
                topmost: false,
                locked_now: locked_flag,
                unlock_dismissed_for_cycle: false,
                unlock_forced: false,
                unlock_shown: false,
                hover_burger: false,
                hover_drawer_idx: None,
                drawer_items: items,
                last_rect: RECT::default(),
                font_ui,
                font_bold,
                font_small,
                bg_brush,
            });
        });

        let _ = SetTimer(Some(burger), TIMER_TRACK, 60, None);
        sync_positions();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        poller_stop.store(true, Ordering::Relaxed);
        STATE.with(|s| {
            if let Some(st) = s.borrow_mut().take() {
                let _ = KillTimer(Some(st.burger), TIMER_TRACK);
                let _ = DestroyWindow(st.unlock);
                let _ = DestroyWindow(st.drawer);
                let _ = DestroyWindow(st.burger);
                let _ = DeleteObject(st.font_ui.into());
                let _ = DeleteObject(st.font_bold.into());
                let _ = DeleteObject(st.font_small.into());
                let _ = DeleteObject(st.bg_brush.into());
            }
        });
    }
}

unsafe fn draw_str(hdc: HDC, s: &str, r: &mut RECT, flags: DRAW_TEXT_FORMAT) {
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(hdc, &mut wide, r, flags);
}

unsafe fn register_class(hi: windows::Win32::Foundation::HINSTANCE, name: PCWSTR, proc: WNDPROC) {
    let wc = WNDCLASSW { hInstance: hi, lpszClassName: name, lpfnWndProc: proc, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
    let _ = RegisterClassW(&wc);
}

fn build_drawer_layout() -> Vec<HitAction> {
    let mut items = Vec::new();
    // Close button in header
    items.push(HitAction { rect: RECT { left: DRAWER_W - 36, top: 10, right: DRAWER_W - 10, bottom: 34 }, label: "×", keys: "", kind: ActionKind::CloseDrawer });

    // Row 1: Android nav buttons
    let row1: [(&str, ActionKind); 4] = [("Back", ActionKind::AdbKey(4)), ("Home", ActionKind::AdbKey(3)), ("Apps", ActionKind::AdbKey(187)), ("Power", ActionKind::AdbKey(26))];
    let bw = (DRAWER_W - 24 - 18) / 4;
    for (i, (lbl, kind)) in row1.into_iter().enumerate() {
        let x = 12 + i as i32 * (bw + 6);
        items.push(HitAction { rect: RECT { left: x, top: 44, right: x + bw, bottom: 72 }, label: lbl, keys: "", kind });
    }

    // Row 2: Media / Shade / Files
    let row2: [(&str, ActionKind); 4] = [("Vol −", ActionKind::AdbKey(25)), ("Vol +", ActionKind::AdbKey(24)), ("Shade", ActionKind::Notifications), ("Send", ActionKind::SendFiles)];
    for (i, (lbl, kind)) in row2.into_iter().enumerate() {
        let x = 12 + i as i32 * (bw + 6);
        items.push(HitAction { rect: RECT { left: x, top: 78, right: x + bw, bottom: 106 }, label: lbl, keys: "", kind });
    }

    // Row 3: Window size + On Top + Unlock
    let row3: [(&str, ActionKind); 5] = [
        ("S", ActionKind::Resize(smooth_platform::scrcpy::MirrorSize::Compact)),
        ("M", ActionKind::Resize(smooth_platform::scrcpy::MirrorSize::Medium)),
        ("L", ActionKind::Resize(smooth_platform::scrcpy::MirrorSize::Large)),
        ("On Top", ActionKind::ToggleTopmost),
        ("Unlock", ActionKind::OpenUnlock),
    ];
    let widths = [32, 32, 32, 72, 60];
    let mut rx = 12;
    for ((lbl, kind), w) in row3.into_iter().zip(widths) {
        items.push(HitAction { rect: RECT { left: rx, top: 116, right: rx + w, bottom: 144 }, label: lbl, keys: "", kind });
        rx += w + 6;
    }

    // Official Genymobile/scrcpy keyboard shortcuts (all clickable with mouse!)
    let shortcuts: [(&str, &str, u16, bool); 14] = [
        ("Alt+F", "Fullscreen", b'F' as u16, false),
        ("Alt+H", "Home", b'H' as u16, false),
        ("Alt+B", "Back", b'B' as u16, false),
        ("Alt+S", "App switch", b'S' as u16, false),
        ("Alt+O", "Turn screen off", b'O' as u16, false),
        ("Alt+Shift+O", "Turn screen on", b'O' as u16, true),
        ("Alt+P", "Power", b'P' as u16, false),
        ("Alt+↑", "Volume up", VK_UP.0, false),
        ("Alt+↓", "Volume down", VK_DOWN.0, false),
        ("Alt+N", "Notifications", b'N' as u16, false),
        ("Alt+R", "Rotate screen", b'R' as u16, false),
        ("Alt+G", "Resize 1:1", b'G' as u16, false),
        ("Alt+W", "Fit borders", b'W' as u16, false),
        ("Alt+V", "Paste to phone", b'V' as u16, false),
    ];
    let mut y = 174;
    for (keys, lbl, vk, shift) in shortcuts {
        items.push(HitAction { rect: RECT { left: 12, top: y, right: DRAWER_W - 12, bottom: y + 25 }, label: lbl, keys, kind: ActionKind::Shortcut(vk, shift) });
        y += 27;
    }
    items
}

fn sync_positions() {
    STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(st) = guard.as_mut() else { return };
        unsafe {
            if STOP_REQ.load(Ordering::Relaxed) || !IsWindow(Some(st.mirror)).as_bool() {
                PostQuitMessage(0);
                return;
            }
            let minimized = IsIconic(st.mirror).as_bool() || !IsWindowVisible(st.mirror).as_bool();
            let fg = GetForegroundWindow();
            let mirror_related = fg == st.mirror || fg == st.burger || fg == st.drawer || fg == st.unlock || GetParent(fg).ok() == Some(st.unlock);
            if minimized || (!mirror_related && !st.topmost && !st.drawer_open && !st.unlock_shown) {
                let _ = ShowWindow(st.burger, SW_HIDE);
                let _ = ShowWindow(st.drawer, SW_HIDE);
                if minimized {
                    let _ = ShowWindow(st.unlock, SW_HIDE);
                    st.unlock_shown = false;
                }
                return;
            }

            let mut rc = RECT::default();
            if GetWindowRect(st.mirror, &mut rc).is_err() {
                return;
            }
            let moved = rc != st.last_rect;
            st.last_rect = rc;

            // Place floating top-right burger button cleanly inside the mirror window's top-right corner.
            let bx = (rc.right - BURGER_SZ - 14).max(rc.left + 8);
            let by = rc.top + 38;
            let _ = SetWindowPos(st.burger, Some(HWND_TOPMOST), bx, by, BURGER_SZ, BURGER_SZ, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if moved {
                let _ = InvalidateRect(Some(st.burger), None, false);
            }

            // Place slide-out companion drawer next to right edge (or left edge if near right monitor edge).
            if st.drawer_open {
                let mon_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1920);
                let mon_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
                let dx = if rc.right + 8 + DRAWER_W <= mon_x + mon_w { rc.right + 8 } else { (rc.left - DRAWER_W - 8).max(mon_x + 8) };
                let dy = rc.top.max(8);
                let _ = SetWindowPos(st.drawer, Some(HWND_TOPMOST), dx, dy, DRAWER_W, DRAWER_H, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                let _ = ShowWindow(st.drawer, SW_HIDE);
            }

            // Automatic single-entry Lockscreen Passcode overlay!
            let locked = st.locked_now.load(Ordering::Relaxed);
            if !locked {
                st.unlock_dismissed_for_cycle = false;
            }
            let want_unlock = (locked && !st.unlock_dismissed_for_cycle) || st.unlock_forced;
            if want_unlock {
                let ux = rc.left + ((rc.right - rc.left) - UNLOCK_W) / 2;
                let uy = rc.top + ((rc.bottom - rc.top) - UNLOCK_H) / 2;
                let just_opened = !st.unlock_shown;
                st.unlock_shown = true;
                let flags = if just_opened { SWP_SHOWWINDOW } else { SWP_NOACTIVATE | SWP_SHOWWINDOW };
                let _ = SetWindowPos(st.unlock, Some(HWND_TOPMOST), ux, uy, UNLOCK_W, UNLOCK_H, flags);
                if just_opened {
                    let _ = SetForegroundWindow(st.unlock);
                    let _ = SetFocus(Some(st.pin_edit));
                }
            } else if st.unlock_shown {
                st.unlock_shown = false;
                let _ = SetWindowTextW(st.pin_edit, w!(""));
                let _ = ShowWindow(st.unlock, SW_HIDE);
            }
        }
    });
}

fn submit_unlock_pin() {
    let payload: Option<(String, String, HWND)> = STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let st = guard.as_mut()?;
        unsafe {
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(st.pin_edit, &mut buf) as usize;
            let pin = String::from_utf16_lossy(&buf[..len]).trim().to_string();
            // Wipe edit field & stack buffer immediately.
            let _ = SetWindowTextW(st.pin_edit, w!(""));
            buf.fill(0);
            if pin.is_empty() {
                return None;
            }
            st.unlock_dismissed_for_cycle = true;
            st.unlock_forced = false;
            st.unlock_shown = false;
            let _ = ShowWindow(st.unlock, SW_HIDE);
            let _ = SetForegroundWindow(st.mirror);
            Some((st.serial.clone(), pin, st.mirror))
        }
    });
    if let Some((serial, mut pin, mirror)) = payload {
        let mirror_raw = mirror.0 as isize;
        let _ = std::thread::Builder::new().name("mirror-unlock-send".into()).spawn(move || {
            let _ = smooth_platform::scrcpy::unlock_with_pin(&serial, &pin);
            // Zero sensitive bytes out of RAM.
            unsafe {
                for b in pin.as_bytes_mut() {
                    std::ptr::write_volatile(b, 0);
                }
                let _ = SetForegroundWindow(HWND(mirror_raw as _));
            }
        });
    }
}

fn run_drawer_action(kind: ActionKind) {
    let (serial, mirror) = STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(st) = guard.as_mut() else { return (String::new(), HWND::default()) };
        match kind {
            ActionKind::CloseDrawer => {
                st.drawer_open = false;
                unsafe {
                    let _ = ShowWindow(st.drawer, SW_HIDE);
                    let _ = InvalidateRect(Some(st.burger), None, false);
                }
            }
            ActionKind::ToggleTopmost => {
                st.topmost ^= true;
                let on = st.topmost;
                smooth_platform::scrcpy::set_mirror_topmost(on);
                unsafe {
                    let _ = InvalidateRect(Some(st.drawer), None, false);
                }
            }
            ActionKind::OpenUnlock => {
                st.unlock_forced = true;
                st.unlock_dismissed_for_cycle = false;
            }
            _ => {}
        }
        (st.serial.clone(), st.mirror)
    });

    match kind {
        ActionKind::CloseDrawer | ActionKind::ToggleTopmost => {}
        ActionKind::OpenUnlock => sync_positions(),
        ActionKind::AdbKey(code) => {
            if !serial.is_empty() {
                let _ = std::thread::spawn(move || {
                    let _ = smooth_platform::scrcpy::send_keyevent(&serial, code);
                });
            }
        }
        ActionKind::Notifications => {
            if !serial.is_empty() {
                let _ = std::thread::spawn(move || {
                    let _ = smooth_platform::scrcpy::expand_notifications(&serial);
                });
            }
        }
        ActionKind::SendFiles => {
            if !serial.is_empty() {
                let _ = std::thread::spawn(move || {
                    let paths = smooth_platform::files::pick_any_files();
                    if !paths.is_empty() {
                        let _ = smooth_platform::scrcpy::push_files(&serial, &paths);
                    }
                });
            }
        }
        ActionKind::Resize(sz) => {
            let _ = smooth_platform::scrcpy::resize_mirror_window(sz);
            sync_positions();
        }
        ActionKind::Shortcut(vk, shift) => {
            let mirror_raw = mirror.0 as isize;
            let _ = std::thread::spawn(move || {
                let _ = smooth_platform::scrcpy::send_scrcpy_shortcut(vk, shift);
                unsafe {
                    let _ = SetForegroundWindow(HWND(mirror_raw as _));
                }
            });
        }
    }
}

unsafe extern "system" fn burger_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if w.0 == TIMER_TRACK => {
            sync_positions();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.drawer_open ^= true;
                    let _ = InvalidateRect(Some(st.burger), None, false);
                }
            });
            sync_positions();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if !st.hover_burger {
                        st.hover_burger = true;
                        let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut tme);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.hover_burger = false;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let (bg, _card, hover, text, _dim, accent) = theme_colors();
            let (open, hovered) = STATE.with(|c| c.borrow().as_ref().map_or((false, false), |s| (s.drawer_open, s.hover_burger)));
            let fill_col = if open {
                accent
            } else if hovered {
                hover
            } else {
                bg
            };
            let fill = CreateSolidBrush(fill_col);
            let rc = RECT { left: 0, top: 0, right: BURGER_SZ, bottom: BURGER_SZ };
            FillRect(hdc, &rc, fill);
            let _ = DeleteObject(fill.into());

            // Draw crisp 3-line burger icon (`☰`).
            let line_col = if open { COLORREF(0x00FF_FFFF) } else { text };
            let pen = CreatePen(PS_SOLID, 2, line_col);
            let old = SelectObject(hdc, pen.into());
            for y in [10, 15, 20] {
                let _ = MoveToEx(hdc, 8, y, None);
                let _ = LineTo(hdc, BURGER_SZ - 8, y);
            }
            SelectObject(hdc, old);
            let _ = DeleteObject(pen.into());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe extern "system" fn drawer_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let pt = POINT { x: (l.0 & 0xffff) as i16 as i32, y: ((l.0 >> 16) & 0xffff) as i16 as i32 };
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let hit = st.drawer_items.iter().position(|it| pt.x >= it.rect.left && pt.x <= it.rect.right && pt.y >= it.rect.top && pt.y <= it.rect.bottom);
                    if hit != st.hover_drawer_idx {
                        st.hover_drawer_idx = hit;
                        let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut tme);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.hover_drawer_idx = None;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let pt = POINT { x: (l.0 & 0xffff) as i16 as i32, y: ((l.0 >> 16) & 0xffff) as i16 as i32 };
            let clicked = STATE.with(|cell| {
                cell.borrow().as_ref().and_then(|st| st.drawer_items.iter().find(|it| pt.x >= it.rect.left && pt.x <= it.rect.right && pt.y >= it.rect.top && pt.y <= it.rect.bottom).map(|it| it.kind))
            });
            if let Some(kind) = clicked {
                run_drawer_action(kind);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let (bg, card, hover, text, dim, accent) = theme_colors();
            let full = RECT { left: 0, top: 0, right: DRAWER_W, bottom: DRAWER_H };
            let bg_b = CreateSolidBrush(bg);
            FillRect(hdc, &full, bg_b);
            let _ = DeleteObject(bg_b.into());
            SetBkMode(hdc, TRANSPARENT);

            STATE.with(|cell| {
                let guard = cell.borrow();
                let Some(st) = guard.as_ref() else { return };

                // Header title
                let old_f = SelectObject(hdc, st.font_bold.into());
                SetTextColor(hdc, text);
                let mut hdr = RECT { left: 14, top: 12, right: DRAWER_W - 44, bottom: 34 };
                draw_str(hdc, "Controls & Shortcuts", &mut hdr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                // Section label for shortcuts
                SelectObject(hdc, st.font_small.into());
                SetTextColor(hdc, dim);
                let mut shdr = RECT { left: 14, top: 152, right: DRAWER_W - 14, bottom: 170 };
                draw_str(hdc, "KEYBOARD SHORTCUTS (CLICK TO RUN)", &mut shdr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                let card_b = CreateSolidBrush(card);
                let hov_b = CreateSolidBrush(hover);
                let acc_b = CreateSolidBrush(accent);
                let null_pen = GetStockObject(NULL_PEN);
                let old_p = SelectObject(hdc, null_pen);

                for (idx, it) in st.drawer_items.iter().enumerate() {
                    let is_hov = st.hover_drawer_idx == Some(idx);
                    let is_active = matches!(it.kind, ActionKind::ToggleTopmost) && st.topmost;
                    let brush = if is_active {
                        acc_b
                    } else if is_hov {
                        hov_b
                    } else {
                        card_b
                    };
                    let old_b = SelectObject(hdc, brush.into());
                    let _ = RoundRect(hdc, it.rect.left, it.rect.top, it.rect.right, it.rect.bottom, 8, 8);
                    SelectObject(hdc, old_b);

                    if it.keys.is_empty() {
                        SelectObject(hdc, st.font_small.into());
                        SetTextColor(hdc, if is_active { COLORREF(0x00FF_FFFF) } else { text });
                        let mut r = it.rect;
                        draw_str(hdc, it.label, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                    } else {
                        SelectObject(hdc, st.font_small.into());
                        SetTextColor(hdc, accent);
                        let mut kr = RECT { left: it.rect.left + 8, top: it.rect.top, right: it.rect.left + 94, bottom: it.rect.bottom };
                        draw_str(hdc, it.keys, &mut kr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                        SelectObject(hdc, st.font_ui.into());
                        SetTextColor(hdc, text);
                        let mut lr = RECT { left: it.rect.left + 96, top: it.rect.top, right: it.rect.right - 8, bottom: it.rect.bottom };
                        draw_str(hdc, it.label, &mut lr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    }
                }

                SelectObject(hdc, old_p);
                SelectObject(hdc, old_f);
                let _ = DeleteObject(card_b.into());
                let _ = DeleteObject(hov_b.into());
                let _ = DeleteObject(acc_b.into());
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe extern "system" fn unlock_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = w.0 & 0xffff;
            if id == ID_PIN_BTN {
                submit_unlock_pin();
                return LRESULT(0);
            }
            if id == ID_PIN_CLOSE {
                STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.unlock_dismissed_for_cycle = true;
                        st.unlock_forced = false;
                        st.unlock_shown = false;
                        let _ = SetWindowTextW(st.pin_edit, w!(""));
                        let _ = ShowWindow(st.unlock, SW_HIDE);
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let (bg, _card, _hover, text, dim, _accent) = theme_colors();
            let full = RECT { left: 0, top: 0, right: UNLOCK_W, bottom: UNLOCK_H };
            let bg_b = CreateSolidBrush(bg);
            FillRect(hdc, &full, bg_b);
            let _ = DeleteObject(bg_b.into());
            SetBkMode(hdc, TRANSPARENT);
            STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    let old_f = SelectObject(hdc, st.font_bold.into());
                    SetTextColor(hdc, text);
                    let mut r1 = RECT { left: 16, top: 10, right: UNLOCK_W - 38, bottom: 30 };
                    draw_str(hdc, "Phone locked", &mut r1, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                    SelectObject(hdc, st.font_small.into());
                    SetTextColor(hdc, dim);
                    let mut r2 = RECT { left: 16, top: 30, right: UNLOCK_W - 16, bottom: 48 };
                    draw_str(hdc, "Enter PIN once — unlocks phone directly", &mut r2, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                    let mut r3 = RECT { left: 16, top: 90, right: UNLOCK_W - 16, bottom: 112 };
                    draw_str(hdc, "Press Enter to unlock (PIN is never saved)", &mut r3, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    SelectObject(hdc, old_f);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe extern "system" fn pin_edit_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_KEYDOWN {
        let vk = w.0 as u16;
        if vk == VK_RETURN.0 {
            submit_unlock_pin();
            return LRESULT(0);
        }
        if vk == VK_ESCAPE.0 {
            STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.unlock_dismissed_for_cycle = true;
                    st.unlock_forced = false;
                    st.unlock_shown = false;
                    let _ = SetWindowTextW(st.pin_edit, w!(""));
                    let _ = ShowWindow(st.unlock, SW_HIDE);
                }
            });
            return LRESULT(0);
        }
    }
    let orig = STATE.with(|c| c.borrow().as_ref().map_or(0, |s| s.orig_edit_proc));
    if orig != 0 {
        let proc: WNDPROC = Some(std::mem::transmute::<isize, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>(orig));
        CallWindowProcW(proc, hwnd, msg, w, l)
    } else {
        DefWindowProcW(hwnd, msg, w, l)
    }
}
