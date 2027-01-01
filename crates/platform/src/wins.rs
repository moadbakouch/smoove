//! Open windows: which there are, whose they are, and what can be done with them.
use crate::util::{file_stem, hwnd, id, process_path, reg_keys, reg_text, text};
use crate::Post;
use smooth_core::layout::land;
use smooth_core::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// The app's own id if it has one.
    pub aumid: String,
    pub exe: String,
    pub pid: u32,
    pub minimized: bool,
    pub monitor: isize,
}

#[derive(Clone)]
struct Owner {
    aumid: String,
    exe: String,
    pid: u32,
}

/// Remembers who owns which window, so listing them is cheap.
#[derive(Default)]
pub struct Lister {
    owners: RefCell<HashMap<isize, Owner>>,
    pids: RefCell<HashMap<u32, (String, String)>>,
}

fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
pub fn window_class(h: isize) -> String {
    if h == 0 {
        return String::new();
    }
    class(hwnd(h))
}
/// Cached pure-filesystem game-engine marker lookup (runs at most once per unique exe path).
pub fn has_game_files(exe: &str) -> bool {
    if exe.is_empty() {
        return false;
    }
    static CACHE: OnceLock<RwLock<HashMap<String, bool>>> = OnceLock::new();
    let map = CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Some(&v) = map.read().unwrap_or_else(|e| e.into_inner()).get(exe) {
        return v;
    }
    let yes = smooth_core::anticheat::has_game_markers(exe);
    if let Ok(mut g) = map.write() {
        if g.len() > 256 {
            g.clear();
        }
        g.insert(exe.to_string(), yes);
    }
    yes
}
pub(crate) fn cloaked(h: HWND) -> bool {
    cloak(h) != 0
}
/// Who keeps it out of sight: 1 the app itself, 2 Windows, 4 the window it belongs to.
fn cloak(h: HWND) -> u32 {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v
}
pub fn title(h: isize) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// A transparent window that lets clicks through.
fn click_through(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
}
/// Overlays that never take focus or clicks do not count as full-screen apps.
fn overlay_style(ex: WINDOW_EX_STYLE) -> bool {
    click_through(ex) || ex.contains(WS_EX_NOACTIVATE)
}

/// Would the taskbar show it?
fn on_taskbar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        belongs(ex, || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()), || cloak(h))
            // Apps may ask the taskbar to leave a window out.
            && GetPropW(h, w!("ITaskList_Deleted")).is_invalid()
            && !matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}
/// The part of it that depends on what kind of window it is.
fn belongs(ex: WINDOW_EX_STYLE, owned: impl Fn() -> bool, cloak: impl Fn() -> u32) -> bool {
    if click_through(ex) {
        return false;
    }
    if !ex.contains(WS_EX_APPWINDOW) && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || owned()) {
        return false;
    }
    // One on another desktop and a store app that sleeps are cloaked by Windows. One that an app cloaks by itself, as some
    // do when they are minimised, stays on the taskbar.
    cloak() & !1 == 0
}

fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let t = v.to_string();
        (!t.is_empty()).then_some(t)
    }
}
fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        r.is_ok().then(|| text(&b))
    }
}
fn owner_of(h: HWND, pids: &mut HashMap<u32, (String, String)>) -> Owner {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // Store apps live inside a frame that belongs to someone else.
        if class(h) == "ApplicationFrameWindow" {
            if let Ok(c) = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(c, Some(&mut pid));
            }
        }
        let (exe, proc_aumid) = pids.entry(pid).or_insert_with(|| (process_path(pid).unwrap_or_default(), process_aumid(pid).unwrap_or_default())).clone();
        // Hung or still-starting apps can stall COM IPC in SHGetPropertyStoreForWindow.
        let win_aumid = if IsHungAppWindow(h).as_bool() { None } else { window_aumid(h) };
        let aumid = win_aumid.unwrap_or(proc_aumid);
        Owner { aumid, exe, pid }
    }
}

impl Lister {
    /// Front to back.
    pub fn list(&self) -> Vec<Win> {
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = Vec::with_capacity(256);
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        let mut owners = self.owners.borrow_mut();
        let mut pids = self.pids.borrow_mut();
        let out: Vec<Win> = all
            .into_iter()
            .filter(|h| on_taskbar(*h))
            .filter_map(|h| {
                let o = owners.entry(id(h)).or_insert_with(|| owner_of(h, &mut pids)).clone();
                // Some take their title away while they are minimised, and Windows shows them all the same.
                let t = Some(title(id(h))).filter(|t| !t.is_empty()).unwrap_or_else(|| crate::util::file_stem(&o.exe));
                if t.is_empty() {
                    return None;
                }
                let minimized = unsafe { IsIconic(h).as_bool() };
                // A minimised window lies far outside the desktop; ask for the screen it restores to.
                let monitor = unsafe {
                    if minimized {
                        let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                        if GetWindowPlacement(h, &mut wp).is_ok() {
                            MonitorFromRect(&wp.rcNormalPosition, MONITOR_DEFAULTTONEAREST).0 as isize
                        } else {
                            MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize
                        }
                    } else {
                        MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize
                    }
                };
                Some(Win { hwnd: id(h), title: t, aumid: o.aumid, exe: o.exe, pid: o.pid, minimized, monitor })
            })
            .collect();
        let live: HashSet<isize> = out.iter().map(|w| w.hwnd).collect();
        owners.retain(|h, _| live.contains(h));
        let live_pids: HashSet<u32> = out.iter().map(|w| w.pid).collect();
        pids.retain(|p, _| live_pids.contains(p));
        out
    }
}

pub fn foreground() -> isize {
    crate::winkey::behind(unsafe { id(GetForegroundWindow()) })
}
/// True if the current foreground window belongs to Smoove itself.
pub fn is_own_foreground() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let mut p = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut p));
        p == GetCurrentProcessId()
    }
}
/// The window itself, or the main one if it is a dialog of it.
pub fn root_owner(h: isize) -> isize {
    unsafe { id(GetAncestor(hwnd(h), GA_ROOTOWNER)) }
}
pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn pid_of(h: isize) -> u32 {
    pid(hwnd(h))
}
pub fn exists(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}

/// Best-effort check for whether the currently focused control is a password input.
/// Uses `GetGUIThreadInfo` + `ES_PASSWORD` / `EM_GETPASSWORDCHAR` with a short timeout so it never stalls.
pub fn is_password_focus() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let tid = GetWindowThreadProcessId(fg, None);
        if tid == 0 {
            return false;
        }
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(tid, &mut info).is_err() || info.hwndFocus.is_invalid() {
            return false;
        }
        let focus = info.hwndFocus;
        let style = GetWindowLongW(focus, GWL_STYLE) as u32;
        const ES_PASSWORD: u32 = 0x0020;
        const EM_GETPASSWORDCHAR: u32 = 0x00D2;
        let cls = class(focus).to_ascii_lowercase();
        if (cls.contains("edit") || cls.contains("textbox") || cls.contains("password")) && (style & ES_PASSWORD != 0) {
            return true;
        }
        if cls.contains("edit") {
            let mut ch = 0usize;
            if SendMessageTimeoutW(focus, EM_GETPASSWORDCHAR, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 30, Some(&mut ch)).0 != 0 && ch != 0 {
                return true;
            }
        }
        false
    }
}

/// Work area (`rcWork`) of a monitor handle in physical screen pixels.
pub fn work_area(monitor: isize) -> Option<Rect> {
    if monitor == 0 {
        return None;
    }
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(HMONITOR(monitor as _), &mut info).as_bool().then(|| from(info.rcWork))
    }
}

/// Visible frame (without invisible DWM borders) and maximised flag for a live non-minimized top-level window.
pub fn frame_info(h: isize) -> Option<(Rect, bool)> {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() || IsIconic(w).as_bool() {
            return None;
        }
        let max = IsZoomed(w).as_bool();
        let mut r = RECT::default();
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(w, &mut r).is_err() {
            return None;
        }
        Some((from(r), max))
    }
}

