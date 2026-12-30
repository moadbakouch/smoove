//! C3: Emoji & symbol picker (`Win + .`) — English & French search, categories, skin tones,
//! inserts directly into the foreground window without touching the clipboard.
use crate::state::*;
use crate::ui::*;
use smooth_core::color::rgb;
use smooth_core::emoji::{self, EmojiCategory, EmojiHit, TONES};
use smooth_core::i18n::tr;
use smooth_core::rect;

const PAD: f32 = 16.0;
const TOP: f32 = 40.0;
const CAT_H: f32 = 30.0;
const GRID_H: f32 = 248.0;
pub const COLS: usize = 9;
const CELL: f32 = 42.0;

pub fn hits(st: &State) -> Vec<EmojiHit> {
    emoji::search(st.draft(Field::Emoji), EmojiCategory::from_u8(st.emoji_cat), &st.emoji_history)
}

pub fn size(ctx: Ctx) -> (f32, f32) {
    let w = (PAD * 2.0 + COLS as f32 * CELL + 8.0).min(ctx.w - 24.0);
    let h = (PAD + TOP + 10.0 + CAT_H + 10.0 + GRID_H + 10.0 + 22.0 + PAD).min(ctx.h - 24.0);
    (w, h)
}

fn cat_icon(cat: EmojiCategory) -> (&'static str, &'static str) {
    match cat {
        EmojiCategory::Recent => ("🕒", tr("Recent")),
        EmojiCategory::Smileys => ("😀", tr("Smileys")),
        EmojiCategory::People => ("👋", tr("People")),
        EmojiCategory::Nature => ("🌿", tr("Nature")),
        EmojiCategory::Food => ("☕", tr("Food")),
        EmojiCategory::Activities => ("🎮", tr("Activities")),
        EmojiCategory::Objects => ("💻", tr("Objects")),
        EmojiCategory::Symbols => ("→", tr("Symbols")),
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    let mut top = a.cut_top(TOP);
    // 6 Fitzpatrick skin-tone dots on the right.
    let tone_area = top.cut_right(6.0 * 20.0 + 4.0);
    top.cut_right(8.0);
    ui.field(top, Field::Emoji, tr("Search emoji or symbols"), Some(g::SEARCH), 14.0);

    for (idx, (_, hex)) in TONES.iter().enumerate() {
        let dot = rect(tone_area.x + idx as f32 * 20.0, tone_area.cy() - 8.0, 16.0, 16.0);
        let col = rgb(*hex);
        let active = st.emoji_history.tone as usize == idx;
        if active {
            ui.p.fill(dot.inset(-2.0, -2.0), 10.0, c.accent);
        }
        ui.p.fill(dot, 8.0, col);
        let s = ui.spot(dot.inset(-2.0, -2.0), tr("Skin tone"), 9.0, Act::EmojiTone(idx as u8));
        s.glow = None;
    }

    a.cut_top(10.0);
    let cat_bar = a.cut_top(CAT_H);
    let cw = cat_bar.w / EmojiCategory::ALL.len() as f32;
    let searching = !st.draft(Field::Emoji).trim().is_empty();
    for (idx, cat) in EmojiCategory::ALL.iter().enumerate() {
        let r = rect(cat_bar.x + idx as f32 * cw, cat_bar.y, cw - 2.0, CAT_H);
        let on = !searching && st.emoji_cat == idx as u8;
        if on {
            ui.p.fill(r, 8.0, c.accent.alpha(0.18));
        }
        let (sym, label) = cat_icon(*cat);
        ui.center(sym, r, 15.0, 400, if on { c.accent } else { c.text });
        let s = ui.spot(r, label, 8.0, Act::EmojiCat(idx as u8));
        s.tip = Some(label.into());
        if on {
            s.glow = None;
        }
    }

    a.cut_top(10.0);
    let foot = a.cut_bottom(22.0);
    a.cut_bottom(8.0);
    let list = hits(st);
    let sel = st.emoji_selected.min(list.len().saturating_sub(1));
    let name = list.get(sel).map_or("", |h| h.name.as_str());
    ui.text(name, foot, 12.0, 400, c.dim);

    if list.is_empty() {
        return ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Emoji));
    }
    let rows = list.len().div_ceil(COLS);
    ui.out.body = Some((a, rows as f32 * CELL));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let list = hits(st);
    let sel = st.emoji_selected.min(list.len().saturating_sub(1));
    for (row_idx, chunk) in list.chunks(COLS).enumerate() {
        let row = a.cut_top(CELL);
        for (col_idx, hit) in chunk.iter().enumerate() {
            let idx = row_idx * COLS + col_idx;
            let r = rect(row.x + col_idx as f32 * CELL, row.y, CELL - 2.0, CELL - 2.0);
            let on = idx == sel;
            if on {
                ui.p.fill(r, 10.0, c.accent.alpha(0.20));
                ui.out.ring = Some((r, 10.0));
            }
            ui.center(&hit.glyph, r, 21.0, 400, c.text);
            let s = ui.spot(r, &hit.name, 10.0, Act::EmojiPick(hit.glyph.clone()));
            s.tip = Some(hit.name.clone());
            if on {
                s.glow = None;
            }
        }
    }
}
