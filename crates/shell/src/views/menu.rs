//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use crate::views::settings;
use smooth_compose::painter::Shared;
use smooth_compose::Bitmap;
use smooth_core::config::{Island, NotesPlace, Units};
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::shell_verbs::{is_runnable_as_admin, is_shortcut};
use smooth_core::stash::StashKind;
use smooth_platform::media::Cmd;
use std::rc::Rc;

struct Item {
    glyph: char,
    /// Optional real full-color app/file icon (used for third-party shell verbs, Open with, Send to bar, Desktop icons).
    icon: Option<Rc<Bitmap>>,
    label: String,
    act: Act,
    bad: bool,
    /// It cannot be done right now, and is only there so that the others keep their places.
    off: bool,
    /// Show a subtle right chevron indicating this opens a morphing submenu.
    sub: bool,
    /// Optional compact inline action buttons on the right of the row: `(glyph, label, act, accent)`.
    extra: Vec<(char, &'static str, Act, bool)>,
}
impl Item {
    fn new(glyph: char, label: impl Into<String>, act: Act) -> Self {
        Self { glyph, icon: None, label: label.into(), act, bad: false, off: false, sub: false, extra: vec![] }
    }
    fn with_icon(glyph: char, icon: Option<Rc<Bitmap>>, label: impl Into<String>, act: Act) -> Self {
        Self { glyph, icon, label: label.into(), act, bad: false, off: false, sub: false, extra: vec![] }
    }
}
const ROW: f32 = 34.0;
const HEAD_ROW: f32 = 24.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Marks a subtle section heading inside a menu (e.g. *Most visited*, *Recently closed*).
const HEADER: char = '\u{200b}';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
/// The menu for a click on the main pill: about the notification or the picture it shows, or about what it does.
pub fn main_pill(st: &State) -> Menu {
    match st.pill() {
        Pill::Toast => st.pill_toast().map_or(Menu::Main(Pill::Idle), |t| if t.note.uid != 0 { Menu::Note(t.note.uid) } else { Menu::Toast(t.seq) }),
        Pill::Shot => st.shot.filter(|s| st.stash.items.iter().any(|i| i.id == s.id)).map_or(Menu::Main(Pill::Idle), |s| Menu::Stash(s.id)),
        p => Menu::Main(p),
    }
}
/// Countries have a name in every language.
fn tr_place(s: &str) -> &str {
    smooth_core::vpn::COUNTRIES.iter().find(|c| c.1 == s).map_or(s, |c| tr(c.1))
}
/// The menu of a pill on the bar, for every place on it that has none of its own.
pub fn of(st: &State, i: Island, on: isize) -> Menu {
    match i {
        Island::Pill => main_pill(st),
        Island::Status => Menu::Quick,
        Island::Folders => super::bar::only_folder(st, on).map_or(Menu::FoldersBar, |f| Menu::Folder(f.id)),
        i => Menu::Pill(i),
    }
}
/// A line only stands between two things.
/// Something about the bar of the screen the menu is on.
fn change(st: &State, on: isize, f: impl Fn(&mut smooth_core::config::Face) + 'static) -> Act {
    let name = st.screen_name(on).to_string();
    Act::Set(Rc::new(move |c| f(c.bar.on_mut(&name))))
}
fn items(st: &State, m: &Menu, on: isize) -> Vec<Option<Item>> {
    let mut v: Vec<Option<Item>> = vec![];
    for i in all(st, m, on) {
        if i.is_some() || v.last().is_some_and(|l| l.is_some()) {
            v.push(i);
        }
    }
    if v.last().is_some_and(|l| l.is_none()) {
        v.pop();
    }
    v
}
fn all(st: &State, m: &Menu, on: isize) -> Vec<Option<Item>> {
    let page = |label: &str, p| Some(Item::new(g::SETTINGS, label, Act::Open(What::Settings(p))));
    let setting = |label: &str, p, section: &'static str| Some(Item::new(g::SETTINGS, label, Act::OpenSetting(p, section)));
    let focus = || Some(Item::new(g::FOCUS, format!("{} {} min", tr("Focus"), st.cfg.home.focus_minutes), Act::Focus));
    let i = |glyph, label: &str, act| Some(Item::new(glyph, label, act));
    let sub = |glyph, label: &str, menu: Menu| {
        let mut item = Item::new(glyph, label, Act::Open(What::Menu(menu)));
        item.sub = true;
        Some(item)
    };
    let back = |menu: Menu| Some(Item::new(g::BACK, tr("Back"), Act::Open(What::Menu(menu))));
    let bad = |glyph, label: &str, act| {
        let mut item = Item::new(glyph, label, act);
        item.bad = true;
        Some(item)
    };
    let bmp_row = |glyph, icon_key: Option<&str>, label: &str, act| {
        let icon = icon_key.and_then(|k| st.icon(k));
        Some(Item::with_icon(glyph, icon, label, act))
    };
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let open = t.is_some_and(|t| !t.windows.is_empty());
            let game = id.starts_with("steam:");
            let mut v = vec![];
            let jl = st.jump_list.as_ref().filter(|(aid, _)| aid == id).map(|(_, jl)| jl);
            if let Some(jl) = jl {
                if st.cfg.bar.app_recent {
                    for cat in &jl.categories {
                        if cat.items.is_empty() {
                            continue;
                        }
                        let is_folder_cat = cat.name.to_ascii_lowercase().contains("folder");
                        v.push(Some(Item::new(HEADER, cat.name.clone(), Act::None)));
                        for item in cat.items.iter().take(smooth_core::jump::MAX_CATEGORY_ITEMS) {
                            let is_web = item.args.contains("http://") || item.args.contains("https://");
                            let is_music = item.args.contains("spotify:");
                            let glyph = if is_web {
                                g::GLOBE
                            } else if is_music {
                                g::MUSIC
                            } else if is_folder_cat {
                                g::FOLDER
                            } else {
                                g::FILE
                            };
                            v.push(i(glyph, &item.name, Act::JumpTask(item.aumid.clone(), item.target.clone(), item.args.clone(), item.dir.clone())));
                        }
                        v.push(None);
                    }
                }
                let mut shown_tasks = 0usize;
                for task in jl.tasks.iter().take(smooth_core::jump::MAX_TASKS) {
                    let low = task.name.to_ascii_lowercase();
                    let glyph = if low.starts_with("new ") || low.starts_with("nouvelle ") || low.starts_with("nouveau ") { g::ADD } else { g::PLAY };
                    v.push(i(glyph, &task.name, Act::JumpTask(task.aumid.clone(), task.target.clone(), task.args.clone(), task.dir.clone())));
                    shown_tasks += 1;
                }
                if shown_tasks > 0 {
                    v.push(None);
                }
            }
            if st.cfg.bar.app_recent {
                let raw: Vec<(String, String)> = jl.map(|jl| jl.files.iter().map(|f| (f.name.clone(), f.path.clone())).collect()).unwrap_or_default();
                let pins = st.cfg.bar.app_recent_pins.get(id).map(Vec::as_slice).unwrap_or(&[]);
                let hidden = st.cfg.bar.app_recent_hidden.get(id).map(Vec::as_slice).unwrap_or(&[]);
                let files = smooth_core::jump::merge_recent(&raw, pins, hidden, smooth_core::jump::MAX_FILES);
                for (name, path, pinned) in &files {
                    // Use background-computed `is_dir` from `JumpList` (never call blocking `Path::is_dir()` on UI thread for network shares!).
                    let is_dir = jl
                        .and_then(|j| j.files.iter().find(|f| f.path.eq_ignore_ascii_case(path)).map(|f| f.is_dir))
                        .unwrap_or_else(|| !path.starts_with("\\\\") && std::path::Path::new(path).extension().is_none() && path.ends_with('\\'));
                    let glyph = if is_dir { g::FOLDER } else { g::FILE };
                    let (pin_gl, pin_lbl) = if *pinned { (g::UNPIN, tr("Unpin")) } else { (g::PIN, tr("Pin")) };
                    let mut item = Item::new(glyph, name.clone(), Act::OpenWith(id.clone(), path.clone()));
                    item.extra = vec![(pin_gl, pin_lbl, Act::AppRecentPin(id.clone(), path.clone()), *pinned), (g::CLOSE, tr("Remove"), Act::AppRecentRemove(id.clone(), path.clone()), false)];
                    v.push(Some(item));
                }
                if !files.is_empty() {
                    v.push(None);
                }
            }
            if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            } else if id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                v.push(i(g::FOLDER, tr("Open File Explorer"), Act::NewWindow(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if t.is_some_and(|t| t.windows.len() > 1) {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                let many = t.is_some_and(|t| t.windows.len() > 1);
                v.push(i(g::CLOSE, if many { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::Windows(all) => {
            use smooth_platform::wins::{allows, Allows, Command};
            let of: Vec<Allows> = all.iter().map(|h| allows(*h)).collect();
            let row = |glyph, label: &str, c: Command, may: fn(&Allows) -> bool| {
                let v: Vec<isize> = all.iter().zip(&of).filter(|(_, a)| may(a)).map(|(h, _)| *h).collect();
                let mut item = Item::new(glyph, label, if v.is_empty() { Act::None } else { Act::Command(v.clone(), c) });
                item.off = v.is_empty();
                Some(item)
            };
            if all.len() > 1 {
                let mut v = vec![row(g::WINDOW, tr("Restore all windows"), Command::Restore, |a| a.restore), row(g::MINIMIZE, tr("Minimise all windows"), Command::Minimize, |a| a.minimize), None];
                if let Some(id) = st.owner.get(&all[0]) {
                    v.push(i(g::CLOSE, tr("Close all windows"), Act::CloseApp(id.clone())));
                }
                return v;
            }
            let mut v = vec![
                row(g::WINDOW, tr("Restore"), Command::Restore, |a| a.restore),
                row(g::PLACE, tr("Move"), Command::Move, |a| a.move_),
                row(g::SWITCH, tr("Resize"), Command::Size, |a| a.size),
                row(g::MINIMIZE, tr("Minimise"), Command::Minimize, |a| a.minimize),
                row(g::SCREEN, tr("Maximise"), Command::Maximize, |a| a.maximize),
            ];
            if st.cfg.bar.stage.enabled {
                if let Some(&h) = all.first() {
                    v.push(i(g::SPACES, tr("Send to side strip"), Act::StageSplit(h)));
                }
            }
            v.extend([None, i(g::CLOSE, tr("Close"), all.first().map_or(Act::None, |h| Act::CloseWindow(*h)))]);
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::PillApp(id) => {
            let pinned = st.cfg.home.app_pins.contains(id);
            let open = st.tasks.iter().any(|t| t.id == *id && !t.windows.is_empty());
            let [run, _, _] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), if open { Act::App(id.clone()) } else { Act::Launch(id.clone()) })];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.push(if pinned { i(g::UNPIN, tr("Unpin from the pill"), Act::PillPin(id.clone())) } else { i(g::PIN, tr("Pin to the pill"), Act::PillPin(id.clone())) });
            if !pinned {
                v.push(i(g::HIDE, tr("Do not show here"), Act::PillSkip(id.clone())));
            }
            v.push(i(g::ADD, tr("Choose apps"), Act::Open(What::PillApps)));
            if open {
                v.push(None);
                let many = st.tasks.iter().any(|t| t.id == *id && t.windows.len() > 1);
                v.push(i(g::CLOSE, if many { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item::new(QUESTION, question(st, id), Act::None);
            vec![
                Some(first),
                None,
                bad(g::DELETE, tr("Deep uninstall"), Act::DeepUninstall(id.clone())),
                i(g::DELETE, tr("Standard uninstall"), Act::Uninstall(id.clone())),
                i(g::CLOSE, tr("Cancel"), Act::None),
            ]
        }
        Menu::File(path) => {
            vec![
                i(g::WINDOW, tr("Open"), Act::Url(path.clone())),
                i(g::PICTURE, tr("Preview"), Act::PreviewPath(path.clone())),
                i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())),
                i(g::PIN, tr("Add to Shelf"), Act::ShelfAddPath(path.clone())),
                i(g::COPY, tr("Copy the path"), Act::Copy(path.clone())),
            ]
        }
        Menu::Shelf(id) => {
            use smooth_core::shelf::ShelfKind;
            let Some(item) = st.shelf.items.iter().find(|i| i.id == *id) else { return vec![] };
            let path = item.path.clone();
            let mut v = match item.kind() {
                ShelfKind::File if item.of_windows() => vec![i(g::WINDOW, tr("Open"), Act::Url(path))],
                ShelfKind::File => vec![
                    i(g::WINDOW, tr("Open"), Act::Url(path.clone())),
                    i(g::PICTURE, tr("Preview"), Act::PreviewPath(path.clone())),
                    i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())),
                    i(g::COPY, tr("Copy the path"), Act::Copy(path)),
                ],
                ShelfKind::Link => vec![i(g::GLOBE, tr("Open link"), Act::Url(path.clone())), i(g::COPY, tr("Copy the link"), Act::Copy(path))],
                ShelfKind::Text => vec![i(g::COPY, tr("Copy"), Act::Copy(item.text.clone()))],
            };
            v.extend([None, bad(g::DELETE, tr("Remove from shelf"), Act::ShelfRemove(*id))]);
            v
        }
        Menu::RecentFile(path) => {
            let pinned = smooth_core::jump::is_pinned(&st.cfg.search.recent_pins, path);
            vec![
                i(g::WINDOW, tr("Open"), Act::Url(path.clone())),
                i(g::PICTURE, tr("Preview"), Act::PreviewPath(path.clone())),
                i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())),
                i(g::PIN, tr("Add to Shelf"), Act::ShelfAddPath(path.clone())),
                i(g::COPY, tr("Copy the path"), Act::Copy(path.clone())),
                None,
                i(if pinned { g::UNPIN } else { g::PIN }, if pinned { tr("Unpin") } else { tr("Pin to recent") }, Act::RecentPin(path.clone())),
                bad(g::DELETE, tr("Remove from recent"), Act::RecentRemove(path.clone())),
            ]
        }
        Menu::Talk(id) => {
            let pinned = st.talks.get(*id).is_some_and(|t| t.pinned);
            vec![
                i(g::AI, tr("Open"), Act::AskTalk(*id)),
                i(if pinned { g::UNPIN } else { g::PIN }, if pinned { tr("Unpin") } else { tr("Pin") }, Act::AskPin(*id)),
                None,
                bad(g::DELETE, tr("Delete"), Act::AskForget(*id)),
            ]
        }
        Menu::Said(t) => {
            let mut v = vec![];
            if super::start::marked(st).is_some() {
                v.push(i(g::COPY, tr("Copy"), Act::AskCopyMarked));
            }
            v.extend([i(g::COPY, tr("Copy all"), Act::AskCopyText(*t)), i(g::CHECK, tr("Select all"), Act::AskMark(*t))]);
            v
        }
        Menu::Pill(id) => {
            let tasks = || i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into()));
            let windows = |glyph, label: &str, page: &str| i(glyph, label, Act::Url(format!("ms-settings:{page}")));
            let mut v = match id {
                Island::Notifications => notes(st),
                Island::Apps => {
                    let mut v = vec![i(g::ADD, tr("Choose apps"), Act::Open(What::BarApps))];
                    if st.face(on).apps_width > 0.0 {
                        v.push(i(g::DOCK, tr("Fit to the apps"), change(st, on, |f| f.apps_width = 0.0)));
                    }
                    v.push(tasks());
                    v
                }
                Island::Memory => vec![tasks(), windows(g::APPS, tr("Startup apps"), "startupapps")],
                Island::Cpu => vec![tasks(), windows(g::POWER, tr("Power and sleep"), "powersleep")],
                Island::Disk => vec![i(g::FOLDER, tr("Open File Explorer"), Act::Url("explorer.exe".into())), windows(g::DISK, tr("Free up space"), "storagesense")],
                Island::Network => {
                    let mut v = vec![];
                    if st.net.wifi.is_some() {
                        v.push(i(g::WIFI[4], "Wi-Fi", Act::Open(What::Quick(Quick::Wifi))));
                    }
                    v.push(windows(g::GLOBE, tr("Network and internet"), "network"));
                    v
                }
                Island::Fans => vec![tasks(), i(g::RESTART, tr("All fans back to automatic"), if crate::fans::changed(&st.cfg) > 0 { Act::Fan(crate::fans::FanAct::AllAuto) } else { Act::None })],
                Island::Vpn => {
                    use crate::vpn::VpnAct;
                    let kind = st.vpn.kind(&st.cfg);
                    let mut v = vec![];
                    if let Some(kind) = kind.filter(|k| k.obeys()) {
                        let on = st.vpn.connected(&st.cfg);
                        v.push(i(if on { g::STOP } else { g::PLAY }, if on { tr("Disconnect") } else { tr("Connect") }, Act::Vpn(VpnAct::Turn)));
                        let liked: Vec<_> =
                            st.cfg.vpn.favourites.iter().filter(|f| f.kind == kind).take(6).map(|f| i(g::STAR, tr_place(&f.place.name), Act::Vpn(VpnAct::Go(f.place.clone())))).collect();
                        if !liked.is_empty() {
                            v.push(None);
                            v.extend(liked);
                            v.push(None);
                        }
                    }
                    v.push(match kind {
                        Some(k) => i(g::WINDOW, &tr("Open {}").replace("{}", k.name()), Act::Vpn(VpnAct::OpenApp)),
                        None => windows(g::SHIELD, tr("VPN settings of Windows"), "network-vpn"),
                    });
                    v
                }
                Island::Ai => vec![i(g::AI, tr("Ask an AI"), Act::Open(What::Start))],
                Island::ScreenTime => vec![focus()],
                Island::Wallpaper => films(st, st.films.menu_on),
                Island::Spaces => {
                    st.spaces.iter().take(8).map(|s| i(g::SPACES, &s.name, Act::SpaceOpen(s.id))).chain([None, i(g::SAVE, tr("Save open windows…"), Act::Open(What::Widget(Island::Spaces)))]).collect()
                }
                Island::SmooveDrop => {
                    vec![
                        i(g::HOME, tr("Open inside Main Pill"), Act::OpenInMainPill(HomeTab::SmooveDrop)),
                        i(g::REFRESH, tr("Refresh nearby devices"), Act::SmooveDropRefresh),
                        i(g::QR, tr("Get mobile app (QR)"), Act::SmooveDropQr(Some(smooth_core::lanshare::StoreLink::Ios))),
                    ]
                }
                Island::Camera => vec![
                    i(g::HOME, tr("Open inside Main Pill"), Act::OpenInMainPill(HomeTab::Camera)),
                    i(g::FLIP, tr("Mirrored"), Act::CameraFlip),
                    windows(g::SETTINGS, tr("Camera privacy settings"), "privacy-webcam"),
                ],
                Island::PhoneMirror => vec![
                    i(g::HOME, tr("Open inside Main Pill"), Act::OpenInMainPill(HomeTab::Phone)),
                    i(g::PLAY, tr("Mirror now"), Act::PhoneQuickLaunch),
                    i(g::REFRESH, tr("Refresh Android devices"), Act::PhoneRefresh),
                ],
                Island::KeepAwake => {
                    let mut m = vec![
                        i(g::TIMER, tr("15 min"), Act::KeepAwakeFor(900)),
                        i(g::TIMER, tr("30 min"), Act::KeepAwakeFor(1800)),
                        i(g::TIMER, tr("1 hour"), Act::KeepAwakeFor(3600)),
                        i(g::TIMER, tr("2 hours"), Act::KeepAwakeFor(7200)),
                        i(g::PLUG[1], if st.keep_awake && st.keep_awake_until.is_none() { tr("Indefinite (On)") } else { tr("Indefinite") }, Act::KeepAwakeFor(u64::MAX)),
                    ];
                    if st.keep_awake {
                        m.push(None);
                        m.push(i(g::CLOSE, tr("Turn off Keep awake"), Act::KeepAwakeFor(0)));
                    }
                    m
                }
                Island::Shelf => {
                    vec![i(g::HOME, tr("Open inside Main Pill"), Act::OpenInMainPill(HomeTab::Shelf)), i(g::ADD, tr("Add files…"), Act::ShelfAdd), bad(g::DELETE, tr("Clear shelf"), Act::ShelfClear)]
                }
                Island::Pill | Island::Status | Island::Folders => vec![],
            };
            v.push(None);
            v.extend(match id {
                Island::Notifications => vec![setting(tr("Notification settings"), Page::Alerts, "Delivery and position")],
                Island::Apps => vec![setting(tr("App settings"), Page::Apps, "Place")],
                Island::Folders => vec![setting(tr("App folders"), Page::Apps, "Custom folders")],
                Island::Ai => vec![setting(tr("AI limits settings"), Page::Ai, "Limits on the bar")],
                Island::Wallpaper => vec![setting(tr("Wallpaper settings"), Page::Look, "Wallpaper"), setting(tr("Colours and theme"), Page::Look, "Theme")],
                Island::SmooveDrop => vec![setting(tr("SmooveDrop settings"), Page::Devices, "SmooveDrop")],
                Island::Camera => vec![setting(tr("Camera settings"), Page::Devices, "Camera Mirror")],
                Island::PhoneMirror => vec![setting(tr("Phone Mirroring settings"), Page::Devices, "Phone Mirroring")],
                Island::KeepAwake => vec![setting(tr("Keep awake settings"), Page::Tools, "Keep awake and File Shelf")],
                Island::Shelf => vec![setting(tr("File Shelf settings"), Page::Tools, "Keep awake and File Shelf")],
                Island::Network => vec![setting(tr("Network settings"), Page::Tools, "Network display")],
                Island::Fans => vec![setting(tr("Temperature settings"), Page::Tools, "Temperatures and fans")],
                Island::Vpn => vec![setting(tr("VPN settings"), Page::Tools, "VPN")],
                Island::Spaces => vec![setting(tr("Workspace settings"), Page::Windows, "Workspaces")],
                Island::Memory | Island::Cpu | Island::Disk | Island::ScreenTime => vec![setting(tr("Bar settings"), Page::Bar, "What is on it")],
                _ => vec![],
            });
            v.push(i(g::LOCK, if st.cfg.bar.locked { tr("Unlock pills") } else { tr("Lock pills") }, Act::Set(Rc::new(|c| c.bar.locked ^= true))));
            if id.info() {
                let id = *id;
                v.push(i(g::SWITCH, tr("Switch pill…"), Act::Open(What::Menu(Menu::SwitchPill(id)))));
                v.push(i(g::HIDE, tr("Take off the bar"), change(st, on, move |f| f.order.retain(|x| *x != id))));
            }
            v
        }
        Menu::Folded => vec![i(g::UP, tr("Show the bar"), Act::Fold), None, setting(tr("Bar settings"), Page::Bar, "Hiding")],
        Menu::Main(shown) => {
            let mut v = match shown {
                Pill::Media => st.track.as_ref().map_or(vec![], |t| {
                    let mut v = vec![if t.playing { i(g::PAUSE, tr("Pause"), Act::Media(Cmd::Toggle)) } else { i(g::PLAY, tr("Play"), Act::Media(Cmd::Toggle)) }];
                    if t.can_next {
                        v.push(i(g::NEXT, tr("Next"), Act::Media(Cmd::Next)));
                    }
                    if t.can_prev {
                        v.push(i(g::PREV, tr("Previous"), Act::Media(Cmd::Prev)));
                    }
                    v.extend([None, i(g::MUSIC, &tr("Open {}").replace("{}", &st.media_name(&t.app)), Act::Player)]);
                    v
                }),
                Pill::Timer => st.timer.as_ref().map_or(vec![], |t| {
                    let go = if t.paused.is_some() { i(g::PLAY, tr("Resume"), Act::TimerPause) } else { i(g::PAUSE, tr("Pause"), Act::TimerPause) };
                    vec![go, i(g::STOP, tr("End"), Act::TimerStop)]
                }),
                Pill::Shutdown => vec![i(g::TIMER, tr("Change the time…"), Act::Open(What::Shutdown)), i(g::CLOSE, tr("Cancel the shutdown"), Act::ShutdownStop)],
                Pill::Volume | Pill::Lock => vec![mute(st), i(g::SPEAKER, tr("Sound"), Act::Open(What::Quick(Quick::Sound)))],
                Pill::Code => vec![i(g::COPY, tr("Copy"), Act::CopyCode)],
                Pill::Next(_) => vec![i(g::CALENDAR, tr("Calendar"), Act::Open(What::Home)), setting(tr("Weather and calendars"), Page::Feeds, "Calendars")],
                Pill::Idle | Pill::Toast | Pill::Shot => vec![i(g::SEARCH, tr("Search or ask an AI"), Act::Open(What::Start)), i(g::PASTE, tr("Clipboard"), Act::Open(What::Clips)), focus()],
            };
            v.extend([None, setting(tr("Pill settings"), Page::Bar, "Pill")]);
            if st.floating(on) {
                v.push(i(g::HIDE, tr("Hide the bar"), Act::Fold));
            }
            v
        }
        Menu::Toast(seq) => vec![i(g::CLOSE, tr("Dismiss"), Act::ToastDismiss(*seq))],
        Menu::Weather => {
            let (unit, label) = if st.cfg.weather.units == Units::Celsius { (Units::Fahrenheit, tr("Show in °F")) } else { (Units::Celsius, tr("Show in °C")) };
            vec![
                i(g::SUN, label, Act::Set(Rc::new(move |c| c.weather.units = unit))),
                i(g::PLACE, tr("Another town…"), Act::OpenSetting(Page::Feeds, "Weather")),
                None,
                i(g::HIDE, tr("Hide from the bar"), Act::Set(Rc::new(|c| c.weather.show_on_bar = false))),
            ]
        }
        Menu::Quick => {
            let mut v = vec![mute(st), i(g::SPEAKER, tr("Sound"), Act::Open(What::Quick(Quick::Sound)))];
            if st.net.wifi.is_some() {
                v.push(i(g::WIFI[4], "Wi-Fi", Act::Open(What::Quick(Quick::Wifi))));
            }
            if st.net.bluetooth.is_some() {
                v.push(i(g::BLUETOOTH, "Bluetooth", Act::Open(What::Quick(Quick::Bluetooth))));
            }
            v.extend([None, i(g::GLOBE, tr("Network and internet"), Act::Url("ms-settings:network".into()))]);
            if st.battery.is_some() {
                v.push(i(g::POWER, tr("Power and sleep"), Act::Url("ms-settings:powersleep".into())));
            }
            v
        }
        Menu::Keyboard => {
            let active = smooth_core::kbd::active(&st.kbd_layouts, st.kbd_current).map(|l| l.hkl);
            st.kbd_layouts
                .iter()
                .map(|l| {
                    let on = active == Some(l.hkl);
                    let label = smooth_core::kbd::list_label(l, &st.kbd_layouts);
                    i(if on { g::CHECK } else { g::GLOBE }, &label, if on { Act::None } else { Act::Keyboard(l.hkl) })
                })
                .collect()
        }
        Menu::Clock => {
            let cal = if st.cfg.general.clock_calendar { What::Calendar } else { What::Home };
            let mut v = vec![i(g::CALENDAR, tr("Calendar"), Act::Open(cal)), i(g::TIMER, &format!("{} 5 min", tr("Timer")), Act::Timer(5 * 60)), focus(), None];
            // Without a pill of their own, notifications are in the panel behind the clock.
            if st.cfg.alerts.center == NotesPlace::Home {
                v.extend(notes(st));
                v.push(None);
            }
            v.extend([i(g::CLOCK, tr("Date and time"), Act::Url("ms-settings:dateandtime".into())), page(tr("Clock settings"), Page::General)]);
            v
        }
        Menu::SwitchPill(id) => {
            let name = |to: Island| match st.face(on).order.contains(&to) {
                true if to != *id => format!("{} · {}", settings::island_name(to), tr("swaps places")),
                _ => settings::island_name(to).to_string(),
            };
            Island::INFO.into_iter().map(|to| if to == *id { i(g::CHECK, &name(to), Act::None) } else { i(settings::island_icon(to), &name(to), Act::SwitchPill(*id, to)) }).collect()
        }
        Menu::Folder(id) => {
            let Some(folder) = st.folder(*id) else { return vec![] };
            let row: Vec<u64> = smooth_core::folders::inside(&st.folders, folder.parent).map(|f| f.id).collect();
            let on_bar = folder.parent == 0;
            let mut v = vec![];
            if on_bar {
                v.push(i(g::FOLDER, tr("Open folder"), Act::Open(What::FolderMenu(*id))));
            }
            v.push(i(g::EDIT, tr("Edit folder…"), Act::FolderSelect(*id)));
            v.push(i(g::PICTURE, tr("Change icon…"), Act::FolderChooseIcon(*id)));
            if !folder.icon.is_empty() {
                v.push(i(g::RESTART, tr("Reset icon"), Act::FolderIcon(*id, String::new())));
            }
            v.push(None);
            let (back, on) = if on_bar { ((g::LEFT, tr("Move left")), (g::RIGHT, tr("Move right"))) } else { ((g::UP, tr("Move up")), (g::DOWN, tr("Move down"))) };
            if row.first() != Some(id) {
                v.push(i(back.0, back.1, Act::FolderMove(*id, -1)));
            }
            if row.last() != Some(id) {
                v.push(i(on.0, on.1, Act::FolderMove(*id, 1)));
            }
            if st.folders.len() > 1 {
                v.push(i(g::FOLDER, tr("Put into…"), Act::Open(What::Menu(Menu::FolderInto(*id)))));
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete folder"), Act::FolderDelete(*id)));
            v
        }
        Menu::FolderInto(id) => {
            use smooth_core::folders::{is_within, tree};
            let Some(folder) = st.folder(*id) else { return vec![] };
            let here = |at: u64| if folder.parent == at { g::CHECK } else { g::FOLDER };
            let mut v = vec![i(if folder.parent == 0 { g::CHECK } else { g::DOCK }, tr("On the bar"), Act::FolderParent(*id, 0))];
            // More would not fit on a small screen; the others can be reached step by step.
            for (depth, f) in tree(&st.folders).into_iter().filter(|(_, f)| !is_within(&st.folders, f.id, *id)).take(16) {
                v.push(i(here(f.id), &format!("{}{}", "    ".repeat(depth.min(4)), crate::views::folders::folder_name(f)), Act::FolderParent(*id, f.id)));
            }
            v
        }
        Menu::FoldersBar => vec![i(g::FOLDER, tr("Manage folders…"), Act::Open(What::Folders)), i(g::ADD, tr("New folder"), Act::FolderCreate)],
        Menu::FolderInside(id) => {
            use smooth_core::folders::FolderLayout;
            let Some(folder) = st.folder(*id) else { return vec![] };
            let (cols, rows) = folder.grid();
            let look = match folder.layout {
                FolderLayout::List => i(g::APPS, tr("Show as icons"), Act::FolderLayout(*id, FolderLayout::Grid, cols, rows)),
                FolderLayout::Grid => i(g::TEXT, tr("Show as a list"), Act::FolderLayout(*id, FolderLayout::List, cols, rows)),
            };
            vec![i(g::EDIT, tr("Edit folder…"), Act::FolderSelect(*id)), i(g::FOLDER, tr("New folder in here"), Act::FolderCreateIn(*id)), None, look]
        }
        Menu::FolderItem(fid, iid) => {
            let Some(item) = st.folder(*fid).and_then(|f| f.items.iter().find(|x| x.id == *iid)) else { return vec![] };
            let target = &item.target;
            let is_web_or_steam = smooth_core::folders::classify_target(target) == smooth_core::folders::TargetKind::Url || target.to_ascii_lowercase().starts_with("steam:");
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::FolderLaunch(*fid, *iid, false))];
            if !is_web_or_steam {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::FolderLaunch(*fid, *iid, true)));
            }
            if target.contains(":\\") || target.starts_with("\\\\") {
                v.push(i(g::FOLDER, tr("Open file location"), Act::Reveal(target.clone())));
            } else if let Some((gl, label, act)) = search::place(st, target) {
                v.push(i(gl, label, act));
            }
            v.push(None);
            v.push(i(g::EDIT, tr("Edit…"), Act::FolderItemEdit(*fid, Some(*iid))));
            v.push(i(g::PICTURE, tr("Change icon…"), Act::FolderItemChooseIcon(*fid, *iid)));
            if !item.icon.is_empty() {
                v.push(i(g::RESTART, tr("Reset icon"), Act::FolderItemResetIcon(*fid, *iid)));
            }
            v.push(bad(g::DELETE, tr("Remove"), Act::FolderItemRemove(*fid, *iid)));
            v
        }
        Menu::WinX => {
            let mut v = vec![];
            for (gi, group) in st.winx.iter().enumerate() {
                if gi > 0 {
                    v.push(None);
                }
                for entry in group {
                    let low = entry.label.to_ascii_lowercase();
                    if low.contains("shut down") || low.contains("arrêter") || low.contains("sign out") || low.contains("déconnect") {
                        continue;
                    }
                    let glyph = if low.contains("terminal") || low.contains("powershell") || low.contains("command") {
                        g::BOLT
                    } else if low.contains("settings") || low.contains("paramètres") || low.contains("system") {
                        g::SETTINGS
                    } else if low.contains("explorer") || low.contains("explorateur") {
                        g::FOLDER
                    } else if low.contains("task manager") || low.contains("gestionnaire") {
                        g::SPEED
                    } else if low.contains("run") || low.contains("exécuter") {
                        g::PLAY
                    } else if low.contains("search") || low.contains("rechercher") {
                        g::SEARCH
                    } else {
                        g::WINDOW
                    };
                    let act = if low == "run" || low == "exécuter" {
                        Act::Open(What::Run)
                    } else if low == "desktop" || low == "bureau" {
                        Act::ShowDesktop
                    } else {
                        Act::Url(entry.path.clone())
                    };
                    v.push(i(glyph, &entry.label, act));
                }
            }
            v.push(None);
            v.push(i(g::POWER, tr("Shut down or sign out…"), Act::Open(What::Menu(Menu::Power))));
            v
        }
        Menu::Desktop => {
            let mut v = vec![
                sub(g::APPS, tr("View"), Menu::DesktopView),
                sub(g::SWITCH, tr("Sort by"), Menu::DesktopSort),
                i(g::RESTART, tr("Refresh"), Act::DesktopRefresh),
                None,
                i(g::PASTE, tr("Paste"), Act::DesktopPaste),
                sub(g::ADD, tr("New"), Menu::DesktopNew),
                None,
                i(g::SCREEN, tr("Display settings"), Act::Url("ms-settings:display".into())),
                i(g::BRUSH, tr("Personalise"), Act::Url("ms-settings:personalization".into())),
                i(g::TERMINAL, tr("Open in Terminal"), Act::Url("wt.exe".into())),
                i(g::PICTURE, tr("Next wallpaper"), Act::DesktopNextWallpaper),
                i(g::SETTINGS, tr("Smoove settings"), Act::Open(What::Settings(Page::General))),
            ];
            if !st.shell_verbs.is_empty() {
                v.push(None);
                for verb in &st.shell_verbs {
                    v.push(bmp_row(g::APPS, verb.icon_path.as_deref(), &verb.label, Act::BgInvokeVerb(verb.command.clone())));
                }
            }
            v.extend([None, i(g::MORE, tr("Show more options"), Act::ShellWindowsMenu), i(g::WINDOW, tr("Show normal Windows 11 menu"), Act::ShellWindows11Menu)]);
            v
        }
        Menu::DesktopIcon => {
            let first = st.explorer_files.first().cloned().unwrap_or_default();
            let title = std::path::Path::new(&first).file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| first.clone());
            let mut v = vec![];
            if !title.is_empty() {
                v.push(Some(Item::new(HEADER, title, Act::None)));
            }
            v.push(bmp_row(g::WINDOW, (!first.is_empty()).then_some(first.as_str()), tr("Open"), Act::FilesOpen));
            if is_runnable_as_admin(&first) {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::FilesRunAsAdmin));
            }
            if is_shortcut(&first) {
                v.push(i(g::FOLDER, tr("Open file location"), Act::FilesOpenLocation));
            }
            if !st.open_with_apps.is_empty() {
                v.push(sub(g::APPS, tr("Open with"), Menu::OpenWith));
            } else if !first.is_empty() && !std::path::Path::new(&first).is_dir() {
                v.push(i(g::APPS, tr("Open with…"), Act::FilesOpenWith));
            }
            if !st.shell_verbs.is_empty() {
                v.push(None);
                for verb in &st.shell_verbs {
                    v.push(bmp_row(g::APPS, verb.icon_path.as_deref(), &verb.label, Act::FilesInvokeVerb(verb.command.clone())));
                }
            }
            v.extend([
                None,
                i(g::COPY, tr("Copy"), Act::FilesCopy(false)),
                i(g::LINK, tr("Copy path"), Act::FilesCopyPath),
                i(g::EDIT, tr("Cut"), Act::FilesCopy(true)),
                i(g::TEXT, tr("Rename"), Act::FilesRename),
            ]);
            v.push(None);
            if is_runnable_as_admin(&first) {
                v.push(i(g::PIN, tr("Pin to the bar"), Act::FilesPinToBar));
            }
            if !first.is_empty() {
                v.push(i(g::STASH, tr("Add to Shelf"), Act::ShelfAddPath(first.clone())));
            }
            v.extend([i(g::FOLDER, tr("Compress to ZIP"), Act::FilesZip), i(g::SETTINGS, tr("Properties"), Act::FilesProperties)]);
            v.extend([
                None,
                bad(g::DELETE, tr("Move to Recycle Bin"), Act::FilesRecycle),
                None,
                i(g::MORE, tr("Show more options"), Act::ShellWindowsMenu),
                i(g::WINDOW, tr("Show normal Windows 11 menu"), Act::ShellWindows11Menu),
            ]);
            v
        }
        Menu::DesktopView => {
            use smooth_platform::shell_menu::DesktopIconSize;
            let ds = st.desktop_state;
            let mark = |on| if on { g::CHECK } else { g::APPS };
            vec![
                back(Menu::Desktop),
                None,
                i(mark(ds.icon_size >= 80), tr("Large icons"), Act::DesktopView(DesktopIconSize::Large)),
                i(mark(ds.icon_size >= 40 && ds.icon_size < 80), tr("Medium icons"), Act::DesktopView(DesktopIconSize::Medium)),
                i(mark(ds.icon_size > 0 && ds.icon_size < 40), tr("Small icons"), Act::DesktopView(DesktopIconSize::Small)),
                None,
                i(if ds.auto_arrange { g::CHECK } else { g::PLACE }, tr("Auto arrange icons"), Act::DesktopAutoArrange),
                i(if ds.show_icons { g::CHECK } else { g::HIDE }, tr("Show desktop icons"), Act::DesktopToggleIcons),
            ]
        }
        Menu::DesktopSort => {
            use smooth_platform::shell_menu::DesktopSort;
            vec![
                back(Menu::Desktop),
                None,
                i(g::SWITCH, tr("Name"), Act::DesktopSort(DesktopSort::Name)),
                i(g::SWITCH, tr("Size"), Act::DesktopSort(DesktopSort::Size)),
                i(g::SWITCH, tr("Item type"), Act::DesktopSort(DesktopSort::Type)),
                i(g::SWITCH, tr("Date modified"), Act::DesktopSort(DesktopSort::Date)),
            ]
        }
        Menu::DesktopNew => {
            use smooth_platform::shell_menu::NewItemKind;
            vec![back(Menu::Desktop), None, i(g::FOLDER, tr("New folder"), Act::DesktopNew(NewItemKind::Folder)), i(g::FILE, tr("New text document"), Act::DesktopNew(NewItemKind::TextFile))]
        }
        Menu::ExplorerFiles => {
            let single = st.explorer_files.len() == 1;
            let first = st.explorer_files.first().cloned().unwrap_or_default();
            let mut v = vec![bmp_row(g::WINDOW, (single && !first.is_empty()).then_some(first.as_str()), tr("Open"), Act::FilesOpen)];
            if single && is_runnable_as_admin(&first) {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::FilesRunAsAdmin));
            }
            if single && is_shortcut(&first) {
                v.push(i(g::FOLDER, tr("Open file location"), Act::FilesOpenLocation));
            }
            if single {
                if !st.open_with_apps.is_empty() {
                    v.push(sub(g::APPS, tr("Open with"), Menu::OpenWith));
                } else {
                    v.push(i(g::APPS, tr("Open with…"), Act::FilesOpenWith));
                }
            }
            if !st.shell_verbs.is_empty() {
                v.push(None);
                for verb in &st.shell_verbs {
                    v.push(bmp_row(g::APPS, verb.icon_path.as_deref(), &verb.label, Act::FilesInvokeVerb(verb.command.clone())));
                }
            }
            v.extend([None, i(g::COPY, tr("Copy"), Act::FilesCopy(false)), i(g::LINK, tr("Copy path"), Act::FilesCopyPath), i(g::EDIT, tr("Cut"), Act::FilesCopy(true))]);
            if single {
                v.push(i(g::TEXT, tr("Rename"), Act::FilesRename));
            }
            v.extend([None, i(g::FOLDER, tr("Compress to ZIP"), Act::FilesZip), sub(g::SEND, tr("Send to app on bar"), Menu::ExplorerSendTo)]);
            if !first.is_empty() {
                v.push(i(g::STASH, tr("Add to Shelf"), Act::ShelfAddPath(first)));
            }
            if single {
                v.push(i(g::SETTINGS, tr("Properties"), Act::FilesProperties));
            }
            v.extend([
                None,
                bad(g::DELETE, tr("Move to Recycle Bin"), Act::FilesRecycle),
                None,
                i(g::MORE, tr("Show more options"), Act::ShellWindowsMenu),
                i(g::WINDOW, tr("Show normal Windows 11 menu"), Act::ShellWindows11Menu),
            ]);
            v
        }
        Menu::ExplorerBg => {
            let mut v = vec![
                sub(g::ADD, tr("New"), Menu::ExplorerBgNew),
                i(g::PASTE, tr("Paste"), Act::BgPaste),
                i(g::RESTART, tr("Refresh"), Act::BgRefresh),
                None,
                i(g::TERMINAL, tr("Open in Terminal"), Act::BgTerminal),
                i(g::SETTINGS, tr("Properties"), Act::BgProperties),
            ];
            if !st.shell_verbs.is_empty() {
                v.push(None);
                for verb in &st.shell_verbs {
                    v.push(bmp_row(g::APPS, verb.icon_path.as_deref(), &verb.label, Act::BgInvokeVerb(verb.command.clone())));
                }
            }
            v.extend([None, i(g::MORE, tr("Show more options"), Act::ShellWindowsMenu), i(g::WINDOW, tr("Show normal Windows 11 menu"), Act::ShellWindows11Menu)]);
            v
        }
        Menu::ExplorerBgNew => {
            use smooth_platform::shell_menu::NewItemKind;
            vec![back(Menu::ExplorerBg), None, i(g::FOLDER, tr("New folder"), Act::BgNew(NewItemKind::Folder)), i(g::FILE, tr("New text document"), Act::BgNew(NewItemKind::TextFile))]
        }
        Menu::ExplorerSendTo => {
            let mut v: Vec<Option<Item>> = vec![back(Menu::ExplorerFiles), None];
            let apps: Vec<Option<Item>> = st.dock().into_iter().take(12).map(|t| bmp_row(g::WINDOW, Some(&t.id), &st.app_name(&t.id), Act::FilesSendTo(t.id.clone()))).collect();
            if apps.is_empty() {
                v.push(i(g::APPS, tr("Open"), Act::FilesOpen));
            } else {
                v.extend(apps);
            }
            v
        }
        Menu::OpenWith => {
            let parent = if st.desktop_icon_selected { Menu::DesktopIcon } else { Menu::ExplorerFiles };
            let mut v: Vec<Option<Item>> = vec![back(parent), None];
            for app in &st.open_with_apps {
                v.push(bmp_row(g::APPS, Some(&app.icon_path), &app.name, Act::FilesOpenWithCmd(app.command.clone())));
            }
            v.extend([None, i(g::APPS, tr("Choose another app…"), Act::FilesOpenWith)]);
            v
        }
        Menu::Titlebar(h) => {
            use smooth_platform::wins::{allows, Command};
            let a = allows(*h);
            let mut v = vec![];
            if a.restore {
                v.push(i(g::WINDOW, tr("Restore"), Act::Command(vec![*h], Command::Restore)));
            }
            if a.maximize {
                v.push(i(g::SCREEN, tr("Maximise"), Act::Command(vec![*h], Command::Maximize)));
            }
            if a.minimize {
                v.push(i(g::MINIMIZE, tr("Minimise"), Act::Command(vec![*h], Command::Minimize)));
            }
            v.extend([None, i(if st.titlebar_topmost { g::CHECK } else { g::PIN }, tr("Always on top"), Act::TitlebarTopmost(*h)), sub(g::COLUMNS, tr("Snap to"), Menu::TitlebarSnap(*h))]);
            if st.monitors.len() > 1 {
                v.push(sub(g::SCREEN, tr("Move to screen"), Menu::TitlebarMove(*h)));
            }
            v.extend([None, bad(g::CLOSE, tr("Close"), Act::CloseWindow(*h)), None, i(g::MORE, tr("Show more options"), Act::DesktopWindowsMenu)]);
            v
        }
        Menu::TitlebarSnap(h) => {
            use smooth_platform::shell_menu::SnapHalf;
            vec![
                back(Menu::Titlebar(*h)),
                None,
                i(g::LEFT, tr("Left half"), Act::TitlebarSnap(*h, SnapHalf::Left)),
                i(g::RIGHT, tr("Right half"), Act::TitlebarSnap(*h, SnapHalf::Right)),
                None,
                i(g::COLUMNS, tr("Top left"), Act::TitlebarSnap(*h, SnapHalf::TopLeft)),
                i(g::COLUMNS, tr("Top right"), Act::TitlebarSnap(*h, SnapHalf::TopRight)),
                i(g::COLUMNS, tr("Bottom left"), Act::TitlebarSnap(*h, SnapHalf::BottomLeft)),
                i(g::COLUMNS, tr("Bottom right"), Act::TitlebarSnap(*h, SnapHalf::BottomRight)),
            ]
        }
        Menu::TitlebarMove(h) => {
            let mut v = vec![back(Menu::Titlebar(*h)), None];
            for (idx, m) in st.monitors.iter().enumerate() {
                let name = if m.primary { format!("{} {} ({})", tr("Screen"), idx + 1, tr("Main")) } else { format!("{} {}", tr("Screen"), idx + 1) };
                v.push(i(g::SCREEN, &name, Act::TitlebarMove(*h, m.id)));
            }
            v
        }
        Menu::StageGroup(mon, gid, app_id, is_group) => {
            let mut v = vec![i(g::ADD, tr("Add to current stage"), Act::StageMerge(*mon, *gid)), i(g::MINIMIZE, tr("Minimise to bar"), Act::StageMinimizeToBar(*mon, *gid))];
            if !app_id.is_empty() {
                v.push(i(g::PIN, tr("Keep across all stages"), Act::StageExclude(app_id.clone())));
            }
            let close_lbl = if *is_group { tr("Close group") } else { tr("Close app") };
            v.extend([None, bad(g::CLOSE, close_lbl, Act::StageCloseGroup(*gid))]);
            v
        }
        Menu::Home | Menu::Power => {
            let mut v = vec![];
            if *m == Menu::Home {
                if st.update.newer().is_some() {
                    v.extend([i(g::DOWNLOAD, tr("Update Smoove"), Act::Open(What::Update)), None]);
                }
                v.extend([
                    i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                    i(g::DOCK, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                    i(g::LAMP, tr("Introduction"), Act::Open(What::Tour(0))),
                    i(g::BUG, tr("Report a bug"), Act::ReportBug),
                    None,
                    i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                    i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                    None,
                ]);
            }
            v.extend([i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)), i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep))]);
            if st.can_hibernate {
                v.push(i(g::NIGHT, tr("Hibernate"), Act::Session(Session::Hibernate)));
            }
            v.extend([i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)), None]);
            if st.update_waits {
                v.extend([i(g::DOWNLOAD, tr("Update and restart"), Act::Session(Session::UpdateRestart)), i(g::DOWNLOAD, tr("Update and shut down"), Act::Session(Session::UpdateShutDown))]);
            }
            v.extend([i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)), i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown))]);
            match &st.shutdown {
                None => v.push(i(g::TIMER, tr("Shut down in…"), Act::Open(What::Shutdown))),
                Some(s) => {
                    v.extend([i(g::TIMER, &tr("Shuts down in {}").replace("{}", &super::shutdown::left(s)), Act::Open(What::Shutdown)), i(g::CLOSE, tr("Cancel the shutdown"), Act::ShutdownStop)])
                }
            }
            if *m == Menu::Home {
                v.extend([None, i(g::CLOSE, tr("Quit Smoove"), Act::Quit)]);
            }
            v
        }
        Menu::Tray(pid, pin_key) => {
            let pinned = st.cfg.bar.pinned_tray.contains(pin_key);
            let mut v = vec![];
            if !pin_key.is_empty() {
                v.push(i(g::PIN, if pinned { tr("Unpin from bar") } else { tr("Pin to bar") }, Act::TrayPinToggle(pin_key.clone())));
            }
            if *pid != 0 && !smooth_platform::wins::is_shell(*pid) {
                if !v.is_empty() {
                    v.push(None);
                }
                v.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            v
        }
        Menu::Note(uid) => {
            let Some(n) = st.note_by_uid(*uid) else { return vec![] };
            let mut v = vec![];
            for (ai, action) in n.context_actions() {
                v.push(i(g::BOLT, &action.content, Act::NoteAction(*uid, ai)));
            }
            if !v.is_empty() {
                v.push(None);
            }
            if !n.aumid.is_empty() {
                let muted = st.cfg.alerts.muted.contains(&n.aumid);
                let aumid = n.aumid.clone();
                let act = Act::Set(Rc::new(move |c| {
                    if muted {
                        c.alerts.muted.retain(|x| x != &aumid);
                    } else if !c.alerts.muted.contains(&aumid) {
                        c.alerts.muted.push(aumid.clone());
                    }
                }));
                v.push(i(if muted { g::BELL } else { g::MUTE }, if muted { tr("Unmute app") } else { tr("Mute app") }, act));
                v.push(i(g::DELETE, tr("Clear all from this app"), Act::NotesClearApp(n.app_key())));
                let cat = smooth_core::notes::classify_category(&n.app, &n.aumid);
                let cat_lbl = tr(cat.label());
                let cat_muted = st.cfg.alerts.muted_categories.contains(&cat);
                v.push(i(
                    if cat_muted { g::BELL } else { g::MUTE },
                    &tr(if cat_muted { "Unmute {} notifications" } else { "Mute {} notifications" }).replace("{}", cat_lbl),
                    Act::Set(Rc::new(move |c| {
                        if cat_muted {
                            c.alerts.muted_categories.retain(|x| *x != cat);
                        } else if !c.alerts.muted_categories.contains(&cat) {
                            c.alerts.muted_categories.push(cat);
                        }
                    })),
                ));
                v.push(i(g::DELETE, &tr("Clear all {} notifications").replace("{}", cat_lbl), Act::NotesClearCategory(cat)));
                v.push(None);
            }
            v.push(bad(g::CLOSE, tr("Dismiss"), Act::NoteDismiss(*uid)));
            v
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

/// About all notifications, wherever they wait.
fn notes(st: &State) -> Vec<Option<Item>> {
    let quiet = st.cfg.alerts.do_not_disturb;
    let mut v = vec![];
    if st.unread() > 0 {
        v.push(Some(Item::new(g::DELETE, tr("Clear all notifications"), Act::NotesClear)));
    }
    v.push(Some(Item::new(if quiet { g::CHECK } else { g::MOON }, tr("Do not disturb"), Act::Set(Rc::new(move |c| c.alerts.do_not_disturb = !quiet)))));
    v
}
fn mute(st: &State) -> Option<Item> {
    let (glyph, label) = if st.sound.muted { (g::VOLUME[3], tr("Unmute")) } else { (g::MUTE, tr("Mute")) };
    Some(Item::new(glyph, label, Act::Mute))
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, m, ctx.monitor);
    let w = v.iter().flatten().map(|i| {
        let base = if i.glyph == HEADER {
            sh.measure(&i.label, 11.5, 600, None).0 - 28.0
        } else {
            sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 }
        };
        let extra_w = if i.extra.is_empty() { 0.0 } else { i.extra.len() as f32 * 26.0 + 6.0 };
        let sub_w = if i.sub { 18.0 } else { 0.0 };
        base + extra_w + sub_w
    });
    let w = w.fold(120.0, f32::max).min(340.0);
    let h = items_height(&v);
    let max_h = (ctx.h - 24.0).max(ROW * 3.0 + 14.0);
    (w.ceil() + 68.0, (h + 14.0).min(max_h))
}

