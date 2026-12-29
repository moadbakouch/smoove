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
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, WaitForSingleObject, INFINITE, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{FOLDERID_AppCaptures, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};
use windows::Win32::UI::WindowsAndMessaging::*;

/// How long a file has to rest before it counts as finished.
const REST: Duration = Duration::from_millis(120);

/// Where the Game Bar puts them, whether that is there yet or not.
pub fn folder() -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(&FOLDERID_AppCaptures, KF_FLAG_DONT_VERIFY, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}

/// Whether Smoove tells about clips itself right now, so that the message of the Game Bar would be the second one.
static OURS: AtomicBool = AtomicBool::new(false);
/// Until when the message of the Game Bar is awaited, while somebody waits.
static AWAITED: Mutex<Option<Instant>> = Mutex::new(None);
/// When the window of the Game Bar last came up. That and the file can come in any order.
static APPEARED: Mutex<Option<Instant>> = Mutex::new(None);
/// Whether a film is being recorded. Then what the Game Bar shows is how long that has been going, and it has to stay.
static RECORDING: AtomicBool = AtomicBool::new(false);
/// A clip is written as fast as the disk takes it, whatever its length; a recording no faster than it plays, in bytes a second.
const PLAYS: u64 = 10_000_000;
/// The message and the file belong together when they are no further apart than this.
const COMES: Duration = Duration::from_secs(4);
/// It has left long before that.
const LEAVES: Duration = Duration::from_secs(12);

pub fn ours(on: bool) {
    OURS.store(on, Relaxed);
}

/// The windows the Game Bar draws in. There is one for everything, as large as the screen: its message, what is pinned, and
/// the bar itself. Between those it is cloaked, but visible as far as Windows is concerned.
fn game_bar() -> Vec<HWND> {
    #[cfg(test)]
    if let Some(h) = tests::stand_in() {
        return vec![h];
    }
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
/// Somebody uses the Game Bar itself.
fn used(h: HWND) -> bool {
    unsafe { GetForegroundWindow() == h || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 == 0 }
}
/// Its keys, Win + G. Those of a clip are the same with Alt, and whoever lets go of that first has not opened anything: G has to
/// be pressed anew. Takes the state of Win, Alt and G each time.
#[derive(Default)]
struct Opens {
    let_go: bool,
}
impl Opens {
    fn see(&mut self, win: bool, alt: bool, g: bool) -> bool {
        self.let_go |= !g;
        self.let_go && win && g && !alt
    }
    fn now(&mut self) -> bool {
        let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) < 0 };
        self.see(down(VK_LWIN) || down(VK_RWIN), down(VK_MENU), down(VK_G))
    }
}

