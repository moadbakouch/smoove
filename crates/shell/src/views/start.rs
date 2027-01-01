//! Start and search.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::ask::{Stage, Talk, Tool, Who, Why};
use smooth_core::config::StartStyle;
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::{long_date, plural, tr};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
pub const START_APP: &str = "start-app:";
const PILL_PAD: f32 = 16.0;
pub const PILL_H: f32 = 58.0;
const PILL_W: f32 = 560.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The way back to the last answer.
const LAST: f32 = 40.0;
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
fn recent_list(st: &State) -> Vec<(String, String, bool)> {
    if !st.cfg.search.recent {
        return vec![];
    }
    smooth_core::jump::merge_recent(&st.recent, &st.cfg.search.recent_pins, &st.cfg.search.recent_hidden, 6)
}
fn recent(st: &State) -> usize {
    recent_list(st).len()
}
/// The last questions, for the page that comes first.
fn asked(st: &State) -> usize {
    st.talks.all.len().min(4)
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}
fn pill(st: &State) -> bool {
    st.start_style() == StartStyle::Pill
}
/// The height of everything on the first page, with so many rows of pins.
fn first_page(st: &State, pins: usize) -> f32 {
    let part = |n: usize| if n > 0 { 34.0 + n.div_ceil(2) as f32 * 48.0 } else { 0.0 };
    let last = if st.last_answer { LAST + 6.0 } else { 0.0 };
    last + 30.0 + pins as f32 * TILE + part(recent(st)) + part(asked(st))
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    if st.chatting {
        return chat_size(st, sh, ctx);
    }
    if pill(st) {
        if !searching(st) && !st.cfg.search.big {
            return (PILL_W.min(ctx.w - 32.0), PILL_H + if st.last_answer { LAST + 14.0 } else { 0.0 });
        }
        if !searching(st) {
            let list = first_page(st, pinned(st).len().div_ceil(COLS).clamp(1, 2));
            return (640.0f32.min(ctx.w - 32.0), (PILL_H + 13.0 + list + PILL_PAD).min(ctx.h - 60.0));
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
        return (800.0f32.min(ctx.w - 24.0), (PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD).min(ctx.h - 24.0));
    }
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3);
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = first_page(st, pins) + apps;
    (640.0f32.min(ctx.w - 24.0), (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

/// The choice of the pinned apps, as wide as what it takes the place of.
pub fn choose_size(ctx: Ctx) -> (f32, f32) {
    (640.0f32.min(ctx.w - 32.0), 560.0f32.min(ctx.h - 60.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if st.chatting {
        return draw_chat(ui);
    }
    if pill(st) {
        let mut a = ui.p.area();
        let bar = a.cut_top(PILL_H);
        let s = ui.spot(bar, tr("Search apps, files and the web"), PILL_H / 2.0, Act::Field(Field::Search));
        s.role = Role::Field;
        s.glow = None;
        let mut inner = bar.inset(20.0, 0.0);
        ui.p.icon(g::SEARCH, inner.cut_left(20.0), 18.0, if searching(st) { c.accent } else { c.dim });
        inner.cut_left(12.0);
        if searching(st) {
            inner.cut_right(-6.0);
            filters(ui, &mut inner, 34.0);
        }
        ui.edit(inner, Field::Search, tr("Search apps, files and the web"), 16.0);
        if !searching(st) && !st.cfg.search.big && !st.last_answer {
            return;
        }
        ui.p.fill(rect(a.x + PILL_PAD, a.y, a.w - PILL_PAD * 2.0, 1.0), 0.0, c.line);
        if !searching(st) && !st.cfg.search.big {
            a.cut_top(7.0);
            return last_answer(ui, a.cut_top(LAST).inset(PILL_PAD - 8.0, 0.0));
        }
        a.cut_top(13.0);
        a.cut_bottom(PILL_PAD);
        if !searching(st) {
            let rows = pinned(st).len().div_ceil(COLS).max(1);
            ui.out.body = Some((a.inset(PILL_PAD, 0.0), first_page(st, rows)));
            return;
        }
        return results(ui, a.inset(PILL_PAD, 0.0));
    }

    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(48.0);
    if searching(st) {
        filters(ui, &mut top, 48.0);
    }
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let all = if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    let list = first_page(st, pinned(st).len().div_ceil(COLS).max(1)) + all;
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

/// What to look for, on the right of what is typed. Without the room for words there are pictures.
fn filters(ui: &mut Ui, bar: &mut Rect, h: f32) {
    let (st, c) = (ui.st, ui.c);
    let names = [tr("All"), tr("Apps"), tr("Files"), tr("Media")];
    let one = names.iter().map(|n| ui.p.measure(n, 12.5, 600)).fold(0.0, f32::max) + 22.0;
    let words = bar.w - one * 4.0 > 230.0;
    let w = if words { one * 4.0 } else { 4.0 * 34.0f32.min(bar.w / 7.0) };
    let r = bar.cut_right(w).center(w, h);
    bar.cut_right(10.0);
    if words {
        let items: Vec<_> = Only::ALL.iter().zip(names).map(|(o, n)| (n.to_string(), st.only == *o, Act::Only(*o))).collect();
        return ui.segments(r, &items);
    }
    ui.p.fill(r, 12.0, c.well);
    let cells = r.inset(3.0, 3.0).columns(4, 2.0);
    let at = Only::ALL.iter().position(|o| *o == st.only).unwrap_or(0);
    ui.moving("s", "filters", r, vec![(cells[at].offset(-r.x, -r.y), 9.5, c.raised)], true);
    for ((o, n), (gl, q)) in Only::ALL.iter().zip(names).zip([g::SEARCH, g::APPS, g::FILE, g::PICTURE].into_iter().zip(cells)) {
        ui.p.icon(gl, q, 13.0, if st.only == *o { c.text } else { c.dim });
        let s = ui.spot(q, n, 9.5, Act::Only(*o));
        (s.role, s.tip) = (Role::Radio(st.only == *o), Some(n.into()));
    }
}

/// Back to the last talk with an AI.
fn last_answer(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let asked = ui.st.chat.as_ref().and_then(|c| c.turns.iter().rev().find(|t| !t.answer.is_empty())).map_or("", |t| &t.question);
    ui.spot(r, tr("The last answer"), 13.0, Act::AskShow).detail = asked.into();
    let mut r = r.inset(12.0, 0.0);
    ui.p.icon(g::AI, r.cut_left(20.0), 15.0, c.accent);
    r.cut_left(12.0);
    let w = ui.p.measure(tr("The last answer"), 13.0, 600) + 12.0;
    ui.text(tr("The last answer"), r.cut_left(w), 13.0, 600, c.text);
    ui.text(asked, r, 12.5, 400, c.dim);
}

fn tile(ui: &mut Ui, r: Rect, id: &str, reorderable: bool) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let s = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    if reorderable {
        s.drag = Some(format!("{START_APP}{id}"));
    } else {
        s.take = Some(Take::App(id.into()));
    }
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if st.chatting {
        return match (st.ask_view, &st.chat) {
            (AskView::Talk, Some(chat)) => chat_body(ui, chat),
            (AskView::Past, _) => past_body(ui),
            (AskView::Who, _) => who_body(ui),
            _ => {}
        };
    }
    if searching(st) {
        return;
    }
    let mut a = ui.p.area();
    if st.last_answer {
        last_answer(ui, a.cut_top(LAST));
        a.cut_top(6.0);
    }
    let mut head = a.cut_top(30.0);
    ui.icon_button(head.cut_right(34.0).center(28.0, 28.0), g::ADD, tr("Choose apps"), Act::Open(What::StartApps)).tip = Some(tr("Choose apps").into());
    ui.text(tr("Pinned"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Add the apps you want here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id, true);
        }
    }
    let recents = recent_list(st);
    if !recents.is_empty() {
        let mut head = a.cut_top(34.0);
        let clear = tr("Clear everything");
        let w = ui.p.measure(clear, 12.5, 600) + 20.0;
        let q = head.cut_right(w).center(w, 26.0);
        ui.center(clear, q, 12.5, 600, c.dim);
        ui.spot(q, clear, 9.0, Act::RecentClear).detail = tr("Recent").into();
        ui.text(tr("Recent"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in recents.chunks(2) {
            for ((name, path, pinned), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                let s = ui.spot(r, name, 12.0, Act::Url(path.clone()));
                (s.alt, s.take) = (Act::Open(What::Menu(Menu::RecentFile(path.clone()))), Some(Take::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                let del_r = r.cut_right(26.0).center(24.0, 24.0);
                ui.p.icon(g::CLOSE, del_r, 12.0, c.faint);
                ui.spot(del_r, tr("Remove from recent"), 12.0, Act::RecentRemove(path.clone())).tip = Some(tr("Remove from recent").into());
                let pin_r = r.cut_right(26.0).center(24.0, 24.0);
                let (pin_gl, pin_lbl, pin_col) = if *pinned { (g::UNPIN, tr("Unpin"), c.accent) } else { (g::PIN, tr("Pin to recent"), c.faint) };
                ui.p.icon(pin_gl, pin_r, 12.0, pin_col);
                ui.spot(pin_r, pin_lbl, 12.0, Act::RecentPin(path.clone())).tip = Some(pin_lbl.into());
                r.cut_right(4.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    if asked(st) > 0 {
        let mut head = a.cut_top(34.0);
        let more = tr("All of them");
        let w = ui.p.measure(more, 12.5, 600) + 20.0;
        let q = head.cut_right(w).center(w, 26.0);
        ui.center(more, q, 12.5, 600, c.accent);
        ui.spot(q, more, 9.0, Act::AskPast).detail = tr("Asked before").into();
        ui.text(tr("Asked before"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
        let ordered = st.talks.ordered();
        for row in ordered[..asked(st)].chunks(2) {
            for (t, mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                let q = t.turns.first().map_or("", |turn| turn.question.as_str());
                let s = ui.spot(r, q, 12.0, Act::AskTalk(t.id));
                s.detail = t.who().name().into();
                s.alt = Act::Open(What::Menu(Menu::Talk(t.id)));
                r.cut_left(8.0);
                ui.p.icon(g::HISTORY, r.cut_left(28.0), 15.0, if t.pinned { c.accent } else { c.dim });
                r.cut_left(10.0);
                let del_r = r.cut_right(26.0).center(24.0, 24.0);
                ui.p.icon(g::CLOSE, del_r, 12.0, c.faint);
                ui.spot(del_r, tr("Delete"), 12.0, Act::AskForget(t.id)).tip = Some(tr("Delete").into());
                let pin_r = r.cut_right(26.0).center(24.0, 24.0);
                let (pin_gl, pin_lbl, pin_col) = if t.pinned { (g::UNPIN, tr("Unpin"), c.accent) } else { (g::PIN, tr("Pin"), c.faint) };
                ui.p.icon(pin_gl, pin_r, 12.0, pin_col);
                ui.spot(pin_r, pin_lbl, 12.0, Act::AskPin(t.id)).tip = Some(pin_lbl.into());
                r.cut_right(4.0);
                ui.lines(q, r, 12.5, 400, c.text);
            }
        }
    }
    if pill(st) {
        return;
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id, false);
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
/// One of those that can answer, and what stands above them.
const WHO: f32 = 54.0;
const WHO_HEAD: f32 = 54.0;
/// The earlier talks that fit what is typed.
pub fn past(st: &State) -> Vec<&Talk> {
    st.talks.find(st.draft(Field::Search), usize::MAX)
}
fn chat_size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let w = CHAT_W.min(ctx.w - 24.0);
    let top = if pill(st) { PILL_H + 13.0 } else { PAD + 48.0 + 12.0 };
    let text = match (st.ask_view, &st.chat) {
        (AskView::Talk, Some(c)) if !c.turns.is_empty() => chat_height(sh, c, w - 2.0 * PAD - 2.0 * SIDE).clamp(64.0, CHAT_H),
        (AskView::Talk, _) => 64.0,
        (AskView::Who, _) => WHO_HEAD + (WHO * who_count(st) as f32).min(CHAT_H),
        // All of them, so that it stays as it is while somebody looks for one.
        (AskView::Past, _) => (st.talks.all.len() as f32 * ROW).clamp(150.0, CHAT_H),
    };
    (w, (top + text + 12.0 + FOOT + PAD).min(ctx.h - 60.0))
}

/// What went wrong, and what to do about it.
pub fn trouble(who: &Who, why: &Why) -> (String, String) {
    // Some of it is about the program, whatever model it runs.
    let name = if matches!(why, Why::NoModel | Why::Asleep) { who.tool.name() } else { who.name() };
    let with = |s: &str| s.replace("{}", name);
    match why {
        Why::Terms => (with(tr("Your question goes to {}, under its terms")), tr("It sees the question and what was said before it, nothing else from this PC. You are asked this only once.").into()),
        Why::SignedOut => (with(tr("{} is signed out")), tr("Sign in once, then ask again.").into()),
        Why::Limit => (with(tr("The limit of {} is used up")), tr("It comes back by itself. Until then another AI may answer.").into()),
        Why::Offline => (with(tr("{} cannot be reached")), tr("Look at the internet connection, then ask again.").into()),
        Why::Late => (with(tr("{} took too long")), tr("Ask again, or ask something shorter.").into()),
        Why::NoModel => (with(tr("{} has no model yet")), tr("Download one there first, then ask again.").into()),
        Why::Gone => (with(tr("{} is no longer on this PC")), tr("Choose another model in the settings, or download this one again.").into()),
        Why::Asleep => (with(tr("{} does not answer other programs")), tr("Start it and switch on its server, then ask again.").into()),
        Why::Other(s) => (with(tr("{} did not answer")), if s.is_empty() { tr("Ask again in a moment.").into() } else { s.clone() }),
    }
}
/// What stands under the question of a turn: a line above and the text.
fn under<'a>(chat: &'a Chat, i: usize) -> (Option<String>, std::borrow::Cow<'a, str>) {
    let t = &chat.turns[i];
    let last = i + 1 == chat.turns.len();
    match &chat.stage {
        Asked::Failed(why) if last => {
            let (title, text) = trouble(&chat.who(), why);
            (Some(title), text.into())
        }
        Asked::Busy(stage) if last && t.answer.is_empty() => {
            let line = match stage {
                Stage::Starting => tr("{} is turning on…"),
                Stage::Loading => tr("Loading {}…"),
                Stage::Connecting => tr("Connecting to {}…"),
                Stage::Reasoning => tr("{} is reasoning…"),
                Stage::Searching => tr("{} is searching the web…"),
                Stage::Working => tr("{} is answering…"),
            };
            (None, line.replace("{}", chat.who().name()).into())
        }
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
fn draw_chat(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let chat = st.chat.as_ref();
    let hint = match (st.ask_view, chat) {
        (AskView::Past, _) => tr("Look through what you asked").to_string(),
        (AskView::Talk, Some(c)) if c.turns.is_empty() => tr("Ask {}").replace("{}", c.who().name()),
        (AskView::Talk, Some(_)) => tr("Ask something else about it").into(),
        _ => tr("Your question").into(),
    };
    let glyph = if st.ask_view == AskView::Past { g::HISTORY } else { g::AI };
    let mut a = ui.p.area();
    if pill(st) {
        let bar = a.cut_top(PILL_H);
        let s = ui.spot(bar, &hint, PILL_H / 2.0, Act::Field(Field::Search));
        s.role = Role::Field;
        s.glow = None;
        let mut inner = bar.inset(20.0, 0.0);
        ui.p.icon(glyph, inner.cut_left(20.0), 18.0, c.accent);
        inner.cut_left(12.0);
        if crate::voice_ctrl::voice_unlocked(st) && st.cfg.voice.enabled && st.ask_view != AskView::Past {
            let mic_r = inner.cut_right(34.0).center(32.0, 32.0);
            let listening = st.voice_phase.listening();
            ui.spot(mic_r, if listening { tr("Stop listening") } else { tr("Speak to Smoove") }, 16.0, Act::VoiceToggle);
            if listening {
                ui.p.fill(mic_r, 16.0, c.accent.alpha(0.24));
            }
            ui.p.icon(g::MIC, mic_r, 15.0, if listening { c.accent } else { c.dim });
            inner.cut_right(4.0);
        }
        ui.edit(inner, Field::Search, &hint, 16.0);
        if crate::voice_ctrl::voice_unlocked(st) && st.voice_phase.active() {
            let energy = if st.voice_phase.listening() { (0.25 + st.voice_level * 0.75).clamp(0.0, 1.0) } else { 0.55 };
            let r = crate::views::radius(st, &What::Start, ui.p.area().h);
            crate::views::voice::draw_accent_glow(ui.p, ui.p.area(), r, c.accent, st.pal.dark, st.voice_glow, energy);
        }
        ui.p.fill(rect(a.x + PILL_PAD, a.y, a.w - PILL_PAD * 2.0, 1.0), 0.0, c.line);
        a.cut_top(13.0);
        a = a.inset(PAD, 0.0);
    } else {
        a = a.inset(PAD, 0.0);
        a.cut_top(PAD);
        let mut top = a.cut_top(48.0);
        if crate::voice_ctrl::voice_unlocked(st) && st.cfg.voice.enabled && st.ask_view != AskView::Past {
            let mic_r = top.cut_right(42.0).center(36.0, 36.0);
            let listening = st.voice_phase.listening();
            ui.spot(mic_r, if listening { tr("Stop listening") } else { tr("Speak to Smoove") }, 18.0, Act::VoiceToggle);
            if listening {
                ui.p.fill(mic_r, 18.0, c.accent.alpha(0.24));
            }
            ui.p.icon(g::MIC, mic_r, 15.0, if listening { c.accent } else { c.dim });
            top.cut_right(6.0);
        }
        ui.field(top, Field::Search, &hint, Some(glyph), 15.0);
        if crate::voice_ctrl::voice_unlocked(st) && st.voice_phase.active() {
            let energy = if st.voice_phase.listening() { (0.25 + st.voice_level * 0.75).clamp(0.0, 1.0) } else { 0.55 };
            let r = crate::views::radius(st, &What::Start, ui.p.area().h);
            crate::views::voice::draw_accent_glow(ui.p, ui.p.area(), r, c.accent, st.pal.dark, st.voice_glow, energy);
        }
        a.cut_top(12.0);
    }
    a.cut_bottom(PAD);
    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(12.0);
    let mut buttons: Vec<(char, &str, Kind, Act)> = vec![];
    match (st.ask_view, chat) {
        (AskView::Talk, Some(chat)) => {
            if chat.turns.is_empty() {
                let way = if chat.tool.local() {
                    tr("{} answers on this PC, and your question stays here.")
                } else {
                    tr("Your question goes to {} with your own account. It cannot see your files or change anything.")
                };
                ui.para(&way.replace("{}", chat.who().name()), a.inset(SIDE, 0.0), 13.0, c.dim);
            } else {
                ui.out.body = Some((a, chat_height(ui.p.shared(), chat, a.w - 2.0 * SIDE)));
            }
            // On the right, out of the way of what is needed more often.
            if !st.talks.all.is_empty() {
                ui.icon_button(foot.cut_right(38.0).center(34.0, 34.0), g::HISTORY, tr("Earlier questions"), Act::AskPast).tip = Some(tr("Earlier questions").into());
            }
            if chat.stage == Asked::Ready && !chat.turns.is_empty() {
                ui.icon_button(foot.cut_right(38.0).center(34.0, 34.0), g::ADD, tr("New question"), Act::AskNew).tip = Some(tr("New question").into());
            }
            match &chat.stage {
                Asked::Busy(_) => buttons.push((g::STOP, tr("Stop"), Kind::Normal, Act::AskStop)),
                Asked::Failed(Why::SignedOut) => {
                    if !chat.tool.login().is_empty() {
                        buttons.push((g::PERSON, tr("Sign in"), Kind::Primary, Act::AskLogin(chat.tool)));
                    }
                    buttons.push((g::RESTART, tr("Ask again"), Kind::Normal, Act::AskAgain));
                }
                Asked::Failed(Why::Terms) => buttons.push((g::SEND, tr("Send it"), Kind::Primary, Act::AskAgain)),
                Asked::Failed(Why::Gone) => {
                    buttons.push((g::SETTINGS, tr("Settings"), Kind::Primary, Act::Open(What::Settings(Page::Ai))));
                    buttons.push((g::RESTART, tr("Ask again"), Kind::Normal, Act::AskAgain));
                }
                Asked::Failed(_) => buttons.push((g::RESTART, tr("Ask again"), Kind::Primary, Act::AskAgain)),
                Asked::Ready if !chat.turns.is_empty() => buttons.push((g::COPY, tr("Copy"), Kind::Normal, Act::AskCopy)),
                Asked::Ready => {}
            }
        }
        (AskView::Past, _) => {
            let n = past(st).len();
            if n == 0 {
                let nothing = if st.talks.all.is_empty() { tr("Nothing asked yet") } else { tr("Nothing found") };
                ui.empty(a, g::HISTORY, nothing, tr("Answers are kept on this PC only"));
            } else {
                ui.out.body = Some((a, n as f32 * ROW));
            }
        }
        _ => {
            who(ui, a);
            if st.ai.is_empty() {
                buttons.push((g::RESTART, tr("Look again"), Kind::Normal, Act::AskLook));
            } else {
                buttons.push((g::SETTINGS, tr("Settings"), Kind::Normal, Act::Open(What::Settings(Page::Ai))));
            }
        }
    }
    buttons.push((g::SEARCH, tr("Back to the search"), Kind::Quiet, Act::AskLeave));
    for (gl, l, kind, act) in buttons {
        let w = ui.p.measure(l, 13.0, 600) + 54.0;
        ui.button(foot.cut_left(w), Some(gl), l, kind, act);
        foot.cut_left(8.0);
    }
    if let (AskView::Talk, Some(chat)) = (st.ask_view, chat) {
        let label = match st.warm_status {
            WarmStatus::Warm(t) if t == chat.tool => format!("{} · {}", tr("Warm"), chat.who().name()),
            WarmStatus::PausedInGame if st.cfg.search.warm && chat.tool.supports_warm() => format!("{} · {}", tr("Paused in game"), chat.who().name()),
            _ => chat.who().name().to_string(),
        };
        ui.right(&label, foot.inset(SIDE, 0.0), 11.5, 400, c.faint);
    }
}
/// Number of rows shown in `AskView::Who` (installed CLIs, or the 3 one-click installable cloud CLIs when none are installed).
fn who_count(st: &State) -> usize {
    let n = st.answerers().len();
    if n == 0 {
        3
    } else {
        n
    }
}
/// The user says who is to answer, or installs an AI CLI in one click.
fn who(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let none = st.ai.is_empty();
    let (title, sub) = if none {
        (tr("Set up an AI assistant"), tr("Install once for fast inline answers right inside Smoove."))
    } else {
        (tr("Who should answer?"), tr("From now on, too. The settings can change it."))
    };
    let mut head = a.cut_top(WHO_HEAD).inset(SIDE, 0.0);
    ui.text(title, head.cut_top(24.0), 15.0, 600, c.text);
    ui.text(sub, head.cut_top(18.0), 12.5, 400, c.dim);
    ui.out.body = Some((a, who_count(st) as f32 * WHO));
}
fn who_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let clis = st.answerers();
    let mut a = ui.p.area();
    if clis.is_empty() {
        for (i, t) in [Tool::Codex, Tool::Claude, Tool::Gemini].into_iter().enumerate() {
            let q = a.cut_top(WHO).inset(0.0, 2.0);
            let on = i == st.selected;
            if on {
                ui.out.ring = Some((q, 13.0));
            }
            let label = match t {
                Tool::Gemini => "Antigravity (agy)",
                _ => t.name(),
            };
            ui.spot(q, label, 13.0, Act::AskInstall(t)).role = Role::Radio(on);
            let mut r = q.inset(12.0, 0.0);
            letter(ui.p, &ui.c, label, r.cut_left(32.0).center(32.0, 32.0));
            r.cut_left(12.0);
            let side = if st.ai_setup.contains_key(&t) { tr("Installing…") } else { tr("Install & sign in") };
            let n = (ui.p.measure(side, 12.5, 600) + 6.0).min(r.w * 0.45);
            ui.right(side, r.cut_right(n), 12.5, 600, c.accent);
            r.cut_right(8.0);
            ui.text(label, rect(r.x, r.y + 6.0, r.w, 20.0), 13.5, 600, c.text);
            let sub = tr("Installs {} and opens sign-in for inline answers").replace("{}", t.product());
            ui.text(&sub, rect(r.x, r.y + 25.0, r.w, 17.0), 12.0, 400, c.dim);
        }
        return;
    }
    for (i, w) in clis.iter().enumerate() {
        let q = a.cut_top(WHO).inset(0.0, 2.0);
        let on = i == st.selected;
        if on {
            ui.out.ring = Some((q, 13.0));
        }
        let t = w.tool;
        ui.spot(q, w.name(), 13.0, Act::AskChoose(w.clone())).role = Role::Radio(on);
        let mut r = q.inset(12.0, 0.0);
        letter(ui.p, &ui.c, w.name(), r.cut_left(32.0).center(32.0, 32.0));
        r.cut_left(12.0);
        let side = st.command_of(w);
        let n = (ui.p.measure(&side, 12.5, 600) + 6.0).min(r.w * 0.45);
        ui.right(&side, r.cut_right(n), 12.5, 600, c.faint);
        r.cut_right(8.0);
        ui.text(w.name(), rect(r.x, r.y + 6.0, r.w, 20.0), 13.5, 600, c.text);
        let how = if w.model.is_empty() { how(t) } else { format!("{} · {}", how(t), t.name()) };
        ui.text(&how, rect(r.x, r.y + 25.0, r.w, 17.0), 12.0, 400, c.dim);
    }
}
/// Where the answer comes from.
pub fn how(t: Tool) -> String {
    if t.local() {
        tr("On this PC (beta)").into()
    } else {
        tr("With your account in {}").replace("{}", t.product())
    }
}
/// When something was asked: today only the time.
fn when(st: &State, at: i64) -> String {
    let t = smooth_platform::util::to_local(at);
    if Date::of(t) == st.today() {
        st.clock(minutes(t))
    } else {
        long_date(Date::of(t))
    }
}
fn past_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for (i, t) in past(st).into_iter().enumerate() {
        let q = a.cut_top(ROW).inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let mut r = q;
        let bin = r.cut_right(38.0).center(32.0, 32.0);
        let pin = r.cut_right(38.0).center(32.0, 32.0);
        let asked = t.turns.first().map_or("", |turn| turn.question.as_str());
        let s = ui.spot(r, asked, 13.0, Act::AskTalk(t.id));
        s.role = Role::Radio(i == st.selected);
        s.alt = Act::Open(What::Menu(Menu::Talk(t.id)));
        let (pin_gl, pin_lbl, pin_col) = if t.pinned { (g::UNPIN, tr("Unpin"), c.accent) } else { (g::PIN, tr("Pin"), c.dim) };
        ui.p.icon(pin_gl, pin, 14.0, pin_col);
        ui.spot(pin, pin_lbl, pin.h / 2.0, Act::AskPin(t.id)).tip = Some(pin_lbl.into());
        ui.icon_button(bin, g::DELETE, tr("Delete"), Act::AskForget(t.id)).detail = asked.to_string();
        let r = r.inset(12.0, 0.0);
        ui.text(asked, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
        let n = plural(t.turns.len() as u64, "question", "questions", ["question", "questions"]);
        ui.text(&format!("{} · {n} · {}", t.who().name(), when(st, t.at)), rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
    }
}
/// One of the texts of the chat, as it is shown.
pub fn said(st: &State, t: Said) -> Option<std::borrow::Cow<'_, str>> {
    let chat = st.chat.as_ref().filter(|c| c.session_id == t.chat && t.turn < c.turns.len())?;
    Some(if t.question { (&chat.turns[t.turn].question).into() } else { under(chat, t.turn).1 })
}
/// How large its letters are.
pub fn size_of(t: Said) -> f32 {
    if t.question {
        ASKED
    } else {
        SAID
    }
}
/// What is marked in the chat; `None` when nothing is.
pub fn marked(st: &State) -> Option<String> {
    let (t, a, b) = st.ask_mark?;
    let s: String = said(st, t)?.chars().skip(a.min(b)).take(a.abs_diff(b)).collect();
    (!s.is_empty()).then_some(s)
}
/// A text that can be marked. Returns how high it is.
fn readable(ui: &mut Ui, a: Rect, t: Said, text: &str, size: f32, color: smooth_core::color::Color) -> f32 {
    if let Some((_, from, to)) = ui.st.ask_mark.filter(|m| m.0 == t) {
        let n = text.chars().count();
        let (from, to) = (from.min(to).min(n), from.max(to).min(n));
        if from != to {
            for m in ui.p.shared().marks_in(text, size, 400, a.w, (from, to)) {
                ui.p.fill(m.offset(a.x, a.y), 3.0, ui.c.accent.alpha(0.35));
            }
        }
    }
    let h = ui.para(text, a, size, color);
    if text.trim().is_empty() {
        return h;
    }
    let s = ui.spot(rect(a.x, a.y, a.w, h), text, 0.0, Act::AskText(t));
    (s.role, s.glow, s.alt) = (Role::Text, None, Act::Open(What::Menu(Menu::Said(t))));
    h
}
fn chat_body(ui: &mut Ui, chat: &Chat) {
    let c = ui.c;
    let mut a = ui.p.area().inset(SIDE, 0.0);
    for i in (0..chat.turns.len()).rev() {
        let id = |question| Said { chat: chat.session_id, turn: i, question };
        a.cut_top(readable(ui, a, id(true), &chat.turns[i].question, ASKED, c.dim) + NEAR);
        let (title, text) = under(chat, i);
        if let Some(t) = title {
            ui.text(&t, a.cut_top(24.0), SAID, 600, c.text);
        }
        let soft = chat.stage != Asked::Ready && i + 1 == chat.turns.len() && chat.turns[i].answer.is_empty();
        // That it is still thinking is nothing to copy.
        let h = if soft { ui.para(&text, a, SAID, c.dim) } else { readable(ui, a, id(false), &text, SAID, c.text) };
        a.cut_top(h);
        if i > 0 {
            let gap = a.cut_top(FAR);
            ui.p.fill(rect(gap.x, gap.cy().round(), gap.w, 1.0), 0.0, c.line);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    let ask = st.answers_usually().map_or(tr("Ask an AI").to_string(), |w| tr("Ask {}").replace("{}", w.name()));
    let admin = st.results.get(st.selected).is_some_and(|h| h.more.iter().any(|m| matches!(m.2, Act::Admin(_))));
    let other = if st.enter_asks() { tr("Search the web") } else { &ask };
    let mut hints = vec![(tr("Enter"), tr("Open")), (tr("Shift + Enter"), other)];
    if admin {
        hints.push(("Ctrl + Enter", tr("As administrator")));
    }
    hints.extend([("Tab", tr("Complete")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close")), ("Ctrl + 1…4", tr("Filter"))]);
    for (key, what) in hints {
        // Whatever has no room is left out.
        if ui.p.measure(key, 11.0, 600) + ui.p.measure(what, 11.5, 400) + 37.0 > foot.w {
            break;
        }
        let w = ui.p.measure(tr(key), 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(tr(key), k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, if st.finding { tr("Looking…") } else { tr("Nothing found") }, st.draft(Field::Search));
        return;
    }
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    // On a small screen not all of them have room: those around the chosen one.
    let fit = ((a.h + 1.0) / ROW).max(1.0) as usize;
    for (i, h) in st.results.iter().take(ROWS).enumerate().skip((st.selected + 1).saturating_sub(fit)).take(fit) {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) if crate::search::is_file_hit(h) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        if crate::search::is_file_hit(h) {
            if let IconRef::File(p) = &h.icon {
                s.take = Some(Take::File(p.clone()));
            }
        } else if let Act::Launch(id) = &h.act {
            s.take = Some(Take::App(id.clone()));
        }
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
    let file = crate::search::is_file_hit(h);
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) if file => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    let does = if matches!(h.act, Act::Ask(..) | Act::AskUsual(_)) { tr("Ask") } else { tr("Open") };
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
