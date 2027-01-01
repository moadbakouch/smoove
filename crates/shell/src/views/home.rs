//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{degrees, greeting, music_color, sky_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Block, Island, NotesPlace};
use smooth_core::date::{clock, countdown, minutes};
use smooth_core::i18n::{capital, long_date, month, tr, weekday_short};
use smooth_core::stash::{StashItem, StashKind};
use smooth_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
const LIST: f32 = 186.0;
/// The least height of a list that is still of use.
const SHORT: f32 = 96.0;
/// The line of apps, and the least one of them needs.
const STRIP: f32 = 62.0;
const CELL: f32 = 50.0;
/// The field to search or to ask from.
const FIND: f32 = 40.0;
/// The key of their pictures, so that those can be dragged.
pub const PILL_APP: &str = "pa:";

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    let notes = h.notifications && st.cfg.alerts.center == NotesPlace::Home;
    [(h.stash && !h.clips, Tab::Stash), (h.todo, Tab::Todo), (notes, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    if !st.cfg.home.lists {
        return None;
    }
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks_in_month(st: &State) -> usize {
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    weeks_in_month(st)
}

/// How much of everything there is room for.
#[derive(Debug, PartialEq)]
struct Plan {
    blocks: Vec<Block>,
    list: f32,
    clips: usize,
    agenda: usize,
}
impl Plan {
    fn new(st: &State, ctx: Ctx) -> Plan {
        let h = &st.cfg.home;
        let wanted = |b: &Block| match b {
            Block::Music => h.media && st.track.is_some(),
            Block::Timer => h.timer,
            Block::Apps => h.apps,
            Block::Clipboard => h.clips,
            Block::Lists => tab(st).is_some(),
            Block::Calendar => h.calendar,
        };
        let mut p = Plan { blocks: h.blocks.iter().copied().filter(wanted).collect(), list: LIST, clips: st.stash.items.len().clamp(1, h.clips_rows as usize), agenda: st.agenda(st.day).len().min(4) };
        // On a small screen first the lists get shorter, then what is at the bottom has to go.
        while p.height(st) > ctx.h - 24.0 {
            let has = |b| p.blocks.contains(&b);
            if has(Block::Lists) && p.list > SHORT {
                p.list = (p.list - (p.height(st) - ctx.h + 24.0)).max(SHORT);
            } else if has(Block::Calendar) && p.agenda > 1 {
                p.agenda -= 1;
            } else if has(Block::Clipboard) && p.clips > 1 {
                p.clips -= 1;
            } else if p.blocks.len() > 1 {
                p.blocks.pop();
            } else {
                break;
            }
        }
        p
    }
    fn of(&self, st: &State, b: Block) -> f32 {
        match b {
            Block::Music => 116.0,
            Block::Timer => 52.0,
            Block::Apps => STRIP,
            Block::Clipboard => 34.0 + self.clips as f32 * 42.0 + 6.0,
            Block::Lists => 46.0 + self.list,
            Block::Calendar => 34.0 + 22.0 + weeks(st) as f32 * 40.0 + 8.0 + self.agenda.max(1) as f32 * 40.0 + 8.0 + 40.0 + if st.places.is_empty() { 0.0 } else { 48.0 },
        }
    }
    fn height(&self, st: &State) -> f32 {
        PAD * 2.0 + 46.0 + 50.0 + if st.cfg.home.search { FIND + 10.0 } else { 0.0 } + self.blocks.iter().map(|b| self.of(st, *b) + 10.0).sum::<f32>()
    }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h = match st.home_tab {
        HomeTab::Home => Plan::new(st, ctx).height(st),
        HomeTab::Shelf => PAD * 2.0 + 46.0 + super::shelf::panel_height(st),
        HomeTab::Camera => PAD * 2.0 + 46.0 + super::camera::PANEL_H,
        HomeTab::SmooveDrop => PAD * 2.0 + 46.0 + super::smoovedrop::panel_height(st),
        HomeTab::Phone => PAD * 2.0 + 46.0 + super::phone_mirror::panel_height(st),
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    // BoringNotch-style configurable top tab strip (`Home | Shelf | Camera | SmooveDrop | Phone`)
    let mut top_tabs: Vec<(String, bool, Act)> = Vec::new();
    for &tid in &st.cfg.home.tabs {
        use smooth_core::config::HomeTabId;
        let (lbl, tab) = match tid {
            HomeTabId::Home => (tr("Home").to_string(), HomeTab::Home),
            HomeTabId::Shelf => (if st.shelf.items.is_empty() { tr("Shelf").to_string() } else { format!("{} · {}", tr("Shelf"), st.shelf.items.len()) }, HomeTab::Shelf),
            HomeTabId::Camera => (tr("Camera").to_string(), HomeTab::Camera),
            HomeTabId::SmooveDrop => (if !st.lan_peers.is_empty() || st.lan_offer.is_some() { format!("Drop · {}", st.lan_peers.len().max(1)) } else { "Drop".into() }, HomeTab::SmooveDrop),
            HomeTabId::Phone => (if st.adb_devices.len() > 1 { tr("Phone · {}").replace("{}", &st.adb_devices.len().to_string()) } else { tr("Phone").to_string() }, HomeTab::Phone),
        };
        top_tabs.push((lbl, st.home_tab == tab, Act::HomeTab(tab)));
    }
    if top_tabs.len() > 1 {
        ui.segments(a.cut_top(34.0), &top_tabs);
        a.cut_top(12.0);
    }

    match st.home_tab {
        HomeTab::Shelf => return super::shelf::draw_panel(ui, a),
        HomeTab::Camera => return super::camera::draw_panel(ui, a),
        HomeTab::SmooveDrop => return super::smoovedrop::draw_panel(ui, a),
        HomeTab::Phone => return super::phone_mirror::draw_panel(ui, a),
        HomeTab::Home => {}
    }

    let plan = Plan::new(st, ui.ctx);
    let mut head = a.cut_top(50.0);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::OpenSetting(Page::Bar, "Inside the pill"));
    if let Some(r) = st.update.newer() {
        let b = head.cut_right(36.0).center(30.0, 30.0);
        ui.p.fill(b, 15.0, c.accent.alpha(0.18));
        ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
        head.cut_right(8.0);
    }
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    if st.cfg.home.search {
        a.cut_top(10.0);
        let r = a.cut_top(FIND);
        ui.p.fill(r, 14.0, c.well);
        let mut q = r.inset(14.0, 0.0);
        ui.p.icon(g::SEARCH, q.cut_left(18.0), 15.0, c.dim);
        q.cut_left(8.0);
        ui.text(tr("Search or ask an AI"), q, 13.0, 400, c.faint);
        let s = ui.spot(r, tr("Search or ask an AI"), 14.0, Act::SearchHere);
        s.role = Role::Field;
        s.glow = None;
    }
    for b in &plan.blocks {
        a.cut_top(10.0);
        let r = a.cut_top(plan.of(st, *b));
        match b {
            Block::Music => media(ui, r),
            Block::Timer => timer(ui, r),
            Block::Apps => apps(ui, r),
            Block::Clipboard => clipboard(ui, r, plan.clips),
            Block::Lists => lists(ui, r),
            Block::Calendar => calendar(ui, r, plan.agenda),
        }
    }
}

fn lists(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let Some(on) = tab(st) else { return };
    let items: Vec<_> = tabs(st)
        .into_iter()
        .map(|t| {
            let (name, n) = match t {
                Tab::Stash => (tr("Clipboard"), 0),
                Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                Tab::Notes => (tr("Notifications"), st.unread()),
            };
            (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
        })
        .collect();
    ui.segments(a.cut_top(36.0), &items);
    a.cut_top(10.0);
    let mut list = a;
    if on == Tab::Todo {
        ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
        list.cut_bottom(6.0);
    }
    if on == Tab::Notes && !st.notes.is_empty() {
        super::notes::draw_sort_bar(ui, list.cut_top(30.0));
        list.cut_top(8.0);
        let foot = list.cut_bottom(34.0);
        ui.button(rect(foot.x, foot.y + 4.0, foot.w, 28.0), Some(g::DELETE), tr("Clear all notifications"), Kind::Normal, Act::NotesClear);
        list.cut_bottom(4.0);
    }
    let rows = rows(st, on);
    if rows == 0 {
        match on {
            Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
            Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
            Tab::Notes if st.notes_denied => {
                ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
            }
            Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
        }
    } else if on == Tab::Notes {
        ui.out.body = Some((list, super::notes::list_height(st, ui.p.shared(), list.w)));
    } else {
        let extra = if on == Tab::Todo { 0.0 } else { 34.0 };
        ui.out.body = Some((list, rows as f32 * row_height(on) + extra));
    }
}

/// Without the dock Start has to be somewhere too.
fn house_inside(st: &State) -> bool {
    // The open panel is on this one.
    !st.face(st.monitor).order.contains(&Island::Apps)
}
/// The apps of the line, and whether they were pinned to it.
pub fn strip(st: &State) -> Vec<(String, bool)> {
    let h = &st.cfg.home;
    let mut out: Vec<(String, bool)> = h.app_pins.iter().map(|id| (id.clone(), true)).collect();
    if h.app_often {
        for id in st.often.iter().chain(st.tasks.iter().map(|t| &t.id).filter(|_| !st.cfg.bar.launcher)) {
            if !h.app_skip.contains(id) && !out.iter().any(|o| o.0 == *id) {
                out.push((id.clone(), false));
            }
        }
    }
    out.truncate(40);
    out
}
/// Where the line is within its card, and how many apps are seen of it at once.
fn strip_place(st: &State, r: Rect) -> (Rect, usize) {
    let mut a = r.inset(8.0, 0.0);
    if house_inside(st) {
        a.cut_left(CELL);
    }
    a.cut_right(36.0);
    if strip(st).len() as f32 * CELL > a.w {
        a = a.inset(16.0, 0.0);
    }
    (a, (a.w / CELL).floor().max(1.0) as usize)
}
/// How far the line can be scrolled.
pub fn strip_end(st: &State) -> usize {
    strip(st).len().saturating_sub(strip_place(st, rect(0.0, 0.0, W - 2.0 * PAD, STRIP)).1)
}

fn apps(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let all = strip(st);
    let (line, n) = strip_place(st, r);
    let (at, end) = (st.strip_at.min(strip_end(st)), strip_end(st));
    if house_inside(st) {
        let q = rect(r.x + 8.0, r.y, CELL, r.h).center(44.0, 44.0);
        ui.out.sprites.push(Sprite { key: "start:".into(), r: q.center(34.0, 34.0), draw: Drawn::Mark, magnify: false });
        let s = ui.spot(q, tr("Start"), 11.0, Act::Open(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Home));
        s.tip = Some(tr("Start").into());
        s.pic = Some("start:".into());
    }
    let add = rect(r.right() - 42.0, r.y, 34.0, r.h).center(32.0, 32.0);
    ui.icon_button(add, g::ADD, tr("Choose apps"), Act::Open(What::PillApps)).tip = Some(tr("Choose apps").into());
    if all.is_empty() {
        return ui.text(tr("Add the apps you want here"), line.inset(8.0, 0.0), 13.0, 400, c.faint);
    }
    for (x, glyph, label, by, can) in [(line.x - 16.0, g::LEFT, tr("Earlier"), -(n as i32), at > 0), (line.right(), g::RIGHT, tr("Later"), n as i32, at < end)] {
        if can {
            let q = rect(x, r.y, 16.0, r.h);
            ui.p.icon(glyph, q, 9.0, c.dim);
            ui.spot(q.center(16.0, 40.0), label, 7.0, Act::Strip(by));
        }
    }
    let wide = line.w / n as f32;
    ui.out.strip = Some((line, wide));
    for (k, (id, pinned)) in all.iter().enumerate().skip(at).take(n) {
        let cell = rect(line.x + (k - at) as f32 * wide, line.y, wide, line.h);
        if k > at && !pinned && all[k - 1].1 {
            // Here end those that were pinned.
            ui.p.fill(rect(cell.x - 0.5, cell.cy() - 11.0, 1.0, 22.0), 0.5, c.line);
        }
        let q = cell.center(44.0, 48.0);
        let (key, name) = (format!("{PILL_APP}{id}"), st.app_name(id));
        let s = ui.spot(q, &name, 11.0, Act::App(id.clone()));
        s.alt = Act::Open(What::Menu(Menu::PillApp(id.clone())));
        s.tip = Some(name.clone());
        s.drag = Some(key.clone());
        s.pic = s.drag.clone();
        let draw = match st.icon(st.cfg.bar.icons.get(id).unwrap_or(id)) {
            Some(b) => Drawn::Icon(b, 1.0),
            None => Drawn::Letter(name),
        };
        ui.out.sprites.push(Sprite { key, r: q.center(30.0, 30.0).offset(0.0, -2.0), draw, magnify: false });
        if let Some(t) = st.tasks.iter().find(|t| t.id == *id && !t.windows.is_empty() && !st.cfg.bar.launcher) {
            let on = t.windows.contains(&st.active);
            let w = if on { 14.0 } else { 4.0 };
            let col = if st.alert(t) {
                c.warn
            } else if on {
                c.accent
            } else {
                c.faint
            };
            super::bar::under_icon(ui, id, (q.cx(), q.bottom() - 7.0), 26.0, w, col, st.mark(t).0);
        }
    }
}

pub fn choose_size(ctx: Ctx) -> (f32, f32) {
    (W, 600.0f32.min(ctx.h - 24.0))
}
/// All apps to choose from: the chosen ones first, in their order.
pub fn choices(st: &State, of: Pins) -> Vec<(&str, &str, bool)> {
    let q = st.draft(Field::PillApps).trim();
    let pins = match of {
        Pins::Pill => &st.cfg.home.app_pins[..],
        Pins::Start => st.cfg.bar.start_pins.as_deref().unwrap_or(st.pins()),
        Pins::Bar => st.pins(),
    };
    let mut rest: Vec<_> = st.apps.iter().filter(|a| !pins.contains(&a.id)).map(|a| (a.id.as_str(), a.name.as_str())).collect();
    rest.sort_by_key(|a| a.1.to_lowercase());
    let name = |id: &str| st.app(id).map(|a| a.name.as_str());
    let chosen = pins.iter().map(|id| (id.as_str(), name(id).or(st.names.get(id).map(|n| n.as_str())).unwrap_or(id), true));
    let all = chosen.chain(rest.into_iter().map(|a| (a.0, a.1, false)));
    if q.is_empty() {
        return all.collect();
    }
    let mut hits: Vec<_> = all.filter_map(|a| Some((smooth_core::search::score(q, a.1)?, a))).collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    hits.into_iter().map(|h| h.1).collect()
}
pub fn choose(ui: &mut Ui, of: Pins) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(36.0);
    let (name, back) = match of {
        Pins::Bar => (tr("Apps on the bar"), What::Settings(Page::Apps)),
        Pins::Pill => (tr("Apps in the pill"), What::Home),
        Pins::Start => (tr("Apps in Start"), What::Start),
    };
    ui.icon_button(head.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(back));
    head.cut_left(8.0);
    ui.text(name, head, 15.0, 600, c.text);
    a.cut_top(10.0);
    ui.field(a.cut_top(38.0), Field::PillApps, tr("Search for an app"), Some(g::SEARCH), 13.5);
    a.cut_top(10.0);
    let n = choices(st, of).len();
    if n == 0 {
        ui.empty(a, g::SEARCH, tr("Nothing matches"), "");
    } else {
        ui.out.body = Some((a, n as f32 * 46.0));
    }
}
pub fn choose_body(ui: &mut Ui, of: Pins) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for (id, name, on) in choices(st, of) {
        let mut r = a.cut_top(46.0);
        ui.spot(
            r.inset(0.0, 1.0),
            name,
            12.0,
            match of {
                Pins::Pill => Act::PillPin(id.to_string()),
                Pins::Start => Act::StartPin(id.to_string(), !on),
                Pins::Bar if on => Act::Unpin(id.to_string()),
                Pins::Bar => Act::Pin(id.to_string()),
            },
        )
        .role = Role::Toggle(on);
        r.cut_left(8.0);
        ui.picture(&IconRef::App(st.cfg.bar.icons.get(id).cloned().unwrap_or(id.to_string())), r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let b = r.cut_right(36.0).center(22.0, 22.0);
        if on {
            ui.p.circle(b.cx(), b.cy(), 11.0, c.accent);
            ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
        } else {
            ui.p.ring(b.cx(), b.cy(), 10.0, 1.5, 1.0, c.faint, c.faint);
        }
        ui.text(name, r, 13.5, if on { 600 } else { 400 }, c.text);
    }
}

/// The last things that were copied, without the scrolling of the whole list.
fn clipboard(ui: &mut Ui, r: Rect, rows: usize) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(6.0, 0.0);
    let mut head = a.cut_top(34.0);
    let w = ui.p.measure(tr("Show everything"), 12.0, 600) + 20.0;
    let more = head.cut_right(w).center(w, 24.0);
    ui.center(tr("Show everything"), more, 12.0, 600, c.dim);
    ui.spot(more, tr("Show everything"), 8.0, Act::Open(What::Clips));
    head.cut_left(8.0);
    ui.text(tr("Clipboard"), head, 12.5, 600, c.dim);
    if st.stash.items.is_empty() {
        return ui.text(tr("What you copy waits here for you"), a.cut_top(42.0).inset(8.0, 0.0), 13.0, 400, c.faint);
    }
    for i in st.stash.ordered().into_iter().take(rows) {
        copied(ui, a.cut_top(42.0), i);
    }
}

/// One thing that was copied: a click copies it again, and it can be dragged out.
fn copied(ui: &mut Ui, mut r: Rect, i: &StashItem) {
    let (st, c) = (ui.st, ui.c);
    let hit = r.inset(0.0, 1.0);
    let title = super::clips::title(i);
    let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
    let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
    s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
    s.take = Some(Take::Kept(i.id));
    r.cut_left(6.0);
    super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
    r.cut_left(10.0);
    ui.icon_button(r.cut_right(28.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id)).tip = Some(tr("Delete").into());
    let pin_r = r.cut_right(28.0).center(26.0, 26.0);
    let (pin_gl, pin_lbl, pin_col) = if i.pinned { (g::UNPIN, tr("Unpin"), c.accent) } else { (g::PIN, tr("Keep"), c.dim) };
    ui.p.icon(pin_gl, pin_r, 13.0, pin_col);
    ui.spot(pin_r, pin_lbl, pin_r.h / 2.0, Act::StashPin(i.id)).tip = Some(pin_lbl.into());
    let when = ago(st, i.at);
    let w = (ui.p.measure(&when, 11.5, 400).ceil() + 2.0).max(54.0);
    ui.right(&when, r.cut_right(w), 11.5, 400, c.faint);
    r.cut_right(6.0);
    if sub.is_empty() {
        ui.text(&title, r, 13.0, 400, c.text);
    } else {
        ui.text(&title, rect(r.x, r.cy() - 18.0, r.w, 20.0), 14.0, 600, c.text);
        ui.text(&sub, rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.dim);
    }
}

fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    ui.p.fill_gradient(r, 18.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    // The cover and the names lead to the app that plays.
    let label = tr("Open {}").replace("{}", &st.media_name(&t.app));
    for q in [rect(top.x, top.y, top.w, top.h), cover] {
        ui.spot(q, &label, 13.0, Act::Player).glow = None;
    }
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(smooth_platform::media::Cmd::Other));
    }
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist }, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = ui.held(&Slide::Seek, (now / t.duration) as f32);
        ui.track(&t.title, bar, |v| rect(bar.x, bar.y, 4.0 + (bar.w - 4.0) * v, 4.0), tint, t.can_seek.then(|| (5.0, tint.mix(c.text, 0.3))), false, &Slide::Seek, v);
        if t.can_seek {
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), 11.5, 400, c.dim);
    }
    let m = keys.center(128.0, 32.0);
    use smooth_platform::media::Cmd;
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if t.can_prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(Cmd::Prev));
    }
    ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
    let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
    ui.p.icon(if t.playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
    ui.spot(k, if t.playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(Cmd::Toggle));
    if t.can_next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(Cmd::Next));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    let label = format!("{} {}", tr("Focus"), st.cfg.home.focus_minutes);
    let w = ui.button_width(true, &label);
    ui.button(a.cut_right(w), Some(g::FOCUS), &label, Kind::Primary, Act::PomodoroStart);
    a.cut_right(6.0);
    let fm_on = st.cfg.home.focus_hide_pills;
    let fm_lbl = if fm_on { tr("Focused") } else { tr("Focus bar") };
    let fm_w = ui.button_width(false, fm_lbl);
    ui.button(a.cut_right(fm_w), None, fm_lbl, if fm_on { Kind::Primary } else { Kind::Normal }, Act::FocusModeToggle);
    a.cut_right(6.0);
    for n in [15, 5] {
        ui.button(a.cut_right(if n > 9 { 52.0 } else { 46.0 }), None, &format!("{n}m"), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} min", tr("Timer"));
        a.cut_right(5.0);
    }
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, a.cut_left(18.0), 14.0, c.dim);
    a.cut_left(4.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30"), 12.5);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86399 => format!("{} h", s / 3600),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days", ["jour", "jours"]),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if st.home_tab == HomeTab::Shelf {
        return super::shelf::body(ui);
    }
    if st.home_tab == HomeTab::Phone {
        return super::phone_mirror::body(ui);
    }
    if st.home_tab != HomeTab::Home {
        return;
    }
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in st.stash.ordered() {
                copied(ui, a.cut_top(h), i);
            }
            let [more, clear] = a.center(a.w.min(340.0), 28.0).columns(2, 8.0)[..] else { return };
            ui.button(more, None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
            ui.button(clear, None, tr("Clear everything"), Kind::Quiet, Act::StashClear);
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
            }
        }
        Tab::Notes => {
            super::notes::draw_list(ui, a);
        }
    }
}

