//! The notification centre and shared interactive notification card renderer.
use super::home::ago;
use crate::icons::HERO;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::config::NotesSort;
use smooth_core::i18n::tr;
use smooth_core::notes::NoteItem;
use smooth_core::toast::{ButtonStyle, ToastInput};
use smooth_core::{rect, Rect};
use std::rc::Rc;

const W: f32 = 404.0;
const PAD: f32 = 18.0;
const HEAD: f32 = 38.0;
const SORT_H: f32 = 32.0;
/// The button below the list, which does not scroll with it.
const FOOT: f32 = 40.0;
const GROUP_HEAD: f32 = 32.0;
const CARD_GAP: f32 = 8.0;
const GROUP_GAP: f32 = 10.0;
const HERO_H: f32 = 108.0;
const INPUT_H: f32 = 32.0;
const PICK_H: f32 = 26.0;
const BTN_H: f32 = 30.0;
const PROG_H: f32 = 38.0;

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let body = if st.notes.is_empty() {
        if st.notes_denied {
            166.0
        } else {
            132.0
        }
    } else {
        let list_w = W - 2.0 * PAD;
        (SORT_H + 10.0 + list_height(st, sh, list_w) + FOOT).min(540.0)
    };
    (W, (PAD + HEAD + 12.0 + body + PAD).min(ctx.h - 80.0))
}

/// Height of one interactive notification card at `width`.
pub fn card_height(st: &State, sh: &Shared, n: &NoteItem, width: f32, show_app: bool) -> f32 {
    let inner_w = (width - 20.0).max(120.0);
    let text_w = (inner_w - 34.0 - 10.0).max(80.0);
    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let has_app = show_app && !n.app.is_empty() && n.app != *title;
    let body = n.body.trim().replace("\r\n", "\n");

    let mut top_h = if has_app { 15.0 } else { 0.0 } + 19.0;
    if !body.is_empty() {
        let bh = sh.measure(&body, 12.0, 400, Some(text_w)).1.clamp(17.0, 52.0);
        top_h += 2.0 + bh;
    }
    if !n.attribution.is_empty() {
        top_h += 16.0;
    }
    let mut h = 10.0 + top_h.max(36.0);

    if n.hero.is_some() {
        h += 8.0 + HERO_H;
    }
    if n.progress.is_some() {
        h += 8.0 + PROG_H;
    }
    for inp in &n.inputs {
        match inp {
            ToastInput::Text { title: it, .. } => {
                h += 8.0 + if it.is_empty() { 0.0 } else { 16.0 } + INPUT_H;
            }
            ToastInput::Selection { title: it, options, .. } if !options.is_empty() => {
                h += 8.0 + if it.is_empty() { 0.0 } else { 16.0 } + PICK_H;
            }
            _ => {}
        }
    }
    let btns = n.standalone_actions();
    if !btns.is_empty() {
        let rows = btns.len().div_ceil(3);
        h += 8.0 + rows as f32 * BTN_H + (rows.saturating_sub(1)) as f32 * 6.0;
    }
    let _ = st;
    (h + 10.0).ceil()
}

/// Total scrollable content height of all notifications (grouped by app or flat by time).
pub fn list_height(st: &State, sh: &Shared, width: f32) -> f32 {
    if st.notes.is_empty() {
        return 0.0;
    }
    match st.cfg.alerts.sort {
        NotesSort::ByTime => {
            let ordered = st.note_store.ordered(NotesSort::ByTime);
            let mut h = 0.0;
            for (i, n) in ordered.iter().enumerate() {
                if i > 0 {
                    h += CARD_GAP;
                }
                h += card_height(st, sh, n, width, true);
            }
            h
        }
        NotesSort::ByApp => {
            let groups = st.note_store.grouped();
            let mut h = 0.0;
            for (gi, g) in groups.iter().enumerate() {
                if gi > 0 {
                    h += GROUP_GAP;
                }
                h += GROUP_HEAD;
                if !st.notes_collapsed.contains(&g.key) {
                    for n in &g.items {
                        h += 4.0 + card_height(st, sh, n, width, false);
                    }
                }
            }
            h
        }
    }
}

