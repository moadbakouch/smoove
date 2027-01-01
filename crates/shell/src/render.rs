//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{AlertPlace, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [fr] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_french(has("fr"));
        SMALL.store(has("small"), std::sync::atomic::Ordering::Relaxed);
        let gfx = Gfx::new()?;
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        if has("side") {
            st.cfg.bar.face.edge = smooth_core::config::Edge::Left;
        }
        if let Some(k) = val("corners").and_then(|s| s.parse().ok()) {
            st.cfg.look.corners = k;
            gfx.shared.corners.set(k);
        }
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "cuts" {
            return cuts(&gfx, &args[1..]);
        }
        if name == "live" {
            return live(&gfx, &st, val("at").unwrap_or("0,0"));
        }
        if name == "own" {
            let (w, h, px) = own(&gfx, &st, scale)?;
            return os::image::save_png(std::path::Path::new(args.get(1).map_or("out.png", |s| s.as_str())), &Pixels { w, h, bgra: px });
        }
        if name == "icon" {
            return icon(&gfx, args.get(1).map_or(".", |s| s.as_str()));
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && *a != "fr" && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        Ok(())
    }
}

/// The screen is 1280×720 and not 1920×1080.
static SMALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The same as real windows for some seconds, with what is really behind them: `live at=-1000,200`.
fn live(gfx: &Rc<Gfx>, st: &State, at: &str) -> Result<()> {
    use crate::desktop_widgets::{DesktopWidgetHost, WidgetKind, WidgetSpec};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let (x, y) = at.split_once(',').and_then(|(x, y)| Some((x.parse::<i32>().ok()?, y.parse::<i32>().ok()?))).unwrap_or((0, 0));
    let skin = crate::skin::Skin { pal: st.pal, corners: st.cfg.look.corners, solid: false, font: 0 };
    unsafe {
        let phone = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, windows::core::w!("STATIC"), windows::core::w!("stand-in"), WS_POPUP | WS_VISIBLE, x, y, 300, 560, None, None, None, None)?;
        crate::mirror_overlay::open(gfx, skin, String::new(), phone.0 as isize);
        if let Ok(b) = FindWindowW(windows::core::w!("SmooveMirrorBurger"), None) {
            SendMessageW(b, WM_LBUTTONUP, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        let mut host = DesktopWidgetHost::default();
        let spec =
            WidgetSpec { kind: WidgetKind::Music, x, y: y + 600, w: 300, h: 120, skin, title: "Northern Lights".into(), subtitle: "The Quiet Hours".into(), detail: String::new(), playing: true };
        host.sync(gfx, std::slice::from_ref(&spec));
        let end = Instant::now() + Duration::from_secs(5);
        SetTimer(None, 0, 100, None);
        let mut m = MSG::default();
        while Instant::now() < end && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        crate::mirror_overlay::stop();
        host.hide_all();
        DestroyWindow(phone)
    }
}

/// What has windows of its own, all on one picture: the frame of a phone, widgets on the desktop, zones.
fn own(gfx: &Rc<Gfx>, st: &State, scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    use crate::desktop_widgets::{self as desk, WidgetKind, WidgetSpec};
    let skin = crate::skin::Skin { pal: st.pal, corners: st.cfg.look.corners, solid: false, font: 0 };
    let (w, h) = (1240.0, 620.0);
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let widget =
        |kind, w, h, title: &str, subtitle: &str, detail: &str| WidgetSpec { kind, x: 0, y: 0, w, h, skin, title: title.into(), subtitle: subtitle.into(), detail: detail.into(), playing: true };
    let widgets = [
        widget(WidgetKind::Clock, 250, 120, "16:29", &smooth_core::i18n::long_date(st.day), ""),
        widget(WidgetKind::Weather, 250, 140, "17°", "Kraków", "15° · 62%"),
        widget(WidgetKind::Music, 250, 120, "Northern Lights", "The Quiet Hours", ""),
    ];
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        let mut y = 20.0;
        for (x, name) in [(20.0, "mirror-panel"), (380.0, "mirror-lock"), (380.0, "mirror-typed"), (380.0, "mirror-button")] {
            let (w, h) = crate::mirror_overlay::sample(Some(p), &skin, name, None);
            let r = rect(x, if x < 100.0 { 20.0 } else { y }, w, h);
            glass(p, st, r, if name == "mirror-button" { 11.0 } else { 20.0 });
            crate::mirror_overlay::sample(Some(p), &skin, name, Some(r));
            y += if x < 100.0 { 0.0 } else { h + 16.0 };
        }
        for s in &widgets {
            let r = rect(740.0, 0.0, s.w as f32, s.h as f32).offset(0.0, 20.0 + widgets.iter().take_while(|o| *o != s).map(|o| o.h as f32 + 16.0).sum::<f32>());
            glass(p, st, r, desk::RADIUS);
            p.inner(r, |p| desk::draw(p, s));
        }
        let all = [rect(380.0, 330.0, 170.0, 270.0), rect(560.0, 330.0, 170.0, 270.0)];
        crate::skin::zones(p, &st.pal, 1.0, (0.0, 0.0), &all, Some(1));
    })?;
    Ok((pw, ph, px))
}

/// Every view, to find what does not fit.
const VIEWS: &str = "\
menu-film wall-plays wall-waits wall-new wall-edit wall-across wall-empty     bar bar-seconds bar-marks bar-floating home home-clocks home-own home-camera home-smoovedrop home-phone phone-on phone-set phone-keys phone-locked drop-busy menu-power settings-zones shelf shelf-drop shelf-empty \
    pill-apps month notes notes-time menu-note quick-edit quick-mixer quick-add app-volume start start-apps search search-files search-media ask ask-new ask-thinking \
    ask-signed-out ask-limit ask-long ask-pill ask-who ask-none ask-past ask-local start-big start-asked start-last start-last-small settings-ask-models settings-ask-app \
    code update updating updated stuck clips clips-many clips-pictures clips-search clips-empty shot pill-shot run emoji preview about newer shutdown shutdown-runs switcher \
    switcher-icons windows windows-sound folder-menu folder-grid folder-list folders-grid folders folders-suggest folders-search folders-search-files widget-spaces-bringing carried \
    quick wifi bluetooth sound power weather calendar menu menu-window menu-windows menu-main menu-timer menu-idle menu-weather menu-quick menu-clock menu-notes menu-apps \
    menu-memory menu-disk menu-network menu-ai menu-screen menu-wall menu-spaces menu-home menu-pill menu-switch menu-folder menu-start menu-uninstall tip banner \
    banner-clip banner-clips banner-offer banner-fetching banner-updated banner-crash welcome0 welcome1 welcome2 welcome3 privacy privacy-new settings-privacy tour \
    banner-try banner-tried banner-hint report report-failed report-sending report-sent users settings-search settings-reset-ask settings-reset-done settings-reset-then \
    settings-search-empty widget-fans-more widget-fans-ask widget-fans-wait widget-vpn-off widget-vpn-proton menu-vpn settings-vpn settings-fans settings-record settings-gestures settings-sounds settings-screens settings-screens-none settings-taken pill-toast pill-clip pill-offer pill-code pill-volume pill-shutdown pill-timer pill-music pill-house";