const CAL_W: f32 = 408.0;

fn weather_block_height(st: &State) -> f32 {
    if st.weather.is_some() {
        98.0
    } else {
        48.0
    }
}

fn calendar_panel_plan(st: &State, ctx: Ctx) -> (f32, usize) {
    let wh = weather_block_height(st);
    let mut agenda = st.agenda(st.day).len().clamp(1, 4);
    let calc = |ag: usize| PAD * 2.0 + wh + 12.0 + 34.0 + 22.0 + weeks_in_month(st) as f32 * 40.0 + 8.0 + ag as f32 * 40.0 + 8.0 + 40.0 + if st.places.is_empty() { 0.0 } else { 48.0 };
    while calc(agenda) > ctx.h - 24.0 && agenda > 1 {
        agenda -= 1;
    }
    (calc(agenda).min(ctx.h - 24.0), agenda)
}

pub fn calendar_panel_size(st: &State, ctx: Ctx) -> (f32, f32) {
    (CAL_W, calendar_panel_plan(st, ctx).0)
}

pub fn draw_calendar_panel(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let (_, agenda) = calendar_panel_plan(st, ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);

    // Weather summary card at top.
    let wr = a.cut_top(weather_block_height(st));
    ui.card(wr);
    if let Some(w) = &st.weather {
        let mut inner = wr.inset(14.0, 10.0);
        let mut top = inner.cut_top(48.0);
        let gear = top.cut_right(28.0);
        ui.icon_button(rect(gear.x, gear.y + 4.0, 28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Feeds)));
        let click_r = rect(wr.x, wr.y, gear.x - wr.x - 4.0, wr.h);
        ui.spot(click_r, tr("Weather"), 14.0, Act::Open(What::Weather));
        ui.p.text(sky_glyph(w.sky, w.day), top.cut_left(44.0), Ui::style(32.0, 400, c.text, smooth_compose::Align::Left));
        top.cut_left(6.0);
        ui.text(&degrees(st, w.temp), top.cut_left(74.0), 30.0, 600, c.text);
        top.cut_right(6.0);
        let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
        ui.right(town, rect(top.x, top.y + 4.0, top.w, 20.0), 14.0, 600, c.text);
        ui.right(super::widgets::sky_name(w.sky), rect(top.x, top.y + 24.0, top.w, 18.0), 12.0, 400, c.dim);
        inner.cut_top(6.0);
        let row = inner.cut_top(22.0).columns(3, 4.0);
        for (r, (l, v)) in row.into_iter().zip([(tr("Feels like"), degrees(st, w.feels)), (tr("Wind"), format!("{:.0} km/h", w.wind)), (tr("Humidity"), format!("{:.0}%", w.humidity))]) {
            let lw = ui.p.measure(l, 11.5, 400) + 4.0;
            ui.text(l, r, 11.5, 400, c.faint);
            ui.text(&v, rect(r.x + lw, r.y, r.w - lw, r.h), 11.5, 600, c.dim);
        }
    } else {
        let mut inner = wr.inset(14.0, 0.0);
        ui.p.icon(g::SUN, inner.cut_left(22.0), 16.0, c.dim);
        inner.cut_left(8.0);
        let bw = ui.button_width(false, tr("Set up"));
        ui.button(inner.cut_right(bw).center(bw, 28.0), None, tr("Set up"), Kind::Quiet, Act::Open(What::Settings(Page::Feeds)));
        ui.text(tr("Weather"), inner, 13.5, 600, c.text);
    }

    a.cut_top(12.0);
    calendar_inner(ui, a, agenda, true, true);
}

