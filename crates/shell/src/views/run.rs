//! Run dialog (Win + R): command box, history and built-in suggestions, admin launch.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::rect;

const PAD: f32 = 18.0;
const TOP: f32 = 44.0;
const ROW: f32 = 36.0;
const MAX_ROWS: usize = 7;

pub fn suggestions(st: &State) -> Vec<String> {
    smooth_core::run::suggest(st.draft(Field::Run), &st.run_history, MAX_ROWS)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let rows = suggestions(st).len();
    let err = if st.run_error.is_empty() { 0.0 } else { 30.0 };
    let list = if rows > 0 { 10.0 + rows as f32 * ROW } else { 0.0 };
    let h = PAD + 24.0 + 10.0 + TOP + err + list + 14.0 + 22.0 + PAD;
    (520.0f32.min(ctx.w - 24.0), h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    let mut head = a.cut_top(24.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::PLAY, head.cut_left(18.0), 14.0, c.accent);
    head.cut_left(8.0);
    ui.text(tr("Run"), head, 14.5, 600, c.text);
    a.cut_top(10.0);

    let mut top = a.cut_top(TOP);
    let run_btn = top.cut_right(74.0);
    top.cut_right(8.0);
    ui.field(top, Field::Run, tr("Type a program, folder, or address"), Some(g::SEARCH), 14.5);
    let has_text = !st.draft(Field::Run).trim().is_empty();
    ui.button(run_btn, None, tr("Run"), if has_text { Kind::Primary } else { Kind::Normal }, Act::RunExec(false));

    if !st.run_error.is_empty() {
        a.cut_top(6.0);
        let err = a.cut_top(24.0);
        ui.p.fill(err, 8.0, c.bad.alpha(0.14));
        ui.text(&st.run_error, err.inset(10.0, 0.0), 12.0, 400, c.bad);
    }

    let mut foot = a.cut_bottom(22.0);
    a.cut_bottom(10.0);
    for (key, what) in [("Enter", tr("Run")), ("Ctrl + Shift + Enter", tr("As administrator")), ("Esc", tr("Close"))] {
        let k = foot.cut_left(ui.p.measure(tr(key), 11.0, 600) + 12.0);
        ui.p.fill(k, 6.0, c.track);
        ui.center(tr(key), k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 16.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }

    let list = suggestions(st);
    if !list.is_empty() {
        a.cut_top(10.0);
        let sel = st.run_selected.min(list.len() - 1);
        for (idx, cmd) in list.iter().enumerate() {
            let r = a.cut_top(ROW);
            let on = idx == sel;
            if on {
                ui.p.fill(r, 10.0, c.accent.alpha(0.16));
            }
            let mut inner = r.inset(10.0, 0.0);
            let admin_r = inner.cut_right(28.0).center(26.0, 26.0);
            ui.p.icon(g::PLAY, inner.cut_left(18.0), 12.0, if on { c.accent } else { c.dim });
            inner.cut_left(8.0);
            ui.text(cmd, inner, 13.0, if on { 600 } else { 400 }, c.text);
            let s = ui.spot(rect(r.x, r.y, r.w - 34.0, r.h), cmd, 10.0, Act::RunPick(cmd.clone(), false));
            if on {
                s.glow = None;
            }
            let sb = ui.icon_button(admin_r, g::SHIELD, tr("Run as administrator"), Act::RunPick(cmd.clone(), true));
            sb.tip = Some(tr("Run as administrator").into());
        }
    }
}
