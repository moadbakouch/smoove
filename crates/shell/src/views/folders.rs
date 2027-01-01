//! Custom app folder dropdown/drop-up menus and folder management panel.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::Island;
use smooth_core::folder_search::{self, EntryKind, SearchHit, SearchMode};
use smooth_core::folders::{entries, inside, is_within, tree, Entry, EntryId, Folder, FolderItem, FolderLayout, FolderView, PageSlice, MAX_GRID, MIN_GRID};
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};
use std::collections::HashSet;

const MENU_PAD: f32 = 8.0;
const ROW_H: f32 = 42.0;
const DOTS_H: f32 = 22.0;
/// The way back out of a folder in a folder.
const HEAD_H: f32 = 38.0;
/// One place of a grid, and the icon in it.
const CELL: f32 = 56.0;
const CELL_ICON: f32 = 34.0;
const BAR_RESERVE: f32 = 86.0;

const MANAGE_PAD_X: f32 = 26.0;
const MANAGE_PAD_Y: f32 = 16.0;
const SIDEBAR_MIN: f32 = 158.0;
const SIDEBAR_MAX: f32 = 196.0;
/// A folder in the list on the left, when there are many.
const SIDE_LEAST: f32 = 28.0;

/// The key of the picture of an entry, so that it can be dragged.
fn entry_key(id: EntryId) -> String {
    match id {
        EntryId::Folder(n) => format!("fe:f{n}"),
        EntryId::Item(n) => format!("fe:i{n}"),
    }
}
pub fn entry_of(key: &str) -> Option<EntryId> {
    let key = key.strip_prefix("fe:")?;
    let (kind, n) = (key.get(..1)?, key.get(1..)?.parse().ok()?);
    match kind {
        "f" => Some(EntryId::Folder(n)),
        "i" => Some(EntryId::Item(n)),
        _ => None,
    }
}

/// The part of a folder that its menu shows: this folder or one in it, and one page of that.
pub struct MenuPage<'a> {
    pub folder: &'a Folder,
    pub entries: Vec<Entry<'a>>,
    pub slice: PageSlice,
    pub per_page: usize,
    /// Of a grid; a list has none.
    pub cols: Option<usize>,
    /// The folder to go back to.
    pub back: Option<u64>,
}

impl MenuPage<'_> {
    /// What a click on an entry of this page does.
    pub fn act(&self, on_page: usize, admin: bool) -> Option<Act> {
        self.entries.get(self.slice.start + on_page).map(|e| match e {
            Entry::Folder(f) => Act::FolderEnter(f.id),
            Entry::Item(i) => Act::FolderLaunch(self.folder.id, i.id, admin),
        })
    }
    fn head(&self) -> f32 {
        if self.back.is_some() {
            HEAD_H
        } else {
            0.0
        }
    }
    fn height(&self) -> f32 {
        if self.entries.is_empty() {
            return MENU_PAD * 2.0 + self.head() + 82.0;
        }
        let (cols, tall) = self.cols.map_or((1, ROW_H), |c| (c, CELL));
        let (shown, dots) = if self.slice.total_pages > 1 { (self.per_page, DOTS_H + 2.0) } else { (self.slice.end - self.slice.start, 0.0) };
        MENU_PAD * 2.0 + self.head() + shown.div_ceil(cols) as f32 * tall + dots
    }
}

/// `root`: the folder on the bar.
pub fn menu_page<'a>(st: &'a State, ctx: &Ctx, root: u64) -> Option<MenuPage<'a>> {
    let folder = st.folder(st.folder_shown(root))?;
    let entries = entries(&st.folders, folder.id);
    let back = (folder.id != root).then_some(folder.parent);
    let chrome = MENU_PAD * 2.0 + BAR_RESERVE + if back.is_some() { HEAD_H } else { 0.0 };
    let cols = (folder.layout == FolderLayout::Grid).then(|| {
        let fit = ((ctx.w - 24.0 - MENU_PAD * 2.0) / CELL).floor().max(1.0) as usize;
        (folder.grid().0 as usize).min(fit)
    });
    let capacity = |chrome: f32| match cols {
        Some(c) => c * (((ctx.h - chrome) / CELL).floor().max(1.0) as usize).min(folder.grid().1 as usize),
        None => smooth_core::folders::page_capacity(ctx.h, ROW_H, chrome),
    };
    let mut per_page = capacity(chrome);
    if entries.len() > per_page {
        per_page = capacity(chrome + DOTS_H + 2.0);
    }
    let slice = smooth_core::folders::paginate(entries.len(), st.folder_page, per_page);
    Some(MenuPage { folder, entries, slice, per_page, cols, back })
}

pub fn folder_name(f: &Folder) -> &str {
    if f.name.trim().is_empty() {
        tr("Folder")
    } else {
        &f.name
    }
}

pub fn menu_size(st: &State, sh: &Shared, ctx: Ctx, id: u64) -> (f32, f32) {
    let Some(page) = menu_page(st, &ctx, id) else {
        return (220.0, MENU_PAD * 2.0 + 82.0);
    };
    let most = ctx.w - 24.0;
    let w = if page.entries.is_empty() {
        let w = sh.measure(tr("Empty folder"), 13.0, 400, None).0.max(sh.measure(tr("Add apps"), 13.0, 600, None).0 + 32.0);
        (w + 48.0).clamp(210.0, 280.0)
    } else if let Some(cols) = page.cols {
        cols as f32 * CELL + MENU_PAD * 2.0
    } else {
        let wide = |s: &str| sh.measure(s, 13.5, 600, None).0;
        let names = page.entries.iter().map(|e| match e {
            Entry::Folder(f) => wide(folder_name(f)) + 18.0,
            Entry::Item(i) => wide(&st.folder_item_name(i)),
        });
        (names.fold(0.0, f32::max) + 84.0).clamp(220.0, 290.0)
    };
    (w.min(most).ceil(), page.height())
}

fn page_dots(dots_r: Rect, total_pages: usize, current_page: usize) -> Vec<(usize, Rect, bool)> {
    if total_pages <= 1 {
        return vec![];
    }
    let max_dots = ((dots_r.w - 8.0) / 14.0).floor().max(3.0) as usize;
    let (start, count) = if total_pages <= max_dots {
        (0, total_pages)
    } else {
        let half = max_dots / 2;
        let start = current_page.saturating_sub(half).min(total_pages - max_dots);
        (start, max_dots)
    };
    let step = ((dots_r.w - 8.0) / count as f32).clamp(1.0, 18.0);
    let total_w = count as f32 * step;
    let start_x = (dots_r.cx() - total_w / 2.0).max(dots_r.x + 4.0);
    (0..count)
        .map(|i| {
            let p = start + i;
            let hit = rect(start_x + i as f32 * step, dots_r.y, step, dots_r.h);
            (p, hit, p == current_page)
        })
        .collect()
}