/// What can be done with the film on the desktop, or with the picture.
fn films(st: &State, monitor: isize) -> Vec<Option<Item>> {
    use crate::live::Reel;
    use smooth_core::live::Fit;
    let i = |glyph, label: &str, r| Some(Item::new(glyph, label, Act::Film(r)));
    let folder = i(g::FOLDER, tr("Choose folder…"), Reel::Folder);
    let Some(f) = st.film(monitor) else {
        return vec![Some(Item::new(g::NEXT, tr("Next wallpaper"), Act::DesktopNextWallpaper)), folder];
    };
    // Back and on again, beside what they are about.
    let skip = |label: &str, n: i32, back: &'static str, on: &'static str| {
        let to = |n| Act::Film(Reel::Step(n));
        let mut item = Item::new(g::TIMER, label, to(n));
        item.extra = vec![(g::LEFT, back, to(-n), false), (g::RIGHT, on, to(n), false)];
        Some(item)
    };
    let fit = |label: &str, x: Fit| i(if f.fit == x { g::CHECK } else { '\u{a0}' }, label, Reel::Fit(x));
    vec![
        if f.stopped { i(g::PLAY, tr("Play"), Reel::Play) } else { i(g::PAUSE, tr("Pause"), Reel::Play) },
        i(g::NEXT, tr("Next video"), Reel::Beside(1)),
        i(g::PREV, tr("Previous video"), Reel::Beside(-1)),
        skip(tr("Skip 5 seconds"), 5, tr("Back 5 seconds"), tr("Forward 5 seconds")),
        skip(tr("Skip 10 seconds"), 10, tr("Back 10 seconds"), tr("Forward 10 seconds")),
        if f.muted { i(g::VOLUME[2], tr("Sound on"), Reel::Mute) } else { i(g::MUTE, tr("Mute"), Reel::Mute) },
        None,
        fit(tr("Fill"), Fit::Fill),
        fit(tr("Fit"), Fit::Whole),
        fit(tr("Stretch"), Fit::Stretch),
        None,
        i(g::SETTINGS, tr("Options for this video"), Reel::Edit),
        i(g::CLOSE, tr("Stop the video"), Reel::Stop),
        folder,
    ]
}

