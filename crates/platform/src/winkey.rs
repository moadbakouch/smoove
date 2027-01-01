//! The Windows key, asked for at Windows itself.
//!
//! The hook in `keys` does not get to see every press: while a program that runs as administrator is in front, Windows keeps
//! the keys from everybody below it, and a hook that was too slow once is dropped without a word. Then the Start menu of
//! Windows opened. A hotkey comes from Windows itself, whoever is in front, at the moment the key goes down.
//!
//! - If the hook saw the press too, all that is left to do is a meaningless key right after it, so that Windows does not
//!   take the Win key for pressed alone, whatever happens until it is released.
//! - If it did not, a window of ours takes the front. That is allowed to whoever just got a hotkey. From then on the keys come to
//!   us again: the meaningless key gets through, and the hook hears the release and what is pressed until then.
use crate::util::{hwnd, id};
use crate::{keys, Post};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{AppVisibility, IAppVisibility};
use windows::Win32::UI::WindowsAndMessaging::*;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static WANTED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Who was in front before our window took its place for a moment; 0 if it did not.
static INSTEAD_OF: AtomicIsize = AtomicIsize::new(0);
/// When the hook saw a Win key go down last, as the keyboard has it.
pub(crate) static SEEN: AtomicU32 = AtomicU32::new(0);
/// The hook has seen a key of ours.
pub(crate) static ALIVE: AtomicBool = AtomicBool::new(false);
/// The Win key that is down although the hook did not see it go down; 0 if there is none.
pub(crate) static ADOPT: AtomicU32 = AtomicU32::new(0);

const SWITCH: u32 = WM_APP;
const RELEASED: u32 = WM_APP + 1;
const WATCH: usize = 1;
const LOOK: usize = 2;
/// How far apart the hook and the hotkey may put the same press, in milliseconds.
const SAME: u32 = 150;
/// Whoever opens something on this key has taken the keyboard by then.
const ENOUGH: Duration = Duration::from_millis(700);

/// Did the hook see this press?
fn seen(at: u32, hook: u32) -> bool {
    hook != 0 && at.wrapping_sub(hook).min(hook.wrapping_sub(at)) <= SAME
}

/// The window that is really in front, if `h` is only ours in its place.
pub(crate) fn behind(h: isize) -> isize {
    let real = INSTEAD_OF.load(Relaxed);
    if h != 0 && real != 0 && h == WINDOW.load(Relaxed) {
        real
    } else {
        h
    }
}

struct State {
    post: Post<keys::Key>,
    /// Since when the Win key is up again.
    up: Option<Instant>,
    /// What to write down about the last press.
    note: Option<String>,
}
thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

fn held() -> bool {
    [VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}
/// Is the Start menu of Windows open?
fn windows_start() -> bool {
    unsafe { CoCreateInstance::<_, IAppVisibility>(&AppVisibility, None, CLSCTX_ALL).and_then(|v| v.IsLauncherVisible()) }.is_ok_and(|b| b.as_bool())
}

fn pressed(h: HWND, vk: u16, at: u32) {
    let by_hook = seen(at, SEEN.load(Relaxed));
    let in_game = keys::IN_GAME.load(Relaxed);
    let mut took = false;
    let mut hook = true;
    let front = unsafe { GetForegroundWindow() };
    if by_hook {
        keys::nothing();
    } else {
        let locked = keys::WIN_LOCKED.load(Relaxed);
        if locked {
            // Win key is locked (e.g. Auto-lock in games): never steal foreground from an elevated
            // fullscreen game or inject SendInput!
            return;
        }
        unsafe {
            INSTEAD_OF.store(id(front), Relaxed);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            took = SetForegroundWindow(h).as_bool();
            ALIVE.store(false, Relaxed);
            keys::nothing();
            let since = Instant::now();
            while !ALIVE.load(Relaxed) && since.elapsed() < Duration::from_millis(15) {
                std::thread::sleep(Duration::from_millis(1));
            }
            hook = ALIVE.load(Relaxed);
        }
        ADOPT.store(vk as u32, Relaxed);
        STATE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.up = None;
                if !hook {
                    // Windows has dropped it, or it never worked.
                    keys::stop();
                    keys::start(s.post.clone());
                }
            }
        });
        unsafe { SetTimer(Some(h), WATCH, 10, None) };
    }
    if in_game || !by_hook {
        let class = crate::wins::window_class(id(front));
        STATE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.note = Some(format!(
                    "game {} | seen by the hook {} | hook alive {} | came to the front {} | in front {class}",
                    in_game as u8,
                    by_hook as u8,
                    hook as u8,
                    if by_hook { "-".into() } else { (took as u8).to_string() }
                ));
            }
        });
        unsafe { SetTimer(Some(h), LOOK, 450, None) };
    }
}