/// `cuts [side] [names]`: lists every text that ends in dots, in both languages.
fn cuts(gfx: &Rc<Gfx>, args: &[String]) -> Result<()> {
    let side = args.iter().any(|a| a == "side");
    SMALL.store(args.iter().any(|a| a == "small"), std::sync::atomic::Ordering::Relaxed);
    let only: Vec<&String> = args.iter().filter(|a| *a != "side" && *a != "small").collect();
    let mut names: Vec<String> = VIEWS.split_whitespace().map(String::from).collect();
    names.extend(Page::ALL.iter().map(|p| format!("settings-{p:?}").to_lowercase()));
    names.extend(Island::ALL.iter().map(|i| format!("widget-{i:?}").to_lowercase()));
    names.extend(views::features::all(&demo(true, None, None)).iter().map(|f| format!("tour-{}", f.id)));
    for fr in [false, true].into_iter().filter(|_| only.is_empty()) {
        smooth_core::i18n::set_french(fr);
        *gfx.shared.cuts.borrow_mut() = Some(vec![]);
        own(gfx, &demo(true, None, None), 1.0)?;
        for c in gfx.shared.cuts.take().unwrap_or_default() {
            println!("own{} | {} | {:.0} of {:.0}", if fr { " fr" } else { "" }, c.text, c.has.0, c.needs.0);
        }
    }
    for name in names.iter().filter(|n| only.is_empty() || only.contains(n)) {
        for fr in [false, true] {
            smooth_core::i18n::set_french(fr);
            let mut st = demo(true, None, None);
            if side {
                st.cfg.bar.face.edge = smooth_core::config::Edge::Left;
            }
            let Some(list) = pick(&mut st, name) else {
                println!("? {name}");
                break;
            };
            *gfx.shared.cuts.borrow_mut() = Some(vec![]);
            paint(gfx, &st, &list, 1.0)?;
            let mut v = gfx.shared.cuts.take().unwrap_or_default();
            v.dedup();
            for c in v {
                println!("{name}{} | {} | {:.0}x{:.0} of {:.0}x{:.0}", if fr { " fr" } else { "" }, c.text.replace('\n', " "), c.has.0, c.has.1, c.needs.0, c.needs.1);
            }
        }
    }
    Ok(())
}

