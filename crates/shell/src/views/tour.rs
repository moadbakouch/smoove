//! What is new, and what is easy to miss. It opens once after a big update and at the end of the first run, and can be
//! seen again from the settings.
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::release::TOUR_VERSION;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const SIZE: (f32, f32) = (600.0, 470.0);
pub const STEPS: u8 = 5;

/// The version it is about, as people say it.
pub fn version() -> String {
    format!("{}.{}", TOUR_VERSION.0, TOUR_VERSION.1)
}

pub fn draw(ui: &mut Ui, step: u8) {
    let step = step.min(STEPS - 1);
    let c = ui.c;
    let mut a = ui.p.area().inset(30.0, 26.0);

    // Top row: version badge on the left, Skip always visible on the right.
    let mut top = a.cut_top(28.0);
    let skip_lbl = tr("Skip");
    let skip_w = ui.p.measure(skip_lbl, 12.5, 600) + 24.0;
    ui.button(top.cut_right(skip_w), None, skip_lbl, Kind::Quiet, Act::TourSkip);

    let pill_lbl = tr("What's new in {}").replace("{}", &version());
    let pill_w = ui.p.measure(&pill_lbl, 11.5, 600) + 20.0;
    let badge_r = top.cut_left(pill_w).center(pill_w, 24.0);
    ui.p.fill(badge_r, 12.0, c.accent.alpha(0.16));
    ui.center(&pill_lbl, badge_r, 11.5, 600, c.accent);
    a.cut_top(12.0);

    // Bottom navigation footer: clickable step dots on left, Back + Next/Done on right.
    let mut foot = a.cut_bottom(38.0);
    a.cut_bottom(12.0);
    let mut dx = foot.x;
    for i in 0..STEPS {
        let on = i == step;
        let w = if on { 22.0 } else { 8.0 };
        let dot_r = rect(dx, foot.cy() - 4.0, w, 8.0);
        ui.p.fill(dot_r, 4.0, if on { c.accent } else { c.track });
        let hit = rect(dx - 3.0, foot.y + 4.0, w + 6.0, foot.h - 8.0);
        let lbl = tr("Step {}").replace("{}", &(i + 1).to_string());
        let s = ui.spot(hit, &lbl, 8.0, Act::Open(What::Tour(i)));
        s.role = Role::Radio(on);
        s.glow = Some(8.0);
        dx += w + 7.0;
    }

    let next_lbl = match step {
        0 => tr("Start tour"),
        s if s + 1 >= STEPS => tr("Finish"),
        _ => tr("Next"),
    };
    let next_w = (ui.p.measure(next_lbl, 13.0, 600) + 36.0).max(116.0);
    let next_act = if step + 1 < STEPS { Act::Open(What::Tour(step + 1)) } else { Act::TourSkip };
    ui.button(foot.cut_right(next_w), None, next_lbl, Kind::Primary, next_act);
    if step > 0 {
        foot.cut_right(8.0);
        let back_w = (ui.p.measure(tr("Back"), 13.0, 600) + 28.0).max(84.0);
        ui.button(foot.cut_right(back_w), None, tr("Back"), Kind::Normal, Act::Open(What::Tour(step - 1)));
    }

    match step {
        0 => draw_overview(ui, a),
        1 => draw_ask(ui, a),
        2 => draw_bar(ui, a),
        3 => draw_hidden(ui, a),
        _ => draw_ready(ui, a),
    }
}

