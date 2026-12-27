//! Start and search.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::ask::{Tool, Why};
use smooth_core::config::StartStyle;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const PILL_PAD: f32 = 16.0;
pub const PILL_H: f32 = 58.0;
const PILL_W: f32 = 560.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    if let Some(c) = st.chat.as_ref().filter(|_| st.chatting) {
        let w = CHAT_W.min(ctx.w - 24.0);
        let top = if st.cfg.search.style == StartStyle::Pill { PILL_H + 13.0 } else { PAD + 48.0 + 12.0 };
        let text = if c.turns.is_empty() { 64.0 } else { chat_height(sh, c, w - 2.0 * PAD - 2.0 * SIDE).clamp(64.0, CHAT_H) };
        return (w, (top + text + 12.0 + FOOT + PAD).min(ctx.h - 60.0));
    }
    if st.cfg.search.style == StartStyle::Pill {
        if !searching(st) {
            return (PILL_W.min(ctx.w - 32.0), PILL_H);
        }
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        let h = (PILL_H + 1.0 + 12.0 + list + 12.0 + 20.0 + PILL_PAD).min(ctx.h - 60.0);
        return (780.0f32.min(ctx.w - 32.0), h);
    }
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let rec = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if rec > 0.0 { 34.0 + rec * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if let Some(chat) = st.chat.as_ref().filter(|_| st.chatting) {
        return draw_chat(ui, chat);
    }
    if st.cfg.search.style == StartStyle::Pill {
        let mut a = ui.p.area();
        let bar = a.cut_top(PILL_H);
        let s = ui.spot(bar, tr("Search apps, files and the web"), PILL_H / 2.0, Act::Field(Field::Search));
        s.role = Role::Field;
        s.glow = None;
        let mut inner = bar.inset(20.0, 0.0);
        ui.p.icon(g::SEARCH, inner.cut_left(20.0), 18.0, if searching(st) { c.accent } else { c.dim });
        inner.cut_left(12.0);
        ui.edit(inner, Field::Search, tr("Search apps, files and the web"), 16.0);
        if !searching(st) {
            return;
        }
        ui.p.fill(rect(a.x + PILL_PAD, a.y, a.w - PILL_PAD * 2.0, 1.0), 0.0, c.line);
        a.cut_top(13.0);
        a.cut_bottom(PILL_PAD);
        return results(ui, a.inset(PILL_PAD, 0.0));
    }

    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Search))),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if let Some(chat) = st.chat.as_ref().filter(|_| st.chatting) {
        return chat_body(ui, chat);
    }
    if st.cfg.search.style == StartStyle::Pill || searching(st) {
        return;
    }
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id);
        }
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id);
        }
    }
}

// Talking to an AI.

const CHAT_W: f32 = 640.0;
/// How high the answer gets before it scrolls.
const CHAT_H: f32 = 420.0;
const FOOT: f32 = 36.0;
/// Room on both sides of the text, for the mark that shows how far it is scrolled.
const SIDE: f32 = 8.0;
const ASKED: f32 = 13.0;
const SAID: f32 = 14.5;
const NEAR: f32 = 6.0;
const FAR: f32 = 26.0;