/// Our window is in front in place of another one: until somebody else takes over, or nobody does.
fn watch(h: HWND) {
    let ours = unsafe { GetForegroundWindow() } == h;
    let now = Instant::now();
    let up = STATE.with_borrow_mut(|s| {
        let s = s.as_mut()?;
        if held() {
            s.up = None;
        } else if s.up.is_none() {
            s.up = Some(now);
            // The hook has heard nothing since: it was let go before we came to the front, or before there was a new hook.
            if ADOPT.swap(0, Relaxed) != 0 {
                (s.post)(keys::Key::Win);
            } else if keys::WIN_LOCKED.load(Relaxed) {
                return Some(ENOUGH);
            }
        }
        s.up.map(|t| t.elapsed())
    });
    // Somebody else has the keyboard, or nobody wanted it.
    if up.is_some() && !ours {
        done(h);
    } else if up.is_some_and(|t| t >= ENOUGH) {
        give_front_back(h);
    }
}
fn give_front_back(h: HWND) {
    let before = INSTEAD_OF.load(Relaxed);
    unsafe {
        if GetForegroundWindow() == h && IsWindow(Some(hwnd(before))).as_bool() {
            let _ = SetForegroundWindow(hwnd(before));
        }
    }
    done(h);
}
fn done(h: HWND) {
    unsafe {
        let _ = KillTimer(Some(h), WATCH);
        let _ = ShowWindow(h, SW_HIDE);
    }
    ADOPT.store(0, Relaxed);
    INSTEAD_OF.store(0, Relaxed);
}

/// The hook heard the release of a key it had adopted, and something else was pressed meanwhile: nothing will open.
pub(crate) fn released_with_others() {
    let h = WINDOW.load(Relaxed);
    if h != 0 && INSTEAD_OF.load(Relaxed) != 0 {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), RELEASED, WPARAM(0), LPARAM(0)) };
    }
}

/// What happened with the Windows key in games, one line for each press. No other key is ever written down.
fn write_down(h: HWND) {
    let _ = unsafe { KillTimer(Some(h), LOOK) };
    let Some(note) = STATE.with_borrow_mut(|s| s.as_mut().and_then(|s| s.note.take())) else { return };
    let path = crate::util::data_dir().join("winkey.txt");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<&str> = old.lines().collect();
    let t = crate::util::local_now().rem_euclid(86400);
    let line = format!("{:02}:{:02}:{:02} | {note} | Start of Windows open {}", t / 3600, t / 60 % 60, t % 60, windows_start() as u8);
    let all: Vec<&str> = lines[lines.len().saturating_sub(199)..].iter().copied().chain([line.as_str()]).collect();
    let _ = std::fs::write(path, all.join("\n") + "\n");
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_HOTKEY => pressed(h, (l.0 >> 16) as u16, GetMessageTime() as u32),
            WM_TIMER if w.0 == WATCH => watch(h),
            WM_TIMER if w.0 == LOOK => write_down(h),
            RELEASED => give_front_back(h),
            SWITCH => {
                for (n, k) in [VK_LWIN, VK_RWIN].into_iter().enumerate() {
                    let _ = UnregisterHotKey(Some(h), n as i32 + 1);
                    if WANTED.load(Relaxed) {
                        let _ = RegisterHotKey(Some(h), n as i32 + 1, MOD_WIN | MOD_NOREPEAT, k.0 as u32);
                    }
                }
            }
            // It is no window for anybody to look at or to close.
            WM_CLOSE => {}
            _ => return DefWindowProcW(h, m, w, l),
        }
    }
    LRESULT(0)
}

/// Ask for the key, or give it back.
pub fn want(on: bool, post: Post<keys::Key>) {
    if WANTED.swap(on, Relaxed) == on {
        return;
    }
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), SWITCH, WPARAM(0), LPARAM(0)) };
    } else if on && !STARTED.swap(true, Relaxed) {
        crate::util::thread("winkey", move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            STATE.set(Some(State { post, up: None, note: None }));
            let Ok(hi) = GetModuleHandleW(None) else { return };
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("SmooveKey"), ..Default::default() };
            RegisterClassW(&wc);
            // Far away from every screen, and seen by nobody.
            let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("SmooveKey"), None, WS_POPUP, -32000, -32000, 1, 1, None, None, Some(hi.into()), None) else { return };
            WINDOW.store(id(h), Relaxed);
            proc(h, SWITCH, WPARAM(0), LPARAM(0));
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_same_press() {
        assert!(seen(1000, 1000) && seen(1100, 1000) && seen(1000, 1100));
        assert!(!seen(1000, 700), "an earlier one");
        assert!(!seen(1000, 0), "never any");
        assert!(seen(10, u32::MAX - 5), "the clock starts again after 49 days");
    }
}