pub fn menu_draw(ui: &mut Ui, id: u64) {
    let (st, c) = (ui.st, ui.c);
    let ctx = ui.ctx;
    let Some(page) = menu_page(st, &ctx, id) else { return };
    let mut a = ui.p.area().inset(MENU_PAD, MENU_PAD);

    if let Some(back) = page.back {
        let r = a.cut_top(HEAD_H).inset(0.0, 1.0);
        // Whatever is dropped here goes back out.
        if st.folder_into == Some(back) {
            ui.p.fill(r, 11.0, c.accent.alpha(0.35));
            ui.p.stroke(r, 11.0, 1.6, c.accent);
        }
        let s = ui.spot(r, &format!("{}: {}", tr("Back"), folder_name(page.folder)), 11.0, Act::FolderEnter(back));
        s.alt = Act::Open(What::Menu(Menu::FolderInside(page.folder.id)));
        if !st.cfg.bar.icon_hover {
            s.glow = None;
        }
        let mut q = r.inset(8.0, 0.0);
        ui.p.icon(g::LEFT, q.cut_left(16.0), 12.0, c.dim);
        q.cut_left(6.0);
        ui.text(folder_name(page.folder), q, 13.5, 600, c.text);
    }

    if page.entries.is_empty() {
        ui.center(tr("Empty folder"), a.cut_top(34.0), 13.0, 400, c.dim);
        a.cut_top(8.0);
        ui.button(a.cut_top(34.0).inset(12.0, 0.0), Some(g::ADD), tr("Add apps"), Kind::Normal, Act::FolderSelect(page.folder.id)).alt = Act::Open(What::Menu(Menu::FolderInside(page.folder.id)));
        return;
    }

    let slice = page.slice;
    if slice.total_pages > 1 {
        let dots_r = a.cut_bottom(DOTS_H);
        a.cut_bottom(2.0);
        for (p, hit, on) in page_dots(dots_r, slice.total_pages, slice.page) {
            ui.p.circle(hit.cx(), hit.cy(), if on { 4.2 } else { 3.5 }, if on { c.text } else { c.faint });
            let label = tr("Page {}").replace("{}", &(p + 1).to_string());
            let s = ui.spot(hit, &label, 9.0, Act::FolderPage(p));
            s.alt = Act::Open(What::Menu(Menu::FolderInside(page.folder.id)));
            s.role = Role::Radio(on);
            s.glow = st.cfg.bar.icon_hover.then_some(8.0);
        }
    }

    for (idx, entry) in page.entries[slice.start..slice.end].iter().enumerate() {
        let r = match page.cols {
            Some(cols) => rect(a.x + (idx % cols) as f32 * CELL, a.y + (idx / cols) as f32 * CELL, CELL, CELL).inset(3.0, 3.0),
            None => a.cut_top(ROW_H).inset(0.0, 1.0),
        };
        let selected = st.folder_selected == Some(idx);
        let radius = if page.cols.is_some() { 13.0 } else { 11.0 };
        match (selected, page.cols) {
            // Colourful icons would drown in the accent.
            (true, Some(_)) => {
                ui.p.fill(r, radius, c.raised);
                ui.p.stroke(r, radius, 1.6, c.accent);
            }
            (true, None) => ui.p.fill(r, radius, c.accent),
            _ => {}
        }
        let (name, alt) = match entry {
            Entry::Folder(f) => (folder_name(f).to_string(), Menu::Folder(f.id)),
            Entry::Item(i) => (st.folder_item_name(i), Menu::FolderItem(page.folder.id, i.id)),
        };
        let s = ui.spot(r, &name, radius, page.act(idx, false).unwrap_or(Act::None));
        s.alt = Act::Open(What::Menu(alt));
        s.role = Role::Radio(selected);
        let key = entry_key(entry.id());
        (s.drag, s.pic) = (Some(key.clone()), Some(key.clone()));
        if selected || !st.cfg.bar.icon_hover {
            s.glow = None;
        }
        if page.cols.is_some() {
            s.tip = Some(name);
            let draw = match entry {
                Entry::Folder(f) => folder_drawn(ui, f),
                Entry::Item(i) => item_drawn(ui, i, 22.0, c.text),
            };
            ui.out.sprites.push(Sprite { key, r: r.center(CELL_ICON, CELL_ICON), draw, magnify: false });
            continue;
        }
        let mut q = r.inset(10.0, 0.0);
        let icon_r = q.cut_left(26.0).center(26.0, 26.0);
        let col = if selected { c.on_accent } else { c.text };
        let draw = match entry {
            Entry::Folder(f) => {
                ui.p.icon(g::RIGHT, q.cut_right(14.0), 11.0, if selected { c.on_accent } else { c.dim });
                if st.folder_into == Some(f.id) {
                    ui.p.stroke(r, 11.0, 1.6, c.accent);
                }
                drawn(ui, icon_for_folder(&f.icon), 17.0, col)
            }
            Entry::Item(i) => item_drawn(ui, i, 17.0, col),
        };
        ui.out.sprites.push(Sprite { key, r: icon_r, draw, magnify: false });
        q.cut_left(12.0);
        ui.text(&name, q, 13.5, if selected { 600 } else { 400 }, col);
    }
}

fn draw_item_icon(ui: &Ui, item: &FolderItem, r: Rect, size: f32, on_accent: bool) {
    let c = ui.c;
    match icon_for_folder_item(item) {
        IconRef::Glyph(gl) => ui.p.icon(gl, r, size, if on_accent { c.on_accent } else { c.text }),
        IconRef::App(k) if item.icon.is_empty() => {
            let key = ui.st.cfg.bar.icons.get(&k).cloned().unwrap_or(k);
            ui.picture(&IconRef::App(key), r);
        }
        other => ui.picture(&other, r),
    }
}

/// An icon as something that moves on its own.
fn drawn(ui: &Ui, icon: IconRef, size: f32, col: smooth_core::color::Color) -> Drawn {
    match icon {
        IconRef::Glyph(gl) => Drawn::Glyph(gl, size, col),
        IconRef::App(k) | IconRef::File(k) => match ui.st.icon(&k) {
            Some(b) => Drawn::Icon(b, 1.0),
            None => Drawn::Letter(ui.st.app_name(&k)),
        },
    }
}
fn item_drawn(ui: &Ui, item: &FolderItem, size: f32, col: smooth_core::color::Color) -> Drawn {
    let icon = match icon_for_folder_item(item) {
        IconRef::App(k) if item.icon.is_empty() => IconRef::App(ui.st.cfg.bar.icons.get(&k).cloned().unwrap_or(k)),
        other => other,
    };
    match drawn(ui, icon, size, col) {
        Drawn::Letter(_) => Drawn::Letter(ui.st.folder_item_name(item)),
        d => d,
    }
}
/// A folder among icons without names: small pictures of what is in it, unless it has an icon of its own.
fn folder_drawn(ui: &Ui, f: &Folder) -> Drawn {
    let small = |e: &Entry| match e {
        Entry::Folder(x) => drawn(ui, icon_for_folder(&x.icon), 11.0, ui.c.text),
        Entry::Item(i) => item_drawn(ui, i, 11.0, ui.c.text),
    };
    let small: Vec<Drawn> = if f.icon.is_empty() { entries(&ui.st.folders, f.id).iter().take(4).map(small).collect() } else { vec![] };
    let own = small.is_empty().then(|| Box::new(drawn(ui, icon_for_folder(&f.icon), 18.0, ui.c.text)));
    Drawn::Folder(own, small, ui.st.folder_into == Some(f.id))
}

