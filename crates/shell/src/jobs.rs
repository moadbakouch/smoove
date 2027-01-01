//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use smooth_core::ask::{Heard, Tool, Turn, Why};
use smooth_core::color::Color;
use smooth_core::date::{self, Date};
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::removal::Remove;
use smooth_core::stash::{is_shot, Picture, StashKind};
use smooth_core::usage::{self, Plan};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, thread, to_local};
use smooth_platform::Post;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Which shell right-click menu to open once async selection/verb discovery completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellMenuKind {
    DesktopBg,
    DesktopIcon,
    ExplorerFiles,
    ExplorerBg,
}

/// Everything that arrives from other threads.
pub enum Msg {
    Key(os::keys::Key),
    Pad(os::trackpad::Pad),
    Track(os::media::MediaState),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    Screens(Vec<os::power::Screen>),
    InUse(os::privacy::InUse),
    /// The Game Bar has saved a film there.
    Clip(std::path::PathBuf),
    Notes(os::notify::Event),
    NoteActivated(String, u32, os::notify::ActivateResult),
    Tray(os::tray::Event),
    Mail(crate::mail::Mail),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Top, Option<os::stats::NetApp>, Vec<os::stats::NetApp>, Option<Vec<os::downloads::ActiveFileDownload>>),
    Copied(Copied),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// B2/B3/Titlebar mouse hook intercepted right-click on desktop, Explorer, or a window titlebar.
    MouseMenu(os::shell_menu::MouseHit),
    /// Async shell context menu payload resolved off the UI thread (selection, folder, static verbs, open-with apps).
    ShellMenuReady {
        kind: ShellMenuKind,
        hwnd: isize,
        px: i32,
        py: i32,
        files: Vec<String>,
        dir: String,
        verbs: Vec<smooth_core::shell_verbs::ShellVerb>,
        open_with: Vec<smooth_core::shell_verbs::OpenWithApp>,
        desktop_state: Option<os::shell_menu::DesktopState>,
    },
    /// C4: Isolated preview worker returned payload (and optional decoded image pixels) for request `seq`.
    PreviewReady(u64, smooth_core::preview::PreviewPayload, Option<Pixels>),
    /// C4: Async selection probe for Windows Explorer & Desktop: `(seq, selected, precomputed_siblings)`.
    PreviewProbe(u64, Vec<String>, Vec<String>),
    /// C4: Async sibling list update for previews opened directly from Smoove Search / Screenshots.
    PreviewSiblings(u64, String, Vec<String>),
    /// C4: Live inline video frame & audio playback progress update.
    PreviewMedia(os::preview_media::MediaUpdate),
    /// D: Desktop widget moved/resized or playback button clicked.
    DesktopWidget(crate::desktop_widgets::WidgetEvent),
    /// The window of the mirrored phone is there: which phone, and the window.
    Mirror(String, isize),
    /// Stage Manager edge-strip interaction.
    Stage(crate::stage::StageUiEvent),
    /// These files are opened by these programs.
    /// And what the one file starts, if it can be pinned.
    Openers(Vec<String>, Vec<String>, Option<smooth_core::tasks::Shortcut>),
    /// The program did not take them.
    NotOpened,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    /// Tasks and recent files for an app's right-click menu.
    JumpList(u64, String, os::jump::JumpList),
    /// What was typed, what it was narrowed down to, what is there so far, and whether that is all.
    Files(String, crate::state::Only, Vec<os::files::Hit>, bool),
    /// Local executable & shortcut index for App Folders (`entries`, `updated_at` unix secs).
    FolderIndex(Vec<smooth_core::folder_search::IndexedEntry>, i64),
    /// Live supplemental program or all-files search hits for App Folders.
    FolderSearchHits(String, smooth_core::folder_search::SearchMode, Vec<smooth_core::folder_search::IndexedEntry>),
    /// A workspace app launch returned failure immediately.
    SpaceLaunchFailed(u64, String),
    /// The AI tools that are here.
    /// Those that can answer, and the apps of their makers.
    AiTools(Vec<Tool>, Vec<(Tool, &'static str)>),
    AiModels(BTreeMap<Tool, Vec<String>>),
    /// Metadata + optional live Ollama VRAM/RAM residency + GPU VRAM capacity + whether this is a full local refresh.
    AiModelInfo(BTreeMap<Tool, Vec<smooth_core::ask::ModelMeta>>, Option<Vec<smooth_core::ask::LiveModelUsage>>, u64, bool),
    /// In-app CLI install or browser OAuth login progress update (`None` clears the card).
    AiSetup(Tool, Option<crate::state::AiSetupState>),
    /// Warm cloud AI session status changed (`Off` / `Warm(tool)` / `PausedInGame`).
    WarmStatus(crate::state::WarmStatus),
    /// Serialized Match Windows worker updated the themed folder count.
    MatchFolders(usize),
    /// What has come of the question with this number.
    Asked(u64, Heard),
    Weather(Option<Weather>),
    Towns(Vec<Town>),
    Events(Vec<Event>),
    Limits(Vec<Plan>, Found),
    Schemes((u64, Option<os::power::Mode>, Vec<os::power::Plan>)),
    Release(crate::update::Answer),
    /// A soft patch for the version that is running.
    Patch(smooth_core::release::Release),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(u64, Pixels, Option<Color>, Vec<(isize, Pixels)>),
    /// Those to choose from, and the one that is there.
    /// The folder they are from comes first.
    Wallpapers(String, Vec<(String, bool)>, String),
    Film(os::live::News),
    /// The film that comes next in the place of another.
    /// In which place, after which, and which.
    FilmFollows(smooth_core::live::On, String, String),
    /// The picture or film that comes next on this screen.
    NextWall(isize, String, bool),
    /// The folder for wallpapers, and the screen the panel was open on.
    WallFolder(Option<String>, Option<isize>),
    ChosenIcon(String, String),
    MatchFolder(Option<String>),
    /// A file of the user as a sound for this, or `None` where it cannot be read.
    OwnSound(smooth_core::sounds::SoundEvent, Option<String>),
    ChosenMediaBlock(Option<String>),
    /// Where a tool is that answers questions, shown by the user; `None`: that was none.
    AiShown(Option<(Tool, String)>),
    ChosenFolderItem(u64, Option<String>),
    ChosenFolderIcon(u64, Option<u64>, Option<String>),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
    /// Local voice assistant events.
    VoiceLevel(u64, f32),
    VoiceError(u64, String),
    VoiceTranscribed(u64, Result<String, String>),
    /// Wake-word VAD detected a short speech burst to check locally for the trigger phrase.
    VoiceWakeChunk(Vec<i16>),
    /// Local Whisper result for a wake-word burst (`Some(trailing_cmd)` if matched, `None` otherwise).
    VoiceWakeResult(Option<String>),
    VoiceDownloadProgress(f32, String),
    VoiceDownloadDone(Result<(), String>),
    TtsDownloadProgress(f32, String),
    TtsDownloadDone(Result<(), String>),
    TtsDone,
    VoiceDevices(Vec<os::voice::AudioDevice>, Vec<os::voice::AudioDevice>),
    AdminHelperReady(bool),
    Vpn(crate::vpn::VpnNews),
    Fans(smooth_core::fans::Reading),
    FanWork(crate::fans::Work),
    FansLeft,
    SmooveDrop(os::lanshare::SmooveDropEvent),
    SmooveDropPicked(String, Vec<std::path::PathBuf>),
    ShelfPicked(Vec<std::path::PathBuf>),
    /// Files that were read out of another program, and how many could not be. `true`: they go to the device nearby and not onto
    /// the shelf.
    CameIn(Vec<String>, usize, CameTarget),
    Camera(os::camera::CameraEvent),
    AdbDevices(Vec<os::scrcpy::AdbDevice>),
    AdbMdns(Vec<os::scrcpy::MdnsDevice>),
    PhoneResult(Result<String, String>),
    BcuProgress(String, f32),
    BcuDone(String, String, Result<String, String>),
    Controllers(Vec<os::controllers::ControllerInfo>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap_or_else(|e| e.into_inner()).send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
/// Those of wallpapers and films take much longer, and wait in a queue of their own.
pub struct Loader(Sender<String>, Sender<String>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let ((tx, rx), (slow, others)) = (channel::<String>(), channel::<String>());
        let (rx, others) = (Arc::new(Mutex::new(rx)), Arc::new(Mutex::new(others)));
        for rx in [&rx, &rx, &rx, &rx, &others, &others] {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok(key) = rx.lock().unwrap_or_else(|e| e.into_inner()).recv() else { return };
                let p = crate::icons::load(&key);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx, slow)
    }
    pub fn load(&self, key: String) {
        let to = if key.starts_with("wall:") || key.starts_with("film:") { &self.1 } else { &self.0 };
        let _ = to.send(key);
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let mut sequence = 0;
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read_changed(0, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => smooth_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

/// What extra telemetry the stats worker should gather for this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsReq {
    pub top: StatsTop,
    pub scan_downloads: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsTop {
    None,
    Memory,
    Cpu,
    Network,
}

/// Result of sampling the top processes alongside system stats.
pub enum Top {
    Skip,
    Warming,
    Ready(Vec<os::stats::Process>),
}

/// Measures the computer when asked (memory, CPU, network top app, and active Downloads folder scan).
pub fn stats(link: &Link) -> Sender<StatsReq> {
    let (tx, rx) = channel::<StatsReq>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        let mut dl = os::downloads::DownloadScanner::default();
        while let Ok(mut req) = rx.recv() {
            while let Ok(r) = rx.try_recv() {
                req = r;
            }
            let now = s.sample();
            let list = match req.top {
                StatsTop::Memory => match s.top(6, true) {
                    Some(v) => Top::Ready(v),
                    None => Top::Warming,
                },
                StatsTop::Cpu => match s.top(6, false) {
                    Some(v) => Top::Ready(v),
                    None => Top::Warming,
                },
                StatsTop::None | StatsTop::Network => Top::Skip,
            };
            let net_top = if req.top == StatsTop::Network || (req.scan_downloads && now.down >= smooth_core::stats::NET_TOP_THRESHOLD_BPS) { s.top_network(now.down, now.up) } else { None };
            let net_apps = if req.top == StatsTop::Network { s.active_network_apps(now.down, now.up, 5) } else { Vec::new() };
            let files = if req.scan_downloads { Some(dl.scan()) } else { None };
            link.send(Msg::Stats(now, list, net_top, net_apps, files));
        }
    });
    tx
}

pub fn check_admin_helper(link: &Link) {
    let link = link.clone();
    thread("admin-check", move || {
        let exe = if crate::install::target_exe().is_file() { crate::install::target_exe() } else { std::env::current_exe().unwrap_or_default() };
        link.send(Msg::AdminHelperReady(os::admin_helper::is_installed_for(&exe)));
    });
}

pub fn pick_smoovedrop_files(link: &Link, peer_fp: String) {
    let link = link.clone();
    apartment("smoovedrop-pick", move || {
        let out = os::files::pick_any_files();
        if !out.is_empty() {
            link.send(Msg::SmooveDropPicked(peer_fp, out));
        }
    });
}

pub fn pick_shelf_files(link: &Link) {
    let link = link.clone();
    apartment("shelf-pick", move || {
        let out = os::files::pick_any_files();
        if !out.is_empty() {
            link.send(Msg::ShelfPicked(out));
        }
    });
}

/// Destination for asynchronously extracted virtual drop files (`IStream` / shell items).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CameTarget {
    Shelf,
    SmooveDrop(Option<String>),
    Phone(Option<String>),
}

/// Read what a browser, a mail program or a phone has handed over.
pub fn read_later(link: &Link, l: crate::incoming::Later, target: CameTarget) {
    let link = link.clone();
    apartment("shelf-read", move || {
        let (files, lost) = l.read();
        link.send(Msg::CameIn(files, lost, target))
    });
}

fn refresh_adb_and_mdns(link: &Link) {
    let devs = os::scrcpy::list_adb_devices();
    let mdns = os::scrcpy::filter_mdns_against_devices(os::scrcpy::discover_mdns_wireless(), &devs);
    link.send(Msg::AdbDevices(devs));
    link.send(Msg::AdbMdns(mdns));
}

pub fn adb_devices(link: &Link) {
    let link = link.clone();
    thread("adb-list", move || refresh_adb_and_mdns(&link));
}

pub fn phone_usb_to_wifi(link: &Link, serial: String) {
    let link = link.clone();
    thread("adb-usb-wifi", move || {
        let res = os::scrcpy::usb_to_wifi_handoff(&serial);
        link.send(Msg::PhoneResult(res));
        refresh_adb_and_mdns(&link);
    });
}

pub fn phone_unlock(link: &Link, serial: String, pin: String) {
    let link = link.clone();
    thread("adb-unlock", move || {
        let res = os::scrcpy::unlock_with_pin(&serial, &pin);
        link.send(Msg::PhoneResult(res));
        std::thread::sleep(Duration::from_millis(450));
        refresh_adb_and_mdns(&link);
    });
}

pub fn phone_key(link: &Link, serial: String, keycode: u32) {
    let link = link.clone();
    thread("adb-key", move || {
        if let Err(e) = os::scrcpy::send_keyevent(&serial, keycode) {
            link.send(Msg::PhoneResult(Err(e)));
        }
    });
}

pub fn phone_notifications(link: &Link, serial: String) {
    let link = link.clone();
    thread("adb-notifs", move || {
        if let Err(e) = os::scrcpy::expand_notifications(&serial) {
            link.send(Msg::PhoneResult(Err(e)));
        }
    });
}

pub fn phone_push_pick(link: &Link, serial: String) {
    let link = link.clone();
    apartment("adb-push-pick", move || {
        let files = os::files::pick_any_files();
        if !files.is_empty() {
            let res = os::scrcpy::push_files(&serial, &files);
            link.send(Msg::PhoneResult(res));
        }
    });
}

/// Push one or more local files directly to the connected Android phone's Downloads folder.
pub fn phone_push_files(link: &Link, serial: String, files: Vec<String>) {
    let link = link.clone();
    thread("adb-push-drop", move || {
        let paths: Vec<std::path::PathBuf> = files.into_iter().map(std::path::PathBuf::from).collect();
        if !paths.is_empty() {
            let res = os::scrcpy::push_files(&serial, &paths);
            link.send(Msg::PhoneResult(res));
        }
    });
}

pub fn phone_resize(link: &Link, preset: os::scrcpy::MirrorSize) {
    let link = link.clone();
    thread("phone-resize", move || {
        if let Err(e) = os::scrcpy::find_mirror_hwnd().ok_or("Phone Mirroring window is not open".to_string()).and_then(|h| os::scrcpy::resize_mirror_window(h, preset)) {
            link.send(Msg::PhoneResult(Err(e)));
        }
    });
}

pub fn fix_smoovedrop_firewall(link: &Link, port: u16) {
    let link = link.clone();
    thread("smoovedrop-fw", move || {
        let exe = if crate::install::target_exe().is_file() { crate::install::target_exe() } else { std::env::current_exe().unwrap_or_default() };
        let req = os::admin_helper::AdminRequest::EnsureLanShareFirewallAll { exe_path: exe.to_string_lossy().into_owned(), port };
        let res = os::admin_helper::run_request(&req);
        link.send(Msg::PhoneResult(res));
    });
}

pub fn deep_uninstall_bcu(link: &Link, app: os::apps::App) {
    let link = link.clone();
    thread("bcu-uninstall", move || {
        let name = app.name.clone();
        let id = app.id.clone();
        let lnk_p = link.clone();
        let name_p = name.clone();
        let res = os::bcu::deep_uninstall(&name, move |frac| {
            lnk_p.send(Msg::BcuProgress(name_p.clone(), frac));
        });
        match res {
            Ok(msg) => {
                link.send(Msg::BcuDone(id, name, Ok(msg)));
            }
            Err(e) => {
                // Graceful fallback to native Windows uninstaller when offline or BCU unavailable.
                if os::apps::uninstall(&app.remove).is_ok_and(|started| started) {
                    link.send(Msg::BcuDone(id, name, Ok(format!("Opened standard uninstaller ({e})"))));
                } else {
                    link.send(Msg::BcuDone(id, name, Err(e)));
                }
            }
        }
    });
}

pub fn phone_pair(link: &Link, ip_port: String, code: String) {
    let link = link.clone();
    thread("adb-pair", move || {
        let res = os::scrcpy::pair_wireless_adb(&ip_port, &code);
        link.send(Msg::PhoneResult(res));
        refresh_adb_and_mdns(&link);
    });
}

pub fn phone_connect(link: &Link, ip_port: String) {
    let link = link.clone();
    thread("adb-connect", move || {
        let res = os::scrcpy::connect_wireless_adb(&ip_port);
        link.send(Msg::PhoneResult(res));
        refresh_adb_and_mdns(&link);
    });
}

pub fn phone_launch(link: &Link, serial: Option<String>, preset: smooth_core::lanshare::ScrcpyPreset) {
    let link = link.clone();
    thread("phone-mirror", move || {
        let res = os::scrcpy::launch_scrcpy(serial.as_deref(), &preset).map(|()| "Phone Mirroring started".into());
        link.send(Msg::PhoneResult(res));
    });
}

pub fn controllers(link: &Link) {
    let link = link.clone();
    thread("controllers", move || {
        link.send(Msg::Controllers(os::controllers::list_controllers()));
    });
}

static APPS: AtomicU64 = AtomicU64::new(0);

/// C4: Dedicated thread owning the isolated `--preview-worker` child process.
/// Decodes any PNG thumbnail off the UI thread and lets the worker exit 60 s after the last preview.
pub fn preview_service(link: &Link) -> Sender<(u64, String, u32)> {
    let (tx, rx) = channel::<(u64, String, u32)>();
    let link = link.clone();
    thread("preview-ctl", move || {
        let mut worker: Option<os::preview::PreviewWorker> = None;
        loop {
            let msg = if worker.is_some() {
                match rx.recv_timeout(Duration::from_secs(60)) {
                    Ok(m) => m,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        worker = None;
                        continue;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(m) => m,
                    Err(_) => break,
                }
            };
            // Coalesce rapid arrow-key navigation: always jump straight to the latest requested path.
            let mut latest = msg;
            while let Ok(newer) = rx.try_recv() {
                latest = newer;
            }
            let (seq, path, page) = latest;
            let payload = os::preview::inspect_isolated_page(&mut worker, &path, page);
            let pixels = match &payload.content {
                smooth_core::preview::PreviewContent::Image { png_b64, .. } | smooth_core::preview::PreviewContent::Pdf { png_b64, .. } => {
                    smooth_core::preview::b64_decode(png_b64).and_then(|b| os::image::decode(&b, 1400).ok())
                }
                smooth_core::preview::PreviewContent::Media { thumb_b64: Some(b64), .. } | smooth_core::preview::PreviewContent::Thumb { thumb_b64: Some(b64) } => {
                    smooth_core::preview::b64_decode(b64).and_then(|b| os::image::decode(&b, 800).ok())
                }
                _ => None,
            };
            link.send(Msg::PreviewReady(seq, payload, pixels));
        }
    });
    tx
}
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(a) = v.iter_mut().find(|a| smooth_core::tasks::same_steam_game(&a.id, &a.name, &g.id, &g.name)) {
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        // Discover Epic Games titles (e.g. Rocket League) and verified Uninstall-registered apps lacking Start shortcuts.
        for g in os::apps::epic_games().into_iter().chain(os::apps::extra_installed_apps()) {
            let dup = v.iter().any(|a| a.id.eq_ignore_ascii_case(&g.id) || (!g.target.is_empty() && a.target.eq_ignore_ascii_case(&g.target)) || a.name.eq_ignore_ascii_case(&g.name));
            if !dup {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| smooth_core::search::fold(c).to_lowercase()).collect::<String>());
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
/// Which programs open all of these files.
pub fn openers(link: &Link, files: Vec<String>) {
    let link = link.clone();
    apartment("openers", move || {
        let v = os::openers::all(&files);
        let pin = match &files[..] {
            [one] => os::apps::pinnable(one),
            _ => None,
        };
        link.send(Msg::Openers(files, v, pin));
    });
}
/// Open files with one of these programs. `only_say`: write it down instead, for tests.
pub fn open_with(link: &Link, files: Vec<String>, with: Vec<String>, only_say: bool) {
    let link = link.clone();
    apartment("open with", move || {
        if only_say {
            let _ = std::fs::write(crate::app::file("opened.txt"), format!("{}\n{}", files.join("|"), with.join("|")));
        } else if !os::openers::open(&files, &with, |f| unsafe { crate::take::files(f) }) {
            link.send(Msg::NotOpened);
        }
    });
}
/// The shell wants a thread of its own kind, where programs may put up a window.
fn apartment(name: &str, f: impl FnOnce() + Send + 'static) {
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || unsafe {
        let ole = OleInitialize(None);
        f();
        if ole.is_ok() {
            OleUninitialize();
        }
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn jump_list(link: &Link, seq: u64, app_id: String, app_target: String, extra_ids: Vec<String>, include_recent: bool) {
    let link = link.clone();
    thread("jump-list", move || {
        let list = os::jump::load(&app_id, &app_target, &extra_ids, include_recent);
        link.send(Msg::JumpList(seq, app_id, list));
    });
}
/// More than anybody looks through.
const WALLS: usize = 1000;
fn walls(folder: &str) -> Vec<(String, bool)> {
    os::wallpaper::choices(folder, WALLS).into_iter().map(|p| (p.clone(), os::wallpaper::moves(&p))).collect()
}
pub fn wallpapers(link: &Link, folder: String) {
    let link = link.clone();
    thread("wallpapers", move || {
        let v = walls(&folder);
        link.send(Msg::Wallpapers(folder, v, wallpaper_now()))
    });
}
/// The film `step` places further in the folder, without those that cannot be played.
pub fn film_beside(link: &Link, folder: String, now: String, step: isize, on: smooth_core::live::On, bad: std::collections::HashSet<String>) {
    let link = link.clone();
    thread("film-beside", move || {
        let list: Vec<String> = walls(&folder).into_iter().filter(|w| w.1 && (w.0 == now || !bad.contains(&w.0))).map(|w| w.0).collect();
        let next = smooth_core::live::beside(&list, &now, step).cloned().unwrap_or_else(|| now.clone());
        link.send(Msg::FilmFollows(on, now, next));
    });
}
/// The one after `now`, or after the picture of Windows.
pub fn next_wall(link: &Link, folder: String, now: Option<String>, monitor: isize) {
    let link = link.clone();
    thread("next-wallpaper", move || {
        let Some(p) = os::wallpaper::after(&os::wallpaper::choices(&folder, WALLS), &now.unwrap_or_else(wallpaper_now)).cloned() else { return };
        let film = os::wallpaper::moves(&p);
        link.send(Msg::NextWall(monitor, p, film));
    });
}
pub fn pick_wall_folder(link: &Link, back: Option<isize>) {
    let link = link.clone();
    thread("wallpaper folder", move || {
        link.send(Msg::WallFolder(crate::pick::folder(), back));
    });
}
fn wallpaper_now() -> String {
    match os::wallpaper::current(0, 0) {
        os::wallpaper::Picture::File(f) => f,
        os::wallpaper::Picture::Colour(..) => String::new(),
    }
}
pub fn set_wallpaper(link: &Link, p: String, folder: String) {
    let link = link.clone();
    thread("set-wallpaper", move || {
        if os::wallpaper::set(&p) {
            let v = walls(&folder);
            link.send(Msg::Wallpapers(folder, v, p));
        }
    });
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// Where a tool can be besides the path of Windows: its own folder first, then those of the programs that install such
/// tools, and the extensions of an editor last.
fn ai_places(t: Tool, var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let at = |v: &str, rest: &str| var(v).map(|d| d.join(rest));
    let own = match t {
        Tool::Codex => at("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin"),
        Tool::Claude => at("USERPROFILE", r".local\bin"),
        Tool::Gemini => at("LOCALAPPDATA", r"agy\bin"),
        Tool::GeminiCli => None,
        Tool::Ollama => at("LOCALAPPDATA", r"Programs\Ollama"),
        Tool::LmStudio => at("USERPROFILE", r".lmstudio\bin"),
    };
    let more: Vec<Option<PathBuf>> = match t {
        Tool::Codex => vec![
            at("CODEX_INSTALL_DIR", ""),
            at("CODEX_INSTALL_DIR", "bin"),
            at("LOCALAPPDATA", r"Programs\OpenAI\Codex"),
            at("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin"),
            at("LOCALAPPDATA", r"Programs\OpenAI\Codex\resources"),
            at("ProgramFiles", r"OpenAI\Codex\bin"),
            at("ProgramFiles", r"OpenAI\Codex\resources"),
            at("LOCALAPPDATA", r"Programs\Codex\bin"),
            at("LOCALAPPDATA", r"Programs\Codex\resources"),
            at("ProgramFiles", r"Codex\bin"),
            at("ProgramFiles", r"Codex\resources"),
            at("USERPROFILE", r".codex\bin"),
        ],
        Tool::Claude => vec![
            at("USERPROFILE", r".claude\local"),
            at("USERPROFILE", r".claude\local\node_modules\.bin"),
            at("LOCALAPPDATA", r"Programs\claude-code"),
            at("LOCALAPPDATA", r"claude-code"),
            at("LOCALAPPDATA", r"Programs\Claude\resources"),
            at("ProgramFiles", r"Claude\resources"),
        ],
        Tool::Gemini => vec![
            at("USERPROFILE", r".agy\bin"),
            at("AGY_HOME", "bin"),
            at("USERPROFILE", r".antigravity\bin"),
            at("LOCALAPPDATA", r"Programs\Antigravity\bin"),
            at("LOCALAPPDATA", r"Programs\Antigravity\resources\bin"),
            at("LOCALAPPDATA", r"Programs\Google\Antigravity\bin"),
            at("ProgramFiles", r"Antigravity\bin"),
            at("ProgramFiles", r"Google\Antigravity\bin"),
        ],
        Tool::GeminiCli => vec![at("USERPROFILE", r".gemini\bin"), at("LOCALAPPDATA", r"Programs\GeminiCLI"), at("LOCALAPPDATA", r"Programs\gemini-cli")],
        Tool::Ollama => vec![at("ProgramFiles", "Ollama")],
        // It writes down where it has been moved to.
        Tool::LmStudio => vec![
            var("USERPROFILE").and_then(|d| std::fs::read_to_string(d.join(".lmstudio-home-pointer")).ok()).map(|p| PathBuf::from(p.trim()).join("bin")),
            at("USERPROFILE", r".cache\lm-studio\bin"),
            at("LOCALAPPDATA", r"Programs\LM Studio"),
            at("LOCALAPPDATA", r"Programs\LM Studio\resources\bin"),
            at("ProgramFiles", "LM Studio"),
            at("ProgramFiles", r"LM Studio\resources\bin"),
        ],
    };
    let npm_rc = |p: Option<PathBuf>| p.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|txt| npm_prefix(&txt, var));
    let npm = npm_rc(at("USERPROFILE", ".npmrc")).or_else(|| npm_rc(at("APPDATA", r"npm\etc\npmrc")));
    let npm_bin = npm.as_ref().map(|p| p.join("bin"));
    let nvm4w = var("SystemDrive").map(|d| PathBuf::from(format!("{}\\nvm4w\\nodejs", d.to_string_lossy().trim_end_matches('\\'))));
    let shared = [
        at("APPDATA", "npm"),
        npm,
        npm_bin,
        at("USERPROFILE", ".npm-global"),
        at("USERPROFILE", r".npm-global\bin"),
        at("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
        at("ProgramFiles", r"WinGet\Links"),
        at("SCOOP", "shims"),
        at("USERPROFILE", r"scoop\shims"),
        at("PNPM_HOME", ""),
        at("LOCALAPPDATA", "pnpm"),
        at("APPDATA", "pnpm"),
        at("USERPROFILE", r".bun\bin"),
        at("LOCALAPPDATA", r"Volta\bin"),
        at("USERPROFILE", r".volta\bin"),
        at("ProgramFiles", "nodejs"),
        at("ProgramFiles(x86)", "nodejs"),
        at("NPM_CONFIG_PREFIX", ""),
        at("NPM_CONFIG_PREFIX", "bin"),
        at("NVM_SYMLINK", ""),
        nvm4w,
        at("BUN_INSTALL", "bin"),
        at("VOLTA_HOME", "bin"),
        at("SCOOP_GLOBAL", "shims"),
        at("ProgramData", r"scoop\shims"),
        at("ChocolateyInstall", "bin"),
        at("ProgramData", r"chocolatey\bin"),
        at("LOCALAPPDATA", r"Yarn\bin"),
        at("LOCALAPPDATA", r"Yarn\Data\global\node_modules\.bin"),
        at("APPDATA", r"Yarn\bin"),
        at("USERPROFILE", r".yarn\bin"),
        at("LOCALAPPDATA", r"mise\shims"),
        at("APPDATA", r"fnm\aliases\default"),
        at("LOCALAPPDATA", r"fnm\aliases\default"),
        at("USERPROFILE", r".local\share\fnm\aliases\default"),
        at("USERPROFILE", r".proto\shims"),
        at("USERPROFILE", r".proto\bin"),
        at("USERPROFILE", r".asdf\shims"),
        at("USERPROFILE", r".nodenv\shims"),
        at("USERPROFILE", r".local\bin"),
        at("USERPROFILE", r".cargo\bin"),
    ];
    let mut out: Vec<PathBuf> = [own].into_iter().chain(more).chain(shared).flatten().filter(|d| d.is_absolute()).collect();
    // WinGet package directories for when a link in `WinGet\Links` wasn't created.
    let winget_prefix = match t {
        Tool::Claude => Some("Anthropic.ClaudeCode_"),
        Tool::Codex => Some("OpenAI.Codex_"),
        Tool::Gemini => Some("Google.AntigravityCLI_"),
        Tool::GeminiCli => Some("Google.GeminiCLI_"),
        Tool::Ollama => Some("Ollama.Ollama_"),
        Tool::LmStudio => Some("ElementLabs.LMStudio_"),
    };
    if let Some(prefix) = winget_prefix {
        for d in newest_in(at("LOCALAPPDATA", r"Microsoft\WinGet\Packages"), prefix) {
            out.push(d.join("bin"));
            out.push(d);
        }
    }
    // Those that keep several versions of Node side by side, the newest first.
    let versions = [
        (at("NVM_HOME", ""), ""),
        (at("APPDATA", "nvm"), ""),
        (at("LOCALAPPDATA", "nvm"), ""),
        (at("FNM_DIR", "node-versions"), "installation"),
        (at("APPDATA", r"fnm\node-versions"), "installation"),
        (at("LOCALAPPDATA", r"fnm\node-versions"), "installation"),
        (at("USERPROFILE", r".local\share\fnm\node-versions"), "installation"),
        (at("LOCALAPPDATA", r"mise\installs\node"), ""),
    ];
    for (dir, rest) in versions {
        out.extend(newest_in(dir, "v").into_iter().map(|d| d.join(rest)));
    }
    out.extend(newest_in(at("LOCALAPPDATA", "fnm_multishells"), "").into_iter().take(4));
    if t == Tool::Claude {
        // Claude Desktop bundles a native Claude Code binary (both standard Roaming and MSIX LocalCache).
        out.extend(newest_in(at("APPDATA", r"Claude\claude-code"), ""));
        for pkg in newest_in(at("LOCALAPPDATA", "Packages"), "Claude_") {
            out.extend(newest_in(Some(pkg.join(r"LocalCache\Roaming\Claude\claude-code")), ""));
            out.push(pkg.join(r"LocalCache\Local\AnthropicClaude"));
        }
    }
    if t == Tool::Codex {
        for pkg in newest_in(at("LOCALAPPDATA", "Packages"), "OpenAI.Codex_") {
            out.push(pkg.join(r"LocalCache\Local\Codex\bin"));
            out.push(pkg.join(r"LocalCache\Roaming\Codex\bin"));
        }
    }
    let ext: Option<(&str, &[&str])> = match t {
        Tool::Claude => Some(("anthropic.claude-code-", &[r"resources\native-binary"])),
        Tool::Codex => {
            #[cfg(target_arch = "aarch64")]
            let subs: &[&str] = &[r"bin\windows-aarch64", r"resources\bin\windows-aarch64", r"bin\windows-x86_64", r"resources\bin\windows-x86_64"];
            #[cfg(not(target_arch = "aarch64"))]
            let subs: &[&str] = &[r"bin\windows-x86_64", r"resources\bin\windows-x86_64", r"bin\windows-aarch64", r"resources\bin\windows-aarch64"];
            Some(("openai.chatgpt-", subs))
        }
        _ => None,
    };
    if let Some((begins, rests)) = ext {
        for editor in [".vscode", ".vscode-insiders", ".cursor", ".windsurf", ".antigravity", ".vscode-oss", ".vscodium", ".trae", ".kiro", ".positron", ".pearai"] {
            // An update leaves the old one there for a while.
            for d in newest_in(at("USERPROFILE", editor).map(|d| d.join("extensions")), begins) {
                for rest in rests {
                    out.push(d.join(rest));
                }
            }
        }
    }
    out
}
/// The folders in this one whose name begins like that, the one that changed last first.
fn newest_in(dir: Option<PathBuf>, begins: &str) -> Vec<PathBuf> {
    let Some(dir) = dir.filter(|d| d.is_absolute()) else { return vec![] };
    let begins_low = begins.to_ascii_lowercase();
    let mut all: Vec<_> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| begins_low.is_empty() || e.file_name().to_string_lossy().to_ascii_lowercase().starts_with(&begins_low)).collect();
    all.sort_by_key(|e| std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok()));
    all.into_iter().map(|e| e.path()).collect()
}
/// Where npm puts its programs, if the user has told it so (handles `~`, `${VAR}`, and `%VAR%`).
fn npm_prefix(rc: &str, var: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let raw = rc.trim_start_matches('\u{feff}').lines().find_map(|l| l.trim().strip_prefix("prefix")?.trim_start().strip_prefix('='))?.trim().trim_matches('"').trim_matches('\'');
    if raw.is_empty() {
        return None;
    }
    let expanded = if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        var("USERPROFILE")?.join(rest)
    } else if raw == "~" {
        var("USERPROFILE")?
    } else {
        // Support `${APPDATA}/npm` or `%APPDATA%\npm` style prefixes.
        let mut s = raw.to_string();
        while let Some(start) = s.find("${") {
            let Some(end_rel) = s[start + 2..].find('}') else { break };
            let name = &s[start + 2..start + 2 + end_rel];
            let Some(val) = var(name) else { break };
            s.replace_range(start..start + 2 + end_rel + 1, &val.to_string_lossy());
        }
        PathBuf::from(os::util::expand_env(&s))
    };
    Some(expanded).filter(|p| p.is_absolute())
}
fn var(name: &str) -> Option<PathBuf> {
    os::util::env_var(name).map(PathBuf::from)
}
/// True if `p` points at a desktop GUI executable (Claude Desktop, Codex Desktop, Google Gemini Desktop,
/// Antigravity IDE launcher, or `ollama app.exe`) rather than a headless CLI binary.
fn is_gui_ai(t: Tool, p: &Path) -> bool {
    let comps: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    if matches!(t, Tool::Claude | Tool::Codex | Tool::Gemini | Tool::GeminiCli) && comps.iter().any(|c| c == "windowsapps") {
        return true;
    }
    if matches!(t, Tool::Claude | Tool::Codex | Tool::Gemini | Tool::GeminiCli | Tool::Ollama) && os::child::is_windows_gui_exe(p) {
        return true;
    }
    match t {
        Tool::Claude => comps.iter().any(|c| c == "anthropicclaude"),
        Tool::Codex => {
            let n = comps.len();
            n >= 3 && comps[n - 1] == "codex.exe" && comps[n - 2] == "codex" && comps[n - 3] == "programs"
        }
        Tool::Gemini => {
            // Reject Electron IDE's `resources\app\bin\agy.cmd` launcher scripts.
            if comps.windows(3).any(|w| w[0] == "resources" && w[1] == "app" && w[2] == "bin") {
                return true;
            }
            if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")) {
                if let Some(txt) = read_small(p, 4096) {
                    if txt.contains("ELECTRON_RUN_AS_NODE") || txt.contains(r"out\cli.js") {
                        return true;
                    }
                }
            }
            false
        }
        Tool::GeminiCli => {
            let n = comps.len();
            n >= 3 && comps[n - 1] == "gemini.exe" && comps[n - 2] == "gemini" && comps[n - 3] == "google"
        }
        Tool::Ollama => p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("ollama app.exe")),
        Tool::LmStudio => false,
    }
}
/// Where the user has shown them to be.
static SHOWN: Mutex<BTreeMap<Tool, String>> = Mutex::new(BTreeMap::new());
/// Where they were found by asking Windows, which takes longer than looking into a folder.
/// Caches negative lookups (`None`) with a timestamp so non-installed tools don't re-scan the registry on every game focus.
static FOUND: Mutex<BTreeMap<Tool, (Option<PathBuf>, Instant)>> = Mutex::new(BTreeMap::new());
pub fn ai_program(t: Tool) -> Option<PathBuf> {
    // What the user says counts, for as long as it is a valid CLI binary (never a GUI or extensionless script).
    let shown =
        SHOWN.lock().unwrap().get(&t).map(PathBuf::from).filter(|p| os::child::is_executable_file(p) && p.file_name().and_then(|n| Tool::of_file(&n.to_string_lossy())) == Some(t) && !is_gui_ai(t, p));
    if shown.is_some() {
        return shown;
    }
    let accept = |p: &Path| !is_gui_ai(t, p);
    // Search `PATH` first (so user npm/pnpm/volta `.cmd` CLIs on `PATH` are never shadowed by stale IDE extension `.exe`s),
    // then fall back to well-known install/extension directories.
    let path_dirs = os::child::path();
    os::child::find_where(t.program(), &path_dirs, accept)
        .or_else(|| {
            let extra = ai_places(t, &var);
            os::child::find_where(t.program(), &extra, accept).or_else(|| {
                // Default LM Studio Windows installer puts `LM Studio.exe` under Programs\LM Studio even before `lms bootstrap`.
                (t == Tool::LmStudio).then(|| os::child::find("LM Studio", &extra)).flatten()
            })
        })
        .or_else(|| ai_elsewhere(t))
}
/// Wherever it was put: Windows knows where programs were installed and which ones run.
fn ai_elsewhere(t: Tool) -> Option<PathBuf> {
    let runs = || -> Option<PathBuf> {
        if !t.local() {
            return None;
        }
        os::child::running(&format!("{}.exe", t.program()))
            .or_else(|| (t == Tool::Ollama).then(|| os::child::running("ollama app.exe").and_then(|p| os::child::find("ollama", &[p.parent()?.to_path_buf()]))).flatten())
            .or_else(|| (t == Tool::LmStudio).then(|| os::child::running("LM Studio.exe")).flatten())
    };
    {
        let found = FOUND.lock().unwrap();
        if let Some((cached, at)) = found.get(&t) {
            match cached {
                Some(p) if os::child::is_executable_file(p) && !is_gui_ai(t, p) => return Some(p.clone()),
                None if at.elapsed() < Duration::from_secs(300) => return runs(),
                _ => {}
            }
        }
    }
    let names: &[&str] = match t {
        Tool::Codex => &["codex", "openai codex"],
        Tool::Claude => &["claude code"],
        Tool::Gemini => &["antigravity cli", "antigravity"],
        Tool::GeminiCli => &["gemini cli"],
        Tool::Ollama => &["ollama"],
        Tool::LmStudio => &["lm studio"],
    };
    let dirs: Vec<PathBuf> = names.iter().flat_map(|n| os::apps::folders_of(n)).flat_map(|d| [d.join("bin"), d.join("resources"), d]).collect();
    let accept = |p: &Path| !is_gui_ai(t, p);
    let app_path = os::apps::app_path_exe(&format!("{}.exe", t.program())).filter(|p| accept(p));
    let p = app_path.or_else(|| os::child::find_where(t.program(), &dirs, accept)).or_else(|| (t == Tool::LmStudio).then(|| os::child::find("LM Studio", &dirs)).flatten()).or_else(runs);
    FOUND.lock().unwrap().insert(t, (p.clone(), Instant::now()));
    p
}
/// True when `t` is available to answer (any local tool with a live localhost server counts even without a binary on PATH).
fn ai_available(t: Tool) -> bool {
    ai_program(t).is_some() || (t.local() && os::local::answers(port(t)))
}
/// Let the user show where one is.
pub fn ai_show(link: &Link) {
    let link = link.clone();
    thread("ai place", move || {
        if let Some(p) = crate::pick::tool() {
            link.send(Msg::AiShown(shown(Path::new(&p))));
        }
    });
}
/// What a file is that somebody has pointed at, and the program that answers.
fn shown(p: &Path) -> Option<(Tool, String)> {
    let t = Tool::of_file(&p.file_name()?.to_string_lossy())?;
    let is = p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(t.program()));
    // LM Studio answers over localhost HTTP, so picking `LM Studio.exe` directly is valid even without `lms.exe`.
    // Picking `ollama app.exe` resolves to its sibling `ollama.exe` CLI binary.
    let p = if is || t == Tool::LmStudio { p.to_path_buf() } else { os::child::find(t.program(), &[p.parent()?.to_path_buf()])? };
    // The desktop apps of Claude / Codex / Gemini are not the CLIs and would open a GUI window for every question.
    if is_gui_ai(t, &p) {
        return None;
    }
    Some((t, p.to_string_lossy().into_owned()))
}
/// The apps with a window of those who make the tools, which are easily taken for the tools themselves.
fn ai_apps(local: Option<PathBuf>) -> Vec<(Tool, &'static str)> {
    let Some(local) = local else { return vec![] };
    let packages: Vec<String> = std::fs::read_dir(local.join("Packages")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let mut out: Vec<(Tool, &'static str)> = vec![];
    for t in Tool::ALL {
        out.extend(t.apps().iter().filter(|(_, begins)| packages.iter().any(|p| p.starts_with(begins))).map(|(name, _)| (t, *name)));
    }
    // The ones that do not come from the store.
    if local.join(r"AnthropicClaude\claude.exe").is_file() && !out.iter().any(|a| a.0 == Tool::Claude) {
        out.push((Tool::Claude, "Claude"));
    }
    if (local.join(r"Programs\Codex\Codex.exe").is_file() || local.join(r"Programs\OpenAI\Codex\Codex.exe").is_file()) && !out.iter().any(|a| a.0 == Tool::Codex) {
        out.push((Tool::Codex, "Codex"));
    }
    if local.join(r"Programs\Antigravity\Antigravity.exe").is_file() && !out.iter().any(|a| a.0 == Tool::Gemini) {
        out.push((Tool::Gemini, "Antigravity"));
    }
    if local.join(r"Google\Gemini\Gemini.exe").is_file() && !out.iter().any(|a| a.0 == Tool::GeminiCli) {
        out.push((Tool::GeminiCli, "Gemini"));
    }
    out
}
static AI_TOOLS_SEQ: AtomicU64 = AtomicU64::new(0);
pub fn ai_tools(link: &Link, places: &BTreeMap<Tool, String>) {
    let link = link.clone();
    *SHOWN.lock().unwrap() = places.clone();
    let seq = AI_TOOLS_SEQ.fetch_add(1, SeqCst) + 1;
    thread("ai tools", move || {
        let tools = Tool::ALL.into_iter().filter(|t| ai_available(*t)).collect();
        let apps = ai_apps(var("LOCALAPPDATA"));
        if AI_TOOLS_SEQ.load(SeqCst) == seq {
            link.send(Msg::AiTools(tools, apps));
        }
    });
}
/// Clear the 5-minute negative discovery cache and scan again immediately (for Settings -> Look again).
pub fn ai_tools_fresh(link: &Link, places: &BTreeMap<Tool, String>) {
    FOUND.lock().unwrap().clear();
    ai_tools(link, places);
}
/// Everything somebody has to know to answer.
#[derive(Clone, Debug)]
pub struct Question {
    pub tool: Tool,
    /// For those on this computer; empty: the first there is. Nobody else answers in its place.
    pub model: String,
    pub before: Vec<Turn>,
    pub text: String,
    /// The quickest model of its maker, not the one that was chosen last in the tool itself.
    pub fast: bool,
    /// How long local models should stay warm in memory after answering.
    pub idle: smooth_core::config::LocalIdle,
    /// Keep cloud CLI (`Claude` / `Antigravity`) warm across follow-ups.
    pub warm: bool,
    /// Conversation identifier (`0` for a brand-new chat).
    pub chat_id: u64,
}
/// Where a program on this computer listens.
fn port(t: Tool) -> u16 {
    match t {
        Tool::Ollama => smooth_core::ask::ollama_port(&os::util::env_var("OLLAMA_HOST").unwrap_or_default()),
        _ => 1234,
    }
}
fn models_and_meta(leash: &Arc<os::child::Leash>, t: Tool) -> std::io::Result<(Vec<String>, Vec<smooth_core::ask::ModelMeta>)> {
    let paths: &[&str] = if t == Tool::Ollama { &["/api/tags"] } else { &["/api/v1/models", "/api/v0/models", "/v1/models"] };
    let mut last_err: Option<std::io::Error> = None;
    let mut got_valid_empty = false;
    for path in paths {
        match os::local::get_json(leash, port(t), path, Duration::from_secs(12), 1 << 20) {
            Ok(all) => {
                // Only accept as a genuine response if it parses as a JSON object with a `models` or `data` array;
                // partial/non-JSON payloads during cold start are treated as transient errors, NOT "no models"!
                let valid_schema =
                    serde_json::from_str::<serde_json::Value>(&all).ok().is_some_and(|v| v.get("models").and_then(|x| x.as_array()).is_some() || v.get("data").and_then(|x| x.as_array()).is_some());
                if !valid_schema {
                    last_err = Some(std::io::Error::from(std::io::ErrorKind::InvalidData));
                    continue;
                }
                let v = smooth_core::ask::models(t, &all);
                if !v.is_empty() {
                    let meta = smooth_core::ask::parse_model_meta(t, &all);
                    return Ok((v, meta));
                }
                got_valid_empty = true;
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }
    if got_valid_empty {
        Ok((vec![], vec![]))
    } else {
        Err(last_err.unwrap_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut)))
    }
}
/// Shared generation + cancelable leash + last warmed model name between `update_local_idle` and
/// `unload_local_models` so entering a game or clicking *Unload now* immediately aborts any in-flight warmup.
static WARM_CTRL: Mutex<(u64, Option<Arc<os::child::Leash>>, Option<String>)> = Mutex::new((0, None, None));

fn ollama_ps(leash: &Arc<os::child::Leash>) -> Option<Vec<smooth_core::ask::LiveModelUsage>> {
    if !os::local::answers(port(Tool::Ollama)) {
        return Some(Vec::new());
    }
    os::local::get_json(leash, port(Tool::Ollama), "/api/ps", Duration::from_secs(3), 1 << 19).ok().map(|all| smooth_core::ask::parse_ollama_ps(&all))
}
/// The models of those that are running anyway, plus their dynamic size metadata & live VRAM/RAM usage. Nobody is started for this.
pub fn ai_models(link: &Link) {
    let link = link.clone();
    thread("ai models", move || {
        let Some(leash) = os::child::Leash::new() else { return };
        let mut map = BTreeMap::new();
        let mut metas = BTreeMap::new();
        for t in Tool::ALL.into_iter().filter(|t| t.local() && ai_available(*t) && os::local::answers(port(*t))) {
            if let Ok((names, ms)) = models_and_meta(&leash, t) {
                map.insert(t, names);
                metas.insert(t, ms);
            }
        }
        let live = if ai_available(Tool::Ollama) { ollama_ps(&leash) } else { None };
        let vram = os::stats::gpu_vram_bytes();
        if !map.is_empty() {
            link.send(Msg::AiModels(map));
        }
        link.send(Msg::AiModelInfo(metas, live, vram, true));
    });
}
/// Immediately unload all loaded local models (Ollama AND LM Studio) from GPU VRAM / RAM
/// (e.g., when a game starts or user clicks "Unload now").
/// Cancels any in-flight warmup first and fast-paths cleanly when no local server is running.
pub fn unload_local_models(link: &Link) {
    let fallback_model = {
        let mut w = WARM_CTRL.lock().unwrap_or_else(|e| e.into_inner());
        w.0 = w.0.wrapping_add(1);
        if let Some(l) = w.1.take() {
            l.cut();
        }
        w.2.clone()
    };
    let link = link.clone();
    thread("ai unload", move || {
        let ollama_up = os::local::answers(port(Tool::Ollama));
        let lms_up = os::local::answers(port(Tool::LmStudio));
        let served = SERVED.lock().unwrap().0.is_some();
        if !ollama_up && !lms_up && !served {
            link.send(Msg::AiModelInfo(BTreeMap::new(), Some(Vec::new()), os::stats::gpu_vram_bytes(), true));
            return;
        }
        let Some(leash) = os::child::Leash::new() else { return };
        if ollama_up {
            match ollama_ps(&leash) {
                Some(loaded) => {
                    for m in loaded {
                        let body = smooth_core::ask::unload_request(&m.name);
                        let _ = os::local::talk(&leash, port(Tool::Ollama), "/api/generate", Some(&body), Duration::from_secs(5), |_| true);
                    }
                }
                None => {
                    // `/api/ps` timed out (likely mid-load): unload the last known warm model directly.
                    if let Some(model) = fallback_model.as_deref().filter(|m| !m.is_empty()) {
                        let body = smooth_core::ask::unload_request(model);
                        let _ = os::local::talk(&leash, port(Tool::Ollama), "/api/generate", Some(&body), Duration::from_secs(5), |_| true);
                    }
                }
            }
        }
        let mut metas = BTreeMap::new();
        if lms_up {
            if let Ok((_, ms)) = models_and_meta(&leash, Tool::LmStudio) {
                for m in &ms {
                    let ids: Vec<&str> = if !m.loaded_instances.is_empty() {
                        m.loaded_instances.iter().map(String::as_str).collect()
                    } else if m.loaded {
                        vec![m.name.as_str()]
                    } else {
                        vec![]
                    };
                    for inst_id in ids {
                        let body = smooth_core::ask::lm_studio_unload_request(inst_id);
                        let _ = os::local::talk(&leash, port(Tool::LmStudio), "/api/v1/models/unload", Some(&body), Duration::from_secs(5), |_| true);
                    }
                }
                if let Ok((_, refreshed)) = models_and_meta(&leash, Tool::LmStudio) {
                    metas.insert(Tool::LmStudio, refreshed);
                }
            }
        }
        // Also stop our self-spawned Ollama server if we started it.
        serve_no_more();
        let live = if os::local::answers(port(Tool::Ollama)) { ollama_ps(&leash) } else { Some(Vec::new()) };
        let vram = os::stats::gpu_vram_bytes();
        link.send(Msg::AiModelInfo(metas, live, vram, true));
    });
}

/// Apply a newly chosen `LocalIdle` timeout immediately to any currently warm Ollama models and
/// reschedule self-spawned `ollama serve` shutdown (so downgrading from `Always` to `2 minutes` takes effect!).
/// When switching to `Always` with a preferred Ollama model (`warm_model`), pre-warms it cleanly into VRAM.
pub fn update_local_idle(link: &Link, idle: smooth_core::config::LocalIdle, warm_model: Option<String>) {
    schedule_serve_idle(idle, Some(link.clone()));
    let Some(leash) = os::child::Leash::new() else { return };
    let gen = {
        let mut w = WARM_CTRL.lock().unwrap_or_else(|e| e.into_inner());
        w.0 = w.0.wrapping_add(1);
        if let Some(old) = w.1.replace(leash.clone()) {
            old.cut();
        }
        if let Some(ref m) = warm_model {
            if !m.is_empty() {
                w.2 = Some(m.clone());
            }
        }
        w.0
    };
    let leash_check = leash.clone();
    let still_current = move || !leash_check.is_cut() && WARM_CTRL.lock().unwrap_or_else(|e| e.into_inner()).0 == gen;
    let link = link.clone();
    thread("ai idle", move || {
        let mut ollama_up = os::local::answers(port(Tool::Ollama));
        if !ollama_up && idle == smooth_core::config::LocalIdle::Always {
            if let (Some(_model), Some(exe)) = (warm_model.as_deref().filter(|m| !m.is_empty()), ai_program(Tool::Ollama)) {
                if !still_current() {
                    return;
                }
                if serve(&exe).is_ok() {
                    let spawned_gen = SERVED.lock().unwrap().1;
                    let since = Instant::now();
                    while still_current() && !os::local::answers(port(Tool::Ollama)) && since.elapsed() < Duration::from_secs(15) {
                        std::thread::sleep(Duration::from_millis(150));
                    }
                    if !still_current() {
                        // Only cut the server if we still own the same generation and no `/ai` request is active.
                        let mut s = SERVED.lock().unwrap();
                        if s.1 == spawned_gen && s.2 == 0 {
                            if let Some(l) = s.0.take() {
                                l.cut();
                            }
                        }
                        return;
                    }
                    ollama_up = os::local::answers(port(Tool::Ollama));
                }
            }
        }
        if !ollama_up || !still_current() {
            return;
        }
        let loaded = ollama_ps(&leash).unwrap_or_default();
        if !still_current() {
            return;
        }
        let mut warmed_target = false;
        for m in &loaded {
            if !still_current() {
                return;
            }
            if warm_model.as_deref().is_some_and(|wm| wm.eq_ignore_ascii_case(&m.name)) {
                warmed_target = true;
            }
            let body = smooth_core::ask::keep_alive_request(&m.name, idle);
            let _ = os::local::talk(&leash, port(Tool::Ollama), "/api/generate", Some(&body), Duration::from_secs(10), |_| true);
        }
        if idle == smooth_core::config::LocalIdle::Always && !warmed_target {
            if let Some(model) = warm_model.as_deref().filter(|m| !m.is_empty()) {
                if !still_current() {
                    return;
                }
                let body = smooth_core::ask::keep_alive_request(model, idle);
                let _ = os::local::talk(&leash, port(Tool::Ollama), "/api/generate", Some(&body), Duration::from_secs(45), |_| true);
            }
        }
        if !still_current() {
            return;
        }
        let live = ollama_ps(&leash);
        let vram = os::stats::gpu_vram_bytes();
        link.send(Msg::AiModelInfo(BTreeMap::new(), live, vram, false));
    });
}
/// Ask, and pass on the answer as it comes. Nothing is told any more once the leash is cut.
pub fn ask(link: &Link, leash: Arc<os::child::Leash>, id: u64, q: Question) {
    let link = link.clone();
    thread("ask", move || {
        let mut h = Heard::default();
        let exe = ai_program(q.tool).or_else(|| (q.tool.local() && os::local::answers(port(q.tool))).then(PathBuf::new));
        let Some(exe) = exe else {
            h.end = Some(Err(Why::Other(String::new())));
            return link.send(Msg::Asked(id, h));
        };
        let end = if q.tool.local() { ask_local(&link, &leash, id, &q, &exe, &mut h) } else { ask_tool(&link, &leash, id, &q, &exe, &mut h) };
        let session = h.session.take();
        match end {
            Ok(os::child::End::Cut) => {}
            Ok(os::child::End::Late) => h.end = h.end.or(Some(Err(Why::Late))),
            Ok(os::child::End::Done(complaint)) => h.over(&complaint),
            Err(e) => h.end = h.end.or(Some(Err(Why::Other(e.to_string())))),
        }
        if !leash.is_cut() {
            link.send(Msg::Asked(id, h));
        }
        drop(leash);
        if let Some(s) = session {
            forget(q.tool, &exe, &s);
        }
    });
}
fn ask_dir() -> PathBuf {
    let dir = data_dir().join("ask");
    if std::fs::create_dir_all(&dir).is_ok() {
        return dir;
    }
    let fb = std::env::temp_dir().join("smoove-ask");
    let _ = std::fs::create_dir_all(&fb);
    fb
}
struct WarmSlot {
    tool: Tool,
    exe: PathBuf,
    model: Option<String>,
    chat_id: u64,
    session: Option<String>,
    child: os::child::WarmChild,
    last_used: Instant,
}
impl Drop for WarmSlot {
    fn drop(&mut self) {
        if let Some(s) = self.session.take() {
            let tool = self.tool;
            let exe = self.exe.clone();
            thread("ai warm clean", move || forget(tool, &exe, &s));
        }
    }
}
static WARM_CLOUD: std::sync::LazyLock<Mutex<Option<WarmSlot>>> = std::sync::LazyLock::new(|| Mutex::new(None));
static WARM_SEQ: AtomicU64 = AtomicU64::new(0);
const WARM_IDLE_TTL: Duration = Duration::from_secs(600);

/// Put any warm cloud AI session to sleep immediately (0 MB idle RAM, 0% CPU).
pub fn ai_warm_sleep(link: &Link, in_game: bool) {
    WARM_SEQ.fetch_add(1, SeqCst);
    let dropped = WARM_CLOUD.lock().unwrap_or_else(|e| e.into_inner()).take();
    if dropped.is_some() || in_game {
        link.send(Msg::WarmStatus(if in_game { crate::state::WarmStatus::PausedInGame } else { crate::state::WarmStatus::Off }));
    }
}

fn schedule_warm_reaper(link: Link, seq: u64) {
    static TX: std::sync::OnceLock<std::sync::mpsc::Sender<(Link, u64)>> = std::sync::OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(Link, u64)>();
        thread("ai warm sleep", move || {
            let mut pending: Option<(Link, u64, Instant)> = None;
            loop {
                match &pending {
                    None => match rx.recv() {
                        Ok((l, s)) => pending = Some((l, s, Instant::now() + WARM_IDLE_TTL)),
                        Err(_) => break,
                    },
                    Some((_, _, deadline)) => {
                        let wait = deadline.saturating_duration_since(Instant::now());
                        match rx.recv_timeout(wait) {
                            Ok((l, s)) => pending = Some((l, s, Instant::now() + WARM_IDLE_TTL)),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                if let Some((l, s, _)) = pending.take() {
                                    if WARM_SEQ.load(SeqCst) == s {
                                        let mut g = WARM_CLOUD.lock().unwrap_or_else(|e| e.into_inner());
                                        if g.as_ref().is_some_and(|slot| slot.last_used.elapsed() >= WARM_IDLE_TTL) {
                                            *g = None;
                                            l.send(Msg::WarmStatus(crate::state::WarmStatus::Off));
                                        }
                                    }
                                }
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }
            }
        });
        tx
    });
    let _ = tx.send((link, seq));
}

fn ask_tool(link: &Link, leash: &Arc<os::child::Leash>, id: u64, q: &Question, exe: &Path, h: &mut Heard) -> std::io::Result<os::child::End> {
    const PATIENCE: Duration = Duration::from_secs(150);
    // A folder with nothing else in it, because these tools look at the one they are in.
    let dir = ask_dir();
    if let Some((name, text)) = q.tool.rules() {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            std::fs::write(&path, text)?;
        }
    }
    let model = ai_model(q.tool, q.fast).filter(|m| !REFUSED.lock().unwrap().contains(&(q.tool, m.clone())));
    // Fast path: persistent Warm AI session for Claude & Antigravity when enabled.
    if q.warm && q.tool.supports_warm() {
        let start_seq = WARM_SEQ.load(SeqCst);
        let reuse = {
            let mut slot = WARM_CLOUD.lock().unwrap_or_else(|e| e.into_inner()).take();
            if slot.as_mut().is_some_and(|s| s.tool == q.tool && s.model == model && !q.before.is_empty() && s.chat_id == q.chat_id && s.child.is_alive()) {
                slot
            } else {
                None
            }
        };
        let (mut slot, reused) = match reuse {
            Some(s) => (Some(s), true),
            None => match os::child::WarmChild::spawn(exe, &q.tool.warm_args(model.as_deref()), &dir) {
                Ok(child) => (Some(WarmSlot { tool: q.tool, exe: exe.to_path_buf(), model: model.clone(), chat_id: q.chat_id, session: None, child, last_used: Instant::now() }), false),
                Err(_) => (None, false),
            },
        };
        if let Some(mut s) = slot.take() {
            // Reused session already holds prior turns; freshly spawned session gets the prompt context.
            let turn_text = if reused { q.text.clone() } else { smooth_core::ask::prompt(&q.before, &q.text) };
            let line = q.tool.warm_input(&turn_text);
            if let Ok(end) = s.child.send_and_read(leash, &line, PATIENCE, |l| hears(link, leash, id, q.tool, h, l)) {
                if matches!(end, os::child::End::Cut | os::child::End::Late) {
                    link.send(Msg::WarmStatus(crate::state::WarmStatus::Off));
                    return Ok(end);
                }
                if let os::child::End::Done(ref complaint) = end {
                    h.over(complaint);
                    if h.end == Some(Ok(())) {
                        if s.child.is_alive() && !leash.is_cut() && WARM_SEQ.load(SeqCst) == start_seq {
                            if let Some(sess) = h.session.take() {
                                s.session = Some(sess);
                            }
                            s.last_used = Instant::now();
                            s.chat_id = q.chat_id;
                            let seq = WARM_SEQ.fetch_add(1, SeqCst) + 1;
                            *WARM_CLOUD.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
                            link.send(Msg::WarmStatus(crate::state::WarmStatus::Warm(q.tool)));
                            schedule_warm_reaper(link.clone(), seq);
                        } else {
                            link.send(Msg::WarmStatus(crate::state::WarmStatus::Off));
                        }
                        return Ok(end);
                    }
                    if matches!(h.end, Some(Err(Why::SignedOut | Why::Limit))) {
                        link.send(Msg::WarmStatus(crate::state::WarmStatus::Off));
                        return Ok(end);
                    }
                }
            }
            // Transparent fallback: warm pipe died or refused; clear and fall through to one-shot `talk()`.
            *h = Heard::default();
            link.send(Msg::WarmStatus(crate::state::WarmStatus::Off));
        }
    }
    let input = q.tool.input(&smooth_core::ask::prompt(&q.before, &q.text));
    let talk = |model: Option<&str>, h: &mut Heard| os::child::talk(leash, exe, &q.tool.args(model), &dir, &input, PATIENCE, |l| hears(link, leash, id, q.tool, h, l));
    let Some(model) = model else { return talk(None, h) };
    let end = talk(Some(&model), h)?;
    let os::child::End::Done(complaint) = &end else { return Ok(end) };
    h.over(complaint);
    // Not every account and every version has this model. Then the tool takes the one it would have taken by itself.
    if !matches!(h.end, Some(Err(Why::Other(_)))) || !h.text.trim().is_empty() || leash.is_cut() {
        return Ok(end);
    }
    let first = std::mem::take(h);
    if let Some(s) = first.session {
        forget(q.tool, exe, &s);
    }
    let end = talk(None, h)?;
    if let os::child::End::Done(complaint) = &end {
        h.over(complaint);
        if h.end == Some(Ok(())) {
            REFUSED.lock().unwrap().push((q.tool, model));
        }
    }
    Ok(end)
}
/// Models that a tool did not want while another one answered. They are not tried again until Smoove starts anew.
static REFUSED: Mutex<Vec<(Tool, String)>> = Mutex::new(vec![]);
/// Which model a tool is told to take. `None`: the tool knows itself.
fn ai_model(t: Tool, fast: bool) -> Option<String> {
    let read = |own: &str, home: &str, file: &str| var(own).or_else(|| Some(var("USERPROFILE")?.join(home))).and_then(|d| read_small(&d.join(file), 16 << 20)).unwrap_or_default();
    if fast {
        return t.quick(&if t == Tool::Codex { read("CODEX_HOME", ".codex", "models_cache.json") } else { String::new() });
    }
    match t {
        Tool::Codex => t.own_model(&read("CODEX_HOME", ".codex", "config.toml")),
        Tool::Claude => t.own_model(&read("CLAUDE_CONFIG_DIR", ".claude", "settings.json")),
        _ => None,
    }
}
fn hears(link: &Link, leash: &os::child::Leash, id: u64, tool: Tool, h: &mut Heard, l: &str) -> bool {
    if h.line(tool, l) && h.end.is_none() && !leash.is_cut() {
        link.send(Msg::Asked(id, h.clone()));
    }
    h.end.is_none()
}
/// The Ollama that was started from here, and how many questions it was needed for. Beginning anew for every question of a talk takes
/// many seconds each time.
/// `(self_spawned_leash, generation, active_request_count, live_desired_idle)` so changing `local_idle`
/// mid-answer is always honored when the active question finishes!
static SERVED: Mutex<(Option<Arc<os::child::Leash>>, u64, usize, smooth_core::config::LocalIdle)> = Mutex::new((None, 0, 0, smooth_core::config::LocalIdle::Short));
/// It ends now. One that was running anyway is left alone.
pub fn serve_no_more() {
    if let Some(l) = SERVED.lock().unwrap().0.take() {
        l.cut();
    }
}
fn serve(exe: &Path) -> std::io::Result<()> {
    let mut s = SERVED.lock().unwrap();
    if let Some(old) = s.0.take() {
        // It does not answer any more.
        old.cut();
    }
    let l = os::child::Leash::new().ok_or_else(std::io::Error::last_os_error)?;
    l.start(exe, &["serve"])?;
    s.0 = Some(l);
    Ok(())
}
type ServeIdleReq = (u64, Option<Duration>, Option<Link>);
/// Single cancelable idle watcher for self-spawned `ollama serve` (zero thread leak across questions).
static SERVE_IDLE_TX: std::sync::OnceLock<Sender<ServeIdleReq>> = std::sync::OnceLock::new();

fn schedule_serve_idle(idle: smooth_core::config::LocalIdle, link: Option<Link>) {
    let (now, there, busy) = {
        let mut s = SERVED.lock().unwrap();
        s.1 = s.1.wrapping_add(1);
        s.3 = idle;
        (s.1, s.0.is_some(), s.2 > 0)
    };
    if !there || busy {
        return;
    }
    let tx = SERVE_IDLE_TX.get_or_init(|| {
        let (tx, rx) = channel::<(u64, Option<Duration>, Option<Link>)>();
        thread("ollama idle", move || {
            let mut armed: Option<(u64, Instant, Option<Link>)> = None;
            loop {
                let msg = match &armed {
                    None => match rx.recv() {
                        Ok(m) => Some(m),
                        Err(_) => break,
                    },
                    Some((_, deadline, _)) => {
                        let wait = deadline.saturating_duration_since(Instant::now());
                        if wait.is_zero() {
                            None
                        } else {
                            match rx.recv_timeout(wait) {
                                Ok(m) => Some(m),
                                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                            }
                        }
                    }
                };
                if let Some((gen, dur, lnk)) = msg {
                    armed = dur.map(|d| (gen, Instant::now() + d, lnk));
                } else if let Some((gen, _, lnk)) = armed.take() {
                    let cut = {
                        let mut s = SERVED.lock().unwrap();
                        if s.1 == gen && s.2 == 0 {
                            s.0.take().map(|l| l.cut()).is_some()
                        } else {
                            false
                        }
                    };
                    if cut {
                        if let Some(l) = lnk {
                            l.send(Msg::AiModelInfo(BTreeMap::new(), Some(Vec::new()), os::stats::gpu_vram_bytes(), false));
                        }
                    }
                }
            }
        });
        tx
    });
    let _ = tx.send((now, idle.serve_idle_secs().map(Duration::from_secs), link));
}

/// Held while a question is asked. The last one to go sees to it that the server ends after `idle` elapses (or stays alive when `Always`).
struct Needed(Link);
impl Needed {
    fn new(idle: smooth_core::config::LocalIdle, link: Link) -> Needed {
        let mut s = SERVED.lock().unwrap();
        s.1 = s.1.wrapping_add(1);
        s.2 = s.2.saturating_add(1);
        s.3 = idle;
        Needed(link)
    }
}
impl Drop for Needed {
    fn drop(&mut self) {
        let latest_idle = {
            let mut s = SERVED.lock().unwrap();
            s.2 = s.2.saturating_sub(1);
            s.3
        };
        schedule_serve_idle(latest_idle, Some(self.0.clone()));
    }
}
/// Somebody on this computer. Ollama is started when it does not run, and ends after `q.idle` elapses.
fn ask_local(link: &Link, leash: &Arc<os::child::Leash>, id: u64, q: &Question, exe: &Path, h: &mut Heard) -> std::io::Result<os::child::End> {
    // Without a fast graphics card the first word takes its time.
    const PATIENCE: Duration = Duration::from_secs(300);
    let at = port(q.tool);
    let _needed = (q.tool == Tool::Ollama).then(|| Needed::new(q.idle, link.clone()));
    let mut cold_started = false;
    if !os::local::answers(at) {
        if leash.is_cut() {
            return Ok(os::child::End::Cut);
        }
        if q.tool == Tool::Ollama && !exe.as_os_str().is_empty() {
            h.stage = smooth_core::ask::Stage::Starting;
            if !leash.is_cut() {
                link.send(Msg::Asked(id, h.clone()));
            }
            serve(exe)?;
            cold_started = true;
        }
        let since = Instant::now();
        while q.tool == Tool::Ollama && !os::local::answers(at) && since.elapsed() < Duration::from_secs(20) {
            if leash.is_cut() {
                return Ok(os::child::End::Cut);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        if !os::local::answers(at) {
            h.end = Some(Err(Why::Asleep));
            return Ok(os::child::End::Done(String::new()));
        }
    }
    h.stage = smooth_core::ask::Stage::Loading;
    if !leash.is_cut() {
        link.send(Msg::Asked(id, h.clone()));
    }
    // Cold-starting Ollama/LM Studio often accepts TCP connections seconds before `/api/tags` finishes scanning
    // manifests/GPUs: retry transient startup errors cleanly instead of showing a bogus "no model found"!
    let retries = if cold_started { 6 } else { 2 };
    let mut fetched = None;
    for attempt in 0..retries {
        if leash.is_cut() {
            return Ok(os::child::End::Cut);
        }
        match models_and_meta(leash, q.tool) {
            Ok((all, metas)) => {
                if !all.is_empty() || !cold_started || attempt + 1 == retries {
                    fetched = Some((all, metas));
                    break;
                }
            }
            Err(_) if attempt + 1 < retries => {}
            Err(_) => break,
        }
        std::thread::sleep(Duration::from_millis(350));
    }
    if leash.is_cut() {
        return Ok(os::child::End::Cut);
    }
    let vram = os::stats::gpu_vram_bytes();
    let chosen_model: String = match fetched {
        Some((all, metas)) => {
            let live = if q.tool == Tool::Ollama { ollama_ps(leash) } else { None };
            if !all.is_empty() {
                link.send(Msg::AiModels([(q.tool, all.clone())].into()));
            }
            link.send(Msg::AiModelInfo([(q.tool, metas)].into(), live, vram, false));
            match all.iter().find(|m| **m == q.model) {
                Some(m) => m.clone(),
                None if q.model.is_empty() && !all.is_empty() => all[0].clone(),
                _ => {
                    h.end = Some(Err(if all.is_empty() { Why::NoModel } else { Why::Gone }));
                    return Ok(os::child::End::Done(String::new()));
                }
            }
        }
        None if !q.model.is_empty() => {
            // Model list endpoint timed out while server is busy loading weights: use the configured model directly
            // and NEVER wipe cached `ai-models.json`!
            q.model.clone()
        }
        None => {
            h.end = Some(Err(Why::Late));
            return Ok(os::child::End::Done(String::new()));
        }
    };
    if q.tool == Tool::Ollama && !chosen_model.is_empty() {
        WARM_CTRL.lock().unwrap_or_else(|e| e.into_inner()).2 = Some(chosen_model.clone());
    }
    let path = if q.tool == Tool::Ollama { "/api/chat" } else { "/v1/chat/completions" };
    let body = smooth_core::ask::request(q.tool, &chosen_model, &q.before, &q.text, q.idle);
    let end = os::local::talk(leash, at, path, Some(&body), PATIENCE, |l| hears(link, leash, id, q.tool, h, l));
    if q.tool == Tool::Ollama && !leash.is_cut() {
        let live_after = ollama_ps(leash);
        link.send(Msg::AiModelInfo(BTreeMap::new(), live_after, vram, false));
    }
    end
}
/// This one keeps a copy of every question among the user's own conversations. Only the one with this number goes.
fn forget(tool: Tool, exe: &Path, session: &str) {
    let real = session.len() == 36 && session.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let Some(leash) = os::child::Leash::new().filter(|_| real && tool == Tool::Gemini) else { return };
    let args = ["conversations", "clean", "--yes", session].map(String::from);
    let _ = os::child::talk(&leash, exe, &args, &ask_dir(), "", Duration::from_secs(20), |_| true);
}
static AI_SETUP_LEASHES: std::sync::LazyLock<Mutex<BTreeMap<Tool, Arc<os::child::Leash>>>> = std::sync::LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// Cancel any running in-app AI CLI install or browser sign-in for `tool`.
pub fn ai_setup_cancel(link: &Link, tool: Tool) {
    if let Some(leash) = AI_SETUP_LEASHES.lock().unwrap().remove(&tool) {
        leash.cut();
    }
    link.send(Msg::AiSetup(tool, None));
}

/// Read a stream splitting on either `\n` or `\r` so progress bars (`winget`/`npm`/`curl`)
/// refresh activity immediately instead of waiting for `\n`.
fn read_cr_lf_lines(mut reader: impl std::io::Read, mut on_line: impl FnMut(&str)) {
    let mut buf = [0u8; 4096];
    let mut acc = Vec::new();
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !acc.is_empty() {
                    let s = String::from_utf8_lossy(&acc);
                    on_line(&s);
                    acc.clear();
                }
            } else if acc.len() < 4096 {
                acc.push(b);
            }
        }
    }
    if !acc.is_empty() {
        let s = String::from_utf8_lossy(&acc);
        on_line(&s);
    }
}

