//! Custom app folder dropdown/drop-up menus and folder management panel.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::Island;
use smooth_core::folder_search::{self, EntryKind, SearchHit, SearchMode};
use smooth_core::folders::{Folder, FolderItem, FolderView};
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};
use std::collections::HashSet;

const MENU_PAD: f32 = 8.0;
const ROW_H: f32 = 42.0;
const DOTS_H: f32 = 22.0;
const BAR_RESERVE: f32 = 86.0;

const MANAGE_PAD: f32 = 18.0;
const SIDEBAR_W: f32 = 238.0;

/// Number of items that fit on one page of `What::FolderMenu`.
pub fn folder_menu_capacity(ctx: &Ctx, total_items: usize) -> usize {
    let no_dots = smooth_core::folders::page_capacity(ctx.h, ROW_H, MENU_PAD * 2.0 + BAR_RESERVE);
    if total_items <= no_dots {
        no_dots
    } else {
        smooth_core::folders::page_capacity(ctx.h, ROW_H, MENU_PAD * 2.0 + DOTS_H + BAR_RESERVE)
    }
}

pub fn menu_height(st: &State, ctx: Ctx, id: u64) -> f32 {
    let Some(folder) = st.folder(id) else {
        return MENU_PAD * 2.0 + 82.0;
    };
    if folder.items.is_empty() {
        return MENU_PAD * 2.0 + 82.0;
    }
    let cap = folder_menu_capacity(&ctx, folder.items.len());
    let slice = smooth_core::folders::paginate(folder.items.len(), st.folder_page, cap);
    let rows = if slice.total_pages > 1 { cap } else { (slice.end - slice.start).max(1) } as f32;
    let dots = if slice.total_pages > 1 { DOTS_H + 2.0 } else { 0.0 };
    MENU_PAD * 2.0 + rows * ROW_H + dots
}

pub fn menu_size(st: &State, sh: &Shared, ctx: Ctx, id: u64) -> (f32, f32) {
    let Some(folder) = st.folder(id) else {
        return (220.0, MENU_PAD * 2.0 + 82.0);
    };
    if folder.items.is_empty() {
        let w = sh.measure(tr("Empty folder"), 13.0, 400, None).0.max(sh.measure(tr("Add apps"), 13.0, 600, None).0 + 32.0);
        return ((w + 48.0).clamp(210.0, 280.0).min(ctx.w - 24.0), MENU_PAD * 2.0 + 82.0);
    }
    let name_w = folder.items.iter().map(|it| sh.measure(&st.folder_item_name(it), 13.5, 600, None).0).fold(0.0, f32::max);
    let w = (name_w + 84.0).clamp(220.0, 290.0).min(ctx.w - 24.0);
    (w.ceil(), menu_height(st, ctx, id))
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
    let Some(folder) = st.folder(id) else { return };
    let mut a = ui.p.area().inset(MENU_PAD, MENU_PAD);

    if folder.items.is_empty() {
        ui.center(tr("Empty folder"), a.cut_top(34.0), 13.0, 400, c.dim);
        a.cut_top(8.0);
        ui.button(a.cut_top(34.0).inset(12.0, 0.0), Some(g::ADD), tr("Add apps"), Kind::Normal, Act::Open(What::Folders));
        return;
    }

    let cap = folder_menu_capacity(&ui.ctx, folder.items.len());
    let slice = smooth_core::folders::paginate(folder.items.len(), st.folder_page, cap);

    if slice.total_pages > 1 {
        let dots_r = a.cut_bottom(DOTS_H);
        a.cut_bottom(2.0);
        for (p, hit, on) in page_dots(dots_r, slice.total_pages, slice.page) {
            ui.p.circle(hit.cx(), hit.cy(), if on { 4.2 } else { 3.5 }, if on { c.text } else { c.faint });
            let label = tr("Page {}").replace("{}", &(p + 1).to_string());
            let s = ui.spot(hit, &label, 9.0, Act::FolderPage(p));
            s.role = Role::Radio(on);
            s.glow = Some(8.0);
        }
    }

    for (idx_on_page, item) in folder.items[slice.start..slice.end].iter().enumerate() {
        let row_r = a.cut_top(ROW_H);
        let pill_r = row_r.inset(0.0, 1.0);
        let selected = st.folder_selected == Some(idx_on_page);
        if selected {
            ui.p.fill(pill_r, 11.0, c.accent);
        }
        let name = st.folder_item_name(item);
        let s = ui.spot(pill_r, &name, 11.0, Act::FolderLaunch(folder.id, item.id, false));
        s.alt = Act::Open(What::Menu(Menu::FolderItem(folder.id, item.id)));
        s.role = Role::Radio(selected);
        if selected {
            s.glow = None;
        }

        let mut q = pill_r.inset(10.0, 0.0);
        let icon_r = q.cut_left(26.0).center(26.0, 26.0);
        draw_item_icon(ui, item, icon_r, selected);
        q.cut_left(12.0);
        ui.text(&name, q, 13.5, if selected { 600 } else { 400 }, if selected { c.on_accent } else { c.text });
    }
}

