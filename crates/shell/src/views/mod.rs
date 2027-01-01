//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod banner;
pub mod bar;
pub mod camera;
pub mod clips;
pub mod emoji;
pub mod fans;
pub mod features;
pub mod folders;
pub mod home;
pub mod live;
pub mod menu;
pub mod notes;
pub mod phone_mirror;
pub mod preview;
mod privacy;
pub mod quick;
pub mod reports;
pub mod run;
pub mod settings;
pub mod shelf;
pub mod shutdown;
pub mod smoovedrop;
pub mod start;
pub mod switcher;
pub mod tour;
pub mod update;
pub mod voice;
pub mod vpn;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    /// The picture in the introduction.
    pub const SCENE: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const UPDATE: u32 = 1 << 23;
    pub const SECONDS: u32 = 1 << 24;
    /// A pill is being dragged. Nothing has to be painted, the pills only move.
    pub const PLACE: u32 = 1 << 25;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Home => tr("Home").into(),
        What::PillApps => tr("Apps in the pill").into(),
        What::BarApps => tr("Apps on the bar").into(),
        What::StartApps => tr("Apps in Start").into(),
        What::Notifications => tr("Notifications").into(),
        What::Start => tr("Start").into(),
        What::Code => tr("Login code").into(),
        What::Clips => tr("Clipboard").into(),
        What::Run => tr("Run").into(),
        What::Emoji => tr("Emoji").into(),
        What::Preview => tr("Preview").into(),
        What::Shot => tr("Screenshot").into(),
        What::Update => tr("New version").into(),
        What::Shutdown => tr("Shut down in").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Calendar => tr("Calendar").into(),
        What::Windows(id) => st.app_name(id),
        What::FolderMenu(id) => st.folder(st.folder_shown(*id)).map_or_else(|| tr("App folders").into(), |f| if f.name.trim().is_empty() { tr("Folder").into() } else { f.name.clone() }),
        What::Folders => tr("App folders").into(),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Privacy(_) => tr("Privacy").into(),
        What::Tour(n) => match tour::page(st, *n) {
            Some(f) => format!("{}. {} {}", f.title, f.whom, f.text),
            None => tr("Get to know Smoove").into(),
        },
        What::Voice => tr("Voice").into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) => t.clone(),
        What::AppVolume => tr("Volume").into(),
        What::Banner(_) => tr("Notification").into(),
        What::Folded => tr("Show the bar").into(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => UPDATE | PILL | MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS,
        What::Island(I::Notifications) => NOTES | VIEW,
        What::Island(I::Status) => CLOCK | SECONDS | NET | SOUND | POWER | WEATHER | PRIVACY | TRAY,
        What::Island(I::Apps) => APPS | ICONS | PILL | MEDIA | TIMER | NOTES | AGENDA | CLOCK | SOUND | LISTS,
        What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::Memory | I::Cpu | I::Disk | I::Network) => STATS,
        What::Island(I::Fans) | What::Widget(I::Fans) | What::Widget(I::Memory | I::Cpu | I::Disk) => STATS | ICONS | VIEW,
        What::Widget(I::Network) => STATS | NET | ICONS | VIEW,
        What::Island(I::Ai) => LIMITS | CLOCK,
        What::Widget(I::Ai) => LIMITS | CLOCK | ICONS,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Menu(Menu::Pill(I::Wallpaper)) => WALL | VIEW,
        What::Island(I::Spaces) => VIEW | LISTS,
        What::Island(I::Folders) => VIEW | ICONS,
        What::Island(I::SmooveDrop | I::Camera | I::PhoneMirror | I::KeepAwake | I::Shelf) => VIEW | NET | ICONS | TIMER,
        What::Widget(I::Spaces) => VIEW | LISTS | EDIT | ICONS,
        What::Widget(I::SmooveDrop | I::Camera | I::PhoneMirror | I::Shelf) => VIEW | EDIT | NET | ICONS,
        What::Widget(I::KeepAwake) => VIEW | EDIT | TIMER | CLOCK,
        What::Island(I::Vpn) | What::Widget(I::Vpn) | What::Menu(Menu::Pill(I::Vpn)) => NET | VIEW | EDIT,
        What::Widget(_) => VIEW,
        What::FolderMenu(_) => VIEW | ICONS | APPS,
        What::Folders => VIEW | ICONS | APPS | EDIT,
        What::PillApps | What::BarApps | What::StartApps => APPS | ICONS | EDIT | VIEW,
        What::Home => MEDIA | TIMER | NOTES | ICONS | APPS | AGENDA | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::Notifications => NOTES | ICONS | CLOCK | VIEW | EDIT,
        What::Start => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Run => EDIT | VIEW,
        What::Emoji => EDIT | VIEW,
        What::Preview => VIEW | ICONS,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Update => UPDATE | VIEW,
        What::Shutdown => TIMER | EDIT | VIEW | CLOCK,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | TRAY | ICONS | VIEW | EDIT | TIMER | MEDIA,
        What::Weather => WEATHER,
        What::Calendar => CLOCK | AGENDA | LISTS | WEATHER | EDIT | VIEW,
        What::Windows(_) => APPS | ICONS | MEDIA | SOUND | STATS,
        What::Carried(_) => APPS | ICONS,
        What::Menu(_) => VIEW,
        What::Tip(_) | What::Folded => 0,
        What::AppVolume => SOUND | ICONS | VIEW,
        What::Banner(_) => NOTES | ICONS | UPDATE | EDIT | VIEW,
        What::Settings(_) => VIEW | EDIT | ICONS | UPDATE | LIMITS,
        What::Welcome(_) | What::Privacy(_) => VIEW | EDIT | ICONS | UPDATE,
        What::Tour(_) => VIEW | ICONS | SCENE,
        What::Voice => VIEW | SEARCH,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        What::Island(I::Pill) => (
            match st.pill() {
                Pill::Media => format!("m{}", st.track.as_ref().map_or("", |t| t.title.as_str())),
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Toast => st.pill_toast().map_or(String::new(), |t| format!("t{}{}", t.seq, t.note.title)),
                p => format!("{p:?}"),
            },
            String::new(),
        ),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::PillApps | What::BarApps | What::StartApps => (format!("{w:?}"), st.draft(Field::PillApps).to_string()),
        What::Home => ("home".into(), format!("{:?}{:?}{:?}", st.home_tab, st.tab, st.cfg.alerts.sort)),
        What::Notifications => ("notes".into(), format!("{:?}", st.cfg.alerts.sort)),
        What::Clips => ("clips".into(), format!("{:?}", st.sort)),
        // The results are chrome, not a list, and the panel changes size: a page change.
        // One answer is a list like any other: a new question brings a new one.
        What::Start if st.chatting && st.ask_view != AskView::Talk => ("ask".into(), format!("{:?}{}", st.ask_view, st.ai.is_empty())),
        What::Start if st.chatting => ("ask".into(), st.chat.as_ref().map_or(String::new(), |c| format!("{}{:?}{}", c.id, c.who(), c.turns.last().map_or("", |t| &t.question)))),
        What::Start => (format!("start{:?}{}", st.start_style(), st.draft(Field::Search).trim().is_empty()), String::new()),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(p) => ("settings".into(), if st.draft(Field::SettingsSearch).trim().is_empty() { format!("{p:?}") } else { "search".into() }),
        // As icons it is another page than as a list.
        What::FolderMenu(id) => (format!("fm{id}/{}{:?}", st.folder_shown(*id), st.folder(st.folder_shown(*id)).map(|f| f.layout)), String::new()),
        What::Folders => ("settings".into(), if st.draft(Field::SettingsSearch).trim().is_empty() { "folders".into() } else { "search".into() }),
        What::Banner(seq) => (st.toast_by_seq(*seq).map_or_else(|| format!("b{seq}"), |t| format!("b{}{}", t.seq, t.note.title)), String::new()),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Folded => (bar::pill_h(st, ctx.monitor), bar::pill_h(st, ctx.monitor)),
        What::Home => home::size(st, ctx),
        What::PillApps | What::BarApps => home::choose_size(ctx),
        What::StartApps => start::choose_size(ctx),
        What::Notifications => notes::size(st, sh, ctx),
        What::Start => start::size(st, sh, ctx),
        What::Code => bar::CODE_SIZE,
        What::Clips => clips::size(ctx),
        What::Run => run::size(st, ctx),
        What::Emoji => emoji::size(ctx),
        What::Preview => preview::size(st, ctx),
        What::Shot => clips::shot_size(st),
        What::Update => update::size(st, sh, ctx),
        What::Shutdown => shutdown::size(st),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::size(st, ctx, w),
        What::Calendar => home::calendar_panel_size(st, ctx),
        What::FolderMenu(id) => folders::menu_size(st, sh, ctx, *id),
        What::Folders => folders::manage_size(st, ctx),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Tip(t) => {
            let w = t.lines().map(|l| sh.measure(l, 12.5, 400, None).0).fold(0.0, f32::max).min(TIP).ceil();
            let h = if one_line(sh, t) { 30.0 } else { sh.measure(t, 12.5, 400, Some(w + 1.0)).1.min(300.0).ceil() + 16.0 };
            (w + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, h)
        }
        What::AppVolume => bar::APP_MIXER_SIZE,
        What::Banner(seq) => banner::size(st, sh, *seq),
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
        What::Privacy(all) => privacy::size(*all, ctx),
        What::Tour(_) => tour::SIZE,
        What::Voice => voice::size(st, ctx),
    }
}