fn is_parallels_vm() -> bool {
    Path::new(r"C:\Program Files\Parallels").is_dir() || Path::new(r"C:\Program Files (x86)\Parallels").is_dir()
}

/// Run the tool's OAuth login hidden inside a headless ConPTY, automatically capturing any OAuth URL
/// and surfacing any device code + progress inside Smoove.
fn run_hidden_login(link: &Link, leash: &Arc<os::child::Leash>, tool: Tool, places: &BTreeMap<Tool, String>) {
    use smooth_core::ask::{extract_device_code, extract_login_url, SetupPhase};

    let send = |phase: SetupPhase, pct: u8, detail: String, url: Option<String>, code: Option<String>| {
        link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase, pct, detail, url, code })));
    };

    let login_args: Vec<String> = tool.login().split_whitespace().map(String::from).collect();
    if login_args.is_empty() {
        os::util::open(tool.site());
        link.send(Msg::AiSetup(tool, None));
        return;
    }

    FOUND.lock().unwrap().remove(&tool);
    let Some(exe) = ai_program(tool) else {
        send(SetupPhase::Failed(format!("{} not found", tool.product())), 0, format!("{} not found", tool.product()), None, None);
        return;
    };

    send(SetupPhase::OpeningBrowser, 88, smooth_core::i18n::tr("Opening browser sign-in…").into(), None, None);

    let child_leash = os::child::Leash::new();
    let (child, _keep_stdin, out, err) = match os::child::spawn_hidden(&exe, &login_args, &ask_dir(), child_leash.as_ref()) {
        Ok(c) => c,
        Err(e) => {
            send(SetupPhase::Failed(e.to_string()), 0, e.to_string(), None, None);
            return;
        }
    };

    type LoginShared = Arc<Mutex<(Option<String>, Option<String>, bool)>>;
    let shared: LoginShared = Arc::new(Mutex::new((None, None, false)));
    let mut handles = Vec::new();
    let pipe_reader = |reader: std::fs::File, link: Link, shared: LoginShared| {
        std::thread::spawn(move || {
            let mut last_line = String::new();
            read_cr_lf_lines(reader, |line| {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return;
                }
                last_line = trimmed.to_string();
                let mut g = shared.lock().unwrap();
                let mut changed = false;
                if let Some(u) = extract_login_url(trimmed) {
                    if g.0.as_deref() != Some(u.as_str()) {
                        g.0 = Some(u.clone());
                        changed = true;
                    }
                    // Auto-open the OAuth URL in the user's browser once so login is 100% mouse-click only.
                    if !g.2 {
                        g.2 = true;
                        open_oauth_url(&u);
                    }
                }
                if let Some(code) = extract_device_code(trimmed) {
                    if g.1.as_deref() != Some(code.as_str()) {
                        g.1 = Some(code.clone());
                        let _ = os::clipboard::write(0, &os::clipboard::Clip::Text(code));
                        changed = true;
                    }
                }
                if changed {
                    let detail = if g.1.is_some() {
                        smooth_core::i18n::tr("Code copied. Paste it in your browser to finish signing in.").into()
                    } else {
                        smooth_core::i18n::tr("Browser opened. Click Sign in to finish.").into()
                    };
                    link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase: SetupPhase::WaitingSignIn, pct: 92, detail, url: g.0.clone(), code: g.1.clone() })));
                }
            });
            last_line
        })
    };

    handles.push(pipe_reader(out, link.clone(), shared.clone()));
    handles.push(pipe_reader(err, link.clone(), shared.clone()));

    let deadline = Instant::now() + Duration::from_secs(300);
    let status = loop {
        if leash.is_cut() {
            if let Some(cl) = &child_leash {
                cl.cut();
            }
            child.kill();
            child.wait();
            link.send(Msg::AiSetup(tool, None));
            return;
        }
        if let Some(code) = child.try_wait_code() {
            break Ok(code);
        }
        if Instant::now() >= deadline {
            if let Some(cl) = &child_leash {
                cl.cut();
            }
            child.kill();
            child.wait();
            break Err("Timed out waiting for browser sign-in".to_string());
        }
        std::thread::sleep(Duration::from_millis(250));
    };

    // Terminate any lingering grandchildren holding stdout/stderr open so `h.join()` never hangs.
    if let Some(cl) = &child_leash {
        cl.cut();
    }
    let mut tail = String::new();
    for h in handles {
        if let Ok(s) = h.join() {
            if !s.is_empty() {
                tail = s;
            }
        }
    }

    if leash.is_cut() {
        link.send(Msg::AiSetup(tool, None));
        return;
    }

    match status {
        Ok(0) => {
            clear_limit_cache(tool);
            ai_tools_fresh(link, places);
            send(SetupPhase::Done, 100, smooth_core::i18n::tr("Signed in and ready!").into(), None, None);
            std::thread::sleep(Duration::from_secs(3));
            if !leash.is_cut() {
                link.send(Msg::AiSetup(tool, None));
            }
        }
        Ok(_) => {
            let msg = if tail.is_empty() { smooth_core::i18n::tr("Sign-in did not complete").into() } else { tail };
            let (url, code, _) = shared.lock().unwrap().clone();
            send(SetupPhase::Failed(msg.clone()), 0, msg, url, code);
        }
        Err(msg) => {
            let (url, code, _) = shared.lock().unwrap().clone();
            send(SetupPhase::Failed(msg.clone()), 0, msg, url, code);
        }
    }
}

