//! Films behind the icons of the desktop.
//!
//! They are played by a second process of Smoove with libmpv in it. What a broken film does there stays there, and when
//! it ends, so does all the memory it took. It is told what to show in lines on its input, and answers on its output.
use crate::child::Leash;
use crate::util::{data_dir, sha256, thread};
use crate::Post;
use serde::{Deserialize, Serialize};
use smooth_core::live::{as_one, lies, settings, together, Film, Show};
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
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Gdi::{GetStockObject, MapWindowPoints, BLACK_BRUSH, HBRUSH};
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
    /// Seconds from where it is, in all these places.
    Step(Vec<String>, f64),
    /// From 0 to 1.
    To(Vec<String>, f64),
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
const RESIZED: c_int = 17;
const RESTARTED: c_int = 21;
const CHANGED: c_int = 22;
const FLAG: c_int = 3;
const INT64: c_int = 4;
const DOUBLE: c_int = 5;
/// What asks to be told about the size of the picture, among what is observed.
const SIZE: u64 = 2;
/// The reason of `END_FILE` when a file cannot be played.
const ERROR: c_int = 4;
/// Nothing could be drawn to, and then also: without sound that leaves nothing of the film.
const NO_PICTURE: c_int = -15;
const NOTHING: c_int = -16;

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
const SEEN: usize = 3;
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