/// Restore two paired windows to their remembered visible frames and focus `focus`,
/// using the same visible-rect placement and back-to-front Z-stacking as workspace restore.
pub fn restore_pair(a: isize, rect_a: Rect, b: isize, rect_b: Rect, focus: isize) {
    let (back, back_r, front, front_r) = if focus == b { (a, rect_a, b, rect_b) } else { (b, rect_b, a, rect_a) };
    for (h, vis) in [(back, back_r), (front, front_r)] {
        if !exists(h) {
            continue;
        }
        if !in_place_visible(h, vis) {
            let _ = put_visible(h, vis, false);
        }
        raise(h);
    }
    bring_stack_to_front(&[back, front]);
}
pub fn activate(h: isize) {
    activate_inner(h, false);
}
/// Switch to `h` from Alt+Tab or window switcher. Uses Windows' own Alt+Tab path (`SwitchToThisWindow`)
/// whenever `h` is minimized, `SetForegroundWindow` did not actually move focus, or we are leaving a
/// fullscreen/topmost game.
pub fn switch_to(h: isize, from_game: bool) {
    activate_inner(h, from_game);
}
fn needs_alt_tab_switch(set_ok: bool, fg_matches: bool, iconic: bool, from_game: bool, prev_over: bool) -> bool {
    !(set_ok && fg_matches) || iconic || from_game || prev_over
}
fn activate_inner(h: isize, from_game: bool) {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return;
        }
        let prev = id(GetForegroundWindow());
        let prev_over = prev != 0 && prev != h && (is_topmost(prev) || fullscreen(prev).is_some());
        let iconic = IsIconic(w).as_bool();
        if iconic {
            let _ = ShowWindowAsync(w, SW_RESTORE);
        }
        front_inner(h, iconic, from_game, prev_over);
    }
}
/// Give it the keyboard, whatever state it is in.
pub fn front(h: isize) {
    let prev = unsafe { id(GetForegroundWindow()) };
    let prev_over = prev != 0 && prev != h && (is_topmost(prev) || fullscreen(prev).is_some());
    front_inner(h, false, false, prev_over);
}
fn front_inner(h: isize, iconic: bool, from_game: bool, prev_over: bool) {
    crate::util::earn_foreground();
    unsafe {
        let w = hwnd(h);
        let target = GetLastActivePopup(w);
        let target_pid = pid(target);
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = BringWindowToTop(target);
        let set_ok = SetForegroundWindow(target).as_bool();
        let fg_matches = GetForegroundWindow() == target;
        if needs_alt_tab_switch(set_ok, fg_matches, iconic, from_game, prev_over) {
            // Fast Alt+Tab (< 90 ms), minimized windows (async SW_RESTORE), or leaving a fullscreen/topmost
            // game can leave SetForegroundWindow unable to yield the game; SwitchToThisWindow is Windows' own
            // Alt+Tab path and atomically restores and brings `target` forward.
            let switch_target = if iconic { w } else { target };
            SwitchToThisWindow(switch_target, true);
            if iconic && target != w {
                let _ = SetForegroundWindow(target);
            }
        }
    }
}

/// Let whoever wants to come to the front, as far as this is ours to give.
pub fn let_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Where a window ends up when it is dropped somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub monitor: isize,
    /// What will be seen of it, on the desktop.
    pub seen: Rect,
    /// Its real place, which includes the invisible edges that are there to be grabbed.
    place: Rect,
    maximized: bool,
}
fn from(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}
/// Where window `h` goes when it is dropped at that point of the desktop. A maximised one stays
/// maximised and a full-screen one full-screen, so on the screen they are on they go nowhere.
/// Others keep their size.
pub fn landing(h: isize, x: i32, y: i32) -> Option<Landing> {
    unsafe {
        let w = hwnd(h);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let info = |m: HMONITOR| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut i).as_bool().then_some(i)
        };
        let dpi = |m: HMONITOR| {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            x as f32
        };
        let hidden = IsIconic(w).as_bool();
        let was = if hidden { MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONEAREST) } else { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) };
        let to = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (old, new) = (info(was)?, info(to)?);
        let maximized = IsZoomed(w).as_bool() || hidden && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && !hidden && was == to {
            return None;
        }
        let mut place = from(p.rcNormalPosition);
        let mut edges = [0.0; 4];
        if !hidden && !maximized {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).ok()?;
            place = from(r);
            if r == old.rcMonitor {
                let all = from(new.rcMonitor);
                return (was != to).then_some(Landing { monitor: id_of(to), seen: all, place: all, maximized });
            }
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                edges = [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
            }
        }
        let k = dpi(to) / dpi(was);
        let [l, t, r, b] = edges;
        let seen = land(((place.w - l - r) * k, (place.h - t - b) * k), (x as f32, y as f32), from(new.rcWork));
        let place = rect(seen.x - l * k, seen.y - t * k, seen.w + (l + r) * k, seen.h + (t + b) * k);
        Some(Landing { monitor: id_of(to), seen: if maximized { from(new.rcWork) } else { seen }, place, maximized })
    }
}
/// Work-area offset `(rcWork.left - rcMonitor.left, rcWork.top - rcMonitor.top)` for the monitor containing `r`.
fn work_offset_for_monitor(m: HMONITOR) -> (f32, f32) {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(m, &mut i).as_bool() } {
        ((i.rcWork.left - i.rcMonitor.left) as f32, (i.rcWork.top - i.rcMonitor.top) as f32)
    } else {
        (0.0, 0.0)
    }
}