fn draw_overview(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    let mut hero = a.cut_top(52.0);
    mark(ui, hero.cut_left(44.0).center(42.0, 42.0));
    hero.cut_left(14.0);
    ui.text(&tr("Welcome to Smoove {}").replace("{}", &version()), rect(hero.x, hero.y, hero.w, 28.0), 22.0, 600, c.text);
    ui.text(tr("What is new, and what is easy to miss. It takes a minute."), rect(hero.x, hero.y + 29.0, hero.w, 20.0), 13.0, 400, c.dim);
    a.cut_top(18.0);

    let cards = [
        (g::SEND, tr("Ask an AI right in the search"), tr("Type a question, press Shift + Enter, and go on asking."), 1),
        (g::APPS, tr("A bar you shape by hand"), tr("Resize pills by their edges, and drag apps out of the box behind the dots."), 2),
        (g::STAR, tr("Tricks that are easy to miss"), tr("Volume by scrolling, windows by typing, and more that no button tells you about."), 3),
    ];
    for (glyph, title, desc, to) in cards {
        let r = a.cut_top(76.0).inset(0.0, 4.0);
        ui.card(r);
        ui.spot(r, title, 16.0, Act::Open(What::Tour(to)));
        let mut q = r.inset(14.0, 10.0);
        let ico = q.cut_left(38.0).center(38.0, 38.0);
        ui.p.fill(ico, 11.0, c.accent.alpha(0.15));
        ui.p.icon(glyph, ico, 17.0, c.accent);
        q.cut_left(14.0);
        ui.p.icon(g::RIGHT, q.cut_right(18.0).center(16.0, 16.0), 12.0, c.faint);
        ui.text(title, rect(q.x, q.y - 1.0, q.w, 20.0), 14.0, 600, c.text);
        ui.para(desc, rect(q.x, q.y + 19.0, q.w, 34.0), 12.0, c.dim);
    }
}