/// What went wrong, and what to do about it.
pub fn trouble(tool: Tool, why: &Why) -> (String, String) {
    let with = |s: &str| s.replace("{}", tool.name());
    match why {
        Why::SignedOut => (with(tr("{} is signed out")), tr("Sign in once, then ask again.").into()),
        Why::Limit => (with(tr("The limit of {} is used up")), tr("It comes back by itself. Until then another AI may answer.").into()),
        Why::Offline => (with(tr("{} cannot be reached")), tr("Look at the internet connection, then ask again.").into()),
        Why::Late => (with(tr("{} took too long")), tr("Ask again, or ask something shorter.").into()),
        Why::Other(s) => (with(tr("{} did not answer")), if s.is_empty() { tr("Ask again in a moment.").into() } else { s.clone() }),
    }
}
/// What stands under the question of a turn: a line above and the text.
fn under<'a>(chat: &'a Chat, i: usize) -> (Option<String>, std::borrow::Cow<'a, str>) {
    let t = &chat.turns[i];
    let last = i + 1 == chat.turns.len();
    match &chat.stage {
        Asked::Failed(why) if last => {
            let (title, text) = trouble(chat.tool, why);
            (Some(title), text.into())
        }
        Asked::Thinking if last && t.answer.is_empty() => (None, tr("{} is thinking…").replace("{}", chat.tool.name()).into()),
        _ => (None, (&t.answer).into()),
    }
}
/// The last question is at the top, so that its answer is seen without scrolling.
fn chat_height(sh: &Shared, chat: &Chat, w: f32) -> f32 {
    let high = |s: &str, size: f32| sh.measure(s, size, 400, Some(w)).1;
    let turns = (0..chat.turns.len()).map(|i| {
        let (title, text) = under(chat, i);
        high(&chat.turns[i].question, ASKED) + NEAR + title.map_or(0.0, |_| 24.0) + high(&text, SAID)
    });
    (turns.sum::<f32>() + FAR * chat.turns.len().saturating_sub(1) as f32 + 6.0).ceil()
}
fn draw_chat(ui: &mut Ui, chat: &Chat) {
    let (st, c) = (ui.st, ui.c);
    let hint = if chat.turns.is_empty() { tr("Ask {}").replace("{}", chat.tool.name()) } else { tr("Ask something else about it").into() };
    let mut a = ui.p.area();
    if st.cfg.search.style == StartStyle::Pill {
        let bar = a.cut_top(PILL_H);
        let s = ui.spot(bar, &hint, PILL_H / 2.0, Act::Field(Field::Search));
        s.role = Role::Field;
        s.glow = None;
        let mut inner = bar.inset(20.0, 0.0);
        ui.p.icon(g::BOLT, inner.cut_left(20.0), 18.0, c.accent);
        inner.cut_left(12.0);
        ui.edit(inner, Field::Search, &hint, 16.0);
        ui.p.fill(rect(a.x + PILL_PAD, a.y, a.w - PILL_PAD * 2.0, 1.0), 0.0, c.line);
        a.cut_top(13.0);
        a = a.inset(PAD, 0.0);
    } else {
        a = a.inset(PAD, 0.0);
        a.cut_top(PAD);
        ui.field(a.cut_top(48.0), Field::Search, &hint, Some(g::BOLT), 15.0);
        a.cut_top(12.0);
    }
    a.cut_bottom(PAD);
    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(12.0);
    if chat.turns.is_empty() {
        let way = tr("Your question goes to {} with your own account. It cannot see your files or change anything.").replace("{}", chat.tool.name());
        ui.para(&way, a.inset(SIDE, 0.0), 13.0, c.dim);
    } else {
        ui.out.body = Some((a, chat_height(ui.p.shared(), chat, a.w - 2.0 * SIDE)));
    }
    let mut buttons: Vec<(char, &str, Kind, Act)> = vec![];
    match &chat.stage {
        Asked::Thinking => buttons.push((g::STOP, tr("Stop"), Kind::Normal, Act::AskStop)),
        Asked::Failed(Why::SignedOut) => {
            buttons.push((g::PERSON, tr("Sign in"), Kind::Primary, Act::AskLogin(chat.tool)));
            buttons.push((g::RESTART, tr("Ask again"), Kind::Normal, Act::AskAgain));
        }
        Asked::Failed(_) => buttons.push((g::RESTART, tr("Ask again"), Kind::Primary, Act::AskAgain)),
        Asked::Ready if !chat.turns.is_empty() => buttons.push((g::COPY, tr("Copy"), Kind::Normal, Act::AskCopy)),
        Asked::Ready => {}
    }
    buttons.push((g::SEARCH, tr("Back to the search"), Kind::Quiet, Act::AskLeave));
    for (gl, l, kind, act) in buttons {
        let w = ui.p.measure(l, 13.0, 600) + 54.0;
        ui.button(foot.cut_left(w), Some(gl), l, kind, act);
        foot.cut_left(8.0);
    }
    ui.right(chat.tool.name(), foot.inset(SIDE, 0.0), 11.5, 400, c.faint);
}
fn chat_body(ui: &mut Ui, chat: &Chat) {
    let c = ui.c;
    let mut a = ui.p.area().inset(SIDE, 0.0);
    for i in (0..chat.turns.len()).rev() {
        a.cut_top(ui.para(&chat.turns[i].question, a, ASKED, c.dim) + NEAR);
        let (title, text) = under(chat, i);
        if let Some(t) = title {
            ui.text(&t, a.cut_top(24.0), SAID, 600, c.text);
        }
        let soft = chat.stage != Asked::Ready && i + 1 == chat.turns.len() && chat.turns[i].answer.is_empty();
        a.cut_top(ui.para(&text, a, SAID, if soft { c.dim } else { c.text }));
        if i > 0 {
            let gap = a.cut_top(FAR);
            ui.p.fill(rect(gap.x, gap.cy().round(), gap.w, 1.0), 0.0, c.line);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    let does = if matches!(h.act, Act::Ask(..)) { tr("Ask") } else { tr("Open") };
    ui.button(side.cut_top(36.0), None, does, Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
