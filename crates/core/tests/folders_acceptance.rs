//! Black-box acceptance tests for Smoove custom app folders (0.4 scope).
use smooth_core::config::{Bar, Config, Edge, Island};
use smooth_core::folders::{
    add_folder, add_item, classify_target, delete_folder, display_name_from_target, load, menu_direction, menu_rect, move_folder, move_item_in_folder, normalize_target, page_capacity, paginate,
    remove_item, rename_folder, repair, save, set_folder_icon, set_folder_view, set_item_icon, step_page, update_item, Folder, FolderItem, FolderView, MenuDirection, PageSlice, TargetKind,
    DEFAULT_PAGE_SIZE,
};
use smooth_core::rect;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct TempJson {
    path: PathBuf,
}

impl TempJson {
    fn new(label: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("smoove-accept-{label}-{}-{n}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("bad"));
        let _ = std::fs::remove_file(path.with_extension("tmp"));
        Self { path }
    }
}

impl Drop for TempJson {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(self.path.with_extension("bad"));
        let _ = std::fs::remove_file(self.path.with_extension("tmp"));
    }
}

fn item(name: &str, target: &str, args: &str, icon: &str) -> FolderItem {
    FolderItem { id: 0, name: name.into(), target: target.into(), args: args.into(), icon: icon.into() }
}

