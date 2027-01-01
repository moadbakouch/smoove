//! B2 (Desktop right-click menu) & B3 (Explorer Ctrl+right-click file menu) + shared Explorer
//! selection reader (also used by C4 Smoove Preview).
//! Uses ONLY documented Windows Shell COM interfaces (`IShellWindows`, `IShellBrowser`, `IFolderView2`)
//! and `SHFileOperationW` — never injects code or allocates memory inside Explorer.
use crate::util::{hwnd, id, take};
use crate::Post;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Events posted by the optional low-level mouse hook (installed ONLY when B2, B3, Titlebar menu, or Stage Manager desktop-click is enabled and NOT in a game).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseHit {
    /// Right-click on the desktop at screen physical pixels `(x, y)`.
    Desktop(i32, i32),
    /// Clean single left-click on empty desktop wallpaper at `(x, y)` (Stage Manager Reveal Desktop).
    DesktopLeft(i32, i32),
    /// Right-click (or Ctrl+Right-click) inside an Explorer window (`hwnd`) at screen physical pixels `(x, y)`.
    Explorer(isize, i32, i32),
    /// Right-click on a normal desktop window's titlebar (`HTCAPTION`) at screen physical pixels `(x, y)`.
    Titlebar(isize, i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapHalf {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopIconSize {
    Large,
    Medium,
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopSort {
    Name,
    Size,
    Type,
    Date,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewItemKind {
    Folder,
    TextFile,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopState {
    pub icon_size: i32,
    pub auto_arrange: bool,
    pub show_icons: bool,
}

pub static DESKTOP_MENU: AtomicBool = AtomicBool::new(false);
pub static DESKTOP_ICONS: AtomicBool = AtomicBool::new(true);
pub static FILE_MENU: AtomicBool = AtomicBool::new(false);
pub static EXPLORER_NORMAL_CLICK: AtomicBool = AtomicBool::new(true);
pub static TITLEBAR_MENU: AtomicBool = AtomicBool::new(false);
pub static STAGE_DESKTOP_CLICK: AtomicBool = AtomicBool::new(false);

static THREAD: AtomicU32 = AtomicU32::new(0);
static STARTING: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
static SWALLOW_UP: AtomicBool = AtomicBool::new(false);

const OURS: usize = 0x534d_4f4f;

thread_local! {
    static POST: std::cell::RefCell<Option<Post<MouseHit>>> = const { std::cell::RefCell::new(None) };
    /// Tracks a clean left-button-down on empty desktop `(x, y, tick_ms)` so marquee drags and double-clicks are never intercepted.
    static LEFT_DOWN: std::cell::Cell<Option<(i32, i32, u32)>> = const { std::cell::Cell::new(None) };
    static LAST_LEFT_UP: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn is_desktop_hwnd(h: HWND) -> bool {
    if h.is_invalid() {
        return false;
    }
    let cls = class_of(h);
    let is_desktop = if cls == "SysListView32" {
        let parent = unsafe { GetParent(h) }.unwrap_or_default();
        !parent.is_invalid() && class_of(parent) == "SHELLDLL_DefView"
    } else {
        matches!(cls.as_str(), "SHELLDLL_DefView" | "Progman" | "WorkerW")
    };
    if !is_desktop {
        return false;
    }
    let root = unsafe { GetAncestor(h, GA_ROOT) };
    matches!(class_of(root).as_str(), "Progman" | "WorkerW")
}

/// Fast-path classification used inside `WH_MOUSE_LL`: returns `Some(MouseHit)` ONLY on
/// right-button-down when B2, B3, or Titlebar menu applies; every `WM_MOUSEMOVE` exits in one integer check.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn classify_mouse(msg: u32, extra: usize, pt: POINT, desktop_on: bool, file_on: bool, file_normal: bool, titlebar_on: bool, shift: bool, ctrl: bool) -> Option<MouseHit> {
    if msg != WM_RBUTTONDOWN || extra == OURS {
        return None;
    }
    if shift {
        return None;
    }
    let h = unsafe { WindowFromPoint(pt) };
    if h.is_invalid() {
        return None;
    }
    let cls = class_of(h);
    if desktop_on && !ctrl && is_desktop_hwnd(h) {
        return Some(MouseHit::Desktop(pt.x, pt.y));
    }
    let root = unsafe { GetAncestor(h, GA_ROOT) };
    if file_on && (file_normal || ctrl) && !root.is_invalid() && class_of(root) == "CabinetWClass" && matches!(cls.as_str(), "DirectUIHWND" | "SysListView32" | "SHELLDLL_DefView" | "UIItemsView") {
        return Some(MouseHit::Explorer(id(root), pt.x, pt.y));
    }
    if titlebar_on && !ctrl && !root.is_invalid() && !is_desktop_hwnd(root) {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(root, Some(&mut pid));
        }
        if pid != 0 && pid != std::process::id() {
            let lparam = LPARAM((((pt.y as u16 as usize) << 16) | (pt.x as u16 as usize)) as isize);
            let mut hit = 0usize;
            let ok = unsafe { SendMessageTimeoutW(root, WM_NCHITTEST, WPARAM(0), lparam, SMTO_ABORTIFHUNG | SMTO_BLOCK, 15, Some(&mut hit)) };
            if ok.0 != 0 && hit == HTCAPTION as usize {
                return Some(MouseHit::Titlebar(id(root), pt.x, pt.y));
            }
        }
    }
    None
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let raw_msg = w.0 as u32;
        // Zero-cost fast path for 1000 Hz mouse movement: single integer comparison!
        if code == HC_ACTION as i32 && matches!(raw_msg, WM_RBUTTONDOWN | WM_RBUTTONUP | WM_LBUTTONDOWN | WM_LBUTTONUP) && THREAD.load(Relaxed) == GetCurrentThreadId() {
            // WH_MOUSE_LL sees physical buttons before Windows swaps them for left-handed mice (`SM_SWAPBUTTON`).
            let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
            let msg = if swapped {
                match raw_msg {
                    WM_LBUTTONDOWN => WM_RBUTTONDOWN,
                    WM_LBUTTONUP => WM_RBUTTONUP,
                    WM_RBUTTONDOWN => WM_LBUTTONDOWN,
                    WM_RBUTTONUP => WM_LBUTTONUP,
                    other => other,
                }
            } else {
                raw_msg
            };
            let info = &*(l.0 as *const MSLLHOOKSTRUCT);
            if msg == WM_RBUTTONUP && info.dwExtraInfo != OURS {
                if SWALLOW_UP.swap(false, Relaxed) {
                    return LRESULT(1);
                }
            } else if msg == WM_RBUTTONDOWN {
                let d_on = DESKTOP_MENU.load(Relaxed);
                let f_on = FILE_MENU.load(Relaxed);
                let t_on = TITLEBAR_MENU.load(Relaxed);
                if d_on || f_on || t_on {
                    let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
                    let ctrl = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0;
                    let f_normal = EXPLORER_NORMAL_CLICK.load(Relaxed);
                    if let Some(hit) = classify_mouse(msg, info.dwExtraInfo, info.pt, d_on, f_on, f_normal, t_on, shift, ctrl) {
                        SWALLOW_UP.store(true, Relaxed);
                        POST.with_borrow(|p| {
                            if let Some(p) = p {
                                p(hit);
                            }
                        });
                        return LRESULT(1);
                    }
                }
                // Clear any stale SWALLOW_UP (e.g. if previous RBUTTONUP was lost over an elevated window).
                if info.dwExtraInfo != OURS {
                    SWALLOW_UP.store(false, Relaxed);
                }
            } else if STAGE_DESKTOP_CLICK.load(Relaxed) && info.dwExtraInfo != OURS {
                if msg == WM_LBUTTONDOWN {
                    let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
                    let ctrl = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0;
                    let alt = GetAsyncKeyState(VK_MENU.0 as i32) < 0;
                    // Never treat a click that dismisses a Windows popup context menu (`#32768`) or active menu loop as a desktop reveal toggle!
                    let menu_open = FindWindowW(w!("#32768"), None).is_ok_and(|mh| !mh.is_invalid() && IsWindowVisible(mh).as_bool()) || {
                        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
                        GetGUIThreadInfo(0, &mut gui).is_ok() && (gui.flags.contains(GUI_INMENUMODE) || gui.flags.contains(GUI_POPUPMENUMODE))
                    };
                    if !shift && !ctrl && !alt && !menu_open && is_desktop_hwnd(WindowFromPoint(info.pt)) {
                        LEFT_DOWN.set(Some((info.pt.x, info.pt.y, info.time)));
                    } else {
                        LEFT_DOWN.set(None);
                    }
                } else if msg == WM_LBUTTONUP {
                    if let Some((dx0, dy0, t0)) = LEFT_DOWN.take() {
                        let moved = (info.pt.x - dx0).abs() <= 6 && (info.pt.y - dy0).abs() <= 6;
                        let quick = info.time.wrapping_sub(t0) <= 450;
                        // Only filter sub-120ms hardware bounce; never drop intentional fast back-and-forth desktop clicks
                        // (clicks on icons are already filtered by `desktop_point_has_icon`), and never reset timer on dropped clicks!
                        let bounce = info.time.wrapping_sub(LAST_LEFT_UP.get()) <= 120;
                        if moved && quick && !bounce {
                            LAST_LEFT_UP.set(info.time);
                            POST.with_borrow(|p| {
                                if let Some(p) = p {
                                    p(MouseHit::DesktopLeft(info.pt.x, info.pt.y));
                                }
                            });
                        }
                    }
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Start the low-level mouse hook thread if not already running.
pub fn start_hook(post: Post<MouseHit>) {
    WANTED.store(true, Relaxed);
    if THREAD.load(Relaxed) != 0 || STARTING.swap(true, Relaxed) {
        return;
    }
    crate::util::thread("mouse-menu", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        // Ensure a Win32 message queue exists BEFORE installing the hook and publishing THREAD so PostThreadMessageW(WM_QUIT) can never miss.
        let mut msg = MSG::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(&mut msg, None, 0, 0, windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE);
        let tid = GetCurrentThreadId();
        POST.set(Some(post));
        let hook = if WANTED.load(Relaxed) { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0).ok() } else { None };
        let keep = hook.is_some() && WANTED.load(Relaxed);
        if keep {
            THREAD.store(tid, Relaxed);
        }
        STARTING.store(false, Relaxed);
        if keep {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Some(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
        POST.set(None);
        SWALLOW_UP.store(false, Relaxed);
        THREAD.compare_exchange(tid, 0, Relaxed, Relaxed).ok();
    });
}

/// Stop the low-level mouse hook thread completely (zero hook overhead when off or during games).
pub fn stop_hook() {
    WANTED.store(false, Relaxed);
    let mut waited = 0u32;
    while STARTING.load(Relaxed) && waited < 40 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        waited += 1;
    }
    let tid = THREAD.swap(0, Relaxed);
    SWALLOW_UP.store(false, Relaxed);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn right_click_inputs(swapped: bool) -> [INPUT; 2] {
    let (down_flag, up_flag) = if swapped { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) } else { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) };
    [
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: down_flag, dwExtraInfo: OURS, ..Default::default() } } },
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: up_flag, dwExtraInfo: OURS, ..Default::default() } } },
    ]
}

fn left_click_inputs(swapped: bool) -> [INPUT; 2] {
    let (down_flag, up_flag) = if swapped { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
    [
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: down_flag, dwExtraInfo: OURS, ..Default::default() } } },
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: up_flag, dwExtraInfo: OURS, ..Default::default() } } },
    ]
}