fn draw_folder_icon(ui: &Ui, folder: &Folder, r: Rect, size: f32, col: smooth_core::color::Color) {
    match icon_for_folder(&folder.icon) {
        IconRef::Glyph(gl) => ui.p.icon(gl, r, size, col),
        other => ui.picture(&other, r),
    }
}

pub fn manage_size(_st: &State, ctx: Ctx) -> (f32, f32) {
    (super::settings::W.min(ctx.w - 24.0), super::settings::H.min(ctx.h - 48.0))
}

fn selected_folder(st: &State) -> Option<&Folder> {
    st.folder_edit.and_then(|id| st.folder(id)).or_else(|| st.folders.first())
}

pub fn manage_draw(ui: &mut Ui) {
    if !ui.st.draft(Field::SettingsSearch).trim().is_empty() {
        return super::settings::draw(ui, Page::General);
    }
    let (st, c) = (ui.st, ui.c);
    let mut a = super::settings::draw_nav(ui, None, true).inset(MANAGE_PAD_X, MANAGE_PAD_Y);

    let mut head = a.cut_top(48.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    if st.desk != 0 {
        ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::MINIMIZE, tr("Minimise"), Act::Minimize);
    }
    if !st.cfg.bar.order.contains(&Island::Folders) {
        head.cut_right(8.0);
        let label = tr("Show on bar");
        let w = ui.p.measure(label, 13.0, 600) + 28.0;
        ui.button(head.cut_right(w).center(w, 32.0), None, label, Kind::Primary, Act::FoldersShowOnBar);
    }
    super::settings::title(ui, head, Some(Page::Apps), tr("App folders"), tr("Group apps, shortcuts, and links into bar menus"));

    a.cut_top(12.0);
    let side_w = (a.w * 0.28).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
    let mut side = a.cut_left(side_w);
    a.cut_left(12.0);
    ui.p.fill(rect(a.x, a.y, 1.0, a.h), 0.0, c.line);
    a.cut_left(13.0);

    ui.button(side.cut_top(34.0), Some(g::ADD), tr("New folder"), Kind::Primary, Act::FolderCreate);
    side.cut_top(10.0);

    let sel_id = selected_folder(st).map(|f| f.id);
    if st.folders.is_empty() {
        ui.empty(side, g::FOLDER, tr("No folders yet"), tr("Create a folder to get started"));
    } else {
        // All of them if there is room, otherwise what is in a folder only while it is chosen.
        let mut rows = tree(&st.folders);
        if rows.len() as f32 * SIDE_LEAST > side.h {
            let at = sel_id.unwrap_or(0);
            rows.retain(|(_, f)| f.parent == 0 || is_within(&st.folders, at, f.parent));
        }
        let tall = (side.h / rows.len() as f32).clamp(SIDE_LEAST, 46.0).floor();
        for (depth, f) in rows {
            if side.h < tall {
                break;
            }
            let mut row_r = side.cut_top(tall).inset(0.0, if tall > 40.0 { 2.0 } else { 1.0 });
            row_r.cut_left(depth.min(4) as f32 * 14.0);
            let on = Some(f.id) == sel_id;
            ui.p.fill(row_r, 11.0, if on { c.raised } else { c.card });
            if on {
                ui.p.stroke(row_r, 11.0, 1.2, c.accent.alpha(0.7));
            }
            let label = folder_name(f);
            let s = ui.spot(row_r, label, 11.0, Act::FolderSelect(f.id));
            (s.role, s.tip) = (Role::Radio(on), Some(contents(st, f)));

            let mut q = row_r.inset(8.0, 0.0);
            folder_buttons(ui, st, f, &mut q);
            q.cut_right(2.0);
            let icon_r = q.cut_left(22.0).center(20.0, 20.0);
            draw_folder_icon(ui, f, icon_r, 15.0, if on { c.accent } else { c.dim });
            q.cut_left(5.0);
            let weight = if on { 600 } else { 400 };
            if tall > 40.0 {
                ui.text(label, rect(q.x, q.y + 4.0, q.w, 18.0), 13.0, weight, c.text);
                let all = contents(st, f);
                // Next to the buttons there is often only room for the first half.
                let short = if ui.p.measure(&all, 11.0, 400) > q.w { all.split(" · ").next().unwrap_or(&all) } else { &all };
                ui.text(short, rect(q.x, q.y + 22.0, q.w, 15.0), 11.0, 400, c.faint);
            } else {
                ui.text(label, q, 13.0, weight, c.text);
            }
        }
    }

    if let Some(folder) = selected_folder(st) {
        let h = render_manage_content(ui, folder, rect(0.0, 0.0, a.w, 1e5), true);
        ui.out.body = Some((a, h + 8.0));
    } else {
        ui.empty(a, g::FOLDER, tr("No folder selected"), tr("Create a folder on the left to start adding apps"));
    }
}

/// Up, down and away, from the right end of a row.
fn folder_buttons(ui: &mut Ui, st: &State, f: &Folder, q: &mut Rect) {
    let del_r = q.cut_right(24.0).center(22.0, 22.0);
    ui.icon_button(del_r, g::DELETE, tr("Delete"), Act::FolderDelete(f.id)).tip = Some(tr("Delete").into());
    let row: Vec<u64> = inside(&st.folders, f.parent).map(|x| x.id).collect();
    arrows(ui, q, 22.0, row.first() != Some(&f.id), row.last() != Some(&f.id), |by| Act::FolderMove(f.id, by));
}
/// Up and down, from the right end of a row.
fn arrows(ui: &mut Ui, q: &mut Rect, wide: f32, up: bool, down: bool, act: impl Fn(isize) -> Act) {
    for (glyph, label, by, there) in [(g::DOWN, tr("Move down"), 1, down), (g::UP, tr("Move up"), -1, up)] {
        let r = q.cut_right(wide).center(wide - 2.0, wide - 2.0);
        if there {
            ui.icon_button(r, glyph, label, act(by)).tip = Some(label.into());
        } else {
            ui.p.icon(glyph, r, 12.0, ui.c.faint.alpha(0.3));
        }
    }
}

/// How much is in a folder, in words.
fn contents(st: &State, f: &Folder) -> String {
    let items = plural(f.items.len() as u64, "item", "items", ["élément", "éléments"]);
    match inside(&st.folders, f.id).count() as u64 {
        0 => items,
        n => format!("{} · {items}", plural(n, "folder", "folders", ["dossier", "dossiers"])),
    }
}

/// A number with a button on either side.
fn stepper(ui: &mut Ui, r: Rect, name: &str, value: u8, (least, most): (u8, u8), act: impl Fn(u8) -> Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, c.well);
    let mut q = r.inset(3.0, 3.0);
    for (side, glyph, to) in [(q.cut_left(26.0), g::LEFT, value.checked_sub(1).filter(|v| *v >= least)), (q.cut_right(26.0), g::RIGHT, Some(value + 1).filter(|v| *v <= most))] {
        match to {
            Some(v) => drop(ui.icon_button(side, glyph, &format!("{name}: {v}"), act(v))),
            None => ui.p.icon(glyph, side, 12.0, c.faint.alpha(0.3)),
        }
    }
    ui.center(&value.to_string(), q, 13.0, 600, c.text);
}