/// Open an OAuth login URL; on Parallels VMs (where the default browser often routes to macOS and
/// breaks `localhost` callbacks), prefer Windows' own Edge browser directly when installed.
pub fn open_oauth_url(url: &str) {
    if is_parallels_vm() {
        for edge in [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"] {
            if Path::new(edge).is_file() && std::process::Command::new(edge).arg(url).spawn().is_ok() {
                return;
            }
        }
    }
    os::util::open(url);
}

/// Sign in to a tool directly via browser OAuth with in-app progress (no PowerShell popup).
pub fn ai_login(link: &Link, tool: Tool, places: &BTreeMap<Tool, String>) {
    let Some(leash) = os::child::Leash::new() else { return };
    if let Some(prev) = AI_SETUP_LEASHES.lock().unwrap().insert(tool, leash.clone()) {
        prev.cut();
    }
    let link = link.clone();
    let places = places.clone();
    thread("ai login", move || {
        run_hidden_login(&link, &leash, tool, &places);
        let mut map = AI_SETUP_LEASHES.lock().unwrap();
        if map.get(&tool).is_some_and(|l| Arc::ptr_eq(l, &leash)) {
            map.remove(&tool);
        }
    });
}

/// Install an official CLI assistant completely hidden inside ConPTY with real in-app progress,
/// then automatically launch browser sign-in.
pub fn ai_install(link: &Link, tool: Tool, places: &BTreeMap<Tool, String>) {
    use smooth_core::ask::{parse_install_progress, SetupPhase};

    let Some(script) = tool.install_ps() else {
        os::util::open(tool.site());
        return;
    };
    let Some(leash) = os::child::Leash::new() else { return };
    if let Some(prev) = AI_SETUP_LEASHES.lock().unwrap().insert(tool, leash.clone()) {
        prev.cut();
    }
    let link = link.clone();
    let places = places.clone();
    thread("ai install", move || {
        struct SetupCleanup(Tool, Arc<os::child::Leash>);
        impl Drop for SetupCleanup {
            fn drop(&mut self) {
                let mut map = AI_SETUP_LEASHES.lock().unwrap();
                if map.get(&self.0).is_some_and(|l| Arc::ptr_eq(l, &self.1)) {
                    map.remove(&self.0);
                }
            }
        }
        let _cleanup = SetupCleanup(tool, leash.clone());

        link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase: SetupPhase::Downloading, pct: 8, detail: smooth_core::i18n::tr("Starting installer…").into(), url: None, code: None })));

        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let ps_exe = PathBuf::from(format!(r"{sys_root}\System32\WindowsPowerShell\v1.0\powershell.exe"));
        let ps_args = vec!["-NoProfile".to_string(), "-NonInteractive".to_string(), "-ExecutionPolicy".to_string(), "Bypass".to_string(), "-Command".to_string(), script.to_string()];

        let child_leash = os::child::Leash::new();
        let (child, _stdin, out, err) = match os::child::spawn_hidden(&ps_exe, &ps_args, &ask_dir(), child_leash.as_ref()) {
            Ok(c) => c,
            Err(e) => {
                let msg = e.to_string();
                link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase: SetupPhase::Failed(msg.clone()), pct: 0, detail: msg, url: None, code: None })));
                return;
            }
        };
        drop(_stdin);

        let started = Instant::now();
        let last_activity = Arc::new(AtomicU64::new(0));
        let cur_pct = Arc::new(std::sync::atomic::AtomicU8::new(15));
        let mut handles = Vec::new();
        let spawn_reader = |reader: std::fs::File, link: Link, act: Arc<AtomicU64>, pct_atom: Arc<std::sync::atomic::AtomicU8>| {
            std::thread::spawn(move || {
                let mut last_err = String::new();
                read_cr_lf_lines(reader, |line| {
                    let t = line.trim();
                    if t.is_empty() {
                        return;
                    }
                    act.store(started.elapsed().as_secs(), SeqCst);
                    if let Some((phase, pct, detail)) = parse_install_progress(t) {
                        let p = pct.min(85);
                        pct_atom.store(p, SeqCst);
                        link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase, pct: p, detail, url: None, code: None })));
                    } else {
                        last_err = t.to_string();
                        let prev = pct_atom.load(SeqCst);
                        let next = (prev + 2).min(78);
                        pct_atom.store(next, SeqCst);
                        let friendly = if next < 40 {
                            smooth_core::i18n::tr("Downloading assistant…").to_string()
                        } else if next < 70 {
                            smooth_core::i18n::tr("Installing components…").to_string()
                        } else {
                            smooth_core::i18n::tr("Finishing setup…").to_string()
                        };
                        link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase: SetupPhase::Installing, pct: next, detail: friendly, url: None, code: None })));
                    }
                });
                last_err
            })
        };
        handles.push(spawn_reader(out, link.clone(), last_activity.clone(), cur_pct.clone()));
        handles.push(spawn_reader(err, link.clone(), last_activity.clone(), cur_pct.clone()));

        let deadline = started + Duration::from_secs(300);
        let status = loop {
            if leash.is_cut() {
                if let Some(cl) = &child_leash {
                    cl.cut();
                }
                child.kill();
                child.wait();
                link.send(Msg::AiSetup(tool, None));
                return;
            }
            let idle_secs = started.elapsed().as_secs().saturating_sub(last_activity.load(SeqCst));
            if let Some(code) = child.try_wait_code() {
                break Ok(code);
            }
            if idle_secs >= 150 {
                if let Some(cl) = &child_leash {
                    cl.cut();
                }
                child.kill();
                child.wait();
                break Err("Installer stopped responding (check permissions or internet)".to_string());
            }
            if Instant::now() >= deadline {
                if let Some(cl) = &child_leash {
                    cl.cut();
                }
                child.kill();
                child.wait();
                break Err("Installer timed out".to_string());
            }
            std::thread::sleep(Duration::from_millis(200));
        };

        // Cut child_leash so any background grandchild holding pipes open cannot hang `h.join()`.
        if let Some(cl) = &child_leash {
            cl.cut();
        }
        let mut last_err = String::new();
        for h in handles {
            if let Ok(s) = h.join() {
                if !s.is_empty() {
                    last_err = s;
                }
            }
        }

        if leash.is_cut() {
            link.send(Msg::AiSetup(tool, None));
            return;
        }

        match status {
            Ok(0) => {
                ai_tools_fresh(&link, &places);
                run_hidden_login(&link, &leash, tool, &places);
            }
            Ok(_) => {
                // Re-scan in case the CLI landed outside PATH.
                ai_tools_fresh(&link, &places);
                let msg = if last_err.is_empty() { smooth_core::i18n::tr("Installation failed").into() } else { last_err };
                link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase: SetupPhase::Failed(msg.clone()), pct: 0, detail: msg, url: None, code: None })));
            }
            Err(msg) => {
                ai_tools_fresh(&link, &places);
                link.send(Msg::AiSetup(tool, Some(crate::state::AiSetupState { phase: SetupPhase::Failed(msg.clone()), pct: 0, detail: msg, url: None, code: None })));
            }
        }
    });
}
pub fn files(link: &Link, query: String, only: crate::state::Only) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        let which = only.files().unwrap_or_default();
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        let mut hits = os::files::search(&query, which, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), only, hits.clone(), hits.len() >= MAX));
        }
        if hits.len() < MAX && current() {
            hits.extend(os::files::elsewhere(&query, which, MAX - hits.len()));
            if current() {
                link.send(Msg::Files(query, only, hits, true));
            }
        }
    });
}