fn lshift_key_input(up: bool, scan: u16) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LSHIFT, wScan: scan, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } },
    }
}

/// Forward a real right-click at `(x, y)` to Windows (marked `OURS` so our hook ignores it).
/// Respects `SM_SWAPBUTTON` for left-handed mouse setups.
pub fn send_windows_right_click(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let inputs = right_click_inputs(swapped);
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// How to ensure a target item is focused/selected before sending `Shift + Right-Click`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassicSelect {
    /// Target is already selected (or is empty background / multi-selection).
    None,
    /// Desktop icon under `(x, y)`: select via COM `IShellView::SelectItem` so single-click-to-open never launches it.
    DesktopIcon,
    /// Single unfocused Explorer item under `(x, y)`: left-click only when double-click-to-open is active.
    ExplorerItem,
}

fn is_single_click_from_bitfield(bitfield1: i32) -> bool {
    // `SHELLSTATE::fDoubleClickInWebView` (bit 5, 0x20): 1 = double-click to open, 0 = single-click to open.
    (bitfield1 & (1 << 5)) == 0
}

/// Whether Windows Folder Options is configured for "Single-click to open an item (point to select)".
pub fn explorer_single_click_enabled() -> bool {
    let mut ss = SHELLSTATEA::default();
    unsafe {
        SHGetSetSettings(Some(&mut ss), SSF_DOUBLECLICKINWEBVIEW, false);
    }
    is_single_click_from_bitfield(ss._bitfield1)
}

fn visible_classic_menu() -> Option<HWND> {
    unsafe { FindWindowW(w!("#32768"), PCWSTR::null()).ok().filter(|&h| !h.is_invalid() && IsWindowVisible(h).as_bool()) }
}

fn is_new_classic_menu(prior_menu: Option<HWND>, current_menu: Option<HWND>) -> bool {
    current_menu.is_some_and(|h| Some(h) != prior_menu)
}

fn should_send_fallback_left_click(select: ClassicSelect, com_selected: bool, single_click_mode: bool) -> bool {
    match select {
        ClassicSelect::None => false,
        ClassicSelect::DesktopIcon => !com_selected && !single_click_mode,
        ClassicSelect::ExplorerItem => !single_click_mode,
    }
}

