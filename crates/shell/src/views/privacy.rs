//! What Smoove keeps and sends: in four lines to be accepted, or all of it to read.
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::{french, tr};
use smooth_core::privacy::{text, Kind as Part};
use smooth_core::{rect, Rect};

const W: f32 = 540.0;
const SHORT: f32 = 412.0;
const LONG: f32 = 560.0;
/// Room beside the text for the mark that shows how far it is scrolled.
const SIDE: f32 = 12.0;

pub fn size(reading: bool, ctx: Ctx) -> (f32, f32) {
    (W.min(ctx.w - 24.0), if reading { LONG } else { SHORT }.min(ctx.h - 60.0))
}
/// Each paragraph with its place in a column of this width, and the height of them all.
fn places(sh: &Shared, w: f32) -> (Vec<(Part, String, Rect)>, f32) {
    let mut y = 0.0;
    let list = text(french()).into_iter().enumerate().map(|(i, (kind, t))| {
        let (x, size, weight, gap) = match kind {
            Part::Head => (0.0, 14.5, 600, 20.0),
            Part::Text => (0.0, 13.0, 400, 9.0),
            Part::Item => (16.0, 13.0, 400, 8.0),
        };
        let h = sh.measure(&t, size, weight, Some(w - x)).1.ceil();
        y += if i > 0 { gap } else { 0.0 };
        let at = rect(x, y, w - x, h);
        y += h;
        (kind, t, at)
    });
    (list.collect(), y + 6.0)
}

pub fn draw(ui: &mut Ui, reading: bool) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(30.0, 26.0);
    let mut head = a.cut_top(48.0);
    mark(ui, head.cut_left(42.0).center(40.0, 40.0));
    head.cut_left(14.0);
    let accepted = st.privacy_known();
    let title = if reading { tr("Privacy") } else { tr("Your data stays yours") };
    ui.text(title, rect(head.x, head.y, head.w, 27.0), 21.0, 600, c.text);
    let sub = if reading { tr("What Smoove keeps, and what leaves your PC") } else { tr("Please read this once. It takes half a minute.") };
    ui.text(sub, rect(head.x, head.y + 28.0, head.w, 19.0), 13.0, 400, c.dim);
    a.cut_top(16.0);

    let mut foot = a.cut_bottom(38.0);
    a.cut_bottom(14.0);
    let mut last = |ui: &mut Ui, label: &str, kind, act| {
        let w = (ui.p.measure(label, 13.0, 600) + 36.0).max(92.0);
        ui.button(foot.cut_right(w), None, label, kind, act);
        foot.cut_right(8.0);
    };
    if accepted {
        last(ui, tr("Close"), Kind::Primary, Act::Close);
    } else {
        last(ui, if st.new_here { tr("Accept and continue") } else { tr("Accept") }, Kind::Primary, Act::PrivacyAccept);
        if reading {
            last(ui, tr("Back"), Kind::Normal, Act::Open(What::Privacy(false)));
        } else if st.new_here {
            last(ui, tr("Quit"), Kind::Normal, Act::Quit);
        } else {
            last(ui, tr("Later"), Kind::Normal, Act::Close);
        }
    }
    if reading {
        ui.out.body = Some((a, places(ui.p.shared(), a.w - SIDE).1));
        return;
    }
    let label = tr("Read everything");
    let w = ui.p.measure(label, 13.0, 600) + 26.0;
    // The words, not the invisible button, line up with what is above.
    ui.button(rect(foot.x - 13.0, foot.y, w, foot.h), None, label, Kind::Quiet, Act::Open(What::Privacy(true)));

    let gap = 10.0;
    let high = ((a.h - 3.0 * gap) / 4.0).min(58.0);
    for (glyph, title, more) in [
        (g::FOLDER, tr("It stays on your PC"), tr("Notes, clipboard, screen time and all the rest are in one folder.")),
        (g::SHIELD, tr("No account and no tracking"), tr("Nobody counts what you do, and nothing is sold.")),
        (g::GLOBE, tr("What can leave it, and when"), tr("Looking for updates. The rest only when you set it up or send it.")),
        (g::SETTINGS, tr("You can switch it off, or delete it"), tr("In the settings, under Privacy.")),
    ] {
        let mut r = a.cut_top(high);
        a.cut_top(gap);
        let ico = r.cut_left(38.0).center(38.0, 38.0);
        ui.p.fill(ico, 11.0, c.accent.alpha(0.15));
        ui.p.icon(glyph, ico, 17.0, c.accent);
        r.cut_left(14.0);
        ui.text(title, rect(r.x, r.cy() - 20.0, r.w, 20.0), 14.0, 600, c.text);
        ui.text(more, rect(r.x, r.cy() + 1.0, r.w, 18.0), 12.5, 400, c.dim);
    }
}
pub fn body(ui: &mut Ui) {
    let c = ui.c;
    for (kind, t, at) in places(ui.p.shared(), ui.p.area().w - SIDE).0 {
        match kind {
            Part::Head => {
                ui.p.text(
                    &t,
                    rect(at.x, at.y, at.w, at.h + 1.0),
                    smooth_compose::painter::TextStyle { size: 14.5, weight: 600, align: smooth_compose::painter::Align::Left, color: c.text, wrap: true },
                );
            }
            Part::Text => drop(ui.para(&t, at, 13.0, c.dim)),
            Part::Item => {
                ui.p.circle(5.0, at.y + 9.0, 2.2, c.accent);
                ui.para(&t, at, 13.0, c.dim);
            }
        }
    }
}
