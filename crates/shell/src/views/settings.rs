//! Settings, and the search through them.
use super::bar::{limit, utc};
use super::start::how;
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::MOD_WIN;
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::Version;
use smooth_core::search::settings_score;
use smooth_core::shortcuts::{self, Action, Combo, No};
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 940.0;
pub const H: f32 = 660.0;
const NAV: f32 = 238.0;
pub const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 8.0;
/// Between two rows that belong together.
const ROW_GAP: f32 = 4.0;
/// Where the words begin after an icon.
const ROW_ICON: f32 = 34.0;
const MAX_SEARCH_HITS: usize = 30;

/// The picture of a page, as large as fits into `r`.
fn page_icon(ui: &Ui, p: Page, r: Rect) {
    use smooth_core::color::rgb;
    macro_rules! drawing {
        ($f:literal) => {
            return ui.p.drawing(include_bytes!(concat!("../../assets/settings/", $f, ".svg")), r)
        };
    }
    // There is no coloured one of these in the collection.
    let (glyph, colour) = match p {
        Page::General => drawing!("settings"),
        Page::Look => drawing!("paint_brush"),
        Page::Bar => drawing!("content_view"),
        Page::Apps => drawing!("apps"),
        Page::Windows => drawing!("board"),
        Page::Search => drawing!("search_visual"),
        Page::Alerts => drawing!("alert"),
        Page::Ai => drawing!("bot_sparkle"),
        Page::Devices => drawing!("phone_laptop"),
        Page::Tools => drawing!("wrench_screwdriver"),
        Page::Feeds => drawing!("weather_sunny_low"),
        Page::Privacy => drawing!("shield_checkmark"),
        Page::Hints => drawing!("lightbulb"),
        Page::Users => drawing!("people"),
        Page::Keys => (g::KEYBOARD_FULL, rgb(0x6b7f99)),
        Page::Games => (g::GAME_FULL, rgb(0x2fa84f)),
        Page::About | Page::Report => (g::INFO_FULL, rgb(0x1e88e5)),
    };
    ui.p.icon(glyph, r, r.h * 0.9, colour);
}

fn page_info(p: Page) -> (char, &'static str, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General"), tr("Name, language, clock and Windows")),
        Page::Look => (g::BRUSH, tr("Appearance"), tr("Theme, glass, size, corners, colours and motion")),
        Page::Bar => (g::DOCK, tr("Bar and pill"), tr("Bar position, hiding, islands, pill sections and media")),
        Page::Apps => (g::APPS, tr("Apps and folders"), tr("Dock apps, folders, badges and icon behaviour")),
        Page::Windows => (g::SPACES, tr("Windows and StageFlow"), tr("StageFlow, Alt + Tab switcher, snap zones, pairs and workspaces")),
        Page::Games => (g::GAME, tr("Games"), tr("Staying out of the way while you play")),
        Page::Search => (g::SEARCH, tr("Start and search"), tr("Start layout, web engine and file indexing")),
        Page::Alerts => (g::BELL, tr("Notifications"), tr("Banners, notification centre, codes and muted apps")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts and menus"), tr("System shortcuts, Smoove Preview, desktop and Explorer menus")),
        Page::Ai => (g::AI, tr("AI"), tr("Assistants, local models, usage limits and alerts")),
        Page::Devices => (g::PHONE, tr("Phone and devices"), tr("Phone Mirroring, SmooveDrop and Camera Mirror")),
        Page::Tools => (g::SUN, tr("Tools and utilities"), tr("Admin Helper, Keep awake, File Shelf, network, fans and VPN")),
        Page::Feeds => (g::GLOBE, tr("Weather and calendars"), tr("Weather forecast and calendar feeds")),
        Page::Privacy => (g::SHIELD, tr("Privacy"), tr("Local storage, clipboard history and network use")),
        Page::Hints => (g::LAMP, tr("Hints"), tr("What is easy to miss, all in one place")),
        Page::About => (g::INFO, tr("About"), tr("Version, updates and application controls")),
        Page::Report => (g::SEND, tr("Report a bug"), tr("It goes straight to the maker of Smoove")),
        Page::Users => (g::PERSON, tr("Users"), tr("What people wrote about bugs")),
    }
}

fn nav_groups(mine: bool) -> [&'static [Page]; 4] {
    [
        &[Page::General, Page::Look, Page::Bar, Page::Apps],
        &[Page::Windows, Page::Search, Page::Alerts, Page::Keys, Page::Games],
        &[Page::Ai, Page::Devices, Page::Tools, Page::Feeds],
        if mine { &[Page::Privacy, Page::Hints, Page::About, Page::Users] } else { &[Page::Privacy, Page::Hints, Page::About] },
    ]
}

pub fn island_icon(i: Island) -> char {
    match i {
        Island::Status => g::CLOCK,
        Island::Pill => g::HOME,
        Island::Notifications => g::BELL,
        Island::Apps => g::APPS,
        Island::Folders => g::FOLDER,
        Island::Memory => g::MEMORY,
        Island::Cpu => g::CPU,
        Island::Disk => g::DISK,
        Island::Network => g::NETWORK,
        Island::Ai => g::BOLT,
        Island::ScreenTime => g::CLOCK,
        Island::Wallpaper => g::PICTURE,
        Island::Spaces => g::SPACES,
        Island::SmooveDrop => g::DROP,
        Island::Camera => g::CAMERA,
        Island::PhoneMirror => g::PHONE,
        Island::KeepAwake => g::PLUG[1],
        Island::Shelf => g::FOLDER,
        Island::Vpn => g::SHIELD,
        Island::Fans => g::DEGREES,
    }
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Pill => tr("Pill"),
        Island::Notifications => tr("Notifications"),
        Island::Apps => tr("Apps"),
        Island::Folders => tr("App folders"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::Spaces => tr("Workspaces"),
        Island::SmooveDrop => "SmooveDrop",
        Island::Camera => tr("Camera Mirror"),
        Island::PhoneMirror => tr("Phone Mirroring"),
        Island::KeepAwake => tr("Keep awake"),
        Island::Shelf => tr("File Shelf"),
        Island::Vpn => "VPN",
        Island::Fans => tr("Temperatures and fans"),
    }
}

/// Draws the navigation of Settings (a coloured picture for each page, groups with a line between them, a field to search) and returns the remaining right-hand content area.
pub fn draw_nav(ui: &mut Ui, active: Option<Page>, folders_active: bool) -> Rect {
    let c = ui.c;
    let searching = !ui.st.draft(Field::SettingsSearch).trim().is_empty();

    let mut a = ui.p.area();
    let sidebar_w = (a.w * 0.30).clamp(160.0, NAV);
    let sidebar_bg = a.cut_left(sidebar_w);
    let sb_tint = if c.dark { smooth_core::color::Color::WHITE.alpha(0.025) } else { smooth_core::color::Color::BLACK.alpha(0.025) };
    ui.p.fill(sidebar_bg.inset(4.0, 4.0), 12.0, sb_tint);
    let mut nav = sidebar_bg.inset(11.0, 12.0);

    let groups = nav_groups(ui.st.inbox.mine);
    let count = groups.iter().map(|g| g.len()).sum::<usize>() as f32;
    if nav.h >= 82.0 + count * 15.0 {
        let mut top = nav.cut_top(30.0);
        top.cut_left(5.0);
        mark(ui, top.cut_left(20.0).center(18.0, 18.0));
        top.cut_left(8.0);
        let ver = format!("v{}", Version::own());
        let vw = ui.p.measure(&ver, 10.5, 500) + 10.0;
        let vr = top.cut_right(vw).center(vw, 18.0);
        ui.p.fill(vr, 6.0, c.well);
        ui.center(&ver, vr, 10.5, 500, c.faint);
        ui.text(smooth_core::APP, top, 14.5, 600, c.text);
        nav.cut_top(6.0);
    }

    let search_r = nav.cut_top(30.0);
    draw_search_box(ui, search_r, searching);
    nav.cut_top(9.0);

    let compact = nav.h < count * 22.0 + 3.0 * 9.0;
    let div_h = if compact { 3.0 } else { 9.0 };
    let total_divs = (groups.len().saturating_sub(1)) as f32 * div_h;
    let row = ((nav.h - total_divs) / count).clamp(11.0, 31.0);
    let icon_box = (row - 5.0).clamp(11.0, 21.0);
    let row_pad_y = if row < 18.0 { 0.5 } else { 1.0 };
    for (gi, pages) in groups.into_iter().enumerate() {
        if gi > 0 {
            let d = nav.cut_top(div_h);
            ui.p.fill(rect(d.x + 8.0, d.cy(), d.w - 16.0, 1.0), 0.0, c.line);
        }
        for &x in pages {
            let r = nav.cut_top(row).inset(0.0, row_pad_y);
            let on = !searching && (active.is_some_and(|p| x == p || x == Page::About && p == Page::Report) || (folders_active && x == Page::Apps));
            let name = page_info(x).1;
            if on {
                ui.p.fill(r, 6.0, c.text.alpha(0.08));
                // The mark slides from page to page, inside an area that stays.
                let h = (r.h * 0.52).round();
                ui.moving("n", "page", sidebar_bg, vec![(rect(r.x - sidebar_bg.x, r.cy() - h / 2.0 - sidebar_bg.y, 3.0, h), 1.5, c.accent)], false);
            }
            ui.spot(r, name, 6.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
            let mut q = r.inset(10.0, 0.0);
            page_icon(ui, x, q.cut_left(icon_box).center(icon_box, icon_box));
            q.cut_left(10.0);
            ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
            if x == Page::About && ui.st.update.newer().is_some() || x == Page::Users && ui.st.inbox.unseen > 0 {
                ui.p.circle(r.right() - 10.0, r.cy(), 3.5, c.accent);
            }
        }
    }

    ui.p.fill(rect(a.x, a.y, 1.0, a.h), 0.0, c.line);
    a
}

/// The name of a page, after the one it belongs to, and what is on it.
pub fn title(ui: &mut Ui, r: Rect, parent: Option<Page>, name: &str, sub: &str) {
    let c = ui.c;
    let parent = parent.map(|p| (p, page_info(p).1));
    let width = |size: f32| ui.p.measure(name, size, 600) + parent.map_or(0.0, |b| ui.p.measure(b.1, size, 600) + 32.0);
    // Without room for both, its own name is the one that matters.
    let (size, before) = [22.0, 19.0, 16.0].into_iter().find(|s| width(*s) <= r.w).map_or((19.0, None), |s| (s, parent));
    let mut row = rect(r.x, r.y, r.w, 29.0);
    if let Some((page, label)) = before {
        let w = ui.p.measure(label, size, 600) + 2.0;
        let back = row.cut_left(w);
        ui.text(label, back, size, 600, c.dim);
        ui.spot(back.inset(-5.0, 0.0), label, 6.0, Act::Open(What::Settings(page)));
        ui.p.icon(g::RIGHT, row.cut_left(30.0), 12.0, c.dim);
    }
    ui.text(name, row, size, 600, c.text);
    ui.text(sub, rect(r.x, r.y + 30.0, r.w, 17.0), 12.5, 400, c.dim);
}

pub fn draw(ui: &mut Ui, p: Page) {
    let query = ui.st.draft(Field::SettingsSearch).trim().to_string();
    let searching = !query.is_empty();

    let mut a = draw_nav(ui, Some(p), false).inset(26.0, 16.0);
    let mut head = a.cut_top(48.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    if ui.st.desk != 0 {
        ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::MINIMIZE, tr("Minimise"), Act::Minimize);
    }
    if !searching {
        page_reset(ui, &mut head, p);
    }

    if searching {
        let hits = collect_hits(ui, &query);
        head.cut_right(6.0);
        let cw = ui.button_width(false, tr("Clear search"));
        ui.button(head.cut_right(cw).center(cw, 30.0), None, tr("Clear search"), Kind::Normal, Act::SettingsQuery(String::new()));
        head.cut_right(8.0);

        let sub = if hits.is_empty() { tr("No matching settings").to_string() } else { plural(hits.len() as u64, "matching setting", "matching settings", ["réglage trouvé", "réglages trouvés"]) };
        title(ui, head, None, tr("Search results"), &sub);
        a.cut_top(10.0);

        let h = measure_search(ui, a.w, &query, &hits);
        ui.out.body = Some((a, h + 16.0));
    } else {
        let (_, name, sub) = page_info(p);
        title(ui, head, (p == Page::Report).then_some(Page::About), name, sub);
        a.cut_top(10.0);

        let (h, scroll_to) = {
            let mut l = List::normal(ui, rect(0.0, 0.0, a.w, 1e5), true);
            rows(&mut l, p);
            (1e5 - l.a.h, l.found_y)
        };
        ui.out.body = Some((a, h + 16.0));
        if ui.st.settings_focus_pending {
            ui.out.scroll_to = scroll_to.map(|y| (y - 12.0).max(0.0));
        }
    }
}

/// Puts one page back to how it came, or takes that back. Nothing where there is nothing to do.
fn page_reset(ui: &mut Ui, head: &mut Rect, p: Page) {
    let part = Part::Page(p);
    let reset = (!part.is_default(&ui.st.cfg)).then(|| (tr("Back to default"), Act::Reset(part)));
    let undo = ui.st.can_undo(part).then(|| (tr("Undo"), Act::ResetUndo(part)));
    for (label, act) in reset.into_iter().chain(undo) {
        head.cut_right(6.0);
        let w = ui.p.measure(label, 13.0, 600) + 32.0;
        ui.button(head.cut_right(w).center(w, 32.0), None, label, Kind::Normal, act).detail = page_info(p).1.into();
    }
    head.cut_right(8.0);
}

/// Everything at once: a question first, and a way back after it.
fn reset_all(l: &mut List) {
    let st = l.ui.st;
    let part = Part::All;
    let (title, sub) = (tr("Reset all settings"), tr("Every page and the quick settings. To-dos, copied things and workspaces stay."));
    l.tags("reset default defaults factory restore everything original start over clear undo");
    if part.is_default(&st.cfg) {
        return match st.can_undo(part) {
            true => l.button(tr("Everything is back to default"), tr("Your own settings can come back until Smoove is closed"), tr("Undo"), Act::ResetUndo(part)),
            false => drop(l.row(title, tr("Everything is as it came"), 0.0)),
        };
    }
    if !l.begin_item(title, sub) {
        return;
    }
    let Some(r) = l.slot(110.0) else { return };
    let c = l.ui.c;
    let mut q = r.inset(ROW_PAD, 0.0);
    q.cut_top(10.0);
    let asked = st.reset_ask.is_some();
    if asked {
        l.ui.text(tr("Reset all settings?"), q.cut_top(20.0), 13.5, 600, c.text);
        l.ui.text(tr("Your pinned apps, own icons, colours, town and calendar addresses go too."), q.cut_top(18.0), 12.0, 400, c.dim);
    } else {
        l.ui.text(title, q.cut_top(20.0), 13.5, 400, c.text);
        l.ui.text(sub, q.cut_top(18.0), 12.0, 400, c.faint);
    }
    q.cut_top(8.0);
    let row = q.cut_top(42.0);
    if asked {
        let [no, yes] = row.columns(2, 8.0)[..] else { return };
        l.ui.button(no, None, tr("Cancel"), Kind::Normal, Act::ResetAsk(false));
        l.ui.button(yes, None, tr("Reset everything"), Kind::Primary, Act::Reset(part));
    } else {
        let mut row = row;
        if st.can_undo(part) {
            let w = l.ui.p.measure(tr("Undo the last reset"), 13.0, 600) + 40.0;
            l.ui.button(row.cut_right(w), None, tr("Undo the last reset"), Kind::Normal, Act::ResetUndo(part));
            row.cut_right(8.0);
        }
        l.ui.button(row, Some(g::RESTART), tr("Reset everything"), Kind::Normal, Act::ResetAsk(true)).detail = sub.into();
    }
}

fn draw_search_box(ui: &mut Ui, r: Rect, has_text: bool) {
    let c = ui.c;
    let on = ui.st.field == Some(Field::SettingsSearch);
    ui.p.fill(r, 11.0, if on { c.raised } else { c.well });
    if on {
        ui.p.stroke(r, 11.0, 1.2, c.accent.alpha(0.65));
    }
    let mut inner = r.inset(10.0, 0.0);
    ui.p.icon(g::SEARCH, inner.cut_left(16.0), 13.5, if on { c.accent } else { c.dim });
    inner.cut_left(7.0);
    let clear_r = has_text.then(|| inner.cut_right(22.0).center(20.0, 20.0));
    if has_text {
        inner.cut_right(4.0);
    }
    let field_spot = if has_text { rect(r.x, r.y, r.w - 32.0, r.h) } else { r };
    let s = ui.spot(field_spot, tr("Search settings…"), 11.0, Act::Field(Field::SettingsSearch));
    s.role = Role::Field;
    s.glow = None;
    ui.edit(inner, Field::SettingsSearch, tr("Search settings…"), 12.5);
    if let Some(cr) = clear_r {
        ui.p.fill(cr, 10.0, c.track);
        ui.p.icon(g::CLOSE, cr, 9.5, c.dim);
        ui.spot(cr, tr("Clear search"), 10.0, Act::SettingsQuery(String::new()));
    }
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    let query = ui.st.draft(Field::SettingsSearch).trim().to_string();
    if query.is_empty() {
        let mut l = List::normal(ui, a, false);
        rows(&mut l, p);
    } else {
        let hits = collect_hits(ui, &query);
        paint_search(ui, a, &query, &hits);
    }
}

#[derive(Clone)]
pub struct Hit {
    page: Page,
    seq: usize,
    section: &'static str,
    score: i32,
}

fn collect_hits(ui: &mut Ui, query: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for p in Page::ALL {
        let mut l = List {
            ui,
            a: rect(0.0, 0.0, 600.0, 1e5),
            mode: Mode::Collect { query, page: p, hits: &mut hits },
            section: "",
            seq: 0,
            in_group: false,
            sections: 0,
            tags: "",
            icon: None,
            glyph: None,
            focus_raw: None,
            focus_tr: None,
            in_focus: false,
            found_y: None,
        };
        rows(&mut l, p);
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then((a.page as usize).cmp(&(b.page as usize))).then(a.seq.cmp(&b.seq)));
    hits.truncate(MAX_SEARCH_HITS);
    hits
}

fn matching_pages(query: &str) -> Vec<(Page, i32)> {
    let mut v: Vec<(Page, i32)> = Page::ALL
        .into_iter()
        .filter_map(|p| {
            let (_, name, sub) = page_info(p);
            settings_score(query, name, sub, "", name, "").map(|s| (p, s))
        })
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.1));
    v.truncate(4);
    v
}

fn measure_search(ui: &mut Ui, w: f32, query: &str, hits: &[Hit]) -> f32 {
    if hits.is_empty() {
        return 220.0;
    }
    let mut h = 0.0;
    let pages = matching_pages(query);
    if !pages.is_empty() {
        h += 58.0;
    }
    for hit in hits {
        let mut l = List::single(ui, rect(0.0, 0.0, w, 1e5), hit.seq, true);
        rows(&mut l, hit.page);
        let item_h = 1e5 - l.a.h;
        if item_h > 0.0 {
            h += 28.0 + item_h + 10.0;
        }
    }
    h
}

fn paint_search(ui: &mut Ui, mut a: Rect, query: &str, hits: &[Hit]) {
    let c = ui.c;
    if hits.is_empty() {
        let mut box_r = a.cut_top(210.0);
        ui.empty(box_r.cut_top(120.0), g::SEARCH, tr("No matching settings"), tr("Try searching for theme, volume, pill, or notifications"));
        let chips = [tr("Theme"), tr("Colours"), tr("Pill"), tr("Volume"), tr("Notifications"), tr("Shortcuts")];
        let total_w: f32 = chips.iter().map(|t| ui.p.measure(t, 12.5, 600) + 28.0).sum::<f32>() + (chips.len() - 1) as f32 * 8.0;
        let mut row = box_r.cut_top(32.0).center(total_w.min(a.w), 32.0);
        for t in chips {
            let cw = ui.p.measure(t, 12.5, 600) + 28.0;
            if row.w < cw {
                break;
            }
            ui.button(row.cut_left(cw), None, t, Kind::Normal, Act::SettingsQuery(t.into()));
            row.cut_left(8.0);
        }
        return;
    }

    let pages = matching_pages(query);
    if !pages.is_empty() {
        let lbl = a.cut_top(20.0);
        ui.text(tr("Jump to page"), lbl.inset(4.0, 0.0), 11.5, 600, c.faint);
        a.cut_top(4.0);
        let mut row = a.cut_top(30.0);
        for (pg, _) in pages {
            let name = page_info(pg).1;
            let pw = ui.p.measure(name, 12.5, 600) + 60.0;
            if row.w < pw {
                break;
            }
            let r = row.cut_left(pw);
            ui.p.fill(r, 10.0, c.card);
            let mut inner = r.inset(10.0, 0.0);
            page_icon(ui, pg, inner.cut_left(15.0).center(15.0, 15.0));
            inner.cut_left(7.0);
            ui.p.icon(g::RIGHT, inner.cut_right(10.0), 9.5, c.faint);
            ui.text(name, inner, 12.5, 600, c.text);
            ui.spot(r, name, 10.0, Act::Open(What::Settings(pg)));
            row.cut_left(8.0);
        }
        a.cut_top(12.0);
    }

    for hit in hits {
        let item_h = {
            let mut l = List::single(ui, rect(0.0, 0.0, a.w, 1e5), hit.seq, true);
            rows(&mut l, hit.page);
            1e5 - l.a.h
        };
        if item_h <= 0.0 {
            continue;
        }
        let card_r = a.cut_top(28.0 + item_h);
        ui.p.fill(card_r, ROW_RADIUS, c.card);
        ui.p.stroke(card_r, ROW_RADIUS, 1.0, c.line);

        let pname = page_info(hit.page).1;
        let mut crumb = rect(card_r.x, card_r.y, card_r.w, 28.0).inset(ROW_PAD, 0.0);
        crumb.y += 2.0;
        let open_w = ui.p.measure(tr("Open"), 11.5, 600) + 26.0;
        let open_r = crumb.cut_right(open_w).center(open_w, 22.0);
        let mut oi = open_r.inset(6.0, 0.0);
        ui.p.icon(g::RIGHT, oi.cut_right(9.0), 9.0, c.accent);
        ui.text(tr("Open"), oi, 11.5, 600, c.accent);
        ui.spot(open_r, pname, 8.0, Act::Open(What::Settings(hit.page)));

        page_icon(ui, hit.page, crumb.cut_left(14.0).center(14.0, 14.0));
        crumb.cut_left(6.0);
        let path = if hit.section.is_empty() { pname.to_string() } else { format!("{pname}  ›  {}", hit.section) };
        ui.text(&path, crumb, 11.5, 600, c.dim);
        ui.p.fill(rect(card_r.x + ROW_PAD, card_r.y + 28.0, card_r.w - 2.0 * ROW_PAD, 1.0), 0.0, c.line);

        let mut l = List::single(ui, rect(card_r.x, card_r.y + 28.0, card_r.w, item_h), hit.seq, false);
        rows(&mut l, hit.page);

        a.cut_top(10.0);
    }
}

