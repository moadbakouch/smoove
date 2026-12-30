//! Custom app folders: data model, persistence, pagination, menu placement, and target helpers.
use crate::config::Edge;
use crate::layout::move_item;
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const DEFAULT_PAGE_SIZE: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FolderView {
    Label,
    Icon,
    #[default]
    Both,
}

/// How the menu of a folder shows what is in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FolderLayout {
    /// Icons with their names, one below the other.
    #[default]
    List,
    /// Only icons, in `cols` by `rows`.
    Grid,
}

/// The smallest and largest grid, and the usual one, as columns and rows.
pub const MIN_GRID: (u8, u8) = (2, 1);
pub const MAX_GRID: (u8, u8) = (8, 8);
pub const USUAL_GRID: (u8, u8) = (3, 3);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderItem {
    pub id: u64,
    pub name: String,
    pub target: String,
    pub args: String,
    /// Built-in glyph (`"glyph:<name>"`), custom image path (`:\` or `\\`), or empty (`""`) for target/default icon.
    pub icon: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub view: FolderView,
    /// Built-in glyph (`"glyph:<name>"`), custom image path (`:\` or `\\`), or empty (`""` = `"glyph:folder"`).
    pub icon: String,
    /// The folder it is in; 0 for one on the bar.
    pub parent: u64,
    pub layout: FolderLayout,
    pub cols: u8,
    pub rows: u8,
    /// How folders and items follow each other in here. Who is not in it comes after the others.
    pub order: Vec<EntryId>,
    pub items: Vec<FolderItem>,
}

impl Folder {
    /// Columns and rows of the grid, also when none was ever chosen.
    pub fn grid(&self) -> (u8, u8) {
        let or = |v: u8, usual: u8, least: u8, most: u8| if v == 0 { usual } else { v.clamp(least, most) };
        (or(self.cols, USUAL_GRID.0, MIN_GRID.0, MAX_GRID.0), or(self.rows, USUAL_GRID.1, MIN_GRID.1, MAX_GRID.1))
    }
}

/// Something in a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntryId {
    Folder(u64),
    Item(u64),
}

/// What the menu of a folder lists: the folders in it, then its items, unless they were arranged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry<'a> {
    Folder(&'a Folder),
    Item(&'a FolderItem),
}

impl Entry<'_> {
    pub fn id(&self) -> EntryId {
        match self {
            Entry::Folder(f) => EntryId::Folder(f.id),
            Entry::Item(i) => EntryId::Item(i.id),
        }
    }
}

/// The folders right inside `id`, or those on the bar for 0, in the order they are shown.
pub fn inside(folders: &[Folder], id: u64) -> impl Iterator<Item = &Folder> {
    let v: Vec<&Folder> = match id {
        0 => folders.iter().filter(|f| f.parent == 0).collect(),
        _ => entries(folders, id).into_iter().filter_map(|e| if let Entry::Folder(f) = e { Some(f) } else { None }).collect(),
    };
    v.into_iter()
}

pub fn entries(folders: &[Folder], id: u64) -> Vec<Entry<'_>> {
    let Some(top) = folders.iter().find(|f| f.id == id && id != 0) else { return vec![] };
    let mut v: Vec<Entry> = folders.iter().filter(|f| f.parent == id).map(Entry::Folder).chain(top.items.iter().map(Entry::Item)).collect();
    v.sort_by_key(|e| top.order.iter().position(|o| *o == e.id()).unwrap_or(usize::MAX));
    v
}

/// Give an entry of a folder the place `to` among the others.
pub fn move_entry(folders: &mut [Folder], folder: u64, id: EntryId, to: usize) -> bool {
    let mut order: Vec<EntryId> = entries(folders, folder).iter().map(Entry::id).collect();
    let Some(from) = order.iter().position(|e| *e == id) else { return false };
    let to = to.min(order.len() - 1);
    if from == to {
        return false;
    }
    move_item(&mut order, from, to);
    if let Some(f) = folders.iter_mut().find(|f| f.id == folder) {
        f.order = order;
    }
    true
}

/// Take an entry out of `folder` and put it into the folder `to`, after what is there.
pub fn move_into(folders: &mut [Folder], folder: u64, id: EntryId, to: u64) -> bool {
    let item = match id {
        EntryId::Folder(f) => {
            let mut order: Vec<EntryId> = entries(folders, to).iter().map(Entry::id).collect();
            if !folders.iter().any(|x| x.id == f && x.parent == folder) || !set_parent(folders, f, to) {
                return false;
            }
            if let Some(src) = folders.iter_mut().find(|x| x.id == folder) {
                src.order.retain(|e| *e != id);
            }
            order.push(id);
            if let Some(t) = folders.iter_mut().find(|x| x.id == to) {
                t.order = order;
            }
            return true;
        }
        EntryId::Item(i) => i,
    };
    if folder == to || !folders.iter().any(|f| f.id == to) {
        return false;
    }
    let Some(from) = folders.iter_mut().find(|f| f.id == folder) else { return false };
    let Some(at) = from.items.iter().position(|i| i.id == item) else { return false };
    let mut item = from.items.remove(at);
    from.order.retain(|e| *e != EntryId::Item(item.id));
    if let Some(f) = folders.iter_mut().find(|f| f.id == to) {
        if f.items.iter().any(|i| i.id == item.id) {
            item.id = next_id(f.items.iter().map(|i| i.id));
        }
        let moved_id = item.id;
        f.items.push(item);
        if !f.order.is_empty() && !f.order.contains(&EntryId::Item(moved_id)) {
            f.order.push(EntryId::Item(moved_id));
        }
    }
    true
}

