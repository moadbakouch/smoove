//! The File Shelf: what is dropped here waits until it is dragged out again, into a browser, Discord or Explorer.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::shelf::{ShelfItem, ShelfKind};
use smooth_core::{rect, Rect};
use std::path::Path;

const COLS: usize = 3;
const GAP: f32 = 8.0;
const CELL: f32 = 112.0;
const PICTURE: f32 = 54.0;
/// The light that follows what is being dragged.
pub const GLOW: &str = "shelf-glow";

fn rows(n: usize) -> usize {
    n.div_ceil(COLS)
}
pub fn panel_height(st: &State) -> f32 {
    let extra = if st.shelf_drop || st.shelf_waits > 0 { 48.0 } else { 0.0 };
    44.0 + extra + if st.shelf.items.is_empty() { 132.0 } else { rows(st.shelf.items.len()).min(3) as f32 * (CELL + GAP) }
}
/// Where the picture of one of them is, in a list that starts at `a`.
fn cell(a: Rect, n: usize) -> Rect {
    let w = (a.w - GAP * (COLS - 1) as f32) / COLS as f32;
    rect(a.x + (n % COLS) as f32 * (w + GAP), a.y + (n / COLS) as f32 * (CELL + GAP), w, CELL)
}
fn picture_in(cell: Rect) -> Rect {
    rect(cell.x + 10.0, cell.y + 10.0, cell.w - 20.0, PICTURE)
}
fn film(path: &str) -> bool {
    smooth_core::preview::classify_path(Path::new(path), false) == smooth_core::preview::PreviewKind::Video
}
/// A share that does not answer would hold everything up, so nobody asks there.
fn missing(path: &str) -> bool {
    !path.starts_with(r"\\") && !Path::new(path).exists()
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = st.shelf.items.len();
    let mut head = a.cut_top(32.0);
    ui.p.icon(g::FOLDER, head.cut_left(22.0), 16.5, c.accent);
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::OpenSetting(Page::Tools, "Keep awake and File Shelf")).tip = Some(tr("Settings").into());
    head.cut_right(4.0);
    if n > 0 {
        ui.icon_button(head.cut_right(32.0), g::DELETE, tr("Clear shelf"), Act::ShelfClear).tip = Some(tr("Clear shelf").into());
        head.cut_right(4.0);
    }
    let files = st.shelf.paths();
    if files.len() > 1 {
        let label = tr("Drag all");
        let r = head.cut_right(ui.p.measure(label, 13.0, 600) + 26.0);
        ui.button(r, None, label, Kind::Normal, Act::None).take = Some(Take::Files(files));
        head.cut_right(6.0);
    }
    let label = tr("Add files…");
    let r = head.cut_right(ui.p.measure(label, 13.0, 600) + 26.0);
    ui.button(r, None, label, Kind::Normal, Act::ShelfAdd);
    head.cut_right(6.0);
    let title = if n == 0 { tr("File Shelf").to_string() } else { plural(n as u64, "item", "items", ["élément", "éléments"]) };
    ui.text(&title, head, 13.5, 600, c.text);
    a.cut_top(8.0);

    let mut glow_bar = a;
    if st.shelf_drop || st.shelf_waits > 0 {
        let bar = a.cut_bottom(36.0);
        a.cut_bottom(10.0);
        glow_bar = bar;
        let (back, line, ink) = if st.shelf_drop { (c.accent.alpha(0.22), c.accent, c.text) } else { (c.well, c.line, c.dim) };
        ui.p.fill(bar, 12.0, back);
        ui.p.stroke(bar, 12.0, if st.shelf_drop { 1.5 } else { 1.0 }, line);
        let words = if st.shelf_drop { tr("Let go to keep it here") } else { tr("Saving the files…") };
        ui.center(words, bar.inset(10.0, 0.0), 12.0, if st.shelf_drop { 600 } else { 400 }, ink);
    }

    if n == 0 {
        ui.p.fill(a, 16.0, if st.shelf_drop { c.accent.alpha(0.12) } else { c.card });
        ui.empty(a, g::FOLDER, tr("Drop files here"), "");
    } else {
        ui.out.body = Some((a, rows(n) as f32 * (CELL + GAP) - GAP));
    }
    if st.shelf_drop {
        let r = glow_bar.center(180.0, 180.0);
        ui.out.sprites.push(Sprite { key: GLOW.into(), r, draw: Drawn::Glow(c.accent), magnify: false });
    }
    let Some(f) = &st.shelf_falls else { return };
    for (i, item) in st.shelf.items.iter().enumerate().filter(|(_, x)| f.ids.contains(&x.id)) {
        let to = picture_in(cell(a, i));
        if to.bottom() > a.bottom() {
            break;
        }
        let small = shape(st, item, to);
        let r = if f.landing { small } else { rect(f.at.0 - small.w / 2.0, f.at.1 - small.h / 2.0, small.w, small.h) };
        let draw = face(st, item).map_or(Drawn::Glyph(sign(item), 26.0, c.dim), |b| Drawn::Icon(b, 1.0));
        ui.out.sprites.push(Sprite { key: format!("{FALL}{}", item.id), r, draw, magnify: false });
    }
}

