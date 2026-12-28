//! Clips that the Game Bar saves. It draws its message about them itself and sends no notification, so the
//! folder they go to is all there is to hear from.
use crate::util::take;
use crate::wins::cloaked;
use crate::Post;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HANDLE, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{FOLDERID_AppCaptures, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};
use windows::Win32::UI::WindowsAndMessaging::*;

/// How long a file has to rest before it counts as finished.
const REST: Duration = Duration::from_millis(300);

/// Where the Game Bar puts them, whether that is there yet or not.
pub fn folder() -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(&FOLDERID_AppCaptures, KF_FLAG_DONT_VERIFY, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}

/// Whether Smoove tells about clips itself right now, so that the message of the Game Bar would be the second one.
static OURS: AtomicBool = AtomicBool::new(false);
/// Until when the message of the Game Bar is awaited, while somebody waits.
static AWAITED: Mutex<Option<Instant>> = Mutex::new(None);
/// It comes within a second after the file.
const COMES: Duration = Duration::from_secs(4);
/// It has left long before that.
const LEAVES: Duration = Duration::from_secs(12);

pub fn ours(on: bool) {
    OURS.store(on, Relaxed);
}

/// The windows the Game Bar draws in. There is one for everything, as large as the screen: its message, what is pinned, and
/// the bar itself. Between those it is cloaked, but visible as far as Windows is concerned.
fn game_bar() -> Vec<HWND> {
    let (mut out, mut after) = (vec![], None);
    unsafe {
        while let Ok(h) = FindWindowExW(None, after, w!("ApplicationFrameWindow"), None) {
            // What is inside the frame belongs to the program. Asking for its id could take long when a program hangs.
            let mut pid = 0;
            if let Ok(inside) = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(inside, Some(&mut pid));
            }
            if pid != 0 && crate::util::process_path(pid).is_some_and(|p| p.to_ascii_lowercase().ends_with("\\gamebar.exe")) {
                out.push(h);
            }
            after = Some(h);
        }
    }
    out
}
/// Somebody wants the Game Bar itself: it has the keyboard, or its keys are pressed.
fn wanted(h: HWND) -> bool {
    let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) < 0 };
    let opens = (down(VK_LWIN) || down(VK_RWIN)) && down(VK_G) && !down(VK_MENU);
    opens || unsafe { GetForegroundWindow() == h || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 == 0 }
}

/// Keep a window out of sight for one message, from before it comes until it is gone.
fn hold(h: HWND, wanted: impl Fn(HWND) -> bool) {
    // Something of the Game Bar is on the screen already, and it stays there.
    if !cloaked(h) || wanted(h) {
        return;
    }
    let start = Instant::now();
    // The message that has come, by the time until which it was awaited. Another clip may have been saved since.
    let mut came = None;
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
        while IsWindow(Some(h)).as_bool() && start.elapsed() < LEAVES && !wanted(h) {
            let here = !cloaked(h);
            if here && IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
            let due = AWAITED.lock().ok().and_then(|t| *t);
            if here {
                came = due;
            } else if came.is_some() && came == due || due.is_none_or(|t| t <= Instant::now()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = ShowWindow(h, SW_SHOWNA);
    }
}
/// A clip is there, so the Game Bar is about to say so.
fn expect_message() {
    if !OURS.load(Relaxed) {
        return;
    }
    let Ok(mut t) = AWAITED.lock() else { return };
    if t.replace(Instant::now() + COMES).is_none() {
        crate::util::thread("clip-message", || {
            game_bar().into_iter().for_each(|h| hold(h, wanted));
            if let Ok(mut t) = AWAITED.lock() {
                *t = None;
            }
        });
    }
}
/// Give the Game Bar its window back, whatever has happened to us.
pub fn restore() {
    for h in game_bar() {
        unsafe {
            if !IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_SHOWNA);
            }
        }
    }
}