fn draw_item_icon(ui: &Ui, item: &FolderItem, r: Rect, on_accent: bool) {
    let c = ui.c;
    match icon_for_folder_item(item) {
        IconRef::Glyph(gl) => ui.p.icon(gl, r, 17.0, if on_accent { c.on_accent } else { c.text }),
        IconRef::App(k) if item.icon.is_empty() => {
            let key = ui.st.cfg.bar.icons.get(&k).cloned().unwrap_or(k);
            ui.picture(&IconRef::App(key), r);
        }
        other => ui.picture(&other, r),
    }
}

fn draw_folder_icon(ui: &Ui, folder: &Folder, r: Rect, size: f32, col: smooth_core::color::Color) {
    match icon_for_folder(&folder.icon) {
        IconRef::Glyph(gl) => ui.p.icon(gl, r, size, col),
        other => ui.picture(&other, r),
    }
}

pub fn manage_size(_st: &State, ctx: Ctx) -> (f32, f32) {
    (820.0f32.min(ctx.w - 24.0), 600.0f32.min(ctx.h - 48.0))
}

fn selected_folder(st: &State) -> Option<&Folder> {
    st.folder_edit.and_then(|id| st.folder(id)).or_else(|| st.folders.first())
}

pub fn manage_draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(MANAGE_PAD, MANAGE_PAD);

    let mut head = a.cut_top(38.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    if !st.cfg.bar.order.contains(&Island::Folders) {
        head.cut_right(8.0);
        let label = tr("Show on bar");
        let w = ui.p.measure(label, 13.0, 600) + 28.0;
        ui.button(head.cut_right(w).center(w, 32.0), None, label, Kind::Primary, Act::FoldersShowOnBar);
    }
    let badge = head.cut_left(34.0).center(34.0, 34.0);
    ui.p.fill(badge, 10.0, c.accent.alpha(0.16));
    ui.p.icon(g::FOLDER, badge, 16.0, c.accent);
    head.cut_left(12.0);
    ui.text(tr("App folders"), rect(head.x, head.y, head.w, 22.0), 17.5, 600, c.text);
    ui.text(tr("Group apps, shortcuts, and links into bar menus"), rect(head.x, head.y + 21.0, head.w, 16.0), 11.5, 400, c.faint);

    a.cut_top(14.0);
    let mut side = a.cut_left(SIDEBAR_W);
    a.cut_left(14.0);
    ui.p.fill(rect(a.x, a.y, 1.0, a.h), 0.0, c.line);
    a.cut_left(15.0);

    ui.button(side.cut_top(34.0), Some(g::ADD), tr("New folder"), Kind::Primary, Act::FolderCreate);
    side.cut_top(10.0);

    let sel_id = selected_folder(st).map(|f| f.id);
    if st.folders.is_empty() {
        ui.empty(side, g::FOLDER, tr("No folders yet"), tr("Create a folder to get started"));
    } else {
        let len = st.folders.len();
        for (idx, f) in st.folders.iter().enumerate() {
            if side.h < 46.0 {
                break;
            }
            let row_r = side.cut_top(46.0).inset(0.0, 2.0);
            let on = Some(f.id) == sel_id;
            ui.p.fill(row_r, 11.0, if on { c.raised } else { c.card });
            if on {
                ui.p.stroke(row_r, 11.0, 1.2, c.accent.alpha(0.7));
            }
            let label = if f.name.trim().is_empty() { tr("Folder") } else { f.name.as_str() };
            ui.spot(row_r, label, 11.0, Act::FolderSelect(f.id)).role = Role::Radio(on);

            let mut q = row_r.inset(8.0, 0.0);
            let del_r = q.cut_right(24.0).center(22.0, 22.0);
            ui.icon_button(del_r, g::DELETE, tr("Delete"), Act::FolderDelete(f.id)).tip = Some(tr("Delete").into());
            let down_r = q.cut_right(22.0).center(20.0, 20.0);
            if idx + 1 < len {
                ui.icon_button(down_r, g::DOWN, tr("Move down"), Act::FolderMove(f.id, 1)).tip = Some(tr("Move down").into());
            } else {
                ui.p.icon(g::DOWN, down_r, 12.0, c.faint.alpha(0.3));
            }
            let up_r = q.cut_right(22.0).center(20.0, 20.0);
            if idx > 0 {
                ui.icon_button(up_r, g::UP, tr("Move up"), Act::FolderMove(f.id, -1)).tip = Some(tr("Move up").into());
            } else {
                ui.p.icon(g::UP, up_r, 12.0, c.faint.alpha(0.3));
            }

            q.cut_right(4.0);
            let icon_r = q.cut_left(22.0).center(20.0, 20.0);
            draw_folder_icon(ui, f, icon_r, 15.0, if on { c.accent } else { c.dim });
            q.cut_left(8.0);
            ui.text(label, rect(q.x, q.y + 4.0, q.w, 18.0), 13.0, if on { 600 } else { 400 }, c.text);
            let count = plural(f.items.len() as u64, "item", "items", ["rzecz", "rzeczy", "rzeczy"]);
            ui.text(&count, rect(q.x, q.y + 22.0, q.w, 15.0), 11.0, 400, c.faint);
        }
    }

    if let Some(folder) = selected_folder(st) {
        let h = render_manage_content(ui, folder, rect(0.0, 0.0, a.w, 1e5), true);
        ui.out.body = Some((a, h + 8.0));
    } else {
        ui.empty(a, g::FOLDER, tr("No folder selected"), tr("Create a folder on the left to start adding apps"));
    }
}