/// Move it there. `false` when Windows does not allow it, because the program
/// runs as administrator. A program that hangs moves when it is back.
pub fn move_to(h: isize, l: &Landing) -> bool {
    unsafe {
        let (w, r) = (hwnd(h), l.place);
        let target_mon = MonitorFromPoint(POINT { x: r.cx() as i32, y: r.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
        let work_r = smooth_core::spaces::work_rect_from_screen(r, work_offset_for_monitor(target_mon));
        let was_iconic = IsIconic(w).as_bool();
        let was_zoomed = IsZoomed(w).as_bool();
        let restore_max = was_iconic && l.maximized;
        if was_iconic || was_zoomed {
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                flags: if restore_max { WPF_ASYNCWINDOWPLACEMENT | WPF_RESTORETOMAXIMIZED } else { WPF_ASYNCWINDOWPLACEMENT },
                showCmd: if restore_max { SW_SHOWMAXIMIZED.0 as u32 } else { SW_SHOWNOACTIVATE.0 as u32 },
                rcNormalPosition: RECT { left: work_r.x as i32, top: work_r.y as i32, right: work_r.right() as i32, bottom: work_r.bottom() as i32 },
                ..Default::default()
            };
            if SetWindowPlacement(w, &p).is_err() {
                return false;
            }
        }
        // Only apply synchronous-style SetWindowPos immediately when already normal (un-minimizing /
        // un-maximizing applies `rcNormalPosition` asynchronously and `settle_visible` fine-tunes it).
        if !was_iconic && !was_zoomed {
            // On a screen with another scale it changes its size by itself, so it is told twice.
            for _ in 0..2 {
                if SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                    return false;
                }
            }
        }
        if l.maximized && !restore_max {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        }
        true
    }
}
/// Where a window is, or would be if it were not maximised, and whether it is.
/// Always returns screen coordinates anchored on the window's active monitor.
pub fn place_of(h: isize) -> Option<(Rect, bool)> {
    unsafe {
        let w = hwnd(h);
        if IsZoomed(w).as_bool() {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(w, &mut p).ok()?;
            let active_m = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(active_m, &mut mi).as_bool() {
                return Some((from(p.rcNormalPosition), true));
            }
            let norm = from(p.rcNormalPosition);
            let norm_m = MonitorFromPoint(POINT { x: norm.cx() as i32, y: norm.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
            let screen_norm = smooth_core::spaces::normal_rect_from_work(norm, work_offset_for_monitor(norm_m), from(mi.rcMonitor));
            return Some((screen_norm, true));
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        (r.right > r.left && r.bottom > r.top).then_some((from(r), false))
    }
}
/// Visible window bounds (`DWMWA_EXTENDED_FRAME_BOUNDS`, excluding invisible resize shadows), falling back to `GetWindowRect`.
pub fn visible_frame(h: isize) -> Option<Rect> {
    unsafe {
        let w = hwnd(h);
        let mut r = RECT::default();
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_ok() && r.right > r.left && r.bottom > r.top {
            return Some(from(r));
        }
        GetWindowRect(w, &mut r).ok()?;
        (r.right > r.left && r.bottom > r.top).then_some(from(r))
    }
}
/// Invisible DWM border widths `(left, top, right, bottom)` around `w`.
fn dwm_borders(w: HWND) -> (f32, f32, f32, f32) {
    unsafe {
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let (mut wr, mut vf) = (RECT::default(), RECT::default());
        if GetWindowRect(w, &mut wr).is_ok() && DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vf as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
            ((vf.left - wr.left).clamp(0, 24) as f32, (vf.top - wr.top).clamp(0, 24) as f32, (wr.right - vf.right).clamp(0, 24) as f32, (wr.bottom - vf.bottom).clamp(0, 24) as f32)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        }
    }
}
fn compensate_visible(w: HWND, visible: Rect) -> Rect {
    let (dl, dt, dr, db) = unsafe {
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            // Iconic/maximized windows don't expose live normal-state DWM borders; use standard Win11
            // invisible resize shadow insets so the initial `SetWindowPlacement` lands flush.
            (7.0, 0.0, 7.0, 7.0)
        } else {
            dwm_borders(w)
        }
    };
    rect(visible.x - dl, visible.y - dt, visible.w + dl + dr, visible.h + dt + db)
}
/// Bring a window to a place, out of the taskbar if it has to be. `false` when Windows does not allow it.
/// One that is to be maximised only goes to its screen; `settle` does the rest once it is there.
pub fn put(h: isize, place: Rect, maximized: bool) -> bool {
    in_place(h, place, maximized) || move_to(h, &Landing { monitor: 0, seen: place, place, maximized: false })
}
/// Like `put`, but `visible` is the target visible frame (excluding invisible DWM borders), so split-screen
/// windows align flush to the work area and each other across DPI scales.
pub fn put_visible(h: isize, visible: Rect, maximized: bool) -> bool {
    if maximized {
        return put(h, visible, true);
    }
    if in_place_visible(h, visible) {
        return true;
    }
    let raw = compensate_visible(hwnd(h), visible);
    move_to(h, &Landing { monitor: 0, seen: visible, place: raw, maximized: false })
}
/// A while after `put`: see that it is where it should be. Both at once would cross on their way, and
/// leave a window that calls itself maximised and is not.
pub fn settle(h: isize, place: Rect, maximized: bool) {
    unsafe {
        let w = hwnd(h);
        if in_place(h, place, maximized) {
            return;
        }
        let target_mon = MonitorFromPoint(POINT { x: place.cx() as i32, y: place.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
        let on_target = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) == target_mon;
        if maximized && on_target && !IsZoomed(w).as_bool() && !IsIconic(w).as_bool() {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        } else {
            put(h, place, maximized);
        }
    }
}
/// Like `settle`, verifying against the window's visible DWM bounds so DPI border changes settle flush.
pub fn settle_visible(h: isize, visible: Rect, maximized: bool) {
    if maximized {
        return settle(h, visible, true);
    }
    if !in_place_visible(h, visible) {
        put_visible(h, visible, false);
    }
}
/// Check whether `h` already matches its target workspace rect and maximized state.
pub fn is_in_place(h: isize, place: Rect, visible: bool, maximized: bool) -> bool {
    if visible && !maximized {
        in_place_visible(h, place)
    } else {
        in_place(h, place, maximized)
    }
}
fn in_place_visible(h: isize, visible: Rect) -> bool {
    unsafe {
        let w = hwnd(h);
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            return false;
        }
        let Some(cur) = visible_frame(h) else { return false };
        (cur.x - visible.x).abs() <= 4.0 && (cur.y - visible.y).abs() <= 4.0 && (cur.w - visible.w).abs() <= 4.0 && (cur.h - visible.h).abs() <= 4.0
    }
}
fn in_place(h: isize, place: Rect, maximized: bool) -> bool {
    unsafe {
        let w = hwnd(h);
        let mut r = RECT::default();
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() != maximized || GetWindowRect(w, &mut r).is_err() {
            return false;
        }
        if !maximized {
            let cur = from(r);
            return (cur.x - place.x).abs() <= 8.0 && (cur.y - place.y).abs() <= 8.0 && (cur.w - place.w).abs() <= 8.0 && (cur.h - place.h).abs() <= 8.0;
        }
        let there = MonitorFromPoint(POINT { x: place.cx() as i32, y: place.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(there, &mut i).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) == there && r.right - r.left >= i.rcWork.right - i.rcWork.left - 16
    }
}
/// Above the other windows, without the keyboard.
pub fn raise(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}
/// Raise a stack of windows in exact back-to-front order (so BOTH sides of a split-screen workspace
/// reliably rise above any foreground/maximized window, ending with `hwnds.last()` focused).
pub fn bring_stack_to_front(hwnds_back_to_front: &[isize]) {
    for &h in hwnds_back_to_front {
        let w = hwnd(h);
        if unsafe { !IsWindow(Some(w)).as_bool() || IsIconic(w).as_bool() } {
            continue;
        }
        front(h);
        unsafe {
            let _ = SetWindowPos(w, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
fn id_of(m: HMONITOR) -> isize {
    m.0 as isize
}
pub fn minimize(h: isize) {
    unsafe {
        // A program that runs as administrator does not take this from us, but it does take the command of its own menu.
        if !ShowWindowAsync(hwnd(h), SW_MINIMIZE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
pub fn minimize_quiet(h: isize) {
    unsafe {
        if !ShowWindowAsync(hwnd(h), SW_SHOWMINNOACTIVE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
/// Where a window was before Show Desktop, also when it was snapped or maximised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub hwnd: isize,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}
pub fn snapshot(h: isize) -> Option<Snapshot> {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() || IsIconic(w).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        if width <= 0 || height <= 0 {
            return None;
        }
        Some(Snapshot { hwnd: h, left: r.left, top: r.top, width, height, maximized: IsZoomed(w).as_bool() })
    }
}
pub fn is_minimized(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() }
}
pub fn restore_snapshot(s: &Snapshot) {
    unsafe {
        let w = hwnd(s.hwnd);
        if !IsWindow(Some(w)).as_bool() {
            return;
        }
        if s.maximized {
            if (IsIconic(w).as_bool() || !IsZoomed(w).as_bool()) && !ShowWindowAsync(w, SW_SHOWMAXIMIZED).as_bool() {
                let _ = PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
            }
            return;
        }
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_RESTORE).as_bool() {
            let _ = PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
        }
        let _ = SetWindowPos(w, None, s.left, s.top, s.width, s.height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}
/// Windows restores some windows late and in the wrong place, so they are placed once more.
pub fn place_snapshot(s: &Snapshot) {
    unsafe {
        let w = hwnd(s.hwnd);
        if !IsWindow(Some(w)).as_bool() || IsIconic(w).as_bool() {
            return;
        }
        if s.maximized {
            if !IsZoomed(w).as_bool() {
                let _ = ShowWindowAsync(w, SW_SHOWMAXIMIZED);
            }
            return;
        }
        let mut cur = RECT::default();
        if GetWindowRect(w, &mut cur).is_ok() && (cur.left != s.left || cur.top != s.top || cur.right - cur.left != s.width || cur.bottom - cur.top != s.height) {
            let _ = SetWindowPos(w, None, s.left, s.top, s.width, s.height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}
pub fn close(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}
fn stage_transitions() -> &'static Mutex<HashSet<isize>> {
    static SET: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Enable or disable native Windows DWM minimize/restore transitions on a single window.
/// Zero registry changes, zero injection. Returns `false` if UIPI blocks an elevated window.
pub fn set_transitions_disabled(h: isize, disabled: bool) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let val: u32 = u32::from(disabled);
        let ok = DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED, &val as *const u32 as _, size_of::<u32>() as u32).is_ok();
        if let Ok(mut set) = stage_transitions().lock() {
            if disabled && ok {
                set.insert(h);
            } else if !disabled {
                set.remove(&h);
            }
        }
        ok
    }
}

/// Keep `DWMWA_TRANSITIONS_FORCEDISABLED = TRUE` on tracked Stage Manager windows while active
/// (eliminating `ShowWindowAsync` timing races) and restore `FALSE` on every other window.
pub fn sync_stage_transitions(hwnds: &[isize], active: bool) {
    if !active {
        reset_all_stage_transitions();
        return;
    }
    let want: HashSet<isize> = hwnds.iter().copied().collect();
    let stale: Vec<isize> = stage_transitions().lock().map(|s| s.iter().copied().filter(|h| !want.contains(h)).collect()).unwrap_or_default();
    for h in stale {
        let _ = set_transitions_disabled(h, false);
    }
    for &h in &want {
        let already = stage_transitions().lock().is_ok_and(|s| s.contains(&h));
        if !already {
            let _ = set_transitions_disabled(h, true);
        }
    }
}

static STAGE_DWM_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Bump the StageFlow DWM-transition generation so any delayed reset from an earlier disengage becomes a no-op.
pub fn bump_stage_dwm_gen() -> u64 {
    STAGE_DWM_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst).wrapping_add(1)
}

/// Reset `DWMWA_TRANSITIONS_FORCEDISABLED` back to `FALSE` ONLY if no newer StageFlow engage/disengage happened.
pub fn reset_tracked_stage_transitions_if_gen(expected: u64) {
    if STAGE_DWM_GEN.load(std::sync::atomic::Ordering::SeqCst) == expected {
        reset_tracked_stage_transitions();
    }
}

/// Reset `DWMWA_TRANSITIONS_FORCEDISABLED` back to `FALSE` ONLY on windows Smoove explicitly touched.
/// Safe to call at runtime (e.g. when entering a game or turning Stage Manager off) without touching games/anti-cheats.
pub fn reset_tracked_stage_transitions() {
    let tracked: Vec<isize> = stage_transitions().lock().map(|mut s| s.drain().collect()).unwrap_or_default();
    for h in tracked {
        unsafe {
            let w = hwnd(h);
            if IsWindow(Some(w)).as_bool() {
                let off = 0u32;
                let _ = DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const u32 as _, 4);
            }
        }
    }
}

/// Reset `DWMWA_TRANSITIONS_FORCEDISABLED` back to `FALSE` on every tracked window and all top-level windows.
/// Called on clean quit, `--restore`, `--uninstall`, and by `guard.rs` after a crash.
pub fn reset_all_stage_transitions() {
    reset_tracked_stage_transitions();
    unsafe extern "system" fn clear_each(h: HWND, _: LPARAM) -> BOOL {
        unsafe {
            let off = 0u32;
            let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const u32 as _, 4);
            true.into()
        }
    }
    unsafe {
        let _ = EnumWindows(Some(clear_each), LPARAM(0));
    }
}

/// Compute the invisible DWM border insets `(left, top, right, bottom)` for a window
/// (e.g. `(7, 0, 7, 7)` for normal Windows 11 frames, `(8, 8, 8, 8)` for maximized windows)
/// so DWM thumbnails crop cleanly to `DWMWA_EXTENDED_FRAME_BOUNDS` with zero jump.
pub fn visible_source_insets(h: isize) -> Option<(i32, i32, i32, i32)> {
    if h == 0 {
        return None;
    }
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() || IsIconic(w).as_bool() {
            return None;
        }
        let (mut wr, mut vf) = (RECT::default(), RECT::default());
        if GetWindowRect(w, &mut wr).is_err() || DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vf as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            return None;
        }
        let dl = (vf.left - wr.left).clamp(0, 32);
        let dt = (vf.top - wr.top).clamp(0, 32);
        let dr = (wr.right - vf.right).clamp(0, 32);
        let db = (wr.bottom - vf.bottom).clamp(0, 32);
        Some((dl, dt, dr, db))
    }
}

/// Predict the exact visible screen rectangle a window will occupy after restoring from minimized,
/// along with whether it will restore maximized (`(rect, will_maximize)`).
pub fn target_restore_rect(h: isize, mon_work: Rect) -> (Rect, bool) {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return (mon_work, false);
        }
        if !IsIconic(w).as_bool() {
            if let Some((r, max)) = frame_info(h) {
                return (r, max);
            }
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(w, &mut p).is_ok() {
            let max = p.flags.contains(WPF_RESTORETOMAXIMIZED) || p.showCmd == SW_SHOWMAXIMIZED.0 as u32;
            if max {
                return (mon_work, true);
            }
            let nr = from(p.rcNormalPosition);
            if nr.w > 40.0 && nr.h > 40.0 {
                // `rcNormalPosition` is in workspace coordinates: virtual screen coords offset only by the
                // monitor's work-area inset `(rcWork.left - rcMonitor.left, rcWork.top - rcMonitor.top)`.
                // Adding `mon_work.x/y` directly would double-offset secondary monitors!
                let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let mon_h = MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONEAREST);
                let (dx, dy) = if GetMonitorInfoW(mon_h, &mut mi).as_bool() { ((mi.rcWork.left - mi.rcMonitor.left) as f32, (mi.rcWork.top - mi.rcMonitor.top) as f32) } else { (0.0, 0.0) };
                let shifted = rect(nr.x + dx, nr.y + dy, nr.w, nr.h);
                let fits = |r: Rect| r.cx() >= mon_work.x && r.cx() <= mon_work.right() && r.cy() >= mon_work.y && r.cy() <= mon_work.bottom();
                return (
                    if fits(shifted) {
                        shifted
                    } else if fits(nr) {
                        nr
                    } else {
                        mon_work
                    },
                    false,
                );
            }
        }
        (mon_work, false)
    }
}

/// True when `h` is currently minimized (`IsIconic`).
pub fn is_iconic(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        IsWindow(Some(w)).as_bool() && IsIconic(w).as_bool()
    }
}

/// True when `h` is explicitly pinned Always-on-Top (`WS_EX_TOPMOST`), e.g. PiP video, Task Manager, or floating tool.
pub fn is_topmost(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        IsWindow(Some(w)).as_bool() && (GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
    }
}

/// True when `h` is an owned dialog/modal popup rather than a primary top-level stage window.
pub fn is_owned_dialog(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        GetWindow(w, GW_OWNER).is_ok_and(|o| !o.is_invalid())
    }
}

/// Move/size a window so its **visible** frame matches `vis` (compensating for invisible DWM borders),
/// or re-maximize it if `maximize` is `true`.
pub fn place_visible_rect(h: isize, vis: Rect, maximize: bool) -> bool {
    place_visible_rect_inner(h, vis, maximize, true)
}

/// Non-blocking variant of `place_visible_rect` without synchronous cross-process `RedrawWindow(..., RDW_ALLCHILDREN)`.
pub fn place_visible_rect_async(h: isize, vis: Rect, maximize: bool) -> bool {
    place_visible_rect_inner(h, vis, maximize, false)
}

fn place_visible_rect_inner(h: isize, vis: Rect, maximize: bool, sync_redraw: bool) -> bool {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        if maximize {
            if !IsZoomed(w).as_bool() {
                // Avoid activating cloaked windows on inactive Virtual Desktops (which would yank focus across desktops).
                if cloaked(w) {
                    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    if GetWindowPlacement(w, &mut p).is_ok() {
                        p.flags = WPF_ASYNCWINDOWPLACEMENT;
                        p.showCmd = SW_SHOWMAXIMIZED.0 as u32;
                        let _ = SetWindowPlacement(w, &p);
                    }
                } else {
                    let _ = ShowWindowAsync(w, SW_SHOWMAXIMIZED);
                }
            }
            return true;
        }
        let (mut wr, mut vf) = (RECT::default(), RECT::default());
        let (dl, dt, dr, db) = if !IsIconic(w).as_bool()
            && !IsZoomed(w).as_bool()
            && GetWindowRect(w, &mut wr).is_ok()
            && DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vf as *mut _ as _, size_of::<RECT>() as u32).is_ok()
        {
            ((vf.left - wr.left).clamp(0, 24), (vf.top - wr.top).clamp(0, 24), (wr.right - vf.right).clamp(0, 24), (wr.bottom - vf.bottom).clamp(0, 24))
        } else {
            (7, 0, 7, 7)
        };
        let x = vis.x.round() as i32 - dl;
        let y = vis.y.round() as i32 - dt;
        let width = (vis.w.round() as i32 + dl + dr).max(120);
        let height = (vis.h.round() as i32 + dt + db).max(90);
        if IsZoomed(w).as_bool() || IsIconic(w).as_bool() {
            let full_r = rect(x as f32, y as f32, width as f32, height as f32);
            let target_mon = MonitorFromPoint(POINT { x: full_r.cx() as i32, y: full_r.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
            let work_r = smooth_core::spaces::work_rect_from_screen(full_r, work_offset_for_monitor(target_mon));
            let is_cloaked = cloaked(w);
            let is_fg = GetForegroundWindow() == w;
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(w, &mut p);
            p.length = size_of::<WINDOWPLACEMENT>() as u32;
            p.flags = WPF_ASYNCWINDOWPLACEMENT;
            p.showCmd = if is_fg { SW_SHOWNORMAL.0 as u32 } else { SW_SHOWNOACTIVATE.0 as u32 };
            p.rcNormalPosition = RECT { left: work_r.x.round() as i32, top: work_r.y.round() as i32, right: work_r.right().round() as i32, bottom: work_r.bottom().round() as i32 };
            let ok = SetWindowPlacement(w, &p).is_ok();
            if !is_cloaked {
                let _ = SetWindowPos(w, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS);
                if sync_redraw {
                    let _ = RedrawWindow(Some(w), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
                }
            }
            return ok;
        }
        let ok = SetWindowPos(w, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS).is_ok();
        if sync_redraw {
            let _ = RedrawWindow(Some(w), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
        ok
    }
}

/// Place `h` immediately behind `above` in Z-order without activating or moving either window.
pub fn stack_behind(h: isize, above: isize) {
    if h == 0 || above == 0 || h == above {
        return;
    }
    unsafe {
        let (w, a) = (hwnd(h), hwnd(above));
        if IsWindow(Some(w)).as_bool() && IsWindow(Some(a)).as_bool() && !IsIconic(w).as_bool() {
            let _ = SetWindowPos(w, Some(a), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}

/// Safely tuck a window onto Stage Manager's strip with DWM native minimize animation suppressed.
/// Always posts `ShowWindowAsync(SW_SHOWMINNOACTIVE)` even if `IsIconic` is currently true so a rapid
/// tuck right after an async restore queues AFTER it in Win32 FIFO order instead of being skipped!
/// Returns `false` if Windows UIPI refuses an elevated (admin) window so Stage Manager marks it floating.
pub fn tuck_silent(h: isize) -> bool {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let _ = set_transitions_disabled(h, true);
        if ShowWindowAsync(w, SW_SHOWMINNOACTIVE).as_bool() {
            return true;
        }
        // Fallback: if UIPI blocks an elevated window, `PostMessageW` also fails with `ERROR_ACCESS_DENIED`.
        PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)).is_ok()
    }
}

/// Park an un-minimized window safely off-screen (`-32000, -32000`) so DWM continues painting live video/animations
/// into StageFlow's 3D thumbnails (optional `live_previews` mode). Always paired with saved original bounds for restore.
pub fn park_offscreen_silent(h: isize) -> bool {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let _ = set_transitions_disabled(h, true);
        if IsZoomed(w).as_bool() {
            let _ = ShowWindowAsync(w, SW_RESTORE);
        }
        SetWindowPos(w, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_ok()
    }
}

/// True when `h` is currently parked off-screen by StageFlow's optional `live_previews` mode.
pub fn is_parked_offscreen(h: isize) -> bool {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let mut rc = RECT::default();
        GetWindowRect(w, &mut rc).is_ok() && (rc.left <= -20000 || rc.top <= -20000)
    }
}

/// True when `h` is currently tucked away by StageFlow (either minimized or parked off-screen).
pub fn is_stage_tucked(h: isize) -> bool {
    is_iconic(h) || is_parked_offscreen(h)
}

/// True once `h` has finished un-minimizing and is visibly presented on screen with a valid frame
/// (used by Stage Manager's zero-blink handover so `fx_hwnd` never fades before the real window appears).
pub fn is_window_presented(h: isize) -> bool {
    if h == 0 {
        return true;
    }
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return true;
        }
        if !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() || cloaked(w) {
            return false;
        }
        frame_info(h).is_some_and(|(r, _)| r.w > 40.0 && r.h > 40.0)
    }
}

/// A few points of what a window shows now, also when something is in front of it.
fn glimpse(w: HWND) -> Option<Vec<u8>> {
    const N: i32 = 24;
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let (cx, cy) = (r.right - r.left, r.bottom - r.top);
        if !(40..=8192).contains(&cx) || !(40..=8192).contains(&cy) {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: cx, biHeight: -cy, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp.into());
        // 2: what the compositor has, which includes what the graphics card has drawn.
        let ok = PrintWindow(w, dc, PRINT_WINDOW_FLAGS(2)).as_bool() && !bits.is_null();
        let out = ok.then(|| {
            let all = std::slice::from_raw_parts(bits as *const u8, (cx * cy * 4) as usize);
            let at = |i: i32| (((i / N) * 2 + 1) * cy / (2 * N) * cx + ((i % N) * 2 + 1) * cx / (2 * N)) as usize * 4;
            (0..N * N).flat_map(|i| all[at(i)..at(i) + 3].iter().copied()).collect()
        });
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        out
    }
}
/// Do two glimpses show the same thing? A blinking cursor or a clock makes no difference.
fn alike(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 12).count() * 50 <= a.len()
}
/// Becomes true once these windows have finished drawing at their new size, or when that takes too long. `others` only have
/// to have heard of it.
pub fn when_drawn(hwnds: &[isize], others: &[isize], most: Duration) -> Arc<AtomicBool> {
    let (done, mine) = (Arc::new(AtomicBool::new(false)), others.iter().chain(hwnds).copied().collect::<Vec<_>>());
    let (flag, look) = (done.clone(), hwnds.to_vec());
    crate::util::thread("drawn", move || {
        let since = Instant::now();
        for &h in &mine {
            let left = most.saturating_sub(since.elapsed()).as_millis().min(150) as u32;
            if left > 0 {
                // An answer means that the new size has been dealt with.
                unsafe { SendMessageTimeoutW(hwnd(h), WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, left, None) };
            }
        }
        let mut open: Vec<(isize, Option<Vec<u8>>)> = look.into_iter().map(|h| (h, None)).collect();
        let heard = Instant::now();
        while !open.is_empty() && since.elapsed() < most {
            std::thread::sleep(Duration::from_millis(45));
            open.retain_mut(|(h, last)| {
                let w = hwnd(*h);
                if unsafe { !IsWindow(Some(w)).as_bool() || IsHungAppWindow(w).as_bool() } {
                    return false;
                }
                let Some(now) = glimpse(w) else { return false };
                let same = last.as_deref().is_some_and(|l| alike(l, &now));
                *last = Some(now);
                !(same && heard.elapsed() >= Duration::from_millis(130))
            });
        }
        flag.store(true, Relaxed);
    });
    done
}