/// Keep a window out of sight for one message, from before it comes until it is gone.
fn hold(h: HWND, mut wanted: impl FnMut(HWND) -> bool) {
    // What the Game Bar has been showing for longer is something else, and it stays there.
    let just = APPEARED.lock().is_ok_and(|t| t.is_some_and(|t| t.elapsed() < COMES));
    if !cloaked(h) && !just || wanted(h) {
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
            if RECORDING.load(Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = ShowWindow(h, SW_SHOWNA);
    }
}
/// A window has come up. Called from the thread that hears of it first, so nothing here may take long.
pub fn appeared(h: HWND) {
    if !game_bar().contains(&h) {
        return;
    }
    if let Ok(mut t) = APPEARED.lock() {
        *t = Some(Instant::now());
    }
    let due = AWAITED.lock().is_ok_and(|t| t.is_some_and(|t| Instant::now() < t));
    if due && !RECORDING.load(Relaxed) && !used(h) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}
/// A film has begun, so the Game Bar says so any moment now, or has just done it.
fn expect_message() {
    if !OURS.load(Relaxed) {
        return;
    }
    let Ok(mut t) = AWAITED.lock() else { return };
    if t.replace(Instant::now() + COMES).is_none() {
        crate::util::thread("clip-message", || {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            }
            let mut keys = Opens::default();
            game_bar().into_iter().for_each(|h| hold(h, |h| keys.now() || used(h)));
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
    /// How large it was at the last full second, to see how fast it grows.
    before: (Instant, u64),
    recording: bool,
}
impl Coming {
    /// Nobody writes to it any more. Others can go on reading it meanwhile.
    fn done(&mut self) -> bool {
        let size = self.path.metadata().map_or(0, |m| m.len());
        let free = size > 0 && OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(&self.path).is_ok();
        let same = std::mem::replace(&mut self.size, size) == size;
        let (at, was) = self.before;
        if at.elapsed() >= Duration::from_secs(1) {
            self.recording = !free && (size.saturating_sub(was) as f64) < PLAYS as f64 * at.elapsed().as_secs_f64();
            self.before = (Instant::now(), size);
        }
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
    /// Whether there are new ones.
    fn look(&mut self, dir: &Path) -> bool {
        let known = self.coming.len();
        let mut newest = self.newest;
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
                continue;
            }
            let Some(made) = f.metadata().ok().as_ref().and_then(fresh) else { continue };
            if made > self.newest {
                newest = newest.max(made);
                self.coming.push(Coming { path, size: 0, since: Instant::now(), before: (Instant::now(), 0), recording: false });
            }
        }
        self.newest = newest;
        self.coming.len() > known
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
        self.coming.iter().map(|c| (c.since.elapsed() / 25).clamp(REST, Duration::from_secs(3))).min()
    }
}

#[cfg(test)]
static WATCH_READY: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
static WATCH_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Reports every film that is finished in this folder from now on; sleeps in between.
pub fn watch(dir: PathBuf, post: Post<PathBuf>) {
    #[cfg(test)]
    let watch_gen = WATCH_GEN.fetch_add(1, Relaxed) + 1;
    crate::util::thread("captures", move || {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        }
        let mut films = Films { newest: SystemTime::now(), coming: vec![] };
        loop {
            #[cfg(test)]
            if WATCH_GEN.load(Relaxed) != watch_gen {
                return;
            }
            // Before the first clip the folder is not there, and the one around it tells when it comes.
            let there = dir.is_dir();
            let Some(changes) = Changes::of(if there { &dir } else { dir.parent().unwrap_or(&dir) }) else { return };
            #[cfg(test)]
            WATCH_READY.store(true, Relaxed);
            while there == dir.is_dir() {
                #[cfg(test)]
                if WATCH_GEN.load(Relaxed) != watch_gen {
                    return;
                }
                if films.look(&dir) {
                    expect_message();
                }
                films.finished().into_iter().for_each(|p| post(p));
                RECORDING.store(films.coming.iter().any(|c| c.recording), Relaxed);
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
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    tests::ONE_BY_ONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::AtomicIsize;
    use std::sync::mpsc::channel;
    use std::sync::Arc;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};

    static STAND_IN: AtomicIsize = AtomicIsize::new(0);
    pub fn stand_in() -> Option<HWND> {
        Some(STAND_IN.load(Relaxed)).filter(|h| *h != 0).map(|h| HWND(h as _))
    }
    /// They share what is known about the message.
    pub(super) static ONE_BY_ONE: Mutex<()> = Mutex::new(());

    /// A window like that of the Game Bar: visible and cloaked, and far from any screen.
    fn make() -> HWND {
        unsafe {
            let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let h = CreateWindowExW(style, w!("STATIC"), None, WS_POPUP, -32000, -32000, 40, 40, None, None, None, None).unwrap();
            cloak(h, true);
            let _ = ShowWindow(h, SW_SHOWNA);
            h
        }
    }
    fn cloak(h: HWND, on: bool) {
        let v = windows::core::BOOL::from(on);
        unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, &v as *const _ as _, 4).unwrap() }
    }
    fn seen(h: HWND) -> bool {
        unsafe { IsWindowVisible(h).as_bool() }
    }
    /// Answer the messages of the window for a while. How much of that time somebody could have seen it.
    fn pump(h: HWND, ms: u64) -> u32 {
        let until = Instant::now() + Duration::from_millis(ms);
        let (mut m, mut out) = (MSG::default(), 0);
        while Instant::now() < until {
            unsafe {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            out += (seen(h) && !cloaked(h)) as u32;
            std::thread::sleep(Duration::from_millis(2));
        }
        out
    }
    #[test]
    fn the_message_of_a_clip_is_never_seen_whatever_its_size() {
        let _one = ONE_BY_ONE.lock();
        *APPEARED.lock().unwrap() = None;
        *AWAITED.lock().unwrap() = None;
        RECORDING.store(false, Relaxed);
        let dir = std::env::temp_dir().join(format!("smoove-clip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = make();
        STAND_IN.store(h.0 as isize, Relaxed);
        ours(true);
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        WATCH_READY.store(false, Relaxed);
        watch(dir.clone(), Arc::new(move |p| drop(tx.lock().unwrap().send(p))));
        let start_wait = Instant::now();
        while !WATCH_READY.load(Relaxed) && start_wait.elapsed() < Duration::from_secs(3) {
            pump(h, 10);
        }
        pump(h, 50);
        let comes = || {
            cloak(h, false);
            appeared(h);
        };
        const MB: u64 = 1 << 20;
        // Megabytes, how long they take to write, and when the message comes after the beginning, in milliseconds.
        for (n, (size, takes, at)) in [
            (300, 1200, 800), // as it was measured
            (20, 0, 800),     // two seconds of a game
            (20, 0, 20),
            (1, 0, 0),
            (20, 100, -300), // the message is first
            (300, 1200, 100),
            (6000, 2500, 800), // ten minutes, or a slow disk
        ]
        .into_iter()
        .enumerate()
        {
            let path = dir.join(format!("Game {n}.mp4"));
            if at < 0 {
                comes();
                pump(h, -at as u64);
            }
            let f = std::fs::File::create(&path).unwrap();
            let (begin, mut came, mut out, mut slow) = (Instant::now(), at < 0, 0, 0);
            let (mut seen_at_comes, mut awaited_at_comes, mut rec_at_comes) = (false, false, false);
            let mut f = Some(f);
            while begin.elapsed() < Duration::from_millis(takes.max(900) + 500) {
                let t = begin.elapsed().as_millis() as u64;
                if let Some(file) = &f {
                    // The size alone counts, so there is no need to fill the disk.
                    file.set_len((size * MB * t.min(takes)).checked_div(takes).unwrap_or(size * MB)).unwrap();
                    if t >= takes {
                        f = None;
                    }
                }
                if !came && t >= at as u64 {
                    came = true;
                    seen_at_comes = seen(h);
                    awaited_at_comes = AWAITED.lock().is_ok_and(|g| g.is_some());
                    rec_at_comes = RECORDING.load(Relaxed);
                    comes();
                }
                let v = pump(h, 10);
                // Before there is a file nobody can know, so when both come at once it may take a frame.
                if at <= 0 && t < 100 {
                    slow += v;
                } else {
                    out += v;
                }
            }
            assert_eq!(
                out,
                0,
                "seen with {size} MB in {takes} ms, message at {at} ms (at_comes: seen={seen_at_comes} awaited={awaited_at_comes} rec={rec_at_comes}; end: rec={} used={})",
                RECORDING.load(Relaxed),
                used(h)
            );
            assert!(slow < if at < 0 { 25 } else { 9 }, "{slow}");
            assert!(rx.try_recv().is_ok_and(|p| p == path), "{path:?}");
            cloak(h, true);
            let restore_wait = Instant::now();
            while !seen(h) && restore_wait.elapsed() < Duration::from_millis(300) {
                pump(h, 15);
            }
            assert!(seen(h), "the Game Bar has its window back after {size} MB");
            // The next one is another matter.
            pump(h, 60);
            *APPEARED.lock().unwrap() = None;
        }

        // A recording: the clock of the Game Bar comes with it, and stays.
        let f = std::fs::File::create(dir.join("long.mp4")).unwrap();
        pump(h, 300);
        comes();
        for i in 1..20 {
            f.set_len(i * MB / 10).unwrap();
            pump(h, 100);
        }
        assert!(pump(h, 200) > 10, "the clock is there");
        drop(f);
        assert!(pump(h, 600) > 10, "and nobody takes it away at the end");
        cloak(h, true);
        ours(false);
        STAND_IN.store(0, Relaxed);
        WATCH_GEN.fetch_add(1, Relaxed);
        RECORDING.store(false, Relaxed);
        *AWAITED.lock().unwrap() = None;
        pump(h, 100);
        unsafe { DestroyWindow(h).unwrap() };
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_window_is_kept_away_for_one_message() {
        let _one = ONE_BY_ONE.lock();
        *APPEARED.lock().unwrap() = None;
        RECORDING.store(false, Relaxed);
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
        assert!(seen(h));

        // The message comes and goes, and nobody sees it, even if it is shown again meanwhile.
        let t = begin(h, Duration::from_secs(4));
        pump(h, 150);
        assert!(!seen(h));
        cloak(h, false);
        pump(h, 100);
        show(h);
        pump(h, 100);
        assert!(!seen(h));
        cloak(h, true);
        pump(h, 200);
        assert!(seen(h) && t.is_finished());

        // No message comes.
        let t = begin(h, Duration::from_millis(300));
        pump(h, 100);
        assert!(!seen(h));
        pump(h, 500);
        assert!(seen(h) && t.is_finished());

        // Somebody opens the Game Bar meanwhile.
        let t = begin(h, Duration::from_secs(4));
        pump(h, 100);
        asked.store(true, Relaxed);
        cloak(h, false);
        pump(h, 150);
        assert!(seen(h) && t.is_finished());
        asked.store(false, Relaxed);

        // It is open already.
        let t = begin(h, Duration::from_secs(4));
        pump(h, 150);
        assert!(seen(h) && t.is_finished());
        unsafe { DestroyWindow(h).unwrap() };
        *AWAITED.lock().unwrap() = None;
    }
    #[test]
    fn the_keys_of_a_clip_do_not_open_the_game_bar() {
        let mut o = Opens::default();
        // Win + Alt + G, and Alt is let go first.
        assert!(![(true, true, true), (true, false, true), (true, false, true), (true, false, false)].iter().any(|&(w, a, g)| o.see(w, a, g)));
        // Win + G.
        assert!(o.see(true, false, true));
        // Another clip right after the first one.
        let mut o = Opens::default();
        assert!(![(false, false, false), (true, true, false), (true, true, true)].iter().any(|&(w, a, g)| o.see(w, a, g)));
    }
    #[test]
    fn the_game_bar_is_found_at_once() {
        let _one = ONE_BY_ONE.lock();
        // Another program may be slow to answer, and this is part of leaving.
        let t = Instant::now();
        let n = game_bar().len();
        assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
        println!("{n} in {:?}", t.elapsed());
    }
    #[test]
    fn a_film_is_told_once_and_only_when_it_is_finished() {
        let _one = ONE_BY_ONE.lock();
        let around = std::env::temp_dir().join(format!("smoove-captures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&around);
        std::fs::create_dir_all(&around).unwrap();
        let old = around.join("old.mp4");
        std::fs::write(&old, b"old").unwrap();
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(900)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let dir = around.join("Captures");
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        watch(dir.clone(), Arc::new(move |p| drop(tx.lock().unwrap().send(p))));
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
        WATCH_GEN.fetch_add(1, Relaxed);
        RECORDING.store(false, Relaxed);
        let _ = std::fs::remove_dir_all(&around);
    }
}