fn draw_ask(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    title_block(ui, &mut a, tr("Ask an AI right in the search"), tr("Codex, Claude Code and Gemini answer with the account you have there. Ollama and LM Studio answer on this PC (beta)."));

    // The search with a question in it, and the answer below.
    let art = a.cut_top(142.0);
    ui.card(art);
    let mut inner = art.inset(14.0, 12.0);
    let left = inner.cut_left(246.0);
    let field = rect(left.x, left.y, left.w, 28.0);
    ui.p.fill(field, 9.0, c.raised);
    ui.p.stroke(field, 9.0, 1.0, c.accent.alpha(0.6));
    ui.p.icon(g::SEARCH, rect(field.x + 7.0, field.y + 6.0, 16.0, 16.0), 11.0, c.accent);
    ui.text(tr("Why is the sky blue?"), rect(field.x + 28.0, field.y, field.w - 34.0, field.h), 11.5, 400, c.text);
    for (i, (key, does, on)) in [("↵", tr("Search the web"), false), ("Shift + ↵", tr("Ask the AI"), true)].into_iter().enumerate() {
        let r = rect(left.x, field.bottom() + 6.0 + i as f32 * 26.0, left.w, 24.0);
        if on {
            ui.p.fill(r, 7.0, c.accent.alpha(0.18));
        }
        let w = ui.p.measure(key, 10.0, 600) + 14.0;
        let cap = rect(r.right() - w - 5.0, r.y + 4.0, w, 16.0);
        ui.p.fill(cap, 5.0, c.track);
        ui.center(key, cap, 10.0, 600, c.dim);
        ui.text(does, rect(r.x + 9.0, r.y, r.w - w - 20.0, r.h), 11.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
    }
    for (i, w) in [226.0, 168.0].into_iter().enumerate() {
        ui.p.fill(rect(left.x + 9.0, left.bottom() - 20.0 + i as f32 * 11.0, w, 5.0), 2.5, c.track);
    }
    inner.cut_left(16.0);
    bullets(ui, inner, &[(g::SEND, tr("Go on asking about an answer")), (g::CLOCK, tr("Earlier questions are kept on this PC only")), (g::TERMINAL, tr("Or pick one: /codex, /claude, /gemini"))]);

    a.cut_top(14.0);
    let mut row = a.cut_top(38.0);
    action(ui, &mut row, g::SETTINGS, tr("Choose who answers"), Kind::Primary, Act::Open(What::Settings(Page::Ask)));
    action(ui, &mut row, g::SEARCH, tr("Open the search"), Kind::Normal, Act::Open(What::Start));
}

fn draw_bar(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    title_block(ui, &mut a, tr("A bar you shape by hand"), tr("Everything here works with the mouse, right on the bar."));

    // The app pill with its edges, and the box behind the dots above it.
    let art = a.cut_top(142.0);
    ui.card(art);
    let mut inner = art.inset(14.0, 12.0);
    let left = inner.cut_left(246.0);
    let app = |r: Rect, glyph: char, on: bool| {
        ui.p.fill(r, 8.0, if on { c.accent } else { c.track });
        ui.p.icon(glyph, r, 13.0, if on { c.on_accent } else { c.text });
    };
    let boxed = rect(left.right() - 124.0, left.y, 124.0, 44.0);
    ui.p.fill(boxed, 14.0, c.raised);
    ui.p.stroke(boxed, 14.0, 1.0, c.line);
    for (i, gl) in [g::GAME, g::CODE, g::CAMERA].into_iter().enumerate() {
        app(rect(boxed.x + 11.0 + i as f32 * 36.0, boxed.y + 8.0, 28.0, 28.0), gl, false);
    }
    // One of them on its way down.
    app(rect(left.x + 86.0, left.y + 38.0, 28.0, 28.0), g::MUSIC, true);
    let pill = rect(left.x + 14.0, left.bottom() - 44.0, left.w - 28.0, 44.0);
    ui.p.fill(pill, 22.0, c.raised);
    ui.p.stroke(pill, 22.0, 1.0, c.line);
    for (i, gl) in [Some(g::GLOBE), None, Some(g::FOLDER), Some(g::CALC), Some(g::MORE)].into_iter().enumerate() {
        let r = rect(pill.x + 19.0 + i as f32 * 38.0, pill.y + 8.0, 28.0, 28.0);
        match gl {
            Some(gl) => app(r, gl, false),
            None => ui.p.stroke(r, 8.0, 1.0, c.accent.alpha(0.7)),
        }
    }
    for x in [pill.x, pill.right()] {
        ui.p.fill(rect(x - 2.0, pill.cy() - 11.0, 4.0, 22.0), 2.0, c.accent);
    }
    inner.cut_left(16.0);
    bullets(
        ui,
        inner,
        &[
            (g::DOCK, tr("Pull an edge of the app pill or the main pill to resize it")),
            (g::MORE, tr("Drag apps between the bar and the box behind the dots")),
            (g::SWITCH, tr("Right click a pill, like memory, to turn it into another")),
        ],
    );

    a.cut_top(14.0);
    let mut row = a.cut_top(38.0);
    action(ui, &mut row, g::APPS, tr("Apps on the bar"), Kind::Primary, Act::Open(What::Settings(Page::Apps)));
    action(ui, &mut row, g::BRUSH, tr("Colours, size and motion"), Kind::Normal, Act::Open(What::Settings(Page::Look)));
}

fn draw_hidden(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    title_block(ui, &mut a, tr("Tricks that are easy to miss"), tr("No button tells you about these."));
    let tips = [
        (g::VOLUME[3], tr("Scroll over an app"), tr("changes the volume of that app alone")),
        (g::ADD, tr("Middle click an app"), tr("opens a new window of it")),
        (g::PAUSE, tr("Point at a running app"), tr("to pause it, mute it or close it")),
        (g::KEYBOARD, tr("Win + 1 to 9"), tr("opens that app on the bar")),
        (g::WINDOW, tr("Type during Alt + Tab"), tr("to find a window; Del closes it")),
        (g::CAMERA, tr("Drag a new screenshot"), tr("out of the pill, straight into a chat")),
        (g::MUSIC, tr("Click the cover in the pill"), tr("to get to the app that plays")),
        (g::SCREEN, tr("The bottom right corner"), tr("shows the desktop, and brings all back")),
    ];
    let (w, h) = ((a.w - 10.0) / 2.0, (a.h / 4.0).min(66.0));
    for (i, (glyph, title, sub)) in tips.into_iter().enumerate() {
        let r = rect(a.x + (i % 2) as f32 * (w + 10.0), a.y + (i / 2) as f32 * h, w, h - 8.0);
        ui.card(r);
        let mut q = r.inset(12.0, 0.0);
        ui.p.icon(glyph, q.cut_left(22.0).center(20.0, 20.0), 15.0, c.accent);
        q.cut_left(10.0);
        ui.text(title, rect(q.x, q.cy() - 19.0, q.w, 19.0), 13.0, 600, c.text);
        ui.text(sub, rect(q.x, q.cy(), q.w, 18.0), 11.5, 400, c.dim);
    }
}

fn draw_ready(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    title_block(ui, &mut a, tr("Folders and workspaces"), tr("Two pills that not everybody needs. Switch on what you want on your bar."));

    let folders_on = st.cfg.bar.order.contains(&Island::Folders);
    let spaces_on = st.cfg.bar.order.contains(&Island::Spaces);
    let rows: [(char, &str, &str, bool, Act); 2] = [
        (
            g::FOLDER,
            tr("App folders"),
            tr("Your games, apps and links in a menu on the bar"),
            folders_on,
            Act::Set(Rc::new(move |cfg| {
                if cfg.bar.order.contains(&Island::Folders) {
                    cfg.bar.order.retain(|i| *i != Island::Folders);
                } else {
                    let pos = cfg.bar.order.iter().position(|i| *i == Island::Apps).map_or(cfg.bar.order.len(), |i| i + 1);
                    cfg.bar.order.insert(pos, Island::Folders);
                }
            })),
        ),
        (
            g::SPACES,
            tr("Workspaces"),
            tr("Save which windows are open and where, and bring them back"),
            spaces_on,
            Act::Set(Rc::new(move |cfg| {
                if cfg.bar.order.contains(&Island::Spaces) {
                    cfg.bar.order.retain(|i| *i != Island::Spaces);
                } else {
                    cfg.bar.order.push(Island::Spaces);
                }
            })),
        ),
    ];

    for (glyph, title, sub, on, act) in rows {
        let r = a.cut_top(62.0).inset(0.0, 4.0);
        ui.card(r);
        let pad = 14.0;
        let mut q = r.inset(pad, 0.0);
        ui.p.icon(glyph, q.cut_left(24.0).center(20.0, 20.0), 16.0, if on { c.accent } else { c.dim });
        q.cut_left(12.0);
        ui.text(title, rect(q.x, q.y + 8.0, q.w - 60.0, 20.0), 13.5, 600, c.text);
        ui.text(sub, rect(q.x, q.y + 28.0, q.w - 60.0, 18.0), 12.0, 400, c.dim);
        ui.toggle(r, pad, 16.0, on, title, act);
    }

    a.cut_top(12.0);
    let mut row = a.cut_top(38.0);
    action(ui, &mut row, g::FOLDER, tr("Open App folders"), Kind::Normal, Act::TourTryFolders);
    action(ui, &mut row, g::SPACES, tr("Open Workspaces"), Kind::Normal, Act::Open(What::Widget(Island::Spaces)));

    a.cut_top(16.0);
    ui.para(tr("You can see this tour again under Settings → About."), a, 12.0, c.faint);
}

/// A button as wide as its words, at the left of what is left of the row.
fn action(ui: &mut Ui, row: &mut Rect, glyph: char, label: &str, kind: Kind, act: Act) {
    let w = ui.p.measure(label, 13.0, 600) + 54.0;
    ui.button(row.cut_left(w), Some(glyph), label, kind, act);
    row.cut_left(10.0);
}

fn title_block(ui: &mut Ui, a: &mut Rect, title: &str, sub: &str) {
    ui.text(title, a.cut_top(32.0), 21.0, 600, ui.c.text);
    let h = ui.para(sub, *a, 13.0, ui.c.dim);
    a.cut_top(h + 14.0);
}

fn bullets(ui: &Ui, mut r: Rect, items: &[(char, &str)]) {
    let c = ui.c;
    let step_h = (r.h / items.len().max(1) as f32).min(38.0);
    for &(glyph, text) in items {
        let mut row = r.cut_top(step_h);
        ui.p.icon(glyph, rect(row.x, row.y + 3.0, 18.0, 18.0), 13.0, c.accent);
        row.cut_left(24.0);
        ui.para(text, rect(row.x, row.y + 1.0, row.w, row.h), 12.0, c.text);
    }
}