/// Flush DWM for one single vblank so a committed DirectComposition Frame 0 is guaranteed
/// to be scanned out on screen before minimizing the real window behind it (zero start blink).
pub fn flush_dwm() {
    unsafe {
        let _ = DwmFlush();
    }
}

/// Capture a crisp BGRA snapshot of screen rectangle `vis` (downscaled cleanly to at most `max_w`
/// wide to keep memory small) via desktop screen DC `BitBlt`.
/// Works on hardware-accelerated Chromium/Electron/DirectX/WinUI windows with zero process handles
/// and takes ~1 ms — used for Stage Manager's immutable zero-blink handover shield.
pub fn capture_screen_rect(vis: Rect, max_w: u32) -> Option<crate::image::Pixels> {
    let sx = vis.x.round() as i32;
    let sy = vis.y.round() as i32;
    let sw = vis.w.round() as i32;
    let sh = vis.h.round() as i32;
    if sw < 16 || sh < 16 || sw > 8192 || sh > 8192 {
        return None;
    }
    let cap_w = max_w.max(64) as i32;
    let (dw, dh) = if sw > cap_w {
        let dh = ((sh as i64 * cap_w as i64) / sw as i64).clamp(16, 4096) as i32;
        (cap_w, dh)
    } else {
        (sw, sh)
    };
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return None;
        }
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: dw, biHeight: -dh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(screen_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        };
        let old = SelectObject(mem_dc, bmp.into());
        let ok = if dw == sw && dh == sh {
            BitBlt(mem_dc, 0, 0, dw, dh, Some(screen_dc), sx, sy, SRCCOPY).is_ok()
        } else {
            let _ = SetStretchBltMode(mem_dc, HALFTONE);
            let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
            StretchBlt(mem_dc, 0, 0, dw, dh, Some(screen_dc), sx, sy, sw, sh, SRCCOPY).as_bool()
        };
        let out = if ok && !bits.is_null() {
            let len = (dw as usize) * (dh as usize) * 4;
            let mut bgra = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
            // Desktop screen DC leaves alpha byte at 0; set opaque 255 for premultiplied Direct2D!
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            Some(crate::image::Pixels { w: dw as u32, h: dh as u32, bgra })
        } else {
            None
        };
        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        out
    }
}