/// Where one page or submenu lies from another: 1 forward/below, -1 back/above.
pub fn toward(a: &What, b: &What) -> f32 {
    use crate::state::Menu;
    let menu_depth = |m: &Menu| -> u8 {
        match m {
            Menu::DesktopView
            | Menu::DesktopSort
            | Menu::DesktopNew
            | Menu::ExplorerBgNew
            | Menu::ExplorerSendTo
            | Menu::OpenWith
            | Menu::TitlebarSnap(_)
            | Menu::TitlebarMove(_)
            | Menu::SwitchPill(_)
            | Menu::FolderInto(_)
            | Menu::Power => 1,
            _ => 0,
        }
    };
    match (a, b) {
        (What::Settings(a), What::Settings(b)) if a != b => {
            let at = |p: &crate::state::Page| settings::order(*p);
            if at(b) > at(a) {
                1.0
            } else {
                -1.0
            }
        }
        (What::Menu(a), What::Menu(b)) if a != b => {
            let (da, db) = (menu_depth(a), menu_depth(b));
            if db > da {
                1.0
            } else if db < da {
                -1.0
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}
/// Whether rows come and go in its list while it stays as it is.
pub fn settles(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Quick(_) | What::Folders)
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::AppVolume, What::AppVolume)) || matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// Longer tips go on in the next line.
const TIP: f32 = 420.0;
fn one_line(sh: &Shared, t: &str) -> bool {
    !t.contains('\n') && sh.measure(t, 12.5, 400, None).0 <= TIP
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

/// Corner radius of the glass.
pub fn radius(st: &State, w: &What, h: f32) -> f32 {
    // Windows 10 knows no windows with round corners.
    if st.desk != 0 && matches!(w, What::Settings(_) | What::Folders) && !smooth_platform::util::win11() {
        return 0.0;
    }
    let round = match w {
        What::Island(_) | What::Folded => (h / 2.0).min(24.0),
        What::Menu(_) | What::FolderMenu(_) => 18.0,
        What::Carried(_) => 15.0,
        What::Tip(_) => 11.0,
        What::AppVolume => 22.0,
        What::Banner(_) => banner::RADIUS,
        What::Start if h <= start::PILL_H + 6.0 => h / 2.0,
        What::Start | What::StartApps => 26.0,
        What::Voice => 28.0,
        What::Widget(_) | What::Weather | What::Calendar | What::Windows(_) => 24.0,
        _ => 28.0,
    };
    round * st.cfg.look.corners
}

pub fn draw(ui: &mut Ui, w: &What) {
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Folded => bar::folded(ui),
        What::Home => home::draw(ui),
        What::Calendar => home::draw_calendar_panel(ui),
        What::PillApps => home::choose(ui, Pins::Pill),
        What::BarApps => home::choose(ui, Pins::Bar),
        What::StartApps => home::choose(ui, Pins::Start),
        What::Notifications => notes::draw(ui),
        What::Start => start::draw(ui),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Run => run::draw(ui),
        What::Emoji => emoji::draw(ui),
        What::Preview => preview::draw(ui),
        What::Shot => clips::shot(ui),
        What::Update => update::draw(ui),
        What::Shutdown => shutdown::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::FolderMenu(id) => folders::menu_draw(ui, *id),
        What::Folders => folders::manage_draw(ui),
        What::Menu(m) => menu::draw(ui, m),
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            if one_line(ui.p.shared(), t) {
                ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text)
            } else {
                ui.para(t, a.inset(10.5, 8.0), 12.5, ui.c.text);
            }
        }
        What::AppVolume => bar::app_volume(ui),
        What::Banner(seq) => banner::draw(ui, *seq),
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
        What::Privacy(all) => privacy::draw(ui, *all),
        What::Tour(n) => tour::draw(ui, *n),
        What::Voice => voice::draw(ui),
    }
    // The pill changes by itself: a tip about what it said would outlive it.
    if !matches!(w, What::Island(smooth_core::config::Island::Pill)) {
        ui.settle();
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    match w {
        What::Home => home::body(ui),
        What::PillApps => home::choose_body(ui, Pins::Pill),
        What::BarApps => home::choose_body(ui, Pins::Bar),
        What::StartApps => home::choose_body(ui, Pins::Start),
        What::Notifications => notes::body(ui),
        What::Start => start::body(ui),
        What::Clips => clips::body(ui),
        What::Emoji => emoji::body(ui),
        What::Preview => preview::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Privacy(_) => privacy::body(ui),
        What::Folders => folders::manage_body(ui),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        What::Menu(m) => menu::body(ui, m),
        _ => {}
    }
    ui.settle();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home);
        assert_eq!(change(&home, &todo), Change::Content);
        st.month = true;
        assert_eq!(change(&todo, &key(&st, &What::Home)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        assert_eq!(change(&key(&st, &What::Settings(Page::Apps)), &key(&st, &What::Folders)), Change::Content);
        let clips = key(&st, &What::Clips);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips)), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
    }
}