struct Changes(HANDLE);
impl Changes {
    fn of(dir: &Path) -> Option<Changes> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, what) }.ok()?;
        (!h.is_invalid()).then_some(Changes(h))
    }
    /// `None` when there is nothing left to listen to.
    fn wait(&self, longest: Option<Duration>) -> Option<()> {
        unsafe {
            match WaitForSingleObject(self.0, longest.map_or(INFINITE, |t| t.as_millis() as u32)) {
                WAIT_OBJECT_0 => FindNextChangeNotification(self.0).ok(),
                WAIT_TIMEOUT => Some(()),
                _ => None,
            }
        }
    }
}
impl Drop for Changes {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}

/// A film that is there but may still be written.
struct Coming {
    path: PathBuf,
    size: u64,
    since: Instant,
}
impl Coming {
    /// Nobody writes to it any more. Others can go on reading it meanwhile.
    fn done(&mut self) -> bool {
        let size = self.path.metadata().map_or(0, |m| m.len());
        let free = size > 0 && OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(&self.path).is_ok();
        let same = std::mem::replace(&mut self.size, size) == size;
        free && same
    }
}

/// Made just now. A copy is new here, but what is in it is older; that shows only once it is whole.
fn fresh(m: &std::fs::Metadata) -> Option<SystemTime> {
    let (made, written) = (m.created().ok()?, m.modified().ok()?);
    (written + Duration::from_secs(5) >= made).then_some(made)
}

struct Films {
    /// When the newest one known was made. A film that only got another name is no newer than that.
    newest: SystemTime,
    coming: Vec<Coming>,
}
impl Films {
    fn look(&mut self, dir: &Path) {
        let mut newest = self.newest;
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
                continue;
            }
            let Some(made) = f.metadata().ok().as_ref().and_then(fresh) else { continue };
            if made > self.newest {
                newest = newest.max(made);
                self.coming.push(Coming { path, size: 0, since: Instant::now() });
            }
        }
        self.newest = newest;
    }
    fn finished(&mut self) -> Vec<PathBuf> {
        let mut out = vec![];
        self.coming.retain_mut(|c| {
            let done = c.done();
            if done && c.path.metadata().ok().as_ref().and_then(fresh).is_some() {
                out.push(c.path.clone());
            }
            !done && c.path.exists()
        });
        out
    }
    /// When to look again: soon for a clip, now and then for a long recording.
    fn next(&self) -> Option<Duration> {
        self.coming.iter().map(|c| (c.since.elapsed() / 8).clamp(REST, Duration::from_secs(3))).min()
    }
}