/// Extract a live `HICON` directly from a window (`WM_GETICON` with short timeout -> `GCLP_HICON`),
/// used as a rock-solid fallback for Windows Terminal, console apps, and unpackaged windows.
pub fn window_icon(h: isize) -> Option<crate::image::Pixels> {
    if h == 0 {
        return None;
    }
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return None;
        }
        let mut hicon: usize = 0;
        for kind in [ICON_BIG as usize, ICON_SMALL2 as usize, ICON_SMALL as usize] {
            let mut res = 0usize;
            if SendMessageTimeoutW(w, WM_GETICON, WPARAM(kind), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 35, Some(&mut res)).0 != 0 && res != 0 {
                hicon = res;
                break;
            }
        }
        if hicon == 0 {
            let cls = GetClassLongPtrW(w, GCLP_HICON);
            if cls != 0 {
                hicon = cls;
            } else {
                let cls_sm = GetClassLongPtrW(w, GCLP_HICONSM);
                if cls_sm != 0 {
                    hicon = cls_sm;
                }
            }
        }
        if hicon == 0 {
            return None;
        }
        crate::image::from_hicon(HICON(hicon as _))
    }
}

/// Resolve the executable path of the process owning `h` (even for child/progress dialogs not in `st.wins`).
pub fn process_exe_for_window(h: isize) -> Option<String> {
    if h == 0 {
        return None;
    }
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid <= 4 {
            return None;
        }
        process_path(pid).filter(|p| !p.is_empty())
    }
}