/// A film, in all the places where it is seen.
struct Player {
    shows: Vec<Show>,
    /// One for each of `shows`.
    wins: Vec<HWND>,
    ctx: Ctx,
    /// With this the player draws into no window of its own, and Windows puts its picture into all of them.
    shared: Option<Shared>,
    /// Nothing but black until then, so the picture of Windows is left to be seen.
    seen: bool,
    /// It has a picture, which is on its way to the screen.
    due: bool,
    over: bool,
}
type View = (IDCompositionTarget, IDCompositionVisual2);
/// A window that a player has given up, with what is seen in it.
type Lost = (String, HWND, Option<View>);
struct Shared {
    dev: IDCompositionDesktopDevice,
    /// One for each window.
    views: Vec<View>,
    chain: Option<IUnknown>,
}
struct Stage {
    mpv: Mpv,
    shows: Vec<Show>,
    players: Vec<Player>,
    /// What others take the place of, until these can be seen.
    going: Vec<Player>,
    /// The same for single windows, whose player stays for other places.
    lost: Vec<Lost>,
    /// Sharing works here.
    share: bool,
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

/// What is seen in them belongs to a player that goes on, so they let go of it themselves.
fn shut(lost: Vec<Lost>) {
    for (_, win, view) in lost {
        unsafe {
            if let Some((_, v)) = &view {
                let _ = v.SetContent(None);
            }
            _ = DestroyWindow(win);
        }
    }
}
fn window(s: &Show, desk: (HWND, HWND)) -> Option<HWND> {
    unsafe {
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY;
        let win = CreateWindowExW(style, w!("SmooveFilm"), None, WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 1, 1, Some(desk.0), None, None, None).ok()?;
        let _ = SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA);
        place(win, s, desk, false);
        Some(win)
    }
}
fn place(win: HWND, s: &Show, desk: (HWND, HWND), seen: bool) {
    unsafe {
        let mut at = [POINT { x: s.x, y: s.y }];
        MapWindowPoints(None, Some(desk.0), &mut at);
        let show = if seen { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) };
        let _ = SetWindowPos(win, Some(desk.1), at[0].x, at[0].y, s.w, s.h, SWP_NOACTIVATE | show);
    }
}
impl Shared {
    fn new() -> Option<Shared> {
        let dev = unsafe { DCompositionCreateDevice2::<_, IDCompositionDesktopDevice>(None) }.ok()?;
        Some(Shared { dev, views: vec![], chain: None })
    }
    fn view(&self, win: HWND) -> Result<View> {
        unsafe {
            let (t, v) = (self.dev.CreateTargetForHwnd(win, true)?, self.dev.CreateVisual()?);
            v.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            if let Some(c) = &self.chain {
                v.SetContent(c)?;
            }
            t.SetRoot(&v)?;
            Ok((t, v))
        }
    }
}
impl Player {
    fn open(mpv: &Mpv, shows: &[Show], desk: (HWND, HWND), from: Option<f64>) -> Option<Player> {
        let mut p = Player { shows: vec![], wins: vec![], ctx: std::ptr::null_mut(), shared: None, seen: false, due: false, over: false };
        if shows.len() > 1 {
            p.shared = Some(Shared::new()?);
        }
        let ready = p.dress(shows, desk, &mut vec![]);
        let wid = p.wins.first().map_or(0, |w| w.0 as isize).to_string();
        let mut more = vec![("vo", "gpu-next"), ("audio-client-name", "Smoove"), ("keep-open", "yes"), ("image-display-duration", "inf"), ("force-window", "no")];
        more.extend(match p.shared {
            Some(_) => vec![("gpu-context", "d3d11"), ("d3d11-output-mode", "composition"), ("d3d11-composition-size", "1280x720")],
            None => vec![("wid", wid.as_str())],
        });
        let Some(c) = ready.then(|| mpv.make(&more)).flatten() else {
            p.undress();
            return None;
        };
        p.ctx = c;
        let (film, paused) = as_one(shows);
        unsafe {
            (mpv.wakeup)(c, Some(woken), std::ptr::null_mut());
            (mpv.observe)(c, 1, c"eof-reached".as_ptr(), FLAG);
            if p.shared.is_some() {
                (mpv.observe)(c, SIZE, c"osd-width".as_ptr(), DOUBLE);
                (mpv.observe)(c, SIZE, c"osd-height".as_ptr(), DOUBLE);
            }
        }
        for (n, v) in p.words(&film) {
            mpv.set(c, n, &v);
        }
        mpv.set(c, "pause", if paused { "yes" } else { "no" });
        // Only for this file, and only the first time it is played.
        mpv.run(c, &["loadfile", &film.path, "replace", "-1", &format!("start={:.2}", from.unwrap_or(0.0))]);
        Some(p)
    }
    /// One that is shared is drawn whole, and each place cuts out what it shows.
    fn words(&self, f: &Film) -> Vec<(&'static str, String)> {
        let mut all = settings(f);
        if self.shared.is_some() {
            all.retain(|s| !["panscan", "video-zoom", "video-align-x", "video-align-y"].contains(&s.0));
            all.iter_mut().filter(|s| s.0 == "keepaspect").for_each(|s| s.1 = "no".into());
        }
        all
    }
    fn has(&self, key: &str) -> bool {
        self.shows.iter().any(|s| s.key == key)
    }
    /// Have a window for each of these, and no other. Those left over go to `lost`.
    fn dress(&mut self, to: &[Show], desk: (HWND, HWND), lost: &mut Vec<Lost>) -> bool {
        let old = std::mem::take(&mut self.shows);
        let mut wins: Vec<Option<HWND>> = std::mem::take(&mut self.wins).into_iter().map(Some).collect();
        let mut views: Vec<Option<_>> = self.shared.as_mut().map(|s| std::mem::take(&mut s.views)).unwrap_or_default().into_iter().map(Some).collect();
        let mut fine = true;
        for s in to {
            let i = old.iter().position(|o| o.key == s.key);
            let was = i.and_then(|i| Some((wins[i].take()?, views.get_mut(i).and_then(|v| v.take()))));
            let (win, view) = match was {
                // The icons can have got a new window in the meantime, which is above all others then.
                Some((w, v)) => {
                    place(w, s, desk, self.seen);
                    (w, v)
                }
                None => {
                    let Some(w) = window(s, desk) else {
                        fine = false;
                        continue;
                    };
                    (w, self.shared.as_ref().and_then(|x| x.view(w).ok()))
                }
            };
            if let Some(x) = &mut self.shared {
                match view {
                    Some(v) => x.views.push(v),
                    None => {
                        unsafe { _ = DestroyWindow(win) };
                        fine = false;
                        continue;
                    }
                }
            }
            self.wins.push(win);
            self.shows.push(s.clone());
        }
        for (i, w) in wins.into_iter().enumerate() {
            lost.extend(w.map(|w| (old[i].key.clone(), w, views.get_mut(i).and_then(|v| v.take()))));
        }
        fine
    }
    fn undress(&mut self) {
        self.shared = None;
        for w in self.wins.drain(..) {
            unsafe { _ = DestroyWindow(w) };
        }
    }
    /// Ask for a picture as large as the place that needs the most of it, and put it into all of them.
    /// False when Windows cannot do that here.
    fn lay(&mut self, mpv: &Mpv) -> bool {
        let Some(x) = &mut self.shared else { return true };
        let n = |name: &CStr| mpv.number(self.ctx, name).filter(|n| *n >= 1.0);
        let (Some(mut w), Some(mut h)) = (n(c"dwidth"), n(c"dheight")) else { return true };
        // Lying on its side in the file.
        if mpv.number(self.ctx, c"video-out-params/rotate").is_some_and(|r| r as i64 % 180 == 90) {
            std::mem::swap(&mut w, &mut h);
        }
        let film = (w as f32, h as f32);
        let need = self.shows.iter().fold(0f32, |n, s| {
            // While somebody draws the zoom it must not change all the time.
            let zoom = [1.0, 1.5, 2.5].into_iter().find(|z| *z >= s.film.zoom).unwrap_or(2.5);
            let l = lies(&Film { zoom, ..s.film.clone() }, film, (s.w as f32, s.h as f32));
            n.max(l.2 * s.w as f32 / film.0).max(l.3 * s.h as f32 / film.1)
        });
        let k = if need > 0.8 { 1.0 } else { need };
        let size = ((film.0 * k).round().max(16.0), (film.1 * k).round().max(16.0));
        mpv.set(self.ctx, "d3d11-composition-size", &format!("{}x{}", size.0, size.1));
        let mut chain = 0i64;
        unsafe {
            if (mpv.get)(self.ctx, c"display-swapchain".as_ptr(), INT64, &mut chain as *mut i64 as _) < 0 || chain == 0 {
                return !self.seen;
            }
            let raw = chain as *mut c_void;
            let Some(new) = IUnknown::from_raw_borrowed(&raw) else { return false };
            let other = x.chain.as_ref() != Some(new);
            // What it is now: it grows a moment after it was asked to.
            let (Some(w), Some(h)) = (n(c"osd-width"), n(c"osd-height")) else { return true };
            let put = || -> Result<()> {
                for (s, v) in self.shows.iter().zip(&x.views) {
                    if other {
                        v.1.SetContent(new)?;
                    }
                    let (sw, sh) = (s.w as f32, s.h as f32);
                    let l = lies(&s.film, film, (sw, sh));
                    v.1.SetTransform2(&windows_numerics::Matrix3x2 { M11: l.2 * sw / w as f32, M12: 0.0, M21: 0.0, M22: l.3 * sh / h as f32, M31: l.0 * sw, M32: l.1 * sh })?;
                }
                x.dev.Commit()
            };
            let fine = put().is_ok();
            // Only now: until then the next try has to put it in again.
            if fine && other {
                x.chain = Some(new.clone());
            }
            fine
        }
    }
    fn place(&self, desk: (HWND, HWND)) {
        for (w, s) in self.wins.iter().zip(&self.shows) {
            place(*w, s, desk, self.seen);
        }
    }
    fn change(&mut self, mpv: &Mpv, to: &[Show], desk: (HWND, HWND), lost: &mut Vec<Lost>) {
        if self.shows == to {
            return self.place(desk);
        }
        let (was, was_paused) = as_one(&self.shows);
        let (film, paused) = as_one(to);
        self.dress(to, desk, lost);
        let old = self.words(&was);
        for (n, v) in self.words(&film).into_iter().filter(|x| !old.contains(x)) {
            mpv.set(self.ctx, n, &v);
        }
        let again = self.over && film.again;
        if was.path != film.path || again {
            self.over = false;
            mpv.run(self.ctx, &["loadfile", &film.path, "replace"]);
        }
        // At its end the player has paused it.
        if was_paused != paused || was.path != film.path || again {
            mpv.set(self.ctx, "pause", if paused { "yes" } else { "no" });
        }
        if self.seen {
            self.lay(mpv);
            // A place that has just joined is shown with the picture in it.
            self.place(desk);
        }
    }
    fn close(mut self, mpv: &Mpv) {
        unsafe {
            (mpv.wakeup)(self.ctx, None, std::ptr::null_mut());
            // What Windows still holds of it would keep all its memory.
            if let Some(x) = self.shared.take() {
                x.views.iter().for_each(|v| _ = v.1.SetContent(None));
                let _ = x.dev.Commit();
            }
            (mpv.destroy)(self.ctx);
        }
        self.undress();
    }
}

