//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
use crate::util::data_dir;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Fast check without `OpenProcess`: `GetShellWindow()` belongs to Explorer, so comparing PIDs is a single kernel read.
fn is_explorer_bar(h: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let shell = GetShellWindow();
        if !shell.is_invalid() {
            let mut shell_pid = 0;
            GetWindowThreadProcessId(shell, Some(&mut shell_pid));
            if shell_pid != 0 {
                return pid == shell_pid;
            }
        }
        crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe"))
    }
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                if is_explorer_bar(h) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
pub(crate) fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}

/// How the taskbar is now: whether it hides itself.
pub(crate) fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 }
}
/// What it will go back to, while it is hidden.
pub(crate) fn noted() -> Option<u32> {
    Some(std::fs::read_to_string(note()).ok()?.trim().parse().unwrap_or(ABS_ALWAYSONTOP))
}
pub(crate) fn note_state(state: u32) -> bool {
    smooth_core::store::write_atomic(&note(), state.to_string().as_bytes()).is_ok()
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        crate::util::thread("taskbar", move || {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            }
            rx.into_iter().for_each(|job| job());
        });
        tx
    });
    let _ = asker.send(Box::new(what));
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// It is being given back, so nobody may hide it again.
static RETURNED: AtomicBool = AtomicBool::new(false);
/// True while this process is actively replacing the Windows taskbar (checked lock-free on the WinEvent hook thread).
static ENFORCING: AtomicBool = AtomicBool::new(false);

pub fn hidden() -> bool {
    note().exists()
}
pub fn enforcing() -> bool {
    ENFORCING.load(SeqCst) && !RETURNED.load(SeqCst)
}
pub fn set_enforcing(on: bool) {
    ENFORCING.store(on, SeqCst);
}
/// Hide a single Explorer taskbar HWND immediately, without waiting on the UI thread or Explorer.
pub fn suppress_now(h: HWND) {
    if !enforcing() || !is_explorer_bar(h) {
        return;
    }
    unsafe {
        let _ = ShowWindowAsync(h, SW_HIDE);
        let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_ASYNCWINDOWPOS);
    }
}
pub fn hide() {
    RETURNED.store(false, SeqCst);
    ENFORCING.store(true, SeqCst);
    // Out of sight immediately on the caller thread: zero IPC wait, no flash on boot.
    cover();
    ask(|| {
        let state = (!hidden()).then(state);
        if state.is_some_and(|s| !note_state(s)) {
            return;
        }
        if RETURNED.load(SeqCst) {
            return;
        }
        ENFORCING.store(true, SeqCst);
        cover();
        if state.is_some() {
            set_state(ABS_AUTOHIDE);
            cover();
        }
    });
}
/// Run a callback on the taskbar worker once all queued hide/state requests have completed, without blocking the UI thread.
pub fn after_hide(f: impl FnOnce() + Send + 'static) {
    ask(f);
}
/// Hide what Explorer has shown again.
pub fn cover() {
    if RETURNED.load(SeqCst) || (!ENFORCING.load(SeqCst) && !hidden()) {
        return;
    }
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                if IsWindowVisible(h).as_bool() && is_explorer_bar(h) {
                    // Not waiting: if Explorer hangs, the bar must not hang with it.
                    let _ = ShowWindowAsync(h, SW_HIDE);
                    let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_ASYNCWINDOWPOS);
                }
                after = Some(h);
            }
        }
    }
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    cover();
    ask(|| {
        if !RETURNED.load(SeqCst) && (ENFORCING.load(SeqCst) || hidden()) {
            set_state(ABS_AUTOHIDE);
            cover();
        }
    });
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    ENFORCING.store(false, SeqCst);
    RETURNED.store(true, SeqCst);
    ask(restore);
    if !time.is_zero() {
        finish(time);
    }
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    ENFORCING.store(false, SeqCst);
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the note stays for later.
        return;
    }
    RETURNED.store(true, SeqCst);
    let show = || {
        for h in &bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
                let _ = SetWindowPos(*h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS);
            }
        }
    };
    show();
    set_state(t.trim().parse().unwrap_or(ABS_ALWAYSONTOP));
    // Not before Explorer has answered. If it never does, there still is something for the guard to go by.
    let _ = std::fs::remove_file(note());
    // Another copy that is still running may have hidden it in the meantime.
    show();
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = state();
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
}

/// Which screen edge an AppBar strip reserves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarEdge {
    Bottom,
    Top,
    Left,
    Right,
}