/// Update a minimized window's `WINDOWPLACEMENT.rcNormalPosition` onto another monitor WITHOUT un-minimizing
/// or flashing it (used when dragging a StageFlow card directly from one screen's side strip to another screen's strip!).
pub fn set_minimized_placement(h: isize, vis: Rect, insets: Option<(i32, i32, i32, i32)>) -> bool {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let (dl, dt, dr, db) = insets.map_or((7.0, 0.0, 7.0, 7.0), |(l, t, r, b)| (l as f32, t as f32, r as f32, b as f32));
        let full_r = rect(vis.x - dl, vis.y - dt, (vis.w + dl + dr).max(120.0), (vis.h + dt + db).max(90.0));
        let target_mon = MonitorFromPoint(POINT { x: full_r.cx() as i32, y: full_r.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
        let work_r = smooth_core::spaces::work_rect_from_screen(full_r, work_offset_for_monitor(target_mon));
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(w, &mut p).is_err() {
            return false;
        }
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        // Updating `rcNormalPosition` on an already-minimized window does not show or paint it;
        // applying synchronously (unless hung) ensures `GetWindowPlacement` / `Lister::list()` immediately
        // reports the destination monitor on the very next frame with zero snap-back race!
        p.flags = if IsHungAppWindow(w).as_bool() { WPF_ASYNCWINDOWPLACEMENT } else { WINDOWPLACEMENT_FLAGS(0) };
        p.showCmd = SW_SHOWMINIMIZED.0 as u32;
        p.rcNormalPosition = RECT { left: work_r.x.round() as i32, top: work_r.y.round() as i32, right: work_r.right().round() as i32, bottom: work_r.bottom().round() as i32 };
        SetWindowPlacement(w, &p).is_ok()
    }
}

/// Restore a tucked window with DWM native restore animation suppressed, optionally placing at `target_rect`
/// using its exact cached invisible DWM border `insets` (or restoring maximized directly when `restore_maximized`).
/// Always uses asynchronous Win32 calls (`WPF_ASYNCWINDOWPLACEMENT` / `ShowWindowAsync`) so Smoove's UI thread
/// never stalls on Chromium/Electron AND rapid clicks stay strictly FIFO-ordered after any queued `tuck_silent`!
pub fn restore_silent(h: isize, activate_focus: bool, target_rect: Option<Rect>, insets: Option<(i32, i32, i32, i32)>, restore_maximized: bool) -> bool {
    unsafe {
        let w = hwnd(h);
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let _ = set_transitions_disabled(h, true);
        if let Some(vis) = target_rect {
            let (dl, dt, dr, db) = insets.map_or((7.0, 0.0, 7.0, 7.0), |(l, t, r, b)| (l as f32, t as f32, r as f32, b as f32));
            let full_r = rect(vis.x - dl, vis.y - dt, (vis.w + dl + dr).max(120.0), (vis.h + dt + db).max(90.0));
            let target_mon = MonitorFromPoint(POINT { x: full_r.cx() as i32, y: full_r.cy() as i32 }, MONITOR_DEFAULTTONEAREST);
            let work_r = smooth_core::spaces::work_rect_from_screen(full_r, work_offset_for_monitor(target_mon));
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(w, &mut p);
            p.length = size_of::<WINDOWPLACEMENT>() as u32;
            p.flags = WPF_ASYNCWINDOWPLACEMENT;
            p.showCmd = if activate_focus { SW_SHOWNORMAL.0 as u32 } else { SW_SHOWNOACTIVATE.0 as u32 };
            p.rcNormalPosition = RECT { left: work_r.x.round() as i32, top: work_r.y.round() as i32, right: work_r.right().round() as i32, bottom: work_r.bottom().round() as i32 };
            if SetWindowPlacement(w, &p).is_err() {
                let _ = ShowWindowAsync(w, SW_RESTORE);
                let _ = place_visible_rect(h, vis, false);
            }
        } else {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let has_p = GetWindowPlacement(w, &mut p).is_ok();
            let want_max = restore_maximized || (has_p && p.flags.contains(WPF_RESTORETOMAXIMIZED));
            if !activate_focus && cloaked(w) && has_p {
                // Window sits on an inactive Virtual Desktop: `SetWindowPlacement` preserves maximized state
                // without calling `SetForegroundWindow` or yanking Windows back to that desktop.
                p.flags = WPF_ASYNCWINDOWPLACEMENT;
                p.showCmd = if want_max { SW_SHOWMAXIMIZED.0 as u32 } else { SW_SHOWNOACTIVATE.0 as u32 };
                let _ = SetWindowPlacement(w, &p);
            } else {
                let cmd = if want_max {
                    SW_SHOWMAXIMIZED
                } else if activate_focus {
                    SW_RESTORE
                } else {
                    SW_SHOWNOACTIVATE
                };
                if !ShowWindowAsync(w, cmd).as_bool() {
                    let _ = PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
                }
            }
        }
        if activate_focus {
            front(h);
        }
        true
    }
}

/// Safely tuck a window onto Stage Manager's strip without stealing focus or using `SW_HIDE`.
pub fn tuck(h: isize) {
    let _ = tuck_silent(h);
}
/// Restore a tucked window while preserving maximized state (used when bringing sibling windows of a stage group back).
pub fn restore_no_focus(h: isize) {
    let _ = restore_silent(h, false, None, None, false);
}
/// What a window lets one do with it, as its own menu would say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Allows {
    pub restore: bool,
    pub move_: bool,
    pub size: bool,
    pub minimize: bool,
    pub maximize: bool,
}
pub fn allows(h: isize) -> Allows {
    let w = hwnd(h);
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        may(style, IsIconic(w).as_bool(), IsZoomed(w).as_bool())
    }
}
/// True when the window has a resizable frame (`WS_THICKFRAME`), even while minimized or maximized.
pub fn is_resizable(h: isize) -> bool {
    unsafe { WINDOW_STYLE(GetWindowLongW(hwnd(h), GWL_STYLE) as u32).contains(WS_THICKFRAME) }
}
fn may(style: WINDOW_STYLE, minimized: bool, zoomed: bool) -> Allows {
    let normal = !minimized && !zoomed;
    Allows {
        restore: !normal,
        move_: normal && style.contains(WS_CAPTION),
        size: normal && style.contains(WS_THICKFRAME),
        minimize: !minimized && style.contains(WS_MINIMIZEBOX),
        maximize: (!zoomed || minimized) && style.contains(WS_MAXIMIZEBOX),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Restore,
    Move,
    Size,
    Minimize,
    Maximize,
}
/// What the menu of the window itself would do.
pub fn command(h: isize, c: Command) {
    let sc = match c {
        Command::Restore => SC_RESTORE,
        Command::Move => SC_MOVE,
        Command::Size => SC_SIZE,
        Command::Minimize => SC_MINIMIZE,
        Command::Maximize => SC_MAXIMIZE,
    };
    // The arrow keys move it then, so it needs the keyboard. Any other way it comes forward as well, except when it goes away.
    if c != Command::Minimize {
        front(h);
    }
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(sc as usize), LPARAM(0));
    }
}
/// The process that draws the desktop.
pub fn is_shell(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut p)) };
    pid == 0 || pid == p
}
pub fn is_taskbar(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    let root = unsafe { GetAncestor(hwnd(h), GA_ROOT) };
    matches!(class(if root.is_invalid() { hwnd(h) } else { root }).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}
/// The process that puts everything on the screen together, or 0 while there is none. Asked twice a second, so it has to
/// cost nothing: its own window tells.
pub fn window_manager() -> u32 {
    let mut pid = 0;
    unsafe {
        if let Ok(h) = FindWindowW(w!("Dwm"), None) {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
    }
    pid
}
/// Whether a process has ended. A handle somebody still holds does not matter: the list has it only while it runs.
pub fn ended(pid: u32) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let (mut more, mut seen) = (Process32FirstW(s, &mut e).is_ok(), 0);
        while more && e.th32ProcessID != pid {
            seen += 1;
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        !more && seen > 0
    }
}
/// The name comes from a snapshot, so no handle is opened.
pub fn is_anticheat_pid(pid: u32) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut hit = false;
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            if e.th32ProcessID == pid {
                hit = smooth_core::anticheat::is_anticheat(&text(&e.szExeFile));
                break;
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        hit
    }
}
/// End a program, but never the desktop or an anti-cheat.
pub fn end_task(pid: u32) -> bool {
    !is_shell(pid) && !is_anticheat_pid(pid) && end(pid)
}
/// End a specific process instance only after verifying via Toolhelp (no anti-cheat handle)
/// and live `GetProcessTimes` + `QueryFullProcessImageNameW` that the PID was not recycled
/// and is not a protected system/shell/anti-cheat executable.
pub fn end_task_verified(pid: u32, expected_exe: &str, expected_create_time: u64) -> bool {
    if pid <= 4 || pid == std::process::id() || is_shell(pid) || is_anticheat_pid(pid) || !smooth_core::stats::can_end_process_exe(expected_exe) {
        return false;
    }
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut ok = false;
        let (mut buf, mut len) = ([0u16; 1024], 1024u32);
        if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
            let actual_exe = String::from_utf16_lossy(&buf[..len as usize]);
            let mut time_ok = true;
            if expected_create_time != 0 {
                let (mut a, mut b, mut k, mut u) = Default::default();
                if GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u).is_ok() {
                    let create = ((a.dwHighDateTime as u64) << 32) | (a.dwLowDateTime as u64);
                    time_ok = create == expected_create_time;
                } else {
                    time_ok = false;
                }
            }
            if time_ok && actual_exe.eq_ignore_ascii_case(expected_exe) && smooth_core::stats::can_end_process_exe(&actual_exe) {
                ok = TerminateProcess(p, 1).is_ok();
            }
        }
        let _ = CloseHandle(p);
        ok
    }
}
pub fn end(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
pub fn elevated(pid: u32) -> bool {
    use windows::Win32::Security::*;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut t = HANDLE::default();
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() && GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        let _ = CloseHandle(p);
        !ok || e.TokenIsElevated != 0
    }
}

/// 16-byte Windows Virtual Desktop GUID (`[0; 16]` when only one desktop exists or unavailable).
pub type DesktopId = smooth_core::stage::DesktopId;

fn read_vd_reg_binary(value_name: PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops");
        let mut sz = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, sub, value_name, RRF_RT_REG_BINARY, None, None, Some(&mut sz)).is_err() || sz == 0 || sz > 4096 {
            return None;
        }
        let mut buf = vec![0u8; sz as usize];
        if RegGetValueW(HKEY_CURRENT_USER, sub, value_name, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut sz)).is_err() {
            return None;
        }
        buf.truncate(sz as usize);
        Some(buf)
    }
}

fn read_vd_reg_binary_at(sub: &HSTRING, value_name: PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let mut sz = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, sub, value_name, RRF_RT_REG_BINARY, None, None, Some(&mut sz)).is_err() || sz == 0 || sz > 4096 {
            return None;
        }
        let mut buf = vec![0u8; sz as usize];
        if RegGetValueW(HKEY_CURRENT_USER, sub, value_name, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut sz)).is_err() {
            return None;
        }
        buf.truncate(sz as usize);
        Some(buf)
    }
}

/// Active Windows 10/11 Virtual Desktop GUID (`< 0.05 ms`, zero polling, 100% documented/anti-cheat safe).
pub fn current_desktop_id() -> DesktopId {
    if let Some(bytes) = read_vd_reg_binary(w!("CurrentVirtualDesktop")) {
        if bytes.len() >= 16 {
            let mut id = [0u8; 16];
            id.copy_from_slice(&bytes[..16]);
            return id;
        }
    }
    // Windows 10 and Windows 11 21H2 store `CurrentVirtualDesktop` under `SessionInfo\<SessionId>\VirtualDesktops`.
    unsafe extern "system" {
        fn ProcessIdToSessionId(dwProcessId: u32, pSessionId: *mut u32) -> i32;
    }
    let mut sid = 0u32;
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) != 0 } {
        let sub = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{sid}\VirtualDesktops"));
        if let Some(bytes) = read_vd_reg_binary_at(&sub, w!("CurrentVirtualDesktop")) {
            if bytes.len() >= 16 {
                let mut id = [0u8; 16];
                id.copy_from_slice(&bytes[..16]);
                return id;
            }
        }
    }
    if let Some(bytes) = read_vd_reg_binary(w!("VirtualDesktopIDs")) {
        if bytes.len() >= 16 {
            let mut id = [0u8; 16];
            id.copy_from_slice(&bytes[..16]);
            return id;
        }
    }
    [0u8; 16]
}

/// All currently existing Windows Virtual Desktop GUIDs (used to clean up deleted desktops cleanly).
pub fn all_desktop_ids() -> Vec<DesktopId> {
    let Some(bytes) = read_vd_reg_binary(w!("VirtualDesktopIDs")) else {
        return Vec::new();
    };
    bytes.as_chunks::<16>().0.to_vec()
}