static FOLDER_INDEX: AtomicU64 = AtomicU64::new(0);
/// Load cached executable/shortcut index and refresh in the background when missing, stale, or forced.
pub fn index_folder_programs(link: &Link, force: bool) {
    let link = link.clone();
    let turn = FOLDER_INDEX.fetch_add(1, SeqCst) + 1;
    thread("folder-index", move || {
        let cache_path = data_dir().join("folder_index.json");
        let now = os::util::now();
        let mut stale = force;
        if !force {
            let cached: smooth_core::folder_search::IndexCache = smooth_core::store::load(&cache_path);
            if !cached.entries.is_empty() {
                let age = now.saturating_sub(cached.updated_at);
                if FOLDER_INDEX.load(SeqCst) == turn {
                    link.send(Msg::FolderIndex(cached.entries, cached.updated_at));
                }
                stale = age > 15 * 60;
            } else {
                stale = true;
            }
        }
        if stale && FOLDER_INDEX.load(SeqCst) == turn {
            let entries = os::files::index_programs();
            let updated_at = os::util::now();
            let cache = smooth_core::folder_search::IndexCache { updated_at, entries: entries.clone() };
            let _ = smooth_core::store::save(&cache_path, &cache);
            if FOLDER_INDEX.load(SeqCst) == turn {
                link.send(Msg::FolderIndex(entries, updated_at));
            }
        }
    });
}