/// The icon of a row, by the first of the words it is found with. The first that fits counts.
const ROW_ICONS: &[(&str, char)] = &[
    ("screens which", g::SCREEN),
    ("own bar screen", g::COPY),
    ("screen show bar", g::EYE),
    ("report done", g::CHECK),
    ("report number", g::COPY),
    ("report name", g::EDIT),
    ("report file", g::FILE),
    ("report add", g::PICTURE),
    ("report inbox", g::REFRESH),
    ("report older", g::DOWN),
    ("reset default", g::RESTART),
    ("gesture quiet", g::QUIET),
    ("gesture distance", g::WIDTH),
    ("gesture tap", g::TAP),
    ("gesture reversed", g::SWITCH),
    ("gesture slide", g::VOLUME[3]),
    ("gesture usual", g::RESTART),
    ("gesture", g::TAP),
    ("live wallpaper", g::PICTURE),
    ("voice microphone", g::MIC),
    ("voice speaker", g::SPEAKER),
    ("voice refresh", g::REFRESH),
    ("voice", g::MIC),
    ("ai ask enter", g::KEYBOARD),
    ("ai fast", g::BOLT),
    ("ai warm", g::TIMER),
    ("ai memory", g::MEMORY),
    ("ai scan", g::SEARCH),
    ("ai not found", g::FOLDER),
    ("ai ollama lm studio idle", g::TIMER),
    ("ai ollama lm studio local idle", g::TIMER),
    ("ai ollama lm studio unload", g::MEMORY),
    ("ai history delete", g::DELETE),
    ("ai history", g::HISTORY),
    ("ai warn", g::BELL),
    ("ai account", g::PERSON),
    ("ai island", g::BOLT),
    ("ai detail", g::SHARE_OF),
    ("ai count", g::NUMBER),
    ("ai limit session", g::SPEED),
    ("ai", g::AI),
    ("name user", g::PERSON),
    ("language", g::GLOBE),
    ("time format", g::CLOCK),
    ("clock seconds", g::CLOCK),
    ("clock time date", g::TAP),
    ("world clock time zone second", g::ADD),
    ("world clock", g::GLOBE),
    ("calendar week", g::CALENDAR),
    ("calendar ics google", g::ADD),
    ("calendar", g::CALENDAR),
    ("autostart", g::POWER),
    ("taskbar windows autohide", g::BELL),
    ("taskbar", g::DOCK),
    ("scrcpy android", g::PHONE),
    ("scrcpy phone mirror resolution", g::SCREEN),
    ("scrcpy phone mirror bitrate", g::SPEED),
    ("scrcpy phone mirror fps", g::MOTION),
    ("scrcpy phone mirror audio", g::SPEAKER),
    ("scrcpy phone mirror screen", g::MOON),
    ("scrcpy phone mirror top", g::PIN),
    ("scrcpy", g::PLUG[1]),
    ("bcu uninstall", g::DELETE),
    ("smoovedrop progress", g::SPEED),
    ("smoovedrop firewall", g::SHIELD),
    ("lan share smoovedrop localsend games", g::GAME),
    ("lan share smoovedrop localsend auto", g::CHECK),
    ("lan share", g::DROP),
    ("smoovedrop", g::DROP),
    ("camera mirror", g::CAMERA),
    ("camera flip", g::FLIP),
    ("admin helper", g::SHIELD),
    ("keep awake", g::PLUG[1]),
    ("file shelf", g::FOLDER),
    ("network speed", g::NETWORK),
    ("temperature warning", g::BELL),
    ("temperature", g::DEGREES),
    ("fan emergency", g::SHIELD),
    ("fan automatic", g::RESTART),
    ("fan", g::SPEED),
    ("vpn country", g::GLOBE),
    ("vpn address", g::SEARCH),
    ("vpn hide", g::HIDE),
    ("vpn", g::SHIELD),
    ("dark light", g::MOON),
    ("glass blur", g::BLUR),
    ("glass opacity", g::BLUR),
    ("windows transparency", g::BLUR),
    ("scale dpi", g::RESIZE),
    ("corner radius", g::SHAPES),
    ("primary accent", g::PALETTE),
    ("secondary glass", g::BRUSH),
    ("album art", g::MUSIC),
    ("match windows", g::WINDOW),
    ("try preview", g::EYE),
    ("revert undo", g::RESTART),
    ("accent colour", g::PALETTE),
    ("light dark", g::MOON),
    ("window border", g::BORDER),
    ("title bar", g::TITLE_BAR),
    ("mouse cursor", g::CURSOR),
    ("lock screen", g::LOCK),
    ("folder icon", g::FOLDER),
    ("choose folder", g::PAINTING),
    ("restore folder", g::RESTART),
    ("desktop widgets", g::SCREEN),
    ("desktop widget clock", g::CLOCK),
    ("desktop widget weather", g::SUN),
    ("desktop widget music", g::MUSIC),
    ("font", g::TEXT),
    ("marquee", g::TEXT),
    ("animation spring", g::MOTION),
    ("animation speed", g::SPEED),
    ("reduce motion", g::ACCESS),
    ("position edge", g::DOCK),
    ("distance margin", g::RESIZE),
    ("monitors", g::SCREEN),
    ("show desktop", g::SCREEN),
    ("autohide", g::HIDE),
    ("workarea", g::SPACES),
    ("gap spacing", g::WIDTH),
    ("lock pills", g::LOCK),
    ("free position", g::DRAG),
    ("reset position", g::RESTART),
    ("pill size", g::RESIZE),
    ("pill width", g::WIDTH),
    ("search field", g::SEARCH),
    ("focus timer", g::TIMER),
    ("focus mode", g::FOCUS),
    ("media source", g::MUSIC),
    ("ignored blocked", g::HIDE),
    ("ignore block", g::HIDE),
    ("pomodoro", g::TIMER),
    ("deadlines", g::HOURGLASS),
    ("work personal", g::WORK),
    ("export", g::EXPORT),
    ("import", g::IMPORT),
    ("apps dock", g::APPS),
    ("apps pill width", g::WIDTH),
    ("launcher", g::PIN),
    ("choose pin", g::PIN),
    ("custom folders", g::FOLDER),
    ("magnify", g::ZOOM),
    ("hover background", g::CURSOR),
    ("progress download", g::DOWNLOAD),
    ("tooltip", g::INFO),
    ("volume mixer", g::SPEAKER),
    ("volume", g::SPEAKER),
    ("recent files", g::HISTORY),
    ("hidden", g::HIDE),
    ("stageflow stage manager tutorial", g::QUESTION),
    ("stageflow stage manager shortcut", g::KEYBOARD),
    ("stageflow stage manager strip", g::PANEL),
    ("stageflow stage manager side", g::PANEL),
    ("stageflow stage manager windows", g::APPS),
    ("stageflow stage manager fit", g::RESIZE),
    ("stageflow stage manager remember", g::HISTORY),
    ("stageflow stage manager nudge", g::WIDTH),
    ("stageflow stage manager desktop", g::TAP),
    ("stageflow stage manager live", g::PLAY),
    ("stageflow stage manager excluded", g::PIN),
    ("stageflow guide", g::QUESTION),
    ("stageflow monitor", g::SCREEN),
    ("stageflow", g::SPACES),
    ("alt tab switcher", g::BRUSH),
    ("alt tab", g::SPACES),
    ("window zones layout", g::COLUMNS),
    ("window zones", g::COLUMNS),
    ("window pairs", g::LINK),
    ("peek", g::EYE),
    ("workspaces close", g::CLOSE),
    ("workspaces", g::MINIMIZE),
    ("games gaming", g::GAME),
    ("windows win key", g::KEYBOARD),
    ("fn win lock", g::LOCK),
    ("auto win lock", g::LOCK),
    ("floating pill open", g::RESIZE),
    ("floating pill", g::BRUSH),
    ("start menu", g::APPS),
    ("all apps", g::LIST),
    ("web engine", g::GLOBE),
    ("files index", g::FILE),
    ("dnd", g::QUIET),
    ("meeting", g::PEOPLE),
    ("banner monitor", g::SCREEN),
    ("mute category work", g::WORK),
    ("mute category social", g::CHAT),
    ("mute category", g::SETTINGS),
    ("banner toast", g::BELL),
    ("banner position", g::WINDOW),
    ("swipe", g::SWIPE),
    ("notification centre", g::BELL),
    ("notification sort", g::SORT),
    ("duration", g::TIMER),
    ("sound set", g::MUSIC),
    ("sound single", g::LIST),
    ("sound event", g::MUSIC),
    ("sound quiet", g::QUIET),
    ("sound back", g::RESTART),
    ("otp", g::KEY),
    ("screenshot", g::SCREENSHOT),
    ("game bar", g::CLIP),
    ("muted", g::QUIET),
    ("windows permission", g::SHIELD),
    ("windows native", g::WINDOW),
    ("start shortcut", g::KEYBOARD),
    ("win key", g::KEYBOARD),
    ("win+v", g::STASH),
    ("clipboard emoji", g::EMOJI),
    ("win+x", g::SETTINGS),
    ("win+r", g::TERMINAL),
    ("caps lock", g::KEYBOARD),
    ("win+.", g::EMOJI),
    ("ctrl alt b", g::HIDE),
    ("smoove preview", g::EYE),
    ("quicklook", g::INFO),
    ("desktop right", g::CURSOR),
    ("explorer files", g::FOLDER),
    ("shortcut", g::KEYBOARD),
    ("claude code status", g::LINK),
    ("claude", g::AI),
    ("antigravity", g::AI),
    ("codex", g::AI),
    ("refresh", g::REFRESH),
    ("custom", g::CODE),
    ("example", g::COPY),
    ("weather city", g::PLACE),
    ("weather bar", g::SUN),
    ("town", g::PLACE),
    ("temperature", g::DEGREES),
    ("privacy", g::SHIELD),
    ("clipboard history", g::STASH),
    ("data folder", g::FOLDER),
    ("suggestions reset", g::RESTART),
    ("suggestions", g::LAMP),
    ("delete", g::DELETE),
    ("tour", g::QUESTION),
    ("tips", g::LAMP),
    ("version", g::REFRESH),
    ("auto update", g::REFRESH),
    ("automatic auto", g::DOWNLOAD),
    ("soft patch patches softpatch small", g::WRENCH),
    ("soft patch", g::LIST),
    ("bug", g::BUG),
    ("install", g::DOWNLOAD),
    ("quit", g::POWER),
    ("licence", g::LICENCE),
    ("inside pill", g::HOME),
    ("frequent", g::STAR),
    ("rows", g::LIST),
    ("hint", g::LAMP),
];
fn sound_set_name(s: smooth_core::sounds::SoundSet) -> &'static str {
    use smooth_core::sounds::SoundSet::*;
    match s {
        Windows => "Windows",
        Smoove => smooth_core::APP,
        Calm => tr("Calm"),
        Zen => tr("Zen"),
        Dreamy => tr("Dreamy"),
        Glass => tr("Glass"),
        Crystal => tr("Crystal"),
        Minimal => tr("Minimal"),
        Clean => tr("Clean"),
        Organic => tr("Organic"),
        Studio => tr("Studio"),
        Modern => tr("Modern"),
        Ocean => tr("Ocean"),
        Oxygen => "Oxygen",
        Yaru => "Yaru",
        Deepin => "Deepin",
        Tactile => tr("Tactile"),
        Mechanical => tr("Mechanical"),
        Cinematic => tr("Cinematic"),
        SciFi => tr("Sci-Fi"),
        Arcade => tr("Arcade"),
        Bright => tr("Bright"),
    }
}
fn sound_name(e: smooth_core::sounds::SoundEvent) -> (&'static str, char) {
    use smooth_core::sounds::SoundEvent::*;
    match e {
        Notification => (tr("Any notification"), g::BELL),
        Message => (tr("Message"), g::CHAT),
        Mail => (tr("E-mail"), g::SEND),
        Reminder => (tr("Reminder"), g::CALENDAR),
        Alarm => (tr("Alarm"), g::TIMER),
        Call => (tr("Incoming call"), g::PHONE),
        Info => (tr("Information"), g::INFO),
        Warning => (tr("Warning"), g::INFO_FULL),
        Error => (tr("Error"), g::CLOSE),
        Question => (tr("Question"), g::QUESTION),
        DeviceIn => (tr("Device plugged in"), g::PLUG[1]),
        DeviceOut => (tr("Device unplugged"), g::PLUG[0]),
        DeviceFailed => (tr("Device does not work"), g::WRENCH),
        BatteryLow => (tr("Battery low"), g::BATTERY[2]),
        BatteryEmpty => (tr("Battery almost empty"), g::BATTERY[0]),
        Admin => (tr("Asks for administrator rights"), g::SHIELD),
    }
}
fn row_icon(words: &str) -> Option<char> {
    ROW_ICONS.iter().find(|r| words.starts_with(r.0)).map(|r| r.1)
}

pub enum Mode<'q> {
    Normal { dry: bool },
    Collect { query: &'q str, page: Page, hits: &'q mut Vec<Hit> },
    Single { target: usize, dry: bool },
}

pub struct List<'u, 'a, 'p, 'q> {
    pub ui: &'u mut Ui<'a, 'p>,
    pub a: Rect,
    mode: Mode<'q>,
    section: &'static str,
    seq: usize,
    in_group: bool,
    sections: usize,
    tags: &'static str,
    /// Of the row that is drawn now.
    icon: Option<char>,
    /// The icon of the next row, where its words are not enough.
    glyph: Option<char>,
    /// Highlighted target section key (raw English key and translated text).
    focus_raw: Option<&'static str>,
    focus_tr: Option<&'static str>,
    /// True while inside the highlighted section.
    in_focus: bool,
    /// Measured y-offset of the highlighted section during a dry layout pass.
    found_y: Option<f32>,
}

/// Is it on, and what turns it over.
type Switch = (bool, fn(&mut Config));
type Pick<'x> = (&'x str, bool, Change);

impl<'u, 'a, 'p, 'q> List<'u, 'a, 'p, 'q> {
    fn normal(ui: &'u mut Ui<'a, 'p>, a: Rect, dry: bool) -> Self {
        let focus_raw = ui.st.settings_focus;
        let focus_tr = focus_raw.map(tr);
        Self { ui, a, mode: Mode::Normal { dry }, section: "", seq: 0, in_group: false, sections: 0, tags: "", icon: None, glyph: None, focus_raw, focus_tr, in_focus: false, found_y: None }
    }
    fn single(ui: &'u mut Ui<'a, 'p>, a: Rect, target: usize, dry: bool) -> Self {
        Self {
            ui,
            a,
            mode: Mode::Single { target, dry },
            section: "",
            seq: 0,
            in_group: false,
            sections: 0,
            tags: "",
            icon: None,
            glyph: None,
            focus_raw: None,
            focus_tr: None,
            in_focus: false,
            found_y: None,
        }
    }
    fn is_normal(&self) -> bool {
        matches!(self.mode, Mode::Normal { .. })
    }
    fn is_dry(&self) -> bool {
        matches!(self.mode, Mode::Normal { dry: true } | Mode::Single { dry: true, .. } | Mode::Collect { .. })
    }
    pub(super) fn tags(&mut self, kw: &'static str) -> &mut Self {
        self.tags = kw;
        self
    }
    /// Whether the next item is shown at all.
    fn begin_item(&mut self, title: &str, sub: &str) -> bool {
        let kw = std::mem::take(&mut self.tags);
        self.icon = self.glyph.take().or_else(|| row_icon(kw));
        let idx = self.seq;
        self.seq += 1;
        match &mut self.mode {
            Mode::Normal { .. } => true,
            Mode::Collect { query, page, hits } => {
                if let Some(score) = settings_score(query, title, sub, self.section, page_info(*page).1, kw) {
                    hits.push(Hit { page: *page, seq: idx, section: self.section, score });
                }
                false
            }
            Mode::Single { target, .. } => idx == *target,
        }
    }
    fn last_was_hit(&self) -> bool {
        matches!(self.mode, Mode::Single { target, .. } if self.seq == target + 1)
    }

    pub fn group(&mut self, title: &'static str, f: impl Fn(&mut List)) {
        self.section = title;
        if !self.is_normal() {
            f(self);
            return;
        }
        let prev_focus = self.in_focus;
        self.heading(title);
        let prev = self.in_group;
        self.in_group = true;
        f(self);
        self.in_group = prev;
        self.in_focus = prev_focus;
    }

    fn heading(&mut self, title: &'static str) {
        self.section = title;
        if !self.is_normal() {
            return;
        }
        if self.sections > 0 {
            self.a.cut_top(12.0);
        }
        self.sections += 1;
        let hit = !title.is_empty() && (self.focus_raw == Some(title) || self.focus_tr == Some(title));
        self.in_focus = hit;
        if hit && self.is_dry() && self.found_y.is_none() {
            self.found_y = Some((1e5 - self.a.h).max(0.0));
        }
        let hdr = self.a.cut_top(26.0);
        if !self.is_dry() {
            if hit {
                let c = self.ui.c;
                self.ui.p.fill(rect(hdr.x, hdr.y + 4.0, 3.0, hdr.h - 8.0), 1.5, c.accent);
                self.ui.text(title, rect(hdr.x + 10.0, hdr.y, hdr.w - 10.0, hdr.h), 13.0, 600, c.accent);
            } else {
                self.ui.text(title, hdr.inset(2.0, 0.0), 13.0, 600, self.ui.c.text);
            }
        }
        self.a.cut_top(2.0);
    }