/// Reports every film that is finished in this folder from now on; sleeps in between.
pub fn watch(dir: PathBuf, post: Post<PathBuf>) {
    crate::util::thread("captures", move || {
        let mut films = Films { newest: SystemTime::now(), coming: vec![] };
        loop {
            // Before the first clip the folder is not there, and the one around it tells when it comes.
            let there = dir.is_dir();
            let Some(changes) = Changes::of(if there { &dir } else { dir.parent().unwrap_or(&dir) }) else { return };
            while there == dir.is_dir() {
                films.look(&dir);
                for p in films.finished() {
                    expect_message();
                    post(p);
                }
                if changes.wait(films.next()).is_none() {
                    // The folder went away. Not again at once, should the one around it fail as well.
                    std::thread::sleep(Duration::from_secs(2));
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc::channel;
    #[test]
    fn a_window_is_kept_away_for_one_message() {
        use std::sync::Arc;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
        // A window like that of the Game Bar: visible and cloaked, and far from any screen.
        let make = || unsafe {
            let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            CreateWindowExW(style, w!("STATIC"), None, WS_POPUP, -32000, -32000, 40, 40, None, None, None, None).unwrap()
        };
        let cloak = |h: HWND, on: bool| {
            let v = windows::core::BOOL::from(on);
            unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, &v as *const _ as _, 4).unwrap() }
        };
        let seen = |h: HWND| unsafe { IsWindowVisible(h).as_bool() };
        // The messages of the window have to be answered while another thread hides and shows it.
        let pump = |ms: u64| unsafe {
            let until = Instant::now() + Duration::from_millis(ms);
            let mut m = MSG::default();
            while Instant::now() < until {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let asked = Arc::new(AtomicBool::new(false));
        let begin = |h: HWND, wait: Duration| {
            *AWAITED.lock().unwrap() = Some(Instant::now() + wait);
            let (raw, asked) = (h.0 as isize, asked.clone());
            std::thread::spawn(move || hold(HWND(raw as _), move |_| asked.load(Relaxed)))
        };
        let h = make();
        let show = |h: HWND| unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        };
        cloak(h, true);
        show(h);
        assert!(seen(h));

        // The message comes and goes, and nobody sees it, even if it is shown again meanwhile.
        let t = begin(h, Duration::from_secs(4));
        pump(150);
        assert!(!seen(h));
        cloak(h, false);
        pump(100);
        show(h);
        pump(100);
        assert!(!seen(h));
        cloak(h, true);
        pump(200);
        assert!(seen(h) && t.is_finished());

        // No message comes.
        let t = begin(h, Duration::from_millis(300));
        pump(100);
        assert!(!seen(h));
        pump(500);
        assert!(seen(h) && t.is_finished());

        // Somebody opens the Game Bar meanwhile.
        let t = begin(h, Duration::from_secs(4));
        pump(100);
        asked.store(true, Relaxed);
        cloak(h, false);
        pump(150);
        assert!(seen(h) && t.is_finished());
        asked.store(false, Relaxed);

        // It is open already.
        let t = begin(h, Duration::from_secs(4));
        pump(150);
        assert!(seen(h) && t.is_finished());
        unsafe { DestroyWindow(h).unwrap() };
        *AWAITED.lock().unwrap() = None;
    }
    #[test]
    fn the_game_bar_is_found_at_once() {
        // Another program may be slow to answer, and this is part of leaving.
        let t = Instant::now();
        let n = game_bar().len();
        assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
        println!("{n} in {:?}", t.elapsed());
    }
    #[test]
    fn a_film_is_told_once_and_only_when_it_is_finished() {
        let around = std::env::temp_dir().join(format!("smoove-captures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&around);
        std::fs::create_dir_all(&around).unwrap();
        let old = around.join("old.mp4");
        std::fs::write(&old, b"old").unwrap();
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(900)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let dir = around.join("Captures");
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        watch(dir.clone(), std::sync::Arc::new(move |p| drop(tx.lock().unwrap().send(p))));
        std::thread::sleep(Duration::from_millis(200));
        let (soon, never) = (Duration::from_secs(5), Duration::from_millis(900));

        // The folder comes with the first one.
        std::fs::create_dir(&dir).unwrap();
        let first = dir.join("Game 2026-12-28 02-09-24.mp4");
        std::fs::write(&first, b"film").unwrap();
        assert_eq!(rx.recv_timeout(soon).unwrap(), first);

        // Another name, a picture and an old film are nothing new.
        std::fs::rename(&first, dir.join("best.mp4")).unwrap();
        std::fs::write(dir.join("shot.png"), b"png").unwrap();
        std::fs::copy(&old, dir.join("copied.mp4")).unwrap();
        assert!(rx.recv_timeout(never).is_err());

        // A long recording counts when it ends.
        let long = dir.join("long.mp4");
        let mut f = std::fs::File::create(&long).unwrap();
        f.write_all(b"beginning").unwrap();
        assert!(rx.recv_timeout(never).is_err());
        f.write_all(b"end").unwrap();
        drop(f);
        assert_eq!(rx.recv_timeout(soon).unwrap(), long);
        assert!(rx.recv_timeout(never).is_err());
        let _ = std::fs::remove_dir_all(&around);
    }
}