/// Whether `id` is `top` or somewhere in it.
pub fn is_within(folders: &[Folder], id: u64, top: u64) -> bool {
    let mut at = id;
    // No way up is longer than there are folders, so a circle ends too.
    for _ in 0..=folders.len() {
        if at == top {
            return true;
        }
        match folders.iter().find(|f| f.id == at) {
            Some(f) if f.parent != 0 => at = f.parent,
            _ => return false,
        }
    }
    false
}

/// All of them with how deep they are, each followed by what is in it.
pub fn tree(folders: &[Folder]) -> Vec<(usize, &Folder)> {
    fn add<'a>(all: &'a [Folder], id: u64, depth: usize, out: &mut Vec<(usize, &'a Folder)>) {
        for f in inside(all, id) {
            if out.len() < all.len() {
                out.push((depth, f));
                add(all, f.id, depth + 1, out);
            }
        }
    }
    let mut out = Vec::with_capacity(folders.len());
    add(folders, 0, 0, &mut out);
    out
}

/// Put a folder into another one, or on the bar with 0. It cannot go into itself or what is in it.
pub fn set_parent(folders: &mut [Folder], id: u64, parent: u64) -> bool {
    if parent != 0 && (!folders.iter().any(|f| f.id == parent) || is_within(folders, parent, id)) {
        return false;
    }
    // As a plain list it takes on the icons of the folder it goes into, like one that is made there.
    let icons = folders.iter().find(|f| f.id == parent && f.layout == FolderLayout::Grid).map(Folder::grid);
    match folders.iter_mut().find(|f| f.id == id) {
        Some(f) if f.parent != parent => {
            f.parent = parent;
            if let Some((cols, rows)) = icons.filter(|_| f.layout == FolderLayout::List) {
                (f.layout, f.cols, f.rows) = (FolderLayout::Grid, cols, rows);
            }
            true
        }
        _ => false,
    }
}

pub fn set_layout(folders: &mut [Folder], id: u64, layout: FolderLayout, cols: u8, rows: u8) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == id) else {
        return false;
    };
    (f.layout, f.cols, f.rows) = (layout, cols, rows);
    (f.cols, f.rows) = f.grid();
    true
}