/// The screen-edge rectangle a strip reserves on `m`.
fn strip_rect(m: &crate::util::Monitor, edge: BarEdge, thickness: i32) -> RECT {
    let t = thickness.max(0);
    match edge {
        BarEdge::Top => RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + t },
        BarEdge::Bottom => RECT { left: m.x, top: m.y + m.h - t, right: m.x + m.w, bottom: m.y + m.h },
        BarEdge::Left => RECT { left: m.x, top: m.y, right: m.x + t, bottom: m.y + m.h },
        BarEdge::Right => RECT { left: m.x + m.w - t, top: m.y, right: m.x + m.w, bottom: m.y + m.h },
    }
}

/// Whether `work` (`left, top, right, bottom`) still overlaps the reserved edge strip.
pub fn strip_uncovered(work: (i32, i32, i32, i32), m: &crate::util::Monitor, edge: BarEdge, thickness: i32) -> bool {
    if thickness <= 0 {
        return false;
    }
    match edge {
        BarEdge::Top => work.1 < m.y + thickness,
        BarEdge::Bottom => work.3 > m.y + m.h - thickness,
        BarEdge::Left => work.0 < m.x + thickness,
        BarEdge::Right => work.2 > m.x + m.w - thickness,
    }
}

/// Current work area of `monitor` as `(left, top, right, bottom)`.
pub fn work_area(monitor: isize) -> Option<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut info).as_bool() }.then(|| {
        let r = info.rcWork;
        (r.left, r.top, r.right, r.bottom)
    })
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
}
impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uCallbackMessage = message;
            unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
        });
        Strip { hwnd }
    }
    pub fn set(&self, m: &crate::util::Monitor, edge: BarEdge, thickness: i32) {
        let rc = strip_rect(m, edge, thickness);
        let u_edge = match edge {
            BarEdge::Top => ABE_TOP,
            BarEdge::Bottom => ABE_BOTTOM,
            BarEdge::Left => ABE_LEFT,
            BarEdge::Right => ABE_RIGHT,
        };
        let hwnd = self.hwnd;
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uEdge = u_edge;
            d.rc = rc;
            // No ABM_QUERYPOS: the bar's place is fixed, only the reservation matters.
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
            cover();
        });
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let h = self.hwnd;
        ask(move || {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(crate::util::hwnd(h))) };
            cover();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strip_rect_and_work_area_check_all_four_edges() {
        let m = crate::util::Monitor { id: 1, name: String::new(), x: -1920, y: 120, w: 1920, h: 1200, scale: 1.0, primary: false };
        let bottom = strip_rect(&m, BarEdge::Bottom, 60);
        assert_eq!((bottom.left, bottom.top, bottom.right, bottom.bottom), (-1920, 1260, 0, 1320));
        let top = strip_rect(&m, BarEdge::Top, 60);
        assert_eq!((top.left, top.top, top.right, top.bottom), (-1920, 120, 0, 180));
        let left = strip_rect(&m, BarEdge::Left, 64);
        assert_eq!((left.left, left.top, left.right, left.bottom), (-1920, 120, -1856, 1320));
        let right = strip_rect(&m, BarEdge::Right, 64);
        assert_eq!((right.left, right.top, right.right, right.bottom), (-64, 120, 0, 1320));

        // Full monitor work area leaves all 4 strips uncovered.
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, BarEdge::Bottom, 60));
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, BarEdge::Top, 60));
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, BarEdge::Left, 64));
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, BarEdge::Right, 64));
        // Exact reservation or extra space reserved by another bar is covered.
        assert!(!strip_uncovered((-1920, 120, 0, 1260), &m, BarEdge::Bottom, 60));
        assert!(!strip_uncovered((-1920, 120, 0, 1200), &m, BarEdge::Bottom, 60));
        assert!(!strip_uncovered((-1856, 120, 0, 1320), &m, BarEdge::Left, 64));
        assert!(!strip_uncovered((-1920, 120, -64, 1320), &m, BarEdge::Right, 64));
        assert!(!strip_uncovered((-1920, 180, 0, 1320), &m, BarEdge::Top, 60));
        assert!(!strip_uncovered((-1920, 220, 0, 1320), &m, BarEdge::Top, 60));
        assert!(!strip_uncovered((-1920, 120, 0, 1320), &m, BarEdge::Bottom, 0));
    }
    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
}