pub fn manage_body(ui: &mut Ui) {
    let Some(folder) = selected_folder(ui.st).cloned() else { return };
    let a = ui.p.area();
    render_manage_content(ui, &folder, a, false);
}

pub const MAX_SEARCH_ROWS: usize = 8;

/// Ranked smart search hits for the currently selected folder's Add Item panel.
pub fn search_hits(st: &State, folder: &Folder) -> Vec<SearchHit> {
    let q = st.draft(Field::FolderAppSearch).trim();
    let existing: HashSet<String> = folder.items.iter().map(|it| it.target.trim().trim_matches('"').replace('/', "\\").to_ascii_lowercase()).collect();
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
    let settings_h = if has_custom_icon { 168.0 } else { 140.0 };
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
        ui.text(tr("Folder icon"), inner.cut_top(18.0), 11.5, 600, c.dim);
        inner.cut_top(4.0);
        let mut icon_row = inner.cut_top(30.0);
        let browse_lbl = tr("Custom…");
        let browse_w = ui.p.measure(browse_lbl, 13.0, 600) + 38.0;
        ui.button(icon_row.cut_right(browse_w), Some(g::PICTURE), browse_lbl, Kind::Normal, Act::FolderChooseIcon(fid));
        icon_row.cut_right(6.0);
        for (key, glyph) in FOLDER_GLYPHS {
            if icon_row.w < 28.0 {
                break;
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
            let reset_w = ui.p.measure(tr("Reset icon"), 11.5, 600) + 20.0;
            ui.button(custom_r.cut_right(reset_w), None, tr("Reset icon"), Kind::Quiet, Act::FolderIcon(fid, String::new()));
            ui.picture(&IconRef::File(folder.icon.clone()), custom_r.cut_left(20.0).center(20.0, 20.0));
            custom_r.cut_left(8.0);
            ui.text(&folder.icon, custom_r, 11.5, 400, c.dim);
        }
    }

    a.cut_top(14.0);

    // 2. Items section header
    let hdr_r = a.cut_top(34.0);
    if !dry {
        let mut h = hdr_r;
        let title = format!("{} ({})", tr("Items"), folder.items.len());
        if st.folder_adding_item || st.folder_item_edit.is_some() {
            let cancel_act = if st.folder_item_edit.is_some() { Act::FolderItemEdit(fid, None) } else { Act::FolderItemStartAdd(false) };
            let cw = ui.p.measure(tr("Cancel"), 12.5, 600) + 26.0;
            ui.button(h.cut_right(cw).center(cw, 30.0), None, tr("Cancel"), Kind::Normal, cancel_act);
        } else {
            let bw = ui.p.measure(tr("Browse…"), 12.5, 600) + 40.0;
            ui.button(h.cut_right(bw).center(bw, 30.0), Some(g::FOLDER), tr("Browse…"), Kind::Normal, Act::FolderItemBrowse(fid));
            h.cut_right(8.0);
            let aw = ui.p.measure(tr("Add item"), 12.5, 600) + 40.0;
            ui.button(h.cut_right(aw).center(aw, 30.0), Some(g::ADD), tr("Add item"), Kind::Primary, Act::FolderItemStartAdd(true));
        }
        ui.text(&title, h, 14.5, 600, c.text);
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
                let bw = ui.p.measure(tr("Browse…"), 12.0, 600) + 34.0;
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
                    let iw = ui.p.measure(tr("Change icon…"), 12.5, 600) + 36.0;
                    ui.button(btns.cut_left(iw), Some(g::PICTURE), tr("Change icon…"), Kind::Normal, Act::FolderItemChooseIcon(fid, iid));
                    if folder.items.iter().find(|it| it.id == iid).is_some_and(|it| !it.icon.is_empty()) {
                        btns.cut_left(6.0);
                        let rw = ui.p.measure(tr("Reset icon"), 12.5, 600) + 22.0;
                        ui.button(btns.cut_left(rw), None, tr("Reset icon"), Kind::Quiet, Act::FolderItemResetIcon(fid, iid));
                    }
                }
            }
            a.cut_top(10.0);
        } else {
            let hits = search_hits(st, folder);
            let shown = hits.len().min(MAX_SEARCH_ROWS);
            let rows_h = if shown == 0 { 44.0 } else { shown as f32 * 44.0 };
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
                        let count = plural(total, "program", "programs", ["program", "programy", "programów"]);
                        format!("{} · {count}", tr("Apps, EXEs & shortcuts first"))
                    }
                    SearchMode::AllFiles => tr("Searching all files and folders").to_string(),
                };
                ui.text(&status, f.cut_top(18.0), 11.0, 400, c.faint);
                f.cut_top(6.0);

                if shown == 0 {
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

    // 4. Contained items list
    if folder.items.is_empty() {
        let empty_r = a.cut_top(92.0);
        if !dry {
            ui.card(empty_r);
            ui.empty(empty_r, g::APPS, tr("Empty folder"), tr("Add apps, shortcuts, executables, or links"));
        }
    } else {
        let len = folder.items.len();
        for (idx, item) in folder.items.iter().enumerate() {
            let row_r = a.cut_top(56.0).inset(0.0, 2.0);
            if dry {
                continue;
            }
            let editing_this = st.folder_item_edit == Some(item.id);
            ui.p.fill(row_r, 12.0, if editing_this { c.raised } else { c.card });
            if editing_this {
                ui.p.stroke(row_r, 12.0, 1.2, c.accent.alpha(0.7));
            }
            let mut q = row_r.inset(10.0, 0.0);
            draw_item_icon(ui, item, q.cut_left(28.0).center(28.0, 28.0), false);
            q.cut_left(10.0);

            let del_r = q.cut_right(28.0).center(26.0, 26.0);
            ui.icon_button(del_r, g::DELETE, tr("Remove"), Act::FolderItemRemove(fid, item.id)).tip = Some(tr("Remove").into());
            let edit_r = q.cut_right(28.0).center(26.0, 26.0);
            ui.icon_button(edit_r, g::EDIT, tr("Edit…"), Act::FolderItemEdit(fid, Some(item.id))).tip = Some(tr("Edit…").into());
            let ico_r = q.cut_right(28.0).center(26.0, 26.0);
            ui.icon_button(ico_r, g::PICTURE, tr("Change icon…"), Act::FolderItemChooseIcon(fid, item.id)).tip = Some(tr("Change icon…").into());
            if !item.icon.is_empty() {
                let rst_r = q.cut_right(28.0).center(26.0, 26.0);
                ui.icon_button(rst_r, g::RESTART, tr("Reset icon"), Act::FolderItemResetIcon(fid, item.id)).tip = Some(tr("Reset icon").into());
            }
            let down_r = q.cut_right(26.0).center(24.0, 24.0);
            if idx + 1 < len {
                ui.icon_button(down_r, g::DOWN, tr("Move down"), Act::FolderItemMove(fid, item.id, 1)).tip = Some(tr("Move down").into());
            } else {
                ui.p.icon(g::DOWN, down_r, 12.0, c.faint.alpha(0.3));
            }
            let up_r = q.cut_right(26.0).center(24.0, 24.0);
            if idx > 0 {
                ui.icon_button(up_r, g::UP, tr("Move up"), Act::FolderItemMove(fid, item.id, -1)).tip = Some(tr("Move up").into());
            } else {
                ui.p.icon(g::UP, up_r, 12.0, c.faint.alpha(0.3));
            }
            q.cut_right(6.0);

            let name = st.folder_item_name(item);
            ui.text(&name, rect(q.x, q.y + 8.0, q.w, 19.0), 13.5, 600, c.text);
            let sub = if item.args.is_empty() { item.target.clone() } else { format!("{} {}", item.target, item.args) };
            ui.text(&sub, rect(q.x, q.y + 28.0, q.w, 16.0), 11.5, 400, c.dim);
        }
    }

    start_h - a.h
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::{Config, Edge};
    use smooth_core::folders::{add_folder, add_item, menu_rect, paginate};
    use smooth_platform::util::SystemLook;

    fn make_state(total_items: usize, pill_size: f32, edge: Edge) -> (State, u64) {
        let mut cfg = Config::default();
        cfg.bar.pill_size = pill_size;
        cfg.bar.edge = edge;
        let mut st = State::new(cfg, SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        let fid = add_folder(&mut st.folders, "Apps");
        for i in 0..total_items {
            add_item(&mut st.folders, fid, FolderItem { id: 0, name: format!("App {i}"), target: format!(r"C:\Apps\app{i}.exe"), args: String::new(), icon: String::new() });
        }
        (st, fid)
    }

    #[test]
    fn multi_page_menu_keeps_consistent_height() {
        let (mut st, fid) = make_state(7, 1.0, Edge::Bottom);
        for ctx_h in [1080.0, 280.0] {
            let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: ctx_h };
            let cap = folder_menu_capacity(&ctx, 7);
            let total_pages = paginate(7, 0, cap).total_pages;
            assert!(total_pages > 1);
            st.folder_page = 0;
            let h0 = menu_height(&st, ctx, fid);
            for p in 1..total_pages {
                st.folder_page = p;
                assert_eq!(menu_height(&st, ctx, fid), h0, "height changed on page {p} at ctx_h={ctx_h}");
            }
        }
    }

    #[test]
    fn menu_size_fits_menu_rect_and_dots_within_bounds() {
        for ctx_h in [240.0, 280.0, 480.0, 600.0, 720.0, 1080.0] {
            let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: ctx_h };
            for pill_size in [0.8, 1.0, 1.35] {
                for edge in [Edge::Top, Edge::Bottom] {
                    for total_items in [0usize, 1, 5, 7, 100] {
                        let (st, fid) = make_state(total_items, pill_size, edge);
                        let h = menu_height(&st, ctx, fid);
                        let w = 220.0;
                        let bar_h = crate::views::bar::pill_h(&st).max(crate::views::bar::H);
                        let anchor = rect(400.0, if edge == Edge::Bottom { ctx_h - 8.0 - bar_h } else { 8.0 }, 80.0, bar_h);
                        let placed = menu_rect(edge, ctx.w, ctx.h, 8.0, bar_h, anchor, (w, h), 4.0);
                        assert!(h <= placed.h + 0.01, "menu clipped: h={h} > placed.h={} for ctx_h={ctx_h}, pill_size={pill_size}, edge={edge:?}, total_items={total_items}", placed.h);

                        if total_items > 0 {
                            let cap = folder_menu_capacity(&ctx, total_items);
                            let slice = paginate(total_items, 0, cap);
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