fn is_fullscreen_window(class: &str, style: WINDOW_STYLE, zoomed: bool, r: RECT, q: RECT, work: RECT) -> bool {
    if matches!(
        class,
        "#32769"
            | "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "TaskListThumbnailWnd"
            | "XamlExplorerHostIslandWindow"
            | "IslandWindow"
            | "Windows.UI.Core.CoreWindow"
            | "ForegroundStaging"
            | "MultitaskingViewFrame"
    ) {
        return false;
    }
    let has_caption = style.contains(WS_CAPTION);
    // Allow 2 px DPI-rounding tolerance for captionless borderless-fullscreen games / DXGI flip-model windows.
    let tol = if !has_caption { 2 } else { 0 };
    let covers_monitor = r.left <= q.left + tol && r.top <= q.top + tol && r.right >= q.right - tol && r.bottom >= q.bottom - tol;
    if !covers_monitor {
        return false;
    }
    // Programs that draw their own title bar clear `WS_CAPTION`, or resize to `rcWork` without
    // `WS_MAXIMIZE`, and while the taskbar is hidden `rcWork` is the whole screen.
    // When a bar reserves space (`work != q`), normal maximised windows stop at `work` — only a true
    // fullscreen or borderless-fullscreen window covers the entire `rcMonitor` including behind the bar.
    let bar_reserved = work != q;
    let resizable = style.contains(WS_THICKFRAME);
    let maximised = zoomed || style.contains(WS_MAXIMIZE);
    let known_game_cls = smooth_core::anticheat::is_game_class(class);
    if known_game_cls && !has_caption {
        return true;
    }
    if !bar_reserved && (maximised && (resizable || has_caption) || (resizable && !style.contains(WS_POPUP) && (has_caption || smooth_core::anticheat::is_desktop_class(class)))) {
        return false;
    }
    if bar_reserved && has_caption && maximised {
        return false;
    }
    true
}

/// The monitor a window covers completely, taskbar area included.
pub fn fullscreen(h: isize) -> Option<isize> {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindowVisible(w).as_bool() || cloaked(w) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if overlay_style(ex) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        is_fullscreen_window(&class(w), style, IsZoomed(w).as_bool(), r, i.rcMonitor, i.rcWork).then_some(m.0 as isize)
    }
}
/// The monitor that has most of a window.
pub fn monitor_of(h: isize) -> isize {
    unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST).0 as isize }
}
/// Does what is visible of a window reach into this part of a monitor (`left, top, right, bottom`)?
pub fn reaches(h: isize, monitor: isize, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
    unsafe {
        let w = hwnd(h);
        // A maximised window hangs a little over the edges, into the next monitor.
        if IsZoomed(w).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
            return false;
        }
        let mut q = RECT::default();
        // Without the invisible edges that are there to be grabbed.
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(w, &mut q).is_err() {
            return false;
        }
        q.left < r && q.right > l && q.top < b && q.bottom > t
    }
}
/// Windows itself says a full-screen game is running.
pub fn game_running() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// Windows keeps a list of the games it has seen, for its Game Bar and Game Mode. It knows those that come from no shop
/// and those that fill the screen with an ordinary window. `exe` is a full path in small letters.
/// Cached in memory and refreshed asynchronously so app switches never do registry I/O on the UI thread.
pub fn listed_game(exe: &str) -> bool {
    const LIST: &str = r"System\GameConfigStore\Children";
    const REFRESH: Duration = Duration::from_secs(60);
    struct Cache {
        set: RwLock<(HashSet<String>, Option<Instant>)>,
        loading: AtomicBool,
    }
    static CACHE: OnceLock<Cache> = OnceLock::new();
    if exe.is_empty() {
        return false;
    }
    let cache = CACHE.get_or_init(|| Cache { set: RwLock::new((HashSet::new(), None)), loading: AtomicBool::new(false) });
    let (hit, stale) = {
        let g = cache.set.read().unwrap_or_else(|e| e.into_inner());
        (g.0.contains(exe), g.1.is_none_or(|t| t.elapsed() > REFRESH))
    };
    if stale && !cache.loading.swap(true, Relaxed) {
        crate::util::thread("game-store", move || {
            let mut set = HashSet::new();
            for k in reg_keys(HKEY_CURRENT_USER, LIST) {
                if let Some(p) = reg_text(HKEY_CURRENT_USER, &format!("{LIST}\\{k}"), "MatchedExeFullPath") {
                    set.insert(p.to_lowercase());
                }
            }
            if let Ok(mut g) = cache.set.write() {
                *g = (set, Some(Instant::now()));
            }
            cache.loading.store(false, Relaxed);
        });
    }
    hit
}

/// Pre-warm the GameConfigStore cache off the UI thread at startup.
pub fn warm_game_store() {
    let _ = listed_game("_");
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Something appeared, disappeared, moved between desktops or was minimised.
    List,
    /// Another process took the foreground.
    Foreground,
    /// The window in front moved or changed size; only with `FOLLOW`.
    Moved,
    /// A window started or ended a move/size drag (only emitted when `ZONES` is true).
    DragStart(isize),
    DragEnd(isize),
    /// A taskbar window of Explorer was shown.
    Taskbar,
}

/// Report `Change::Moved` as well.
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
static WATCH_TID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const WM_SYNC_FOLLOW: u32 = WM_APP + 1;

/// Enable or disable `EVENT_OBJECT_LOCATIONCHANGE` tracking on the active foreground thread immediately
/// (unhooking any active fullscreen game thread right away instead of waiting for the next focus change).
pub fn set_follow(on: bool) {
    let prev = FOLLOW.swap(on, Relaxed);
    if prev != on {
        let tid = WATCH_TID.load(Relaxed);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_SYNC_FOLLOW, WPARAM(0), LPARAM(0));
            }
        }
    }
}
/// Report `Change::DragStart` and `Change::DragEnd` for C6 Window Zones.
pub static ZONES: AtomicBool = AtomicBool::new(false);
/// While a window is dragged it moves with every step of the mouse; this often is enough.
const MOVES: Duration = Duration::from_millis(50);