    pub fn width(&self) -> f32 {
        self.a.w
    }
    /// Room for something of its own. Not among search results.
    pub fn space(&mut self, h: f32) -> Option<Rect> {
        if !self.is_normal() {
            return None;
        }
        self.slot(h)
    }
    /// Room for the next row, on a card of its own. Nothing while only the height is wanted.
    fn slot(&mut self, h: f32) -> Option<Rect> {
        let r = self.a.cut_top(h);
        if self.in_group {
            self.a.cut_top(ROW_GAP);
        }
        if self.is_dry() {
            return None;
        }
        if self.in_group {
            let c = self.ui.c;
            if self.in_focus {
                self.ui.p.fill(r, ROW_RADIUS, c.card);
                self.ui.p.fill(r, ROW_RADIUS, c.accent.alpha(0.11));
                self.ui.p.stroke(r, ROW_RADIUS, 1.5, c.accent.alpha(0.85));
            } else {
                self.ui.p.fill(r, ROW_RADIUS, c.card);
                self.ui.p.stroke(r, ROW_RADIUS, 1.0, c.line);
            }
        }
        Some(r)
    }
    /// A switch takes the whole row.
    pub fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        if !self.begin_item(title, sub) {
            return None;
        }
        let left = self.icon.map_or(0.0, |_| ROW_ICON);
        let w = (self.a.w - 2.0 * ROW_PAD - left - ctl - 14.0).max(80.0);
        let sub_h = if sub.is_empty() || matches!(self.mode, Mode::Collect { .. }) { 0.0 } else { self.ui.p.shared().measure(sub, 12.0, 400, Some(w)).1.ceil().max(18.0) };
        let r = self.slot(if sub.is_empty() { 50.0 } else { (42.0 + sub_h).max(60.0) })?;
        let c = self.ui.c;
        if let Some(gl) = self.icon {
            self.ui.p.icon(gl, rect(r.x + ROW_PAD, r.y, 20.0, r.h), 16.0, c.text);
        }
        let x = r.x + ROW_PAD + left;
        if sub.is_empty() {
            self.ui.text(title, rect(x, r.y, w, r.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(x, r.y + 10.0, w, 20.0), 13.5, 400, c.text);
            self.ui.para(sub, rect(x, r.y + 31.0, w, sub_h + 2.0), 12.0, c.dim);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: impl Fn(&mut Config) + 'static) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    /// What a shortcut does, its keys to change them, and a switch where it has one.
    fn keys(&mut self, a: Action, sub: &str, switch: Option<Switch>) {
        let st = self.ui.st;
        let waiting = st.recording.filter(|r| r.action == a);
        let about = waiting.and_then(|r| r.about);
        let label = match (waiting, about) {
            (_, Some((k, _))) => k.label(),
            (Some(_), _) => tr("Press keys…").into(),
            _ => shortcuts::label(&st.cfg, a),
        };
        let label = if label.is_empty() { tr("None").to_string() } else { label };
        let g = &st.cfg.general;
        let asleep = !g.win_key && a.follows_win() && shortcuts::of(&st.cfg, a).mods & MOD_WIN != 0;
        let sub: std::borrow::Cow<str> = match about {
            Some((k, Trouble::Taken(b))) => tr("{} belongs to “{}”").replacen("{}", &k.label(), 1).replacen("{}", keys_name(b), 1).into(),
            Some((_, Trouble::Refused(No::Alone))) => tr("Hold Ctrl, Alt or the Windows key with it").into(),
            Some((k, Trouble::Refused(No::Windows))) => tr("Windows keeps {} for itself").replace("{}", &k.label()).into(),
            Some((k, Trouble::Refused(No::Programs))) => tr("Your programs need {}").replace("{}", &k.label()).into(),
            Some((k, Trouble::Refused(No::Lock))) => tr("{} locks the Windows key").replace("{}", &Combo::new(k.mods, 0x5B).label()).into(),
            Some((_, Trouble::Refused(No::Number))) => tr("Press it with a number from 1 to 9").into(),
            None if waiting.is_some() && a == Action::Start => tr("Press the new keys, or Esc to cancel").into(),
            None if waiting.is_some() => tr("Press the new keys. Esc cancels, and Delete leaves it without any").into(),
            None if asleep => tr("Off together with “Windows key” at the top of this page").into(),
            None => sub.into(),
        };
        let force = match about {
            Some((k, Trouble::Taken(_))) => Some(k),
            _ => None,
        };
        let changed = waiting.is_none() && shortcuts::is_changed(&st.cfg, a);
        let dry = matches!(self.mode, Mode::Collect { .. });
        let take = tr("Use it here");
        let widths = if dry { [0.0; 2] } else { [(self.ui.p.measure(&label, 13.0, 600) + 28.0).max(64.0), force.map_or(0.0, |_| self.ui.button_width(false, take) + 8.0)] };
        let side = if changed { 36.0 } else { 0.0 };
        let knob = if switch.is_some() { 56.0 } else { 0.0 };
        self.glyph = Some(match a {
            Action::Start => g::HOME,
            Action::Search => g::SEARCH,
            Action::Quick => g::SETTINGS,
            Action::Tray => g::UP,
            Action::Tasks => g::RIGHT,
            Action::App => g::APPS,
            Action::AppNew => g::ADD,
            Action::AppLast => g::HISTORY,
            Action::AppMenu => g::MORE,
            Action::AppAdmin => g::SHIELD,
            Action::Clips => g::STASH,
            Action::Emoji => g::EMOJI,
            Action::Run => g::TERMINAL,
            Action::WinX => g::WRENCH,
            Action::SwitchStay => g::SPACES,
            Action::Fold => g::HIDE,
            Action::Stage => g::PANEL,
            Action::Voice => g::MIC,
        });
        let Some(r) = self.card(keys_name(a), &sub, widths[0] + widths[1] + side + knob) else { return };
        if let Some((on, f)) = switch {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, keys_name(a), Act::Set(Rc::new(f)));
        }
        let mut q = r.inset(ROW_PAD, 0.0);
        q.cut_right(knob);
        let kind = if waiting.is_some() && force.is_none() { Kind::Primary } else { Kind::Normal };
        let s = self.ui.button(q.cut_right(widths[0]).center(widths[0], 32.0), None, &label, kind, Act::KeysRecord(a));
        (s.detail, s.tip) = (keys_name(a).into(), Some(if waiting.is_some() { tr("Cancel") } else { tr("Change the keys") }.into()));
        if let Some(k) = force {
            q.cut_right(8.0);
            let w = widths[1] - 8.0;
            self.ui.button(q.cut_right(w).center(w, 32.0), None, take, Kind::Primary, Act::Set(Rc::new(move |c| shortcuts::give(c, a, k)))).detail = keys_name(a).into();
        }
        if changed {
            let usual = tr("Back to {}").replace("{}", &if a.numbered() { format!("{}…9", a.usual().label()) } else { a.usual().label() });
            self.ui.icon_button(q.cut_right(36.0).center(32.0, 32.0), g::RESTART, &usual, Act::KeysTry(a, a.usual())).tip = Some(usual.clone());
        }
    }
    /// What a gesture does. A click opens everything it could do.
    fn gesture(&mut self, x: smooth_core::gestures::Gesture, name: &str, glyph: char, deed: &str) {
        use crate::gestures::deed_name;
        use smooth_core::gestures::Deed;
        let st = self.ui.st;
        let (open, waits) = (st.gesture_open == Some(x), st.gesture_keys == Some(x));
        self.glyph = Some(glyph);
        self.tags("gesture touchpad trackpad swipe tap pinch fingers assign action");
        let w = if matches!(self.mode, Mode::Collect { .. }) { 0.0 } else { self.ui.p.measure(deed, 13.0, 600) + 26.0 };
        if let Some(r) = self.card(name, "", w) {
            let q = r.inset(ROW_PAD, 0.0);
            self.ui.text(deed, rect(q.right() - w, q.y, w - 24.0, q.h), 13.0, 600, self.ui.c.dim);
            self.ui.p.icon(if open { g::UP } else { g::DOWN }, rect(q.right() - 14.0, q.y, 14.0, q.h), 11.0, self.ui.c.dim);
            self.ui.spot(r, name, ROW_RADIUS, Act::GestureOpen(x)).detail = deed.into();
        }
        if !open || !self.is_normal() {
            return;
        }
        let now = st.cfg.gestures.deeds.of(x);
        let mut list: Vec<(String, bool, Act, u8)> = vec![];
        let set = |d: Deed| Act::Set(Rc::new(move |c: &mut Config| c.gestures.deeds.put(x, d)));
        list.push((deed_name(Deed::Nothing), now == Deed::Nothing, set(Deed::Nothing), 0));
        list.extend(Deed::LIST.iter().map(|(d, group)| (deed_name(*d), now == *d, set(*d), *group)));
        let keys = match now {
            _ if waits => tr("Press keys…").to_string(),
            Deed::Keys(k) => format!("{}: {}", tr("Keys"), k.label()),
            _ => tr("Record keys…").to_string(),
        };
        list.push((keys, waits || matches!(now, Deed::Keys(_)), Act::GestureRecord(x), 4));
        self.chips(name, list);
    }
    /// What can be chosen, side by side for as long as there is room. Each kind, the last number, begins a new line.
    fn chips(&mut self, name: &str, list: Vec<(String, bool, Act, u8)>) {
        let all = self.a.w - 2.0 * ROW_PAD;
        let (mut left, mut top, mut group) = (0.0, 0.0, 0);
        let mut places = vec![];
        for (label, _, _, kind) in &list {
            let w = (self.ui.p.measure(label, 12.5, 600) + 24.0).min(all);
            if left > 0.0 && left + w > all || *kind != group {
                (left, top) = (0.0, top + if *kind != group { 44.0 } else { 38.0 });
            }
            group = *kind;
            places.push((left, top, w));
            left += w + 6.0;
        }
        let Some(r) = self.slot(top + 32.0 + 24.0) else { return };
        for ((label, on, act, _), (x, y, w)) in list.into_iter().zip(places) {
            let b = rect(r.x + ROW_PAD + x, r.y + 12.0 + y, w, 32.0);
            let c = self.ui.c;
            self.ui.p.fill(b, 10.0, if on { c.accent } else { c.track });
            self.ui.center(&label, b, 12.5, 600, if on { c.on_accent } else { c.text });
            self.ui.spot(b, &label, 10.0, act).detail = name.into();
        }
    }
    /// What belongs to this row is to be seen below it, on its page and among what was searched for.
    fn shows(&self, row: usize) -> bool {
        self.is_normal() || matches!(self.mode, Mode::Single { target, .. } if target == row)
    }
    /// One of several that need more room than `pick` has: they are on a line of their own.
    fn several(&mut self, title: &str, sub: &str, items: Vec<(String, bool, Act)>) {
        let first = self.seq;
        _ = self.card(title, sub, 0.0);
        if self.shows(first) {
            self.chips(title, items.into_iter().map(|(l, on, act)| (l, on, act, 0)).collect());
        }
    }
    /// A row that shows more rows below it.
    fn unfold(&mut self, title: &str, sub: &str, open: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 20.0) {
            self.ui.p.icon(if open { g::UP } else { g::DOWN }, rect(r.right() - ROW_PAD - 14.0, r.y, 14.0, r.h), 11.0, self.ui.c.dim);
            self.ui.spot(r, title, ROW_RADIUS, act).detail = sub.into();
        }
    }
    /// What is heard for this. A click opens everything it could be.
    fn sound(&mut self, e: smooth_core::sounds::SoundEvent) {
        use smooth_core::sounds::{own_name, Choice, SoundSet};
        let st = self.ui.st;
        let first = self.seq;
        let (name, glyph) = sound_name(e);
        let (open, now) = (st.sound_open == Some(e), st.cfg.sounds.own.get(&e));
        let heard = match st.cfg.sounds.of(e) {
            Choice::Silent => tr("Silent").to_string(),
            Choice::Own(f) => own_name(&f).unwrap_or(tr("My own")).to_string(),
            Choice::Set(s) => sound_set_name(s).to_string(),
        };
        self.glyph = Some(glyph);
        self.tags("sound event audio chime tone ringtone own file silent mute");
        let wide = (self.a.w - 2.0 * ROW_PAD) * 0.4;
        let w = if matches!(self.mode, Mode::Collect { .. }) { 0.0 } else { (self.ui.p.measure(&heard, 13.0, 600) + 2.0).min(wide) };
        if let Some(r) = self.card(name, "", w + 66.0) {
            let mut q = r.inset(ROW_PAD, 0.0);
            self.ui.p.icon(if open { g::UP } else { g::DOWN }, q.cut_right(14.0), 11.0, self.ui.c.dim);
            q.cut_right(10.0);
            self.ui.text(&heard, q.cut_right(w), 13.0, 600, self.ui.c.dim);
            self.ui.spot(r, name, ROW_RADIUS, Act::SoundOpen(e)).detail = heard;
            q.cut_right(6.0);
            let s = self.ui.icon_button(q.cut_right(32.0).center(32.0, 32.0), g::PLAY, tr("Play"), Act::SoundPlay(e));
            (s.detail, s.tip) = (name.into(), Some(tr("Play").into()));
        }
        if !open || !self.shows(first) {
            return;
        }
        let set = |c: Option<Choice>| Act::SoundFor(e, c);
        let mut list = vec![(tr("As in the set").to_string(), now.is_none(), set(None), 0)];
        list.extend(SoundSet::ALL.iter().map(|&s| (sound_set_name(s).to_string(), now == Some(&Choice::Set(s)), set(Some(Choice::Set(s))), 0)));
        list.push((tr("Silent").into(), now == Some(&Choice::Silent), set(Some(Choice::Silent)), 0));
        let own = matches!(now, Some(Choice::Own(_)));
        list.push((tr("My own file…").into(), own, Act::SoundPick(e), 0));
        self.chips(name, list);
    }
    /// One of several, each with a row of its own.
    fn choice(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 24.0) {
            self.ui.choice(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let v: Vec<_> = items.iter().map(|(l, on, f)| (*l, *on, Act::Set(f.clone()))).collect();
        self.pick_acts(title, sub, &v);
    }
    fn pick_acts(&mut self, title: &str, sub: &str, items: &[(&str, bool, Act)]) {
        let w = if matches!(self.mode, Mode::Collect { .. }) {
            0.0
        } else {
            let cell = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 20.0;
            (cell * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.56)
        };
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 16.0, w, 32.0);
        let v: Vec<_> = items.iter().map(|(l, on, act)| (l.to_string(), *on, act.clone())).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    pub fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        // What leads to another page or panel is one large button with an arrow.
        if matches!(act, Act::Open(_)) {
            if let Some(r) = self.card(title, sub, 20.0) {
                self.ui.p.icon(g::RIGHT, rect(r.right() - ROW_PAD - 14.0, r.y, 14.0, r.h), 11.0, self.ui.c.dim);
                self.ui.spot(r, title, ROW_RADIUS, act).detail = [sub, label].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", ");
            }
            return;
        }
        let w = if matches!(self.mode, Mode::Collect { .. }) { 0.0 } else { self.ui.p.measure(label, 13.0, 600) + 32.0 };
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    /// Inline progress card for an active in-app AI CLI install or browser OAuth login.
    /// Header (`title` + `%`) and action buttons live on separate rows so buttons never clip or collide.
    fn setup_progress(&mut self, title: &str, tool: smooth_core::ask::Tool, s: &AiSetupState, installed: bool) {
        use smooth_core::ask::SetupPhase;
        if !self.begin_item(title, &s.detail) {
            return;
        }
        let failed = matches!(s.phase, SetupPhase::Failed(_));
        let done = s.phase == SetupPhase::Done;
        let has_actions = s.phase.busy() || failed || s.url.is_some() || s.code.is_some();
        let inner_w = (self.a.w - 2.0 * ROW_PAD).max(120.0);
        let det_h = if matches!(self.mode, Mode::Collect { .. }) || s.detail.is_empty() { 18.0 } else { self.ui.p.shared().measure(&s.detail, 12.0, 400, Some(inner_w)).1.ceil().max(18.0) };
        let h = 20.0 + 20.0 + det_h + 12.0 + if has_actions { 38.0 } else { 0.0 };
        let Some(r) = self.slot(h) else { return };
        let c = self.ui.c;
        let mut q = r.inset(ROW_PAD, 10.0);
        // Row 1: clean title + status badge (zero buttons competing for width).
        let mut top = q.cut_top(20.0);
        let pct_txt = if failed {
            tr("Failed").to_string()
        } else if done {
            tr("Ready").to_string()
        } else {
            format!("{}%", s.pct)
        };
        let pw = self.ui.p.measure(&pct_txt, 12.0, 600) + 8.0;
        self.ui.right(&pct_txt, top.cut_right(pw), 12.0, 600, if failed { c.bad } else { c.accent });
        self.ui.text(title, top, 13.5, 600, c.text);

        // Row 2: wrapped live status detail.
        let sub_r = q.cut_top(det_h);
        self.ui.para(&s.detail, sub_r, 12.0, if failed { c.bad } else { c.dim });

        // Row 3: progress bar track + fill.
        q.cut_top(6.0);
        let bar = q.cut_top(6.0);
        self.ui.p.fill(bar, 3.0, c.track);
        let fill_frac = if failed { 1.0 } else { (s.pct as f32 / 100.0).clamp(0.06, 1.0) };
        let fill_col = if failed { c.bad.alpha(0.65) } else { c.accent };
        self.ui.p.fill(rect(bar.x, bar.y, bar.w * fill_frac, bar.h), 3.0, fill_col);

        // Row 4: dedicated action row with consistent 28px pill buttons and 8px spacing.
        if has_actions {
            q.cut_top(10.0);
            let mut row = q.cut_top(28.0);
            if let Some(u) = &s.url {
                let lbl = tr("Open browser");
                let w = self.ui.p.measure(lbl, 13.0, 600) + 32.0;
                self.ui.button(row.cut_left(w), None, lbl, Kind::Primary, Act::OpenOAuth(u.clone()));
                row.cut_left(8.0);
            }
            if let Some(code) = &s.code {
                let lbl = tr("Copy code: {}").replace("{}", code);
                let w = self.ui.p.measure(&lbl, 13.0, 600) + 32.0;
                self.ui.button(row.cut_left(w), None, &lbl, Kind::Normal, Act::CopyText(code.clone()));
                row.cut_left(8.0);
            }
            if failed {
                let r_lbl = tr("Retry");
                let rw = self.ui.p.measure(r_lbl, 13.0, 600) + 32.0;
                let retry_act = if installed { Act::AskLogin(tool) } else { Act::AskInstall(tool) };
                self.ui.button(row.cut_left(rw), None, r_lbl, Kind::Primary, retry_act);
                row.cut_left(8.0);
                let d_lbl = tr("Dismiss");
                let dw = self.ui.p.measure(d_lbl, 13.0, 600) + 30.0;
                self.ui.button(row.cut_left(dw), None, d_lbl, Kind::Quiet, Act::AskSetupCancel(tool));
            } else if s.phase.busy() {
                let lbl = tr("Cancel");
                let w = self.ui.p.measure(lbl, 13.0, 600) + 30.0;
                self.ui.button(row.cut_right(w), None, lbl, Kind::Quiet, Act::AskSetupCancel(tool));
            }
        }
    }
    pub fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 16.0, w, 32.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn slider_pct(&mut self, title: &str, sub: &str, value: f32, pct: i32, slide: Slide) {
        self.slider(title, sub, value, &format!("{pct}%"), slide);
    }
    fn slider(&mut self, title: &str, sub: &str, value: f32, label: &str, slide: Slide) {
        let w = 210.0f32.min(self.a.w - 2.0 * ROW_PAD - 58.0);
        if let Some(q) = self.row(title, sub, w + 50.0) {
            let sr = rect(q.right() - w, q.cy() - 14.0, w, 28.0);
            self.ui.slider(sr, value, None, title, slide);
            self.ui.right(label, rect(sr.x - 58.0, q.y, 50.0, q.h), 12.5, 600, self.ui.c.dim);
        }
    }
    fn badge_row(&mut self, title: &str, sub: &str, badge: &str) {
        let bw = if matches!(self.mode, Mode::Collect { .. }) { 0.0 } else { self.ui.p.measure(badge, 12.0, 600) + 20.0 };
        if let Some(q) = self.row(title, sub, bw) {
            let c = self.ui.c;
            let br = rect(q.right() - bw, q.cy() - 13.0, bw, 26.0);
            self.ui.p.fill(br, 13.0, c.track);
            self.ui.center(badge, br, 12.0, 600, c.dim);
        }
    }
    fn shortcut_row(&mut self, key: &str, title: &str) {
        if !self.begin_item(title, key) {
            return;
        }
        let Some(r) = self.slot(40.0) else { return };
        let c = self.ui.c;
        let q = r.inset(ROW_PAD, 0.0);
        let kw = self.ui.p.measure(key, 12.0, 600) + 18.0;
        let kr = rect(q.right() - kw, q.cy() - 12.0, kw, 24.0);
        self.ui.p.fill(kr, 7.0, c.track);
        self.ui.center(key, kr, 12.0, 600, c.dim);
        self.ui.text(title, rect(q.x, q.y, q.w - kw - 12.0, q.h), 13.0, 400, c.text);
    }
    /// Something that can be done, and what comes of it.
    fn hint(&mut self, glyph: char, title: &str, sub: &str, act: Act) {
        self.tags("hint tip trick hidden gesture help lamp");
        let label = tr("Show me");
        let w = if matches!(self.mode, Mode::Collect { .. }) { 0.0 } else { self.ui.p.measure(label, 13.0, 600) + 32.0 };
        let text_w = (self.a.w - 2.0 * ROW_PAD - 34.0 - w - 14.0).max(120.0);
        if !self.begin_item(title, sub) {
            return;
        }
        let high = self.ui.p.shared().measure(sub, 12.0, 400, Some(text_w)).1.ceil();
        let Some(r) = self.slot(high + 38.0) else { return };
        let c = self.ui.c;
        let mut q = r.inset(ROW_PAD, 0.0);
        self.ui.p.icon(glyph, q.cut_left(20.0), 16.0, c.text);
        q.cut_left(ROW_ICON - 20.0);
        self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail = title.into();
        self.ui.text(title, rect(q.x, q.y + 8.0, text_w, 20.0), 13.5, 400, c.text);
        self.ui.para(sub, rect(q.x, q.y + 28.0, text_w, high), 12.0, c.faint);
    }
    /// Two columns of switches; single rows among search results.
    fn grid_toggles(&mut self, items: Vec<(char, &'static str, &'static str, bool, Act)>) {
        if !self.is_normal() {
            for (gl, title, kw, on, act) in items {
                self.glyph = Some(gl);
                self.tags(kw).switch(title, "", on, act);
            }
            return;
        }
        let c = self.ui.c;
        for chunk in items.chunks(2) {
            let row = self.a.cut_top(46.0);
            let cols = row.columns(2, ROW_GAP);
            for (item, cell) in chunk.iter().zip(cols) {
                let (gl, title, kw, on, act) = item;
                if !self.begin_item(title, kw) || self.is_dry() {
                    continue;
                }
                if self.in_focus {
                    self.ui.p.fill(cell, ROW_RADIUS, c.card);
                    self.ui.p.fill(cell, ROW_RADIUS, c.accent.alpha(0.11));
                    self.ui.p.stroke(cell, ROW_RADIUS, 1.5, c.accent.alpha(0.85));
                } else {
                    self.ui.p.fill(cell, ROW_RADIUS, c.card);
                    self.ui.p.stroke(cell, ROW_RADIUS, 1.0, c.line);
                }
                let mut inner = cell.inset(ROW_PAD, 0.0);
                self.ui.p.icon(*gl, inner.cut_left(20.0), 16.0, c.text);
                inner.cut_left(ROW_ICON - 20.0);
                self.ui.text(title, rect(inner.x, inner.y, (inner.w - 48.0).max(40.0), inner.h), 13.0, 400, c.text);
                self.ui.toggle(cell, ROW_PAD, ROW_RADIUS, *on, title, act.clone());
            }
            self.a.cut_top(ROW_GAP);
        }
    }
    pub fn note(&mut self, s: &str) {
        if !self.is_normal() {
            return;
        }
        let pad = if self.in_group { ROW_PAD } else { 4.0 };
        let w = (self.a.w - 2.0 * pad - 20.0).max(100.0);
        let h = self.ui.p.shared().measure(s, 12.0, 400, Some(w)).1;
        let r = self.a.cut_top(h + 16.0);
        if self.is_dry() {
            return;
        }
        let c = self.ui.c;
        self.ui.p.icon(g::INFO, rect(r.x + pad, r.y + 8.0, 14.0, 16.0), 12.0, c.faint);
        self.ui.para(s, rect(r.x + pad + 20.0, r.y + 8.0, w, h), 12.0, c.dim);
    }
}

/// Its place in the list of pages.
pub fn order(p: Page) -> usize {
    nav_groups(true).iter().flat_map(|g| g.iter()).position(|x| *x == p).unwrap_or(0)
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
    ($cur:expr, $a:ident . $b:ident . $d:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b.$d = $val) as Change)),+]
    };
}