impl Stage {
    /// Make what is there into what it should be.
    fn agree(&mut self) {
        let Some(desk) = self.desk.map(|d| (HWND(d.0 as _), HWND(d.1 as _))) else { return };
        let groups = if self.share { together(&self.shows) } else { self.shows.iter().map(|s| vec![s.clone()]).collect() };
        let mut old = std::mem::take(&mut self.players);
        // What stays comes first, so that no group takes the player of another.
        let common = |p: &Player, g: &[Show]| g.iter().filter(|s| p.shows.iter().any(|o| o.key == s.key && o.film.path == s.film.path)).count() * 10 + g.iter().filter(|s| p.has(&s.key)).count();
        // Before anything changes: a place that leaves a player goes on where that is now.
        for p in &old {
            self.note(p);
        }
        let mut open = vec![];
        let mut order: Vec<&Vec<Show>> = groups.iter().collect();
        order.sort_by_key(|g| std::cmp::Reverse(old.iter().map(|p| common(p, g)).max().unwrap_or(0)));
        for g in order {
            let best = (0..old.len()).filter(|&i| (g.len() == 1 || old[i].shared.is_some()) && common(&old[i], g) > 0).max_by_key(|&i| common(&old[i], g));
            match best {
                Some(i) => {
                    let mut p = old.swap_remove(i);
                    p.change(&self.mpv, g, desk, &mut self.lost);
                    self.players.push(p);
                }
                None => open.push(g),
            }
        }
        for g in open {
            let from = g.iter().find_map(|s| self.was(s));
            match Player::open(&self.mpv, g, desk, from) {
                Some(p) => self.players.push(p),
                // The desktop has gone in the meantime.
                None if !self.there() => {
                    old.into_iter().for_each(|p| p.close(&self.mpv));
                    return self.again();
                }
                None if g.len() > 1 => return self.alone(old),
                None => say(&News::Cannot("player".into())),
            }
        }
        // Last, so that the picture of Windows does not flash in between.
        for p in &old {
            // The new one is heard already.
            self.mpv.set(p.ctx, "aid", "no");
        }
        self.going.extend(old);
        self.clear();
    }
    /// Sharing does not work here: each place gets a player of its own.
    fn alone(&mut self, rest: Vec<Player>) {
        self.share = false;
        rest.into_iter().for_each(|p| p.close(&self.mpv));
        self.again();
    }
    /// Close what was waiting for others to be seen.
    fn clear(&mut self) {
        let wait = |p: &Player| self.players.iter().any(|n| !n.seen && p.shows.iter().any(|s| n.has(&s.key)));
        let (stay, go): (Vec<_>, Vec<_>) = std::mem::take(&mut self.going).into_iter().partition(wait);
        self.going = stay;
        go.into_iter().for_each(|p| p.close(&self.mpv));
        let (stay, go): (Vec<_>, Vec<_>) = std::mem::take(&mut self.lost).into_iter().partition(|l| self.players.iter().any(|n| !n.seen && n.has(&l.0)));
        self.lost = stay;
        shut(go);
    }
    /// Remember where it is.
    fn note(&mut self, p: &Player) {
        let at = self.mpv.number(p.ctx, c"time-pos");
        for s in &p.shows {
            // One that has not begun yet knows nothing better than what was remembered.
            self.left.retain(|l| l.0 != s.key || at.is_none() && l.1 == s.film.path);
            self.left.extend(at.map(|at| (s.key.clone(), s.film.path.clone(), at)));
        }
    }
    fn was(&self, s: &Show) -> Option<f64> {
        self.left.iter().find(|l| l.0 == s.key && l.1 == s.film.path).map(|l| l.2)
    }
    /// Explorer has ended and taken its windows along: wait for the next one, and go on where the films were.
    fn again(&mut self) {
        for p in std::mem::take(&mut self.players) {
            self.note(&p);
            p.close(&self.mpv);
        }
        std::mem::take(&mut self.going).into_iter().for_each(|p| p.close(&self.mpv));
        shut(std::mem::take(&mut self.lost));
        self.desk = None;
        self.searched += 1;
        let Some(d) = desktop() else {
            unsafe { SetTimer(Some(ear()), SEARCH, if self.searched < 120 { 500 } else { 5000 }, None) };
            return;
        };
        self.searched = 0;
        unsafe { _ = KillTimer(Some(ear()), SEARCH) };
        self.desk = Some((d.0 .0 as isize, d.1 .0 as isize));
        self.agree();
    }
    fn there(&self) -> bool {
        self.desk.is_some_and(|d| unsafe { IsWindow(Some(HWND(d.0 as _))).as_bool() && (d.1 == 0 || IsWindow(Some(HWND(d.1 as _))).as_bool()) })
    }
    fn hear(&mut self, a: Ask) {
        // Places that share a player ask it once.
        let find = |keys: &[String]| self.players.iter().filter(|p| keys.iter().any(|k| p.has(k))).collect::<Vec<_>>();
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
                for p in find(&k) {
                    self.mpv.run(p.ctx, &["seek", &by.to_string(), "relative+exact"]);
                    self.go_on(p);
                }
            }
            Ask::To(k, at) => {
                for p in find(&k) {
                    self.mpv.run(p.ctx, &["seek", &(at.clamp(0.0, 1.0) * 100.0).to_string(), "absolute-percent+exact"]);
                    self.go_on(p);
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
    fn go_on(&self, p: &Player) {
        if p.over && !as_one(&p.shows).1 {
            self.mpv.set(p.ctx, "pause", "no");
        }
    }
    fn tell(&self) {
        for p in &self.players {
            if let (Some(pos), Some(len)) = (self.mpv.number(p.ctx, c"time-pos"), self.mpv.number(p.ctx, c"duration")) {
                p.shows.iter().for_each(|s| say(&News::At { key: s.key.clone(), pos, len }));
            }
        }
    }
    /// Now they can take the place of what was there.
    fn due(&mut self) {
        unsafe { _ = KillTimer(Some(ear()), SEEN) };
        let mut alone = false;
        for p in self.players.iter_mut().filter(|p| p.due) {
            (p.seen, p.due) = (true, false);
            alone |= !p.lay(&self.mpv);
            if let Some(d) = self.desk {
                p.place((HWND(d.0 as _), HWND(d.1 as _)));
            }
        }
        if alone {
            self.alone(vec![]);
        } else {
            self.clear();
        }
    }
    fn events(&mut self) {
        let (mut shown, mut alone) = (false, false);
        for p in &mut self.players {
            loop {
                let e = unsafe { &*(self.mpv.wait)(p.ctx, 0.0) };
                match e.id {
                    0 => break,
                    RESIZED if p.seen => _ = p.lay(&self.mpv),
                    // It says so some moments before anything but black is there.
                    RESTARTED if !p.seen && !p.due => {
                        p.due = true;
                        unsafe { SetTimer(Some(ear()), SEEN, 200, None) };
                    }
                    // It had nowhere to draw to: not the fault of the film, which a player of its own can show.
                    END_FILE if p.shared.is_some() && !e.data.is_null() && unsafe { matches!(*(e.data as *const [c_int; 2]), [ERROR, NO_PICTURE | NOTHING]) } => alone = true,
                    END_FILE if !e.data.is_null() && unsafe { *(e.data as *const c_int) } == ERROR => {
                        (p.seen, p.due, shown) = (false, false, true);
                        for (w, s) in p.wins.iter().zip(&p.shows) {
                            unsafe { _ = ShowWindow(*w, SW_HIDE) };
                            say(&News::Bad { key: s.key.clone(), path: s.film.path.clone() });
                        }
                    }
                    CHANGED if e.about == SIZE => _ = p.seen && p.lay(&self.mpv),
                    CHANGED if !e.data.is_null() => unsafe {
                        let q = &*(e.data as *const Property);
                        let over = q.format == FLAG && !q.data.is_null() && *(q.data as *const c_int) != 0;
                        if over && !p.over {
                            p.shows.iter().filter(|s| !s.film.again).for_each(|s| say(&News::Over(s.key.clone())));
                        }
                        p.over = over;
                    },
                    _ => {}
                }
            }
        }
        if alone {
            self.alone(vec![]);
        } else if shown {
            self.clear();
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
            if s.players.iter().any(|p| p.wins.iter().any(|w| w.0 as isize == l.0)) {
                s.again();
            }
        }),
        WM_TIMER if w.0 == WATCH => with(&|s| s.tell()),
        WM_TIMER if w.0 == SEARCH => with(&|s| s.again()),
        WM_TIMER if w.0 == SEEN => with(&|s| s.due()),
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
            // Black is what is left beside a film that does not fill its screen.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), lpszClassName: name, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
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
            Ok(mpv) => STAGE.with(|s| *s.borrow_mut() = Some(Stage { mpv, shows: vec![], players: vec![], going: vec![], lost: vec![], share: true, desk: None, searched: 0, left: vec![] })),
            Err(e) => return say(&News::Cannot(e)),
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Some(mut s) = STAGE.with(|s| s.borrow_mut().take()) {
            let mpv = s.mpv;
            s.players.drain(..).chain(s.going.drain(..)).for_each(|p| p.close(&mpv));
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