static FOLDER_QUERY: AtomicU64 = AtomicU64::new(0);
/// Live Windows Search query for App Folders (supplemental programs in ProgramsOnly mode, or all files in AllFiles mode).
pub fn folder_search(link: &Link, query: String, mode: smooth_core::folder_search::SearchMode) {
    let link = link.clone();
    let turn = FOLDER_QUERY.fetch_add(1, SeqCst) + 1;
    thread("folder-search", move || {
        let hits = match mode {
            smooth_core::folder_search::SearchMode::ProgramsOnly => os::files::search_indexed_programs(&query, 16),
            smooth_core::folder_search::SearchMode::AllFiles => os::files::search_all_files(&query, 24),
        };
        if FOLDER_QUERY.load(SeqCst) == turn {
            link.send(Msg::FolderSearchHits(query, mode, hits));
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn towns(link: &Link, name: &str) {
    let lang = if smooth_core::i18n::french() { "fr" } else { "en" };
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language={lang}&name={}", smooth_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(Msg::Towns(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
fn read_small(p: &std::path::Path, max: u64) -> Option<String> {
    use std::io::Read;
    let f = std::fs::File::open(p).ok()?;
    if f.metadata().ok()?.len() > max {
        return None;
    }
    let mut text = String::new();
    f.take(max).read_to_string(&mut text).ok()?;
    Some(text)
}
/// Sign-in / detection state for a built-in AI limits source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthState {
    #[default]
    Unknown,
    Ready,
    NeedLogin,
    Missing,
}

/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub claude: AuthState,
    pub antigravity: AuthState,
    pub codex: AuthState,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Reads the limits from local accounts, CLI quota commands, session files, and custom sources in parallel.
/// Preserves last-known valid limits across transient rate-limits (HTTP 429) or network blips so providers never vanish,
/// and drops stale out-of-order background refreshes via `LIMITS_SEQ`.
pub fn limits(link: &Link, cfg: &smooth_core::config::Ai, force: bool) {
    static LIMITS_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = LIMITS_SEQ.fetch_add(1, SeqCst) + 1;
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let mut all: Vec<Plan> = vec![];
        let mut found = Found::default();
        let (claude_res, agy_res, codex_res, own_res) = std::thread::scope(|s| {
            let h_claude = s.spawn(|| {
                if !cfg.claude {
                    return (vec![], AuthState::Unknown);
                }
                let f = claude_file();
                let file_plan = std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?));
                let (oauth_plan, auth) = claude_live(force);
                let st = if oauth_plan.is_some() {
                    AuthState::Ready
                } else if auth == AuthState::NeedLogin && file_plan.is_none() {
                    AuthState::NeedLogin
                } else if file_plan.is_some() {
                    AuthState::Ready
                } else {
                    auth
                };
                let mut v = vec![];
                v.extend(file_plan);
                v.extend(oauth_plan);
                (v, st)
            });
            let h_agy = s.spawn(|| {
                if !cfg.antigravity {
                    return (None, AuthState::Unknown);
                }
                antigravity_live(force)
            });
            let h_codex = s.spawn(|| {
                if !cfg.codex {
                    return (vec![], AuthState::Unknown);
                }
                let local_plan = codex();
                let (api_plan, auth) = codex_live(force);
                let st = if api_plan.is_some() {
                    AuthState::Ready
                } else if auth == AuthState::NeedLogin && local_plan.is_none() {
                    AuthState::NeedLogin
                } else if local_plan.is_some() {
                    AuthState::Ready
                } else {
                    auth
                };
                let mut v = vec![];
                v.extend(local_plan);
                v.extend(api_plan);
                (v, st)
            });
            let own_handles: Vec<_> = cfg
                .sources
                .iter()
                .map(|src| {
                    s.spawn(move || match src.starts_with("https://") {
                        true => usage::own(&fetched(src, force), src, os::util::now()),
                        false => read_small(src.as_ref(), 2 << 20).map(|t| usage::own(&t, src, age(src.as_ref()).unwrap_or(0))).unwrap_or_default(),
                    })
                })
                .collect();
            let mut own_counts = Vec::with_capacity(cfg.sources.len());
            let mut own_plans = Vec::new();
            for handle in own_handles {
                let own = handle.join().unwrap_or_default();
                own_counts.push(own.len());
                own_plans.extend(own);
            }
            (
                h_claude.join().unwrap_or((vec![], AuthState::Unknown)),
                h_agy.join().unwrap_or((None, AuthState::Unknown)),
                h_codex.join().unwrap_or((vec![], AuthState::Unknown)),
                (own_plans, own_counts),
            )
        });
        found.claude = claude_res.1;
        all.extend(claude_res.0);
        found.antigravity = agy_res.1;
        all.extend(agy_res.0);
        found.codex = codex_res.1;
        all.extend(codex_res.0);
        all.extend(own_res.0);
        found.own = own_res.1;
        all = usage::merge(all);
        // Claude, Antigravity and Codex first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "claude" => 0,
            "antigravity" => 1,
            "codex" => 2,
            _ => 3 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        if LIMITS_SEQ.load(SeqCst) == seq {
            link.send(Msg::Limits(all, found));
        }
    });
}
/// A page, asked for at most every five minutes unless `force` is set (never holds mutex across blocking HTTP I/O,
/// and uses a short 15 s retry TTL for transient offline errors).
fn fetched(url: &str, force: bool) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String, bool)>> = Mutex::new(vec![]);
    if !force {
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < if k.3 { 290 } else { 15 }) {
            return k.2.clone();
        }
    }
    let res = os::web::get(url);
    let ok = res.is_ok();
    let text = res.unwrap_or_default();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone(), ok));
    text
}