fn sign(i: &ShelfItem) -> char {
    match i.kind() {
        ShelfKind::File => g::FILE,
        ShelfKind::Link => g::LINK,
        ShelfKind::Text => g::TEXT,
    }
}
/// A picture of what is in it, if there is one.
fn thumb(st: &State, i: &ShelfItem) -> Option<std::rc::Rc<smooth_compose::Bitmap>> {
    (i.kind() == ShelfKind::File && (smooth_core::stash::is_picture(&i.path) || film(&i.path))).then(|| st.icon(&format!("preview:{}", i.path))).flatten()
}
fn face(st: &State, i: &ShelfItem) -> Option<std::rc::Rc<smooth_compose::Bitmap>> {
    thumb(st, i).or_else(|| st.icon(&i.path).filter(|_| i.kind() == ShelfKind::File))
}
/// How large it is in its place `p`; the same on the way there.
fn shape(st: &State, i: &ShelfItem, p: Rect) -> Rect {
    match thumb(st, i) {
        Some(b) => p.center((p.h * b.w as f32 / b.h.max(1) as f32).clamp(28.0, p.w), p.h),
        None => p.center(44.0, 44.0),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, a) = (ui.st, ui.p.area());
    for (i, item) in st.shelf.items.iter().enumerate() {
        card(ui, cell(a, i), item);
    }
}
fn card(ui: &mut Ui, r: Rect, item: &ShelfItem) {
    let (st, c) = (ui.st, ui.c);
    let kind = item.kind();
    let gone = kind == ShelfKind::File && !item.of_windows() && ui.p.sees(r) && missing(&item.path);
    ui.p.fill(r, 14.0, c.card);
    if gone {
        ui.p.stroke(r, 14.0, 1.0, c.warn.alpha(0.55));
    }
    let act = match kind {
        ShelfKind::Text => Act::CopyText(item.text.clone()),
        _ => Act::Url(item.path.clone()),
    };
    let s = ui.spot(r, &item.name, 14.0, act);
    s.alt = Act::Open(What::Menu(Menu::Shelf(item.id)));
    s.take = match kind {
        ShelfKind::File => (!gone).then(|| Take::Files(vec![item.path.clone()])),
        ShelfKind::Link => Some(Take::Text(item.path.clone())),
        ShelfKind::Text => Some(Take::Text(item.text.clone())),
    };
    s.tip = Some(match kind {
        _ if gone => format!("{} ({})", item.name, tr("Missing")),
        ShelfKind::Link => item.path.clone(),
        _ => item.name.clone(),
    });
    let rm = rect(r.right() - 32.0, r.y, 32.0, 32.0);
    ui.p.icon(g::CLOSE, rm, 10.0, c.dim);
    ui.spot(rm, tr("Remove"), 14.0, Act::ShelfRemove(item.id)).tip = Some(tr("Remove").into());
    // Out of sight there is nothing to load or to draw.
    if !ui.p.sees(r) {
        return;
    }
    let p = picture_in(r);
    // It is still on its way down.
    if !st.shelf_falls.as_ref().is_some_and(|f| f.ids.contains(&item.id)) {
        let small = shape(st, item, p);
        match kind {
            ShelfKind::File if gone => ui.p.icon(g::FILE, p, 24.0, c.warn),
            ShelfKind::File if film(&item.path) => ui.film(&item.path, p.center(p.w.min(96.0), p.h), 8.0),
            ShelfKind::File => match thumb(st, item) {
                Some(b) => ui.p.image(&b, small, 8.0, 1.0),
                None => ui.picture(&IconRef::File(item.path.clone()), small),
            },
            _ => {
                ui.p.fill(small, 12.0, c.track);
                ui.p.icon(sign(item), small, 20.0, c.accent);
            }
        }
    }
    ui.two_lines(&item.name, rect(r.x + 8.0, p.bottom() + 8.0, r.w - 16.0, 32.0), 12.0, 500, if gone { c.dim } else { c.text });
}
