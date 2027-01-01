//! Films behind the icons of the desktop.
//!
//! They are played by a second process of Smoove with libmpv in it. What a broken film does there stays there, and when
//! it ends, so does all the memory it took. It is told what to show in lines on its input, and answers on its output.
use crate::child::Leash;
use crate::util::{data_dir, sha256, thread};
use crate::Post;
use serde::{Deserialize, Serialize};
use smooth_core::live::{settings, Show};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::MapWindowPoints;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[cfg(not(has_player))]
use sevenz_rust2 as _;
#[cfg(has_player)]
const PACKED: &[u8] = include_bytes!(env!("SMOOVE_PLAYER_7Z"));
/// Of `libmpv-2.dll` in that file, which comes from the builds mpv.io names.
const SUM: &str = "0cdea144d82472c0fa7b74e6184d30cbea123d2bcad9f4f8dec9bded4fccb62a";
const DLL: &str = "libmpv-2.dll";

/// What Smoove says to the player.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Ask {
    Scene(Vec<Show>),
    /// Seconds from where it is.
    Step(String, f64),
    /// From 0 to 1.
    To(String, f64),
    /// Say where the films are, several times a second.
    Watch(bool),
}
/// What the player says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum News {
    At {
        key: String,
        pos: f64,
        len: f64,
    },
    /// It is over, and does not begin again by itself.
    Over(String),
    /// This file cannot be played.
    Bad {
        key: String,
        path: String,
    },
    /// There is no player, or no desktop to show it on.
    Cannot(String),
    /// The process has ended without being told to.
    Gone,
}

/// The library, unpacked when it is needed for the first time, and checked every time.
fn library() -> std::result::Result<PathBuf, String> {
    let file = data_dir().join("tools").join("player").join(DLL);
    let good = |p: &Path| std::fs::read(p).is_ok_and(|b| sha256(&b) == SUM);
    if good(&file) {
        return Ok(file);
    }
    #[cfg(has_player)]
    {
        let say = |e: &dyn std::fmt::Display| format!("player: {e}");
        let mut pack = sevenz_rust2::ArchiveReader::new(std::io::Cursor::new(PACKED), sevenz_rust2::Password::empty()).map_err(|e| say(&e))?;
        let dll = pack.read_file(DLL).map_err(|e| say(&e))?;
        if sha256(&dll) != SUM {
            return Err("player: wrong sum".into());
        }
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| say(&e))?;
        // Left behind by a process that was ended while it wrote.
        for f in std::fs::read_dir(file.parent().unwrap()).into_iter().flatten().flatten() {
            let old = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 3600);
            if old && f.path().extension().is_some_and(|e| e == "part") {
                let _ = std::fs::remove_file(f.path());
            }
        }
        // Two processes can get here together: each writes a file of its own.
        let part = file.with_extension(format!("{}.part", std::process::id()));
        let put = std::fs::write(&part, &dll).and_then(|_| std::fs::rename(&part, &file));
        if put.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        if put.is_ok() || good(&file) {
            return Ok(file);
        }
        Err(say(&put.unwrap_err()))
    }
    #[cfg(not(has_player))]
    Err("This build has no player".into())
}
/// Can films be played at all?
pub fn has_player() -> bool {
    cfg!(has_player) || data_dir().join("tools").join("player").join(DLL).is_file()
}

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    about: u64,
    data: *mut c_void,
}
#[repr(C)]
struct Property {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}
const END_FILE: c_int = 7;
const RESTARTED: c_int = 21;
const CHANGED: c_int = 22;
const FLAG: c_int = 3;
const DOUBLE: c_int = 5;
/// The reason of `END_FILE` when a file cannot be played.
const ERROR: c_int = 4;