pub fn manage_body(ui: &mut Ui) {
    if !ui.st.draft(Field::SettingsSearch).trim().is_empty() {
        return super::settings::body(ui, Page::General);
    }
    let Some(folder) = selected_folder(ui.st).cloned() else { return };
    let a = ui.p.area();
    render_manage_content(ui, &folder, a, false);
}

pub const MAX_SEARCH_ROWS: usize = 8;

fn targets(folder: &Folder) -> HashSet<String> {
    folder.items.iter().map(|it| it.target.trim().trim_matches('"').replace('/', "\\").to_ascii_lowercase()).collect()
}

/// A place for a suggestion, and how many games and how many other apps there are at most.
const TILE: (f32, f32) = (98.0, 78.0);
const SUGGESTED: (usize, usize) = (24, 8);

/// Games found on this computer, then the apps used the most. A click adds one. Returns how tall it is.
fn suggestions(ui: &mut Ui, folder: &Folder, area: Rect, dry: bool) -> f32 {
    let (st, c) = (ui.st, ui.c);
    let apps: Vec<(&str, &str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.name.as_str(), a.target.as_str())).collect();
    let mut found = folder_search::suggest(&apps, &st.folder_index, &st.often, &targets(folder), SUGGESTED.0);
    found.often.truncate(SUGGESTED.1);
    let mut a = area;
    let cols = (a.w / TILE.0).floor().max(1.0) as usize;
    for (title, hits) in [(tr("Games on this PC"), &found.games), (tr("Used the most"), &found.often)] {
        if hits.is_empty() {
            continue;
        }
        let head = a.cut_top(24.0);
        let body = a.cut_top(hits.len().div_ceil(cols) as f32 * TILE.1);
        if dry {
            continue;
        }
        ui.text(title, head, 12.0, 600, c.dim);
        let wide = body.w / cols as f32;
        for (i, h) in hits.iter().enumerate() {
            let r = rect(body.x + (i % cols) as f32 * wide, body.y + (i / cols) as f32 * TILE.1, wide, TILE.1).inset(3.0, 3.0);
            ui.p.fill(r, 12.0, c.well);
            let s = ui.spot(r, &h.name, 12.0, Act::FolderItemAddTarget(folder.id, h.name.clone(), h.target.clone()));
            s.tip = Some(h.name.clone());
            let icon = match h.kind {
                EntryKind::App => IconRef::App(st.cfg.bar.icons.get(&h.target).cloned().unwrap_or_else(|| h.target.clone())),
                _ => IconRef::File(h.target.clone()),
            };
            ui.picture(&icon, rect(r.cx() - 16.0, r.y + 9.0, 32.0, 32.0));
            ui.center(&h.name, rect(r.x + 5.0, r.y + 47.0, r.w - 10.0, 18.0), 11.5, 400, c.text);
        }
    }
    if found == Default::default() {
        let r = a.cut_top(44.0);
        if !dry {
            ui.center(tr("Type to search your apps and games"), r, 12.5, 400, c.faint);
        }
    }
    area.h - a.h
}

/// Ranked smart search hits for the currently selected folder's Add Item panel.
pub fn search_hits(st: &State, folder: &Folder) -> Vec<SearchHit> {
    let q = st.draft(Field::FolderAppSearch).trim();
    let existing = targets(folder);
    // Before anything is typed there are suggestions instead.
    if q.is_empty() && st.folder_search_mode == SearchMode::ProgramsOnly {
        return vec![];
    }
    let extra = if st.folder_search_query == q { st.folder_search_extra.as_slice() } else { &[] };
    match st.folder_search_mode {
        SearchMode::ProgramsOnly => {
            let apps: Vec<(&str, &str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.name.as_str(), a.target.as_str())).collect();
            folder_search::search_programs(q, &apps, &st.folder_index, extra, &existing, 32)
        }
        SearchMode::AllFiles => folder_search::search_files(q, extra, &existing, 32),
    }
}

fn kind_badge(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::App => tr("App"),
        EntryKind::Executable => "EXE",
        EntryKind::Shortcut => tr("Shortcut"),
        EntryKind::File => tr("File"),
    }
}