/// The icon of the program, one picture for each size Windows asks for.
fn icon(gfx: &Rc<Gfx>, dir: &str) -> Result<()> {
    let c = Palette::with_glass(true, rgb(0xf0f0f0), Some(rgb(0x111114)), 1.0);
    for n in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        let size = n as f32;
        let bgra = gfx.offscreen(n, n, 1.0, |p| {
            let edge = if n < 40 { 0.0 } else { size * 0.04 };
            let a = p.area().inset(edge, edge);
            p.fill_gradient(a, a.w * 0.23, &[(0.0, rgb(0x2b2b31)), (1.0, rgb(0x111114))], false);
            // Small ones need all the room there is.
            let house = a.center(a.w, a.h * if n < 40 { 1.0 } else { 0.86 });
            draw_sprite(p, &c, &crate::ui::Drawn::Mark, house.center(house.h, house.h));
        })?;
        os::image::save_png(&std::path::Path::new(dir).join(format!("{n}.png")), &Pixels { w: n, h: n, bgra })?;
    }
    Ok(())
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        // Apps that are busy with something, in every way.
        "bar-seconds" => {
            st.cfg.general.seconds = true;
            return Some(vec![]);
        }
        "bar-marks" => {
            use smooth_platform::buttons::{Mark, Progress};
            let n = 26usize;
            let dot = |r: u8, g: u8, b: u8| {
                let px = (0..n * n).flat_map(|i| {
                    let (x, y) = ((i % n) as f32 - 12.5, (i / n) as f32 - 12.5);
                    let a = ((13.0 - x.hypot(y)).clamp(0.0, 1.0) * 255.0) as u8;
                    [b, g, r].map(|c| (c as u32 * a as u32 / 255) as u8).into_iter().chain([a])
                });
                Some(smooth_compose::Bitmap::new(n as u32, n as u32, px.collect()))
            };
            let all = [Progress::Normal(0.65), Progress::Unknown, Progress::Paused(0.4), Progress::Error(0.8), Progress::None, Progress::Normal(0.02)];
            let wins: Vec<isize> = st.tasks.iter().filter_map(|t| t.windows.first().copied()).collect();
            for (i, (w, p)) in wins.iter().zip(all).enumerate() {
                let badge = [dot(230, 60, 60), None, None, dot(60, 160, 240), dot(230, 60, 60), None][i].clone();
                st.marks.insert(*w, (Mark { progress: p, badge: None, text: "3 new".into() }, badge));
            }
            return Some(vec![]);
        }
        "bar-floating" => {
            st.cfg.bar.face.hide = smooth_core::config::Hide::Floating;
            st.code = None;
            return Some(vec![]);
        }
        "bar-floating-top" => {
            (st.cfg.bar.face.hide, st.cfg.bar.face.edge) = (smooth_core::config::Hide::Floating, smooth_core::config::Edge::Top);
            (st.code, st.track) = (None, None);
            return Some(vec![]);
        }
        "folded" => What::Folded,
        "home" => What::Home,
        "home-clocks" => {
            st.places = vec![("Tokyo".into(), 9 * 3600), ("New York".into(), -5 * 3600)];
            What::Home
        }
        "menu-power" => {
            (st.can_hibernate, st.update_waits) = (true, true);
            What::Menu(Menu::Power)
        }
        "settings-zones" => {
            st.cfg.general.clocks = vec![smooth_core::config::Elsewhere { zone: "Tokyo Standard Time".into(), name: "Tokyo".into() }];
            st.places = vec![("Tokyo".into(), 9 * 3600)];
            st.drafts.insert(Field::ClockName(0), TextBox::new("Tokyo"));
            st.drafts.insert(Field::Zone, TextBox::new("mon"));
            st.zones = smooth_platform::zones::all();
            st.zone_hits = smooth_core::zones::find(&st.zones, "mon");
            What::Settings(Page::General)
        }
        "shelf" | "shelf-drop" | "shelf-empty" | "shelf-many" => {
            st.home_tab = HomeTab::Shelf;
            st.shelf = Default::default();
            st.shelf_drop = name == "shelf-drop";
            if name != "shelf-empty" {
                let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let many = if name == "shelf-many" { 20 } else { 0 };
                let more: Vec<String> = (0..many).map(|i| format!(r"C:\Windows\System32\{i}-a-long-name-that-does-not-fit.dll")).collect();
                st.shelf.add_paths(&more, 1);
                st.shelf.add_paths(
                    &[r"C:\Users\Public\gone.pdf".into(), exe, r"C:\Windows".into(), r"C:\Windows\Web\Wallpaper\Windows\img0.jpg".into(), r"C:\Windows\System32\drivers\etc\hosts".into()],
                    1,
                );
                st.shelf.add_text("Meet at the station at ten, and bring the tickets for everybody", 1);
                st.shelf.add_link("https://www.example.com/a/long/path", "A page with a title that is rather long", 1);
            }
            What::Home
        }
        "home-camera" | "home-smoovedrop" | "home-phone" => {
            st.home_tab = match name {
                "home-camera" => HomeTab::Camera,
                "home-phone" => HomeTab::Phone,
                _ => HomeTab::SmooveDrop,
            };
            What::Home
        }
        "phone-on" | "phone-set" | "phone-keys" | "phone-locked" => {
            let phone = |model: &str, serial: &str, wireless, locked| os::scrcpy::AdbDevice { serial: serial.into(), hw_serial: serial.into(), model: model.into(), wireless, has_wifi: true, locked };
            if name != "phone-set" {
                st.adb_devices = vec![phone("Galaxy S24 Ultra", "R58M1234ABC", false, name == "phone-locked"), phone("Pixel 9", "192.168.1.22:37123", true, false)];
            }
            (st.phone_wireless_open, st.phone_guide_open) = (name == "phone-set", name == "phone-set");
            st.phone_shortcuts_open = name == "phone-keys";
            st.home_tab = HomeTab::Phone;
            What::Home
        }
        "drop-busy" => {
            use smooth_core::lanshare::{IncomingOffer, LanTransfer, Peer, TransferDirection, TransferFile, TransferStatus};
            st.cfg.lan_share.enabled = true;
            let who = |alias: &str, kind: &str| Peer {
                alias: alias.into(),
                device_model: kind.into(),
                device_type: "mobile".into(),
                fingerprint: alias.into(),
                ip: "192.168.1.22".into(),
                port: 53317,
                https: true,
            };
            st.lan_peers = vec![who("iPhone 16 Pro", "iPhone"), who("Galaxy S24 Ultra", "Samsung")];
            let f = TransferFile { id: "f".into(), name: "IMG_1024.JPG".into(), size: 4_200_000, mime: "image/jpeg".into(), preview: None };
            st.lan_offer = Some(IncomingOffer { session_id: "s".into(), sender_alias: "iPhone 16 Pro".into(), sender_model: "iPhone".into(), files: vec![f], total_bytes: 4_200_000 });
            st.lan_transfer = Some(LanTransfer {
                session_id: "s".into(),
                direction: TransferDirection::Receive,
                peer_alias: "iPhone 16 Pro".into(),
                peer_model: "iPhone".into(),
                files: vec![],
                current_file: "IMG_1024.JPG".into(),
                bytes_done: 2_100_000,
                bytes_total: 4_200_000,
                speed_bps: 18_500_000.0,
                status: TransferStatus::Active,
                saved_dir: String::new(),
            });
            st.home_tab = HomeTab::SmooveDrop;
            What::Home
        }
        "home-own" => {
            use smooth_core::config::Block;
            (st.cfg.home.apps, st.cfg.home.clips) = (true, true);
            st.cfg.home.app_pins = vec!["MSEdge".into(), "Microsoft.Windows.Explorer".into()];
            st.cfg.home.blocks = vec![Block::Music, Block::Timer, Block::Clipboard, Block::Apps, Block::Lists, Block::Calendar];
            st.cfg.bar.face.order.retain(|i| *i != Island::Apps);
            What::Home
        }
        "pill-apps" => {
            st.cfg.home.app_pins = vec!["MSEdge".into(), "Microsoft.Windows.Explorer".into()];
            What::PillApps
        }
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => What::Notifications,
        "notes-time" => {
            st.cfg.alerts.sort = smooth_core::config::NotesSort::ByTime;
            What::Notifications
        }
        "menu-note" => What::Menu(Menu::Note(1)),
        "quick-edit" => {
            st.quick_edit = true;
            What::Quick(Quick::Main)
        }
        "quick-mixer" => {
            use smooth_core::config::Control;
            if let Some(i) = st.cfg.quick.controls.iter().position(|c| *c == Control::Brightness) {
                st.cfg.quick.controls.insert(i + 1, Control::Mixer);
            }
            What::Quick(Quick::Main)
        }
        "quick-drag" => {
            use smooth_core::config::Control;
            st.quick_edit = true;
            if let Some(i) = st.cfg.quick.controls.iter().position(|c| *c == Control::Brightness) {
                st.cfg.quick.controls.insert(i + 1, Control::Mixer);
            }
            st.quick_drag = Some(QuickDrag { ctrl: Control::Mixer, pos: (190.0, 215.0), grab: (170.0, 44.0) });
            What::Quick(Quick::Main)
        }
        "quick-add" => What::Quick(Quick::Add),
        "app-volume" => {
            st.app_mixer = Some(AppMixer {
                app: "Spotify".into(),
                exe: "Spotify.exe".into(),
                volume: 0.72,
                muted: false,
                until: Instant::now() + Duration::from_secs(10),
                from: rect(500.0, 900.0, 42.0, 40.0),
                monitor: 0,
            });
            What::AppVolume
        }
        "start" => What::Start,
        "start-apps" => {
            st.cfg.search.style = smooth_core::config::StartStyle::Pill;
            What::StartApps
        }
        "search" | "search-files" | "search-media" => {
            st.only = [Only::All, Only::Files, Only::Media][["search", "search-files", "search-media"].iter().position(|n| *n == name).unwrap_or(0)];
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "ask" | "ask-new" | "ask-thinking" | "ask-signed-out" | "ask-limit" | "ask-long" | "ask-pill" => {
            use smooth_core::ask::{Tool, Turn, Why};
            let t = |q: &str, a: &str| Turn { question: q.into(), answer: a.into() };
            let shot = "Press Win + Shift + S and choose the window icon at the top, then click the window. The picture is on the clipboard, ready to paste.";
            let mut turns = vec![
                t("How do I screenshot one window?", shot),
                t(
                    "And where is it saved?",
                    "In Pictures, in the folder Screenshots. If it is not there:\n• Open the Snipping Tool\n• Go to its settings\n• Turn on “Automatically save original screenshots”",
                ),
            ];
            let mut stage = Asked::Ready;
            match name {
                "ask-new" => turns.clear(),
                "ask-long" => turns[1].answer = [shot; 14].join("\n\n"),
                "ask-thinking" | "ask-signed-out" | "ask-limit" => {
                    turns[1].answer.clear();
                    stage = match name {
                        "ask-thinking" => Asked::Busy(smooth_core::ask::Stage::Reasoning),
                        "ask-limit" => Asked::Failed(Why::Limit),
                        _ => Asked::Failed(Why::SignedOut),
                    };
                }
                _ => {}
            }
            if name == "ask-pill" {
                st.cfg.search.style = smooth_core::config::StartStyle::Pill;
            }
            st.chat = Some(Chat { id: 0, session_id: 0, tool: if name == "ask-signed-out" { Tool::Claude } else { Tool::Codex }, model: String::new(), turns, stage });
            (st.chatting, st.field) = (true, Some(Field::Search));
            What::Start
        }
        "ask-who" | "ask-none" | "ask-past" | "ask-local" | "start-big" | "start-asked" | "start-last" | "start-last-small" | "settings-ask-models" | "settings-ask-app" => {
            use smooth_core::ask::{Tool, Turn};
            let now = os::util::now();
            for (i, (t, q)) in [
                (Tool::Claude, "Why is the sky blue?"),
                (Tool::Codex, "How do I undo the last commit but keep the changes?"),
                (Tool::Gemini, "Best time to visit Morocco"),
                (Tool::Ollama, "Translate “good morning” into French"),
                (Tool::Codex, "What is a monad"),
            ]
            .into_iter()
            .rev()
            .enumerate()
            {
                st.talks.keep(
                    0,
                    &smooth_core::ask::Who::of(t, if t == Tool::Ollama { "qwen3:8b" } else { "" }),
                    now - (5 - i as i64) * 40_000,
                    &vec![Turn { question: q.into(), answer: "…".into() }; i + 1],
                );
            }
            st.ai = if name == "ask-none" { vec![] } else { Tool::ALL.into_iter().filter(|t| *t != Tool::GeminiCli).collect() };
            st.models.insert(Tool::Ollama, vec!["llama3.2:3b".into(), "qwen3:8b".into(), "hf.co/someone/gemma4-e4b-uncensored:latest".into()]);
            (st.field, st.chatting) = (Some(Field::Search), name.starts_with("ask-"));
            st.ask_view = match name {
                "ask-past" => AskView::Past,
                "ask-local" => AskView::Talk,
                _ => AskView::Who,
            };
            if name == "ask-local" {
                st.chat = Some(Chat { id: 0, session_id: 0, tool: Tool::Ollama, model: "qwen3:8b".into(), turns: vec![], stage: Asked::Ready });
            } else if matches!(name, "ask-who" | "ask-none") {
                st.drafts.insert(Field::Search, TextBox::new("why is the sky blue"));
            }
            if name.starts_with("start-last") {
                let turns = vec![Turn { question: "How do I undo the last commit but keep the changes?".into(), answer: "…".into() }];
                (st.last_answer, st.chat) = (true, Some(Chat { id: 0, session_id: 0, tool: Tool::Codex, model: String::new(), turns, stage: Asked::Ready }));
            }
            if name != "start-asked" {
                (st.cfg.search.style, st.cfg.search.big) = (smooth_core::config::StartStyle::Pill, name != "start-last-small");
            }
            if name == "settings-ask-app" {
                st.ai = vec![Tool::Ollama];
                (st.ai_apps, st.ai_looked) = (vec![(Tool::Codex, "ChatGPT"), (Tool::Claude, "Claude")], true);
                st.field = None;
                return Some(vec![What::Settings(Page::Ai)]);
            }
            if name == "settings-ask-models" {
                (st.cfg.search.ai, st.cfg.search.enter) = (Some(Tool::Ollama), smooth_core::config::Enter::Ai);
                st.cfg.search.models.insert(Tool::Ollama, "qwen3:8b".into());
                st.field = None;
                What::Settings(Page::Ai)
            } else {
                What::Start
            }
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-many" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            if name.ends_with("many") {
                st.clip_selected = st.clips.iter().take(3).copied().collect();
            }
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "run" => {
            st.run_history.record("wt");
            st.run_history.record("ms-settings:display");
            st.run_history.record("notepad");
            st.drafts.insert(Field::Run, TextBox::default());
            st.field = Some(Field::Run);
            What::Run
        }
        "emoji" => {
            st.emoji_history.record("🔥");
            st.emoji_history.record("🚀");
            st.emoji_history.record("❤️");
            st.emoji_cat = 1;
            st.drafts.insert(Field::Emoji, TextBox::default());
            st.field = Some(Field::Emoji);
            What::Emoji
        }
        "preview" => {
            st.preview = Some(crate::views::preview::sample_payload());
            st.preview_list = vec![r"C:\Projects\smoove\main.rs".into(), r"C:\Projects\smoove\README.md".into()];
            st.preview_idx = 0;
            What::Preview
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "shutdown" | "shutdown-runs" => {
            if name == "shutdown-runs" {
                st.shutdown = Some(Shutdown { total: 5400, ends: Instant::now() + Duration::from_secs(3301), warned: false });
            }
            What::Shutdown
        }
        "switcher" => What::Switcher,
        "switcher-icons" => {
            st.cfg.general.switcher_style = smooth_core::config::SwitcherStyle::Icons;
            st.selected = 1.min(st.switch.len().saturating_sub(1));
            What::Switcher
        }
        "switcher-stageflow" | "switcher-stageflow-icons" => {
            st.cfg.bar.stage.enabled = true;
            if name == "switcher-stageflow-icons" {
                st.cfg.general.switcher_style = smooth_core::config::SwitcherStyle::Icons;
            }
            let wins: Vec<isize> = st.wins.iter().map(|w| w.hwnd).collect();
            st.switch_stages.clear();
            if wins.len() >= 4 {
                st.switch_stages.push(SwitchStage::Group { monitor: 0, group_id: 1, windows: vec![wins[0], wins[1]] });
                st.switch_stages.push(SwitchStage::Group { monitor: 0, group_id: 2, windows: vec![wins[2]] });
                st.switch_stages.push(SwitchStage::Group { monitor: 0, group_id: 3, windows: vec![wins[3]] });
            } else if !wins.is_empty() {
                st.switch_stages.push(SwitchStage::Group { monitor: 0, group_id: 1, windows: wins });
            }
            st.selected = 0;
            What::Switcher
        }
        "windows" => What::Windows("Notes".into()),
        "windows-sound" => {
            let mut kept = false;
            st.owner.retain(|_, o| o != "Notes" || !std::mem::replace(&mut kept, true));
            st.sound.sessions.push(smooth_platform::audio::Session { exe: "Notes.exe".into(), volume: 0.6, muted: false, playing: true });
            What::Windows("Notes".into())
        }
        "folder-menu" => {
            st.active_folder = Some(1);
            st.folder_selected = Some(1);
            What::FolderMenu(1)
        }
        "bar-folder-open" => {
            st.cfg.bar.face.edge = smooth_core::config::Edge::Bottom;
            st.active_folder = Some(1);
            st.folder_selected = Some(1);
            return Some(vec![What::Island(Island::Folders), What::FolderMenu(1)]);
        }
        "bar-folder-open-top" => {
            st.cfg.bar.face.edge = smooth_core::config::Edge::Top;
            st.active_folder = Some(1);
            st.folder_selected = Some(1);
            return Some(vec![What::Island(Island::Folders), What::FolderMenu(1)]);
        }
        // One folder with others in it, as icons only, and one of them opened.
        "folder-grid" | "folder-grid-inside" | "folder-list" | "folder-list-inside" | "folders-grid" => {
            use smooth_core::folders::{set_layout, set_parent, FolderLayout};
            let layout = if name.contains("grid") { FolderLayout::Grid } else { FolderLayout::List };
            for (id, cols, rows) in [(1, 4, 4), (2, 3, 3), (3, 3, 3)] {
                set_layout(&mut st.folders, id, layout, cols, rows);
            }
            for id in [2, 3] {
                set_parent(&mut st.folders, id, 1);
            }
            st.folders[1].icon = String::new();
            (st.active_folder, st.folder_selected) = (Some(1), Some(2));
            if name.ends_with("inside") {
                (st.folder_at, st.folder_selected) = (Some(3), None);
            }
            if name == "folders-grid" {
                What::Folders
            } else {
                What::FolderMenu(1)
            }
        }
        "folders-suggest" => {
            (st.folder_edit, st.folder_adding_item, st.field) = (Some(2), true, Some(Field::FolderAppSearch));
            st.drafts.insert(Field::FolderName, TextBox::new("Games"));
            st.often = ["MSEdge", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"].map(String::from).into();
            What::Folders
        }
        "folders" => What::Folders,
        "folders-search" => {
            st.folder_edit = Some(1);
            st.folder_adding_item = true;
            st.field = Some(Field::FolderAppSearch);
            st.drafts.insert(Field::FolderAppSearch, TextBox::new("elden"));
            st.folder_index = vec![
                smooth_core::folder_search::entry_from_path(r"D:\Games\Elden Ring\Game\eldenring.exe", smooth_core::folder_search::EntryKind::Executable),
                smooth_core::folder_search::entry_from_path(r"C:\Users\Me\Desktop\Elden Ring.lnk", smooth_core::folder_search::EntryKind::Shortcut),
                smooth_core::folder_search::entry_from_path(r"D:\Games\Hollow Knight\hollow_knight.exe", smooth_core::folder_search::EntryKind::Executable),
            ];
            What::Folders
        }
        "folders-search-files" => {
            st.folder_edit = Some(1);
            st.folder_adding_item = true;
            st.folder_search_mode = smooth_core::folder_search::SearchMode::AllFiles;
            st.field = Some(Field::FolderAppSearch);
            st.drafts.insert(Field::FolderAppSearch, TextBox::new("guide"));
            st.folder_search_query = "guide".into();
            st.folder_search_extra = vec![
                smooth_core::folder_search::entry_from_path(r"C:\Users\Me\Documents\Elden Ring Guide.pdf", smooth_core::folder_search::EntryKind::File),
                smooth_core::folder_search::entry_from_path(r"C:\Users\Me\Documents\Workspace Setup.md", smooth_core::folder_search::EntryKind::File),
            ];
            What::Folders
        }
        "widget-fans-more" | "widget-fans-ask" | "widget-fans-wait" => {
            use smooth_core::fans::{Preset, Rule};
            st.fans = crate::fans::Fans::example(name == "widget-fans-more");
            match name {
                "widget-fans-ask" => st.fans.ask = Some(("nv:0".into(), Preset::Silent)),
                _ => {
                    let id = "nv:0".to_string();
                    st.cfg.fans.accepted = true;
                    st.cfg.fans.rules = vec![Rule { id: id.clone(), preset: Preset::Curve, ..Rule::default() }, Rule { id: "/c/0".into(), preset: Preset::Manual, percent: 35, ..Rule::default() }];
                    st.fans.open = (name == "widget-fans-more").then_some(id);
                    st.fans.work = if name == "widget-fans-more" { crate::fans::Work::On } else { crate::fans::Work::Waits };
                }
            }
            What::Widget(Island::Fans)
        }
        "widget-vpn-off" | "widget-vpn-proton" => {
            let proton = name == "widget-vpn-proton";
            st.cfg.vpn.kind = Some(if proton { smooth_core::vpn::Kind::Proton } else { smooth_core::vpn::Kind::Nord });
            if proton {
                st.vpn.places.clear();
                st.vpn.said = Some(smooth_core::vpn::Said { connected: true, server: String::new(), country: "Netherlands".into(), code: "NL".into() });
            } else {
                (st.vpn.said, st.vpn.places) = (None, smooth_core::vpn::all_countries());
                st.vpn.error = tr("That did not work. Try it in the app itself.").into();
            }
            What::Widget(Island::Vpn)
        }
        "widget-spaces-bringing" => {
            st.space_bringing = Some((1, 2, 4));
            What::Widget(Island::Spaces)
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "wifi" => What::Quick(Quick::Wifi),
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "calendar" => What::Calendar,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-window" => What::Menu(Menu::Windows(vec![1])),
        "menu-windows" => What::Menu(Menu::Windows(vec![61, 62])),
        "menu-main" => What::Menu(crate::views::menu::main_pill(st)),
        "menu-timer" => What::Menu(Menu::Main(crate::state::Pill::Timer)),
        "menu-idle" => What::Menu(Menu::Main(crate::state::Pill::Idle)),
        "menu-weather" => What::Menu(Menu::Weather),
        "menu-quick" => What::Menu(Menu::Quick),
        "menu-clock" => What::Menu(Menu::Clock),
        "menu-notes" => What::Menu(Menu::Pill(Island::Notifications)),
        "menu-apps" => What::Menu(Menu::Pill(Island::Apps)),
        "menu-memory" => What::Menu(Menu::Pill(Island::Memory)),
        "menu-disk" => What::Menu(Menu::Pill(Island::Disk)),
        "menu-network" => What::Menu(Menu::Pill(Island::Network)),
        "menu-ai" => What::Menu(Menu::Pill(Island::Ai)),
        "menu-screen" => What::Menu(Menu::Pill(Island::ScreenTime)),
        "menu-wall" => What::Menu(Menu::Pill(Island::Wallpaper)),
        "menu-film" | "wall-plays" | "wall-waits" | "wall-new" | "wall-edit" | "wall-across" | "wall-empty" => {
            use crate::live::Edit;
            use smooth_core::live::{Film, Fit, On, Screen};
            let screen = |n: &str, x, w, h| Screen { name: n.into(), x, y: 0, w, h, hidden: false };
            st.films.screens = vec![(1, screen("A", 0, 1920, 1080)), (2, screen("B", -1080, 1080, 1920))];
            let path = st.wallpapers.first().cloned().unwrap_or_default();
            st.films.moving = st.wallpapers.iter().step_by(3).cloned().collect();
            st.films.at.insert("A".into(), (83.0, 214.0));
            let film = Film { path, ..Default::default() };
            match name {
                "wall-new" => st.films.edit = Some(Edit::New(Film { zoom: 1.4, x: -0.5, ..film })),
                "wall-empty" => {
                    st.wallpapers.clear();
                    st.cfg.wallpaper.folder = r"D:\Pictures\Wallpapers for both of the screens".into();
                }
                _ => {
                    let on = if name == "wall-across" { On::Span } else { On::All };
                    if name == "wall-edit" || name == "wall-across" {
                        st.films.edit = Some(Edit::Running(on.clone()));
                    }
                    if name == "wall-waits" {
                        st.films.resting = ["A", "B"].map(String::from).into();
                    }
                    st.cfg.wallpaper.films = vec![Film { on, fit: if name == "wall-edit" { Fit::Whole } else { Fit::Fill }, muted: name != "wall-edit", ..film }];
                }
            }
            if name == "menu-film" {
                What::Menu(Menu::Pill(Island::Wallpaper))
            } else {
                What::Widget(Island::Wallpaper)
            }
        }
        "menu-vpn" => What::Menu(Menu::Pill(Island::Vpn)),
        "menu-spaces" => What::Menu(Menu::Pill(Island::Spaces)),
        "menu-home" => What::Menu(Menu::Home),
        "menu-pill" => What::Menu(Menu::Pill(Island::Cpu)),
        "menu-switch" => What::Menu(Menu::SwitchPill(Island::Cpu)),
        "menu-folder" => What::Menu(Menu::Folder(1)),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "banner" => {
            let soon = Instant::now() + Duration::from_secs(60);
            let n = st.notes.first().cloned().unwrap();
            let seq = st.push_toast(n, soon, To::Sender).seq;
            What::Banner(seq)
        }
        "banner-clip" | "banner-clips" => {
            let title = if name == "banner-clip" { tr("Clip saved").to_string() } else { tr("{} clips saved").replace("{}", "3") };
            let body = if name == "banner-clip" { "VALORANT".to_string() } else { tr("The last one: {}").replace("{}", "Rocket League (64-bit, DX11, Cooked)") };
            let n = os::notify::Note { app: smooth_core::APP.into(), title, body, at: os::util::now(), ..Default::default() };
            let film = std::env::var("SMOOVE_FILM").unwrap_or_default();
            What::Banner(st.push_toast(n, Instant::now() + Duration::from_secs(60), To::Clip(film)).seq)
        }
        "banner-offer" | "banner-fetching" | "banner-updated" | "banner-crash" => {
            let (to, title, body) = match name {
                "banner-updated" => (To::Update, tr("Smoove is now {}").replace("{}", &Version::own().to_string()), tr("If something is wrong with it, please say so").to_string()),
                "banner-crash" => (To::Crash, tr("Smoove had to start again").to_string(), tr("Something went wrong in it. A report helps to find out what.").to_string()),
                _ => (To::Offer, tr("Smoove {} is here").replace("{}", "0.3.0"), tr("You have {}").replace("{}", &Version::own().to_string())),
            };
            if name == "banner-fetching" {
                st.update.stage = Stage::Fetching(0.4);
            }
            let n = os::notify::Note { app: smooth_core::APP.into(), title, body, at: os::util::now(), ..Default::default() };
            What::Banner(st.push_toast(n, Instant::now() + Duration::from_secs(60), to).seq)
        }
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        "welcome3" => What::Welcome(3),
        "privacy" | "privacy-new" => {
            st.new_here = name == "privacy-new";
            What::Privacy(false)
        }
        "privacy-read" => {
            st.privacy = (smooth_core::privacy::VERSION, 1_798_000_000);
            What::Privacy(true)
        }
        "settings-privacy" => {
            st.privacy = (smooth_core::privacy::VERSION, 1_798_000_000);
            st.wipe = Some(Wipe::Screen);
            What::Settings(Page::Privacy)
        }
        "tour" | "tour-new" => {
            st.tour_new = name == "tour-new";
            st.seen = ["pill", "search", "quick", "back", "volume"].map(String::from).into();
            What::Tour(0)
        }
        "banner-try" | "banner-tried" | "banner-hint" => {
            let f = crate::views::features::all(st).into_iter().find(|f| f.id == "resize")?;
            let (to, title, body) = match name {
                "banner-try" => (To::Try, &*f.title, f.text.as_str()),
                "banner-tried" => (To::Try, tr("That is it!"), tr("This is how it works from now on.")),
                _ => (To::Hint(smooth_core::habits::Habit::Volume), tr("A quicker way"), crate::views::features::quicker(smooth_core::habits::Habit::Volume)),
            };
            let n = os::notify::Note { app: smooth_core::APP.into(), title: title.into(), body: body.into(), at: os::util::now(), ..Default::default() };
            let seq = st.push_toast(n, Instant::now() + Duration::from_secs(60), to).seq;
            let mut was = Box::new(st.cfg.bar.clone());
            was.face.pill_width += 40.0;
            st.trying = Some(Trying { id: f.id, page: 1, real: f.real, seq, done: name == "banner-tried", was, volume: None });
            What::Banner(seq)
        }
        // `tour-stageflow-1`..`tour-stageflow-8`, optional `-beat` suffix (`tour-stageflow-3-2`).
        _ if name.starts_with("tour-stageflow-") => {
            let rest = &name["tour-stageflow-".len()..];
            let (step_s, beat) = rest.split_once('-').map_or((rest, 3u8), |(a, b)| (a, b.parse().unwrap_or(3)));
            let step: u8 = step_s.parse().ok()?;
            st.beat = beat;
            st.tour = crate::views::tour::round(st, Round::StageFlow);
            if step == 0 || step as usize > st.tour.len() {
                return None;
            }
            What::Tour(step)
        }
        // `tour-volume`, or `tour-volume-1` for a step of its picture.
        _ if name.starts_with("tour-") => {
            let (id, beat) = name[5..].split_once('-').map_or((&name[5..], 3), |(a, b)| (a, b.parse().unwrap_or(3)));
            st.beat = beat;
            st.tour = crate::views::tour::round(st, Round::All);
            What::Tour(st.tour.iter().position(|f| *f == id)? as u8 + 1)
        }
        "report" | "report-failed" | "report-sending" | "report-sent" => {
            use crate::mail::Sending;
            st.about = ["Smoove 0.5.0", "Windows 26300", "Screens: 1920×1080 at 100%", "Bar: Bottom, hides: Never, free: true, size: Large"].map(String::from).into();
            st.drafts.insert(Field::ReportName, TextBox::new("Ada"));
            st.report.files = [("screenshot of the bar.png", 184_320), ("smoove.log", 912)].map(|(n, size)| smooth_core::reports::Attachment { path: n.into(), name: n.into(), size }).into();
            if name != "report" {
                // Room to see what is below.
                st.report.files.truncate(1);
            }
            st.report.stage = match name {
                "report-failed" => Sending::Failed(tr("Too many reports for now. Please try again later.").into()),
                "report-sending" => Sending::Going(0.4),
                "report-sent" => Sending::Gone(true, "4f2a-91c0".into()),
                _ => Sending::Writing,
            };
            let mut t = TextBox::new("The bar jumps to the other screen when I plug in my monitor.\n\n1. Unplug the second screen\n2. Plug it in again, and look at the pill: it is where the clock was before, and the clock is gone until I start Smoove again.");
            t.place(18, false);
            t.place(74, true);
            st.drafts.insert(Field::ReportText, t);
            st.field = Some(Field::ReportText);
            What::Settings(Page::Report)
        }
        "users" | "users-open" | "users-none" => {
            use smooth_core::reports::{File, Report};
            let one = |n: u64, name: &str, text: &str, seen, files: &[(&str, u64, bool)]| Report {
                n,
                id: format!("{n:032x}"),
                at: st.now - n as i64 * 40_000,
                name: name.into(),
                text: text.into(),
                about: "Smoove 0.5.0\nWindows 26300\nScreens: 2560×1440 at 125%".into(),
                seen,
                files: files.iter().map(|(n, size, arrived)| File { name: (*n).into(), size: *size, arrived: *arrived }).collect(),
            };
            let all = vec![
                one(1, "Ada", "The bar jumps to the other screen when I plug in my monitor.\nIt happens every time.", false, &[("bar.png", 184_320, true), ("film.mp4", 9_400_000, false)]),
                one(2, "", "Weather shows the wrong town", false, &[]),
                one(3, "Grace", "Can the clock show seconds?", true, &[("idea.png", 40_000, true)]),
            ];
            st.inbox = crate::mail::Inbox { mine: true, unseen: 2, open: (name == "users-open").then(|| all[0].id.clone()), more: true, all, ..Default::default() };
            if name == "users-none" {
                (st.inbox.all, st.inbox.unseen, st.inbox.more) = (vec![], 0, false);
            }
            What::Settings(Page::Users)
        }
        "settings-search" => {
            st.drafts.insert(Field::SettingsSearch, TextBox::new("color"));
            st.field = Some(Field::SettingsSearch);
            What::Settings(Page::General)
        }
        "settings-vpn" | "settings-fans" => {
            (st.settings_focus, st.settings_focus_pending) = (Some(if name == "settings-vpn" { "VPN" } else { "Temperatures and fans" }), true);
            What::Settings(Page::Tools)
        }
        "settings-gestures" => {
            use smooth_core::gestures::{Dir, Event, Gesture};
            (st.cfg.gestures.enabled, st.touchpad) = (true, true);
            st.gesture_open = Some(Gesture::Swipe(3, Dir::Up));
            (st.settings_focus, st.settings_focus_pending) = (Some("Touchpad gestures"), true);
            st.pad_try = Some(crate::gestures::PadTry { fingers: 3, last: Some(Event::Did(Gesture::Swipe(3, Dir::Left))) });
            What::Settings(Page::Keys)
        }
        "settings-screens" | "settings-screens-none" => {
            let m = |id, x, y, w, h| smooth_platform::util::Monitor { id, name: format!("DISPLAY{id}"), x, y, w, h, scale: 1.0, primary: id == 1 };
            st.monitors = vec![m(1, 0, 0, 1920, 1080), m(2, -1080, -300, 1080, 1920), m(3, 1920, 0, 2560, 1440)];
            st.named = vec![(1, "one".into()), (2, "two".into()), (3, "three".into())];
            (st.primary_monitor, st.monitor_count) = (1, 3);
            let mut own = smooth_core::config::Face { edge: smooth_core::config::Edge::Right, ..st.cfg.bar.face.clone() };
            own.order = vec![Island::Status, Island::Pill, Island::Cpu];
            st.cfg.bar.all_screens = false;
            st.cfg.bar.screens.insert("two".into(), own);
            st.bar_of = if name == "settings-screens" { "two" } else { "three" }.into();
            What::Settings(Page::Bar)
        }
        "settings-sounds" => {
            use smooth_core::sounds::{Choice, SoundEvent, SoundSet};
            st.cfg.sounds.set = SoundSet::Calm;
            st.cfg.sounds.choose(SoundEvent::Message, Some(Choice::Own("own-00000001-My very own sound.wav".into())));
            (st.sound_rows, st.sound_open) = (true, Some(SoundEvent::Message));
            (st.settings_focus, st.settings_focus_pending) = (Some("Sounds"), true);
            What::Settings(Page::Alerts)
        }
        "settings-record" | "settings-taken" => {
            use smooth_core::config::{MOD_CTRL, MOD_WIN};
            use smooth_core::shortcuts::{give, Action, Combo};
            give(&mut st.cfg, Action::Search, Combo::new(MOD_WIN | MOD_CTRL, 0x46));
            give(&mut st.cfg, Action::Clips, Combo::NONE);
            let about = (name == "settings-taken").then_some((Combo::new(MOD_WIN, 0x42), Trouble::Taken(Action::Tray)));
            st.recording = Some(Recording { action: Action::Quick, about });
            What::Settings(Page::Keys)
        }
        "settings-reset-ask" => {
            st.reset_ask = Some(Instant::now());
            What::Settings(Page::General)
        }
        "settings-reset-done" => {
            for part in [Part::All, Part::Page(Page::General)] {
                st.before_reset.insert(part, vec![st.cfg.clone()]);
            }
            Part::All.copy(&Config::default(), &mut st.cfg);
            What::Settings(Page::General)
        }
        // And something was changed after it.
        "settings-reset-then" => {
            for part in [Part::All, Part::Page(Page::General)] {
                st.before_reset.insert(part, vec![st.cfg.clone()]);
            }
            What::Settings(Page::General)
        }
        "settings-search-empty" => {
            st.drafts.insert(Field::SettingsSearch, TextBox::new("zzzzzz"));
            st.field = Some(Field::SettingsSearch);
            What::Settings(Page::General)
        }
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => {
                        st.cfg.alerts.place = AlertPlace::Pill;
                        if let Some(n) = st.notes.first().cloned() {
                            st.push_toast(n, soon, To::Sender);
                        }
                    }
                    "clip" => {
                        st.cfg.alerts.place = AlertPlace::Pill;
                        let n = os::notify::Note { app: smooth_core::APP.into(), title: tr("Clip saved").into(), body: "VALORANT".into(), ..Default::default() };
                        st.push_toast(n, soon, To::Clip(std::env::var("SMOOVE_FILM").unwrap_or_default()));
                    }
                    "offer" => {
                        st.cfg.alerts.place = AlertPlace::Pill;
                        let n = os::notify::Note {
                            app: smooth_core::APP.into(),
                            aumid: String::new(),
                            title: "Smoove 0.3.0 is here".into(),
                            body: "You have 0.2.0".into(),
                            face: None,
                            ..st.notes[0].clone()
                        };
                        st.push_toast(n, soon, To::Offer);
                    }
                    "code" => {}
                    "volume" => st.volume_until = Some(soon),
                    "shutdown" => (st.timer, st.shutdown) = (None, Some(Shutdown { total: 1800, ends: Instant::now() + Duration::from_secs(284), warned: false })),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.ai = smooth_core::ask::Tool::ALL.into();
                st.models.insert(smooth_core::ask::Tool::Ollama, vec!["qwen3:4b".into(), "qwen3:8b".into(), "gemma4-e4b:latest".into()]);
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&st, &what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smoove updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, patch: 0, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), patch: None, stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
    }
    p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
    p.stroke(r, radius, 1.0, st.pal.rim);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            let up = out.scroll_to.unwrap_or(0.0).min(h - r.h).max(0.0);
            p.inner(rect(r.x, r.y - up, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = match SMALL.load(std::sync::atomic::Ordering::Relaxed) {
        true => Ctx { apps: 10, monitor: 1, w: 1280.0, h: 720.0 },
        false => Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 },
    };
    let (w, h) = match list {
        [] => (1920.0, 130.0),
        [_, _] => (1920.0, 380.0),
        [x, ..] => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list {
            [] => {
                let all = layout::islands(st, sh, &mut ctx);
                for (i, r) in all {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    glass(p, st, r, views::radius(st, &what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            // A panel where it opens on the bar.
            [_, open] => {
                let dy = if st.cfg.bar.face.edge == smooth_core::config::Edge::Bottom { h - ctx.h } else { 0.0 };
                let (all, grown) = layout::opened(st, sh, &mut ctx, Some((open, Rect::default())));
                let float = grown.is_none().then(|| (open.clone(), layout::floating(st, sh, ctx, open, Rect::default(), false)));
                for (what, r) in all.into_iter().map(|(i, r)| (if grown == Some(i) { open.clone() } else { What::Island(i) }, r)).chain(float) {
                    let r = r.offset(0.0, dy);
                    glass(p, st, r, views::radius(st, &what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            [x, ..] => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(st, x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.face.order = vec![Island::Wallpaper, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Notifications, Island::Apps, Island::Folders, Island::Ai, Island::Disk];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, french: false });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    st.flat = true;
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if picture.is_none() {
        st.accent = accent.unwrap_or(st.accent);
        st.cfg.bar.face.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.face.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    let look = &st.cfg.look;
    // Views made for a wallpaper or an accent take their colours from it.
    st.pal = match wall.is_some() || accent.is_some() {
        true => Palette::new(dark, st.accent, 0.62),
        false => Palette::with_glass(dark, Color::parse(&look.accent).unwrap_or(st.accent), Color::parse(&look.glass_colour), look.tint),
    };
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    let space = |id, name: &str, apps: &[&str]| {
        let windows = apps.iter().map(|a| smooth_core::spaces::Kept { app: a.to_string(), ..Default::default() }).collect();
        smooth_core::spaces::Space { id, name: name.into(), windows, stage: None }
    };
    st.spaces = vec![
        space(1, "Work", &["MSEdge", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "MSEdge"]),
        space(2, "Drawing", &["Microsoft.Paint_8wekyb3d8bbwe!App", "Microsoft.Windows.Explorer"]),
    ];
    st.space_now = Some(1);
    {
        use smooth_core::folders::{add_folder, add_item, set_folder_icon, set_folder_view, FolderItem, FolderView};
        let apps_fid = add_folder(&mut st.folders, "Apps");
        set_folder_view(&mut st.folders, apps_fid, FolderView::Both);
        set_folder_icon(&mut st.folders, apps_fid, "glyph:apps");
        for (name, target) in [
            ("Excel", r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE"),
            ("Microsoft Edge", "MSEdge"),
            ("OneDrive", r"C:\Program Files\Microsoft OneDrive\OneDrive.exe"),
            ("Word", r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE"),
            ("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            ("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            ("Notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
        ] {
            add_item(&mut st.folders, apps_fid, FolderItem { id: 0, name: name.into(), target: target.into(), args: String::new(), icon: String::new() });
        }
        let games_fid = add_folder(&mut st.folders, "Games");
        set_folder_view(&mut st.folders, games_fid, FolderView::Both);
        set_folder_icon(&mut st.folders, games_fid, "glyph:game");
        for (name, target) in [("Steam", "steam://open/main"), ("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App")] {
            add_item(&mut st.folders, games_fid, FolderItem { id: 0, name: name.into(), target: target.into(), args: String::new(), icon: String::new() });
        }
        let tools_fid = add_folder(&mut st.folders, "Tools");
        set_folder_view(&mut st.folders, tools_fid, FolderView::Icon);
        set_folder_icon(&mut st.folders, tools_fid, "glyph:wrench");
        for (name, target) in [
            ("Smoove Docs", "https://github.com/moadbakouch/smoove"),
            ("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),
            ("Explorer", "Microsoft.Windows.Explorer"),
        ] {
            add_item(&mut st.folders, tools_fid, FolderItem { id: 0, name: name.into(), target: target.into(), args: String::new(), icon: String::new() });
        }
        st.folder_edit = Some(apps_fid);
        st.drafts.insert(Field::FolderName, TextBox::new("Apps"));
    }
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
        stepped: None,
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB };
    st.stats = os::stats::Stats { ready: true, cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953), disk('D', "Games", 120, 1862)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.vpn = crate::vpn::Vpn::example();
    st.fans = crate::fans::Fans::example(false);
    st.net_apps = [(r"C:\Program Files\BraveSoftware\brave.exe", 1.1e6, 6.4e4), (r"C:\Apps\Discord\Discord.exe", 2.1e5, 2.4e4), (r"C:\Apps\Spotify\Spotify.exe", 9e4, 4e3)]
        .map(|(exe, down, up)| os::stats::NetApp { exe: exe.into(), pids: vec![(4242, 1)], rate_bps: down + up, down, up })
        .into();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), pids: vec![(100, 1)], cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let wa_note = os::notify::Note {
        id: 1,
        uid: 1,
        app: "WhatsApp".into(),
        aumid: "MSEdge".into(),
        title: "Olek Kowal".into(),
        body: "Are we still on for tomorrow? I can bring the prints.".into(),
        at: utc - 240,
        active: true,
        inputs: vec![smooth_core::toast::ToastInput::Text { id: "quickReplyInputBoxId".into(), title: String::new(), placeholder: "Type a reply".into(), default: String::new() }],
        actions: vec![
            smooth_core::toast::ToastAction {
                content: "Send".into(),
                arguments: "action=Reply".into(),
                activation: smooth_core::toast::ActivationType::Background,
                input_id: Some("quickReplyInputBoxId".into()),
                context_menu: false,
                style: smooth_core::toast::ButtonStyle::Normal,
                tooltip: String::new(),
            },
            smooth_core::toast::ToastAction {
                content: "Mute chat for 8 hours".into(),
                arguments: "action=Mute".into(),
                activation: smooth_core::toast::ActivationType::Background,
                input_id: None,
                context_menu: true,
                style: smooth_core::toast::ButtonStyle::Normal,
                tooltip: String::new(),
            },
        ],
        ..Default::default()
    };
    let cal_note = os::notify::Note {
        id: 2,
        uid: 2,
        app: "Calendar".into(),
        aumid: "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into(),
        title: "Design review".into(),
        body: "Starts in 15 minutes in the small room".into(),
        at: utc - 3000,
        active: true,
        actions: vec![
            smooth_core::toast::ToastAction {
                content: "Join".into(),
                arguments: "https://example.com".into(),
                activation: smooth_core::toast::ActivationType::Protocol,
                input_id: None,
                context_menu: false,
                style: smooth_core::toast::ButtonStyle::Success,
                tooltip: String::new(),
            },
            smooth_core::toast::ToastAction {
                content: "Snooze".into(),
                arguments: "snooze".into(),
                activation: smooth_core::toast::ActivationType::System,
                input_id: None,
                context_menu: false,
                style: smooth_core::toast::ButtonStyle::Normal,
                tooltip: String::new(),
            },
        ],
        ..Default::default()
    };
    st.note_store.sync(vec![wa_note, cal_note], false, utc);
    st.sync_notes_view();
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found::default();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices("", 12);
    st.wallpaper_now = st.wallpapers.get(1).cloned().unwrap_or_default();
    st.towns = vec![];
    st
}