type Ctx = *mut c_void;
#[derive(Clone, Copy)]
struct Mpv {
    create: unsafe extern "C" fn() -> Ctx,
    initialize: unsafe extern "C" fn(Ctx) -> c_int,
    destroy: unsafe extern "C" fn(Ctx),
    option: unsafe extern "C" fn(Ctx, *const c_char, *const c_char) -> c_int,
    property: unsafe extern "C" fn(Ctx, *const c_char, *const c_char) -> c_int,
    get: unsafe extern "C" fn(Ctx, *const c_char, c_int, *mut c_void) -> c_int,
    observe: unsafe extern "C" fn(Ctx, u64, *const c_char, c_int) -> c_int,
    command: unsafe extern "C" fn(Ctx, *const *const c_char) -> c_int,
    wait: unsafe extern "C" fn(Ctx, f64) -> *mut Event,
    wakeup: unsafe extern "C" fn(Ctx, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
}
impl Mpv {
    // The types are those of the fields above.
    #[allow(clippy::missing_transmute_annotations)]
    fn load() -> std::result::Result<Mpv, String> {
        let file = library()?;
        unsafe {
            // Nothing next to it or in the working folder is loaded along.
            let h = LoadLibraryExW(&HSTRING::from(file.as_path()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.message())?;
            macro_rules! get {
                ($n:literal) => {
                    std::mem::transmute(GetProcAddress(h, s!($n)).ok_or_else(|| format!("player: no {}", $n))?)
                };
            }
            Ok(Mpv {
                create: get!("mpv_create"),
                initialize: get!("mpv_initialize"),
                destroy: get!("mpv_terminate_destroy"),
                option: get!("mpv_set_option_string"),
                property: get!("mpv_set_property_string"),
                get: get!("mpv_get_property"),
                observe: get!("mpv_observe_property"),
                command: get!("mpv_command"),
                wait: get!("mpv_wait_event"),
                wakeup: get!("mpv_set_wakeup_callback"),
            })
        }
    }
    fn set(&self, c: Ctx, name: &str, value: &str) -> bool {
        let (Ok(n), Ok(v)) = (CString::new(name), CString::new(value)) else { return false };
        unsafe { (self.property)(c, n.as_ptr(), v.as_ptr()) >= 0 }
    }
    fn number(&self, c: Ctx, name: &CStr) -> Option<f64> {
        let mut v = 0f64;
        (unsafe { (self.get)(c, name.as_ptr(), DOUBLE, &mut v as *mut f64 as _) } >= 0 && v.is_finite()).then_some(v)
    }
    fn run(&self, c: Ctx, words: &[&str]) -> bool {
        let Ok(w) = words.iter().map(|w| CString::new(*w)).collect::<std::result::Result<Vec<_>, _>>() else { return false };
        let p: Vec<*const c_char> = w.iter().map(|w| w.as_ptr()).chain([std::ptr::null()]).collect();
        unsafe { (self.command)(c, p.as_ptr()) >= 0 }
    }
    /// A player that reads nothing but the file it is given: no settings, scripts, playlists, subtitles or keys.
    fn make(&self, more: &[(&str, &str)]) -> Option<Ctx> {
        unsafe {
            let c = (self.create)();
            if c.is_null() {
                return None;
            }
            let all = [
                ("config", "no"),
                ("terminal", "no"),
                ("load-scripts", "no"),
                ("load-stats-overlay", "no"),
                ("load-console", "no"),
                ("load-auto-profiles", "no"),
                ("load-select", "no"),
                ("load-positioning", "no"),
                ("load-commands", "no"),
                ("load-context-menu", "no"),
                ("osc", "no"),
                ("osd-level", "0"),
                ("ytdl", "no"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("input-cursor", "no"),
                // It is no music: nothing of it belongs in the media keys or the pill.
                ("media-controls", "no"),
                ("stop-screensaver", "no"),
                ("access-references", "no"),
                // A file can hold the description of a broadcast: nothing is ever fetched or listened to.
                ("demuxer-lavf-o", "protocol_whitelist=file"),
                ("autoload-files", "no"),
                ("sid", "no"),
                ("save-position-on-quit", "no"),
                ("resume-playback", "no"),
                ("cache", "no"),
                ("demuxer-max-bytes", "24MiB"),
                ("demuxer-max-back-bytes", "0"),
                ("profile", "fast"),
                ("hwdec", "auto-safe"),
            ];
            for (n, v) in all.iter().chain(more) {
                let (Ok(n), Ok(v)) = (CString::new(*n), CString::new(*v)) else { continue };
                // Other builds have other names: what is unknown is not needed.
                let _ = (self.option)(c, n.as_ptr(), v.as_ptr());
            }
            if (self.initialize)(c) < 0 {
                (self.destroy)(c);
                return None;
            }
            Some(c)
        }
    }
}

/// A picture of a film into `00000001.jpg` in a folder, by a process that may take its time but not forever.
/// False when it is worth trying again soon.
pub fn take_picture(film: &str, dir: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let (Some(leash), true) = (Leash::new(), has_player()) else { return false };
    // The first time the library has to be unpacked, which can take all the time there is.
    let ready = data_dir().join("tools").join("player").join(DLL).is_file();
    let mut c = Command::new(exe);
    c.arg("--film-pictures").arg(film).arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
    let Ok(mut p) = c.spawn() else { return false };
    leash.attach(&p);
    let since = Instant::now();
    while matches!(p.try_wait(), Ok(None)) {
        if since.elapsed() > Duration::from_secs(15) {
            leash.cut();
            let _ = p.kill();
            let _ = p.wait();
            return ready;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    true
}
/// One picture of each film, as `00000001.jpg` in a folder of its own. `args`: film, folder, film, folder…
pub fn run_pictures(args: &[String]) {
    let Ok(mpv) = Mpv::load() else { return };
    let all = args.as_chunks::<2>().0.iter();
    // Some short ones show nothing but at their beginning.
    for (p, start) in all.flat_map(|p| [(p, "10%"), (p, "none")]) {
        if start == "none" && Path::new(&p[1]).join("00000001.jpg").is_file() {
            continue;
        }
        let more = [
            ("vo", "image"),
            ("vo-image-format", "jpg"),
            ("vo-image-outdir", p[1].as_str()),
            ("frames", "1"),
            ("start", start),
            ("ao", "null"),
            ("aid", "no"),
            ("hwdec", "no"),
            ("vf", "scale=640:-2"),
        ];
        let Some(c) = mpv.make(&more) else { continue };
        if mpv.run(c, &["loadfile", &p[0]]) {
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(8) {
                if unsafe { (*(mpv.wait)(c, 0.5)).id } == END_FILE {
                    break;
                }
            }
        }
        unsafe { (mpv.destroy)(c) };
    }
}

const LINE: u32 = WM_APP + 1;
const EVENTS: u32 = WM_APP + 2;
const LOST: u32 = WM_APP + 3;
const WATCH: usize = 1;
const SEARCH: usize = 2;
const SETTLED: usize = 77;
/// The window that hears everything.
static EAR: AtomicIsize = AtomicIsize::new(0);
static WAITING: AtomicBool = AtomicBool::new(false);
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn ear() -> HWND {
    HWND(EAR.load(SeqCst) as _)
}
unsafe extern "C" fn woken(_: *mut c_void) {
    if !WAITING.swap(true, SeqCst) {
        let _ = PostMessageW(Some(ear()), EVENTS, WPARAM(0), LPARAM(0));
    }
}
fn say(n: &News) {
    let mut o = std::io::stdout().lock();
    if let Ok(s) = serde_json::to_string(n) {
        let _ = writeln!(o, "{s}").and_then(|_| o.flush());
    }
}

struct Player {
    show: Show,
    win: HWND,
    ctx: Ctx,
    /// Nothing but black until then, so the picture of Windows is left to be seen.
    seen: bool,
    over: bool,
}
struct Stage {
    mpv: Mpv,
    shows: Vec<Show>,
    players: Vec<Player>,
    /// The window of the desktop, and the one in it that films go behind.
    desk: Option<(isize, isize)>,
    searched: u32,
    /// Where the films were that are not shown now: place, file and seconds.
    left: Vec<(String, String, f64)>,
}
thread_local! {
    static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
}

/// Where the picture of the desktop is: Windows makes a place between it and the icons when it is asked to.
fn desktop() -> Option<(HWND, HWND)> {
    unsafe {
        // Tests have a desktop of their own, so that they can take it away.
        let name = std::env::var_os("SMOOVE_TEST_DESKTOP").map_or(HSTRING::from("Progman"), |n| HSTRING::from(n.as_os_str()));
        let p = FindWindowW(&name, None).ok()?;
        let icons = |h: HWND| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).ok();
        let inside = |h: HWND| FindWindowExW(Some(h), None, w!("WorkerW"), None).is_ok();
        if !(icons(p).is_some() && inside(p)) {
            SendMessageTimeoutW(p, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_ABORTIFHUNG, 1000, None);
        }
        // Since Windows 11 24H2 all of it is in one window.
        if let Some(v) = icons(p).filter(|_| inside(p)) {
            return Some((p, v));
        }
        // Before, the icons are in one window and the picture is in the next.
        let mut at: Option<HWND> = None;
        while let Ok(w) = FindWindowExW(None, at, w!("WorkerW"), None) {
            if icons(w).is_some() {
                return FindWindowExW(None, Some(w), w!("WorkerW"), None).ok().map(|b| (b, HWND_TOP));
            }
            at = Some(w);
        }
        None
    }
}

impl Player {
    fn open(mpv: &Mpv, show: &Show, desk: (HWND, HWND), from: Option<f64>) -> Option<Player> {
        unsafe {
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY;
            let win = CreateWindowExW(style, w!("SmooveFilm"), None, WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 1, 1, Some(desk.0), None, None, None).ok()?;
            let _ = SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA);
            let mut p = Player { show: show.clone(), win, ctx: std::ptr::null_mut(), seen: false, over: false };
            p.place(desk);
            let wid = (win.0 as isize).to_string();
            let more = [("wid", wid.as_str()), ("vo", "gpu-next"), ("audio-client-name", "Smoove"), ("keep-open", "yes"), ("image-display-duration", "inf"), ("force-window", "no")];
            let Some(c) = mpv.make(&more) else {
                let _ = DestroyWindow(win);
                return None;
            };
            p.ctx = c;
            (mpv.wakeup)(c, Some(woken), std::ptr::null_mut());
            (mpv.observe)(c, 1, c"eof-reached".as_ptr(), FLAG);
            for (n, v) in settings(&show.film) {
                mpv.set(c, n, &v);
            }
            mpv.set(c, "pause", if show.paused { "yes" } else { "no" });
            // Only for this file, and only the first time it is played.
            mpv.run(c, &["loadfile", &show.film.path, "replace", "-1", &format!("start={:.2}", from.unwrap_or(0.0))]);
            Some(p)
        }
    }
    fn place(&self, desk: (HWND, HWND)) {
        unsafe {
            let mut at = [POINT { x: self.show.x, y: self.show.y }];
            MapWindowPoints(None, Some(desk.0), &mut at);
            let show = if self.seen { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) };
            let _ = SetWindowPos(self.win, Some(desk.1), at[0].x, at[0].y, self.show.w, self.show.h, SWP_NOACTIVATE | show);
        }
    }
    fn change(&mut self, mpv: &Mpv, to: &Show, desk: (HWND, HWND)) {
        let was = std::mem::replace(&mut self.show, to.clone());
        // The icons can have got a new window in the meantime, which is above all others then.
        self.place(desk);
        let old = settings(&was.film);
        for (n, v) in settings(&to.film).into_iter().filter(|x| !old.contains(x)) {
            mpv.set(self.ctx, n, &v);
        }
        let again = self.over && to.film.again;
        if was.film.path != to.film.path || again {
            self.over = false;
            mpv.run(self.ctx, &["loadfile", &to.film.path, "replace"]);
        }
        // At its end the player has paused it.
        if was.paused != to.paused || was.film.path != to.film.path || again {
            mpv.set(self.ctx, "pause", if to.paused { "yes" } else { "no" });
        }
    }
    fn close(self, mpv: &Mpv) {
        unsafe {
            (mpv.wakeup)(self.ctx, None, std::ptr::null_mut());
            (mpv.destroy)(self.ctx);
            let _ = DestroyWindow(self.win);
        }
    }
}

impl Stage {
    /// Make what is there into what it should be.
    fn agree(&mut self) {
        let Some(desk) = self.desk.map(|d| (HWND(d.0 as _), HWND(d.1 as _))) else { return };
        let shows = self.shows.clone();
        let (stay, go): (Vec<_>, Vec<_>) = std::mem::take(&mut self.players).into_iter().partition(|p| shows.iter().any(|s| s.key == p.show.key));
        self.players = stay;
        for s in &shows {
            match self.players.iter_mut().find(|p| p.show.key == s.key) {
                Some(p) if p.show == *s => p.place(desk),
                Some(p) => p.change(&self.mpv, s, desk),
                None => match Player::open(&self.mpv, s, desk, self.was(s)) {
                    Some(p) => self.players.push(p),
                    None => say(&News::Cannot("player".into())),
                },
            }
        }
        // Last, so that the picture of Windows does not flash in between.
        go.into_iter().for_each(|p| self.part(p));
    }
    /// Close one, and remember where it was.
    fn part(&mut self, p: Player) {
        let at = self.mpv.number(p.ctx, c"time-pos");
        // One that has not begun yet knows nothing better than what was remembered.
        self.left.retain(|l| l.0 != p.show.key || at.is_none() && l.1 == p.show.film.path);
        self.left.extend(at.map(|at| (p.show.key.clone(), p.show.film.path.clone(), at)));
        p.close(&self.mpv);
    }
    fn was(&self, s: &Show) -> Option<f64> {
        self.left.iter().find(|l| l.0 == s.key && l.1 == s.film.path).map(|l| l.2)
    }
    /// Explorer has ended and taken its windows along: wait for the next one, and go on where the films were.
    fn again(&mut self) {
        std::mem::take(&mut self.players).into_iter().for_each(|p| self.part(p));
        self.desk = None;
        self.searched += 1;
        let Some(d) = desktop() else {
            unsafe { SetTimer(Some(ear()), SEARCH, if self.searched < 120 { 500 } else { 5000 }, None) };
            return;
        };
        self.searched = 0;
        unsafe { _ = KillTimer(Some(ear()), SEARCH) };
        self.desk = Some((d.0 .0 as isize, d.1 .0 as isize));
        for s in self.shows.clone() {
            self.players.extend(Player::open(&self.mpv, &s, d, self.was(&s)));
        }
    }
    fn there(&self) -> bool {
        self.desk.is_some_and(|d| unsafe { IsWindow(Some(HWND(d.0 as _))).as_bool() && (d.1 == 0 || IsWindow(Some(HWND(d.1 as _))).as_bool()) })
    }
    fn hear(&mut self, a: Ask) {
        let find = |key: &str| self.players.iter().find(|p| p.show.key == key).map(|p| p.ctx);
        match a {
            Ask::Scene(v) => {
                self.shows = v;
                if self.there() {
                    self.agree();
                } else {
                    self.again();
                }
            }
            Ask::Step(k, by) => {
                if let Some(c) = find(&k) {
                    self.mpv.run(c, &["seek", &by.to_string(), "relative+exact"]);
                    self.go_on(&k);
                }
            }
            Ask::To(k, at) => {
                if let Some(c) = find(&k) {
                    self.mpv.run(c, &["seek", &(at.clamp(0.0, 1.0) * 100.0).to_string(), "absolute-percent+exact"]);
                    self.go_on(&k);
                }
            }
            Ask::Watch(on) => unsafe {
                if on {
                    self.tell();
                    SetTimer(Some(ear()), WATCH, 250, None);
                } else {
                    let _ = KillTimer(Some(ear()), WATCH);
                }
            },
        }
    }
    /// At its end a film is paused by the player. Somewhere else it goes on, unless it should not.
    fn go_on(&self, key: &str) {
        if let Some(p) = self.players.iter().find(|p| p.show.key == key && p.over && !p.show.paused) {
            self.mpv.set(p.ctx, "pause", "no");
        }
    }
    fn tell(&self) {
        for p in &self.players {
            if let (Some(pos), Some(len)) = (self.mpv.number(p.ctx, c"time-pos"), self.mpv.number(p.ctx, c"duration")) {
                say(&News::At { key: p.show.key.clone(), pos, len });
            }
        }
    }
    fn events(&mut self) {
        let desk = self.desk;
        for p in &mut self.players {
            loop {
                let e = unsafe { &*(self.mpv.wait)(p.ctx, 0.0) };
                match e.id {
                    0 => break,
                    RESTARTED if !p.seen => {
                        p.seen = true;
                        if let Some(d) = desk {
                            p.place((HWND(d.0 as _), HWND(d.1 as _)));
                        }
                    }
                    END_FILE if !e.data.is_null() && unsafe { *(e.data as *const c_int) } == ERROR => {
                        p.seen = false;
                        unsafe { _ = ShowWindow(p.win, SW_HIDE) };
                        say(&News::Bad { key: p.show.key.clone(), path: p.show.film.path.clone() });
                    }
                    CHANGED if !e.data.is_null() => unsafe {
                        let q = &*(e.data as *const Property);
                        let over = q.format == FLAG && !q.data.is_null() && *(q.data as *const c_int) != 0;
                        if over && !p.over && !p.show.film.again {
                            say(&News::Over(p.show.key.clone()));
                        }
                        p.over = over;
                    },
                    _ => {}
                }
            }
        }
    }
}

unsafe extern "system" fn film(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_DESTROY => _ = PostMessageW(Some(ear()), LOST, WPARAM(0), LPARAM(h.0 as isize)),
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
unsafe extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static TASKBAR: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let taskbar = *TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
    let with = |f: &dyn Fn(&mut Stage)| {
        STAGE.with(|s| {
            if let Ok(mut s) = s.try_borrow_mut() {
                if let Some(s) = s.as_mut() {
                    f(s);
                }
            }
        })
    };
    match m {
        LINE => {
            let lines = std::mem::take(&mut *LINES.lock().unwrap_or_else(|e| e.into_inner()));
            for a in lines.iter().filter_map(|l| serde_json::from_str::<Ask>(l).ok()) {
                with(&|s| s.hear(a.clone()));
            }
        }
        EVENTS => {
            WAITING.store(false, SeqCst);
            with(&|s| s.events());
        }
        // Only a window that is still wanted was taken from us.
        LOST => with(&|s| {
            if s.players.iter().any(|p| p.win.0 as isize == l.0) {
                s.again();
            }
        }),
        WM_TIMER if w.0 == WATCH => with(&|s| s.tell()),
        WM_TIMER if w.0 == SEARCH => with(&|s| s.again()),
        // The desktop begins at the leftmost screen: with another one there, everything on it has moved.
        WM_DISPLAYCHANGE => _ = SetTimer(Some(h), SETTLED, 1000, None),
        WM_TIMER if w.0 == SETTLED => {
            let _ = KillTimer(Some(h), SETTLED);
            with(&|s| {
                if s.there() {
                    s.agree();
                } else if s.desk.is_some() {
                    s.again();
                }
            });
        }
        m if m == taskbar => with(&|s| {
            if !s.there() {
                s.again();
            }
        }),
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

/// The process that plays. It ends when nobody speaks to it any more.
pub fn run_worker() {
    unsafe {
        // Whatever is being worked on comes first.
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
        for (name, f) in [(w!("SmooveFilm"), film as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (w!("SmooveFilms"), heard)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), lpszClassName: name, ..Default::default() });
        }
        // A real window, though never shown: Windows tells only those about a new taskbar.
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("SmooveFilms"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) else { return };
        EAR.store(h.0 as isize, SeqCst);
        // Listening comes first: loading takes a while, and who speaks must not have to wait for it.
        std::thread::spawn(|| {
            for l in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
                LINES.lock().unwrap_or_else(|e| e.into_inner()).push(l);
                let _ = PostMessageW(Some(ear()), LINE, WPARAM(0), LPARAM(0));
            }
            let _ = PostMessageW(Some(ear()), WM_CLOSE, WPARAM(0), LPARAM(0));
        });
        match Mpv::load() {
            Ok(mpv) => STAGE.with(|s| *s.borrow_mut() = Some(Stage { mpv, shows: vec![], players: vec![], desk: None, searched: 0, left: vec![] })),
            Err(e) => return say(&News::Cannot(e)),
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Some(mut s) = STAGE.with(|s| s.borrow_mut().take()) {
            let mpv = s.mpv;
            s.players.drain(..).for_each(|p| p.close(&mpv));
        }
    }
}

/// The player, as Smoove sees it. Without it the desktop has its own picture back.
pub struct Live {
    child: Child,
    to: Option<ChildStdin>,
    leash: Arc<Leash>,
}
impl Live {
    pub fn start(post: Post<News>) -> std::io::Result<Live> {
        let leash = Leash::new().ok_or_else(|| std::io::Error::other("no job"))?;
        let mut c = Command::new(std::env::current_exe()?);
        c.arg("--live-wallpaper").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
        let mut child = c.spawn()?;
        if !leash.attach(&child) {
            let _ = child.kill();
            return Err(std::io::Error::other("no job for the player"));
        }
        let (to, from) = (child.stdin.take(), child.stdout.take());
        let held = leash.clone();
        thread("live", move || {
            for l in from.into_iter().flat_map(|f| BufReader::new(f).lines().map_while(std::result::Result::ok)) {
                if let Ok(n) = serde_json::from_str(&l) {
                    post(n);
                }
            }
            if !held.is_cut() {
                post(News::Gone);
            }
        });
        Ok(Live { child, to, leash })
    }
    pub fn ask(&mut self, a: &Ask) -> bool {
        let Ok(s) = serde_json::to_string(a) else { return false };
        self.to.as_mut().is_some_and(|t| writeln!(t, "{s}").and_then(|_| t.flush()).is_ok())
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        self.to = None;
        self.leash.cut();
        let _ = self.child.wait();
    }
}