/// Select the desktop icon at screen point `(x, y)` via COM `IShellView::SelectItem` without sending a mouse click.
pub fn desktop_select_item_at(x: i32, y: i32) -> bool {
    unsafe {
        with_desktop_view(|view, fv2| {
            if (fv2.GetCurrentFolderFlags().unwrap_or(0) & FWF_NOICONS.0 as u32) != 0 {
                return Some(false);
            }
            let def_view = view.GetWindow().ok()?;
            let list_view = FindWindowExW(Some(def_view), None, w!("SysListView32"), None).ok().filter(|h| !h.is_invalid()).unwrap_or(def_view);
            if list_view.is_invalid() {
                return Some(false);
            }
            let mut origin = POINT { x: 0, y: 0 };
            let _ = ClientToScreen(list_view, &mut origin);
            let count = fv2.ItemCount(SVGIO_ALLVIEW).ok()?;
            let mut mode = FOLDERVIEWMODE::default();
            let mut size = 48i32;
            let _ = fv2.GetViewModeAndIconSize(&mut mode, &mut size);
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(list_view);
            let scale = if dpi >= 96 { dpi as f32 / 96.0 } else { 1.0 };
            let cell_w = (((size + 36).max(68)) as f32 * scale).round() as i32;
            let cell_h = (((size + 46).max(76)) as f32 * scale).round() as i32;
            let pad_x = (12.0 * scale).round() as i32;
            let pad_y = (8.0 * scale).round() as i32;
            for idx in 0..count.min(400) {
                let Ok(pidl) = fv2.Item(idx) else { continue };
                let hit = fv2.GetItemPosition(pidl as *const ITEMIDLIST).ok().is_some_and(|pt| {
                    let sx = origin.x + pt.x;
                    let sy = origin.y + pt.y;
                    x >= sx - pad_x && x <= sx + cell_w && y >= sy - pad_y && y <= sy + cell_h
                });
                if hit {
                    if !def_view.0.is_null() {
                        let _ = SetForegroundWindow(def_view);
                    }
                    if !list_view.0.is_null() {
                        let _ = SetForegroundWindow(list_view);
                    }
                    let sel_flags = (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0) as u32;
                    let ok = view.SelectItem(pidl as *const ITEMIDLIST, sel_flags).is_ok();
                    CoTaskMemFree(Some(pidl as *const _));
                    return Some(ok);
                }
                CoTaskMemFree(Some(pidl as *const _));
            }
            Some(false)
        })
        .unwrap_or(false)
    }
}

/// Forward a tagged Shift+Right-click at `(x, y)` so Windows 11 opens Windows 10's classic context menu directly.
/// Uses `ClassicSelect` to select the target item safely before holding Shift without triggering single-click launch.
pub fn send_windows_classic_right_click(x: i32, y: i32, select: ClassicSelect) {
    let com_selected = if select == ClassicSelect::DesktopIcon { desktop_select_item_at(x, y) } else { false };
    let single_click = if select != ClassicSelect::None && !com_selected { explorer_single_click_enabled() } else { false };
    if should_send_fallback_left_click(select, com_selected, single_click) {
        send_windows_left_click(x, y);
        std::thread::sleep(std::time::Duration::from_millis(25));
    } else if com_selected {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    unsafe {
        let lshift_held = GetAsyncKeyState(VK_LSHIFT.0 as i32) < 0;
        let _ = SetCursorPos(x, y);
        let scan = if !lshift_held { MapVirtualKeyW(VK_LSHIFT.0 as u32, MAPVK_VK_TO_VSC) as u16 } else { 0 };
        if !lshift_held {
            let down = [lshift_key_input(false, scan)];
            SendInput(&down, size_of::<INPUT>() as i32);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let prior_menu = visible_classic_menu();
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let inputs = right_click_inputs(swapped);
        SendInput(&inputs, size_of::<INPUT>() as i32);
        // Hold VK_LSHIFT until a new classic Win32 menu (#32768) appears (polling every 15 ms up to ~200 ms).
        for _ in 0..14 {
            std::thread::sleep(std::time::Duration::from_millis(15));
            if is_new_classic_menu(prior_menu, visible_classic_menu()) {
                break;
            }
        }
        if !lshift_held {
            let up = [lshift_key_input(true, scan)];
            SendInput(&up, size_of::<INPUT>() as i32);
        }
    }
}

/// Forward a tagged left-click at `(x, y)` to select an unselected item under the cursor before querying selection.
pub fn send_windows_left_click(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
        let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let inputs = left_click_inputs(swapped);
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Acquire Explorer's desktop `IFolderView2` and `IShellView` through documented `IShellWindows`.
unsafe fn with_desktop_view<T>(f: impl FnOnce(&IShellView, &IFolderView2) -> Option<T>) -> Option<T> {
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut hwnd_out = 0i32;
        let empty = VARIANT::default();
        let disp = sw.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd_out, SWFO_NEEDDISPATCH).ok()?;
        let sp: IServiceProvider = disp.cast().ok()?;
        let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
        let view: IShellView = browser.QueryActiveShellView().ok()?;
        let fv2: IFolderView2 = view.cast().ok()?;
        f(&view, &fv2)
    }
}

#[derive(Clone)]
struct DesktopIconEntry {
    rect: (i32, i32, i32, i32),
    path: Option<String>,
}

fn desktop_icon_entries(x: i32, y: i32) -> Vec<DesktopIconEntry> {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    struct IconRectCache {
        at: Instant,
        entries: Vec<DesktopIconEntry>,
    }
    static CACHE: OnceLock<Mutex<Option<IconRectCache>>> = OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));

    if let Ok(guard) = cell.lock() {
        if let Some(c) = guard.as_ref() {
            if c.at.elapsed() < Duration::from_millis(1500) {
                return c.entries.clone();
            }
        }
    }

    let entries: Vec<DesktopIconEntry> = unsafe {
        with_desktop_view(|view, fv2| {
            // If "Show desktop icons" is off, icons are hidden and must not intercept clicks.
            if (fv2.GetCurrentFolderFlags().unwrap_or(0) & FWF_NOICONS.0 as u32) != 0 {
                return Some(Vec::new());
            }
            // Resolve the actual desktop SysListView32 / SHELLDLL_DefView handle so ClientToScreen
            // stays exact across multi-monitor negative coordinates and overlapping popups.
            let target = view
                .GetWindow()
                .ok()
                .map(|def| FindWindowExW(Some(def), None, w!("SysListView32"), None).ok().filter(|h| !h.is_invalid()).unwrap_or(def))
                .unwrap_or_else(|| WindowFromPoint(POINT { x, y }));
            if target.is_invalid() {
                return Some(Vec::new());
            }
            let sf: Option<IShellFolder> = fv2.GetFolder().ok();
            let mut origin = POINT { x: 0, y: 0 };
            let _ = ClientToScreen(target, &mut origin);
            let count = fv2.ItemCount(SVGIO_ALLVIEW).ok()?;
            let mut mode = FOLDERVIEWMODE::default();
            let mut size = 48i32;
            let _ = fv2.GetViewModeAndIconSize(&mut mode, &mut size);
            // `GetViewModeAndIconSize` returns 96-DPI logical pixels while `GetItemPosition` is physical!
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(target);
            let scale = if dpi >= 96 { dpi as f32 / 96.0 } else { 1.0 };
            let cell_w = (((size + 36).max(68)) as f32 * scale).round() as i32;
            let cell_h = (((size + 46).max(76)) as f32 * scale).round() as i32;
            let pad_x = (12.0 * scale).round() as i32;
            let pad_y = (8.0 * scale).round() as i32;
            let mut out = Vec::with_capacity((count as usize).min(400));
            for idx in 0..count.min(400) {
                if let Ok(pidl) = fv2.Item(idx) {
                    let pt = fv2.GetItemPosition(pidl as *const ITEMIDLIST).ok();
                    let path = sf
                        .as_ref()
                        .and_then(|folder| SHCreateItemWithParent::<_, IShellItem>(None, folder, pidl as *const ITEMIDLIST).ok())
                        .and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take))
                        .filter(|p| !p.is_empty());
                    CoTaskMemFree(Some(pidl as *const _));
                    if let Some(pt) = pt {
                        let sx = origin.x + pt.x;
                        let sy = origin.y + pt.y;
                        out.push(DesktopIconEntry { rect: (sx - pad_x, sy - pad_y, sx + cell_w, sy + cell_h), path });
                    }
                }
            }
            Some(out)
        })
        .unwrap_or_default()
    };

    if let Ok(mut guard) = cell.lock() {
        *guard = Some(IconRectCache { at: Instant::now(), entries: entries.clone() });
    }
    entries
}