/// Change places with the one before or after it in the same folder, or on the bar.
pub fn shift_folder(folders: &mut [Folder], id: u64, by: isize) -> bool {
    let Some(parent) = folders.iter().find(|f| f.id == id).map(|f| f.parent) else {
        return false;
    };
    let row: Vec<u64> = inside(folders, parent).map(|f| f.id).collect();
    let at = row.iter().position(|i| *i == id).unwrap_or(0);
    let Some(other) = at.checked_add_signed(by).and_then(|to| row.get(to)).copied().filter(|o| *o != id) else {
        return false;
    };
    if parent != 0 {
        let to = entries(folders, parent).iter().position(|e| e.id() == EntryId::Folder(other)).unwrap_or(0);
        return move_entry(folders, parent, EntryId::Folder(id), to);
    }
    let place = |id: u64| folders.iter().position(|f| f.id == id);
    if let (Some(a), Some(b)) = (place(id), place(other)) {
        folders.swap(a, b);
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

/// Where the arrow keys lead in a grid of `cols` by `rows` on several pages, from entry `at` of
/// `total`. Past the edge of a page comes the next one.
pub fn step_in_grid(at: Option<usize>, step: Step, cols: usize, total: usize) -> usize {
    let (cols, last) = (cols.max(1), total.saturating_sub(1));
    let Some(at) = at.map(|a| a.min(last)) else { return 0 };
    match step {
        Step::Left => at.saturating_sub(1),
        Step::Right => (at + 1).min(last),
        Step::Up => at.checked_sub(cols).unwrap_or(at),
        // Into a last row that is not full.
        Step::Down if at / cols < last / cols => (at + cols).min(last),
        Step::Down => at,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuDirection {
    DropUp,
    DropDown,
    DropRight,
    DropLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSlice {
    pub page: usize,
    pub total_pages: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    AppId,
    Executable,
    Shortcut,
    Url,
    File,
}

fn next_unused_id(seen: &mut HashSet<u64>, mut cursor: u64) -> u64 {
    loop {
        cursor = cursor.wrapping_add(1).max(1);
        if seen.insert(cursor) {
            return cursor;
        }
    }
}

fn next_id(used: impl Iterator<Item = u64>) -> u64 {
    let mut seen = HashSet::new();
    let mut max = 0u64;
    for id in used {
        if id != 0 {
            seen.insert(id);
            max = max.max(id);
        }
    }
    next_unused_id(&mut seen, max)
}

/// Ensures all folder and item IDs are non-zero and unique, normalizes targets/icons,
/// fills missing item display names from targets, and guarantees a non-empty name for label folders.
pub fn repair(folders: &mut [Folder]) {
    let mut next_fid = folders.iter().map(|f| f.id).max().unwrap_or(0);
    let mut seen_fids = HashSet::new();
    for f in folders.iter_mut() {
        if f.id == 0 || !seen_fids.insert(f.id) {
            next_fid = next_unused_id(&mut seen_fids, next_fid);
            f.id = next_fid;
        }
        f.name = f.name.trim().to_string();
        if f.name.is_empty() && f.view == FolderView::Label {
            f.name = "Folder".to_string();
        }
        f.icon = normalize_target(&f.icon);

        let mut next_iid = f.items.iter().map(|i| i.id).max().unwrap_or(0);
        let mut seen_iids = HashSet::new();
        for item in &mut f.items {
            if item.id == 0 || !seen_iids.insert(item.id) {
                next_iid = next_unused_id(&mut seen_iids, next_iid);
                item.id = next_iid;
            }
            item.target = normalize_target(&item.target);
            item.args = item.args.trim().to_string();
            item.icon = normalize_target(&item.icon);
            item.name = item.name.trim().to_string();
            if item.name.is_empty() && !item.target.is_empty() {
                item.name = display_name_from_target(&item.target);
            }
        }
        (f.cols, f.rows) = f.grid();
    }
    // Whose folder is gone, or is in itself by a detour, comes back to the bar.
    for i in 0..folders.len() {
        let (id, parent) = (folders[i].id, folders[i].parent);
        if parent != 0 && (!folders.iter().any(|f| f.id == parent) || is_within(folders, parent, id)) {
            folders[i].parent = 0;
        }
    }
    for i in 0..folders.len() {
        let there: HashSet<EntryId> = entries(folders, folders[i].id).iter().map(Entry::id).collect();
        let mut seen = HashSet::new();
        folders[i].order.retain(|e| there.contains(e) && seen.insert(*e));
    }
}

pub fn load(path: &Path) -> Vec<Folder> {
    let mut folders: Vec<Folder> = crate::store::load(path);
    repair(&mut folders);
    folders
}

pub fn save(path: &Path, folders: &[Folder]) -> std::io::Result<()> {
    crate::store::save(path, &folders)
}

pub fn add_folder(folders: &mut Vec<Folder>, name: &str) -> u64 {
    let id = next_id(folders.iter().map(|f| f.id));
    let clean = name.trim();
    let name = if clean.is_empty() { "Folder".to_string() } else { clean.to_string() };
    let (cols, rows) = USUAL_GRID;
    folders.push(Folder { id, name, view: FolderView::Both, cols, rows, ..Default::default() });
    id
}

pub fn rename_folder(folders: &mut [Folder], id: u64, name: &str) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == id) else {
        return false;
    };
    let clean = name.trim();
    if clean.is_empty() {
        return false;
    }
    f.name = clean.to_string();
    true
}

pub fn set_folder_view(folders: &mut [Folder], id: u64, view: FolderView) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == id) else {
        return false;
    };
    f.view = view;
    if view == FolderView::Label && f.name.trim().is_empty() {
        f.name = "Folder".to_string();
    }
    true
}

pub fn set_folder_icon(folders: &mut [Folder], id: u64, icon: &str) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == id) else {
        return false;
    };
    f.icon = normalize_target(icon);
    true
}

/// The folders in it are not lost: they take its place in the folder it was in, or on the bar.
pub fn delete_folder(folders: &mut Vec<Folder>, id: u64) -> bool {
    let Some(pos) = folders.iter().position(|f| f.id == id) else {
        return false;
    };
    let parent = folders.remove(pos).parent;
    for f in folders.iter_mut() {
        f.order.retain(|e| *e != EntryId::Folder(id));
        if f.parent == id {
            f.parent = parent;
        }
    }
    true
}

pub fn move_folder(folders: &mut Vec<Folder>, from: usize, to: usize) -> bool {
    if from == to || from >= folders.len() || to >= folders.len() {
        return false;
    }
    move_item(folders, from, to);
    true
}

pub fn add_item(folders: &mut [Folder], folder_id: u64, mut item: FolderItem) -> Option<u64> {
    let f = folders.iter_mut().find(|f| f.id == folder_id)?;
    item.target = normalize_target(&item.target);
    if item.target.is_empty() {
        return None;
    }
    item.args = item.args.trim().to_string();
    item.icon = normalize_target(&item.icon);
    item.name = item.name.trim().to_string();
    if item.name.is_empty() {
        item.name = display_name_from_target(&item.target);
    }
    if item.id == 0 || f.items.iter().any(|existing| existing.id == item.id) {
        item.id = next_id(f.items.iter().map(|i| i.id));
    }
    let id = item.id;
    f.items.push(item);
    Some(id)
}

pub fn update_item(folders: &mut [Folder], folder_id: u64, item_id: u64, name: &str, target: &str, args: &str) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == folder_id) else {
        return false;
    };
    let Some(item) = f.items.iter_mut().find(|i| i.id == item_id) else {
        return false;
    };
    let clean_target = normalize_target(target);
    if clean_target.is_empty() {
        return false;
    }
    let clean_name = name.trim();
    item.target = clean_target;
    item.name = if clean_name.is_empty() { display_name_from_target(&item.target) } else { clean_name.to_string() };
    item.args = args.trim().to_string();
    true
}

pub fn set_item_icon(folders: &mut [Folder], folder_id: u64, item_id: u64, icon: &str) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == folder_id) else {
        return false;
    };
    let Some(item) = f.items.iter_mut().find(|i| i.id == item_id) else {
        return false;
    };
    item.icon = normalize_target(icon);
    true
}

