//! Notifications in the top right corner, with full interactive replies, buttons, and previews.
use super::notes::draw_interactive;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::toast::ToastInput;

pub const W: f32 = 348.0;
pub const RADIUS: f32 = 18.0;
pub const MARGIN_X: f32 = 16.0;
pub const MARGIN_TOP: f32 = 16.0;
pub const GAP: f32 = 10.0;

const PAD_X: f32 = 13.0;
const PAD_Y: f32 = 10.0;
const ICON: f32 = 34.0;
/// A picture from a film, in the place of the icon.
const FILM: (f32, f32) = (92.0, 52.0);
const ICON_GAP: f32 = 11.0;
const CLOSE: f32 = 24.0;
const MIN_H: f32 = 62.0;
const HERO_H: f32 = 90.0;
const INPUT_H: f32 = 32.0;
const PICK_H: f32 = 26.0;
const BTN_H: f32 = 30.0;
const PROG_H: f32 = 38.0;
/// Smoove's own buttons below the text, with the space above them.
const ANSWER: f32 = 30.0;
const ANSWERS: f32 = ANSWER + 10.0;

struct Metrics {
    icon: (f32, f32),
    has_app: bool,
    app_h: f32,
    title_h: f32,
    body_h: f32,
    head_h: f32,
    extra_h: f32,
    answers: Vec<(&'static str, Act)>,
    total_h: f32,
}

fn clean_body(body: &str) -> String {
    body.trim().replace("\r\n", "\n")
}

fn interactive_height(n: &smooth_core::notes::NoteItem) -> f32 {
    let mut h = 0.0;
    if n.hero.is_some() {
        h += 8.0 + HERO_H;
    }
    if n.progress.is_some() {
        h += 8.0 + PROG_H;
    }
    for inp in &n.inputs {
        match inp {
            ToastInput::Text { title, .. } => {
                h += 8.0 + if title.is_empty() { 0.0 } else { 16.0 } + INPUT_H;
            }
            ToastInput::Selection { title, options, .. } if !options.is_empty() => {
                h += 8.0 + if title.is_empty() { 0.0 } else { 16.0 } + PICK_H;
            }
            _ => {}
        }
    }
    let btns = n.standalone_actions();
    if !btns.is_empty() {
        let rows = btns.len().div_ceil(3);
        h += 8.0 + rows as f32 * BTN_H + (rows.saturating_sub(1)) as f32 * 6.0;
    }
    h
}

fn measure(st: &State, sh: &Shared, seq: u64) -> Option<Metrics> {
    let t = st.toast_by_seq(seq)?;
    let n = &t.note;
    let answers = st.answers(t);
    let clip = matches!(t.to, To::Clip(_));
    let icon = if clip { FILM } else { (ICON, ICON) };
    let body_w = W - PAD_X - icon.0 - ICON_GAP - PAD_X;
    let has_app = !clip && !n.app.is_empty() && !n.title.is_empty() && n.app != n.title;
    let app_h = if has_app { 16.0 } else { 0.0 };
    let title_h = 20.0;
    let body = clean_body(&n.body);
    let max_body = match t.to {
        To::Try => 90.0,
        _ if has_app => 38.0,
        _ => 52.0,
    };
    let body_h = if body.is_empty() { 0.0 } else { sh.measure(&body, 12.5, 400, Some(body_w)).1.clamp(18.0, max_body) };
    let gap = if body_h > 0.0 { 2.0 } else { 0.0 };
    let content_h = app_h + title_h + gap + body_h + if n.attribution.is_empty() { 0.0 } else { 15.0 };
    let head_h = content_h.max(icon.1);
    let extra_h = if answers.is_empty() { interactive_height(n) } else { 0.0 };
    let total_h = (PAD_Y * 2.0 + head_h + extra_h).max(MIN_H).ceil() + if answers.is_empty() { 0.0 } else { ANSWERS };
    Some(Metrics { icon, has_app, app_h, title_h, body_h, head_h, extra_h, answers, total_h })
}

pub fn size(st: &State, sh: &Shared, seq: u64) -> (f32, f32) {
    let h = measure(st, sh, seq).map_or(MIN_H, |m| m.total_h);
    (W, h)
}

pub fn draw(ui: &mut Ui, seq: u64) {
    let st = ui.st;
    let Some(t) = st.toast_by_seq(seq) else { return };
    let n = &t.note;
    let Some(m) = measure(st, ui.p.shared(), seq) else { return };
    let (c, mut a) = (ui.c, ui.p.area());

    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let body = clean_body(&n.body);
    let label = if n.app.is_empty() || n.app == *title { format!("{title}. {body}") } else { format!("{}: {title}. {body}", n.app) };
    let s = ui.spot(a, &label, RADIUS, Act::ToastOpen(seq));
    s.alt = if n.uid != 0 { Act::Open(What::Menu(Menu::Note(n.uid))) } else { Act::ToastDismiss(seq) };

    // Skipping is not what the card asks for.
    let waits = t.to == To::Try && st.trying.as_ref().is_some_and(|t| !t.done);
    if !m.answers.is_empty() {
        let mut row = a.cut_bottom(ANSWERS);
        row = rect(row.x + PAD_X, row.y, row.w - 2.0 * PAD_X, ANSWER);
        if let Some((v, label)) = st.progress(t) {
            ui.progress(row, v, label);
        } else {
            let cells = row.columns(m.answers.len(), 8.0);
            for (i, ((label, act), r)) in m.answers.into_iter().zip(cells).enumerate() {
                ui.button(r, None, label, if i == 0 && !waits { Kind::Primary } else { Kind::Normal }, act);
            }
        }
    }

    let mut inner = a.inset(PAD_X, PAD_Y);
    let head_area = if m.extra_h > 0.0 { inner.cut_top(m.head_h) } else { inner };

    let icon_r = rect(head_area.x, head_area.cy() - m.icon.1 / 2.0, m.icon.0, m.icon.1);
    match smooth_core::color::Color::parse(&n.body) {
        _ if matches!(t.to, To::Clip(_)) => {
            if let To::Clip(p) = &t.to {
                ui.film(p, icon_r, 10.0);
                // The film can be dragged away by its picture.
                let s = ui.spot(icon_r, &label, 10.0, Act::ToastOpen(seq));
                (s.alt, s.take) = (Act::ToastDismiss(seq), Some(Take::File(p.clone())));
            }
        }
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, icon_r),
        Some(picked) => ui.p.fill(icon_r.center(34.0, 34.0), 10.0, picked),
        None if n.app == smooth_core::APP => super::welcome::mark(ui, icon_r.center(30.0, 30.0)),
        None => {
            ui.p.fill(icon_r, 11.0, c.track);
            ui.p.icon(g::BELL, icon_r, 18.0, c.dim);
        }
    }