/// The same for the bar of the screen called `$at`.
macro_rules! bar_picks {
    ($at:expr, $cur:expr, $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(on_bar($at, |f| f.$b = $val)) as Change)),+]
    };
}
/// A change to the bar of the screen `at`.
fn on_bar(at: &str, f: impl Fn(&mut smooth_core::config::Face) + 'static) -> impl Fn(&mut Config) + 'static {
    let at = at.to_string();
    move |c| f(c.bar.on_mut(&at))
}

/// On two pages, because it belongs to both.
fn what_enter_does(l: &mut List) {
    let cfg = &l.ui.st.cfg;
    l.tags("ai ask enter return key web search shift default").pick(
        tr("Enter"),
        tr("With something that is not found. Shift + Enter does the other one"),
        picks!(cfg.search.enter, search.enter; tr("Searches the web") => Enter::Web, tr("Asks the AI") => Enter::Ai),
    );
}
/// Clear display name for each CLI assistant in Settings (avoids confusing Antigravity CLI with Gemini web).
fn tool_label(t: smooth_core::ask::Tool) -> &'static str {
    use smooth_core::ask::Tool;
    match t {
        Tool::Codex => "Codex",
        Tool::Claude => "Claude",
        Tool::Gemini => "Antigravity",
        Tool::GeminiCli => "Gemini",
        Tool::Ollama => "Ollama",
        Tool::LmStudio => "LM Studio",
    }
}
/// Unified AI & Voice Downloads (Beta), assistants, local models, and history.
fn assistants(l: &mut List) {
    use crate::jobs::AuthState;
    use smooth_core::ask::Tool;
    use smooth_core::config::TtsBackend;
    let st = l.ui.st;
    let v = &st.cfg.voice;
    let (all, usual) = (st.answerers(), st.usual_row());
    const TAGS: &str = "ai ask assistant default model codex chatgpt openai claude anthropic gemini google antigravity agy ollama lm studio local install voice download beta tts stt";
    let need_login = |t: Tool| match t {
        Tool::Claude => st.found.claude == AuthState::NeedLogin,
        Tool::Gemini => st.found.antigravity == AuthState::NeedLogin,
        Tool::Codex => st.found.codex == AuthState::NeedLogin,
        _ => false,
    };
    if crate::voice_ctrl::voice_unlocked(st) {
        l.group(tr("AI & Voice (Beta)"), |l| {
            l.tags("voice feedback bug report beta").button(tr("Voice AI feedback"), "", tr("Report feedback"), Act::ReportBug);
        });
    }
    l.group(tr("Downloads & Setup"), |l| {
        for t in [Tool::Codex, Tool::Claude, Tool::Gemini, Tool::GeminiCli] {
            let installed = st.ai.contains(&t);
            if let Some(setup) = st.ai_setup.get(&t) {
                l.tags(TAGS).setup_progress(tool_label(t), t, setup, installed);
                continue;
            }
            if installed {
                if need_login(t) && !t.login().is_empty() {
                    l.tags(TAGS).button(tool_label(t), tr("Sign in to connect your account"), tr("Sign in"), Act::AskLogin(t));
                } else {
                    for (i, w) in all.iter().enumerate().filter(|(_, w)| w.tool == t) {
                        l.tags(TAGS).choice(tool_label(t), &how(t), usual == Some(i), Act::AskChoose(w.clone()));
                    }
                }
                continue;
            }
            // Legacy Gemini CLI is only shown when already installed.
            if t == Tool::GeminiCli {
                continue;
            }
            l.tags(TAGS).button(tool_label(t), tr("Install and sign in"), tr("Install"), Act::AskInstall(t));
        }
        if crate::voice_ctrl::voice_unlocked(st) {
            // 2. Voice Listening model (STT - Whisper)
            l.tags(TAGS).pick(
                tr("Voice listening model"),
                tr("Fast (~60 MB) is instant; Accurate (~190 MB) handles accents and French better"),
                picks!(v.model, voice.model; tr("Fast (~60 MB)") => VoiceModel::Fast, tr("Accurate (~190 MB)") => VoiceModel::Accurate),
            );
            if st.voice_download.active {
                let pct = (st.voice_download.pct * 100.0).round() as u32;
                let detail = format!("{pct}% · {}", st.voice_download.detail);
                l.tags(TAGS).button(tr("Downloading listening model"), &detail, tr("Cancel"), Act::VoiceDownloadCancel);
            } else if !st.voice_ready {
                let sub = st.voice_download.error.as_deref().unwrap_or_else(|| tr("Required for local voice commands (stays 100% on this PC)"));
                l.tags(TAGS).button(tr("Voice listening model"), sub, tr("Download"), Act::VoiceDownload);
            } else {
                let used = if st.voice_disk_bytes > 0 { bytes(st.voice_disk_bytes) } else { tr("Installed").into() };
                l.tags(TAGS).button(tr("Voice listening model ready"), &used, tr("Delete"), Act::VoiceDeleteData);
            }
            // 3. Voice Speaking model (TTS - Read AI answers aloud)
            l.tags(TAGS).pick(
                tr("Voice speaking model"),
                tr("Windows Voice works instantly; Offline Neural (~60 MB) downloads a natural local voice"),
                picks!(v.tts_backend, voice.tts_backend; tr("Windows Voice") => TtsBackend::Windows, tr("Offline Neural (~60 MB)") => TtsBackend::Piper),
            );
            if v.tts_backend == TtsBackend::Piper {
                if st.tts_download.active {
                    let pct = (st.tts_download.pct * 100.0).round() as u32;
                    let detail = format!("{pct}% · {}", st.tts_download.detail);
                    l.tags(TAGS).button(tr("Downloading speaking voice"), &detail, tr("Cancel"), Act::TtsDownloadCancel);
                } else if !st.tts_ready {
                    let sub = st.tts_download.error.as_deref().unwrap_or_else(|| tr("Download once into your user folder for natural offline speech"));
                    l.tags(TAGS).button(tr("Offline speaking voice"), sub, tr("Download"), Act::TtsDownload);
                } else {
                    l.tags(TAGS).button(tr("Offline speaking voice ready"), tr("Stored in your Smoove voice folder"), tr("Delete"), Act::TtsDeleteData);
                }
            }
            l.tags(TAGS).button(
                tr("Test speaking voice"),
                if st.tts_speaking { tr("Speaking…") } else { tr("Plays a short sample on your selected output device") },
                if st.tts_speaking { tr("Stop") } else { tr("Test") },
                if st.tts_speaking { Act::TtsStop } else { Act::TtsTest },
            );
        }
        if usual.is_none() && !all.is_empty() {
            l.note(&tr("Choose who answers when you press {}. The others answer to their own command.").replace("{}", st.search_keys().0));
        }
        if st.ai.iter().any(|t| !t.local()) {
            l.tags("ai fast fastest quick model haiku luna helium flash speed slow").toggle(
                tr("Fastest models"),
                tr("GPT Luna, Claude Haiku and Gemini Helium. Off: the model you chose last in each app"),
                st.cfg.search.fast,
                |c| c.search.fast ^= true,
            );
        }
        if st.ai.iter().any(|t| t.supports_warm()) {
            l.tags("ai warm instant fast keep alive claude antigravity ram memory sleep games").toggle(
                tr("Keep assistant warm"),
                tr("Instant replies for Claude & Antigravity (~100–250 MB RAM). Sleeps after 10 min and pauses in games"),
                st.cfg.search.warm,
                |c| c.search.warm ^= true,
            );
        }
        let any_warm = matches!(st.warm_status, WarmStatus::Warm(_)) || st.voice_warm || !st.model_live.is_empty() || st.model_meta.get(&Tool::LmStudio).is_some_and(|v| v.iter().any(|m| m.loaded));
        if any_warm {
            let mut parts: Vec<String> = Vec::new();
            if let WarmStatus::Warm(t) = st.warm_status {
                parts.push(format!("{} (~150 MB)", tool_label(t)));
            }
            if st.voice_warm {
                parts.push("Whisper (~120 MB)".into());
            }
            if !st.model_live.is_empty() {
                let vram: u64 = st.model_live.iter().map(|m| m.vram_bytes).sum();
                let ram: u64 = st.model_live.iter().map(|m| m.size_bytes.saturating_sub(m.vram_bytes)).sum();
                if vram > 0 {
                    parts.push(format!("Ollama {} VRAM", bytes(vram)));
                } else if ram > 0 {
                    parts.push(format!("Ollama {} RAM", bytes(ram)));
                }
            }
            l.tags("ai memory ram sleep unload warm stop").button(tr("Active AI memory"), &parts.join(" · "), tr("Sleep all"), Act::AiSleepAll);
        }
        l.tags("ai scan look detect find refresh").button(tr("Scan again"), "", tr("Scan again"), Act::AskLook);
        l.tags("ai not found missing where path folder installed detect find locate").button(tr("Locate manually"), "", tr("Choose…"), Act::AskPlace);
        if st.ai_looked {
            l.note(&st.ai_found(tr).join(" · "));
        }
    });
    let local_installed = st.ai.iter().any(|t| t.local());
    l.group(tr("Local models"), |l| {
        for t in [Tool::Ollama, Tool::LmStudio] {
            if !st.ai.contains(&t) {
                l.tags(TAGS).button(t.name(), tr("Run models privately on this PC"), tr("Get it"), Act::Url(t.site().into()));
                continue;
            }
            let mut found_any = false;
            for (i, w) in all.iter().enumerate().filter(|(_, w)| w.tool == t) {
                found_any = true;
                let sub = if !w.model.is_empty() {
                    let base = format!("{} · {}", t.name(), st.command_of(w));
                    if let Some(est) = st.model_idle_estimate(t, &w.model) {
                        format!("{base} · {}", smooth_core::ask::format_idle_usage(&est, smooth_core::i18n::french()))
                    } else {
                        base
                    }
                } else {
                    tr("Its models appear here once it is running").into()
                };
                l.tags(TAGS).choice(w.name(), &sub, usual == Some(i), Act::AskChoose(w.clone()));
            }
            if !found_any {
                l.tags(TAGS).choice(t.name(), tr("Its models appear here once it is running"), false, Act::None);
            }
        }
        if local_installed {
            use smooth_core::config::LocalIdle;
            let active_local = usual.and_then(|i| all.get(i)).filter(|w| w.tool.local() && !w.model.is_empty()).or_else(|| all.iter().find(|w| w.tool.local() && !w.model.is_empty()));
            let idle_note = match active_local.and_then(|w| st.model_idle_estimate(w.tool, &w.model).map(|e| (w.name(), e))) {
                Some((mname, est)) => {
                    let usage = smooth_core::ask::format_idle_usage(&est, smooth_core::i18n::french());
                    let gpu_note = if st.gpu_vram >= 1024 * 1024 * 1024 { format!(" ({} GPU)", bytes(st.gpu_vram)) } else { String::new() };
                    format!("{mname}: {usage}{gpu_note}. {}", tr("Always unloads automatically when a game starts."))
                }
                None => tr("Local models always unload automatically as soon as a game starts so your graphics card stays free.").into(),
            };
            l.tags("ai ollama lm studio local idle warm keep alive vram ram memory fast speed").pick(
                tr("Keep local model ready"),
                tr("Faster replies; unloads in games"),
                picks!(
                    st.cfg.search.local_idle,
                    search.local_idle;
                    tr("2 min") => LocalIdle::Short,
                    tr("10 min") => LocalIdle::Medium,
                    tr("30 min") => LocalIdle::Long,
                    tr("Always") => LocalIdle::Always
                ),
            );
            let lms_loaded: Vec<&str> = st.model_meta.get(&Tool::LmStudio).into_iter().flatten().filter(|m| m.loaded).map(|m| m.name.as_str()).collect();
            if !st.model_live.is_empty() || !lms_loaded.is_empty() {
                let total_vram: u64 = st.model_live.iter().map(|m| m.vram_bytes).sum();
                let total_ram: u64 = st.model_live.iter().map(|m| m.size_bytes.saturating_sub(m.vram_bytes)).sum();
                let mut names: Vec<&str> = st.model_live.iter().map(|m| m.name.as_str()).collect();
                for n in &lms_loaded {
                    if !names.contains(n) {
                        names.push(*n);
                    }
                }
                let detail = if total_vram > 0 && total_ram > 256 * 1024 * 1024 {
                    format!("{} · {} VRAM + {} RAM", names.join(", "), bytes(total_vram), bytes(total_ram))
                } else if total_vram > 0 {
                    format!("{} · {} VRAM", names.join(", "), bytes(total_vram))
                } else if total_ram > 0 {
                    format!("{} · {} RAM", names.join(", "), bytes(total_ram))
                } else {
                    format!("{} · LM Studio", names.join(", "))
                };
                l.tags("ai ollama lm studio unload vram ram memory free").button(tr("Local model in memory"), &detail, tr("Unload now"), Act::AskUnload);
            }
            l.note(&idle_note);
        }
    });
    l.group(tr("History"), |l| {
        l.tags("ai history questions answers remember privacy")
            .toggle(tr("Remember questions and answers"), tr("On this PC only, to read them again or go on asking"), st.cfg.search.talks, |c| c.search.talks ^= true);
        let n = st.talks.all.len();
        if n > 0 {
            let kept = plural(n as u64, "conversation", "conversations", ["conversation", "conversations"]);
            l.tags("ai history questions answers").button(tr("Earlier questions"), &kept, tr("Show"), Act::AskPast);
            l.tags("ai history delete clear forget questions privacy");
            if st.talks_doomed {
                l.button(tr("Delete all of them?"), tr("They cannot come back"), tr("Delete for good"), Act::AskForgetAll(true));
            } else {
                l.button(tr("Delete all"), "", tr("Delete…"), Act::AskForgetAll(false));
            }
        }
    });
}

fn voice_settings(l: &mut List) {
    let st = l.ui.st;
    let v = &st.cfg.voice;
    const VTAGS: &str = "voice mic microphone speech whisper speak talk dictation audio";
    l.group(tr("Voice controls"), |l| {
        l.tags(VTAGS).toggle(tr("Enable local voice"), tr("100% on-device speech recognition. Audio stays in RAM and never leaves this PC."), v.enabled, |c| c.voice.enabled ^= true);
        l.tags(VTAGS)
            .toggle(tr("Read AI answers aloud"), tr("When you ask a general question by voice instead of a task, Smoove reads the AI answer aloud"), v.read_answers, |c| c.voice.read_answers ^= true);
        l.tags(VTAGS).pick(
            tr("How to trigger voice"),
            tr("Hold Win past 420 ms without another key; Win+E/V/Tab keep working normally"),
            picks!(
                v.trigger,
                voice.trigger;
                tr("Both") => VoiceTrigger::Both,
                tr("Hold Win") => VoiceTrigger::WinHold,
                tr("Hands-free") => VoiceTrigger::WinLatch
            ),
        );
        l.tags(VTAGS).keys(Action::Voice, tr("Optional extra shortcut to toggle listening"), Some((v.alt_space, |c| c.voice.alt_space ^= true)));
        l.tags(VTAGS).toggle(tr("Wake word (Hey Smoove)"), tr("Listen offline for a trigger phrase. Pauses automatically when another app uses your mic."), v.wake_word, |c| c.voice.wake_word ^= true);
        l.tags(VTAGS).pick(
            tr("Wake phrase"),
            tr("Say the phrase alone to open voice, or say a full command in one breath"),
            &[
                ("Hey Smoove", v.wake_phrase.eq_ignore_ascii_case("Hey Smoove"), Rc::new(|c: &mut Config| c.voice.wake_phrase = "Hey Smoove".into())),
                ("Smoove", v.wake_phrase.eq_ignore_ascii_case("Smoove"), Rc::new(|c: &mut Config| c.voice.wake_phrase = "Smoove".into())),
                ("Ok Smoove", v.wake_phrase.eq_ignore_ascii_case("Ok Smoove"), Rc::new(|c: &mut Config| c.voice.wake_phrase = "Ok Smoove".into())),
            ],
        );
        l.tags(VTAGS).toggle(tr("Allow wake word in fullscreen & games"), tr("Run commands like stop music or volume down silently with zero overlay or focus steal"), v.wake_in_fullscreen, |c| {
            c.voice.wake_in_fullscreen ^= true
        });
        l.tags(VTAGS).pick(tr("Voice language"), "", picks!(v.language, voice.language; tr("Auto") => VoiceLang::Auto, tr("English") => VoiceLang::En, tr("French") => VoiceLang::Fr));
        l.tags(VTAGS).toggle(tr("Lower music while listening"), tr("Smoothly ducks background audio to 20% and restores it after"), v.duck_media, |c| c.voice.duck_media ^= true);
        l.tags(VTAGS).toggle(tr("Soft start and stop chime"), tr("Respects Do Not Disturb and mute"), v.chime, |c| c.voice.chime ^= true);
        l.tags(VTAGS).toggle(tr("Auto-send after silence"), tr("Sends automatically after 1.3 s of quiet in hands-free mode"), v.auto_send, |c| c.voice.auto_send ^= true);
        l.tags(VTAGS).toggle(tr("Smart Smoove actions"), tr("Handle calendar, to-dos, timers, workspaces and system toggles offline first"), v.smart_actions, |c| c.voice.smart_actions ^= true);
        l.tags("voice refresh audio devices").button(tr("Audio devices"), tr("Scan microphones and speakers again"), tr("Refresh"), Act::VoiceRefreshDevices);
    });
    l.group(tr("Input microphone"), |l| {
        l.tags("voice microphone input device").choice(
            tr("Windows default"),
            tr("Follows the system default microphone"),
            v.input_device.is_empty(),
            Act::Set(Rc::new(|c: &mut Config| c.voice.input_device.clear())),
        );
        for dev in &st.voice_devices.0 {
            let id = dev.id.clone();
            let sub = if dev.default { tr("System default") } else { "" };
            l.tags("voice microphone input device").choice(&dev.name, sub, v.input_device == dev.id, Act::Set(Rc::new(move |c: &mut Config| c.voice.input_device = id.clone())));
        }
    });
    l.group(tr("Output device"), |l| {
        l.tags("voice speaker output device").choice(
            tr("Windows default"),
            tr("Used for music ducking and soft chime"),
            v.output_device.is_empty(),
            Act::Set(Rc::new(|c: &mut Config| c.voice.output_device.clear())),
        );
        for dev in &st.voice_devices.1 {
            let id = dev.id.clone();
            let sub = if dev.default { tr("System default") } else { "" };
            l.tags("voice speaker output device").choice(&dev.name, sub, v.output_device == dev.id, Act::Set(Rc::new(move |c: &mut Config| c.voice.output_device = id.clone())));
        }
    });
}