thread_local! {
    static POST: RefCell<Option<Post<Change>>> = const { RefCell::new(None) };
    static FOLLOWED: Cell<Option<HWINEVENTHOOK>> = const { Cell::new(None) };
    static BAR_THREADS: RefCell<HashSet<u32>> = RefCell::new(HashSet::new());
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Watch for what the shell hook does not report. Runs on its own high-priority thread; costs nothing while nothing happens.
pub fn watch(post: Post<Change>) {
    fn is_bar_class(h: HWND) -> bool {
        matches!(class(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
    fn notify_taskbar() -> Option<Change> {
        let now = Instant::now();
        if SHOWN.get().is_some_and(|t| now - t < MOVES) {
            return None;
        }
        SHOWN.set(Some(now));
        Some(Change::Taskbar)
    }
    fn watch_bar_thread(h: HWND) {
        unsafe {
            let tid = GetWindowThreadProcessId(h, None);
            if tid != 0 && BAR_THREADS.with_borrow_mut(|s| s.insert(tid)) {
                SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(hook), 0, tid, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            }
        }
    }
    unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
            return;
        }
        let what = match ev {
            EVENT_SYSTEM_FOREGROUND => {
                follow(h);
                if is_bar_class(h) {
                    watch_bar_thread(h);
                    crate::taskbar::suppress_now(h);
                    Change::Taskbar
                } else {
                    Change::Foreground
                }
            }
            EVENT_SYSTEM_MOVESIZESTART => {
                if !ZONES.load(Relaxed) {
                    return;
                }
                Change::DragStart(id(h))
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                if ZONES.load(Relaxed) {
                    POST.with_borrow(|p| {
                        if let Some(p) = p {
                            p(Change::DragEnd(id(h)));
                        }
                    });
                }
                if !FOLLOW.load(Relaxed) {
                    return;
                }
                Change::Moved
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                if is_bar_class(h) {
                    // Explorer slides the auto-hidden taskbar into view without always firing EVENT_OBJECT_SHOW.
                    crate::taskbar::suppress_now(h);
                    let Some(c) = notify_taskbar() else { return };
                    c
                } else if crate::notify::suppress_toast_now(h) {
                    watch_bar_thread(h);
                    return;
                } else {
                    if !FOLLOW.load(Relaxed) {
                        return;
                    }
                    let now = Instant::now();
                    if unsafe { GetAncestor(h, GA_ROOT) } != h || MOVED.get().is_some_and(|t| now - t < MOVES) {
                        return;
                    }
                    MOVED.set(Some(now));
                    Change::Moved
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
                if is_bar_class(h) {
                    // Suppress immediately on this high-priority thread before the UI thread even wakes up.
                    watch_bar_thread(h);
                    crate::taskbar::suppress_now(h);
                    let Some(c) = notify_taskbar() else { return };
                    c
                } else if crate::notify::suppress_toast_now(h) {
                    watch_bar_thread(h);
                    return;
                } else if ev == EVENT_OBJECT_UNCLOAKED {
                    if class(h) == "ApplicationFrameWindow" {
                        crate::captures::appeared(h);
                    }
                    Change::List
                } else {
                    return;
                }
            }
            _ => Change::List,
        };
        POST.with_borrow(|p| {
            if let Some(p) = p {
                p(what)
            }
        });
    }
    /// Places are reported for everything that moves, the pointer included, so listen to one thread only.
    fn follow(h: HWND) {
        unsafe {
            if let Some(old) = FOLLOWED.take() {
                let _ = UnhookWinEvent(old);
            }
            if FOLLOW.load(Relaxed) {
                let thread = GetWindowThreadProcessId(h, None);
                if thread != 0 {
                    let e = EVENT_OBJECT_LOCATIONCHANGE;
                    FOLLOWED.set(Some(SetWinEventHook(e, e, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)));
                }
            }
        }
    }
    crate::util::thread("windows", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        POST.set(Some(post));
        for (a, b) in [
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
        ] {
            SetWinEventHook(a, b, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        // Watch Explorer's taskbar and Windows' toast banner threads directly for slide-in location changes (zero overhead on other apps).
        for bar in crate::taskbar::explorer_bars() {
            watch_bar_thread(bar);
        }
        for toast in crate::notify::toast_windows() {
            watch_bar_thread(toast);
            if crate::notify::suppress_banners() {
                crate::notify::suppress_toast_now(toast);
            }
        }
        follow(GetForegroundWindow());
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        WATCH_TID.store(GetCurrentThreadId(), Relaxed);
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_SYNC_FOLLOW {
                follow(GetForegroundWindow());
                continue;
            }
            DispatchMessageW(&m);
        }
        WATCH_TID.store(0, Relaxed);
    });
}

/// A readable name for a program without one: its file description, else the file name.
pub fn describe(exe: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let read = || unsafe {
        let p = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u32; (n as usize).div_ceil(4)];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut q, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as _, w!(r"\VarFileInfo\Translation"), &mut q, &mut len).as_bool() || q.is_null() || len < 4 {
            return None;
        }
        let t = std::ptr::read_unaligned(q as *const [u16; 2]);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]));
        if !VerQueryValueW(b.as_ptr() as _, &key, &mut q, &mut len).as_bool() || q.is_null() || len < 2 {
            return None;
        }
        let words: Vec<u16> = (0..len as usize).map(|i| std::ptr::read_unaligned((q as *const u16).add(i))).collect();
        let s = text(&words);
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    };
    read().unwrap_or_else(|| file_stem(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_menu_offers_what_the_window_can_do() {
        let all = WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        assert_eq!(may(all, false, false), Allows { restore: false, move_: true, size: true, minimize: true, maximize: true });
        assert_eq!(may(all, false, true), Allows { restore: true, move_: false, size: false, minimize: true, maximize: false });
        assert_eq!(may(all, true, false), Allows { restore: true, move_: false, size: false, minimize: false, maximize: true });
        assert_eq!(may(WS_CAPTION, false, false), Allows { move_: true, ..Default::default() });
        assert_eq!(may(WS_POPUP, false, false), Allows::default());
    }
    #[test]
    fn the_taskbar_shows_what_windows_shows() {
        let none = WINDOW_EX_STYLE(0);
        for (ex, owned, cloak, there, what) in [
            (none, false, 0, true, "a plain window"),
            (none, false, 1, true, "cloaked by its app"),
            (none, false, 2, false, "on another desktop, or asleep"),
            (none, false, 3, false, "both"),
            (none, false, 4, false, "cloaked with its owner"),
            (none, true, 0, false, "a dialog"),
            (WS_EX_APPWINDOW, true, 0, true, "a dialog that wants to be there"),
            (WS_EX_TOOLWINDOW, false, 0, false, "a palette"),
            (WS_EX_NOACTIVATE, false, 0, false, "a keyboard on the screen"),
            (WS_EX_TRANSPARENT | WS_EX_LAYERED, false, 0, false, "an overlay"),
        ] {
            assert_eq!(belongs(ex, || owned, || cloak), there, "{what}");
        }
    }
    /// For a look at what counts as an app right now.
    #[test]
    #[ignore = "prints the windows of whoever runs it"]
    fn list_the_windows() {
        for w in Lister::default().list() {
            println!("{} minimized {} cloak {} untitled {}", w.exe, w.minimized, cloak(hwnd(w.hwnd)), title(w.hwnd).is_empty());
        }
    }
    #[test]
    fn a_process_that_ended_is_told_from_one_that_runs() {
        assert!(!ended(std::process::id()));
        let mut p = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        p.wait().unwrap();
        // Still held by `p`.
        assert!(ended(p.id()));
        let m = window_manager();
        assert!(m == 0 || !ended(m));
    }
    #[test]
    fn a_program_windows_never_saw_as_a_game_is_not_listed() {
        assert!(!listed_game(""));
        assert!(!listed_game(r"c:\windows\explorer.exe"));
    }
    #[test]
    #[ignore = "needs a computer that has played something"]
    fn games_windows_has_seen_are_listed() {
        let list = r"System\GameConfigStore\Children";
        let all: Vec<_> = reg_keys(HKEY_CURRENT_USER, list).iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{list}\\{k}"), "MatchedExeFullPath")).collect();
        assert!(!all.is_empty());
        for p in all {
            assert!(listed_game(&p.to_lowercase()), "{p}");
        }
    }
    #[test]
    fn borderless_maximised_windows_are_not_full_screen() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let work = RECT { left: 0, top: 0, right: 2560, bottom: 1544 };
        let over = RECT { left: -7, top: -7, right: 2567, bottom: 1607 };
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP, false, screen, screen, screen));
        assert!(is_fullscreen_window("UnityWndClass", WINDOW_STYLE(0), false, screen, screen, screen));
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_MAXIMIZE | WS_SYSMENU, true, screen, screen, screen), "a video in a browser that was maximised");
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE, true, over, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, screen, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_THICKFRAME, false, screen, screen, screen));
        assert!(!is_fullscreen_window("IslandWindow", WS_POPUP, false, screen, screen, screen));
        assert!(!is_fullscreen_window("Windows.UI.Core.CoreWindow", WS_POPUP, false, screen, screen, screen));
        // With a reserved bar strip, a normal maximised app stops at `work` while a borderless-fullscreen game covers `screen`.
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, work, screen, work));
        assert!(is_fullscreen_window("RiotWindowClass", WS_POPUP | WS_THICKFRAME, false, screen, screen, work));
    }
    #[test]
    fn click_through_and_overlay_styles() {
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!click_through(WS_EX_TRANSPARENT));
        assert!(!click_through(WS_EX_LAYERED));
        assert!(!click_through(WINDOW_EX_STYLE(0)));
        assert!(overlay_style(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(overlay_style(WS_EX_NOACTIVATE));
        assert!(!overlay_style(WS_EX_TOOLWINDOW));
        assert!(!overlay_style(WS_EX_TOPMOST));
    }
    #[test]
    fn dwm_transition_suppression_sets_and_resets_cleanly() {
        unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("smoove-test-dwm"), WS_OVERLAPPEDWINDOW, 0, 0, 200, 150, None, None, None, None).unwrap();
            let hid = id(h);
            assert!(set_transitions_disabled(hid, true));
            assert!(stage_transitions().lock().unwrap().contains(&hid));
            assert!(set_transitions_disabled(hid, false));
            assert!(!stage_transitions().lock().unwrap().contains(&hid));
            let _ = DestroyWindow(h);
        }
    }
    #[test]
    fn a_window_is_drawn_when_it_looks_the_same_twice() {
        let a = vec![100u8; 24 * 24 * 3];
        let mut b = a.clone();
        b[..20].fill(250);
        assert!(alike(&a, &b), "a cursor");
        b.fill(0);
        assert!(!alike(&a, &b) && !alike(&a, &a[1..]));
        // Windows that are gone hold nobody up.
        let t = Instant::now();
        let done = when_drawn(&[0x7FFF_FFF0], &[], Duration::from_millis(900));
        while !done.load(Relaxed) && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(done.load(Relaxed) && t.elapsed() < Duration::from_millis(600));
    }
    #[test]
    fn async_place_and_stack_behind_are_safe_on_invalid_or_hidden_windows() {
        assert!(!place_visible_rect_async(0, rect(0.0, 0.0, 800.0, 600.0), false));
        stack_behind(0, 0);
        stack_behind(123, 123);
        unsafe {
            let a = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("smoove-test-a"), WS_OVERLAPPEDWINDOW, 0, 0, 200, 150, None, None, None, None).unwrap();
            let b = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("smoove-test-b"), WS_OVERLAPPEDWINDOW, 40, 40, 200, 150, None, None, None, None).unwrap();
            assert!(place_visible_rect_async(id(b), rect(100.0, 100.0, 400.0, 300.0), false));
            stack_behind(id(b), id(a));
            let _ = DestroyWindow(b);
            let _ = DestroyWindow(a);
        }
    }
    #[test]
    fn alt_tab_switch_fallback_triggers_for_games_minimized_and_unmoved_focus() {
        // Normal desktop switch where SetForegroundWindow moved foreground cleanly does not need SwitchToThisWindow.
        assert!(!needs_alt_tab_switch(true, true, false, false, false));
        // SetForegroundWindow returned true, yet foreground never moved (common with fullscreen games) -> must switch.
        assert!(needs_alt_tab_switch(true, false, false, false, false));
        // SetForegroundWindow failed -> must switch.
        assert!(needs_alt_tab_switch(false, false, false, false, false));
        // Minimized target (async SW_RESTORE) -> must switch so Windows restores + activates atomically.
        assert!(needs_alt_tab_switch(true, true, true, false, false));
        // Leaving a game or fullscreen/topmost window -> must run Windows' Alt+Tab switch path so the game yields.
        assert!(needs_alt_tab_switch(true, true, false, true, false));
        assert!(needs_alt_tab_switch(true, true, false, false, true));
    }
}