fn calendar(ui: &mut Ui, a: Rect, most: usize) {
    calendar_inner(ui, a, most, ui.st.month, false);
}

fn calendar_inner(ui: &mut Ui, mut a: Rect, most: usize, full_month: bool, standalone: bool) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(if full_month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        let lbl = tr("Today");
        let w = (ui.p.measure(lbl, 13.0, 500) + 24.0).max(68.0);
        ui.button(head.cut_right(w).inset(2.0, 3.0), None, lbl, Kind::Normal, Act::Day(today));
    }
    let title = format!("{} {}", month(st.day.m), st.day.y);
    if standalone {
        ui.text(&title, head, 14.5, 600, c.text);
    } else {
        let w = ui.p.measure(&title, 14.0, 600) + 34.0;
        let mut t = head.cut_left(w);
        ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
        ui.p.icon(g::DOWN, t.cut_right(20.0), 10.0, c.dim);
        ui.text(&title, t, 14.0, 600, c.text);
    }

    let first = if full_month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    let rows = if full_month { weeks_in_month(st) } else { weeks(st) };
    for week in 0..rows {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if full_month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
    a.cut_top(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.text(tr("Nothing planned"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.dim);
    }
    for (i, (start, end, title, place, own)) in list.iter().take(most).enumerate() {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(r, 11.0, c.card);
        let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
        let when_w = (ui.p.measure(&when, 12.5, 600) + 12.0).clamp(62.0, 130.0);
        ui.text(&when, r.cut_left(when_w), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if i + 1 == most && list.len() > most {
            ui.right(&format!("+{}", list.len() - most), r.cut_right(34.0).inset(6.0, 0.0), 12.0, 600, c.dim);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
    let there = st.elsewhere();
    if !there.is_empty() {
        a.cut_top(8.0);
        for ((name, time), r) in there.iter().zip(a.cut_top(40.0).columns(there.len(), 8.0)) {
            ui.p.fill(r, 11.0, c.card);
            let mut r = r.inset(12.0, 0.0);
            let w = ui.p.measure(time, 13.0, 600) + 2.0;
            ui.right(time, r.cut_right(w), 13.0, 600, c.text);
            r.cut_right(8.0);
            ui.text(name, r, 13.0, 400, c.dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_place_has_apps_of_its_own() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.pins = Some(vec!["a".into()]);
        st.cfg.home.app_pins = vec!["b".into()];
        let on = |st: &State, of| choices(st, of).into_iter().filter(|c| c.2).map(|c| c.0.to_string()).collect::<Vec<_>>();
        assert_eq!((on(&st, Pins::Bar), on(&st, Pins::Pill)), (vec!["a".to_string()], vec!["b".to_string()]));
        assert_eq!(on(&st, Pins::Start), ["a"], "those of the bar until some are chosen");
        st.cfg.bar.start_pins = Some(vec![]);
        assert!(on(&st, Pins::Start).is_empty());
        assert_eq!(on(&st, Pins::Bar), ["a"]);
    }
    #[test]
    fn whatever_is_in_it_fits_the_screen() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        let ctx = |h| Ctx { apps: 0, monitor: 0, w: 1920.0, h };
        assert_eq!(Plan::new(&st, ctx(1080.0)).blocks, [Block::Timer, Block::Lists, Block::Calendar]);
        (st.cfg.home.apps, st.cfg.home.clips, st.cfg.home.blocks) = (true, true, vec![Block::Timer, Block::Clipboard, Block::Apps, Block::Lists, Block::Calendar, Block::Music]);
        st.month = true;
        assert_eq!(Plan::new(&st, ctx(1440.0)).blocks, [Block::Timer, Block::Clipboard, Block::Apps, Block::Lists, Block::Calendar]);
        assert!(!tabs(&st).contains(&Tab::Stash), "not twice");
        for h in [1440.0, 947.0, 720.0, 500.0, 300.0] {
            let p = Plan::new(&st, ctx(h));
            assert!(p.height(&st) <= h - 24.0 && p.blocks[0] == Block::Timer, "{h}: {p:?}");
        }
    }
}