/// Check whether screen point `(x, y)` hits a desktop icon (via `IFolderView2::GetItemPosition`, zero Explorer injection).
pub fn desktop_point_has_icon(x: i32, y: i32) -> bool {
    desktop_icon_entries(x, y).iter().any(|e| {
        let (l, t, r, b) = e.rect;
        x >= l && x <= r && y >= t && y <= b
    })
}

/// Return the filesystem path of the desktop icon under screen point `(x, y)`, if any.
/// Returns `Some(None)` when a virtual shell icon (e.g. Recycle Bin / This PC) is hit with no filesystem path,
/// or `None` when empty wallpaper was clicked.
pub fn desktop_item_at(x: i32, y: i32) -> Option<Option<String>> {
    desktop_icon_entries(x, y).into_iter().find_map(|e| {
        let (l, t, r, b) = e.rect;
        (x >= l && x <= r && y >= t && y <= b).then_some(e.path)
    })
}

/// Select `path` on the Desktop and enter Explorer's native inline rename mode.
pub fn desktop_rename_item(path: &str) {
    let Some(file_name) = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()) else {
        return;
    };
    let name_w: Vec<u16> = file_name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = with_desktop_view(|view, fv2| {
            let sf: IShellFolder = fv2.GetFolder().ok()?;
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let mut attrs = 0u32;
            if sf.ParseDisplayName(HWND::default(), None, PCWSTR(name_w.as_ptr()), None, &mut pidl, &mut attrs).is_err() || pidl.is_null() {
                return None;
            }
            let def_view = view.GetWindow().ok().unwrap_or_default();
            let list_view = FindWindowExW(Some(def_view), None, w!("SysListView32"), None).ok().unwrap_or_default();
            if !def_view.0.is_null() {
                let _ = SetForegroundWindow(def_view);
            }
            if !list_view.0.is_null() {
                let _ = SetForegroundWindow(list_view);
            }
            let sel_flags = (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32;
            let _ = view.SelectItem(pidl as *const ITEMIDLIST, sel_flags);
            CoTaskMemFree(Some(pidl as *const _));
            Some(())
        });
    }
}

/// Read current desktop view state (icon size, auto-arrange, show icons).
pub fn desktop_state() -> DesktopState {
    unsafe {
        with_desktop_view(|_, fv2| {
            let mut mode = FOLDERVIEWMODE::default();
            let mut size = 48i32;
            let _ = fv2.GetViewModeAndIconSize(&mut mode, &mut size);
            let flags = fv2.GetCurrentFolderFlags().unwrap_or(0);
            Some(DesktopState { icon_size: size, auto_arrange: (flags & FWF_AUTOARRANGE.0 as u32) != 0, show_icons: (flags & FWF_NOICONS.0 as u32) == 0 })
        })
        .unwrap_or_default()
    }
}

pub fn desktop_set_icon_size(size: DesktopIconSize) {
    let px = match size {
        DesktopIconSize::Large => 96,
        DesktopIconSize::Medium => 48,
        DesktopIconSize::Small => 32,
    };
    unsafe {
        let _ = with_desktop_view(|_, fv2| {
            let _ = fv2.SetViewModeAndIconSize(FVM_ICON, px);
            Some(())
        });
    }
}

pub fn desktop_toggle_auto_arrange() {
    unsafe {
        let _ = with_desktop_view(|_, fv2| {
            let flags = fv2.GetCurrentFolderFlags().unwrap_or(0);
            let bit = FWF_AUTOARRANGE.0 as u32;
            let next = if flags & bit != 0 { 0 } else { bit };
            let _ = fv2.SetCurrentFolderFlags(bit, next);
            Some(())
        });
    }
}

pub fn desktop_toggle_icons() {
    unsafe {
        let _ = with_desktop_view(|_, fv2| {
            let flags = fv2.GetCurrentFolderFlags().unwrap_or(0);
            let bit = FWF_NOICONS.0 as u32;
            let next = if flags & bit != 0 { 0 } else { bit };
            let _ = fv2.SetCurrentFolderFlags(bit, next);
            Some(())
        });
    }
}

pub fn desktop_sort(by: DesktopSort) {
    let propkey: PROPERTYKEY = match by {
        DesktopSort::Name => PKEY_ItemNameDisplay,
        DesktopSort::Size => PKEY_Size,
        DesktopSort::Type => PKEY_ItemTypeText,
        DesktopSort::Date => PKEY_DateModified,
    };
    let col = SORTCOLUMN { propkey, direction: SORT_ASCENDING };
    unsafe {
        let _ = with_desktop_view(|_, fv2| {
            let _ = fv2.SetSortColumns(&[col]);
            Some(())
        });
    }
}

