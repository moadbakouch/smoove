//! The notification centre.
use super::home::ago;
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::i18n::tr;
use smooth_core::rect;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 18.0;
const ROW: f32 = 76.0;
const HEAD: f32 = 38.0;
/// The button below the list, which does not scroll with it.
const FOOT: f32 = 40.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let body = if st.notes.is_empty() {
        if st.notes_denied {
            166.0
        } else {
            132.0
        }
    } else {
        (st.notes.len() as f32 * ROW + FOOT).min(460.0)
    };
    (W, (PAD + HEAD + 12.0 + body + PAD).min(ctx.h - 80.0))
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

    let foot = a.cut_bottom(FOOT);
    ui.button(rect(foot.x, foot.y + 8.0, foot.w, 32.0), Some(g::DELETE), tr("Clear all notifications"), Kind::Normal, Act::NotesClear);
    ui.out.body = Some((a, st.notes.len() as f32 * ROW));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for n in &st.notes {
        let row = a.cut_top(ROW);
        let card = row.inset(0.0, 3.0);
        ui.p.fill(card, 14.0, c.card);
        let label = format!("{}: {}. {}", n.app, n.title, n.body);
        let s = ui.spot(card, &label, 14.0, Act::NoteOpen(n.id));
        s.alt = Act::NoteDismiss(n.id);

        let mut r = card.inset(10.0, 8.0);
        ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
        r.cut_left(10.0);
        ui.icon_button(r.cut_right(26.0).center(26.0, 26.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
        r.cut_right(4.0);
        let when = ago(st, n.at);
        let ww = ui.p.measure(&when, 11.0, 400) + 6.0;
        ui.right(&when, rect(r.right() - ww, r.y, ww, 16.0), 11.0, 400, c.faint);
        let title = if n.title.is_empty() { &n.app } else { &n.title };
        ui.text(title, rect(r.x, r.y, (r.w - ww - 4.0).max(40.0), 18.0), 13.0, 600, c.text);
        let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
        ui.p.text(&body, rect(r.x, r.y + 19.0, r.w, 35.0), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    }
}
