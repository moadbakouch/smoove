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
    pub items: Vec<FolderItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuDirection {
    DropUp,
    DropDown,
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
    folders.push(Folder { id, name, view: FolderView::Both, icon: String::new(), items: vec![] });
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

pub fn delete_folder(folders: &mut Vec<Folder>, id: u64) -> bool {
    let Some(pos) = folders.iter().position(|f| f.id == id) else {
        return false;
    };
    folders.remove(pos);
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
    }
}

#[allow(clippy::too_many_arguments)]
pub fn menu_rect(edge: Edge, screen_w: f32, screen_h: f32, margin: f32, bar_h: f32, anchor: Rect, size: (f32, f32), gap: f32) -> Rect {
    let avail_w = (screen_w - 2.0 * margin).max(0.0);
    let w = size.0.max(0.0).min(avail_w);
    let max_x = (screen_w - margin - w).max(margin);
    let x = (anchor.cx() - w / 2.0).round().clamp(margin, max_x);
    let gap = gap.max(0.0);
    let (y, h) = match menu_direction(edge) {
        MenuDirection::DropUp => {
            let bar_top = screen_h - margin - bar_h.max(0.0);
            let limit_bottom = anchor.y.min(bar_top) - gap;
            let max_h = (limit_bottom - margin).max(0.0);
            let h = size.1.max(0.0).min(max_h);
            let y = (limit_bottom - h).max(margin);
            (y, h)
        }
        MenuDirection::DropDown => {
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
            },
            Folder { id: 1, name: " Games ".into(), view: FolderView::Icon, icon: "".into(), items: vec![] },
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
            },
            Folder { id: u64::MAX, name: "Second".into(), view: FolderView::Both, icon: String::new(), items: vec![] },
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
            },
            Folder { id: 1, name: "One".into(), view: FolderView::Both, icon: String::new(), items: vec![] },
        ];

        let fid = add_folder(&mut folders, "Next");
        assert_eq!(fid, 2);

        let iid = add_item(&mut folders, u64::MAX, FolderItem { target: "c.exe".into(), ..Default::default() }).unwrap();
        assert_eq!(iid, 2);
    }
}