pub fn remove_item(folders: &mut [Folder], folder_id: u64, item_id: u64) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == folder_id) else {
        return false;
    };
    let Some(pos) = f.items.iter().position(|i| i.id == item_id) else {
        return false;
    };
    f.items.remove(pos);
    f.order.retain(|e| *e != EntryId::Item(item_id));
    true
}

pub fn move_item_in_folder(folders: &mut [Folder], folder_id: u64, from: usize, to: usize) -> bool {
    let Some(f) = folders.iter_mut().find(|f| f.id == folder_id) else {
        return false;
    };
    if from == to || from >= f.items.len() || to >= f.items.len() {
        return false;
    }
    move_item(&mut f.items, from, to);
    true
}

pub fn page_capacity(ctx_h: f32, row_h: f32, chrome_h: f32) -> usize {
    if !ctx_h.is_finite() || !row_h.is_finite() || !chrome_h.is_finite() || row_h <= 0.0 {
        return 1;
    }
    let avail = (ctx_h - chrome_h).max(0.0);
    let fit = (avail / row_h).floor() as usize;
    fit.clamp(1, DEFAULT_PAGE_SIZE)
}

pub fn paginate(total_items: usize, requested_page: usize, per_page: usize) -> PageSlice {
    let per_page = per_page.max(1);
    let total_pages = total_items.div_ceil(per_page).max(1);
    let page = requested_page.min(total_pages - 1);
    let start = (page * per_page).min(total_items);
    let end = (start + per_page).min(total_items);
    PageSlice { page, total_pages, start, end }
}

pub fn step_page(current: usize, delta: isize, total_pages: usize) -> usize {
    if total_pages <= 1 {
        return 0;
    }
    let last = (total_pages - 1) as isize;
    let clamped = (current.min(total_pages - 1) as isize).saturating_add(delta).clamp(0, last);
    clamped as usize
}

pub fn menu_direction(edge: Edge) -> MenuDirection {
    match edge {
        Edge::Bottom => MenuDirection::DropUp,
        Edge::Top => MenuDirection::DropDown,
        Edge::Left => MenuDirection::DropRight,
        Edge::Right => MenuDirection::DropLeft,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn menu_rect(edge: Edge, screen_w: f32, screen_h: f32, margin: f32, bar_h: f32, anchor: Rect, size: (f32, f32), gap: f32) -> Rect {
    let gap = gap.max(0.0);
    match menu_direction(edge) {
        MenuDirection::DropUp | MenuDirection::DropDown => {
            let avail_w = (screen_w - 2.0 * margin).max(0.0);
            let w = size.0.max(0.0).min(avail_w);
            let max_x = (screen_w - margin - w).max(margin);
            let x = (anchor.cx() - w / 2.0).round().clamp(margin, max_x);
            let (y, h) = match menu_direction(edge) {
                MenuDirection::DropUp => {
                    let bar_top = screen_h - margin - bar_h.max(0.0);
                    let limit_bottom = anchor.y.min(bar_top) - gap;
                    let max_h = (limit_bottom - margin).max(0.0);
                    let h = size.1.max(0.0).min(max_h);
                    let y = (limit_bottom - h).max(margin);
                    (y, h)
                }
                _ => {
                    let bar_bottom = margin + bar_h.max(0.0);
                    let limit_top = anchor.bottom().max(bar_bottom) + gap;
                    let max_h = (screen_h - margin - limit_top).max(0.0);
                    let h = size.1.max(0.0).min(max_h);
                    let y = limit_top.min((screen_h - margin - h).max(margin));
                    (y, h)
                }
            };
            rect(x, y, w, h)
        }
        MenuDirection::DropRight => {
            let avail_h = (screen_h - 2.0 * margin).max(0.0);
            let h = size.1.max(0.0).min(avail_h);
            let max_y = (screen_h - margin - h).max(margin);
            let y = (anchor.cy() - h / 2.0).round().clamp(margin, max_y);
            let bar_right = margin + bar_h.max(0.0);
            let limit_left = anchor.right().max(bar_right) + gap;
            let max_w = (screen_w - margin - limit_left).max(0.0);
            let w = size.0.max(0.0).min(max_w);
            let x = limit_left.min((screen_w - margin - w).max(margin));
            rect(x, y, w, h)
        }
        MenuDirection::DropLeft => {
            let avail_h = (screen_h - 2.0 * margin).max(0.0);
            let h = size.1.max(0.0).min(avail_h);
            let max_y = (screen_h - margin - h).max(margin);
            let y = (anchor.cy() - h / 2.0).round().clamp(margin, max_y);
            let bar_left = screen_w - margin - bar_h.max(0.0);
            let limit_right = anchor.x.min(bar_left) - gap;
            let max_w = (limit_right - margin).max(0.0);
            let w = size.0.max(0.0).min(max_w);
            let x = (limit_right - w).max(margin);
            rect(x, y, w, h)
        }
    }
}

pub fn normalize_target(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].trim();
    }
    s.to_string()
}

pub fn classify_target(target: &str) -> TargetKind {
    let t = normalize_target(target);
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ms-settings:") || lower.starts_with("mailto:") {
        return TargetKind::Url;
    }
    if lower.starts_with("steam:") {
        return TargetKind::AppId;
    }
    if lower.ends_with(".lnk") || lower.ends_with(".url") {
        return TargetKind::Shortcut;
    }
    if [".exe", ".bat", ".cmd", ".com", ".msi"].iter().any(|ext| lower.ends_with(ext)) {
        return TargetKind::Executable;
    }
    if t.contains(":\\") || t.starts_with("\\\\") {
        return TargetKind::File;
    }
    TargetKind::AppId
}