    let tx = head_area.x + m.icon.0 + ICON_GAP;
    let body_w = head_area.right() - tx;
    let top_w = (body_w - CLOSE - 4.0).max(80.0);
    let content_h = m.app_h + m.title_h + if m.body_h > 0.0 { 2.0 + m.body_h } else { 0.0 } + if n.attribution.is_empty() { 0.0 } else { 15.0 };
    let mut y = (head_area.cy() - content_h / 2.0).max(head_area.y);

    if m.has_app {
        ui.text(&n.app, rect(tx, y, top_w, m.app_h), 11.5, 600, c.faint);
        y += m.app_h;
    }
    ui.text(title, rect(tx, y, top_w, m.title_h), 13.5, 600, c.text);
    y += m.title_h;

    if !body.is_empty() && m.body_h > 0.0 {
        y += 2.0;
        let br = rect(tx, y, body_w, (head_area.bottom() - y).max(18.0));
        ui.p.text(&body, br, TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
        y += m.body_h;
    }
    if !n.attribution.is_empty() {
        ui.text(&n.attribution, rect(tx, y, body_w, 15.0), 11.0, 400, c.faint);
    }

    if m.extra_h > 0.0 {
        draw_interactive(ui, n, &mut inner, HERO_H);
    }

    // After the card, so that it gets the click.
    let close_r = rect(a.right() - PAD_X - CLOSE + 4.0, a.y + PAD_Y - 4.0, CLOSE, CLOSE);
    ui.icon_button(close_r, g::CLOSE, tr("Hide banner"), Act::ToastDismiss(seq));
}