/// `(fetched_at, plan, auth_state, ttl_secs, is_rate_limited)`
type LimitCache = Mutex<Option<(Instant, Option<Plan>, AuthState, u64, bool)>>;

static CLAUDE_LIMIT_CACHE: LimitCache = Mutex::new(None);
static CODEX_LIMIT_CACHE: LimitCache = Mutex::new(None);
static AGY_LIMIT_CACHE: LimitCache = Mutex::new(None);

fn clear_limit_cache(tool: Tool) {
    match tool {
        Tool::Claude => *CLAUDE_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None,
        Tool::Codex => *CODEX_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None,
        Tool::Gemini | Tool::GeminiCli => *AGY_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None,
        _ => {}
    }
}

/// Live Claude / Claude Code account limits via Anthropic's OAuth usage endpoint using the user's
/// local `.credentials.json` token (single-flight, cached 5 minutes; respects 429 backoff even on `force`).
fn claude_live(force: bool) -> (Option<Plan>, AuthState) {
    static INFLIGHT: Mutex<()> = Mutex::new(());
    let _single = INFLIGHT.lock().unwrap_or_else(|e| e.into_inner());
    let now_s = os::util::now();
    let cfg_dir = var("CLAUDE_CONFIG_DIR").or_else(|| Some(var("USERPROFILE")?.join(".claude")));
    let Some(cfg_dir) = cfg_dir else {
        return (None, AuthState::Missing);
    };
    let no_auth = || if ai_program(Tool::Claude).is_some() { AuthState::NeedLogin } else { AuthState::Missing };
    let raw = std::fs::read_to_string(cfg_dir.join(".credentials.json")).or_else(|_| std::fs::read_to_string(cfg_dir.join("credentials.json")));
    let Ok(raw) = raw else {
        return (None, no_auth());
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')) else {
        return (None, no_auth());
    };
    let Some(token) = v.pointer("/claudeAiOauth/accessToken").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) else {
        return (None, no_auth());
    };
    let has_refresh = v.pointer("/claudeAiOauth/refreshToken").and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty());
    let raw_exp = v.pointer("/claudeAiOauth/expiresAt").and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64))).unwrap_or(0);
    let expires_ms = if raw_exp > 0 && raw_exp < 10_000_000_000 { raw_exp.saturating_mul(1000) } else { raw_exp };
    let now_ms = now_s.saturating_mul(1000);
    let prev_good = {
        let guard = CLAUDE_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, plan, st, ttl, rate_limited)) = guard.as_ref() {
            if at.elapsed().as_secs() < *ttl && (!force || *rate_limited) {
                return (plan.clone(), *st);
            }
        }
        guard.as_ref().and_then(|(_, plan, _, _, _)| plan.clone())
    };
    if expires_ms > 0 && expires_ms <= now_ms {
        // Short-lived OAuth accessToken expired while refreshToken is still present: keep last known plan
        // (or Unknown after restart) instead of falsely showing "Sign in needed" to a signed-in user.
        if has_refresh {
            return (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown });
        }
        return (None, AuthState::NeedLogin);
    }
    let headers = format!("Authorization: Bearer {token}\r\nAccept: application/json\r\nanthropic-beta: oauth-2025-04-20\r\n");
    let (plan, st, ttl, rl) = match os::web::send("GET", "https://api.anthropic.com/api/oauth/usage", &headers, &[], 512 << 10, |_| {}) {
        Ok((200, body)) => match usage::claude_oauth(&String::from_utf8_lossy(&body), now_s) {
            Some(p) => (Some(p), AuthState::Ready, 300, false),
            None => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 300, false),
        },
        Ok((401, _)) => (None, AuthState::NeedLogin, 300, false),
        Ok((403, body)) => {
            let txt = String::from_utf8_lossy(&body);
            let waf = txt.trim_start().starts_with('<') || txt.contains("cloudflare") || txt.contains("Just a moment");
            if waf {
                (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 180, false)
            } else {
                (None, AuthState::NeedLogin, 300, false)
            }
        }
        Ok((429, _)) => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, if prev_good.is_some() { 300 } else { 120 }, true),
        _ => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 180, false),
    };
    *CLAUDE_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), plan.clone(), st, ttl, rl));
    (plan, st)
}