#[test]
fn folder_lifecycle_create_edit_view_icon_reorder_delete() {
    let mut folders = Vec::new();

    let work = add_folder(&mut folders, "  Work  ");
    let games = add_folder(&mut folders, "Games");
    let blank = add_folder(&mut folders, "   ");
    assert_eq!(folders.len(), 3);
    assert_ne!(work, games);
    assert_ne!(games, blank);
    assert_eq!(folders[0].name, "Work");
    assert_eq!(folders[0].view, FolderView::Both);
    assert_eq!(folders[2].name, "Folder");

    assert!(rename_folder(&mut folders, work, "  Dev Tools  "));
    assert!(!rename_folder(&mut folders, work, "   "));
    assert!(!rename_folder(&mut folders, 9999, "Missing"));
    assert_eq!(folders[0].name, "Dev Tools");

    for view in [FolderView::Label, FolderView::Icon, FolderView::Both] {
        assert!(set_folder_view(&mut folders, games, view));
        assert_eq!(folders[1].view, view);
    }
    assert!(!set_folder_view(&mut folders, 9999, FolderView::Label));

    // Switching an empty-named folder to Label guarantees a non-empty fallback name.
    folders[2].name.clear();
    assert!(set_folder_view(&mut folders, blank, FolderView::Label));
    assert_eq!(folders[2].name, "Folder");

    assert!(set_folder_icon(&mut folders, work, " \"glyph:code\" "));
    assert_eq!(folders[0].icon, "glyph:code");
    assert!(set_folder_icon(&mut folders, work, r#" "C:\Icons\dev.png" "#));
    assert_eq!(folders[0].icon, r"C:\Icons\dev.png");
    assert!(set_folder_icon(&mut folders, work, ""));
    assert_eq!(folders[0].icon, "");
    assert!(!set_folder_icon(&mut folders, 9999, "glyph:star"));

    // Reorder: [work, games, blank] -> move 0 to 2 -> [games, blank, work]
    assert!(move_folder(&mut folders, 0, 2));
    assert!(!move_folder(&mut folders, 1, 1));
    assert!(!move_folder(&mut folders, 0, 10));
    assert!(!move_folder(&mut folders, 10, 0));
    assert_eq!(folders.iter().map(|f| f.id).collect::<Vec<_>>(), vec![games, blank, work]);

    assert!(delete_folder(&mut folders, blank));
    assert!(!delete_folder(&mut folders, blank));
    assert_eq!(folders.iter().map(|f| f.id).collect::<Vec<_>>(), vec![games, work]);
}

#[test]
fn folder_items_cover_all_launchable_targets_and_edits() {
    let mut folders = Vec::new();
    let fid = add_folder(&mut folders, "Launchers");

    let cases = [
        ("Editor", r#" "C:\Program Files\App\Code.exe" "#, "--reuse-window", "glyph:code", TargetKind::Executable, r"C:\Program Files\App\Code.exe", "Code"),
        ("", r"C:\Users\Me\Desktop\OBS Studio.lnk", "", "", TargetKind::Shortcut, r"C:\Users\Me\Desktop\OBS Studio.lnk", "OBS Studio"),
        (
            "Terminal",
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            "",
            "glyph:terminal",
            TargetKind::AppId,
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
        ),
        ("Rocket League", "steam://rungameid/252950", "", "glyph:game", TargetKind::AppId, "steam://rungameid/252950", "252950"),
        ("Docs", "https://www.rust-lang.org/learn", "", "", TargetKind::Url, "https://www.rust-lang.org/learn", "rust-lang.org"),
    ];

    let mut ids = Vec::new();
    for (name, raw_target, args, icon, expected_kind, expected_target, expected_auto_name) in cases {
        let normalized = normalize_target(raw_target);
        assert_eq!(normalized, expected_target);
        assert_eq!(classify_target(&normalized), expected_kind);
        assert_eq!(display_name_from_target(&normalized), expected_auto_name);

        let iid = add_item(&mut folders, fid, item(name, raw_target, args, icon)).expect("valid target should add");
        ids.push(iid);
    }

    assert_eq!(add_item(&mut folders, fid, item("Empty", "   ", "", "")), None);
    assert_eq!(add_item(&mut folders, 9999, item("NoFolder", r"C:\app.exe", "", "")), None);
    assert_eq!(folders[0].items.len(), cases.len());
    assert_eq!(folders[0].items[1].name, "OBS Studio");

    // Edit name, target, and args on the executable item; blank name falls back to target stem.
    let exe_id = ids[0];
    assert!(update_item(&mut folders, fid, exe_id, "  VS Code  ", r#" "D:\Tools\VSCodium.exe" "#, " --new-window "));
    assert_eq!(folders[0].items[0].name, "VS Code");
    assert_eq!(folders[0].items[0].target, r"D:\Tools\VSCodium.exe");
    assert_eq!(folders[0].items[0].args, "--new-window");

    assert!(update_item(&mut folders, fid, exe_id, "   ", r"D:\Tools\VSCodium.exe", ""));
    assert_eq!(folders[0].items[0].name, "VSCodium");
    assert!(!update_item(&mut folders, fid, exe_id, "Bad", "   ", ""));
    assert!(!update_item(&mut folders, fid, 9999, "Bad", r"C:\a.exe", ""));
    assert!(!update_item(&mut folders, 9999, exe_id, "Bad", r"C:\a.exe", ""));

    // Set and reset custom icon on an item.
    let url_id = ids[4];
    assert!(set_item_icon(&mut folders, fid, url_id, r#" "C:\Icons\rust.png" "#));
    assert_eq!(folders[0].items[4].icon, r"C:\Icons\rust.png");
    assert!(set_item_icon(&mut folders, fid, url_id, ""));
    assert_eq!(folders[0].items[4].icon, "");
    assert!(!set_item_icon(&mut folders, fid, 9999, "glyph:star"));

    // Reorder items inside folder: move last (index 4) to first (index 0).
    assert!(move_item_in_folder(&mut folders, fid, 4, 0));
    assert!(!move_item_in_folder(&mut folders, fid, 2, 2));
    assert!(!move_item_in_folder(&mut folders, fid, 0, 99));
    assert!(!move_item_in_folder(&mut folders, 9999, 0, 1));
    assert_eq!(folders[0].items[0].id, url_id);

    // Remove item and check remaining count.
    assert!(remove_item(&mut folders, fid, url_id));
    assert!(!remove_item(&mut folders, fid, url_id));
    assert!(!remove_item(&mut folders, 9999, exe_id));
    assert_eq!(folders[0].items.len(), cases.len() - 1);
}

#[test]
fn persistence_round_trip_atomic_overwrite_and_recovery() {
    let tmp = TempJson::new("persist");

    // Missing file loads cleanly as empty.
    assert!(load(&tmp.path).is_empty());

    // Save initial state and reload across a simulated restart.
    let mut folders = Vec::new();
    let f1 = add_folder(&mut folders, "Work");
    let f2 = add_folder(&mut folders, "Media");
    set_folder_view(&mut folders, f2, FolderView::Icon);
    set_folder_icon(&mut folders, f2, "glyph:music");
    add_item(&mut folders, f1, item("Notepad", r"C:\Windows\notepad.exe", "-n", "glyph:file"));
    add_item(&mut folders, f1, item("Docs", "https://example.com", "", ""));
    add_item(&mut folders, f2, item("Steam Game", "steam://rungameid/730", "", "glyph:game"));

    save(&tmp.path, &folders).expect("save initial folders.json");
    assert!(!tmp.path.with_extension("tmp").exists());
    assert_eq!(load(&tmp.path), folders);

    // Atomic overwrite replaces previous contents completely without stale entries.
    let mut updated = folders.clone();
    delete_folder(&mut updated, f1);
    rename_folder(&mut updated, f2, "Audio & Games");
    save(&tmp.path, &updated).expect("atomic overwrite");
    assert!(!tmp.path.with_extension("tmp").exists());
    let reloaded = load(&tmp.path);
    assert_eq!(reloaded, updated);
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].name, "Audio & Games");

    // Corrupt JSON recovers safely to empty and preserves `.bad` backup.
    std::fs::write(&tmp.path, "{ not valid json [").unwrap();
    let recovered = load(&tmp.path);
    assert!(recovered.is_empty());
    assert!(tmp.path.with_extension("bad").exists());

    // Zero / duplicate IDs in raw JSON or in-memory structs are repaired into non-zero unique IDs.
    let mut broken = vec![
        Folder {
            id: 0,
            name: "First".into(),
            view: FolderView::Both,
            icon: String::new(),
            items: vec![
                item("A", r"C:\a.exe", "", ""),
                FolderItem { id: 5, name: "B".into(), target: "https://b.example".into(), args: String::new(), icon: String::new() },
                FolderItem { id: 5, name: "".into(), target: r#" "C:\Tools\c.lnk" "#.into(), args: String::new(), icon: String::new() },
            ],
            ..Default::default()
        },
        Folder { id: 3, name: "Second".into(), view: FolderView::Label, icon: String::new(), items: vec![], ..Default::default() },
        Folder { id: 3, name: "  ".into(), view: FolderView::Label, icon: String::new(), items: vec![], ..Default::default() },
    ];
    repair(&mut broken);
    save(&tmp.path, &broken).unwrap();
    let repaired = load(&tmp.path);

    let fids: Vec<u64> = repaired.iter().map(|f| f.id).collect();
    assert!(fids.iter().all(|&id| id != 0));
    assert_eq!(fids.iter().collect::<std::collections::HashSet<_>>().len(), fids.len());
    assert_eq!(repaired[2].name, "Folder");

    let iids: Vec<u64> = repaired[0].items.iter().map(|i| i.id).collect();
    assert!(iids.iter().all(|&id| id != 0));
    assert_eq!(iids.iter().collect::<std::collections::HashSet<_>>().len(), iids.len());
    assert_eq!(repaired[0].items[2].name, "c");
}

#[test]
fn pagination_capacity_slicing_and_navigation() {
    assert_eq!(DEFAULT_PAGE_SIZE, 5);

    for (ctx_h, row_h, chrome_h, expected) in [
        (1080.0, 42.0, 120.0, DEFAULT_PAGE_SIZE),
        (500.0, 42.0, 120.0, DEFAULT_PAGE_SIZE),
        (300.0, 42.0, 120.0, 4),
        (250.0, 42.0, 120.0, 3),
        (140.0, 42.0, 120.0, 1),
        (400.0, 0.0, 120.0, 1),
        (f32::NAN, 42.0, 120.0, 1),
    ] {
        assert_eq!(page_capacity(ctx_h, row_h, chrome_h), expected);
    }

    for (total, req, per_page, expected) in [
        (0, 0, 5, PageSlice { page: 0, total_pages: 1, start: 0, end: 0 }),
        (0, 4, 5, PageSlice { page: 0, total_pages: 1, start: 0, end: 0 }),
        (5, 0, 5, PageSlice { page: 0, total_pages: 1, start: 0, end: 5 }),
        (6, 0, 5, PageSlice { page: 0, total_pages: 2, start: 0, end: 5 }),
        (6, 1, 5, PageSlice { page: 1, total_pages: 2, start: 5, end: 6 }),
        (12, 1, 5, PageSlice { page: 1, total_pages: 3, start: 5, end: 10 }),
        (12, 99, 5, PageSlice { page: 2, total_pages: 3, start: 10, end: 12 }),
        (7, 2, 3, PageSlice { page: 2, total_pages: 3, start: 6, end: 7 }),
        (3, 1, 0, PageSlice { page: 1, total_pages: 3, start: 1, end: 2 }),
    ] {
        assert_eq!(paginate(total, req, per_page), expected);
    }

    for (current, delta, total_pages, expected) in [(0, -1, 1, 0), (0, 1, 1, 0), (0, -1, 4, 0), (0, 1, 4, 1), (1, 2, 4, 3), (3, 1, 4, 3), (2, -1, 4, 1), (10, -1, 4, 2)] {
        assert_eq!(step_page(current, delta, total_pages), expected);
    }
}

#[test]
fn bar_edge_menu_direction_and_screen_clamping() {
    assert_eq!(menu_direction(Edge::Bottom), MenuDirection::DropUp);
    assert_eq!(menu_direction(Edge::Top), MenuDirection::DropDown);

    let (w, h, margin, bar_h, gap) = (1920.0, 1080.0, 8.0, 40.0, 4.0);
    let menu_size = (240.0, 260.0);

    // Bottom bar -> DropUp strictly above bar & anchor.
    let bottom_anchor = rect(900.0, h - margin - bar_h, 90.0, bar_h);
    let up = menu_rect(Edge::Bottom, w, h, margin, bar_h, bottom_anchor, menu_size, gap);
    assert!(up.bottom() <= bottom_anchor.y - gap + 0.01);
    assert!(up.bottom() <= h - margin - bar_h - gap + 0.01);
    assert!(up.x >= margin && up.right() <= w - margin && up.y >= margin);

    // Top bar -> DropDown strictly below bar & anchor.
    let top_anchor = rect(900.0, margin, 90.0, bar_h);
    let down = menu_rect(Edge::Top, w, h, margin, bar_h, top_anchor, menu_size, gap);
    assert!(down.y >= top_anchor.bottom() + gap - 0.01);
    assert!(down.y >= margin + bar_h + gap - 0.01);
    assert!(down.x >= margin && down.right() <= w - margin && down.bottom() <= h - margin);

    // Left / right horizontal clamping.
    let left_up = menu_rect(Edge::Bottom, w, h, margin, bar_h, rect(0.0, h - margin - bar_h, 24.0, bar_h), menu_size, gap);
    assert_eq!(left_up.x, margin);
    let right_down = menu_rect(Edge::Top, w, h, margin, bar_h, rect(w - 24.0, margin, 24.0, bar_h), menu_size, gap);
    assert_eq!(right_down.right(), w - margin);

    // Small screen vertical clamping keeps menu inside screen without overlapping bar.
    let small_h = 260.0;
    let small_up = menu_rect(Edge::Bottom, 800.0, small_h, margin, bar_h, rect(300.0, small_h - margin - bar_h, 60.0, bar_h), (240.0, 400.0), gap);
    assert!(small_up.y >= margin && small_up.bottom() <= small_h - margin - bar_h - gap + 0.01);

    let small_down = menu_rect(Edge::Top, 800.0, small_h, margin, bar_h, rect(300.0, margin, 60.0, bar_h), (240.0, 400.0), gap);
    assert!(small_down.y >= margin + bar_h + gap - 0.01 && small_down.bottom() <= small_h - margin);
}

#[test]
fn config_bar_order_and_backwards_compatibility() {
    let default_bar = Bar::default();
    assert!(default_bar.face.order.contains(&Island::Folders));
    assert!(Island::ALL.contains(&Island::Folders));
    assert!(!Island::Folders.fixed());

    // Round-trip serializes Island::Folders as "folders".
    let default_cfg = Config::default();
    let toml_text = toml::to_string_pretty(&default_cfg).unwrap();
    assert!(toml_text.contains("\"folders\""));
    assert_eq!(Config::parse(&toml_text), default_cfg);

    // Loading an older config.toml without "folders" in bar.order stays backwards-compatible.
    let legacy_toml = r#"
[bar]
order = ["disk", "memory", "cpu", "status", "pill", "notifications", "apps", "ai"]
edge = "bottom"
"#;
    let legacy = Config::parse(legacy_toml);
    assert!(!legacy.bar.face.order.contains(&Island::Folders));
    for required in [Island::Status, Island::Pill, Island::Notifications, Island::Apps] {
        assert!(legacy.bar.face.order.contains(&required));
    }
}

#[test]
fn add_folder_and_add_item_survive_u64_max_id() {
    let mut folders = vec![Folder {
        id: u64::MAX,
        name: "MaxFolder".into(),
        view: FolderView::Both,
        icon: String::new(),
        items: vec![FolderItem { id: u64::MAX, name: "MaxItem".into(), target: r"C:\a.exe".into(), args: String::new(), icon: String::new() }],
        ..Default::default()
    }];
    repair(&mut folders);

    let new_fid = add_folder(&mut folders, "NextFolder");
    assert_ne!(new_fid, 0);
    assert_ne!(new_fid, u64::MAX);

    let new_iid = add_item(&mut folders, u64::MAX, item("NextItem", r"C:\b.exe", "", "")).expect("adding item should succeed without overflow");
    assert_ne!(new_iid, 0);
    assert_ne!(new_iid, u64::MAX);
}
