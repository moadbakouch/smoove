//! Shut down in a while: slide or type for how long, and see it run.
use crate::state::*;
use crate::ui::*;
use smooth_core::date::span;
use smooth_core::i18n::tr;
use smooth_core::shutdown as sd;
use smooth_core::{rect, Rect};

const W: f32 = 372.0;
const PAD: f32 = 20.0;
const RUNNING: f32 = 68.0;

/// Both rings and words follow the last minutes by the second.
pub fn left(s: &Shutdown) -> String {
    let secs = s.left().as_secs_f32().ceil() as i64;
    if secs <= sd::CLOSE {
        smooth_core::date::countdown(secs)
    } else {
        span(secs)
    }
}

pub fn size(st: &State) -> (f32, f32) {
    (W, 212.0 + if st.shutdown.is_some() { RUNNING } else { 0.0 })
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, 18.0);
    let mut head = a.cut_top(28.0);
    ui.icon_button(rect(head.right() - 28.0, head.y - 1.0, 30.0, 30.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(34.0);
    ui.text(tr("Shut down in"), head, 15.0, 600, c.text);
    a.cut_top(12.0);

    if let Some(s) = &st.shutdown {
        let r = a.cut_top(RUNNING - 14.0);
        a.cut_top(14.0);
        ui.card(r);
        let mut q = r.inset(12.0, 0.0);
        let ring = q.cut_left(30.0);
        ui.p.ring(ring.cx(), ring.cy(), 12.0, 3.0, s.left().as_secs_f32() / s.total.max(1) as f32, c.accent, c.track);
        ui.p.icon(g::POWER, ring, 10.5, c.dim);
        q.cut_left(10.0);
        let w = ui.p.measure(tr("Cancel"), 13.0, 600) + 32.0;
        ui.button(q.cut_right(w).center(w, 32.0), None, tr("Cancel"), Kind::Normal, Act::ShutdownStop).detail = tr("Cancel the shutdown").into();
        q.cut_right(8.0);
        let mid = q.cy();
        ui.text(&left(s), rect(q.x, mid - 19.0, q.w, 20.0), 14.5, 600, c.text);
        ui.text(tr("until the PC shuts down"), rect(q.x, mid + 1.0, q.w, 17.0), 12.0, 400, c.dim);
    }

    // The time, to click and type.
    let mut row = a.cut_top(44.0);
    let field = row.cut_left(96.0);
    let on = st.field == Some(Field::Shutdown);
    ui.p.fill(field, 13.0, if on { c.raised } else { c.well });
    let s = ui.spot(field, tr("Minutes"), 13.0, Act::Field(Field::Shutdown));
    s.role = Role::Field;
    s.glow = None;
    ui.edit(field.inset(14.0, 0.0), Field::Shutdown, "", 20.0);
    if st.draft(Field::Shutdown).is_empty() {
        ui.text(&st.shutdown_pick.to_string(), field.inset(14.0, 0.0), 20.0, 600, if on { c.faint } else { c.text });
    }
    row.cut_left(12.0);
    let typed = st.draft(Field::Shutdown).trim();
    let wrong = !typed.is_empty() && sd::minutes(typed).is_none();
    if wrong {
        ui.para(tr("From 1 minute to 24 hours, like 45 or 1h30"), rect(row.x, row.cy() - 17.0, row.w, 34.0), 12.0, c.dim);
    } else {
        ui.text(tr("minutes"), rect(row.x, row.cy() - 19.0, row.w, 20.0), 13.5, 600, c.text);
        let at = st.clock((st.now / 60 + st.shutdown_pick).rem_euclid(1440));
        ui.text(&tr("at {}").replace("{}", &at), rect(row.x, row.cy() + 1.0, row.w, 17.0), 12.0, 400, c.dim);
    }
    a.cut_top(12.0);
    ui.slider(a.cut_top(32.0), sd::to_slider(st.shutdown_pick), Some(g::TIMER), tr("Shut down in"), Slide::Shutdown);
    a.cut_top(14.0);

    let b = Rect { h: 38.0, ..a };
    if wrong {
        // The last time that made sense is not what the field says.
        ui.p.fill(b, 14.0, c.well);
        ui.center(tr("Shut down in…"), b, 13.0, 600, c.faint);
        return;
    }
    let time = span(st.shutdown_pick * 60);
    let label = if st.shutdown.is_some() { tr("Change to {}") } else { tr("Shut down in {}") }.replace("{}", &time);
    ui.button(b, None, &label, Kind::Primary, Act::ShutdownIn(st.shutdown_pick));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_time_that_makes_no_sense_has_no_button() {
        for (text, there) in [("", true), ("45", true), ("1h30", true), ("5000", false), ("abc", false), ("0", false)] {
            assert_eq!(text.is_empty() || sd::minutes(text).is_some(), there, "{text}");
        }
    }
    #[test]
    fn the_last_minutes_are_counted_in_seconds() {
        let at = |s: u64| Shutdown { total: 3600, ends: std::time::Instant::now() + std::time::Duration::from_secs(s), warned: false };
        assert_eq!((left(&at(2700)).as_str(), left(&at(299)).as_str()), ("45m", "4:59"));
    }
}