/// True when a JWT's `exp` claim is present and in the past.
fn jwt_expired(token: &str, now_s: i64) -> bool {
    let Some(payload) = token.split('.').nth(1) else { return false };
    let mut b64 = payload.replace('-', "+").replace('_', "/");
    while b64.len() % 4 != 0 {
        b64.push('=');
    }
    let Some(bytes) = smooth_core::preview::b64_decode(&b64) else { return false };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return false };
    let exp = v.get("exp").and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64))).unwrap_or(0);
    exp > 0 && exp <= now_s
}

/// Live Codex / ChatGPT limits via `https://chatgpt.com/backend-api/wham/usage` using the user's
/// local `auth.json` token (single-flight, cached 5 minutes; distinguishes WAF 403 from 401 auth failure).
fn codex_live(force: bool) -> (Option<Plan>, AuthState) {
    static INFLIGHT: Mutex<()> = Mutex::new(());
    let _single = INFLIGHT.lock().unwrap_or_else(|e| e.into_inner());
    let now_s = os::util::now();
    let base = var("CODEX_HOME").or_else(|| Some(var("USERPROFILE")?.join(".codex")));
    let Some(base) = base else {
        return (None, AuthState::Missing);
    };
    let no_auth = || if ai_program(Tool::Codex).is_some() { AuthState::NeedLogin } else { AuthState::Missing };
    let Ok(raw) = std::fs::read_to_string(base.join("auth.json")) else {
        return (None, no_auth());
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')) else {
        return (None, no_auth());
    };
    let Some(token) = v.pointer("/tokens/access_token").or_else(|| v.pointer("/access_token")).and_then(|x| x.as_str()).filter(|s| !s.is_empty()) else {
        return (None, no_auth());
    };
    let has_refresh = v.pointer("/tokens/refresh_token").or_else(|| v.pointer("/refresh_token")).and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty());
    let account_id = v.pointer("/tokens/account_id").or_else(|| v.pointer("/account_id")).and_then(|x| x.as_str()).unwrap_or("");
    let prev_good = {
        let guard = CODEX_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, plan, st, ttl, rate_limited)) = guard.as_ref() {
            if at.elapsed().as_secs() < *ttl && (!force || *rate_limited) {
                return (plan.clone(), *st);
            }
        }
        guard.as_ref().and_then(|(_, plan, _, _, _)| plan.clone())
    };
    if has_refresh && jwt_expired(token, now_s) {
        return (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown });
    }
    let mut headers = format!("Authorization: Bearer {token}\r\nAccept: application/json\r\n");
    if !account_id.is_empty() {
        headers.push_str(&format!("ChatGPT-Account-Id: {account_id}\r\n"));
    }
    let (plan, st, ttl, rl) = match os::web::send("GET", "https://chatgpt.com/backend-api/wham/usage", &headers, &[], 512 << 10, |_| {}) {
        Ok((200, body)) => match usage::codex_api(&String::from_utf8_lossy(&body), now_s) {
            Some(p) => (Some(p), AuthState::Ready, 300, false),
            None => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 300, false),
        },
        Ok((401, _)) => (None, AuthState::NeedLogin, 300, false),
        Ok((403, body)) => {
            // Cloudflare/WAF challenges return HTML on 403 — preserve last valid plan instead of wiping it to NeedLogin!
            let txt = String::from_utf8_lossy(&body);
            let is_waf = txt.trim_start().starts_with('<') || txt.to_ascii_lowercase().contains("cloudflare") || txt.contains("Just a moment");
            if is_waf {
                (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 180, true)
            } else {
                (None, AuthState::NeedLogin, 300, false)
            }
        }
        Ok((429, _)) => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, if prev_good.is_some() { 300 } else { 120 }, true),
        _ => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 180, false),
    };
    *CODEX_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), plan.clone(), st, ttl, rl));
    (plan, st)
}

/// Live Antigravity quota via `agy usage --json` (single-flight, cached 5 minutes; keeps last valid plan on transient CLI timeouts).
fn antigravity_live(force: bool) -> (Option<Plan>, AuthState) {
    static INFLIGHT: Mutex<()> = Mutex::new(());
    let _single = INFLIGHT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(exe) = ai_program(Tool::Gemini) else {
        return (None, AuthState::Missing);
    };
    let prev_good = {
        let guard = AGY_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, plan, st, ttl, rate_limited)) = guard.as_ref() {
            if at.elapsed().as_secs() < *ttl && (!force || *rate_limited) {
                return (plan.clone(), *st);
            }
        }
        guard.as_ref().and_then(|(_, plan, _, _, _)| plan.clone())
    };
    let Some(leash) = os::child::Leash::new() else {
        return (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown });
    };
    let mut out = String::new();
    let args = ["--no-server".to_string(), "usage".to_string(), "--json".to_string()];
    let end = os::child::talk(&leash, &exe, &args, &ask_dir(), "", Duration::from_secs(12), |l| {
        if out.len() + l.len() < (512 << 10) {
            out.push_str(l);
            out.push('\n');
            true
        } else {
            false
        }
    });
    let now_s = os::util::now();
    let fresh = out.lines().rev().find_map(|l| usage::antigravity(l, now_s)).or_else(|| usage::antigravity(&out, now_s));
    let (plan, st, ttl, rl) = if let Some(p) = fresh {
        (Some(p), AuthState::Ready, 300, false)
    } else {
        let complaint = match end {
            Ok(os::child::End::Done(s)) => format!("{out}\n{s}"),
            _ => out,
        };
        match Why::of(&complaint) {
            Why::SignedOut => (None, AuthState::NeedLogin, 300, false),
            Why::Limit => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 180, true),
            _ => (prev_good.clone(), if prev_good.is_some() { AuthState::Ready } else { AuthState::Unknown }, 180, false),
        }
    };
    *AGY_LIMIT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), plan.clone(), st, ttl, rl));
    (plan, st)
}