pub fn desktop_refresh() {
    unsafe {
        let _ = with_desktop_view(|view, _| {
            let _ = view.Refresh();
            Some(())
        });
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

/// Current user's Desktop folder path (UTF-8).
pub fn desktop_path() -> String {
    desktop_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn desktop_dir() -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Create a new non-colliding folder or text file on the user's Desktop,
/// place it at `click_px` when Auto Arrange is off, select it, and enter inline rename mode
/// just like Windows Explorer.
pub fn desktop_create_new(kind: NewItemKind, base_name: &str, click_px: Option<(i32, i32)>) -> Option<PathBuf> {
    let dir = desktop_dir()?;
    let (default_base, ext) = match kind {
        NewItemKind::Folder => ("New folder", ""),
        NewItemKind::TextFile => ("New Text Document", ".txt"),
    };
    let base = if base_name.trim().is_empty() { default_base } else { base_name.trim() };
    let mut created: Option<PathBuf> = None;
    for i in 0..200 {
        // Windows skips "(1)": "New folder", "New folder (2)", "New folder (3)"...
        let name = if i == 0 { format!("{base}{ext}") } else { format!("{base} ({}){ext}", i + 1) };
        let path = dir.join(&name);
        if !path.exists() {
            let ok = match kind {
                NewItemKind::Folder => std::fs::create_dir(&path).is_ok(),
                NewItemKind::TextFile => std::fs::write(&path, b"").is_ok(),
            };
            if ok {
                created = Some(path);
                break;
            }
        }
    }
    let path = created?;
    let file_name = path.file_name()?.to_string_lossy().to_string();

    unsafe {
        // Notify the Shell cleanly for just this item + Desktop folder (no jarring SHCNE_ASSOCCHANGED flash).
        let event = match kind {
            NewItemKind::Folder => SHCNE_MKDIR,
            NewItemKind::TextFile => SHCNE_CREATE,
        };
        let path_w: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let dir_w: Vec<u16> = dir.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        SHChangeNotify(event, SHCNF_PATHW | SHCNF_FLUSH, Some(path_w.as_ptr() as *const _), None);
        SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSH, Some(dir_w.as_ptr() as *const _), None);

        // Wait briefly for Explorer's desktop view to pick up the new item, then position, focus, select, and start rename.
        let name_w: Vec<u16> = file_name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut renamed = false;
        for attempt in 0..16 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            let done = with_desktop_view(|view, fv2| {
                let sf: IShellFolder = fv2.GetFolder().ok()?;
                let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                let mut attrs = 0u32;
                if sf.ParseDisplayName(HWND::default(), None, PCWSTR(name_w.as_ptr()), None, &mut pidl, &mut attrs).is_err() || pidl.is_null() {
                    return None;
                }
                let def_view = view.GetWindow().ok().unwrap_or_default();
                let list_view = FindWindowExW(Some(def_view), None, w!("SysListView32"), None).ok().unwrap_or_default();
                if !def_view.0.is_null() {
                    let _ = SetForegroundWindow(def_view);
                }
                if !list_view.0.is_null() {
                    let _ = SetForegroundWindow(list_view);
                }
                let flags = fv2.GetCurrentFolderFlags().unwrap_or(0);
                let auto_arrange = (flags & FWF_AUTOARRANGE.0 as u32) != 0;
                let sel_flags = (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32;
                let mut positioned = false;
                if !auto_arrange {
                    if let Some((sx, sy)) = click_px {
                        let mut pt = POINT { x: sx, y: sy };
                        if !list_view.0.is_null() {
                            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(list_view, &mut pt);
                        }
                        let pidl_const = pidl as *const ITEMIDLIST;
                        if fv2.SelectAndPositionItems(1, &pidl_const, Some(&pt), sel_flags).is_ok() {
                            positioned = true;
                        }
                    }
                }
                if !positioned {
                    let _ = view.SelectItem(pidl as *const ITEMIDLIST, sel_flags);
                }
                CoTaskMemFree(Some(pidl as *const _));

                // Verify inline Edit control opened; if not, nudge with F2 once.
                std::thread::sleep(std::time::Duration::from_millis(30));
                let has_edit = !list_view.0.is_null() && FindWindowExW(Some(list_view), None, w!("Edit"), None).is_ok();
                if !has_edit && !list_view.0.is_null() {
                    let down = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F2, ..Default::default() } } };
                    let up = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F2, dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } };
                    SendInput(&[down, up], std::mem::size_of::<INPUT>() as i32);
                }
                Some(true)
            });
            if done == Some(true) {
                renamed = true;
                break;
            }
        }
        if !renamed {
            desktop_refresh();
        }
    }
    Some(path)
}

/// Check whether the already-open Windows clipboard has `Preferred DropEffect` set to `DROPEFFECT_MOVE` (Cut).
unsafe fn clipboard_is_cut_open() -> bool {
    unsafe {
        let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        if fmt == 0 {
            return false;
        }
        let mut is_move = false;
        if let Ok(h) = GetClipboardData(fmt) {
            let g = HGLOBAL(h.0);
            if GlobalSize(g) >= 4 {
                let ptr = GlobalLock(g) as *const u32;
                if !ptr.is_null() {
                    let effect = std::ptr::read_unaligned(ptr);
                    is_move = (effect & 2) != 0; // DROPEFFECT_MOVE = 2
                    let _ = GlobalUnlock(g);
                }
            }
        }
        is_move
    }
}

/// Paste files from the clipboard into `dir` (respects Cut `DROPEFFECT_MOVE` vs Copy via `SHFileOperationW`).
pub fn folder_paste(owner: isize, dir: &Path) -> bool {
    let (is_cut, files) = {
        let Some(_open) = crate::clipboard::Open::new(owner) else { return false };
        unsafe {
            let cut = clipboard_is_cut_open();
            let list = if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
                GetClipboardData(CF_HDROP.0 as u32).ok().map(|h| crate::clipboard::dropped(HDROP(h.0))).unwrap_or_default()
            } else {
                Vec::new()
            };
            (cut, list)
        }
    };
    if files.is_empty() {
        return false;
    }
    let from = double_null(&files);
    let to = double_null(&[dir.to_string_lossy().into_owned()]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: if is_cut { FO_MOVE } else { FO_COPY },
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR(to.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION).0 as u16,
        ..Default::default()
    };
    let ok = unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() };
    if ok && is_cut {
        if let Some(_open) = crate::clipboard::Open::new(owner) {
            unsafe {
                let _ = EmptyClipboard();
            }
        }
    }
    ok
}

/// Paste files from the clipboard onto the user's Desktop (respects Cut `DROPEFFECT_MOVE` vs Copy via `SHFileOperationW`).
pub fn desktop_paste(owner: isize) -> bool {
    let Some(dir) = desktop_dir() else { return false };
    let ok = folder_paste(owner, &dir);
    if ok {
        desktop_refresh();
    }
    ok
}

/// Create a new non-colliding folder or text file inside `dir`, notify Explorer, and return its path.
pub fn folder_create_new(dir: &Path, kind: NewItemKind, base_name: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let (default_base, ext) = match kind {
        NewItemKind::Folder => ("New folder", ""),
        NewItemKind::TextFile => ("New Text Document", ".txt"),
    };
    let base = if base_name.trim().is_empty() { default_base } else { base_name.trim() };
    let mut created: Option<PathBuf> = None;
    for i in 0..200 {
        let name = if i == 0 { format!("{base}{ext}") } else { format!("{base} ({}){ext}", i + 1) };
        let path = dir.join(&name);
        if !path.exists() {
            let ok = match kind {
                NewItemKind::Folder => std::fs::create_dir(&path).is_ok(),
                NewItemKind::TextFile => std::fs::write(&path, b"").is_ok(),
            };
            if ok {
                created = Some(path);
                break;
            }
        }
    }
    let path = created?;
    unsafe {
        let event = match kind {
            NewItemKind::Folder => SHCNE_MKDIR,
            NewItemKind::TextFile => SHCNE_CREATE,
        };
        let path_w: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let dir_w: Vec<u16> = dir.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        SHChangeNotify(event, SHCNF_PATHW | SHCNF_FLUSH, Some(path_w.as_ptr() as *const _), None);
        SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSH, Some(dir_w.as_ptr() as *const _), None);
    }
    Some(path)
}