fn items_height(v: &[Option<Item>]) -> f32 {
    v.iter()
        .map(|i| match i {
            None => GAP,
            Some(item) if item.glyph == HEADER => HEAD_ROW,
            Some(_) => ROW,
        })
        .sum()
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let a = ui.p.area().inset(7.0, 7.0);
    let v = items(ui.st, m, ui.ctx.monitor);
    let total_h = items_height(&v);
    if total_h > a.h + 0.5 {
        ui.out.body = Some((a, total_h));
    } else {
        draw_items(ui, a, v);
    }
}

pub fn body(ui: &mut Ui, m: &Menu) {
    let a = ui.p.area();
    let v = items(ui.st, m, ui.ctx.monitor);
    draw_items(ui, a, v);
}

fn draw_items(ui: &mut Ui, mut a: smooth_core::Rect, v: Vec<Option<Item>>) {
    let c = ui.c;
    let row_r = (11.0 * ui.st.cfg.look.corners).max(3.0);
    let icon_r = 4.0 * ui.st.cfg.look.corners;
    for i in v {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        if i.glyph == HEADER {
            let r = a.cut_top(HEAD_ROW);
            ui.text(&i.label, r.inset(11.0, 0.0), 11.5, 600, c.faint);
            continue;
        }
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        if !i.off {
            ui.spot(r, &i.label, row_r, i.act);
        }
        let mut q = r.inset(11.0, 0.0);
        if !i.extra.is_empty() {
            for (gl, label, act, accent) in i.extra.into_iter().rev() {
                let b = q.cut_right(26.0).center(24.0, 24.0);
                ui.p.icon(gl, b, 12.0, if accent { c.accent } else { c.dim });
                ui.spot(b, label, (10.0 * ui.st.cfg.look.corners).max(3.0), act).tip = Some(label.into());
            }
            q.cut_right(4.0);
        } else if i.sub {
            ui.p.icon(g::RIGHT, q.cut_right(14.0), 11.0, c.faint);
            q.cut_right(4.0);
        }
        let col = if i.off {
            c.faint
        } else if i.bad {
            c.bad
        } else {
            c.text
        };
        let slot = q.cut_left(18.0);
        if let Some(bmp) = &i.icon {
            ui.p.image(bmp, slot.center(16.0, 16.0), icon_r, if i.off { 0.45 } else { 1.0 });
        } else {
            ui.p.icon(
                i.glyph,
                slot,
                14.0,
                if i.off {
                    c.faint
                } else if i.bad {
                    c.bad
                } else {
                    c.dim
                },
            );
        }
        q.cut_left(10.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        State::new(Default::default(), look)
    }
    fn words(st: &State, m: &Menu) -> Vec<String> {
        items(st, m, 0).into_iter().flatten().map(|i| i.label).collect()
    }
    /// What belongs to the whole of Smoove or Windows has one place, and that is the home icon.
    #[test]
    fn every_pill_has_a_menu_of_its_own() {
        let mut st = state();
        let mut seen: Vec<Vec<String>> = vec![];
        let more = [Menu::Weather, Menu::Clock, Menu::Main(Pill::Volume), Menu::Main(Pill::Code), Menu::Main(Pill::Next(0)), Menu::Main(Pill::Shutdown)];
        for m in Island::ALL.iter().map(|i| of(&st, *i, 0)).chain(more) {
            let w = words(&st, &m);
            assert!(!w.is_empty(), "{m:?}");
            assert!(!w.iter().any(|t| ["Quit Smoove", "Restart Explorer", "Report a bug", "What is on the bar"].contains(&t.as_str())), "{m:?}: {w:?}");
            assert!(!seen.contains(&w), "{m:?} is the same as another one: {w:?}");
            seen.push(w);
        }
        assert!(["Settings", "What is on the bar", "Restart Explorer", "Quit Smoove", "Shut down"].iter().all(|t| words(&st, &Menu::Home).iter().any(|w| w == t)));
        assert!(!words(&st, &Menu::Power).iter().any(|w| w == "Quit Smoove"));
        for i in Island::INFO {
            let v = items(&st, &of(&st, i, 0), 0);
            let Some(Some(Item { act: Act::Set(f), .. })) = v.last() else { panic!("{i:?} cannot be taken off") };
            st.cfg.bar.face.order = vec![Island::Status, i, Island::Apps];
            f(&mut st.cfg);
            assert_eq!(st.cfg.bar.face.order, [Island::Status, Island::Apps]);
        }
    }
    /// They have no pill of their own unless somebody wants one.
    #[test]
    fn notifications_always_have_one_menu() {
        let mut st = state();
        let has = |st: &State, m: &Menu| words(st, m).iter().any(|w| w == "Do not disturb");
        st.cfg.alerts.center = NotesPlace::Home;
        assert!(has(&st, &Menu::Clock));
        st.cfg.alerts.center = NotesPlace::Pill;
        assert!(!has(&st, &Menu::Clock) && has(&st, &of(&st, Island::Notifications, 0)));
    }
    #[test]
    fn lines_stand_between_things() {
        let st = state();
        for m in Island::ALL.iter().map(|i| of(&st, *i, 0)).chain([Menu::Home, Menu::Power, Menu::Main(Pill::Media), Menu::Main(Pill::Timer)]) {
            let v = items(&st, &m, 0);
            assert!(v.first().is_some_and(|i| i.is_some()) && v.last().is_some_and(|i| i.is_some()), "{m:?}");
            assert!(!v.windows(2).any(|w| w[0].is_none() && w[1].is_none()), "{m:?}");
        }
    }
    #[test]
    fn app_menu_shows_tasks_and_recent_files_above_standard_entries() {
        use smooth_platform::jump::{JumpCategory, JumpList, RecentFile, TaskEntry};
        let mut st = state();
        let tasks = (0..10).map(|n| TaskEntry { name: format!("Task {n}"), aumid: String::new(), target: "C:\\app.exe".into(), args: String::new(), dir: String::new() }).collect();
        let categories = vec![JumpCategory {
            name: "Most visited".into(),
            items: vec![TaskEntry {
                name: "GitHub".into(),
                aumid: String::new(),
                target: "C:\\brave.exe".into(),
                args: "--win-jumplist-action=most-visited https://github.com/".into(),
                dir: String::new(),
            }],
        }];
        let files = (0..12).map(|n| RecentFile { name: format!("file{n}.txt"), path: format!("C:\\file{n}.txt"), is_dir: false }).collect();
        st.jump_list = Some(("Chrome".into(), JumpList { tasks, categories, files }));
        let w = words(&st, &Menu::App("Chrome".into()));
        assert_eq!(w[0], "Most visited");
        assert_eq!(w[1], "GitHub");
        assert_eq!(w[2], "Task 0");
        assert_eq!(w[7], "Task 5");
        assert!(!w.iter().any(|x| x == "Task 6"));
        assert_eq!(w[8], "file0.txt");
        assert_eq!(w[15], "file7.txt");
        assert!(!w.iter().any(|x| x == "file8.txt"));
        assert_eq!(w[16], "Open");
        // Different app gets none of Chrome's list.
        let other = words(&st, &Menu::App("Other".into()));
        assert_eq!(other[0], "Open");

        // Pinned recent files come first; hidden recent files are skipped.
        st.cfg.bar.app_recent_pins.insert("Chrome".into(), vec!["C:\\file9.txt".into()]);
        st.cfg.bar.app_recent_hidden.insert("Chrome".into(), vec!["C:\\file0.txt".into()]);
        let w = words(&st, &Menu::App("Chrome".into()));
        assert_eq!(w[8], "file9.txt");
        assert!(!w.iter().any(|x| x == "file0.txt"));
        assert_eq!(w[9], "file1.txt");

        // RecentFile menu exposes pin and remove.
        let rf = words(&st, &Menu::RecentFile("C:\\file1.txt".into()));
        assert!(rf.iter().any(|x| x == "Pin to recent"));
        assert!(rf.iter().any(|x| x == "Remove from recent"));

        // Talk menu exposes open, pin, and delete.
        let t = Said { chat: 1, turn: 0, question: false };
        assert_eq!(words(&st, &Menu::Said(t)), ["Copy all", "Select all"], "nothing is marked");
        let tk = words(&st, &Menu::Talk(1));
        assert!(tk.iter().any(|x| x == "Open"));
        assert!(tk.iter().any(|x| x == "Pin"));
        assert!(tk.iter().any(|x| x == "Delete"));
    }
    #[test]
    fn new_window_only_appears_when_windows_jump_list_provides_it() {
        use smooth_platform::jump::{JumpList, TaskEntry};
        let mut st = state();
        st.tasks.push(smooth_core::tasks::Task { id: "com.squirrel.Discord.Discord".into(), windows: vec![101], pinned: true });
        st.tasks.push(smooth_core::tasks::Task { id: "Brave".into(), windows: vec![202], pinned: false });
        st.tasks.push(smooth_core::tasks::Task { id: smooth_core::tasks::EXPLORER.into(), windows: vec![303], pinned: true });

        // Running app without a Jump List New window task (e.g. Discord) does not get a fake "New window".
        let discord = words(&st, &Menu::App("com.squirrel.Discord.Discord".into()));
        assert!(!discord.iter().any(|x| x == "New window"), "Discord should not show New window: {discord:?}");
        let pill_discord = words(&st, &Menu::PillApp("com.squirrel.Discord.Discord".into()));
        assert!(!pill_discord.iter().any(|x| x == "New window"), "PillApp Discord should not show New window: {pill_discord:?}");

        // Running app whose Windows Jump List defines "New window" & "New private window" (e.g. Brave) shows both.
        st.jump_list = Some((
            "Brave".into(),
            JumpList {
                tasks: vec![
                    TaskEntry { name: "New window".into(), aumid: String::new(), target: "C:\\brave.exe".into(), args: String::new(), dir: String::new() },
                    TaskEntry { name: "New private window".into(), aumid: String::new(), target: "C:\\brave.exe".into(), args: "--incognito".into(), dir: String::new() },
                ],
                categories: vec![],
                files: vec![],
            },
        ));
        let brave = words(&st, &Menu::App("Brave".into()));
        assert_eq!(brave[0], "New window");
        assert_eq!(brave[1], "New private window");

        // Open File Explorer shows "Open File Explorer".
        let explorer = words(&st, &Menu::App(smooth_core::tasks::EXPLORER.into()));
        assert!(explorer.iter().any(|x| x == "Open File Explorer"), "Explorer should show Open File Explorer: {explorer:?}");
    }

    #[test]
    fn shell_menus_include_third_party_verbs_and_show_more_options() {
        let mut st = state();
        st.explorer_files = vec![r"C:\Users\Desktop\Discord.lnk".into()];
        st.explorer_dir = r"C:\Projects".into();
        st.shell_verbs = vec![smooth_core::shell_verbs::ShellVerb { label: "Open with Code".into(), command: r#""C:\Code.exe" "%1""#.into(), icon_path: Some(r"C:\Code.exe".into()) }];
        st.open_with_apps = vec![smooth_core::shell_verbs::OpenWithApp { name: "Notepad++".into(), command: r#""C:\npp.exe" "%1""#.into(), icon_path: r"C:\npp.exe".into() }];
        for m in [Menu::Desktop, Menu::DesktopIcon, Menu::ExplorerFiles, Menu::ExplorerBg] {
            let entries: Vec<Item> = items(&st, &m, 0).into_iter().flatten().collect();
            assert!(entries.iter().any(|x| x.label == "Show more options" && matches!(x.act, Act::ShellWindowsMenu)), "{m:?} missing Show more options -> ShellWindowsMenu");
            assert!(entries.iter().any(|x| x.label == "Show normal Windows 11 menu" && matches!(x.act, Act::ShellWindows11Menu)), "{m:?} missing Show normal Windows 11 menu -> ShellWindows11Menu");
        }
        let titlebar: Vec<Item> = items(&st, &Menu::Titlebar(123), 0).into_iter().flatten().collect();
        assert!(titlebar.iter().any(|x| x.label == "Show more options" && matches!(x.act, Act::DesktopWindowsMenu)), "Titlebar missing Show more options -> DesktopWindowsMenu");
        assert!(!titlebar.iter().any(|x| x.label == "Show normal Windows 11 menu"), "Titlebar should not show Windows 11 menu option");
        let desk_icon = words(&st, &Menu::DesktopIcon);
        assert!(desk_icon.iter().any(|x| x == "Run as administrator"));
        assert!(desk_icon.iter().any(|x| x == "Open file location"));
        assert!(desk_icon.iter().any(|x| x == "Open with Code"));
        assert!(desk_icon.iter().any(|x| x == "Pin to the bar"));

        let open_with = words(&st, &Menu::OpenWith);
        assert!(open_with.iter().any(|x| x == "Notepad++"));
        assert!(open_with.iter().any(|x| x == "Choose another app…"));
    }
}