pub fn display_name_from_target(target: &str) -> String {
    let t = normalize_target(target);
    if t.is_empty() {
        return String::new();
    }
    match classify_target(&t) {
        TargetKind::Url => {
            let lower = t.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")).map(|_| &t[t.find("://").unwrap() + 3..]) {
                let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
                let host = host.strip_prefix("www.").unwrap_or(host);
                if !host.is_empty() {
                    return host.to_string();
                }
            } else if let Some(page) = t.split_once(':').map(|(_, rhs)| rhs).filter(|s| !s.is_empty()) {
                return page.to_string();
            }
            t
        }
        TargetKind::AppId => {
            if t.to_ascii_lowercase().starts_with("steam://") {
                if let Some(last) = t.rsplit('/').find(|s| !s.is_empty()) {
                    return last.to_string();
                }
            }
            t
        }
        TargetKind::Executable | TargetKind::Shortcut | TargetKind::File => {
            let base = t.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or(&t);
            base.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map_or_else(|| base.to_string(), |(stem, _)| stem.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On the bar: 1 with 2 and 3 in it, 4 in 2, and 5.
    fn nested() -> Vec<Folder> {
        let mut v = vec![];
        for (name, parent) in [("Work", 0), ("Design", 1), ("Code", 1), ("Fonts", 2), ("Games", 0)] {
            let id = add_folder(&mut v, name);
            assert!(parent == 0 || set_parent(&mut v, id, parent));
        }
        v
    }
    fn ids<'a>(v: impl Iterator<Item = &'a Folder>) -> Vec<u64> {
        v.map(|f| f.id).collect()
    }

    #[test]
    fn folders_go_into_folders_but_never_into_themselves() {
        let mut v = nested();
        assert_eq!((ids(inside(&v, 0)), ids(inside(&v, 1)), ids(inside(&v, 2))), (vec![1, 5], vec![2, 3], vec![4]));
        assert_eq!(tree(&v).iter().map(|(d, f)| (*d, f.id)).collect::<Vec<_>>(), [(0, 1), (1, 2), (2, 4), (1, 3), (0, 5)]);
        assert!(is_within(&v, 4, 1) && is_within(&v, 1, 1) && !is_within(&v, 1, 4) && !is_within(&v, 5, 1));
        for (id, parent) in [(1, 1), (1, 2), (1, 4), (2, 4), (3, 99), (99, 1), (2, 1)] {
            assert!(!set_parent(&mut v, id, parent), "{id} into {parent}");
        }
        add_item(&mut v, 1, FolderItem { target: "a.exe".into(), ..Default::default() });
        let kinds: Vec<_> = entries(&v, 1).iter().map(|e| matches!(e, Entry::Folder(_))).collect();
        assert_eq!(kinds, [true, true, false], "folders come first");
        assert!(set_parent(&mut v, 2, 0) && ids(inside(&v, 0)) == [1, 2, 5]);
        assert_eq!(entries(&v, 0), []);
    }
    #[test]
    fn a_folder_looks_like_the_one_it_goes_into() {
        let mut v = vec![];
        let [games, old, own, plain] = ["Games", "Old", "Own", "Plain"].map(|n| add_folder(&mut v, n));
        set_layout(&mut v, games, FolderLayout::Grid, 4, 4);
        set_layout(&mut v, own, FolderLayout::Grid, 2, 2);
        let look = |v: &[Folder], id| v.iter().find(|f| f.id == id).map(|f| (f.layout, f.grid())).unwrap();
        assert!(set_parent(&mut v, old, games) && move_into(&mut v, 0, EntryId::Folder(own), games));
        assert_eq!(look(&v, old), (FolderLayout::Grid, (4, 4)));
        assert_eq!(look(&v, own), (FolderLayout::Grid, (2, 2)), "its own icons stay as they are");
        assert!(set_parent(&mut v, old, 0) && look(&v, old).0 == FolderLayout::Grid, "and it keeps that on the bar");
        // A list changes nothing.
        assert!(set_parent(&mut v, own, plain) && look(&v, own) == (FolderLayout::Grid, (2, 2)));
    }
    #[test]
    fn a_folder_can_be_arranged_as_one_likes() {
        use EntryId::{Folder as F, Item as I};
        let mut v = nested();
        for n in ["a.exe", "b.exe"] {
            add_item(&mut v, 1, FolderItem { target: n.into(), ..Default::default() });
        }
        let order = |v: &[Folder]| entries(v, 1).iter().map(Entry::id).collect::<Vec<_>>();
        assert_eq!(order(&v), [F(2), F(3), I(1), I(2)]);
        // An app between two folders, and a folder to the end.
        assert!(move_entry(&mut v, 1, I(2), 1) && order(&v) == [F(2), I(2), F(3), I(1)]);
        assert!(move_entry(&mut v, 1, F(2), 99) && order(&v) == [I(2), F(3), I(1), F(2)]);
        assert!(!move_entry(&mut v, 1, F(2), 3) && !move_entry(&mut v, 1, I(7), 0) && !move_entry(&mut v, 9, I(1), 0));
        // The buttons in the list of folders follow the same order.
        assert!(shift_folder(&mut v, 2, -1) && ids(inside(&v, 1)) == [2, 3]);
        // What is new comes last, and what is gone is forgotten.
        add_item(&mut v, 1, FolderItem { target: "c.exe".into(), ..Default::default() });
        assert_eq!(order(&v).last(), Some(&I(3)));
        remove_item(&mut v, 1, 2);
        repair(&mut v);
        assert!(v[0].order.len() == 3 && order(&v).len() == 4);
        let kept: Vec<Folder> = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(kept, v);
    }
    #[test]
    fn things_can_be_dropped_into_a_folder_and_out_of_it() {
        use EntryId::{Folder as F, Item as I};
        let mut v = nested();
        for (id, n) in [(1, "a.exe"), (2, "b.exe")] {
            add_item(&mut v, id, FolderItem { target: n.into(), ..Default::default() });
        }
        // Both have the number 1, and only one can keep it.
        assert!(move_into(&mut v, 1, I(1), 2) && v[0].items.is_empty());
        assert_eq!(v[1].items.iter().map(|i| (i.id, i.target.as_str())).collect::<Vec<_>>(), [(1, "b.exe"), (2, "a.exe")]);
        assert!(move_into(&mut v, 2, I(1), 1) && v[0].items[0].target == "b.exe");
        assert!(move_into(&mut v, 1, F(3), 2) && ids(inside(&v, 2)) == [4, 3]);
        for (from, id, to) in [(1, F(2), 4), (1, F(2), 2), (1, I(1), 1), (1, I(1), 99), (1, I(9), 2), (5, F(2), 1)] {
            assert!(!move_into(&mut v, from, id, to), "{id:?} from {from} to {to}");
        }
    }
    #[test]
    fn what_is_in_a_deleted_folder_moves_up() {
        let mut v = nested();
        assert!(delete_folder(&mut v, 2) && ids(inside(&v, 1)) == [3, 4]);
        assert!(delete_folder(&mut v, 1) && ids(inside(&v, 0)) == [3, 4, 5]);
    }
    #[test]
    fn folders_change_places_only_with_their_neighbours() {
        let mut v = nested();
        assert!(shift_folder(&mut v, 5, -1) && ids(inside(&v, 0)) == [5, 1] && ids(inside(&v, 1)) == [2, 3]);
        assert!(shift_folder(&mut v, 2, 1) && ids(inside(&v, 1)) == [3, 2]);
        assert!(!shift_folder(&mut v, 2, 1) && !shift_folder(&mut v, 5, -1) && !shift_folder(&mut v, 4, 1) && !shift_folder(&mut v, 99, 1));
    }
    #[test]
    fn a_broken_file_loses_no_folder() {
        let mut v = nested();
        (v[0].parent, v[4].parent) = (4, 77);
        repair(&mut v);
        assert_eq!(tree(&v).len(), 5, "everyone can be reached: {v:?}");
        assert_eq!(v[4].parent, 0);
        // Files from before had none of this.
        let mut old: Vec<Folder> = serde_json::from_str(r#"[{"id":7,"name":"Old","view":"both","icon":"","items":[]}]"#).unwrap();
        repair(&mut old);
        assert_eq!((old[0].parent, old[0].layout, old[0].cols, old[0].rows), (0, FolderLayout::List, 3, 3));
    }
    #[test]
    fn grids_keep_within_their_limits() {
        let mut v = nested();
        assert!(set_layout(&mut v, 3, FolderLayout::Grid, 4, 4) && v[2].grid() == (4, 4));
        assert!(set_layout(&mut v, 3, FolderLayout::Grid, 1, 200) && v[2].grid() == (2, 8));
        assert!(!set_layout(&mut v, 99, FolderLayout::Grid, 3, 3));
    }
    #[test]
    fn arrows_walk_through_a_grid() {
        use Step::*;
        // Three columns, eight entries: the last row has two.
        let go = |at, s| step_in_grid(Some(at), s, 3, 8);
        assert_eq!((go(0, Left), go(0, Right), go(7, Right), go(0, Up), go(4, Up)), (0, 1, 7, 0, 1));
        assert_eq!((go(1, Down), go(4, Down), go(5, Down), go(6, Down)), (4, 7, 7, 6));
        assert_eq!((step_in_grid(None, Down, 3, 8), step_in_grid(Some(9), Left, 3, 0)), (0, 0));
    }

    fn test_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("smoove-folders-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn repair_fixes_ids_names_and_targets() {
        let mut folders = vec![
            Folder {
                id: 0,
                name: "  ".into(),
                view: FolderView::Label,
                icon: " \"C:\\Icons\\f.png\" ".into(),
                items: vec![
                    FolderItem { id: 0, name: "".into(), target: " \"C:\\Tools\\Code.exe\" ".into(), args: " --new-window ".into(), icon: "".into() },
                    FolderItem { id: 1, name: "Custom".into(), target: "https://example.com".into(), args: "".into(), icon: " glyph:globe ".into() },
                    FolderItem { id: 1, name: "Dup".into(), target: "notepad.exe".into(), args: "".into(), icon: "".into() },
                ],
                ..Default::default()
            },
            Folder { id: 1, name: " Games ".into(), view: FolderView::Icon, icon: "".into(), items: vec![], ..Default::default() },
        ];
        repair(&mut folders);
        assert_eq!(folders[0].id, 2);
        assert_eq!(folders[0].name, "Folder");
        assert_eq!(folders[0].icon, r"C:\Icons\f.png");
        assert_eq!(folders[1].id, 1);
        assert_eq!(folders[1].name, "Games");

        assert_eq!(folders[0].items[0].id, 2);
        assert_eq!(folders[0].items[0].target, r"C:\Tools\Code.exe");
        assert_eq!(folders[0].items[0].name, "Code");
        assert_eq!(folders[0].items[0].args, "--new-window");
        assert_eq!(folders[0].items[1].id, 1);
        assert_eq!(folders[0].items[1].icon, "glyph:globe");
        assert_eq!(folders[0].items[2].id, 3);
    }

    #[test]
    fn load_recovers_missing_and_corrupt_json_and_round_trips() {
        let p = test_path("roundtrip");
        let bad = p.with_extension("bad");
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);

        assert!(load(&p).is_empty());

        std::fs::write(&p, "{corrupt json").unwrap();
        assert!(load(&p).is_empty());
        assert!(bad.exists());

        let mut folders = vec![];
        let fid = add_folder(&mut folders, "Dev");
        add_item(&mut folders, fid, FolderItem { id: 0, name: "Editor".into(), target: r"C:\Apps\ed.exe".into(), args: "-w".into(), icon: "glyph:code".into() });
        save(&p, &folders).unwrap();

        let loaded = load(&p);
        assert_eq!(loaded, folders);

        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }

    #[test]
    fn folder_and_item_crud_and_reorder() {
        let mut folders = vec![];
        let a = add_folder(&mut folders, "Work");
        let b = add_folder(&mut folders, "Media");
        assert_eq!((a, b), (1, 2));
        assert!(rename_folder(&mut folders, a, "Office"));
        assert!(!rename_folder(&mut folders, a, "   "));
        assert!(!rename_folder(&mut folders, 999, "Ghost"));
        assert_eq!(folders[0].name, "Office");

        assert!(set_folder_view(&mut folders, a, FolderView::Icon));
        assert!(set_folder_icon(&mut folders, a, "glyph:wrench"));
        assert_eq!((folders[0].view, folders[0].icon.as_str()), (FolderView::Icon, "glyph:wrench"));

        assert!(move_folder(&mut folders, 0, 1));
        assert!(!move_folder(&mut folders, 0, 0));
        assert!(!move_folder(&mut folders, 0, 5));
        assert_eq!([folders[0].id, folders[1].id], [b, a]);

        let i1 = add_item(&mut folders, a, FolderItem { target: r"C:\a.exe".into(), ..Default::default() }).unwrap();
        let i2 = add_item(&mut folders, a, FolderItem { target: r"C:\b.lnk".into(), ..Default::default() }).unwrap();
        assert_eq!(add_item(&mut folders, a, FolderItem { target: "   ".into(), ..Default::default() }), None);
        assert!(update_item(&mut folders, a, i1, "Alpha", r#" "C:\alpha.exe" "#, "--fast"));
        assert!(!update_item(&mut folders, a, i1, "Alpha", "", ""));
        assert!(set_item_icon(&mut folders, a, i2, "glyph:star"));
        assert!(move_item_in_folder(&mut folders, a, 0, 1));
        assert_eq!([folders[1].items[0].id, folders[1].items[1].id], [i2, i1]);
        assert!(remove_item(&mut folders, a, i2));
        assert_eq!(folders[1].items.len(), 1);
        assert_eq!(folders[1].items[0].name, "Alpha");

        assert!(delete_folder(&mut folders, b));
        assert!(!delete_folder(&mut folders, b));
        assert_eq!(folders.len(), 1);
    }

    #[test]
    fn pagination_handles_empty_short_screens_and_stepping() {
        assert_eq!(page_capacity(1080.0, 42.0, 120.0), DEFAULT_PAGE_SIZE);
        assert_eq!(page_capacity(260.0, 42.0, 120.0), 3);
        assert_eq!(page_capacity(100.0, 42.0, 120.0), 1);
        assert_eq!(page_capacity(500.0, 0.0, 100.0), 1);

        assert_eq!(paginate(0, 3, 5), PageSlice { page: 0, total_pages: 1, start: 0, end: 0 });
        assert_eq!(paginate(5, 0, 5), PageSlice { page: 0, total_pages: 1, start: 0, end: 5 });
        assert_eq!(paginate(12, 1, 5), PageSlice { page: 1, total_pages: 3, start: 5, end: 10 });
        assert_eq!(paginate(12, 9, 5), PageSlice { page: 2, total_pages: 3, start: 10, end: 12 });

        assert_eq!(step_page(0, -1, 1), 0);
        assert_eq!(step_page(0, -1, 3), 0);
        assert_eq!(step_page(0, 1, 3), 1);
        assert_eq!(step_page(2, 1, 3), 2);
        assert_eq!(step_page(9, -1, 3), 1);
    }

    #[test]
    fn menu_direction_and_rect_respect_bar_edge_and_screen_bounds() {
        assert_eq!(menu_direction(Edge::Bottom), MenuDirection::DropUp);
        assert_eq!(menu_direction(Edge::Top), MenuDirection::DropDown);

        let bottom_anchor = rect(900.0, 1032.0, 80.0, 40.0);
        let up = menu_rect(Edge::Bottom, 1920.0, 1080.0, 8.0, 40.0, bottom_anchor, (240.0, 260.0), 4.0);
        assert!(up.bottom() <= bottom_anchor.y);
        assert!(up.x >= 8.0 && up.right() <= 1912.0 && up.y >= 8.0);
        assert_eq!(up, rect(820.0, 768.0, 240.0, 260.0));

        let top_anchor = rect(900.0, 8.0, 80.0, 40.0);
        let down = menu_rect(Edge::Top, 1920.0, 1080.0, 8.0, 40.0, top_anchor, (240.0, 260.0), 4.0);
        assert!(down.y >= top_anchor.bottom());
        assert!(down.x >= 8.0 && down.right() <= 1912.0 && down.bottom() <= 1072.0);
        assert_eq!(down, rect(820.0, 52.0, 240.0, 260.0));

        // Clamped horizontally at edges and vertically on tiny screens without overlapping the bar.
        let left_edge = menu_rect(Edge::Bottom, 1920.0, 1080.0, 8.0, 40.0, rect(0.0, 1032.0, 20.0, 40.0), (240.0, 200.0), 4.0);
        assert_eq!(left_edge.x, 8.0);
        let right_edge = menu_rect(Edge::Top, 1920.0, 1080.0, 8.0, 40.0, rect(1900.0, 8.0, 20.0, 40.0), (240.0, 200.0), 4.0);
        assert_eq!(right_edge.right(), 1912.0);
        let short = menu_rect(Edge::Bottom, 800.0, 300.0, 8.0, 40.0, rect(300.0, 252.0, 60.0, 40.0), (240.0, 400.0), 4.0);
        assert!(short.y >= 8.0 && short.bottom() <= 248.0);
    }

    #[test]
    fn target_normalization_classification_and_display_names() {
        assert_eq!(normalize_target("  \"C:\\Program Files\\App\\app.exe\"  "), r"C:\Program Files\App\app.exe");
        assert_eq!(classify_target("https://example.com"), TargetKind::Url);
        assert_eq!(classify_target("ms-settings:display"), TargetKind::Url);
        assert_eq!(classify_target("steam://rungameid/252950"), TargetKind::AppId);
        assert_eq!(classify_target("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"), TargetKind::AppId);
        assert_eq!(classify_target(r"C:\Windows\notepad.exe"), TargetKind::Executable);
        assert_eq!(classify_target(r"C:\Users\Me\Desktop\Tool.lnk"), TargetKind::Shortcut);
        assert_eq!(classify_target(r"C:\Users\Me\Desktop\Link.url"), TargetKind::Shortcut);
        assert_eq!(classify_target(r"\\server\share\notes.txt"), TargetKind::File);

        assert_eq!(display_name_from_target(r#""C:\Windows\System32\notepad.exe""#), "notepad");
        assert_eq!(display_name_from_target(r"C:\Users\Me\Desktop\Visual Studio Code.lnk"), "Visual Studio Code");
        assert_eq!(display_name_from_target("https://www.droptopfour.com/download"), "droptopfour.com");
        assert_eq!(display_name_from_target("ms-settings:display"), "display");
    }

    #[test]
    fn repair_handles_u64_max_without_hanging() {
        let mut folders = vec![
            Folder {
                id: 0,
                name: "First".into(),
                view: FolderView::Both,
                icon: String::new(),
                items: vec![
                    FolderItem { id: u64::MAX, name: "A".into(), target: "a.exe".into(), args: String::new(), icon: String::new() },
                    FolderItem { id: u64::MAX, name: "B".into(), target: "b.exe".into(), args: String::new(), icon: String::new() },
                    FolderItem { id: 0, name: "C".into(), target: "c.exe".into(), args: String::new(), icon: String::new() },
                ],
                ..Default::default()
            },
            Folder { id: u64::MAX, name: "Second".into(), view: FolderView::Both, icon: String::new(), items: vec![], ..Default::default() },
        ];
        repair(&mut folders);

        let fids: HashSet<u64> = folders.iter().map(|f| f.id).collect();
        assert_eq!(fids.len(), 2);
        assert!(!fids.contains(&0));

        let iids: HashSet<u64> = folders[0].items.iter().map(|i| i.id).collect();
        assert_eq!(iids.len(), 3);
        assert!(!iids.contains(&0));
    }

    #[test]
    fn add_folder_and_add_item_wrap_past_u64_max_and_skip_used_ids() {
        let mut folders = vec![
            Folder {
                id: u64::MAX,
                name: "Max".into(),
                view: FolderView::Both,
                icon: String::new(),
                items: vec![
                    FolderItem { id: u64::MAX, name: "A".into(), target: "a.exe".into(), args: String::new(), icon: String::new() },
                    FolderItem { id: 1, name: "B".into(), target: "b.exe".into(), args: String::new(), icon: String::new() },
                ],
                ..Default::default()
            },
            Folder { id: 1, name: "One".into(), view: FolderView::Both, icon: String::new(), items: vec![], ..Default::default() },
        ];

        let fid = add_folder(&mut folders, "Next");
        assert_eq!(fid, 2);

        let iid = add_item(&mut folders, u64::MAX, FolderItem { target: "c.exe".into(), ..Default::default() }).unwrap();
        assert_eq!(iid, 2);
    }
}