/// Open Windows Terminal (or `cmd.exe` fallback) in `dir`.
pub fn open_terminal_in(dir: &str) {
    crate::util::earn_foreground();
    crate::wins::let_forward();
    let dir_h = HSTRING::from(dir);
    let args = HSTRING::from(format!(r#"-d "{dir}""#));
    let res = unsafe { ShellExecuteW(None, w!("open"), w!("wt.exe"), &args, &dir_h, SW_SHOWNORMAL) };
    if res.0 as isize <= 32 {
        unsafe {
            let _ = ShellExecuteW(None, w!("open"), w!("cmd.exe"), PCWSTR::null(), &dir_h, SW_SHOWNORMAL);
        }
    }
}

/// Refresh an active Explorer window's folder view.
pub fn folder_refresh(target_hwnd: isize) {
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let Ok(sw): Result<IShellWindows> = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) else { return };
        let active_tab = active_explorer_tab(target_hwnd);
        let count = sw.Count().unwrap_or(0);
        for i in 0..count {
            let Ok(disp) = sw.Item(&VARIANT::from(i)) else { continue };
            let Ok(sp): Result<IServiceProvider> = disp.cast() else { continue };
            let Ok(browser): Result<IShellBrowser> = sp.QueryService(&SID_STopLevelBrowser) else { continue };
            let Ok(bh) = browser.GetWindow() else { continue };
            let root = GetAncestor(bh, GA_ROOT);
            let matches = active_tab.map_or(id(bh) == target_hwnd || id(root) == target_hwnd, |tab| id(bh) == tab);
            if matches {
                if let Ok(view) = browser.QueryActiveShellView() {
                    let _ = view.Refresh();
                }
                break;
            }
        }
    }
}

unsafe fn active_explorer_tab(target_hwnd: isize) -> Option<isize> {
    unsafe {
        let mut active_tab = None;
        let mut first_tab = None;
        let mut after: Option<HWND> = None;
        while let Ok(child) = FindWindowExW(Some(hwnd(target_hwnd)), after, w!("ShellTabWindowClass"), None) {
            if child.is_invalid() {
                break;
            }
            if first_tab.is_none() {
                first_tab = Some(id(child));
            }
            if IsWindowVisible(child).as_bool() {
                active_tab = Some(id(child));
                break;
            }
            after = Some(child);
        }
        active_tab.or(first_tab)
    }
}

/// Read the filesystem folder path of an Explorer window's currently active tab (e.g. `C:\Users\...\Documents`).
pub fn explorer_folder_path(target_hwnd: isize) -> Option<String> {
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let active_tab = active_explorer_tab(target_hwnd);
        let count = sw.Count().unwrap_or(0);
        for i in 0..count {
            let Ok(disp) = sw.Item(&VARIANT::from(i)) else { continue };
            let Ok(sp): Result<IServiceProvider> = disp.cast() else { continue };
            let Ok(browser): Result<IShellBrowser> = sp.QueryService(&SID_STopLevelBrowser) else { continue };
            let Ok(bh) = browser.GetWindow() else { continue };
            let root = GetAncestor(bh, GA_ROOT);
            let matches = active_tab.map_or(id(bh) == target_hwnd || id(root) == target_hwnd, |tab| id(bh) == tab);
            if matches {
                let Ok(view) = browser.QueryActiveShellView() else { continue };
                let Ok(fv): Result<IFolderView> = view.cast() else { continue };
                let Ok(pf): Result<IPersistFolder2> = fv.GetFolder() else { continue };
                if let Ok(pidl) = pf.GetCurFolder() {
                    let mut buf = [0u16; 260];
                    let ok = SHGetPathFromIDListW(pidl as *const ITEMIDLIST, &mut buf).as_bool();
                    CoTaskMemFree(Some(pidl as *const _));
                    if ok {
                        let s = crate::util::text(&buf);
                        if !s.is_empty() {
                            return Some(s);
                        }
                    }
                }
            }
        }
        None
    }
}

/// Whether `target_hwnd` is currently pinned Always-on-Top (`WS_EX_TOPMOST`).
pub fn is_window_topmost(target_hwnd: isize) -> bool {
    if target_hwnd == 0 {
        return false;
    }
    let ex = unsafe { GetWindowLongW(hwnd(target_hwnd), GWL_EXSTYLE) } as u32;
    (ex & WS_EX_TOPMOST.0) != 0
}