fn codex() -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    let root = var("CODEX_HOME").or_else(|| Some(var("USERPROFILE")?.join(".codex")))?.join("sessions");
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.iter().take(5).find_map(|(at, f)| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        usage::codex(&String::from_utf8_lossy(&b), *at)
    })
}

/// A place on the desktop, and the film that plays there.
pub type Spot = (i32, i32, Option<String>);
fn seen(at: &Spot, w: u32, h: u32) -> Pixels {
    let film = at.2.as_ref().and_then(|f| os::wallpaper::film_picture(f, w.max(h) * 2));
    film.map_or_else(|| os::wallpaper::pixels(&os::wallpaper::current(at.0, at.1), w, h), |p| os::wallpaper::crop(&p, w, h))
}
/// `screens`: the ones that need a blurred picture, as id, middle, width, height.
pub fn wallpaper(link: &Link, number: u64, main: Spot, screens: Vec<(isize, Spot, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = seen(&main, 320, 180);
        let accent = smooth_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, at, w, h)| {
                let mut p = seen(&at, (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(number, small, accent, blurred));
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}
/// Ask for a file, and make a sound of it.
pub fn pick_sound(link: &Link, e: smooth_core::sounds::SoundEvent) {
    let link = link.clone();
    thread("sound file", move || {
        let Some(from) = crate::pick::sound() else { return };
        // The window that asked has made this thread one of a kind that must not wait for others.
        let made = std::thread::spawn(move || os::sounds::take_in(std::path::Path::new(&from), e)).join().ok().flatten();
        link.send(Msg::OwnSound(e, made));
    });
}
pub fn pick_match_folder(link: &Link) {
    let link = link.clone();
    thread("pick match folder", move || {
        link.send(Msg::MatchFolder(crate::pick::folder()));
    });
}
pub fn choose_media_block(link: &Link) {
    let link = link.clone();
    thread("media exe", move || {
        link.send(Msg::ChosenMediaBlock(crate::pick::exe()));
    });
}
/// Let the user choose an executable, shortcut, or link to add to a custom folder.
pub fn choose_folder_item(link: &Link, folder_id: u64) {
    let link = link.clone();
    thread("folder item", move || {
        link.send(Msg::ChosenFolderItem(folder_id, crate::pick::app_or_shortcut()));
    });
}
/// Let the user choose a custom icon picture for a folder or one of its items.
pub fn choose_folder_icon(link: &Link, folder_id: u64, item_id: Option<u64>) {
    let link = link.clone();
    thread("folder icon", move || {
        link.send(Msg::ChosenFolderIcon(folder_id, item_id, crate::pick::file()));
    });
}
/// Invoke a notification body, button, or inline reply through Windows' native COM/Shell activator.
pub fn activate_note(link: &Link, req: os::notify::ActivateReq, fallback_app: String, win_id: u32) {
    let link = link.clone();
    thread("note activate", move || {
        let res = os::notify::activate(req);
        link.send(Msg::NoteActivated(fallback_app, win_id, res));
    });
}

/// Serialized Match Windows request — executed strictly in order on a single background worker
/// that coalesces burst updates so rapid toggles or accent changes never race apply vs. undo
/// and never block the UI thread on `ledger_lock()`.
#[derive(Clone, Debug)]
pub enum MatchJob {
    AccentOnly(u32),
    Sync { mw: smooth_core::config::MatchWindows, rgb: u32, dark: bool, apply_accent_now: bool },
    UndoFolders,
}

static MATCH_TX: std::sync::OnceLock<Sender<(MatchJob, Link)>> = std::sync::OnceLock::new();

pub fn send_match_job(link: &Link, job: MatchJob) {
    let tx = MATCH_TX.get_or_init(|| {
        let (tx, rx) = channel::<(MatchJob, Link)>();
        thread("match-windows", move || {
            let mut last_applied: Option<(smooth_core::config::MatchWindows, u32, bool)> = None;
            let mut last_accent_rgb: Option<u32> = None;
            while let Ok((mut job, mut lnk)) = rx.recv() {
                // Drain burst updates to coalesce onto the latest desired state:
                // keep `UndoFolders` if requested, preserve `apply_accent_now`, and NEVER let an `AccentOnly` overwrite a pending `Sync`!
                let mut had_undo_folders = matches!(job, MatchJob::UndoFolders);
                while let Ok((next_job, next_lnk)) = rx.try_recv() {
                    match (&mut job, next_job) {
                        (_, MatchJob::UndoFolders) => had_undo_folders = true,
                        (MatchJob::Sync { mw, rgb, apply_accent_now, .. }, MatchJob::AccentOnly(new_rgb)) => {
                            if mw.enabled && mw.accent {
                                *rgb = new_rgb;
                                *apply_accent_now = true;
                            }
                            lnk = next_lnk;
                        }
                        (MatchJob::Sync { apply_accent_now: old_now, .. }, MatchJob::Sync { mw, rgb, dark, apply_accent_now }) => {
                            let keep_now = *old_now || apply_accent_now;
                            job = MatchJob::Sync { mw, rgb, dark, apply_accent_now: keep_now };
                            lnk = next_lnk;
                        }
                        (_, other) => {
                            job = other;
                            lnk = next_lnk;
                        }
                    }
                }
                if had_undo_folders {
                    let _ = os::match_win::undo_folder_icons();
                }
                match job {
                    MatchJob::AccentOnly(rgb) => {
                        if last_accent_rgb != Some(rgb) && os::match_win::apply_accent(rgb) {
                            last_accent_rgb = Some(rgb);
                        }
                    }
                    MatchJob::Sync { mw, rgb, dark, apply_accent_now } => {
                        let prev = last_applied.as_ref();
                        // A1 Accent
                        if mw.enabled && mw.accent {
                            if apply_accent_now && last_accent_rgb != Some(rgb) && os::match_win::apply_accent(rgb) {
                                last_accent_rgb = Some(rgb);
                            }
                        } else if os::match_win::is_part_active(smooth_core::match_win::Part::Accent) {
                            let _ = os::match_win::undo_accent();
                            last_accent_rgb = None;
                        } else {
                            last_accent_rgb = None;
                        }
                        // A2 Theme
                        if mw.enabled && mw.theme {
                            if prev.is_none_or(|(pmw, _, pdark)| !(pmw.enabled && pmw.theme) || *pdark != dark) {
                                let _ = os::match_win::apply_theme(dark);
                            }
                        } else if os::match_win::is_part_active(smooth_core::match_win::Part::Theme) {
                            let _ = os::match_win::undo_theme();
                        }
                        // A5 Mouse pointers
                        if mw.enabled && mw.pointers {
                            if prev.is_none_or(|(pmw, prgb, pdark)| !(pmw.enabled && pmw.pointers) || *prgb != rgb || *pdark != dark) {
                                let _ = os::match_win::apply_pointers(rgb, dark);
                            }
                        } else if os::match_win::is_part_active(smooth_core::match_win::Part::Pointers) {
                            let _ = os::match_win::undo_pointers();
                        }
                        // A7 Lock screen
                        if mw.enabled && mw.lock_screen {
                            if prev.is_none_or(|(pmw, prgb, pdark)| !(pmw.enabled && pmw.lock_screen) || *prgb != rgb || *pdark != dark) {
                                let _ = os::match_win::apply_lock_screen(rgb, dark);
                            }
                        } else if os::match_win::is_part_active(smooth_core::match_win::Part::LockScreen) {
                            let _ = os::match_win::undo_lock_screen();
                        }
                        // A8 Folder icons
                        if !(mw.enabled && mw.folders) && os::match_win::is_part_active(smooth_core::match_win::Part::Folders) {
                            let _ = os::match_win::undo_folder_icons();
                        }
                        last_applied = Some((mw, rgb, dark));
                    }
                    MatchJob::UndoFolders => {}
                }
                lnk.send(Msg::MatchFolders(os::match_win::themed_folders_count()));
            }
        });
        tx
    });
    let _ = tx.send((job, link.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_and_apps_are_told_apart() {
        let home = std::env::temp_dir().join(format!("smoove-ai-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let put = |p: &str| {
            let p = home.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "").unwrap();
            p
        };
        let var = |v: &str| ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "ProgramFiles", "NVM_HOME", "FNM_DIR", "ProgramData"].contains(&v).then(|| home.join(v));
        let look = |t: Tool| os::child::find(t.program(), &ai_places(t, &var));
        let apps = || ai_apps(var("LOCALAPPDATA"));
        assert!(Tool::ALL.into_iter().all(|t| look(t).is_none()) && apps().is_empty(), "nothing is there");
        // Only the app.
        put(r"LOCALAPPDATA\Packages\Claude_abc\x");
        put(r"LOCALAPPDATA\Packages\ClaudeOther\x");
        assert_eq!((look(Tool::Claude), apps()), (None, vec![(Tool::Claude, "Claude")]));
        // Every place by itself, from the last to the first.
        let npm = home.join("own-npm");
        std::fs::create_dir_all(home.join("USERPROFILE")).unwrap();
        std::fs::write(home.join(r"USERPROFILE\.npmrc"), format!("x=1\nprefix = {}\n", npm.display())).unwrap();
        for p in [
            r"USERPROFILE\.antigravity\extensions\anthropic.claude-code-2.1.0-win32-x64\resources\native-binary\claude.exe",
            r"USERPROFILE\.cursor\extensions\anthropic.claude-code-2.1.0-win32-x64\resources\native-binary\claude.exe",
            r"USERPROFILE\.vscode\extensions\anthropic.claude-code-2.1.0-win32-x64\resources\native-binary\claude.exe",
            r"APPDATA\Claude\claude-code\2.1.0\claude.exe",
            r"LOCALAPPDATA\fnm\node-versions\v24.1.0\installation\claude.exe",
            r"FNM_DIR\node-versions\v24.1.0\installation\claude.exe",
            r"NVM_HOME\v24.1.0\claude.exe",
            r"LOCALAPPDATA\Microsoft\WinGet\Packages\Anthropic.ClaudeCode_8wekyb3d8bbwe\claude.exe",
            r"ProgramData\chocolatey\bin\claude.exe",
            r"ProgramFiles\nodejs\claude.exe",
            r"USERPROFILE\.volta\bin\claude.exe",
            r"LOCALAPPDATA\Volta\bin\claude.exe",
            r"USERPROFILE\.bun\bin\claude.exe",
            r"APPDATA\pnpm\claude.exe",
            r"LOCALAPPDATA\pnpm\claude.exe",
            r"USERPROFILE\scoop\shims\claude.exe",
            r"ProgramFiles\WinGet\Links\claude.exe",
            r"LOCALAPPDATA\Microsoft\WinGet\Links\claude.exe",
            r"USERPROFILE\.npm-global\claude.exe",
            r"own-npm\claude.exe",
            r"APPDATA\npm\claude.exe",
            r"USERPROFILE\.claude\local\claude.exe",
            r"USERPROFILE\.local\bin\claude.exe",
        ] {
            let p = put(p);
            assert_eq!(look(Tool::Claude), Some(p));
        }
        assert_eq!(look(Tool::Codex), None);
        // Codex in Antigravity IDE extension, Codex Desktop resources, and `.bat` wrapper.
        let codex_ext = put(r"USERPROFILE\.antigravity\extensions\openai.chatgpt-1.0.0\bin\windows-x86_64\codex.exe");
        assert_eq!(look(Tool::Codex), Some(codex_ext));
        let codex_desk = put(r"LOCALAPPDATA\Programs\Codex\resources\codex.exe");
        assert_eq!(look(Tool::Codex), Some(codex_desk));
        // Antigravity CLI under Programs\Antigravity\bin or .antigravity\bin.
        let agy_bin = put(r"LOCALAPPDATA\Programs\Antigravity\bin\agy.cmd");
        assert_eq!(look(Tool::Gemini), Some(agy_bin));
        let agy_user = put(r"USERPROFILE\.antigravity\bin\agy.cmd");
        assert_eq!(look(Tool::Gemini), Some(agy_user));
        // Claude & Codex GUI apps in WindowsApps/AnthropicClaude/Programs\Codex are skipped by `find_where(..., !is_gui_ai)`.
        let fake_gui = put(r"LOCALAPPDATA\Microsoft\WindowsApps\claude.exe");
        let real_cli = put(r"USERPROFILE\custom-cli\claude.bat");
        assert_eq!(os::child::find_where("claude", &[fake_gui.parent().unwrap().to_path_buf(), real_cli.parent().unwrap().to_path_buf()], |p| !is_gui_ai(Tool::Claude, p)), Some(real_cli));
        let fake_codex_gui = put(r"LOCALAPPDATA\Programs\Codex\Codex.exe");
        assert!(is_gui_ai(Tool::Codex, &fake_codex_gui));
        let real_codex_res = put(r"LOCALAPPDATA\Programs\Codex\resources\codex.exe");
        assert!(!is_gui_ai(Tool::Codex, &real_codex_res));
        // `.npmrc` supports `~` and `${VAR}` expansion.
        assert_eq!(npm_prefix("prefix=~/.npm-custom\n", &var), Some(home.join(r"USERPROFILE\.npm-custom")));
        assert_eq!(npm_prefix("prefix=${APPDATA}/npm-alt\n", &var), Some(home.join(r"APPDATA\npm-alt")));
        put(r"LOCALAPPDATA\Packages\OpenAI.ChatGPT-Desktop_x\y");
        assert_eq!(apps(), [(Tool::Codex, "ChatGPT"), (Tool::Claude, "Claude")]);
        // Moved, and it says where to.
        let lms = put(r"elsewhere\bin\lms.exe");
        std::fs::write(home.join(r"USERPROFILE\.lmstudio-home-pointer"), format!("{}\n", home.join("elsewhere").display())).unwrap();
        assert_eq!(look(Tool::LmStudio), Some(lms));
        // Shown by the user: the tool itself, or the app next to it.
        let (app, tool) = (put(r"D\Ollama\ollama app.exe"), put(r"D\Ollama\ollama.exe"));
        let at = Some((Tool::Ollama, tool.to_string_lossy().into_owned()));
        assert_eq!((shown(&app), shown(&tool)), (at.clone(), at));
        let lms_app = put(r"E\LM Studio.exe");
        assert_eq!((shown(&put(r"AnthropicClaude\claude.exe")), shown(&put("other.exe")), shown(&lms_app)), (None, None, Some((Tool::LmStudio, lms_app.to_string_lossy().into_owned()))));
        let _ = std::fs::remove_dir_all(&home);
    }
}