/// All of them, as they are written on the page.
/// The ones that stay as they are.
pub fn fixed_shortcuts(st: &State) -> Vec<(&'static str, &'static str)> {
    vec![
        ("Ctrl + Alt + Win", tr("Lock or unlock the Windows key")),
        ("Alt + Tab", tr("Switch windows")),
        ("Shift + ↵", if st.enter_asks() { tr("Search the web for what you typed") } else { tr("Ask an AI what you typed in the search") }),
        ("Ctrl + ↵", tr("Open a result as administrator")),
        ("Ctrl + 1…4", tr("Only apps, files or media in the search")),
        ("Esc", tr("Close")),
    ]
}
/// What a shortcut does, in the list of them and in a warning.
fn keys_name(a: Action) -> &'static str {
    match a {
        Action::Start => tr("Open Smoove Start"),
        Action::Search => tr("Search"),
        Action::Quick => tr("Quick settings"),
        Action::Tray => tr("Apps in the background"),
        Action::Tasks => tr("Through the apps on the bar"),
        Action::App => tr("Open or switch to an app on the bar"),
        Action::AppNew => tr("New window of that app"),
        Action::AppLast => tr("The window of that app you used last"),
        Action::AppMenu => tr("Menu of that app"),
        Action::AppAdmin => tr("That app as administrator"),
        Action::Clips => tr("What you copied"),
        Action::Emoji => tr("Emoji and symbols"),
        Action::Run => tr("Run a command or app"),
        Action::WinX => tr("Menu with Windows tools"),
        Action::SwitchStay => tr("Switcher that stays open"),
        Action::Fold => tr("Hide or show a floating bar"),
        Action::Stage => tr("Turn StageFlow on or off"),
        Action::Voice => tr("Talk to Smoove"),
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.group(tr("You"), |l| {
                l.tags("name user profile greeting call").field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
                l.tags("language locale english french francais langue").pick(
                    tr("Language"),
                    "",
                    picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Français" => Lang::Fr),
                );
            });
            l.group(tr("Time"), |l| {
                l.tags("time format 24h 12h am pm hour clock").pick(
                    tr("Clock"),
                    "",
                    picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, "24 h" => Clock::H24, "12 h" => Clock::H12),
                );
                l.tags("clock seconds time taskbar").toggle(tr("Show seconds"), tr("On the clock of the bar"), cfg.general.seconds, |c| c.general.seconds ^= true);
                l.tags("clock time date click calendar weather pill home").pick(
                    tr("Clicking the clock"),
                    tr("With weather, without opening the pill"),
                    &[
                        (tr("Calendar"), cfg.general.clock_calendar, Rc::new(|c: &mut Config| c.general.clock_calendar = true)),
                        (tr("The pill"), !cfg.general.clock_calendar, Rc::new(|c: &mut Config| c.general.clock_calendar = false)),
                    ],
                );
                for (i, z) in cfg.general.clocks.iter().enumerate() {
                    let time = st.elsewhere().into_iter().nth(i).map_or(String::new(), |t| t.1);
                    l.tags("world clock time zone city").field(tr("Name of the clock"), &time, Field::ClockName(i as u8), &z.name);
                    l.tags("world clock time zone city remove").button(
                        &z.name,
                        tr("Shown in the calendar, and when you rest on the clock"),
                        tr("Remove"),
                        Act::Set(Rc::new(move |c| {
                            if i < c.general.clocks.len() {
                                c.general.clocks.remove(i);
                            }
                        })),
                    );
                }
                if cfg.general.clocks.len() < smooth_core::config::CLOCKS {
                    l.tags("world clock time zone second another city country").field(
                        tr("Another clock"),
                        tr("For another place, in the calendar and when you rest on the clock"),
                        Field::Zone,
                        tr("Search for a city"),
                    );
                    for (i, name) in st.zone_hits.iter().take(5) {
                        let (zone, shown) = &st.zones[*i];
                        l.tags("world clock time zone city").button(name, shown, tr("Add"), Act::AddClock(zone.clone(), name.clone()));
                    }
                }
                l.tags("calendar week monday sunday first day").toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            });
            l.group("Windows", |l| {
                l.tags("autostart startup boot login launch windows").switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
                l.tags("taskbar windows bar hide explorer shell")
                    .toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
                if cfg.general.replace_taskbar {
                    l.tags("taskbar windows autohide badges flashing corner desktop default").toggle(
                        tr("Quiet Windows taskbar"),
                        tr("Hides it by itself, without badges or flashing, on one screen only"),
                        cfg.general.quiet_windows,
                        |c| c.general.quiet_windows ^= true,
                    );
                }
            });
            l.group(tr("Start afresh"), reset_all);
        }
        Page::Devices => {
            l.group(tr("Phone Mirroring"), |l| {
                l.tags("scrcpy android phone mirror usb wireless screen").button(tr("Phone Mirroring"), "", tr("Open"), Act::OpenInMainPill(HomeTab::Phone));
                let p = &st.cfg.phone;
                l.tags("scrcpy phone mirror resolution quality").pick_acts(
                    tr("Resolution"),
                    "",
                    &[("1200p", p.max_size == 1200, Act::PhoneSetRes(1200)), ("1600p", p.max_size == 1600, Act::PhoneSetRes(1600)), ("1920p", p.max_size == 1920, Act::PhoneSetRes(1920))],
                );
                l.tags("scrcpy phone mirror bitrate quality").pick_acts(
                    tr("Bitrate"),
                    "",
                    &[
                        ("8 Mbps", p.bitrate_mbps == 8, Act::PhoneSetBitrate(8)),
                        ("12 Mbps", p.bitrate_mbps == 12, Act::PhoneSetBitrate(12)),
                        ("20 Mbps", p.bitrate_mbps == 20, Act::PhoneSetBitrate(20)),
                    ],
                );
                l.tags("scrcpy phone mirror fps framerate quality").pick_acts(
                    tr("Frame rate"),
                    "",
                    &[("60 FPS", p.max_fps == 60, Act::PhoneSetFps(60)), ("90 FPS", p.max_fps == 90, Act::PhoneSetFps(90)), ("120 FPS", p.max_fps == 120, Act::PhoneSetFps(120))],
                );
                l.tags("scrcpy phone mirror audio sound").switch(tr("Forward phone audio"), "", p.audio, Act::PhoneToggleAudio);
                l.tags("scrcpy phone mirror screen off").switch(tr("Turn phone screen off"), "", p.turn_screen_off, Act::PhoneToggleScreenOff);
                l.tags("scrcpy phone mirror stay awake").switch(tr("Keep phone awake while mirroring"), "", p.stay_awake, Act::PhoneToggleStayAwake);
                l.tags("scrcpy phone mirror top always on top").switch(tr("Always on top"), "", p.always_on_top, Act::PhoneToggleTop);
            });
            l.group("SmooveDrop", |l| {
                l.tags("lan share beam smoovedrop localsend transfer files local network wifi")
                    .toggle("SmooveDrop", tr("Share files on your Wi-Fi"), cfg.lan_share.enabled, |c| c.lan_share.enabled ^= true);
                if cfg.lan_share.enabled {
                    l.tags("smoovedrop open panel nearby devices").button(tr("Open SmooveDrop"), "", tr("Open"), Act::OpenInMainPill(HomeTab::SmooveDrop));
                    l.tags("smoovedrop progress pill notifications transfer").pick(
                        tr("Transfer progress"),
                        "",
                        &[
                            (
                                tr("Pill"),
                                cfg.lan_share.progress == smooth_core::lanshare::SmooveDropProgress::Pill,
                                Rc::new(|c: &mut Config| c.lan_share.progress = smooth_core::lanshare::SmooveDropProgress::Pill),
                            ),
                            (
                                tr("Notifications"),
                                cfg.lan_share.progress == smooth_core::lanshare::SmooveDropProgress::Notifications,
                                Rc::new(|c: &mut Config| c.lan_share.progress = smooth_core::lanshare::SmooveDropProgress::Notifications),
                            ),
                            (
                                tr("Both"),
                                cfg.lan_share.progress == smooth_core::lanshare::SmooveDropProgress::Both,
                                Rc::new(|c: &mut Config| c.lan_share.progress = smooth_core::lanshare::SmooveDropProgress::Both),
                            ),
                            (
                                tr("Off"),
                                cfg.lan_share.progress == smooth_core::lanshare::SmooveDropProgress::Off,
                                Rc::new(|c: &mut Config| c.lan_share.progress = smooth_core::lanshare::SmooveDropProgress::Off),
                            ),
                        ],
                    );
                    l.tags("lan share smoovedrop localsend games pause").toggle(tr("Pause in games"), "", cfg.lan_share.pause_in_games, |c| c.lan_share.pause_in_games ^= true);
                    l.tags("lan share smoovedrop localsend auto accept").toggle(tr("Auto-accept transfers"), "", cfg.lan_share.auto_accept, |c| c.lan_share.auto_accept ^= true);
                    l.tags("smoovedrop firewall public private wifi").button(tr("Windows Firewall"), tr("Allow discovery on Public Wi-Fi"), tr("Fix Public Wi-Fi"), Act::SmooveDropFixFirewall);
                }
            });
            l.group(tr("Camera Mirror"), |l| {
                l.tags("camera mirror preview webcam video").button(tr("Camera Mirror"), "", tr("Open"), Act::OpenInMainPill(HomeTab::Camera));
                l.tags("camera flip mirror horizontal").toggle(tr("Mirror camera horizontally"), "", cfg.camera.mirrored, |c| c.camera.mirrored ^= true);
            });
        }
        Page::Tools => {
            l.group(tr("Admin Helper"), |l| {
                l.tags("admin helper uac elevation privilege firewall scrcpy bcu fans vpn").button(
                    tr("Admin Helper"),
                    tr("Fans, VPN tunnels, firewall, and deep uninstall without repeated prompts"),
                    if st.admin_helper { tr("Remove") } else { tr("Enable once") },
                    if st.admin_helper { Act::AdminHelperRemove } else { Act::AdminHelperInstall },
                );
            });
            l.group(tr("Keep awake and File Shelf"), |l| {
                l.tags("keep awake amphetamine caffeine sleep display screen timer").switch(tr("Keep awake"), tr("Prevent sleep and screen dimming"), st.keep_awake, Act::KeepAwakeToggle);
                l.tags("file shelf boringnotch drag drop").button(tr("File Shelf"), "", tr("Open"), Act::OpenInMainPill(HomeTab::Shelf));
            });
            l.group(tr("Network display"), |l| {
                l.tags("network speed unit mb/s mbps graph").pick(
                    tr("Network speed unit"),
                    "",
                    &[
                        (tr("MB/s"), cfg.qos.unit == smooth_core::qos::NetSpeedUnit::MBps, Rc::new(|c: &mut Config| c.qos.unit = smooth_core::qos::NetSpeedUnit::MBps)),
                        (tr("Mbps"), cfg.qos.unit == smooth_core::qos::NetSpeedUnit::Mbps, Rc::new(|c: &mut Config| c.qos.unit = smooth_core::qos::NetSpeedUnit::Mbps)),
                    ],
                );
                l.tags("network speed app rows two lines compact download upload")
                    .toggle(tr("Download and upload below each other"), tr("For each app in the Network pill"), cfg.qos.two_lines, |c| c.qos.two_lines ^= true);
            });
            l.group(tr("Temperatures and fans"), |l| {
                use smooth_core::fans::{FanCfg, GUARD};
                let on = cfg.bar.face.order.contains(&Island::Fans);
                let part = |v: u8, (a, b): (u8, u8)| (v - a) as f32 / (b - a) as f32;
                l.tags("temperature pill bar cpu gpu fan heat").switch(
                    tr("Temperatures on the bar"),
                    &crate::fans::told(st),
                    on,
                    Act::Set(Rc::new(move |c| if on { c.bar.face.order.retain(|x| *x != Island::Fans) } else { c.bar.face.order.push(Island::Fans) })),
                );
                l.tags("fan speed curve preset cooling rpm").button(tr("Fans"), tr("Speed, presets and curves, next to the temperatures"), tr("Open"), Act::Open(What::Widget(Island::Fans)));
                l.tags("temperature warning alert notification too hot").toggle(
                    tr("Tell me when it gets too hot"),
                    tr("Smoove reads the temperatures every few seconds for it, also in games"),
                    cfg.fans.warn,
                    |c| c.fans.warn ^= true,
                );
                if cfg.fans.warn {
                    l.tags("temperature limit cpu processor").slider(tr("Limit for the processor"), "", part(cfg.fans.warn_cpu, FanCfg::WARN), &format!("{} °C", cfg.fans.warn_cpu), Slide::WarnCpu);
                    l.tags("temperature limit gpu graphics card").slider(
                        tr("Limit for the graphics card"),
                        "",
                        part(cfg.fans.warn_gpu, FanCfg::WARN),
                        &format!("{} °C", cfg.fans.warn_gpu),
                        Slide::WarnGpu,
                    );
                }
                l.tags("fan emergency limit full speed safety guard").slider(
                    tr("Full fan speed from"),
                    tr("For fans you set yourself. This cannot be switched off."),
                    part(cfg.fans.guard, (GUARD.0, GUARD.1)),
                    &format!("{} °C", cfg.fans.guard),
                    Slide::FanGuard,
                );
                if crate::fans::changed(cfg) > 0 {
                    l.tags("fan automatic reset default").button(tr("All fans back to automatic"), "", tr("Reset"), Act::Fan(crate::fans::FanAct::AllAuto));
                }
            });
            l.group("VPN", |l| {
                let on = cfg.bar.face.order.contains(&Island::Vpn);
                l.tags("vpn pill bar proton nord mullvad tailscale warp wireguard openvpn").switch(
                    tr("VPN on the bar"),
                    &super::vpn::told(st),
                    on,
                    Act::Set(Rc::new(move |c| if on { c.bar.face.order.retain(|x| *x != Island::Vpn) } else { c.bar.face.order.push(Island::Vpn) })),
                );
                l.tags("vpn country flag code pill").toggle(tr("Show the country in the pill"), "", cfg.vpn.show_country, |c| c.vpn.show_country ^= true);
                l.tags("vpn address ip country look up exit cloudflare privacy").toggle(
                    tr("Look up my address by itself"),
                    tr("Asks Cloudflare each time a VPN connects, to show the address and country others see"),
                    cfg.vpn.look_up,
                    |c| c.vpn.look_up ^= true,
                );
                l.tags("vpn hide address ip stream cover")
                    .toggle(tr("Keep the address covered"), tr("Until you click the eye, for streams and screenshots"), cfg.vpn.hide_address, |c| c.vpn.hide_address ^= true);
            });
            l.group(tr("Deep Uninstaller"), |l| {
                let installed = smooth_platform::bcu::bcu_console_path().is_some();
                l.tags("bcu uninstall deep remove").badge_row(tr("Deep uninstall"), "", if installed { tr("Ready") } else { tr("Downloads on first use") });
            });
        }
        Page::Look => {
            l.group(tr("Wallpaper"), |l| {
                let folder = cfg.wallpaper.folder.as_str();
                l.tags("live wallpaper video folder background").button(
                    tr("Wallpaper folder"),
                    if folder.is_empty() { tr("Your pictures and those of Windows") } else { folder },
                    tr("Choose folder…"),
                    Act::Film(crate::live::Reel::Folder),
                );
            });
            l.group(tr("Theme"), |l| {
                l.tags("dark light mode appearance theme system").pick(
                    tr("Theme"),
                    "",
                    picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto),
                );
                let is_glass = cfg.look.glass != Glass::Solid;
                l.tags("glass blur acrylic solid backdrop transparent").pick(
                    tr("Background"),
                    "",
                    &[
                        (
                            tr("Glass"),
                            is_glass,
                            Rc::new(|c: &mut Config| {
                                c.look.glass = Glass::Live;
                                if c.look.tint >= 0.85 {
                                    c.look.tint = 0.42;
                                }
                            }),
                        ),
                        (tr("Solid"), !is_glass, Rc::new(|c: &mut Config| c.look.glass = Glass::Solid)),
                    ],
                );
                if is_glass {
                    let frac = ((cfg.look.tint - 0.15) / 0.85).clamp(0.0, 1.0);
                    l.tags("glass opacity tint transparency frosted blur").slider_pct(tr("Glass opacity"), "", frac, (cfg.look.tint * 100.0).round() as i32, Slide::Tint);
                }
                if is_glass && !st.look.transparency {
                    l.tags("windows transparency effects settings").button(
                        tr("Windows Transparency Effects is off"),
                        tr("Enable it in Windows to see Glass blur"),
                        tr("Open Colours"),
                        Act::Url("ms-settings:colors".into()),
                    );
                }
                l.tags("scale dpi ui size small medium normal large bigger smaller").pick(
                    tr("Size"),
                    "",
                    picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger),
                );
                l.tags("corner radius round rounded square sharp edges shape").slider_pct(tr("Corners"), "", cfg.look.corners, (cfg.look.corners * 100.0).round() as i32, Slide::Corners);
            });
            l.group(tr("Colours"), |l| {
                l.tags("primary accent colour color palette picker eyedropper rainbow hsl hex custom code");
                colour_row(l, ColorKind::Accent);
                if st.color_picker == Some(ColorKind::Accent) && (l.is_normal() || l.last_was_hit()) {
                    color_picker_card(l, ColorKind::Accent);
                }
                l.tags("secondary glass background tint colour color palette picker eyedropper rainbow hsl hex custom code");
                colour_row(l, ColorKind::Glass);
                if st.color_picker == Some(ColorKind::Glass) && (l.is_normal() || l.last_was_hit()) {
                    color_picker_card(l, ColorKind::Glass);
                }
                l.tags("album art cover music tint colour color adaptive")
                    .toggle(tr("Colour from the album cover"), tr("For the music in the pill"), cfg.look.album_colour, |c| c.look.album_colour ^= true);
            });
            l.group(tr("Match Windows"), |l| {
                l.tags("match windows accent theme borders title bars system sync undo").toggle(
                    tr("Match Windows to Smoove"),
                    tr("Every change is backed up and restored when switched off"),
                    cfg.look.match_win.enabled,
                    |c| {
                        c.look.match_win.enabled ^= true;
                        if c.look.match_win.enabled && !c.look.match_win.any_active() {
                            c.look.match_win.accent = true;
                            c.look.match_win.theme = true;
                            c.look.match_win.borders = true;
                        }
                    },
                );
                if let Some((_, left)) = &st.match_try {
                    l.tags("try preview keep revert countdown").button(tr("Preview active"), &tr("Reverts in {} s unless kept").replace("{}", &left.to_string()), tr("Keep"), Act::MatchKeep);
                    l.tags("revert undo cancel preview").button(tr("Undo preview"), "", tr("Revert"), Act::MatchRevert);
                } else {
                    l.tags("try preview 15 seconds test match windows").button(
                        tr("Preview for 15 seconds"),
                        tr("Applies accent, theme and window borders, then puts everything back unless you keep it"),
                        tr("Try it"),
                        Act::MatchTry,
                    );
                }
                if cfg.look.match_win.enabled {
                    l.tags("accent colour color palette windows").toggle(tr("Windows accent colour"), "", cfg.look.match_win.accent, |c| c.look.match_win.accent ^= true);
                    l.tags("light dark mode theme windows").toggle(tr("Windows light or dark"), "", cfg.look.match_win.theme, |c| c.look.match_win.theme ^= true);
                    l.tags("window border outline frame dwm accent").toggle(tr("Window borders"), "", cfg.look.match_win.borders, |c| c.look.match_win.borders ^= true);
                    l.tags("title bar caption header window dwm").toggle(tr("Window title bars"), "", cfg.look.match_win.title_bars, |c| c.look.match_win.title_bars ^= true);
                    l.tags("window border corners rounded sharp dwm").toggle(tr("Window corners"), "", cfg.look.match_win.corners, |c| c.look.match_win.corners ^= true);
                    l.tags("window border glass backdrop mica acrylic solid dwm").toggle(tr("Window glass backdrop"), "", cfg.look.match_win.backdrop, |c| c.look.match_win.backdrop ^= true);
                    l.tags("mouse cursor pointer accent arrow volantes").toggle(tr("Mouse pointer"), "", cfg.look.match_win.pointers, |c| c.look.match_win.pointers ^= true);
                    l.tags("lock screen wallpaper picture background").toggle(tr("Lock screen picture"), "", cfg.look.match_win.lock_screen, |c| c.look.match_win.lock_screen ^= true);
                    l.tags("folder icon desktop.ini explorer accent").toggle(tr("Folder icons"), "", cfg.look.match_win.folders, |c| c.look.match_win.folders ^= true);
                    if cfg.look.match_win.folders {
                        l.tags("choose folder icon picker").button(tr("Style a folder"), "", tr("Choose folder…"), Act::MatchFolderPick);
                        if st.match_folders > 0 {
                            l.tags("restore folder icons undo").button(
                                tr("Themed folders"),
                                &tr("{} folders styled by Smoove").replace("{}", &st.match_folders.to_string()),
                                tr("Restore all"),
                                Act::MatchFoldersUndo,
                            );
                        }
                    }
                }
            });
            l.group(tr("Desktop widgets"), |l| {
                l.tags("desktop widgets clock weather music wallpaper overlay")
                    .toggle(tr("Show desktop widgets"), tr("Drag to move or resize on the desktop"), cfg.look.widgets.enabled, |c| c.look.widgets.enabled ^= true);
                if cfg.look.widgets.enabled {
                    l.tags("desktop widget clock time date").toggle(tr("Clock widget"), "", cfg.look.widgets.clock.on, |c| c.look.widgets.clock.on ^= true);
                    l.tags("desktop widget weather temperature city").toggle(tr("Weather widget"), "", cfg.look.widgets.weather.on, |c| c.look.widgets.weather.on ^= true);
                    l.tags("desktop widget music media player controls").toggle(tr("Music widget"), "", cfg.look.widgets.music.on, |c| c.look.widgets.music.on ^= true);
                }
            });
            l.group(tr("Text"), |l| {
                l.tags("font typeface text family segoe inter").field(tr("Typeface"), "", Field::Font, "Segoe UI");
                l.tags("marquee scroll song title track overflow").toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            });
            l.group(tr("Motion"), |l| {
                l.tags("animation spring bouncy calm smooth physics feel").pick(
                    tr("Character"),
                    "",
                    picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm),
                );
                l.tags("animation speed fast slow relaxed snappy smooth").pick(
                    tr("Speed"),
                    "",
                    picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy),
                );
                l.tags("reduce motion animations off instant disable performance").toggle(tr("Reduce motion"), "", cfg.look.reduce_motion, |c| c.look.reduce_motion ^= true);
            });
        }
        Page::Bar => {
            let at = &*st.bar_of;
            let (face, own) = (cfg.bar.on(at), cfg.bar.screens.contains_key(at));
            if st.monitors.len() > 1 {
                l.group(tr("Screens"), bar_screens);
            }
            l.group(tr("Position"), |l| {
                l.tags("position edge bottom top left right vertical dock taskbar").pick(
                    tr("Place on the screen"),
                    "",
                    bar_picks!(at, face.edge, edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top, tr("Left") => Edge::Left, tr("Right") => Edge::Right),
                );
                l.tags("distance margin offset height edge gap float taskbar").slider(tr("Distance from edge"), "", face.edge_gap / MAX_EDGE_GAP, &format!("{:.0} px", face.edge_gap), Slide::EdgeGap);
                if face.edge.vertical() && st.monitor_count > 1 {
                    l.note(tr("Tip: on multi-monitor setups, place the bar on an outer edge so it does not sit between screens."));
                }
                if !own {
                    l.tags("monitors dual multi display screen everywhere").toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
                }
                l.tags("show desktop corner minimize hide windows strip").toggle(
                    tr("Show desktop button"),
                    tr("Click the bottom-right corner to hide or bring back your windows"),
                    cfg.bar.show_desktop,
                    |c| c.bar.show_desktop ^= true,
                );
            });
            l.group(tr("Hiding"), |l| {
                l.tags("autohide auto hide vanish edge reveal").pick(
                    tr("Hide by itself"),
                    if matches!(face.hide, Hide::Covered | Hide::Always) { tr("Touch the edge of the screen to bring it back") } else { "" },
                    bar_picks!(at, face.hide, hide; tr("Never") => Hide::Never, tr("Covered") => Hide::Covered, tr("Always") => Hide::Always, tr("Floating") => Hide::Floating),
                );
                match face.hide {
                    Hide::Never => l.tags("workarea reserve space maximized windows overlap").toggle(
                        tr("Keep space for the bar"),
                        tr("Maximised windows end above it"),
                        face.reserve_space,
                        on_bar(at, |f| f.reserve_space ^= true),
                    ),
                    Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                    Hide::Floating => l.note(&st.keyed(if cfg.general.fold_key && !shortcuts::of(cfg, Action::Fold).is_none() {
                        tr("Stays on top of your apps without taking room from them. The house button or Ctrl + Alt + B hides it and brings it back.")
                    } else {
                        tr("Stays on top of your apps without taking room from them. The arrow on the pill hides it, and the house button brings it back.")
                    })),
                    Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
                }
            });
            l.group(tr("Arrangement"), |l| {
                l.tags("gap spacing space distance between pills islands margin").slider(tr("Space between pills"), "", face.gap / MAX_GAP, &format!("{:.0} px", face.gap), Slide::Gap);
                l.tags("lock pills freeze fixed stop moving dragging resize accidental").toggle(tr("Lock pills"), "", cfg.bar.locked, |c| c.bar.locked ^= true);
                l.tags("free position drag move place left middle right anywhere split apart").toggle(
                    tr("Pills stay where you drop them"),
                    tr("Drag each one to its own place along the bar"),
                    face.free,
                    on_bar(at, |f| f.free ^= true),
                );
                if face.free {
                    if !face.spots.is_empty() {
                        l.tags("reset position row middle").button(
                            tr("Back to one row"),
                            tr("Forgets where each pill was put"),
                            tr("Reset"),
                            Act::Set(Rc::new(on_bar(at, |f| {
                                f.spots.clear();
                                f.placed.clear()
                            }))),
                        );
                    }
                    l.note(tr("They stick to both ends and snap to the middle, where a line shows up. Take the apps by the house to move them."));
                }
            });
            l.heading(tr("What is on it"));
            let island_items: Vec<_> = Island::ALL
                .iter()
                .copied()
                // Others have the clock, the apps and the bell. Messages and the volume come out of the pill.
                .filter(|i| !i.fixed() || own && *i != Island::Pill)
                .map(|i| {
                    let on = face.order.contains(&i);
                    let kw = match i {
                        Island::Pill => "centre media pill remove dynamic island home",
                        Island::Notifications => "notifications bell alerts badge pill",
                        Island::Status => "clock time status wifi volume quick settings",
                        Island::Apps => "apps taskbar dock windows pinned",
                        Island::Memory => "ram memory usage widget monitor stats",
                        Island::Cpu => "cpu processor usage widget monitor stats",
                        Island::Disk => "disk storage drive ssd space widget",
                        Island::Network => "network wifi internet speed bandwidth widget",
                        Island::Ai => "ai limits claude codex usage widget",
                        Island::ScreenTime => "screen time usage tracker widget",
                        Island::Spaces => "workspace workspaces windows layout arrange save restore",
                        Island::Wallpaper => "wallpaper background switcher widget",
                        Island::Folders => "app folders custom menu shortcuts droptop",
                        Island::SmooveDrop => "smoovedrop localsend lan file share drop airdrop",
                        Island::Camera => "camera mirror webcam preview notch",
                        Island::PhoneMirror => "phone mirror scrcpy android screen",
                        Island::KeepAwake => "keep awake plug amphetamine sleep timer",
                        Island::Shelf => "file shelf boringnotch tray drag drop",
                        Island::Fans => "temperature cpu gpu fan speed curve heat cooling rpm",
                        Island::Vpn => "vpn proton nord mullvad tailscale warp wireguard country tunnel",
                    };
                    (island_icon(i), island_name(i), kw, on, Act::Set(Rc::new(on_bar(at, move |f| if on { f.order.retain(|x| *x != i) } else { f.order.push(i) }))))
                })
                .collect();
            l.grid_toggles(island_items);
            if !face.free {
                l.note(tr("Drag islands along the bar to arrange them."));
            }
            if own && face.order.contains(&Island::Apps) {
                l.group(tr("Apps"), |l| {
                    l.tags("apps pill width auto fit dynamic expand resize edge").toggle(
                        tr("Auto-fit apps pill"),
                        tr("Expands with your open apps and stops cleanly at nearby pills"),
                        face.apps_auto_fit,
                        on_bar(at, |f| {
                            f.apps_auto_fit ^= true;
                            if f.apps_auto_fit {
                                f.apps_width = 0.0;
                            }
                        }),
                    );
                });
            }
            l.group(tr("Pill"), |l| {
                l.tags("pill size height scale dynamic island resize").slider_pct(tr("Pill size"), "", (face.pill_size - 0.8) / 0.55, (face.pill_size * 100.0).round() as i32, Slide::PillSize);
                if face.pill_width > 0.0 {
                    l.tags("pill width reset auto resize drag edge").button(
                        tr("Pill width"),
                        &format!("{:.0} px", face.pill_width),
                        tr("Reset width"),
                        Act::Set(Rc::new(on_bar(at, |f| f.pill_width = 0.0))),
                    );
                }
                l.heading(tr("Main Pill tabs"));
                use smooth_core::config::HomeTabId;
                let optional_tabs = [
                    (HomeTabId::Shelf, island_icon(Island::Shelf), tr("Shelf"), "shelf files drag drop boringnotch"),
                    (HomeTabId::Camera, island_icon(Island::Camera), tr("Camera"), "camera webcam mirror preview"),
                    (HomeTabId::SmooveDrop, island_icon(Island::SmooveDrop), "SmooveDrop", "smoovedrop localsend lan share"),
                    (HomeTabId::Phone, island_icon(Island::PhoneMirror), tr("Phone"), "phone mirror scrcpy android"),
                ];
                let tab_toggles: Vec<_> = optional_tabs
                    .iter()
                    .map(|&(id, icon, label, kw)| {
                        let on = cfg.home.tabs.contains(&id);
                        (
                            icon,
                            label,
                            kw,
                            on,
                            Act::Set(Rc::new(move |c| {
                                if on {
                                    c.home.tabs.retain(|x| *x != id);
                                } else if !c.home.tabs.contains(&id) {
                                    c.home.tabs.push(id);
                                }
                            })),
                        )
                    })
                    .collect();
                l.grid_toggles(tab_toggles);
            });
            l.group(tr("Inside the pill"), |l| {
                l.tags("search field ask ai find home pill")
                    .toggle(tr("Search field"), tr("Search or ask an AI right in the pill; you can also just type"), cfg.home.search, |c| c.home.search ^= true);
                l.note(tr("What you see when you open it, from top to bottom. The arrows change the order."));
                for i in 0..cfg.home.blocks.len() {
                    block(l, i);
                }
            });
            if cfg.home.lists {
                l.heading(tr("Tabs in the lists"));
                let mut tabs = vec![(g::TODO, tr("To do"), "todo tasks checklist reminders", cfg.home.todo, Act::Set(Rc::new(|c| c.home.todo ^= true)))];
                if !cfg.home.clips {
                    tabs.insert(0, (g::STASH, tr("Clipboard"), "stash clipboard copied history paste", cfg.home.stash, Act::Set(Rc::new(|c| c.home.stash ^= true))));
                }
                if cfg.alerts.center == NotesPlace::Home {
                    tabs.push((g::BELL, tr("Notifications"), "notifications alerts inbox home", cfg.home.notifications, Act::Set(Rc::new(|c| c.home.notifications ^= true))));
                }
                l.grid_toggles(tabs);
            }
            l.group(tr("Focus"), |l| {
                l.tags("focus timer pomodoro duration minutes length").pick(
                    tr("Length"),
                    "",
                    picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90),
                );
            });
            l.group(tr("Media sources"), |l| {
                l.note(tr("Choose which browsers and players can appear in the pill"));
                for id in &st.media_sources {
                    let blocked = smooth_core::anticheat::media_blocked(id, &cfg.home.media_disabled);
                    let key = id.clone();
                    l.tags("media source music player browser spotify chrome edge pill").switch(
                        &st.media_name(id),
                        if blocked { tr("Ignored in the pill") } else { tr("Shown in the pill") },
                        !blocked,
                        Act::Set(Rc::new(move |c| {
                            if blocked {
                                c.home.media_disabled.retain(|e| !smooth_core::anticheat::media_blocked(&key, std::slice::from_ref(e)));
                            } else if !c.home.media_disabled.iter().any(|e| e.eq_ignore_ascii_case(&key)) {
                                c.home.media_disabled.push(key.clone());
                            }
                        })),
                    );
                }
                for entry in &cfg.home.media_disabled {
                    let shown_above = st.media_sources.iter().any(|s| smooth_core::anticheat::media_blocked(s, std::slice::from_ref(entry)));
                    if !shown_above {
                        let k = entry.clone();
                        let base = entry.rsplit(['\\', '/']).next().unwrap_or(entry);
                        let title = st.media_name(entry);
                        let sub = if title.eq_ignore_ascii_case(base) { tr("Ignored in the pill").to_string() } else { format!("{} · {base}", tr("Ignored in the pill")) };
                        l.tags("ignored blocked disabled media music browser").button(
                            &title,
                            &sub,
                            tr("Enable"),
                            Act::Set(Rc::new(move |c| c.home.media_disabled.retain(|x| !x.eq_ignore_ascii_case(&k)))),
                        );
                    }
                }
                let browse_w = if matches!(l.mode, Mode::Collect { .. }) { 0.0 } else { l.ui.p.measure(tr("Browse…"), 13.0, 600) + 46.0 };
                let field_w = ((l.a.w - 2.0 * ROW_PAD) * 0.28).max(150.0).min(l.a.w - 2.0 * ROW_PAD - browse_w - 8.0);
                l.tags("ignore block disable media app exe path selector browse music browser");
                if let Some(q) = l.row(tr("Ignore an app"), tr("App name or executable, e.g. chrome.exe"), field_w + browse_w + 8.0) {
                    let browse_r = rect(q.right() - browse_w, q.cy() - 16.0, browse_w, 32.0);
                    l.ui.button(browse_r, Some(g::FOLDER), tr("Browse…"), Kind::Normal, Act::ChooseMediaBlock);
                    let field_r = rect(browse_r.x - 8.0 - field_w, q.cy() - 16.0, field_w, 32.0);
                    l.ui.field(field_r, Field::MediaBlock, "chrome.exe", None, 13.0);
                    if let Some(s) = l.ui.out.spots.last_mut() {
                        s.detail = tr("Ignore an app").into();
                    }
                }
            });
            l.group(tr("Focus, Goals & Modes"), |l| {
                use smooth_core::productivity::DayMode;
                l.tags("focus mode hide pills distraction pomodoro timer").toggle(
                    tr("Hide non-task pills in Focus Mode"),
                    tr("Keeps only the Pill, Apps, and Status visible while Focus is running"),
                    cfg.home.focus_hide_pills,
                    |c| c.home.focus_hide_pills ^= true,
                );
                l.tags("pomodoro timer focus break 25 5 cycle").toggle(
                    tr("Built-in Pomodoro (25/5 cycles)"),
                    tr("Automatically alternates Focus sessions with 5 min breaks (15 min after 4 cycles)"),
                    cfg.home.pomodoro,
                    |c| c.home.pomodoro ^= true,
                );
                l.tags("deadlines countdown timer goals")
                    .toggle(tr("Countdown timer to deadlines"), tr("Show upcoming deadline countdowns in Home and Calendar"), cfg.home.show_deadlines, |c| c.home.show_deadlines ^= true);
                l.tags("work personal mode schedule time of day app grouping").toggle(
                    tr("Work vs Personal mode"),
                    tr("Automatically switch pinned app groups by time of day (Mon–Fri 09:00–17:00)"),
                    cfg.home.modes.enabled,
                    |c| c.home.modes.enabled ^= true,
                );
                if cfg.home.modes.enabled {
                    let cur_mode = cfg.home.modes.override_mode;
                    l.tags("work personal auto mode override").pick(
                        tr("Current mode"),
                        tr("Auto follows the clock, or pick Work / Personal manually"),
                        &[
                            (tr("Auto"), cur_mode == DayMode::Auto, Rc::new(|c: &mut Config| c.home.modes.override_mode = DayMode::Auto)),
                            (tr("Work"), cur_mode == DayMode::Work, Rc::new(|c: &mut Config| c.home.modes.override_mode = DayMode::Work)),
                            (tr("Personal"), cur_mode == DayMode::Personal, Rc::new(|c: &mut Config| c.home.modes.override_mode = DayMode::Personal)),
                        ],
                    );
                }
            });
            l.group(tr("Layout backup"), |l| {
                l.tags("export import layout config backup share bar theme folders workspaces").button(tr("Export layout…"), "", tr("Export layout…"), Act::ExportLayout);
                l.tags("import export layout config backup share bar theme folders workspaces").button(tr("Import layout…"), "", tr("Import layout…"), Act::ImportLayout);
            });
        }
        Page::Apps => {
            l.group(tr("Place"), |l| {
                let (dock, inside) = (cfg.bar.face.order.contains(&Island::Apps), cfg.home.apps);
                let to = |dock: bool, inside: bool| -> Change {
                    Rc::new(move |c: &mut Config| {
                        c.home.apps = inside;
                        if inside && !c.bar.face.order.contains(&Island::Pill) {
                            c.bar.face.order.push(Island::Pill);
                        }
                        if !dock {
                            c.bar.face.order.retain(|i| *i != Island::Apps);
                        } else if !c.bar.face.order.contains(&Island::Apps) {
                            c.bar.face.order.push(Island::Apps);
                        }
                    })
                };
                l.tags("apps dock launcher inside pill bar place where").pick(
                    tr("Your apps are"),
                    tr("Inside the pill they show when you open it"),
                    &[(tr("On the bar"), dock && !inside, to(true, false)), (tr("In the pill"), !dock, to(false, true)), (tr("Both"), dock && inside, to(true, true))],
                );
                if !cfg.bar.screens.is_empty() {
                    l.note(tr("A screen with its own bar has its own choice, under Bar and pill."));
                }
                if dock {
                    l.tags("apps pill width auto fit dynamic expand resize edge").toggle(
                        tr("Auto-fit apps pill"),
                        tr("Expands with your open apps and stops cleanly at nearby pills"),
                        cfg.bar.face.apps_auto_fit,
                        |c| {
                            c.bar.face.apps_auto_fit ^= true;
                            if c.bar.face.apps_auto_fit {
                                c.bar.face.apps_width = 0.0;
                            }
                        },
                    );
                }
                if dock && cfg.bar.face.apps_width > 0.0 {
                    l.tags("apps pill width reset resize edge").button(
                        tr("Width of the app pill"),
                        &format!("{:.0} px", cfg.bar.face.apps_width),
                        tr("Fit to the apps"),
                        Act::Set(Rc::new(|c| {
                            c.bar.face.apps_width = 0.0;
                            c.bar.face.apps_auto_fit = true;
                        })),
                    );
                }
            });
            l.group(tr("What they show"), |l| {
                l.tags("launcher only pinned hide open running opened apps windows dots").toggle(
                    tr("Only a launcher"),
                    tr("Just the apps you chose; open ones do not appear by themselves"),
                    cfg.bar.launcher,
                    |c| c.bar.launcher ^= true,
                );
                if st.monitor_count > 1 && cfg.bar.all_screens {
                    l.tags("monitors screens multi per screen everywhere own main").pick(
                        tr("With several screens"),
                        tr("Pinned apps stay everywhere"),
                        picks!(cfg.bar.apps_on, bar.apps_on;
                            tr("Everywhere") => AppsOn::Everywhere,
                            tr("Own screen") => AppsOn::Own,
                            tr("Main + own") => AppsOn::MainAndOwn
                        ),
                    );
                }
                l.tags("choose pin apps bar dock launcher favourites").button(tr("Apps on the bar"), tr("Drag them there to arrange them"), tr("Choose apps"), Act::Open(What::BarApps));
            });
            l.group(tr("Custom folders"), |l| {
                let n = st.folders.len();
                let sub = if n == 0 { tr("Group apps, shortcuts, and links into bar menus").to_string() } else { plural(n as u64, "folder", "folders", ["dossier", "dossiers"]) };
                l.tags("custom folders app folder menu bar shortcuts droptop manage").button(tr("App folders"), &sub, tr("Manage folders…"), Act::Open(What::Folders));
            });
            l.group(tr("Icons on the bar"), |l| {
                l.tags("magnify zoom dock hover grow float macos").toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
                if cfg.bar.magnify {
                    l.tags("magnify zoom focused wide curve float").pick(
                        tr("Magnification style"),
                        "",
                        picks!(cfg.bar.magnify_style, bar.magnify_style; tr("Focused") => MagnifyStyle::Focused, tr("Wide") => MagnifyStyle::Wide),
                    );
                }
                l.tags("hover background gray grey glow highlight box").toggle(tr("Highlight icons on hover"), "", cfg.bar.icon_hover, |c| c.bar.icon_hover ^= true);
                l.tags("progress download badge number unread overlay copy").toggle(
                    tr("Progress and badges"),
                    tr("How far a download is, and the small sign for new messages, on the icon of the app"),
                    cfg.bar.marks,
                    |c| c.bar.marks ^= true,
                );
                l.tags("tooltip names labels hover pointing").toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
                l.tags("volume mixer scroll wheel hover app sound audio vertical").toggle(
                    tr("Scroll apps to adjust volume"),
                    tr("Scroll over a running app icon on the bar to mix its volume"),
                    cfg.bar.app_scroll_volume,
                    |c| c.bar.app_scroll_volume ^= true,
                );
                l.tags("recent files jump list tasks right click menu history").toggle(
                    tr("Recent files in the menu of an app"),
                    tr("Also follows Windows' setting for recent items"),
                    cfg.bar.app_recent,
                    |c| c.bar.app_recent ^= true,
                );
            });
            if !cfg.bar.hidden_apps.is_empty() {
                l.group(tr("Hidden apps"), |l| {
                    for id in &cfg.bar.hidden_apps {
                        let k = id.clone();
                        l.tags("hidden app unhide show bar").button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
                    }
                });
            }
        }
        Page::Windows => {
            l.group(tr("StageFlow"), |l| {
                l.tags("stageflow stage manager focus group left strip macos control center").toggle(
                    tr("StageFlow"),
                    tr("Keeps one app or group in focus while recent apps sit tilted along the edge"),
                    cfg.bar.stage.enabled,
                    |c| c.bar.stage.enabled ^= true,
                );
                l.tags("stageflow stage manager tutorial guide help how to learn").button(
                    tr("How StageFlow works"),
                    tr("Step-by-step illustrated guide to stages, grouping and shortcuts"),
                    tr("Open tutorial"),
                    Act::TourGo(Round::StageFlow),
                );
                l.tags("stageflow stage manager shortcut ctrl+alt+s hotkey").keys(
                    Action::Stage,
                    tr("Turns StageFlow on or off without touching Win + Tab"),
                    Some((cfg.bar.stage.shortcut, |c| c.bar.stage.shortcut ^= true)),
                );
                if cfg.bar.stage.enabled {
                    l.tags("stageflow stage manager strip auto hide edge always").pick(
                        tr("Recent strip"),
                        tr("Hides automatically when a window reaches the edge"),
                        picks!(cfg.bar.stage.hide, bar.stage.hide;
                            tr("Auto-hide") => StageHide::Auto,
                            tr("Always") => StageHide::Always,
                            tr("Edge only") => StageHide::EdgeOnly
                        ),
                    );
                    if cfg.bar.face.edge.vertical() {
                        l.note(tr("Strip side is placed automatically on the opposite side of your bar."));
                    } else {
                        l.tags("stageflow stage manager side left right").pick(
                            tr("Strip side"),
                            "",
                            picks!(cfg.bar.stage.side, bar.stage.side;
                                tr("Left") => StageSide::Left,
                                tr("Right") => StageSide::Right
                            ),
                        );
                    }
                    if st.monitors.len() > 1 {
                        draw_stageflow_monitor_map(l);
                    }
                    l.tags("stageflow stage manager windows grouping all at once one at a time").pick(
                        tr("Windows of an app"),
                        "",
                        picks!(cfg.bar.stage.grouping, bar.stage.grouping;
                            tr("All at once") => StageGrouping::ByApp,
                            tr("One at a time") => StageGrouping::SingleWindow
                        ),
                    );
                    l.tags("stageflow stage manager fit maximized fullscreen center resize window size").toggle(
                        tr("Frame windows for StageFlow"),
                        tr("Fits resizable windows neatly beside the strip on first use (restored when turned off)"),
                        cfg.bar.stage.fit_maximized,
                        |c| c.bar.stage.fit_maximized ^= true,
                    );
                    if cfg.bar.stage.fit_maximized {
                        l.tags("stageflow stage manager remember reset window sizes small floating").pick(
                            tr("Window sizes when turning on"),
                            tr("Reset resizable windows each time you switch back from normal use, or keep the sizes you set"),
                            picks!(cfg.bar.stage.remember_sizes, bar.stage.remember_sizes;
                                tr("Reset to neat size") => false,
                                tr("Remember my sizes") => true
                            ),
                        );
                    }
                    l.tags("stageflow stage manager nudge space clear strip").toggle(
                        tr("Keep space for the side strip"),
                        tr("Gently nudges floating windows clear of the 3D strip when they fit beside it"),
                        cfg.bar.stage.nudge_clear,
                        |c| c.bar.stage.nudge_clear ^= true,
                    );
                    l.tags("stageflow stage manager desktop click wallpaper reveal").toggle(
                        tr("Click desktop to hide stage"),
                        tr("Clicking empty wallpaper tucks the current stage sideways until you click again"),
                        cfg.bar.stage.desktop_click,
                        |c| c.bar.stage.desktop_click ^= true,
                    );
                    l.tags("stageflow stage manager live moving animated previews video gpu").toggle(
                        tr("Live moving previews"),
                        tr("Animate parked windows in real time"),
                        cfg.bar.stage.live_previews,
                        |c| c.bar.stage.live_previews ^= true,
                    );
                    for app_id in &cfg.bar.stage.excluded {
                        let k = app_id.clone();
                        l.tags("stageflow stage manager excluded floating app").button(
                            &st.app_name(app_id),
                            tr("Always stays visible across stages"),
                            tr("Remove"),
                            Act::Set(Rc::new(move |c| c.bar.stage.excluded.retain(|x| !x.eq_ignore_ascii_case(&k)))),
                        );
                    }
                } else {
                    l.note(tr("Turn on StageFlow to customise its strip, grouping and desktop click."));
                }
            });
            l.group(tr("Alt + Tab switcher"), |l| {
                l.tags("alt tab window switcher preview hotkey").toggle("Alt + Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
                if cfg.general.alt_tab {
                    l.tags("alt tab switcher style icons only macos cmd tab live previews").pick(
                        tr("Switcher style"),
                        tr("Compact macOS-style icon row or full live window previews"),
                        picks!(cfg.general.switcher_style, general.switcher_style;
                            tr("Live previews") => SwitcherStyle::Previews,
                            tr("Icons only") => SwitcherStyle::Icons
                        ),
                    );
                }
            });
            l.group(tr("Snap and previews"), |l| {
                l.tags("window zones fancyzones shift drag snap layout halves thirds quarters").toggle(
                    tr("Window zones"),
                    tr("Hold Shift while dragging a window to snap it into glass zones"),
                    cfg.bar.zones,
                    |c| c.bar.zones ^= true,
                );
                if cfg.bar.zones {
                    l.tags("window zones layout halves thirds quarters priority focus upright").pick(
                        tr("Zone layout"),
                        tr("Adapts automatically on upright screens"),
                        picks!(cfg.bar.zones_layout, bar.zones_layout;
                            tr("Halves") => ZoneLayout::Halves,
                            tr("Thirds") => ZoneLayout::Thirds,
                            tr("Quarters") => ZoneLayout::Quarters,
                            tr("Priority") => ZoneLayout::Priority,
                            tr("Focus") => ZoneLayout::Focus
                        ),
                    );
                }
                l.tags("window pairs snap group side by side tile switcher")
                    .toggle(tr("Window pairs"), tr("Two windows side by side show up as one tile"), cfg.bar.window_pairs, |c| c.bar.window_pairs ^= true);
                l.tags("peek preview hover window show place").toggle(tr("Peek at windows"), tr("Rest on a preview to see that window in its place"), cfg.bar.peek, |c| c.bar.peek ^= true);
            });
            l.group(tr("Workspaces"), |l| {
                l.tags("workspaces minimize hide other windows switch clean").toggle(
                    tr("Minimise other windows when switching"),
                    tr("Keep your screen clean when opening a saved workspace"),
                    cfg.bar.space_hide_others,
                    |c| c.bar.space_hide_others ^= true,
                );
                l.tags("workspaces close quit other apps switch tray").toggle(
                    tr("Close other apps when switching"),
                    tr("Apps that are not in the workspace are asked to close. Those in the tray stay, and an app can still ask you to save."),
                    cfg.bar.space_close_others,
                    |c| c.bar.space_close_others ^= true,
                );
            });
        }
        Page::Games => {
            l.group(tr("While you play"), |l| {
                l.tags("games gaming anticheat anti-cheat vanguard riot valorant fullscreen fps hooks").toggle(
                    tr("Step aside for games"),
                    tr("No overlays, no shortcuts and no process polling while a game is in front"),
                    cfg.games.step_aside,
                    |c| c.games.step_aside ^= true,
                );
                if cfg.games.step_aside && cfg.general.win_key {
                    l.tags("windows win key start menu bar taskbar fullscreen borderless game overlay hook anticheat").toggle(
                        tr("Windows key opens Start in games"),
                        tr("The bar comes with it. For this, Smoove listens for that key while you play"),
                        cfg.games.start_key,
                        |c| c.games.start_key ^= true,
                    );
                }
                if cfg.games.step_aside && cfg.general.alt_tab {
                    l.tags("alt tab window switcher fullscreen borderless game overlay hook anticheat").toggle(
                        tr("Alt+Tab opens the window switcher in games"),
                        tr("Replaces Windows' Alt+Tab while you play. For this, Smoove listens for that key"),
                        cfg.games.alt_tab,
                        |c| c.games.alt_tab ^= true,
                    );
                }
                l.tags("fn win lock gaming keyboard shortcut ctrl alt win disable windows key").toggle(
                    tr("Windows key lock shortcut"),
                    tr("Press Ctrl + Alt + Win to lock or unlock the Windows key (like Fn + Win)"),
                    cfg.games.win_lock_key,
                    |c| c.games.win_lock_key ^= true,
                );
                l.tags("auto win lock gaming disable windows key fullscreen games").toggle(
                    tr("Auto-lock Windows key in games"),
                    tr("Blocks accidental Windows key presses while a game is focused"),
                    cfg.games.auto_win_lock,
                    |c| c.games.auto_win_lock ^= true,
                );
            });
        }
        Page::Search => {
            l.group(tr("Start"), |l| {
                l.tags("floating pill spotlight launcher start menu center middle style").pick(
                    tr("Style"),
                    "",
                    picks!(cfg.search.style, search.style; tr("Floating pill") => StartStyle::Pill, tr("Full Start menu") => StartStyle::Panel),
                );
                if cfg.search.style == StartStyle::Pill {
                    l.tags("floating pill open big small large size compact expanded").pick(
                        tr("Opens"),
                        tr("Small is only the field; big shows your pins, files and questions too"),
                        picks!(cfg.search.big, search.big; tr("Small") => false, tr("Big") => true),
                    );
                    l.tags("recent files documents history start").toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
                }
                if cfg.search.style == StartStyle::Panel {
                    if cfg.bar.face.order.contains(&Island::Pill) && cfg.bar.face.order.contains(&Island::Apps) {
                        l.tags("start menu opens from apps pill where position windows").pick(
                            tr("Opens from"),
                            tr("Above your apps like in Windows, or out of the pill"),
                            picks!(cfg.search.from, search.from; tr("The apps") => StartFrom::Apps, tr("The pill") => StartFrom::Pill),
                        );
                    }
                    l.tags("recent files documents history start").toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
                    l.tags("all apps list pinned start menu")
                        .toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
                }
            });
            l.group(tr("Search"), |l| {
                l.tags("web engine google duckduckgo bing brave internet browser").pick(
                    tr("Search the web with"),
                    "",
                    picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
                );
                let usual = st.answers_usually();
                let usual = usual.as_ref().map_or(tr("Nobody chosen yet"), |w| w.name());
                l.tags("ai ask codex chatgpt openai claude anthropic gemini google ollama question answer chat /ai shift enter").button(
                    tr("Ask an AI"),
                    &tr("{} in the search. Who answers: {}").replacen("{}", st.search_keys().0, 1).replacen("{}", usual, 1),
                    tr("Set up"),
                    Act::Open(What::Settings(Page::Ai)),
                );
                what_enter_does(l);
                l.tags("files index windows search documents folders").toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            });
            l.group(tr("Tips"), |l| {
                l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
            });
        }
        Page::Alerts => {
            l.group(tr("Delivery and position"), |l| {
                l.tags("dnd quiet silence mute notifications focus").toggle(
                    tr("Do not disturb"),
                    if cfg.alerts.center == NotesPlace::Pill { tr("New ones wait quietly in the notification centre") } else { tr("New ones wait quietly in the home panel") },
                    cfg.alerts.do_not_disturb,
                    |c| c.alerts.do_not_disturb ^= true,
                );
                l.tags("meeting call discord zoom teams auto dnd quiet mic camera").toggle(
                    tr("Meeting & call auto-quiet"),
                    tr("Pause banners automatically while Discord, Zoom, Teams, or Meet use your mic or camera"),
                    cfg.alerts.meeting_auto_dnd,
                    |c| c.alerts.meeting_auto_dnd ^= true,
                );
                {
                    use smooth_core::config::AlertMonitor;
                    l.tags("banner monitor screen primary cursor display").pick(
                        tr("Banner screen"),
                        tr("Choose which monitor displays notification banners"),
                        &[
                            (tr("Primary"), cfg.alerts.monitor == AlertMonitor::Primary, Rc::new(|c: &mut Config| c.alerts.monitor = AlertMonitor::Primary)),
                            (tr("Where cursor is"), cfg.alerts.monitor == AlertMonitor::Cursor, Rc::new(|c: &mut Config| c.alerts.monitor = AlertMonitor::Cursor)),
                        ],
                    );
                    if cfg.alerts.monitor == AlertMonitor::Primary && st.monitor_count > 1 {
                        l.tags("banner monitor screen primary lock never move secondary").toggle(
                            tr("Never move banners to another screen"),
                            tr("Holds notifications in the centre during fullscreen games instead of showing them on another monitor"),
                            cfg.alerts.stay_on_primary,
                            |c| c.alerts.stay_on_primary ^= true,
                        );
                    }
                }
                {
                    use smooth_core::notes::NoteCategory;
                    let toggle_cat = |c: &mut Config, cat: NoteCategory| {
                        if c.alerts.muted_categories.contains(&cat) {
                            c.alerts.muted_categories.retain(|x| *x != cat);
                        } else {
                            c.alerts.muted_categories.push(cat);
                        }
                    };
                    let _ = toggle_cat;
                    l.tags("mute category work notifications").toggle(tr("Mute Work notifications"), "", cfg.alerts.muted_categories.contains(&NoteCategory::Work), |c| {
                        if c.alerts.muted_categories.contains(&NoteCategory::Work) {
                            c.alerts.muted_categories.retain(|x| *x != NoteCategory::Work);
                        } else {
                            c.alerts.muted_categories.push(NoteCategory::Work);
                        }
                    });
                    l.tags("mute category social notifications").toggle(tr("Mute Social notifications"), "", cfg.alerts.muted_categories.contains(&NoteCategory::Social), |c| {
                        if c.alerts.muted_categories.contains(&NoteCategory::Social) {
                            c.alerts.muted_categories.retain(|x| *x != NoteCategory::Social);
                        } else {
                            c.alerts.muted_categories.push(NoteCategory::Social);
                        }
                    });
                    l.tags("mute category system notifications").toggle(tr("Mute System notifications"), "", cfg.alerts.muted_categories.contains(&NoteCategory::System), |c| {
                        if c.alerts.muted_categories.contains(&NoteCategory::System) {
                            c.alerts.muted_categories.retain(|x| *x != NoteCategory::System);
                        } else {
                            c.alerts.muted_categories.push(NoteCategory::System);
                        }
                    });
                }
                l.tags("banner toast popup position top right bottom middle center above macos pill corner off").pick(
                    tr("Show banners"),
                    "",
                    &[
                        (
                            tr("Banner"),
                            cfg.alerts.place.is_banner(),
                            Rc::new(|c: &mut Config| {
                                if !c.alerts.place.is_banner() {
                                    c.alerts.place = AlertPlace::TopRight;
                                }
                            }),
                        ),
                        (tr("In the pill"), cfg.alerts.place == AlertPlace::Pill, Rc::new(|c: &mut Config| c.alerts.place = AlertPlace::Pill)),
                        (tr("Off"), cfg.alerts.place == AlertPlace::Off, Rc::new(|c: &mut Config| c.alerts.place = AlertPlace::Off)),
                    ],
                );
                if cfg.alerts.place.is_banner() {
                    l.tags("banner position corner top bottom right middle center above").pick(
                        tr("Banner position"),
                        "",
                        &[
                            (tr("Top right"), cfg.alerts.place == AlertPlace::TopRight, Rc::new(|c: &mut Config| c.alerts.place = AlertPlace::TopRight)),
                            (tr("Top middle"), cfg.alerts.place == AlertPlace::TopCenter, Rc::new(|c: &mut Config| c.alerts.place = AlertPlace::TopCenter)),
                            (tr("Bottom right"), cfg.alerts.place == AlertPlace::BottomRight, Rc::new(|c: &mut Config| c.alerts.place = AlertPlace::BottomRight)),
                            (tr("Bottom middle"), cfg.alerts.place == AlertPlace::BottomCenter, Rc::new(|c: &mut Config| c.alerts.place = AlertPlace::BottomCenter)),
                        ],
                    );
                    l.tags("swipe drag gesture dismiss close banner right")
                        .toggle(tr("Swipe right to dismiss"), tr("Hold and drag a banner right to clear it"), cfg.alerts.swipe, |c| c.alerts.swipe ^= true);
                }
                l.tags("notification centre center separate own pill home panel").pick(
                    tr("Notification centre"),
                    "",
                    picks!(cfg.alerts.center, alerts.center; tr("Own pill") => NotesPlace::Pill, tr("In home panel") => NotesPlace::Home),
                );
                l.tags("notification sort group filter order app time chronological").pick(
                    tr("Order notifications"),
                    "",
                    picks!(cfg.alerts.sort, alerts.sort; tr("By app") => NotesSort::ByApp, tr("By time") => NotesSort::ByTime),
                );
                l.tags("duration timeout seconds stay banner length").pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; "4 s" => 4, "6 s" => 6, "10 s" => 10, "20 s" => 20));
            });
            l.group(tr("Sounds"), |l| {
                use smooth_core::sounds::{SoundEvent, SoundSet};
                let now = &cfg.sounds;
                l.tags("sound set system notification custom audio chime tone ringtone alert windows").several(
                    tr("Sound set"),
                    tr("What Windows plays for notifications, calls, errors and devices. Click one to hear it"),
                    SoundSet::ALL.iter().map(|&s| (sound_set_name(s).to_string(), now.set == s, Act::SoundSet(s))).collect(),
                );
                let own = now.own.len();
                let sub = if own == 0 { tr("Another one, one of your files, or none at all").to_string() } else { tr("Changed: {}").replace("{}", &own.to_string()) };
                l.tags("sound single each event own file mp3 wav silent mute").unfold(tr("Single sounds"), &sub, st.sound_rows, Act::SoundRows);
                if st.sound_rows || !l.is_normal() {
                    for e in SoundEvent::ALL {
                        l.sound(e);
                    }
                    if own > 0 {
                        l.tags("sound back reset set").button(tr("Back to the set"), tr("All of them as the set has them"), tr("Reset"), Act::Set(Rc::new(|c| c.sounds.own.clear())));
                    }
                }
                l.tags("sound quiet dnd do not disturb meeting focus silence").toggle(
                    tr("Quiet with Do not disturb"),
                    tr("Meetings and focus time count too. Alarms and calls are still heard"),
                    now.quiet,
                    |c| c.sounds.quiet ^= true,
                );
                l.note(tr("Apps that bring their own sound keep it, as Discord and WhatsApp do."));
            });
            l.group(tr("Smart helpers"), |l| {
                l.tags("otp 2fa verification login code sms copy clipboard")
                    .toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
                l.tags("screenshot snip capture drag pill image")
                    .toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
                l.tags("game bar xbox clip record capture video win alt g").toggle(
                    tr("Game clips"),
                    tr("Smoove tells you when the Game Bar has saved one, with Win + Alt + G for example"),
                    cfg.alerts.clips,
                    |c| c.alerts.clips ^= true,
                );
            });
            l.group(tr("Windows and muted apps"), |l| {
                for id in &cfg.alerts.muted {
                    let k = id.clone();
                    l.tags("muted silenced notification app unmute").button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
                }
                if st.notes_denied {
                    l.tags("windows permission allow notifications access").button(
                        tr("Windows is not sharing notifications"),
                        tr("Allow access in Windows settings"),
                        tr("Open settings"),
                        Act::Url("ms-settings:privacy-notifications".into()),
                    );
                }
                l.tags("windows native banners duplicate notifications").button(
                    tr("Windows notifications"),
                    if cfg.alerts.place != AlertPlace::Off { tr("Windows popups are hidden while Smoove shows banners") } else { tr("Open Windows notification settings") },
                    tr("Open settings"),
                    Act::Url("ms-settings:notifications".into()),
                );
            });
        }
        Page::Keys => {
            l.group(tr("Keys of Windows"), |l| {
                l.tags("win key start menu shortcut hotkey")
                    .toggle(tr("Windows key"), tr("Smoove answers it, and the shortcuts below that need it"), cfg.general.win_key, |c| c.general.win_key ^= true);
                l.tags("volume media keys audio osd bubble pill")
                    .toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
                l.tags("caps lock num lock indicator pill keyboard key")
                    .toggle(tr("Caps Lock and Num Lock"), tr("Shows a brief word in the pill when pressed"), cfg.general.lock_keys, |c| c.general.lock_keys ^= true);
            });
            const KEYS: &str = "shortcut hotkey rebind record keybind keyboard change keys powertoys win+";
            l.group(tr("Start and panels"), |l| {
                let start = if cfg.general.start_key.is_plain_win() { tr("Click the keys to choose others") } else { tr("Windows key stays native Windows Start") };
                l.tags("start shortcut custom hotkey rebind record keybind powertoys command palette alt space ctrl space win").keys(Action::Start, start, None);
                l.tags(KEYS).keys(Action::Search, "", None);
                l.tags(KEYS).keys(Action::Quick, "", None);
                l.tags(KEYS).keys(Action::Tray, "", None);
                l.tags("win+v clipboard history paste stash shortcut").keys(
                    Action::Clips,
                    if cfg.feeds.clipboard { tr("With pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                    Some((cfg.general.clips_key, |c| c.general.clips_key ^= true)),
                );
                l.tags("clipboard emoji kaomoji ascii art symbols tabs win+v win+.")
                    .toggle(tr("Emoji, Kaomoji & Symbols in Clipboard"), "", cfg.general.clips_extras, |c| c.general.clips_extras ^= true);
                l.tags("win+. emoji picker symbols arrows skin tone shortcut hotkey").keys(
                    Action::Emoji,
                    tr("Emoji and symbol picker in English and French, inserts without using the clipboard"),
                    Some((cfg.general.emoji_key, |c| c.general.emoji_key ^= true)),
                );
                l.tags("win+r run command dialog admin shortcut hotkey").keys(
                    Action::Run,
                    tr("Run dialog with suggestions, history, and Ctrl + Shift + Enter as administrator"),
                    Some((cfg.general.run_key, |c| c.general.run_key ^= true)),
                );
                l.tags("win+x power user menu system tools shortcut hotkey").keys(
                    Action::WinX,
                    tr("Power-user menu with Windows tools and shutdown options"),
                    Some((cfg.general.win_x_key, |c| c.general.win_x_key ^= true)),
                );
            });
            l.group(tr("Apps on the bar"), |l| {
                l.tags(KEYS).keys(Action::App, tr("With the number of its place on the bar"), None);
                l.tags(KEYS).keys(Action::AppNew, "", None);
                l.tags(KEYS).keys(Action::AppLast, "", None);
                l.tags(KEYS).keys(Action::AppMenu, "", None);
                l.tags(KEYS).keys(Action::AppAdmin, "", None);
                l.tags(KEYS).keys(Action::Tasks, tr("With Shift backwards"), None);
            });
            l.group(tr("Windows and bar"), |l| {
                l.tags(KEYS).keys(Action::SwitchStay, tr("Like Alt + Tab, without holding the keys"), None);
                l.tags("stageflow stage manager shortcut ctrl+alt+s hotkey").keys(
                    Action::Stage,
                    tr("Turns StageFlow on or off without touching Win + Tab"),
                    Some((cfg.bar.stage.shortcut, |c| c.bar.stage.shortcut ^= true)),
                );
                l.tags("ctrl alt b floating fold hide show bar shortcut hotkey").keys(
                    Action::Fold,
                    if st.any_floating() { tr("Hides the floating bar and brings it back") } else { tr("Only while the bar is floating, under Bar → Hiding") },
                    Some((cfg.general.fold_key, |c| c.general.fold_key ^= true)),
                );
            });
            if Action::ALL.iter().any(|a| shortcuts::is_changed(cfg, *a)) {
                l.group("", |l| {
                    l.tags("reset default shortcuts hotkey keys").button(tr("Usual keys for all shortcuts"), tr("The switches stay as they are"), tr("Reset"), Act::Set(Rc::new(shortcuts::reset)));
                });
            }
            l.group(tr("Touchpad gestures"), gestures);
            l.group(tr("Files and desktop"), |l| {
                l.tags("smoove preview space spacebar quicklook file viewer image pdf markdown zip").toggle(
                    tr("Smoove Preview (Space)"),
                    tr("Hold Space to peek at a file in Explorer or Desktop, tap to keep open"),
                    cfg.general.preview_key,
                    |c| c.general.preview_key ^= true,
                );
                if st.quicklook.present() {
                    l.tags("quicklook conflict preview spacebar disable startup").button(
                        tr("QuickLook is installed"),
                        tr("Close QuickLook and disable its startup so both do not open at once"),
                        tr("Disable QuickLook"),
                        Act::DisableQuickLook,
                    );
                }
                l.tags("desktop right click menu view sort refresh new wallpaper windows").toggle(tr("Desktop right-click menu"), "", cfg.general.desktop_menu, |c| c.general.desktop_menu ^= true);
                if cfg.general.desktop_menu {
                    l.tags("desktop right click icons apps shortcuts").toggle(tr("Desktop app and file icons"), "", cfg.general.desktop_icons, |c| c.general.desktop_icons ^= true);
                }
                l.tags("explorer files ctrl right click menu zip recycle bin properties").toggle(
                    tr("File Explorer right-click menu"),
                    tr("Hold Shift + right-click for Windows menu"),
                    cfg.general.file_menu,
                    |c| c.general.file_menu ^= true,
                );
                if cfg.general.file_menu {
                    l.tags("explorer files normal right click ctrl")
                        .toggle(tr("Use normal right-click in File Explorer"), "", cfg.general.explorer_normal_click, |c| c.general.explorer_normal_click ^= true);
                }
                l.tags("title bar right click menu window snap always on top").toggle(tr("Window titlebar right-click menu"), "", cfg.general.titlebar_menu, |c| c.general.titlebar_menu ^= true);
            });
            l.group(tr("Always the same"), |l| {
                for (k, t) in fixed_shortcuts(st) {
                    l.tags("shortcut hotkey keybind keyboard").shortcut_row(k, t);
                }
                l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
            });
        }
        Page::Ai => {
            assistants(l);
            if !crate::voice_ctrl::voice_unlocked(st) {
                l.group(tr("Voice AI"), |l| {
                    l.tags("voice ai commands coming soon").badge_row(tr("Voice assistant"), "", tr("Coming soon"));
                });
            } else {
                voice_settings(l);
            }
            use crate::jobs::AuthState;
            use smooth_core::ask::Tool;
            l.group(tr("Usage limits"), |l| {
                let has_plan = |id: &str| st.accounts.iter().any(|p| p.id == id);
                let limit_sub = |tool: Tool, auth: AuthState, id: &str| {
                    if !st.ai.contains(&tool) && !has_plan(id) {
                        tr("Not installed")
                    } else if auth == AuthState::NeedLogin {
                        tr("Sign in above to read live limits")
                    } else {
                        ""
                    }
                };
                l.tags("claude code anthropic ai limits usage oauth").toggle("Claude", limit_sub(Tool::Claude, st.found.claude, "claude"), cfg.ai.claude, |c| c.ai.claude ^= true);
                if cfg.ai.claude && st.ai.contains(&Tool::Claude) && !st.claude_ready {
                    l.tags("claude code status line connect").button(tr("Status line"), "", tr("Connect status line"), Act::ClaudeSetup);
                }
                l.tags("antigravity gemini agy google ai limits quota")
                    .toggle("Antigravity", limit_sub(Tool::Gemini, st.found.antigravity, "antigravity"), cfg.ai.antigravity, |c| c.ai.antigravity ^= true);
                l.tags("codex openai chatgpt ai limits usage").toggle("Codex", limit_sub(Tool::Codex, st.found.codex, "codex"), cfg.ai.codex, |c| c.ai.codex ^= true);
                l.tags("refresh reload ai limits update").button(tr("Refresh limits"), "", tr("Refresh"), Act::LimitsRefresh);
                l.tags("ai warn alert notification limit reached reset")
                    .toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.tags("ai account bar panel hidden seat").pick(
                        &p.name,
                        &sub,
                        &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))),
                    );
                }
            });
            l.group(tr("Limits on the bar"), |l| {
                if !cfg.bar.face.order.contains(&Island::Ai) {
                    l.tags("ai island widget show bar").button(tr("AI limits pill is hidden"), tr("Enable it under Bar and pill"), tr("Open Bar settings"), Act::Open(What::Settings(Page::Bar)));
                }
                l.tags("ai detail rings numbers names bar").pick(
                    tr("How much to show"),
                    tr("A click always shows everything"),
                    picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
                );
                l.tags("ai count remaining left used percentage").pick(
                    tr("Numbers and rings show"),
                    "",
                    picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used),
                );
                l.tags("ai limit session week fullest window").pick(
                    tr("Which limit"),
                    "",
                    picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week),
                );
            });
            l.group(tr("Advanced"), |l| {
                for (i, s) in cfg.ai.sources.iter().enumerate() {
                    let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                    let sub = match st.found.own.get(i) {
                        Some(0) => tr("No limits in there").to_string(),
                        Some(n) => plural(*n as u64, "account with limits", "accounts with limits", ["compte avec limites", "comptes avec limites"]),
                        None => String::new(),
                    };
                    let gone = s.clone();
                    l.tags("custom ai source json url limits").button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
                }
                l.tags("custom json url file ai limits source").field(tr("Custom source"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
                l.tags("example json format ai limits copy").button(tr("Example file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            });
        }
        Page::Feeds => {
            l.group(tr("Weather"), |l| {
                match &cfg.weather.town {
                    Some(t) => l.tags("weather city town location forecast").button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                    None => {
                        l.tags("weather city town location open-meteo forecast").field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                        for t in st.towns.iter().take(6) {
                            l.tags("town city weather").button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                        }
                    }
                }
                l.tags("temperature celsius fahrenheit degrees units weather").pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
                l.tags("weather bar status pill hide show temperature clock").toggle(
                    tr("Show weather on the bar"),
                    tr("Weather still appears in the calendar panel when off"),
                    cfg.weather.show_on_bar,
                    |c| c.weather.show_on_bar ^= true,
                );
            });
            l.group(tr("Calendars"), |l| {
                for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                    l.tags("calendar ics url feed").button(
                        &short_url(u),
                        tr("Refreshes every half hour"),
                        tr("Remove"),
                        Act::Set(Rc::new(move |c| {
                            if i < c.feeds.calendars.len() {
                                c.feeds.calendars.remove(i);
                            }
                        })),
                    );
                }
                l.tags("calendar ics google outlook apple agenda sync").field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            });
        }
        Page::Privacy => {
            l.group(tr("Privacy text"), |l| {
                let when = match st.privacy {
                    (0, _) => tr("Not accepted yet").to_string(),
                    (_, at) => {
                        let d = smooth_core::date::Date::of(smooth_platform::util::to_local(at));
                        tr("Accepted on {}").replace("{}", &format!("{} {}", smooth_core::i18n::long_date(d), d.y))
                    }
                };
                l.tags("privacy policy gdpr data protection terms accept read").button(tr("What Smoove keeps and sends"), &when, tr("Read"), Act::Open(What::Privacy(true)));
            });
            l.group(tr("Local data"), |l| {
                l.tags("clipboard history copy paste stash passwords")
                    .toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
                l.tags("data folder local storage config files directory").button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
                l.note(tr(
                    "There is no account and no tracking. Notes, clipboard and screen time live in one folder on this PC and are never sent anywhere. Login codes are only saved if you pin them.",
                ));
            });
            l.group(tr("Suggestions"), |l| {
                l.tags("suggestions hints counting habits tracking").toggle(
                    tr("Suggest quicker ways"),
                    tr("Only numbers are counted, on this PC, and no names of apps, files or searches."),
                    cfg.general.suggest,
                    |c| c.general.suggest ^= true,
                );
            });
            l.group(tr("Delete what Smoove has saved"), |l| {
                for w in Wipe::EACH.into_iter().chain([Wipe::All]) {
                    if w == Wipe::Voice && !crate::voice_ctrl::voice_unlocked(st) {
                        continue;
                    }
                    let (title, sub) = match w {
                        Wipe::Lists => (tr("To-dos and events"), ""),
                        Wipe::Clipboard => (tr("Clipboard history"), tr("With what is pinned")),
                        Wipe::Notes => (tr("Notifications"), ""),
                        Wipe::Screen => (tr("Screen time"), ""),
                        Wipe::Talks => (tr("Questions and answers"), ""),
                        Wipe::Groups => (tr("Workspaces and app folders"), ""),
                        Wipe::Faults => (tr("Notes about faults"), ""),
                        Wipe::Habits => (tr("What was counted for suggestions"), ""),
                        Wipe::Voice => (tr("Local voice model"), tr("Downloaded speech engine and models")),
                        Wipe::All => (tr("All of this"), tr("Your settings stay. Each page can put its own back.")),
                    };
                    l.tags("delete clear erase forget remove data privacy history");
                    if st.wipe == Some(w) {
                        l.button(title, tr("They cannot come back"), tr("Delete for good"), Act::Wipe(w));
                    } else {
                        l.button(title, sub, tr("Delete…"), Act::WipeAsk(Some(w)));
                    }
                }
            });
            l.group(tr("Network use"), |l| {
                l.note(tr("New versions are checked unless you switch that off. The rest only if you switch it on: weather (Open-Meteo) and calendars at the addresses you add. Web searches open in your browser, and a question goes only to the AI you ask."));
            });
        }
        Page::Hints => {
            l.group(tr("Introduction"), |l| {
                let all = super::features::all(st);
                let seen = all.iter().filter(|f| st.seen.iter().any(|s| s == f.id)).count();
                l.tags("tour tutorial guide introduction whats new hidden tips tricks gestures").button(
                    tr("Show me around"),
                    &tr("{} of {} pages seen").replacen("{}", &seen.to_string(), 1).replacen("{}", &all.len().to_string(), 1),
                    tr("Open"),
                    Act::Open(What::Tour(0)),
                );
                l.tags("stageflow guide tutorial stages grouping shortcuts").button(
                    tr("StageFlow guide"),
                    tr("Step-by-step illustrated guide to stages, grouping and shortcuts"),
                    tr("Open tutorial"),
                    Act::TourGo(Round::StageFlow),
                );
                l.tags("suggestions hints notification habits quicker faster tips").toggle(
                    tr("Suggest quicker ways"),
                    tr("At most one a day, when you often do something the long way"),
                    cfg.general.suggest,
                    |c| c.general.suggest ^= true,
                );
                if cfg.general.suggest {
                    l.tags("suggestions reset forget start over").button(tr("Start over"), tr("Forgets what was counted, and what you never wanted to see again"), tr("Start over"), Act::HintsForget);
                }
                l.tags("tips hidden features shortcuts periodic notifications").toggle(
                    tr("Hidden feature tips"),
                    tr("Every 2–3 hours, never during games or Do Not Disturb"),
                    cfg.general.tips_enabled,
                    |c| c.general.tips_enabled ^= true,
                );
                l.note(tr("Only numbers are counted, on this PC, and no names of apps, files or searches."));
            });
            for (n, (_, name, _)) in super::features::chapters().into_iter().enumerate() {
                l.group(name, |l| {
                    for f in super::features::all(st).into_iter().filter(|f| f.chapter as usize == n) {
                        l.hint(f.glyph, &f.title, &f.text, Act::TourShow(f.id));
                    }
                });
            }
        }
        Page::Report => super::reports::write(l, &st.about),
        Page::Users => super::reports::users(l),
        Page::About => {
            l.group(tr("Version and updates"), |l| {
                let u = &st.update;
                let mut title = format!("{} {}", tr("Version"), Version::own());
                if smooth_core::release::own_patch() > 0 {
                    title += &format!(", {} {}", tr("soft patch"), smooth_core::release::own_patch());
                }
                let last = || u.looked.map_or(String::new(), |t| format!("{} {}", tr("looked at"), st.clock(minutes(t))));
                l.tags("version update check release latest download");
                match (&u.stage, u.newer()) {
                    (Stage::Fetching(_) | Stage::Ready, _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
                    (_, Some(r)) => l.button(&title, &tr("Smoove {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                    (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                    (Stage::Failed(e), _) => l.button(&title, e, tr("Look for updates"), Act::LookForUpdate),
                    (Stage::Rest, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look for updates"), Act::LookForUpdate),
                    (Stage::Rest, None) => l.button(&title, "", tr("Look for updates"), Act::LookForUpdate),
                }
                l.tags("auto update check versions smoove").toggle(tr("Look for new versions"), "", cfg.general.updates, |c| c.general.updates ^= true);
                if cfg.general.updates {
                    l.tags("automatic auto update install background silent").toggle(
                        tr("Install them automatically"),
                        tr("While you are away from the computer, never in the middle of something"),
                        cfg.general.auto_update,
                        |c| c.general.auto_update ^= true,
                    );
                    l.tags("soft patch patches softpatch small fixes quiet silent background update").toggle(
                        tr("Small fixes by themselves"),
                        tr("Soft patches and versions like 0.3.2 arrive quietly while you are away"),
                        cfg.general.soft_patches,
                        |c| c.general.soft_patches ^= true,
                    );
                }
            });
            l.group(tr("Help"), |l| {
                l.tags("soft patch patches softpatch list changes fixes history github").button(
                    tr("Soft patches"),
                    tr("View recent fixes"),
                    tr("Show the list"),
                    Act::Url(smooth_core::release::PATCHES.into()),
                );
                l.tags("bug report problem issue feedback crash help broken github").button(tr("Report a bug"), tr("Send a bug report"), tr("Report"), Act::ReportBug);
            });
            l.group(tr("Application"), |l| {
                if !crate::install::is_installed() {
                    l.tags("install apps folder downloads shortcut programs move").button(
                        tr("Install to this PC"),
                        tr("Copies Smoove to your user apps folder with a Start Menu shortcut"),
                        tr("Install"),
                        Act::Install,
                    );
                }
                l.tags("quit exit close stop smoove restore taskbar").button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
            });
            l.group(tr("Licence"), |l| {
                l.note(tr(
                    "Free software under the GPL 3.0 licence, without any warranty. Based on Smooth. An independent project, not connected with Microsoft or with the makers of the AI programs.",
                ));
                l.note(tr("Weather data by Open-Meteo, under CC BY 4.0."));
                let libraries: Vec<String> = smooth_core::privacy::LIBRARIES.iter().map(|(l, names)| format!("{l}: {names}")).collect();
                l.note(&format!("{}\n{}", tr("Libraries in it:"), libraries.join("\n")));
                l.tags("licence license gpl source code libraries open source").button(tr("Source code"), "", tr("Open"), Act::Url(format!("https://github.com/{}", smooth_core::release::REPO)));
            });
        }
    }
}

/// One part of the panel of the pill: where it is in there, and whether it is there at all.
fn block(l: &mut List, i: usize) {
    let h = &l.ui.st.cfg.home;
    let (b, last) = (h.blocks[i], h.blocks.len() - 1);
    let (title, sub, on, flip): (_, _, _, fn(&mut Config)) = match b {
        Block::Music => (tr("Music"), tr("While something is playing"), h.media, |c| c.home.media ^= true),
        Block::Timer => (tr("Timer and focus"), "", h.timer, |c| c.home.timer ^= true),
        Block::Apps => (tr("Apps"), tr("A line to scroll through: yours, then the most used"), h.apps, |c| c.home.apps ^= true),
        Block::Clipboard => (tr("Clipboard"), tr("What you copied last"), h.clips, |c| c.home.clips ^= true),
        Block::Lists => (tr("Lists"), tr("To-dos and more, in tabs"), h.lists, |c| c.home.lists ^= true),
        Block::Calendar => (tr("Calendar"), tr("Your week and what is planned"), h.calendar, |c| c.home.calendar ^= true),
    };
    let (often, skipped, clips) = (h.app_often, h.app_skip.len(), h.clips_rows);
    if let Some(mut q) = l.tags("inside pill panel order move up down music timer apps clipboard history lists calendar customise").row(title, sub, 132.0) {
        let t = q.cut_right(48.0);
        l.ui.toggle(rect(t.right() - 46.0, t.cy() - 16.0, 50.0, 32.0), 4.0, 10.0, on, title, Act::Set(Rc::new(flip)));
        q.cut_right(8.0);
        for (glyph, label, to, can) in [(g::DOWN, tr("Move down"), i + 1, i < last), (g::UP, tr("Move up"), i.wrapping_sub(1), i > 0)] {
            let r = q.cut_right(34.0).center(30.0, 30.0);
            let c = l.ui.c;
            l.ui.p.icon(glyph, r, 11.0, if can { c.text } else { c.faint.alpha(0.3) });
            if can {
                l.ui.spot(r, &format!("{label}: {title}"), 15.0, Act::Set(Rc::new(move |c| c.home.blocks.swap(i, to)))).tip = Some(label.into());
            }
        }
    }
    match b {
        Block::Apps if on => {
            l.tags("choose pin apps inside pill launcher favourites").button(
                tr("Your own apps"),
                tr("They come first; drag them in the pill to arrange them"),
                tr("Choose apps"),
                Act::Open(What::PillApps),
            );
            l.tags("frequent recent most used apps inside pill launcher").toggle(tr("Then the ones you use most"), tr("Counted on this PC, over the last weeks"), often, |c| c.home.app_often ^= true);
            if skipped > 0 {
                l.tags("hidden skipped apps pill").button(tr("Apps you do not want there"), &skipped.to_string(), tr("Show again"), Act::Set(Rc::new(|c| c.home.app_skip.clear())));
            }
        }
        Block::Clipboard if on => l.tags("rows clipboard inside pill").pick(
            tr("How many of them"),
            "",
            &[(1u8, "1"), (3, "3"), (5, "5")].map(|(n, t)| (t, clips == n, Rc::new(move |c: &mut Config| c.home.clips_rows = n) as Change)),
        ),
        _ => {}
    }
}

/// Limits from anywhere, in the format of `usage::own`.
/// Three and four fingers: what they do, and a place to try them.
fn gestures(l: &mut List) {
    use crate::gestures::{deed_name, event_name, gesture_glyph, gesture_name};
    use smooth_core::gestures::{Gesture, GestureConfig};
    const T: &str = "gesture touchpad trackpad swipe three four fingers precision";
    let st = l.ui.st;
    let c = &st.cfg.gestures;
    let sub = if st.touchpad { tr("Three and four fingers do what you choose. They rest during games") } else { tr("Smoove finds no precision touchpad on this PC. They work once there is one") };
    l.tags(T).toggle(tr("Touchpad gestures"), sub, c.enabled, |c| c.gestures.enabled ^= true);
    if !c.enabled {
        return;
    }
    l.tags("gesture quiet windows conflict twice touchpad trackpad").toggle(
        tr("Only the gestures of Smoove"),
        tr("Turns off what Windows does with three and four fingers, and gives it back later. Sign out once if Windows still reacts"),
        c.quiet_windows,
        |c| c.gestures.quiet_windows ^= true,
    );
    for x in Gesture::ALL {
        l.gesture(x, gesture_name(x), gesture_glyph(x), &deed_name(c.deeds.of(x)));
    }
    l.tags("gesture slide volume brightness three fingers hold touchpad trackpad").toggle(
        tr("Rest three fingers, then slide"),
        tr("To the side for the volume, up and down for the brightness"),
        c.slide,
        |c| c.gestures.slide ^= true,
    );
    l.tags("gesture reversed natural direction touchpad trackpad").toggle(tr("The other way round"), tr("Swipes count in the opposite direction"), c.reversed, |c| c.gestures.reversed ^= true);
    let part = |v: f32, (a, b): (f32, f32)| (v - a) / (b - a);
    l.tags("gesture distance sensitivity deadzone touchpad trackpad").slider(
        tr("How far to swipe"),
        tr("Shorter reacts sooner, longer makes fewer mistakes"),
        part(c.distance, GestureConfig::DISTANCE),
        &format!("{:.0} mm", c.distance),
        Slide::GestureDistance,
    );
    let (a, b) = GestureConfig::TAP;
    l.tags("gesture tap speed touchpad trackpad").slider(tr("How long a tap may take"), "", part(c.tap as f32, (a as f32, b as f32)), &format!("{} ms", c.tap), Slide::GestureTap);
    if !c.deeds.is_usual() {
        l.tags("gesture usual reset default touchpad trackpad").button(
            tr("Usual gestures"),
            tr("Everything above does what it did at first"),
            tr("Reset"),
            Act::Set(Rc::new(|c| c.gestures.deeds = Default::default())),
        );
    }
    let trying = st.pad_try.as_ref();
    l.tags("gesture try test live touchpad trackpad").button(
        tr("Try them out"),
        if trying.is_some() { tr("Put your fingers on the touchpad. Nothing happens but what you see here") } else { tr("Shows what Smoove understands, without doing it") },
        if trying.is_some() { tr("Done") } else { tr("Try") },
        Act::GestureTry,
    );
    let Some(t) = trying else { return };
    let Some(r) = l.space(96.0) else { return };
    let c = l.ui.c;
    // As many dots as there are fingers.
    for i in 0..4 {
        let dot = rect(r.cx() - 62.0 + 34.0 * i as f32, r.y + 18.0, 22.0, 22.0);
        l.ui.p.fill(dot, 11.0, if i < t.fingers as i32 { c.accent } else { c.track });
    }
    let said = t.last.map_or_else(|| tr("Waiting for your fingers").to_string(), |e| event_name(&st.cfg.gestures, e));
    l.ui.center(&said, rect(r.x + ROW_PAD, r.y + 54.0, r.w - 2.0 * ROW_PAD, 24.0), 13.5, 600, if t.last.is_some() { c.text } else { c.dim });
}

const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

/// Colours to choose from, "A" for automatic, and the two ways to any other one.
fn colour_row(l: &mut List, kind: ColorKind) {
    let st = l.ui.st;
    let c = l.ui.c;
    let dark = smooth_core::color::rgb(0x101014);
    let (title, sub, cur, auto, letter, choices): (_, _, _, _, _, &[&str]) = match kind {
        ColorKind::Accent => {
            let choices = &["", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
            (tr("Primary colour"), tr("Automatic follows the wallpaper"), &st.cfg.look.accent, st.accent, dark, choices)
        }
        ColorKind::Glass => {
            let choices = &["", "#0b0d14", "#0f172a", "#1a1026", "#0d1f1c", "#241418", "#1f1912", "#f4f7ff"];
            (tr("Secondary colour"), tr("Automatic follows the theme"), &st.cfg.look.glass_colour, st.pal.solid, c.text, choices)
        }
    };
    let Some(q) = l.row(title, sub, 78.0 + 30.0 * choices.len() as f32) else { return };
    let open = st.color_picker == Some(kind);
    let mut x = q.right();
    for (glyph, name, on, act) in [(g::PICKER, tr("Pick from screen"), false, Act::PickScreenColor(kind)), (g::BRUSH, tr("Colour picker"), open, Act::ToggleColorPicker(kind))] {
        let r = rect(x - 28.0, q.cy() - 14.0, 28.0, 28.0);
        x -= 32.0;
        l.ui.p.fill(r, 9.0, if on { c.accent } else { c.track });
        l.ui.p.icon(glyph, r, 13.5, if on { c.on_accent } else { c.text });
        l.ui.spot(r, name, 9.0, act).tip = Some(name.into());
    }
    x -= 4.0;
    for hex in choices.iter().rev() {
        // On a narrow screen some are left out; the picker has them all.
        if x - 26.0 < q.x + ROW_ICON + 88.0 {
            break;
        }
        let r = rect(x - 26.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 30.0;
        l.ui.p.circle(r.cx(), r.cy(), 10.0, smooth_core::color::Color::parse(hex).unwrap_or(auto));
        if kind == ColorKind::Glass {
            // Dark ones would be lost on a dark card.
            l.ui.p.ring(r.cx(), r.cy(), 10.0, 1.0, 1.0, c.line, c.line);
        }
        if hex.is_empty() {
            l.ui.center("A", r, 11.0, 600, letter);
        }
        if hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = if hex.is_empty() { tr("Automatic") } else { hex };
        let set = move |c: &mut Config| match kind {
            ColorKind::Accent => c.look.accent = v.clone(),
            ColorKind::Glass => c.look.glass_colour = v.clone(),
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(set))).role = Role::Radio(hex == cur);
    }
}

fn color_picker_card(l: &mut List, kind: ColorKind) {
    let Some(r) = l.slot(156.0) else { return };
    use smooth_core::color::Color;
    let st = l.ui.st;
    let c = l.ui.c;
    let mut inner = r.inset(ROW_PAD, 10.0);
    let well = inner;
    l.ui.p.fill(well, 12.0, c.well);
    inner = inner.inset(12.0, 10.0);

    let active = match kind {
        ColorKind::Accent => Color::parse(&st.cfg.look.accent).unwrap_or(st.accent),
        ColorKind::Glass => Color::parse(&st.cfg.look.glass_colour).unwrap_or(st.pal.solid),
    };
    let (h, s, lit) = st.picker_hsl[kind.index()].unwrap_or_else(|| active.hsl());

    let mut head = inner.cut_top(28.0);
    let swatch = head.cut_left(28.0).center(24.0, 24.0);
    l.ui.p.fill(swatch, 7.0, active);
    l.ui.p.stroke(swatch, 7.0, 1.0, c.line);
    head.cut_left(10.0);
    let auto_w = l.ui.p.measure(tr("Automatic"), 12.0, 600) + 22.0;
    let auto_r = head.cut_right(auto_w).center(auto_w, 26.0);
    l.ui.button(
        auto_r,
        None,
        tr("Automatic"),
        Kind::Normal,
        Act::Set(Rc::new(move |cfg| match kind {
            ColorKind::Accent => cfg.look.accent.clear(),
            ColorKind::Glass => cfg.look.glass_colour.clear(),
        })),
    );
    head.cut_right(8.0);
    let drop_w = l.ui.p.measure(tr("Pick from screen"), 12.0, 600) + 40.0;
    let drop_r = head.cut_right(drop_w).center(drop_w, 26.0);
    l.ui.button(drop_r, Some(g::PICKER), tr("Pick from screen"), Kind::Normal, Act::PickScreenColor(kind));
    // Empty stands for automatic.
    let field = if kind == ColorKind::Accent { Field::Accent } else { Field::GlassColour };
    head.cut_right(8.0);
    l.ui.field(rect(head.x, head.y - 1.0, head.w.min(130.0), 28.0), field, &active.hex(), None, 12.5);

    inner.cut_top(8.0);
    let hue_stops = [
        (0.0, Color::from_hsl(0.0, 0.9, 0.55)),
        (1.0 / 6.0, Color::from_hsl(60.0, 0.9, 0.55)),
        (2.0 / 6.0, Color::from_hsl(120.0, 0.9, 0.55)),
        (3.0 / 6.0, Color::from_hsl(180.0, 0.9, 0.55)),
        (4.0 / 6.0, Color::from_hsl(240.0, 0.9, 0.55)),
        (5.0 / 6.0, Color::from_hsl(300.0, 0.9, 0.55)),
        (1.0, Color::from_hsl(360.0, 0.9, 0.55)),
    ];
    let sat_stops = [(0.0, Color::from_hsl(h, 0.0, lit.clamp(0.15, 0.85))), (1.0, Color::from_hsl(h, 1.0, lit.clamp(0.15, 0.85)))];
    let lit_stops = [(0.0, Color::from_hsl(h, s, 0.04)), (0.5, Color::from_hsl(h, s, 0.5)), (1.0, Color::from_hsl(h, s, 0.96))];

    gradient_slider(l.ui, inner.cut_top(24.0), tr("Hue"), (h / 360.0).clamp(0.0, 1.0), &hue_stops, Slide::ColorHue(kind));
    inner.cut_top(5.0);
    gradient_slider(l.ui, inner.cut_top(24.0), tr("Saturation"), s.clamp(0.0, 1.0), &sat_stops, Slide::ColorSat(kind));
    inner.cut_top(5.0);
    gradient_slider(l.ui, inner.cut_top(24.0), tr("Lightness"), ((lit - 0.02) / 0.96).clamp(0.0, 1.0), &lit_stops, Slide::ColorLit(kind));
}

fn gradient_slider(ui: &mut Ui, mut row: Rect, label: &str, value: f32, stops: &[(f32, smooth_core::color::Color)], slide: Slide) {
    let c = ui.c;
    let lbl = row.cut_left(86.0);
    ui.text(label, lbl, 12.0, 400, c.dim);
    row.cut_left(8.0);
    let track = rect(row.x, row.cy() - 6.5, row.w, 13.0);
    ui.p.fill_gradient(track, 6.5, stops, true);
    ui.p.stroke(track, 6.5, 1.0, c.line);
    let v = value.clamp(0.0, 1.0);
    let all = track.inset(-2.0, -2.0);
    let knob = |v: f32, q: f32| rect(8.5 + (track.w - 13.0).max(0.0) * v - q, all.h / 2.0 - q, 2.0 * q, 2.0 * q);
    let edge = smooth_core::color::rgb(0x101014).alpha(0.45);
    ui.rail(label, all, |v| vec![(knob(v, 8.25), 8.25, edge), (knob(v, 6.75), 6.75, smooth_core::color::Color::WHITE)], false, &slide, v);
    let s = ui.spot(row, label, 8.0, Act::Slide(slide));
    s.role = Role::Slider;
    s.glow = None;
    s.value = v;
}

/// The screens as they stand on the desk, each with what `draw` puts into it.
fn screen_map(l: &mut List, h: f32, title: &str, sub: &str, draw: impl Fn(&mut List, &smooth_platform::util::Monitor, Rect, bool) -> (bool, String, String, Act, Option<Edge>)) {
    if !l.begin_item(title, sub) {
        return;
    }
    let Some(r) = l.slot(h) else { return };
    let c = l.ui.c;
    let mut inner = r.inset(ROW_PAD, 10.0);
    l.ui.text(title, inner.cut_top(20.0), 13.5, 500, c.text);
    l.ui.text(sub, inner.cut_top(16.0), 11.5, 400, c.faint);
    inner.cut_top(8.0);
    let canvas = inner;
    l.ui.p.fill(canvas, 12.0, c.well);
    l.ui.p.stroke(canvas, 12.0, 1.0, c.line);

    let mons = &l.ui.st.monitors;
    let (Some(min_x), Some(min_y)) = (mons.iter().map(|m| m.x).min(), mons.iter().map(|m| m.y).min()) else { return };
    let span_w = (mons.iter().map(|m| m.x + m.w).max().unwrap_or(0) - min_x).max(1) as f32;
    let span_h = (mons.iter().map(|m| m.y + m.h).max().unwrap_or(0) - min_y).max(1) as f32;
    let pad = 12.0;
    let avail_w = (canvas.w - pad * 2.0).max(40.0);
    let avail_h = (canvas.h - pad * 2.0).max(40.0);
    let k = (avail_w / span_w).min(avail_h / span_h);
    let ox = canvas.x + pad + (avail_w - span_w * k) * 0.5;
    let oy = canvas.y + pad + (avail_h - span_h * k) * 0.5;
    for (idx, m) in mons.iter().enumerate() {
        let (bx, by) = (ox + (m.x - min_x) as f32 * k, oy + (m.y - min_y) as f32 * k);
        let box_r = rect(bx, by, (m.w as f32 * k).max(42.0), (m.h as f32 * k).max(32.0)).inset(2.0, 2.0);
        let (on, line, label, act, beside) = draw(l, m, box_r, false);
        l.ui.p.fill(box_r, 9.0, if on { c.accent.alpha(0.18) } else { c.card });
        l.ui.p.stroke(box_r, 9.0, if on { 1.6 } else { 1.0 }, if on { c.accent } else { c.line });
        draw(l, m, box_r, true);
        let num = if m.primary { format!("{} ★", idx + 1) } else { format!("{}", idx + 1) };
        // The words keep clear of the line on that edge.
        let words = match beside {
            Some(Edge::Left) => rect(box_r.x + 8.0, box_r.y, box_r.w - 9.0, box_r.h),
            Some(Edge::Right) => rect(box_r.x + 1.0, box_r.y, box_r.w - 9.0, box_r.h),
            Some(Edge::Top) => rect(box_r.x, box_r.y + 5.0, box_r.w, box_r.h),
            Some(Edge::Bottom) => rect(box_r.x, box_r.y - 5.0, box_r.w, box_r.h),
            None => box_r,
        };
        l.ui.center(&num, rect(words.x, words.cy() - 15.0, words.w, 18.0), 14.0, 700, if on { c.text } else { c.dim });
        l.ui.center(&line, rect(words.x, words.cy() + 2.0, words.w, 14.0), 10.0, 400, c.faint);
        let s = l.ui.spot(box_r, &format!("{} {} ({label})", tr("Screen"), idx + 1), 9.0, act);
        s.role = Role::Toggle(on);
    }
}
/// Turns StageFlow on or off for each screen.
fn draw_stageflow_monitor_map(l: &mut List) {
    l.tags("stageflow monitor display multi screen layout enable disable");
    screen_map(l, 172.0, tr("Screens using StageFlow"), tr("Click a screen to turn StageFlow on or off on that monitor"), |l, m, r, over| {
        let st = l.ui.st;
        let on = !st.cfg.bar.stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&m.name));
        if over && on {
            let x = match st.stage_side(m.id) {
                StageSide::Left => r.x + 5.0,
                StageSide::Right => r.right() - 9.0,
            };
            l.ui.p.fill(rect(x, r.y + r.h * 0.2, 4.0, r.h * 0.6), 2.0, l.ui.c.accent);
        }
        let name = m.name.clone();
        let act = Act::Set(Rc::new(move |c| {
            if c.bar.stage.disabled_monitors.iter().any(|d| d.eq_ignore_ascii_case(&name)) {
                c.bar.stage.disabled_monitors.retain(|d| !d.eq_ignore_ascii_case(&name));
            } else {
                c.bar.stage.disabled_monitors.push(name.clone());
            }
        }));
        (on, format!("{}×{}", m.w, m.h), (if on { tr("On") } else { tr("Off") }).to_string(), act, None)
    });
}
/// Which screen the page below is about, and whether that has a bar of its own.
fn bar_screens(l: &mut List) {
    let st = l.ui.st;
    let (cfg, at) = (&st.cfg, st.bar_of.clone());
    l.tags("screens which monitor dual multi own different bar map");
    screen_map(l, 204.0, tr("Your screens"), tr("Click a screen to change its bar"), |l, m, r, over| {
        let st = l.ui.st;
        let (name, has) = (st.screen_name(m.id), st.has_bar(m.id));
        if over && has {
            let long = |w: f32| (w * 0.62).max(16.0);
            let bar = match st.face(m.id).edge {
                Edge::Bottom => rect(r.cx() - long(r.w) / 2.0, r.bottom() - 7.0, long(r.w), 3.5),
                Edge::Top => rect(r.cx() - long(r.w) / 2.0, r.y + 3.5, long(r.w), 3.5),
                Edge::Left => rect(r.x + 3.5, r.cy() - long(r.h) / 2.0, 3.5, long(r.h)),
                Edge::Right => rect(r.right() - 7.0, r.cy() - long(r.h) / 2.0, 3.5, long(r.h)),
            };
            l.ui.p.fill(bar, 1.75, l.ui.c.accent);
        }
        let what = match (has, st.cfg.bar.screens.contains_key(name)) {
            (false, _) => (tr("No bar"), tr("No bar")),
            (_, true) => (tr("Own"), tr("Own bar")),
            _ => (tr("Shared"), tr("Shared bar")),
        };
        (name == st.bar_of, what.0.into(), what.1.into(), Act::BarOf(name.into()), has.then(|| st.face(m.id).edge))
    });
    let Some(m) = st.monitors.iter().find(|m| !at.is_empty() && st.screen_name(m.id) == at) else { return };
    let own = cfg.bar.screens.get(&at);
    let key = at.clone();
    l.tags("own bar screen different separate monitor second same others").toggle(
        tr("This screen has its own bar"),
        if own.is_some() { tr("Everything below is for this screen only. Switched off, it looks like the others again") } else { tr("Its own edge, pills and sizes. It starts as a copy") },
        own.is_some(),
        move |c| {
            if c.bar.screens.remove(&key).is_none() {
                c.bar.screens.insert(key.clone(), smooth_core::config::Face { shown: true, ..c.bar.face.clone() });
            }
        },
    );
    if let Some(f) = own {
        l.tags("screen show bar hide none remove monitor").toggle(tr("Show a bar on this screen"), "", f.shown, on_bar(&at, |f| f.shown ^= true));
        if !f.shown && st.has_bar(m.id) {
            l.note(tr("One screen needs a bar, so this one keeps it."));
        }
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_an_icon() {
        let src = include_str!("settings.rs");
        let rest = |list: &mut Vec<String>, mark: &str| list.extend(src.split(mark).skip(1).filter_map(|t| Some(t[..t.find('"')?].to_string())));
        let mut all = vec![];
        rest(&mut all, "tags(\"");
        rest(&mut all, "TAGS: &str = \"");
        assert!(all.len() > 200);
        let missing: Vec<_> = all.iter().filter(|t| !t.starts_with('\\') && row_icon(t).is_none()).collect();
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn every_setting_jump_finds_its_section() {
        let targets = [
            (Page::Look, "Wallpaper"),
            (Page::Look, "Theme"),
            (Page::Devices, "Phone Mirroring"),
            (Page::Devices, "SmooveDrop"),
            (Page::Devices, "Camera Mirror"),
            (Page::Tools, "Keep awake and File Shelf"),
            (Page::Tools, "Network display"),
            (Page::Tools, "VPN"),
            (Page::Tools, "Temperatures and fans"),
            (Page::Alerts, "Delivery and position"),
            (Page::Apps, "Place"),
            (Page::Apps, "Custom folders"),
            (Page::Ai, "Usage limits"),
            (Page::Ai, "Limits on the bar"),
            (Page::Windows, "Workspaces"),
            (Page::Bar, "What is on it"),
            (Page::Bar, "Hiding"),
            (Page::Bar, "Pill"),
            (Page::Bar, "Inside the pill"),
            (Page::Feeds, "Weather"),
            (Page::Feeds, "Calendars"),
        ];
        let gfx = crate::views::switcher::tests::test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(smooth_core::config::Config::default(), look);
        let ctx = Ctx { w: W, h: H, apps: 6, monitor: 0 };
        for (page, section) in targets {
            st.settings_focus = Some(section);
            st.settings_focus_pending = true;
            let mut scroll_to = None;
            gfx.offscreen(W as u32, H as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui, page);
                scroll_to = ui.out.scroll_to;
            })
            .unwrap();
            assert!(scroll_to.is_some(), "missing section {section:?} on {page:?}");
        }
    }
}