/// Toggle Always-on-Top (`WS_EX_TOPMOST`) on `target_hwnd`, returning the new state.
pub fn toggle_window_topmost(target_hwnd: isize) -> bool {
    if target_hwnd == 0 || !crate::wins::exists(target_hwnd) {
        return false;
    }
    let next = !is_window_topmost(target_hwnd);
    let after = if next { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        let _ = SetWindowPos(hwnd(target_hwnd), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    next
}

/// Snap `target_hwnd` cleanly to a half or quarter of monitor `mon_id`'s work area.
pub fn snap_window_to(target_hwnd: isize, mon_id: isize, half: SnapHalf) {
    let mons = crate::util::monitors();
    let Some(m) = mons.iter().find(|m| m.id == mon_id).or(mons.first()) else {
        return;
    };
    let work = crate::wins::work_area(m.id).unwrap_or_else(|| smooth_core::rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
    let (wx, wy, ww, wh) = (work.x, work.y, work.w, work.h);
    let r = match half {
        SnapHalf::Left => smooth_core::rect(wx, wy, ww * 0.5, wh),
        SnapHalf::Right => smooth_core::rect(wx + ww * 0.5, wy, ww * 0.5, wh),
        SnapHalf::TopLeft => smooth_core::rect(wx, wy, ww * 0.5, wh * 0.5),
        SnapHalf::TopRight => smooth_core::rect(wx + ww * 0.5, wy, ww * 0.5, wh * 0.5),
        SnapHalf::BottomLeft => smooth_core::rect(wx, wy + wh * 0.5, ww * 0.5, wh * 0.5),
        SnapHalf::BottomRight => smooth_core::rect(wx + ww * 0.5, wy + wh * 0.5, ww * 0.5, wh * 0.5),
    };
    let _ = crate::wins::place_visible_rect(target_hwnd, r, false);
    crate::wins::activate(target_hwnd);
}

/// Move `target_hwnd` cleanly onto monitor `mon_id`, preserving its relative size or maximized state.
pub fn move_window_to_monitor(target_hwnd: isize, mon_id: isize) {
    let mons = crate::util::monitors();
    let Some(m) = mons.iter().find(|m| m.id == mon_id) else {
        return;
    };
    let work = crate::wins::work_area(m.id).unwrap_or_else(|| smooth_core::rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
    let (w, h, max) = crate::wins::frame_info(target_hwnd).map_or((work.w * 0.7, work.h * 0.7, false), |(r, max)| (r.w, r.h, max));
    let nw = w.min(work.w).max(320.0);
    let nh = h.min(work.h).max(240.0);
    let nx = work.x + ((work.w - nw) * 0.5).max(0.0);
    let ny = work.y + ((work.h - nh) * 0.5).max(0.0);
    let _ = crate::wins::place_visible_rect(target_hwnd, smooth_core::rect(nx, ny, nw, nh), max);
    crate::wins::activate(target_hwnd);
}

fn double_null(items: &[String]) -> Vec<u16> {
    let mut out = Vec::new();
    for s in items {
        out.extend(s.encode_utf16());
        out.push(0);
    }
    out.push(0);
    out
}

/// Read selected file paths from an Explorer window (`target_hwnd`) or the Desktop (`target_hwnd == 0` / `Progman` / `WorkerW`).
/// Shared by B3 (Explorer file menu) and C4 (Smoove Preview).
pub fn selected_files(target_hwnd: isize) -> Vec<String> {
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let Ok(sw): Result<IShellWindows> = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) else { return Vec::new() };

        // Check if target is Desktop (`Progman`/`WorkerW`).
        let cls = if target_hwnd != 0 { class_of(hwnd(target_hwnd)) } else { String::new() };
        if target_hwnd == 0 || cls == "Progman" || cls == "WorkerW" {
            let mut hwnd_out = 0i32;
            let empty = VARIANT::default();
            if let Ok(disp) = sw.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd_out, SWFO_NEEDDISPATCH) {
                return paths_from_dispatch(&disp);
            }
            return Vec::new();
        }

        // On Windows 11 tabbed Explorer, `CabinetWClass` hosts one `ShellTabWindowClass` child per tab;
        // inactive tabs remain as hidden children, so locate the currently *visible* `ShellTabWindowClass`.
        let mut active_tab = None;
        let mut first_tab = None;
        let mut after: Option<HWND> = None;
        while let Ok(child) = FindWindowExW(Some(hwnd(target_hwnd)), after, w!("ShellTabWindowClass"), None) {
            if child.is_invalid() {
                break;
            }
            if first_tab.is_none() {
                first_tab = Some(id(child));
            }
            if IsWindowVisible(child).as_bool() {
                active_tab = Some(id(child));
                break;
            }
            after = Some(child);
        }
        let active_tab = active_tab.or(first_tab);
        let count = sw.Count().unwrap_or(0);
        let mut fallback: Option<Vec<String>> = None;
        for i in 0..count {
            let Ok(disp) = sw.Item(&VARIANT::from(i)) else { continue };
            let Ok(sp): Result<IServiceProvider> = disp.cast() else { continue };
            let Ok(browser): Result<IShellBrowser> = sp.QueryService(&SID_STopLevelBrowser) else { continue };
            let Ok(bh) = browser.GetWindow() else { continue };
            if let Some(tab) = active_tab {
                if id(bh) == tab {
                    return paths_from_browser(&browser);
                }
            }
            let root = GetAncestor(bh, GA_ROOT);
            if id(bh) == target_hwnd || id(root) == target_hwnd {
                if active_tab.is_none() {
                    return paths_from_browser(&browser);
                }
                if fallback.is_none() && browser.QueryActiveShellView().ok().and_then(|v| v.GetWindow().ok()).is_some_and(|vh| IsWindowVisible(vh).as_bool()) {
                    let paths = paths_from_browser(&browser);
                    if !paths.is_empty() {
                        fallback = Some(paths);
                    }
                }
            }
        }
        fallback.unwrap_or_default()
    }
}

unsafe fn paths_from_dispatch(disp: &IDispatch) -> Vec<String> {
    unsafe {
        let Ok(sp): Result<IServiceProvider> = disp.cast() else { return Vec::new() };
        let Ok(browser): Result<IShellBrowser> = sp.QueryService(&SID_STopLevelBrowser) else { return Vec::new() };
        paths_from_browser(&browser)
    }
}

unsafe fn paths_from_browser(browser: &IShellBrowser) -> Vec<String> {
    unsafe {
        let Ok(view) = browser.QueryActiveShellView() else { return Vec::new() };
        let Ok(fv): Result<IFolderView> = view.cast() else { return Vec::new() };
        let Ok(arr): Result<IShellItemArray> = fv.Items(SVGIO_SELECTION) else { return Vec::new() };
        let count = arr.GetCount().unwrap_or(0).min(200);
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(item) = arr.GetItemAt(i) {
                if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH).map(take) {
                    if !p.is_empty() {
                        out.push(p);
                    }
                }
            }
        }
        out
    }
}

/// Copy or Cut (`cut = true` sets `Preferred DropEffect = DROPEFFECT_MOVE`) files to the Windows clipboard.
pub fn clipboard_files(owner: isize, paths: &[String], cut: bool) -> bool {
    if paths.is_empty() {
        return false;
    }
    let Some(_open) = crate::clipboard::Open::new(owner) else { return false };
    unsafe {
        let _ = EmptyClipboard();
        let mut drop = vec![0u8; 20];
        drop[0] = 20;
        drop[16] = 1; // fWide = TRUE
        drop.extend(double_null(paths).into_iter().flat_map(u16::to_le_bytes));
        let ok = put_clip_bytes(CF_HDROP.0 as u32, &drop);
        if ok && cut {
            let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            let effect = 2u32.to_le_bytes(); // DROPEFFECT_MOVE
            let _ = put_clip_bytes(fmt, &effect);
        }
        ok
    }
}

unsafe fn put_clip_bytes(format: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
        let ptr = GlobalLock(g) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(g));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        let _ = GlobalUnlock(g);
        if SetClipboardData(format, Some(HANDLE(g.0))).is_ok() {
            true
        } else {
            let _ = GlobalFree(Some(g));
            false
        }
    }
}

/// Show Windows' native "Open with..." dialog for a single file.
pub fn open_with_dialog(path: &str) {
    crate::util::earn_foreground();
    crate::wins::let_forward();
    let args = format!("shell32.dll,OpenAs_RunDLL {path}");
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), w!("rundll32.exe"), &HSTRING::from(args), None, SW_SHOWNORMAL);
    }
}

/// Show Windows' native Properties dialog for a file or folder.
pub fn show_properties(path: &str) {
    crate::util::earn_foreground();
    crate::wins::let_forward();
    let verb = HSTRING::from("properties");
    let file = HSTRING::from(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOW.0,
        ..Default::default()
    };
    unsafe {
        let _ = ShellExecuteExW(&mut info);
    }
}

/// Send files to the Windows Recycle Bin ONLY (`FOF_ALLOWUNDO` — never permanent delete!).
pub fn recycle_files(paths: &[String]) -> bool {
    recycle(paths, FOF_ALLOWUNDO)
}
/// The same for our own copies, without a window. Windows still asks before it deletes one that the Recycle Bin has no room for.
pub fn recycle_quietly(paths: &[String]) -> bool {
    recycle(paths, FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI)
}
fn recycle(paths: &[String], flags: FILEOPERATION_FLAGS) -> bool {
    if paths.is_empty() {
        return false;
    }
    let from = double_null(paths);
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: flags.0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() }
}