fn render_manage_content(ui: &mut Ui, folder: &Folder, mut a: Rect, dry: bool) -> f32 {
    let start_h = a.h;
    let (st, c) = (ui.st, ui.c);
    let fid = folder.id;

    // 1. Folder settings card
    let has_custom_icon = folder.icon.contains(":\\") || folder.icon.starts_with("\\\\");
    let browse_w = ui.p.measure(tr("Custom…"), 13.0, 600) + 38.0;
    let fit = |w: f32| ((w - 28.0) / 31.0).floor().max(0.0) as usize + 1;
    let (first, full) = (fit(a.w - 28.0 - browse_w - 6.0), fit(a.w - 28.0));
    let more = FOLDER_GLYPHS.len().saturating_sub(first).div_ceil(full);
    let settings_h = if has_custom_icon { 272.0 } else { 244.0 } + more as f32 * 34.0;
    let card_r = a.cut_top(settings_h);
    if !dry {
        ui.card(card_r);
        let mut inner = card_r.inset(14.0, 12.0);

        let top_row = inner.cut_top(54.0);
        let [mut left, mut right] = top_row.columns(2, 12.0)[..] else { return 0.0 };
        ui.text(tr("Folder name"), left.cut_top(18.0), 11.5, 600, c.dim);
        left.cut_top(4.0);
        let name_box = left.cut_top(32.0);
        let mut nb = name_box;
        let apply_r = nb.cut_right(32.0);
        nb.cut_right(4.0);
        ui.field(nb, Field::FolderName, tr("Folder name"), None, 13.0);
        ui.icon_button(apply_r, g::CHECK, tr("Save"), Act::Submit(Field::FolderName)).tip = Some(tr("Save").into());

        ui.text(tr("Display on bar"), right.cut_top(18.0), 11.5, 600, c.dim);
        right.cut_top(4.0);
        ui.segments(
            right.cut_top(32.0),
            &[
                (tr("Icon").to_string(), folder.view == FolderView::Icon, Act::FolderView(fid, FolderView::Icon)),
                (tr("Label").to_string(), folder.view == FolderView::Label, Act::FolderView(fid, FolderView::Label)),
                (tr("Both").to_string(), folder.view == FolderView::Both, Act::FolderView(fid, FolderView::Both)),
            ],
        );

        inner.cut_top(10.0);
        let mut layout_row = inner.cut_top(54.0);
        let (layout, (cols, rows)) = (folder.layout, folder.grid());
        let grid = |n: (u8, u8)| Act::FolderLayout(fid, FolderLayout::Grid, n.0, n.1);
        let is = |n: (u8, u8)| layout == FolderLayout::Grid && (cols, rows) == n;
        let mut left = if layout == FolderLayout::Grid {
            let lw = ((layout_row.w - 10.0) * 0.56).round();
            let l = layout_row.cut_left(lw);
            layout_row.cut_left(10.0);
            l
        } else {
            layout_row
        };
        let right = layout_row;
        ui.text(tr("Menu layout"), left.cut_top(18.0), 11.5, 600, c.dim);
        left.cut_top(4.0);
        ui.segments(
            left.cut_top(32.0),
            &[
                (tr("List").to_string(), layout == FolderLayout::List, Act::FolderLayout(fid, FolderLayout::List, cols, rows)),
                ("3 × 3".to_string(), is((3, 3)), grid((3, 3))),
                ("4 × 4".to_string(), is((4, 4)), grid((4, 4))),
                // A size to start from; the numbers beside it do the rest.
                (
                    tr("Custom").to_string(),
                    layout == FolderLayout::Grid && !is((3, 3)) && !is((4, 4)),
                    if is((3, 3)) || is((4, 4)) || layout == FolderLayout::List { grid((5, 3)) } else { grid((cols, rows)) },
                ),
            ],
        );
        if layout == FolderLayout::Grid {
            let [mut wide, mut tall] = right.columns(2, 8.0)[..] else { return 0.0 };
            ui.text(tr("Columns"), wide.cut_top(18.0), 11.5, 600, c.dim);
            wide.cut_top(4.0);
            stepper(ui, wide.cut_top(32.0), tr("Columns"), cols, (MIN_GRID.0, MAX_GRID.0), |n| grid((n, rows)));
            ui.text(tr("Rows"), tall.cut_top(18.0), 11.5, 600, c.dim);
            tall.cut_top(4.0);
            stepper(ui, tall.cut_top(32.0), tr("Rows"), rows, (MIN_GRID.1, MAX_GRID.1), |n| grid((cols, n)));
        }

        inner.cut_top(10.0);
        ui.text(tr("Folder icon"), inner.cut_top(18.0), 11.5, 600, c.dim);
        inner.cut_top(4.0);
        let mut icon_row = inner.cut_top(30.0);
        let browse_lbl = tr("Custom…");
        ui.button(icon_row.cut_right(browse_w), Some(g::PICTURE), browse_lbl, Kind::Normal, Act::FolderChooseIcon(fid));
        icon_row.cut_right(6.0);
        for (key, glyph) in FOLDER_GLYPHS {
            if icon_row.w < 28.0 {
                inner.cut_top(4.0);
                icon_row = inner.cut_top(30.0);
            }
            let chip = icon_row.cut_left(28.0).center(28.0, 28.0);
            let active = folder.icon == *key || (folder.icon.is_empty() && *key == "glyph:folder");
            ui.p.fill(chip, 8.0, if active { c.accent } else { c.track });
            ui.p.icon(*glyph, chip, 14.0, if active { c.on_accent } else { c.text });
            ui.spot(chip, key.strip_prefix("glyph:").unwrap_or(key), 8.0, Act::FolderIcon(fid, (*key).to_string())).role = Role::Radio(active);
            icon_row.cut_left(3.0);
        }

        if has_custom_icon {
            inner.cut_top(6.0);
            let mut custom_r = inner.cut_top(22.0);
            let reset_w = ui.button_width(false, tr("Reset icon"));
            ui.button(custom_r.cut_right(reset_w), None, tr("Reset icon"), Kind::Quiet, Act::FolderIcon(fid, String::new()));
            ui.picture(&IconRef::File(folder.icon.clone()), custom_r.cut_left(20.0).center(20.0, 20.0));
            custom_r.cut_left(8.0);
            ui.text(&folder.icon, custom_r, 11.5, 400, c.dim);
        }

        inner.cut_top(10.0);
        let mut place = inner.cut_top(30.0);
        ui.text(tr("Folder is in"), place.cut_left(110.0), 12.5, 400, c.dim);
        let at = st.folder(folder.parent).map_or(tr("On the bar"), folder_name);
        let w = (ui.p.measure(at, 13.0, 600) + 48.0).min(place.w);
        ui.button(place.cut_left(w), Some(g::DOWN), at, Kind::Normal, Act::Open(What::Menu(Menu::FolderInto(fid)))).tip = Some(tr("Put it into another folder").into());
    }

    a.cut_top(14.0);

    // 2. Items section header
    let title = format!("{} ({})", tr("Items"), folder.items.len() + inside(&st.folders, fid).count());
    let editing_bar = st.folder_adding_item || st.folder_item_edit.is_some();
    let bw = ui.p.measure(tr("Browse…"), 13.0, 600) + 42.0;
    let aw = ui.p.measure(tr("Add item"), 13.0, 600) + 42.0;
    let sw = ui.p.measure(tr("Add folder"), 13.0, 600) + 42.0;
    let title_w = ui.p.measure(&title, 14.5, 600) + 12.0;
    let stacked = !editing_bar && title_w + bw + aw + sw + 12.0 > a.w;
    let hdr_r = a.cut_top(if stacked { 60.0 } else { 34.0 });
    if !dry {
        let mut h = hdr_r;
        if editing_bar {
            let cancel_act = if st.folder_item_edit.is_some() { Act::FolderItemEdit(fid, None) } else { Act::FolderItemStartAdd(false) };
            let cw = ui.button_width(false, tr("Cancel"));
            ui.button(h.cut_right(cw).center(cw, 30.0), None, tr("Cancel"), Kind::Normal, cancel_act);
            ui.text(&title, h, 14.5, 600, c.text);
        } else if stacked {
            ui.text(&title, h.cut_top(22.0), 14.5, 600, c.text);
            h.cut_top(6.0);
            ui.button(h.cut_left(sw).center(sw, 30.0), Some(g::FOLDER), tr("Add folder"), Kind::Normal, Act::FolderCreateIn(fid)).tip = Some(tr("A new folder inside this one").into());
            h.cut_left(6.0);
            ui.button(h.cut_left(aw).center(aw, 30.0), Some(g::ADD), tr("Add item"), Kind::Primary, Act::FolderItemStartAdd(true));
            h.cut_left(6.0);
            ui.button(h.cut_left(bw).center(bw, 30.0), Some(g::FOLDER), tr("Browse…"), Kind::Normal, Act::FolderItemBrowse(fid));
        } else {
            ui.button(h.cut_right(bw).center(bw, 30.0), Some(g::FOLDER), tr("Browse…"), Kind::Normal, Act::FolderItemBrowse(fid));
            h.cut_right(6.0);
            ui.button(h.cut_right(aw).center(aw, 30.0), Some(g::ADD), tr("Add item"), Kind::Primary, Act::FolderItemStartAdd(true));
            h.cut_right(6.0);
            ui.button(h.cut_right(sw).center(sw, 30.0), Some(g::FOLDER), tr("Add folder"), Kind::Normal, Act::FolderCreateIn(fid)).tip = Some(tr("A new folder inside this one").into());
            ui.text(&title, h, 14.5, 600, c.text);
        }
    }

    a.cut_top(8.0);

    // 3. Add / Edit item panel
    if st.folder_adding_item || st.folder_item_edit.is_some() {
        let editing = st.folder_item_edit.is_some();
        if editing {
            let form_h = 202.0;
            let panel_r = a.cut_top(form_h);
            if !dry {
                ui.card(panel_r);
                let mut f = panel_r.inset(14.0, 12.0);
                ui.text(tr("Edit item"), f.cut_top(22.0), 13.5, 600, c.text);
                f.cut_top(6.0);

                let mut row = f.cut_top(34.0);
                ui.text(tr("Name"), row.cut_left(82.0), 12.5, 400, c.dim);
                ui.field(row, Field::FolderItemName, tr("Display name"), None, 13.0);
                f.cut_top(4.0);

                let mut row = f.cut_top(34.0);
                ui.text(tr("Target"), row.cut_left(82.0), 12.5, 400, c.dim);
                let bw = ui.button_width(true, tr("Browse…"));
                ui.button(row.cut_right(bw), Some(g::FOLDER), tr("Browse…"), Kind::Normal, Act::FolderItemBrowse(fid));
                row.cut_right(6.0);
                ui.field(row, Field::FolderItemTarget, tr("Path, app ID, or https://…"), None, 13.0);
                f.cut_top(4.0);

                let mut row = f.cut_top(34.0);
                ui.text(tr("Arguments"), row.cut_left(82.0), 12.5, 400, c.dim);
                ui.field(row, Field::FolderItemArgs, tr("Optional arguments"), None, 13.0);
                f.cut_top(8.0);

                let mut btns = f.cut_top(32.0);
                let sw = ui.p.measure(tr("Save"), 13.0, 600) + 38.0;
                ui.button(btns.cut_right(sw), Some(g::SAVE), tr("Save"), Kind::Primary, Act::FolderItemSave(fid));
                btns.cut_right(8.0);
                let cw = ui.p.measure(tr("Cancel"), 13.0, 600) + 26.0;
                ui.button(btns.cut_right(cw), None, tr("Cancel"), Kind::Normal, Act::FolderItemEdit(fid, None));

                if let Some(iid) = st.folder_item_edit {
                    let iw = ui.button_width(true, tr("Change icon…"));
                    ui.button(btns.cut_left(iw), Some(g::PICTURE), tr("Change icon…"), Kind::Normal, Act::FolderItemChooseIcon(fid, iid));
                    if folder.items.iter().find(|it| it.id == iid).is_some_and(|it| !it.icon.is_empty()) {
                        btns.cut_left(6.0);
                        let rw = ui.button_width(false, tr("Reset icon"));
                        ui.button(btns.cut_left(rw), None, tr("Reset icon"), Kind::Quiet, Act::FolderItemResetIcon(fid, iid));
                    }
                }
            }
            a.cut_top(10.0);
        } else {
            let hits = search_hits(st, folder);
            let shown = hits.len().min(MAX_SEARCH_ROWS);
            let fresh = st.folder_search_mode == SearchMode::ProgramsOnly && st.draft(Field::FolderAppSearch).trim().is_empty();
            let rows_h = match shown {
                _ if fresh => suggestions(ui, folder, rect(0.0, 0.0, a.w - 28.0, 1e4), true),
                0 => 44.0,
                n => n as f32 * 44.0,
            };
            let manual_h = if st.folder_manual_form { 174.0 } else { 0.0 };
            // 24 (pad) + 30 (head) + 8 + 34 (search) + 4 + 18 (status) + 6 + rows_h + 8 + 32 (footer) + manual_h
            let panel_h = 164.0 + rows_h + manual_h;
            let panel_r = a.cut_top(panel_h);
            if !dry {
                ui.card(panel_r);
                let mut f = panel_r.inset(14.0, 12.0);
                let mut head = f.cut_top(30.0);
                let mode = st.folder_search_mode;
                if mode == SearchMode::ProgramsOnly {
                    let ref_r = head.cut_right(28.0).center(26.0, 26.0);
                    ui.icon_button(ref_r, g::RESTART, tr("Refresh index"), Act::FolderIndexRefresh).tip = Some(tr("Refresh index").into());
                    head.cut_right(6.0);
                }
                let seg_w = 210.0f32.min(head.w * 0.55);
                ui.segments(
                    head.cut_right(seg_w),
                    &[
                        (tr("Apps & EXEs").to_string(), mode == SearchMode::ProgramsOnly, Act::FolderSearchMode(SearchMode::ProgramsOnly)),
                        (tr("All files").to_string(), mode == SearchMode::AllFiles, Act::FolderSearchMode(SearchMode::AllFiles)),
                    ],
                );
                ui.text(tr("Smart search"), head, 13.5, 600, c.text);
                f.cut_top(8.0);

                let placeholder = match mode {
                    SearchMode::ProgramsOnly => tr("Search apps, games, EXEs, or shortcuts…"),
                    SearchMode::AllFiles => tr("Search all files and folders…"),
                };
                ui.field(f.cut_top(34.0), Field::FolderAppSearch, placeholder, Some(g::SEARCH), 13.0);
                f.cut_top(4.0);

                let status = match mode {
                    SearchMode::ProgramsOnly if st.folder_indexing => tr("Indexing apps, games, and shortcuts…").to_string(),
                    SearchMode::ProgramsOnly => {
                        let total = (st.apps.len() + st.folder_index.len()) as u64;
                        let count = plural(total, "program", "programs", ["programme", "programmes"]);
                        format!("{} · {count}", tr("Apps, EXEs & shortcuts first"))
                    }
                    SearchMode::AllFiles => tr("Searching all files and folders").to_string(),
                };
                ui.text(&status, f.cut_top(18.0), 11.0, 400, c.faint);
                f.cut_top(6.0);

                if fresh {
                    suggestions(ui, folder, f.cut_top(rows_h), false);
                } else if shown == 0 {
                    let q = st.draft(Field::FolderAppSearch).trim();
                    let msg = match mode {
                        SearchMode::ProgramsOnly => tr("No matching app, EXE, or shortcut"),
                        SearchMode::AllFiles if q.chars().count() < 2 => tr("Type at least 2 characters to search files"),
                        SearchMode::AllFiles => tr("Nothing matches"),
                    };
                    ui.center(msg, f.cut_top(44.0), 12.5, 400, c.faint);
                } else {
                    let sel = st.folder_search_selected.min(shown - 1);
                    let kb_active = st.field == Some(Field::FolderAppSearch);
                    for (idx, hit) in hits.iter().take(shown).enumerate() {
                        let row_r = f.cut_top(44.0).inset(0.0, 1.5);
                        let highlighted = kb_active && idx == sel;
                        if highlighted {
                            ui.p.fill(row_r, 10.0, c.raised);
                            ui.p.stroke(row_r, 10.0, 1.0, c.accent.alpha(0.55));
                        }
                        let act = if hit.added { Act::None } else { Act::FolderItemAddTarget(fid, hit.name.clone(), hit.target.clone()) };
                        let s = ui.spot(row_r, &hit.name, 10.0, act);
                        if hit.added {
                            s.glow = None;
                        }
                        let mut q = row_r.inset(8.0, 0.0);
                        let icon = match hit.kind {
                            EntryKind::App => {
                                let key = st.cfg.bar.icons.get(&hit.target).cloned().unwrap_or_else(|| hit.target.clone());
                                IconRef::App(key)
                            }
                            EntryKind::Executable | EntryKind::Shortcut | EntryKind::File => IconRef::File(hit.target.clone()),
                        };
                        ui.picture(&icon, q.cut_left(26.0).center(24.0, 24.0));
                        q.cut_left(10.0);

                        let tag = if hit.added { tr("Added") } else { tr("Add") };
                        let tw = ui.p.measure(tag, 12.0, 600) + 10.0;
                        ui.right(tag, q.cut_right(tw), 12.0, 600, if hit.added { c.dim } else { c.accent });
                        q.cut_right(6.0);

                        let badge = kind_badge(hit.kind);
                        let bw = ui.p.measure(badge, 10.5, 600) + 12.0;
                        let badge_r = q.cut_right(bw).center(bw, 19.0);
                        ui.p.fill(badge_r, 6.0, c.track);
                        ui.center(badge, badge_r, 10.5, 600, c.dim);
                        q.cut_right(8.0);

                        if hit.sub.is_empty() {
                            ui.text(&hit.name, q, 13.0, if highlighted { 600 } else { 400 }, c.text);
                        } else {
                            ui.text(&hit.name, rect(q.x, q.y + 4.0, q.w, 18.0), 13.0, if highlighted { 600 } else { 400 }, c.text);
                            ui.text(&hit.sub, rect(q.x, q.y + 22.0, q.w, 15.0), 11.0, 400, c.faint);
                        }
                    }
                }

                f.cut_top(8.0);
                let mut foot = f.cut_top(32.0);
                let (alt_label, alt_act) = match mode {
                    SearchMode::ProgramsOnly => (tr("Search in files"), Act::FolderSearchMode(SearchMode::AllFiles)),
                    SearchMode::AllFiles => (tr("Back to apps & EXEs"), Act::FolderSearchMode(SearchMode::ProgramsOnly)),
                };
                let alt_w = ui.p.measure(alt_label, 13.0, 600) + 30.0;
                ui.button(foot.cut_left(alt_w), None, alt_label, Kind::Normal, alt_act);
                foot.cut_left(6.0);
                let br_w = ui.p.measure(tr("Browse…"), 13.0, 600) + 52.0;
                ui.button(foot.cut_left(br_w), Some(g::FOLDER), tr("Browse…"), Kind::Normal, Act::FolderItemBrowse(fid));

                let man_lbl = tr("Custom path or URL");
                let man_w = (ui.p.measure(man_lbl, 13.0, 600) + 52.0).min(foot.w);
                ui.button(foot.cut_right(man_w), Some(if st.folder_manual_form { g::UP } else { g::DOWN }), man_lbl, Kind::Quiet, Act::FolderItemToggleManual);

                if st.folder_manual_form {
                    f.cut_top(10.0);
                    ui.p.fill(rect(f.x, f.y, f.w, 1.0), 0.0, c.line);
                    f.cut_top(10.0);

                    let mut row = f.cut_top(34.0);
                    ui.text(tr("Name"), row.cut_left(82.0), 12.5, 400, c.dim);
                    ui.field(row, Field::FolderItemName, tr("Display name"), None, 13.0);
                    f.cut_top(4.0);

                    let mut row = f.cut_top(34.0);
                    ui.text(tr("Target"), row.cut_left(82.0), 12.5, 400, c.dim);
                    ui.field(row, Field::FolderItemTarget, tr("Path, app ID, or https://…"), None, 13.0);
                    f.cut_top(4.0);

                    let mut row = f.cut_top(34.0);
                    ui.text(tr("Arguments"), row.cut_left(82.0), 12.5, 400, c.dim);
                    ui.field(row, Field::FolderItemArgs, tr("Optional arguments"), None, 13.0);
                    f.cut_top(8.0);

                    let mut btns = f.cut_top(32.0);
                    let sw = ui.p.measure(tr("Save"), 13.0, 600) + 38.0;
                    ui.button(btns.cut_right(sw), Some(g::SAVE), tr("Save"), Kind::Primary, Act::FolderItemSave(fid));
                }
            }
            a.cut_top(10.0);
        }
    }

    // 4. What is in it, in the order of the menu
    let all = entries(&st.folders, fid);
    if all.is_empty() {
        let empty_r = a.cut_top(92.0);
        if !dry {
            ui.card(empty_r);
            ui.empty(empty_r, g::APPS, tr("Empty folder"), tr("Add apps, shortcuts, executables, or links"));
        }
    }
    for (idx, entry) in all.iter().enumerate() {
        let row_r = a.cut_top(56.0).inset(0.0, 2.0);
        if dry {
            continue;
        }
        let editing = matches!(entry, Entry::Item(i) if st.folder_item_edit == Some(i.id));
        ui.p.fill(row_r, 12.0, if editing { c.raised } else { c.card });
        if editing {
            ui.p.stroke(row_r, 12.0, 1.2, c.accent.alpha(0.7));
        }
        let mut q = row_r.inset(10.0, 0.0);
        let icon_r = q.cut_left(28.0).center(28.0, 28.0);
        q.cut_left(10.0);
        let button = |ui: &mut Ui, q: &mut Rect, glyph, label: &str, act| ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), glyph, label, act).tip = Some(label.into());
        let (name, sub) = match entry {
            Entry::Folder(f) => {
                ui.spot(row_r, folder_name(f), 12.0, Act::FolderSelect(f.id)).alt = Act::Open(What::Menu(Menu::Folder(f.id)));
                draw_folder_icon(ui, f, icon_r, 18.0, c.accent);
                ui.p.icon(g::RIGHT, q.cut_right(28.0), 12.0, c.dim);
                button(ui, &mut q, g::DELETE, tr("Delete"), Act::FolderDelete(f.id));
                (folder_name(f).to_string(), contents(st, f))
            }
            Entry::Item(item) => {
                draw_item_icon(ui, item, icon_r, 17.0, false);
                button(ui, &mut q, g::DELETE, tr("Remove"), Act::FolderItemRemove(fid, item.id));
                button(ui, &mut q, g::EDIT, tr("Edit…"), Act::FolderItemEdit(fid, Some(item.id)));
                button(ui, &mut q, g::PICTURE, tr("Change icon…"), Act::FolderItemChooseIcon(fid, item.id));
                if !item.icon.is_empty() {
                    button(ui, &mut q, g::RESTART, tr("Reset icon"), Act::FolderItemResetIcon(fid, item.id));
                }
                // The id of an app tells nobody anything.
                let target = if item.target.contains(['\\', ':']) { item.target.as_str() } else { tr("App") };
                (st.folder_item_name(item), if item.args.is_empty() { target.to_string() } else { format!("{target} {}", item.args) })
            }
        };
        arrows(ui, &mut q, 26.0, idx > 0, idx + 1 < all.len(), |by| Act::FolderEntryMove(fid, entry.id(), by));
        q.cut_right(6.0);
        ui.text(&name, rect(q.x, q.y + 8.0, q.w, 19.0), 13.5, 600, c.text);
        ui.text(&sub, rect(q.x, q.y + 28.0, q.w, 16.0), 11.5, 400, c.dim);
    }

    start_h - a.h
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::{Config, Edge};
    use smooth_core::folders::{add_folder, add_item, menu_rect, set_layout};
    use smooth_platform::util::SystemLook;

    fn make_state(total_items: usize, pill_size: f32, edge: Edge) -> (State, u64) {
        let mut cfg = Config::default();
        cfg.bar.pill_size = pill_size;
        cfg.bar.edge = edge;
        let mut st = State::new(cfg, SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false });
        let fid = add_folder(&mut st.folders, "Apps");
        for i in 0..total_items {
            add_item(&mut st.folders, fid, FolderItem { id: 0, name: format!("App {i}"), target: format!(r"C:\Apps\app{i}.exe"), args: String::new(), icon: String::new() });
        }
        (st, fid)
    }

    #[test]
    fn multi_page_menu_keeps_consistent_height() {
        for layout in [FolderLayout::List, FolderLayout::Grid] {
            let (mut st, fid) = make_state(11, 1.0, Edge::Bottom);
            set_layout(&mut st.folders, fid, layout, 3, 3);
            for ctx_h in [1080.0, 280.0] {
                let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: ctx_h };
                st.folder_page = 0;
                let (h0, total_pages) = menu_page(&st, &ctx, fid).map(|p| (p.height(), p.slice.total_pages)).unwrap();
                assert!(total_pages > 1);
                for p in 1..total_pages {
                    st.folder_page = p;
                    assert_eq!(menu_page(&st, &ctx, fid).unwrap().height(), h0, "height changed on page {p} at ctx_h={ctx_h}");
                }
            }
        }
    }

    #[test]
    fn a_grid_is_as_large_as_chosen_and_as_the_screen_allows() {
        let (mut st, fid) = make_state(40, 1.0, Edge::Bottom);
        let sh = crate::layout::tests::shared();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        for (cols, rows) in [(2u8, 1u8), (3, 3), (4, 4), (5, 2), (8, 5)] {
            set_layout(&mut st.folders, fid, FolderLayout::Grid, cols, rows);
            let p = menu_page(&st, &ctx, fid).unwrap();
            assert_eq!((p.cols, p.per_page), (Some(cols as usize), (cols * rows) as usize));
            assert_eq!(menu_size(&st, &sh, ctx, fid).0, cols as f32 * CELL + MENU_PAD * 2.0);
        }
        set_layout(&mut st.folders, fid, FolderLayout::Grid, 8, 8);
        let p = menu_page(&st, &Ctx { apps: 0, monitor: 1, w: 300.0, h: 360.0 }, fid).unwrap();
        assert!(p.cols.unwrap() < 8 && p.per_page < 64 && p.height() <= 360.0 - BAR_RESERVE);
        // A few icons do not leave empty rows.
        let (mut st, fid) = make_state(4, 1.0, Edge::Bottom);
        set_layout(&mut st.folders, fid, FolderLayout::Grid, 3, 3);
        assert_eq!(menu_page(&st, &ctx, fid).unwrap().height(), MENU_PAD * 2.0 + CELL * 2.0);
    }

    #[test]
    fn everything_in_a_menu_can_be_dragged() {
        for id in [EntryId::Folder(3), EntryId::Item(3), EntryId::Item(u64::MAX)] {
            assert_eq!(entry_of(&entry_key(id)), Some(id));
        }
        for other in ["", "fe:", "fe:x1", "fe:i", "fe:ié", "pa:Notes", "qc:volume"] {
            assert_eq!(entry_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_folder_in_a_folder_opens_in_its_place_and_leads_back() {
        let (mut st, top) = make_state(2, 1.0, Edge::Bottom);
        let sub = add_folder(&mut st.folders, "Sub");
        assert!(smooth_core::folders::set_parent(&mut st.folders, sub, top));
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        let p = menu_page(&st, &ctx, top).unwrap();
        assert!(p.entries.len() == 3 && p.back.is_none());
        assert!(matches!(p.act(0, false), Some(Act::FolderEnter(id)) if id == sub));
        assert!(matches!(p.act(1, false), Some(Act::FolderLaunch(f, 1, false)) if f == top));
        st.folder_at = Some(sub);
        let p = menu_page(&st, &ctx, top).unwrap();
        assert!(p.folder.id == sub && p.back == Some(top) && p.act(0, false).is_none());
        // What is no longer in there is not shown there.
        assert!(smooth_core::folders::set_parent(&mut st.folders, sub, 0));
        assert_eq!(menu_page(&st, &ctx, top).unwrap().folder.id, top);
    }

    #[test]
    fn menu_size_fits_menu_rect_and_dots_within_bounds() {
        for ctx_h in [240.0, 280.0, 480.0, 600.0, 720.0, 1080.0] {
            let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: ctx_h };
            for pill_size in [0.8, 1.0, 1.35] {
                for edge in [Edge::Top, Edge::Bottom] {
                    for (total_items, layout) in [0usize, 1, 5, 7, 100].into_iter().flat_map(|n| [(n, FolderLayout::List), (n, FolderLayout::Grid)]) {
                        let (mut st, fid) = make_state(total_items, pill_size, edge);
                        set_layout(&mut st.folders, fid, layout, 4, 8);
                        let page = menu_page(&st, &ctx, fid).unwrap();
                        let h = page.height();
                        let w = 220.0;
                        let bar_h = crate::views::bar::pill_h(&st).max(crate::views::bar::H);
                        let anchor = rect(400.0, if edge == Edge::Bottom { ctx_h - 8.0 - bar_h } else { 8.0 }, 80.0, bar_h);
                        let placed = menu_rect(edge, ctx.w, ctx.h, 8.0, bar_h, anchor, (w, h), 4.0);
                        assert!(h <= placed.h + 0.01, "menu clipped: h={h} > placed.h={} for ctx_h={ctx_h}, pill_size={pill_size}, edge={edge:?}, total_items={total_items}", placed.h);

                        if total_items > 0 {
                            let slice = page.slice;
                            if slice.total_pages > 1 {
                                let dots_r = rect(MENU_PAD, h - MENU_PAD - DOTS_H, w - MENU_PAD * 2.0, DOTS_H);
                                for current in [0, slice.total_pages / 2, slice.total_pages - 1] {
                                    let dots = page_dots(dots_r, slice.total_pages, current);
                                    assert!(!dots.is_empty());
                                    assert!(dots.iter().any(|(_, _, active)| *active));
                                    for (p, hit, _) in dots {
                                        assert!(p < slice.total_pages);
                                        assert!(
                                            hit.x >= dots_r.x - 0.01 && hit.right() <= dots_r.right() + 0.01,
                                            "dot overflows dots_r: hit={hit:?}, dots_r={dots_r:?}, total_pages={}",
                                            slice.total_pages
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