/// Draw the compact `By app` / `By time` sort toggle bar.
pub fn draw_sort_bar(ui: &mut Ui, r: Rect) {
    let sort = ui.st.cfg.alerts.sort;
    let items = [
        (tr("By app").to_string(), sort == NotesSort::ByApp, Act::Set(Rc::new(|c| c.alerts.sort = NotesSort::ByApp))),
        (tr("By time").to_string(), sort == NotesSort::ByTime, Act::Set(Rc::new(|c| c.alerts.sort = NotesSort::ByTime))),
    ];
    ui.segments(r, &items);
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEAD);
    a.cut_top(12.0);

    ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(4.0);
    ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Alerts)));
    head.cut_right(4.0);

    let dnd = st.cfg.alerts.do_not_disturb;
    let dnd_r = head.cut_right(32.0).center(30.0, 30.0);
    if dnd {
        ui.p.fill(dnd_r, 15.0, c.accent.alpha(0.2));
    }
    ui.p.icon(g::MOON, dnd_r, 14.0, if dnd { c.accent } else { c.dim });
    let s = ui.spot(dnd_r, tr("Do not disturb"), 15.0, Act::Set(Rc::new(|cfg| cfg.alerts.do_not_disturb ^= true)));
    s.role = Role::Toggle(dnd);
    s.tip = Some(tr("Do not disturb").into());

    head.cut_right(8.0);
    let title = tr("Notifications");
    let tw = ui.p.measure(title, 18.0, 600) + 2.0;
    ui.text(title, head.cut_left(tw.min(head.w)), 18.0, 600, c.text);
    if st.unread() > 0 && head.w > 34.0 {
        head.cut_left(8.0);
        let count = st.unread().to_string();
        let bw = (ui.p.measure(&count, 12.0, 600) + 14.0).max(22.0);
        let badge = rect(head.x, head.cy() - 10.0, bw, 20.0);
        ui.p.fill(badge, 10.0, c.accent.alpha(0.2));
        ui.center(&count, badge, 12.0, 600, c.accent);
    }

    if st.notes.is_empty() {
        if st.notes_denied {
            ui.empty(rect(a.x, a.y, a.w, a.h - 44.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
            let b = rect(a.cx() - 80.0, a.bottom() - 36.0, 160.0, 32.0);
            ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
        } else {
            ui.empty(a, g::BELL, tr("No notifications"), tr("Enjoy the quiet"));
        }
        return;
    }

    draw_sort_bar(ui, a.cut_top(SORT_H));
    a.cut_top(10.0);

    let foot = a.cut_bottom(FOOT);
    ui.button(rect(foot.x, foot.y + 8.0, foot.w, 32.0), Some(g::DELETE), tr("Clear all notifications"), Kind::Normal, Act::NotesClear);
    let total = list_height(st, ui.p.shared(), a.w);
    ui.out.body = Some((a, total));
}

pub fn body(ui: &mut Ui) {
    let a = ui.p.area();
    draw_list(ui, a);
}

/// Draw the full list of notifications (grouped by app + time, or flat by time) inside `area`.
pub fn draw_list(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let c = ui.c;
    match st.cfg.alerts.sort {
        NotesSort::ByTime => {
            let ordered = st.note_store.ordered(NotesSort::ByTime);
            for (i, n) in ordered.iter().enumerate() {
                if i > 0 {
                    a.cut_top(CARD_GAP);
                }
                let h = card_height(st, ui.p.shared(), n, a.w, true);
                let card = a.cut_top(h);
                draw_card(ui, n, card, true);
            }
        }
        NotesSort::ByApp => {
            let groups = st.note_store.grouped();
            for (gi, g) in groups.iter().enumerate() {
                if gi > 0 {
                    a.cut_top(GROUP_GAP);
                }
                let collapsed = st.notes_collapsed.contains(&g.key);
                let mut hr = a.cut_top(GROUP_HEAD);
                let clear_r = hr.cut_right(26.0).center(24.0, 24.0);
                hr.cut_right(4.0);
                let toggle = ui.spot(hr, &g.app, 10.0, Act::NotesGroupToggle(g.key.clone()));
                toggle.role = Role::Toggle(!collapsed);
                if let Some(first) = g.items.first() {
                    let ico_r = hr.cut_left(22.0).center(18.0, 18.0);
                    let icon = if first.aumid.is_empty() { IconRef::Glyph(g::BELL) } else { IconRef::App(st.sender(first)) };
                    ui.picture(&icon, ico_r);
                    hr.cut_left(8.0);
                }
                let chev = if collapsed { g::RIGHT } else { g::DOWN };
                ui.p.icon(chev, hr.cut_right(18.0), 10.0, c.faint);
                hr.cut_right(4.0);
                let count = g.items.len().to_string();
                let cw = (ui.p.measure(&count, 11.0, 600) + 12.0).max(20.0);
                let badge = rect(hr.right() - cw, hr.cy() - 9.0, cw, 18.0);
                ui.p.fill(badge, 9.0, c.track);
                ui.center(&count, badge, 11.0, 600, c.dim);
                hr.cut_right(cw + 6.0);
                ui.text(&g.app, hr, 12.5, 600, c.text);

                let clr = ui.icon_button(clear_r, g::CLOSE, tr("Clear group"), Act::NotesClearApp(g.key.clone()));
                clr.tip = Some(tr("Clear group").into());

                if !collapsed {
                    for n in &g.items {
                        a.cut_top(4.0);
                        let h = card_height(st, ui.p.shared(), n, a.w, false);
                        let card = a.cut_top(h);
                        draw_card(ui, n, card, false);
                    }
                }
            }
        }
    }
}

/// Draw a single interactive notification card (shared between Notification Center and Home tab).
pub fn draw_card(ui: &mut Ui, n: &NoteItem, card: Rect, show_app: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.p.fill(card, 14.0, c.card);
    ui.p.stroke(card, 14.0, 1.0, c.line.alpha(0.55));
    let label = format!("{}: {}. {}", n.app, n.title, n.body);
    let s = ui.spot(card, &label, 14.0, Act::NoteOpen(n.uid));
    s.alt = Act::Open(What::Menu(Menu::Note(n.uid)));

    let mut r = card.inset(10.0, 10.0);
    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let has_app = show_app && !n.app.is_empty() && n.app != *title;
    let body = n.body.trim().replace("\r\n", "\n");
    let text_w = (r.w - 34.0 - 10.0).max(80.0);
    let body_h = if body.is_empty() { 0.0 } else { ui.p.shared().measure(&body, 12.0, 400, Some(text_w)).1.clamp(17.0, 52.0) };
    let top_h = (if has_app { 15.0 } else { 0.0 } + 19.0 + if body_h > 0.0 { 2.0 + body_h } else { 0.0 } + if n.attribution.is_empty() { 0.0 } else { 16.0 }).max(36.0);

    let mut head_row = r.cut_top(top_h);
    let avatar_col = head_row.cut_left(34.0);
    ui.sender(n, rect(avatar_col.x + 1.0, avatar_col.y + 2.0, 32.0, 32.0));
    head_row.cut_left(10.0);

    let has_menu = !n.context_actions().is_empty() || !n.aumid.is_empty();
    let mut ctrl_x = head_row.right();
    let close_r = rect(ctrl_x - 24.0, head_row.y - 2.0, 24.0, 24.0);
    ctrl_x -= 26.0;
    let more_r = if has_menu {
        let mr = rect(ctrl_x - 24.0, head_row.y - 2.0, 24.0, 24.0);
        ctrl_x -= 26.0;
        Some(mr)
    } else {
        None
    };

    let when = ago(st, n.at);
    let ww = ui.p.measure(&when, 11.0, 400) + 6.0;
    let time_r = rect(ctrl_x - ww, head_row.y + 1.0, ww, 16.0);
    let title_w = (time_r.x - head_row.x - 4.0).max(40.0);

    let mut ty = head_row.y;
    if has_app {
        ui.text(&n.app, rect(head_row.x, ty, title_w, 15.0), 11.0, 600, c.faint);
        ty += 15.0;
    }
    ui.right(&when, time_r, 11.0, 400, c.faint);
    ui.text(title, rect(head_row.x, ty, title_w, 19.0), 13.0, 600, c.text);
    ty += 19.0;
    if !body.is_empty() && body_h > 0.0 {
        ty += 2.0;
        ui.p.text(&body, rect(head_row.x, ty, head_row.w, body_h + 2.0), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
        ty += body_h;
    }
    if !n.attribution.is_empty() {
        ui.text(&n.attribution, rect(head_row.x, ty, head_row.w, 16.0), 11.0, 400, c.faint);
    }

    if let Some(mr) = more_r {
        ui.icon_button(mr, g::MORE, tr("More options"), Act::Open(What::Menu(Menu::Note(n.uid))));
    }
    ui.icon_button(close_r, g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.uid));

    draw_interactive(ui, n, &mut r, HERO_H);
}

/// Shared renderer for hero image, progress bar, inline reply inputs, selection chips, and action buttons.
pub fn draw_interactive(ui: &mut Ui, n: &NoteItem, r: &mut Rect, hero_h: f32) {
    let (st, c) = (ui.st, ui.c);

    // Hero preview image
    if let Some(hero) = &n.hero {
        r.cut_top(8.0);
        let hr = r.cut_top(hero_h);
        if let Some(bmp) = st.icon(&format!("{HERO}{hero}")) {
            ui.p.image(&bmp, hr, 10.0, 1.0);
            ui.p.stroke(hr, 10.0, 1.0, c.line);
        } else {
            ui.p.fill(hr, 10.0, c.well);
            ui.p.icon(g::PICTURE, hr, 22.0, c.faint);
        }
    }

    // Progress bar
    if let Some(prog) = &n.progress {
        r.cut_top(8.0);
        let mut pr = r.cut_top(PROG_H);
        let top = pr.cut_top(16.0);
        if !prog.value_text.is_empty() {
            let vw = ui.p.measure(&prog.value_text, 11.5, 600) + 6.0;
            ui.right(&prog.value_text, rect(top.right() - vw, top.y, vw, top.h), 11.5, 600, c.dim);
            ui.text(&prog.title, rect(top.x, top.y, (top.w - vw - 4.0).max(40.0), top.h), 11.5, 600, c.text);
        } else {
            ui.text(&prog.title, top, 11.5, 600, c.text);
        }
        pr.cut_top(4.0);
        let bar = pr.cut_top(6.0);
        ui.p.fill(bar, 3.0, c.track);
        let frac = prog.value.unwrap_or(0.38).clamp(0.04, 1.0);
        ui.p.fill(rect(bar.x, bar.y, bar.w * frac, bar.h), 3.0, c.accent);
        if !prog.status.is_empty() {
            pr.cut_top(2.0);
            ui.text(&prog.status, pr, 11.0, 400, c.faint);
        }
    }

    // Inputs: inline text replies & selection pickers
    for (idx, inp) in n.inputs.iter().enumerate() {
        match inp {
            ToastInput::Text { id, title, placeholder, .. } => {
                r.cut_top(8.0);
                if !title.is_empty() {
                    ui.text(title, r.cut_top(16.0), 11.5, 600, c.dim);
                }
                let mut row = r.cut_top(INPUT_H);
                let bound = n.input_action(id);
                let send_label = bound.map(|(_, a)| a.content.as_str()).filter(|s| !s.is_empty()).unwrap_or_else(|| tr("Send"));
                let send_w = if bound.is_some_and(|(_, a)| a.content.len() <= 8) { (ui.p.measure(send_label, 12.0, 600) + 20.0).clamp(36.0, 86.0) } else { 34.0 };
                let send_r = row.cut_right(send_w);
                row.cut_right(6.0);
                let ph = if placeholder.is_empty() { tr("Type a reply") } else { placeholder.as_str() };
                let field = Field::NoteReply(n.uid, idx as u8);
                ui.field(row, field, ph, None, 12.5);
                let act = bound.map_or(Act::Submit(field), |(ai, _)| Act::NoteAction(n.uid, ai));
                let has_text = !st.draft(field).trim().is_empty();
                if send_w <= 38.0 {
                    ui.button(send_r, Some(g::SEND), "", if has_text { Kind::Primary } else { Kind::Normal }, act).tip = Some(send_label.into());
                } else {
                    ui.button(send_r, None, send_label, if has_text { Kind::Primary } else { Kind::Normal }, act);
                }
            }
            ToastInput::Selection { id, title, default, options } if !options.is_empty() => {
                r.cut_top(8.0);
                if !title.is_empty() {
                    ui.text(title, r.cut_top(16.0), 11.5, 600, c.dim);
                }
                let row = r.cut_top(PICK_H);
                let fallback = if !default.is_empty() { default.as_str() } else { options[0].id.as_str() };
                let chosen = st.note_pick(n.uid, id, fallback);
                let shown = options.len().min(4);
                let cells = row.columns(shown, 5.0);
                for (opt, cell) in options.iter().take(shown).zip(cells) {
                    let on = opt.id == chosen;
                    ui.p.fill(cell, 9.0, if on { c.accent.alpha(0.22) } else { c.well });
                    if on {
                        ui.p.stroke(cell, 9.0, 1.0, c.accent.alpha(0.55));
                    }
                    ui.center(&opt.content, cell.inset(4.0, 0.0), 11.5, if on { 600 } else { 400 }, if on { c.accent } else { c.dim });
                    ui.spot(cell, &opt.content, 9.0, Act::NotePick(n.uid, id.clone(), opt.id.clone())).role = Role::Radio(on);
                }
            }
            _ => {}
        }
    }

    // Standalone action buttons
    let btns = n.standalone_actions();
    if !btns.is_empty() {
        r.cut_top(8.0);
        for (ri, chunk) in btns.chunks(3).enumerate() {
            if ri > 0 {
                r.cut_top(6.0);
            }
            let row = r.cut_top(BTN_H);
            let cells = row.columns(chunk.len(), 6.0);
            for ((ai, action), cell) in chunk.iter().zip(cells) {
                let text = localized_action(&action.content);
                match action.style {
                    ButtonStyle::Critical => {
                        ui.p.fill(cell, 12.0, c.bad.alpha(0.18));
                        ui.center(text, cell.inset(6.0, 0.0), 12.5, 600, c.bad);
                        let s = ui.spot(cell, text, 12.0, Act::NoteAction(n.uid, *ai));
                        if !action.tooltip.is_empty() {
                            s.tip = Some(action.tooltip.clone());
                        }
                    }
                    ButtonStyle::Success => {
                        let s = ui.button(cell, None, text, Kind::Primary, Act::NoteAction(n.uid, *ai));
                        if !action.tooltip.is_empty() {
                            s.tip = Some(action.tooltip.clone());
                        }
                    }
                    ButtonStyle::Normal => {
                        let s = ui.button(cell, None, text, Kind::Normal, Act::NoteAction(n.uid, *ai));
                        if !action.tooltip.is_empty() {
                            s.tip = Some(action.tooltip.clone());
                        }
                    }
                }
            }
        }
    }
}

fn localized_action(s: &str) -> &str {
    match s {
        "Snooze" => tr("Snooze"),
        "Dismiss" => tr("Dismiss"),
        "Send" => tr("Send"),
        other => other,
    }
}
