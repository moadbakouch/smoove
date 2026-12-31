//! BoringNotch-style File Shelf panel: drop files here to keep them handy, drag them straight out
//! into browsers/Discord/Explorer, or beam them via SmooveDrop.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};
use std::path::Path;

pub fn panel_height(st: &State) -> f32 {
    let rows = st.shelf.items.len().div_ceil(3).clamp(1, 3);
    (112.0 + rows as f32 * 82.0).clamp(210.0, 400.0)
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);

    // Header: title, Add files, Drag all, Clear
    let mut head = a.cut_top(32.0);
    ui.p.icon(g::FOLDER, head.cut_left(22.0), 16.5, c.accent);
    head.cut_left(6.0);
    if !st.shelf.items.is_empty() {
        ui.icon_button(head.cut_right(28.0).center(26.0, 26.0), g::DELETE, tr("Clear shelf"), Act::ShelfClear).tip = Some(tr("Clear shelf").into());
        head.cut_right(4.0);
        let drag_lbl = tr("Drag all");
        let dw = ui.p.measure(drag_lbl, 11.5, 600) + 20.0;
        let dr = head.cut_right(dw).center(dw, 26.0);
        ui.p.fill(dr, 9.0, c.accent.alpha(0.18));
        ui.center(drag_lbl, dr, 11.5, 600, c.accent);
        let s = ui.spot(dr, drag_lbl, 9.0, Act::None);
        s.take = Some(Take::Files(st.shelf.paths()));
        head.cut_right(4.0);
    }
    let add_lbl = tr("Add files…");
    let aw = ui.p.measure(add_lbl, 11.5, 600) + 20.0;
    ui.button(head.cut_right(aw).center(aw, 26.0), None, add_lbl, Kind::Normal, Act::ShelfAdd);
    head.cut_right(6.0);
    let title = if st.shelf.items.is_empty() {
        tr("File Shelf").to_string()
    } else {
        format!("{} · {}", tr("File Shelf"), plural(st.shelf.items.len() as u64, "file", "files", ["fichier", "fichiers"]))
    };
    ui.text(&title, head, 13.5, 600, c.text);
    a.cut_top(8.0);

    // Bottom drop hint
    let drop_bar = a.cut_bottom(32.0);
    ui.p.fill(drop_bar, 10.0, c.well);
    ui.p.stroke(drop_bar, 10.0, 1.0, c.line);
    ui.center(tr("Drop files here to hold them — drag any card out into another app"), drop_bar.inset(8.0, 0.0), 11.0, 400, c.dim);
    a.cut_bottom(8.0);

    if st.shelf.items.is_empty() {
        ui.card(a);
        ui.empty(a, g::FOLDER, tr("Shelf is empty"), tr("Drop files from Explorer or click Add files…"));
        return;
    }

    // 3-column BoringNotch grid of held files
    let cols = 3usize;
    let gap = 8.0;
    let cell_h = 74.0;
    let mut y = a.y;
    for chunk in st.shelf.items.chunks(cols).take(3) {
        if y + cell_h > a.bottom() + 2.0 {
            break;
        }
        let row_r = rect(a.x, y, a.w, cell_h);
        let slots = row_r.columns(cols, gap);
        for (item, cell) in chunk.iter().zip(slots) {
            let exists = Path::new(&item.path).exists();
            ui.p.fill(cell, 12.0, c.card);
            ui.p.stroke(cell, 12.0, 1.0, if exists { c.line } else { c.warn.alpha(0.55) });
            let s = ui.spot(cell, &item.name, 12.0, Act::Url(item.path.clone()));
            s.alt = Act::Open(What::Menu(Menu::File(item.path.clone())));
            if exists {
                s.take = Some(Take::Files(vec![item.path.clone()]));
            }
            s.tip = Some(if exists { format!("{} · {}", item.name, tr("Drag out or click to open")) } else { format!("{} ({})", item.name, tr("Missing")) });

            // Top-right tiny remove button
            let rm = rect(cell.right() - 22.0, cell.y + 4.0, 18.0, 18.0);
            ui.p.icon(g::CLOSE, rm, 9.0, c.faint);
            ui.spot(rm, tr("Remove"), 9.0, Act::ShelfRemove(item.id));

            // Center file icon + name
            let ico_r = rect(cell.cx() - 14.0, cell.y + 10.0, 28.0, 28.0);
            if exists {
                ui.picture(&IconRef::File(item.path.clone()), ico_r);
            } else {
                ui.p.icon(g::FILE, ico_r, 18.0, c.warn);
            }
            ui.center(&item.name, rect(cell.x + 6.0, cell.bottom() - 26.0, cell.w - 12.0, 18.0), 11.0, 500, if exists { c.text } else { c.dim });
        }
        y += cell_h + gap;
    }
}