/// Compress selected files into a non-colliding `.zip` archive in the parent folder using Windows' built-in `tar.exe`.
pub fn zip_files(paths: &[String]) -> Option<PathBuf> {
    let first = Path::new(paths.first()?);
    let parent = first.parent()?;
    let stem = first.file_stem().unwrap_or_default().to_string_lossy();
    let mut out = None;
    for i in 0..200 {
        let name = if i == 0 { format!("{stem}.zip") } else { format!("{stem} ({i}).zip") };
        let cand = parent.join(name);
        if !cand.exists() {
            out = Some(cand);
            break;
        }
    }
    let dest = out?;
    let mut cmd = std::process::Command::new("tar.exe");
    cmd.current_dir(parent).arg("-a").arg("-c").arg("-f").arg(&dest).arg("--");
    let mut added = 0usize;
    for p in paths {
        let path = Path::new(p);
        if path.parent() == Some(parent) {
            if let Some(name) = path.file_name() {
                cmd.arg(name);
                added += 1;
            }
        } else if path.exists() {
            cmd.arg(path);
            added += 1;
        }
    }
    if added == 0 {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let ok = cmd.status().is_ok_and(|s| s.success());
    ok.then_some(dest)
}

/// Focus `explorer_hwnd` and press `F2` to start Windows Explorer's native inline rename.
pub fn rename_in_explorer(explorer_hwnd: isize) {
    if explorer_hwnd != 0 && crate::wins::exists(explorer_hwnd) {
        crate::wins::activate(explorer_hwnd);
        std::thread::spawn(move || {
            let target = hwnd(explorer_hwnd);
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(20));
                let fg_ok = unsafe { GetForegroundWindow() == target };
                let ctrl_up = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) >= 0 };
                if fg_ok && ctrl_up {
                    let inputs = [
                        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F2, dwExtraInfo: OURS, ..Default::default() } } },
                        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F2, dwFlags: KEYEVENTF_KEYUP, dwExtraInfo: OURS, ..Default::default() } } },
                    ];
                    unsafe {
                        SendInput(&inputs, size_of::<INPUT>() as i32);
                    }
                    break;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_folder_view_reads_state_cleanly() {
        let st = desktop_state();
        // Read-only trial against real Explorer desktop shell COM interface.
        assert!(st.icon_size >= 0);
    }

    #[test]
    fn mouse_hook_mousemove_fast_path_handles_1000hz_with_zero_overhead() {
        let t0 = std::time::Instant::now();
        let mut hits = 0usize;
        for i in 0..10_000 {
            if classify_mouse(WM_MOUSEMOVE, 0, POINT { x: i, y: i }, true, true, true, true, false, false).is_some() {
                hits += 1;
            }
        }
        let elapsed = t0.elapsed();
        assert_eq!(hits, 0);
        // 10,000 mouse moves (10 seconds at 1000 Hz) must take well under 10 ms total.
        assert!(elapsed.as_millis() < 10, "10k mouse moves took {elapsed:?}");
    }

    #[test]
    fn explorer_selection_query_never_panics() {
        let _ = selected_files(0);
    }

    #[test]
    fn classic_and_modern_right_click_inputs_respect_swapbutton_and_tag_ours() {
        let normal_right = right_click_inputs(false);
        assert_eq!(normal_right[0].r#type, INPUT_MOUSE);
        assert_eq!(normal_right[1].r#type, INPUT_MOUSE);
        unsafe {
            assert_eq!(normal_right[0].Anonymous.mi.dwFlags, MOUSEEVENTF_RIGHTDOWN);
            assert_eq!(normal_right[1].Anonymous.mi.dwFlags, MOUSEEVENTF_RIGHTUP);
            assert_eq!(normal_right[0].Anonymous.mi.dwExtraInfo, OURS);
            assert_eq!(normal_right[1].Anonymous.mi.dwExtraInfo, OURS);
        }

        let swapped_right = right_click_inputs(true);
        unsafe {
            assert_eq!(swapped_right[0].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTDOWN);
            assert_eq!(swapped_right[1].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTUP);
            assert_eq!(swapped_right[0].Anonymous.mi.dwExtraInfo, OURS);
            assert_eq!(swapped_right[1].Anonymous.mi.dwExtraInfo, OURS);
        }

        let normal_left = left_click_inputs(false);
        let swapped_left = left_click_inputs(true);
        unsafe {
            assert_eq!(normal_left[0].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTDOWN);
            assert_eq!(normal_left[1].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTUP);
            assert_eq!(swapped_left[0].Anonymous.mi.dwFlags, MOUSEEVENTF_RIGHTDOWN);
            assert_eq!(swapped_left[1].Anonymous.mi.dwFlags, MOUSEEVENTF_RIGHTUP);
            assert_eq!(normal_left[0].Anonymous.mi.dwExtraInfo, OURS);
            assert_eq!(swapped_left[0].Anonymous.mi.dwExtraInfo, OURS);
        }

        let shift_down = lshift_key_input(false, 0x2A);
        let shift_up = lshift_key_input(true, 0x2A);
        assert_eq!(shift_down.r#type, INPUT_KEYBOARD);
        assert_eq!(shift_up.r#type, INPUT_KEYBOARD);
        unsafe {
            assert_eq!(shift_down.Anonymous.ki.wVk, VK_LSHIFT);
            assert_eq!(shift_down.Anonymous.ki.wScan, 0x2A);
            assert_eq!(shift_down.Anonymous.ki.dwFlags, KEYBD_EVENT_FLAGS(0));
            assert_eq!(shift_down.Anonymous.ki.dwExtraInfo, OURS);

            assert_eq!(shift_up.Anonymous.ki.wVk, VK_LSHIFT);
            assert_eq!(shift_up.Anonymous.ki.wScan, 0x2A);
            assert_eq!(shift_up.Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(shift_up.Anonymous.ki.dwExtraInfo, OURS);
        }

        // ClassicSelect + single-click mode safety rules.
        assert!(!is_single_click_from_bitfield(0x3e));
        assert!(is_single_click_from_bitfield(0x1e));
        let _ = explorer_single_click_enabled();

        assert!(!should_send_fallback_left_click(ClassicSelect::None, false, false));
        assert!(!should_send_fallback_left_click(ClassicSelect::DesktopIcon, true, false));
        assert!(should_send_fallback_left_click(ClassicSelect::DesktopIcon, false, false));
        assert!(!should_send_fallback_left_click(ClassicSelect::DesktopIcon, false, true));
        assert!(should_send_fallback_left_click(ClassicSelect::ExplorerItem, false, false));
        assert!(!should_send_fallback_left_click(ClassicSelect::ExplorerItem, false, true));

        // Scoped #32768 menu polling rules.
        let h1 = HWND(100 as *mut _);
        let h2 = HWND(200 as *mut _);
        assert!(!is_new_classic_menu(None, None));
        assert!(is_new_classic_menu(None, Some(h1)));
        assert!(!is_new_classic_menu(Some(h1), Some(h1)));
        assert!(is_new_classic_menu(Some(h1), Some(h2)));
        assert!(!is_new_classic_menu(Some(h1), None));
    }

    #[test]
    fn zip_files_creates_valid_archive_with_spaces_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("smoove-zip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("hello world.txt");
        let f2 = dir.join("-leading-dash.txt");
        std::fs::write(&f1, b"Smoove zip test 1").unwrap();
        std::fs::write(&f2, b"Smoove zip test 2").unwrap();
        let dest = zip_files(&[f1.to_string_lossy().into_owned(), f2.to_string_lossy().into_owned()]).expect("zip_files should produce a .zip");
        assert!(dest.exists());
        let raw = std::fs::read(&dest).unwrap();
        let (items, count, _) = smooth_core::preview::parse_zip_central_dir(&raw, 20).expect("zip should parse cleanly");
        assert_eq!(count, 2);
        assert!(items.iter().any(|i| i.name.contains("hello world.txt")));
        assert!(items.iter().any(|i| i.name.contains("-leading-dash.txt")));
        assert!(std::fs::remove_dir_all(&dir).is_ok());
    }
}
