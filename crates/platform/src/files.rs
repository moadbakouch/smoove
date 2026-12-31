//! Finding files through the index Windows already keeps, plus on-demand executable & shortcut indexing for App Folders.
use smooth_core::folder_search::{self, EntryKind, IndexedEntry};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// What somebody is looking for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    Any,
    /// No programs and no shortcuts.
    Files,
    /// Pictures, videos and music.
    Media,
}
const PROGRAMS: [&str; 5] = ["exe", "lnk", "url", "appref-ms", "msi"];
const MEDIA: [&str; 31] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif", "avif", "tif", "tiff", "svg", "ico", "psd", "mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "mpg", "mpeg", "mp3", "wav", "flac",
    "m4a", "ogg", "opus", "aac", "wma",
];
impl Which {
    pub fn fits(self, path: &str, folder: bool) -> bool {
        let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        match self {
            Which::Any => true,
            Which::Files => folder || !PROGRAMS.contains(&ext.as_str()),
            Which::Media => !folder && MEDIA.contains(&ext.as_str()),
        }
    }
    /// The same, for the index.
    fn filter(self) -> String {
        match self {
            Which::Any => String::new(),
            Which::Files => PROGRAMS.map(|e| format!(" AND NOT System.FileExtension:=.{e}")).concat(),
            Which::Media => format!(" AND ({})", MEDIA.map(|e| format!("System.FileExtension:=.{e}")).join(" OR ")),
        }
    }
}

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, which: Which, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    let names = names + &which.filter();
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, which: Which, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let home = home.replace('"', "");
    let filter = format!("{names}{} AND NOT System.ItemPathDisplay:~<\"{home}\\\"", which.filter());
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// Query Windows Search specifically for executables and shortcuts matching `query`.
pub fn search_indexed_programs(query: &str, max: usize) -> Vec<IndexedEntry> {
    let Some(names) = names(query) else { return vec![] };
    let ext = "(System.FileExtension:=.exe OR System.FileExtension:=.lnk OR System.FileExtension:=.url OR System.FileExtension:=.bat OR System.FileExtension:=.cmd)";
    let filter = format!("{names} AND {ext}");
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    fn push_hits(hits: Vec<Hit>, seen: &mut HashSet<String>, out: &mut Vec<IndexedEntry>) {
        for h in hits {
            if h.folder || h.path.is_empty() {
                continue;
            }
            let Some(kind) = folder_search::program_kind(&h.path) else { continue };
            if seen.insert(h.path.to_ascii_lowercase()) {
                out.push(folder_search::entry_from_path(&h.path, kind));
            }
        }
    }
    if let Some(home) = home() {
        push_hits(find(&home, &filter, max).unwrap_or_default(), &mut seen, &mut out);
    }
    if out.len() < max {
        for disk in crate::stats::fixed() {
            if out.len() >= max {
                break;
            }
            let need = max - out.len();
            push_hits(find(&format!("{disk}:\\"), &filter, need).unwrap_or_default(), &mut seen, &mut out);
        }
    }
    out
}

/// Search across all files (documents, folders, scripts, etc.) for the App Folders "All files" fallback.
pub fn search_all_files(query: &str, max: usize) -> Vec<IndexedEntry> {
    let mut hits = search(query, Which::Any, max).unwrap_or_default();
    if hits.len() < max {
        hits.extend(elsewhere(query, Which::Any, max - hits.len()));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for h in hits {
        if h.path.is_empty() || !seen.insert(h.path.to_ascii_lowercase()) {
            continue;
        }
        let kind = if h.folder { EntryKind::File } else { folder_search::program_kind(&h.path).unwrap_or(EntryKind::File) };
        let mut entry = folder_search::entry_from_path(&h.path, kind);
        if kind == EntryKind::File && !h.name.is_empty() {
            entry.name = h.name;
        }
        out.push(entry);
    }
    out
}

/// On-demand Flow-Launcher-style scan of local executables (`.exe`, `.bat`, `.cmd`) and shortcuts (`.lnk`, `.url`, `.appref-ms`)
/// across shortcuts folders, game libraries, program directories, and secondary drives.
pub fn index_programs() -> Vec<IndexedEntry> {
    const MAX_ENTRIES: usize = 6_000;
    const MAX_DIRS: usize = 12_000;

    let mut entries = Vec::with_capacity(512);
    let mut seen_paths = HashSet::new();
    let mut visited_dirs = HashSet::new();
    let mut dir_budget = MAX_DIRS;

    fn add_entry(entry: IndexedEntry, entries: &mut Vec<IndexedEntry>, seen_paths: &mut HashSet<String>) {
        if entries.len() >= MAX_ENTRIES {
            return;
        }
        let key = entry.path.to_ascii_lowercase();
        if !key.is_empty() && seen_paths.insert(key) {
            entries.push(entry);
        }
    }

    // 1. Epic Games manifests (exact launch executables & friendly names).
    for e in epic_games() {
        add_entry(e, &mut entries, &mut seen_paths);
    }

    // 2. Build prioritized roots: `(dir, max_depth, shortcuts_only)`.
    let mut roots: Vec<(PathBuf, usize, bool)> = Vec::new();
    if let Some(h) = home() {
        let hp = PathBuf::from(&h);
        roots.push((hp.join("Desktop"), 2, false));
        roots.push((hp.join("Games"), 4, false));
        roots.push((hp.join("Downloads"), 2, false));
        roots.push((hp.join("Documents"), 2, true));
        roots.push((hp.join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs"), 4, true));
        roots.push((hp.join(r"AppData\Local\Programs"), 3, false));
    }
    if let Ok(pub_dir) = std::env::var("PUBLIC") {
        roots.push((PathBuf::from(pub_dir).join("Desktop"), 2, false));
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        roots.push((PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"), 4, true));
    }
    // Steam library `steamapps\common` folders.
    for lib in crate::apps::steam_library_paths() {
        roots.push((lib.join(r"steamapps\common"), 3, false));
    }

    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).chars().next().unwrap_or('C').to_ascii_uppercase();
    let common_roots = [
        "Games",
        "Game",
        "XboxGames",
        "GOG Games",
        "Epic Games",
        "Riot Games",
        "Battle.net",
        "Ubisoft",
        "EA Games",
        "SteamLibrary",
        "Steam",
        "Apps",
        "Tools",
        "Programs",
        "Portable",
        "Program Files",
        "Program Files (x86)",
    ];
    for disk in crate::stats::fixed() {
        let drive = PathBuf::from(format!("{disk}:\\"));
        for sub in common_roots {
            let p = drive.join(sub);
            if p.is_dir() {
                let depth = if sub.starts_with("Program Files") { 3 } else { 4 };
                roots.push((p, depth, false));
            }
        }
        // On secondary drives (e.g. D:\, E:\), also scan non-system top-level directories
        // so user-organized game/tool folders are found automatically.
        if disk.to_ascii_uppercase() != sys_drive {
            if let Ok(rd) = std::fs::read_dir(&drive) {
                for ent in rd.flatten().take(48) {
                    let p = ent.path();
                    let name = ent.file_name().to_string_lossy().into_owned();
                    let full = p.to_string_lossy().into_owned();
                    if p.is_dir() && !is_reparse(&ent) && !folder_search::should_skip_dir(&name, &full) {
                        roots.push((p, 4, false));
                    }
                }
            }
        }
    }

    // 3. Walk each root with bounded depth & directory budget.
    for (root, max_depth, shortcuts_only) in roots {
        if entries.len() >= MAX_ENTRIES || dir_budget == 0 {
            break;
        }
        walk_programs(&root, max_depth, shortcuts_only, &mut visited_dirs, &mut dir_budget, &mut |entry| {
            add_entry(entry, &mut entries, &mut seen_paths);
        });
    }

    entries
}

fn is_reparse(ent: &std::fs::DirEntry) -> bool {
    ent.metadata().is_ok_and(|m| (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
}

fn walk_programs(dir: &Path, depth_left: usize, shortcuts_only: bool, visited: &mut HashSet<String>, dir_budget: &mut usize, emit: &mut impl FnMut(IndexedEntry)) {
    if *dir_budget == 0 {
        return;
    }
    let key = dir.to_string_lossy().to_ascii_lowercase();
    if !visited.insert(key) {
        return;
    }
    *dir_budget = dir_budget.saturating_sub(1);
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    for ent in rd.flatten() {
        let Ok(ft) = ent.file_type() else { continue };
        let path = ent.path();
        let name = ent.file_name().to_string_lossy().into_owned();
        if ft.is_dir() {
            if depth_left > 0 && !is_reparse(&ent) {
                let full = path.to_string_lossy();
                if !folder_search::should_skip_dir(&name, &full) {
                    subdirs.push(path);
                }
            }
        } else if ft.is_file() {
            let full = path.to_string_lossy();
            let Some(kind) = folder_search::program_kind(&full) else { continue };
            if shortcuts_only && kind != EntryKind::Shortcut {
                continue;
            }
            if kind == EntryKind::Executable && folder_search::is_noise_binary(&name) {
                continue;
            }
            emit(folder_search::entry_from_path(&full, kind));
        }
    }
    if depth_left > 0 {
        for sub in subdirs {
            if *dir_budget == 0 {
                break;
            }
            walk_programs(&sub, depth_left - 1, shortcuts_only, visited, dir_budget, emit);
        }
    }
}

/// Read installed Epic Games manifests so their launch executables & titles are indexed cleanly.
fn epic_games() -> Vec<IndexedEntry> {
    let Ok(pd) = std::env::var("ProgramData") else { return vec![] };
    let dir = PathBuf::from(pd).join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("item")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Some((display, full_str)) = folder_search::parse_epic_manifest(&text) else { continue };
        if !Path::new(&full_str).is_file() {
            continue;
        }
        let mut entry = folder_search::entry_from_path(&full_str, EntryKind::Executable);
        if !display.is_empty() {
            entry.name = display;
        }
        entry.game = true;
        out.push(entry);
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 2] = [r"\AppData\", r"\Start Menu\"];

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':'], "")).filter(|w| !w.is_empty()).collect();
    (!words.is_empty()).then(|| words.iter().map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND "))
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| !h.path.is_empty() && !OF_NO_USE.iter().any(|p| h.path.contains(p)))
        .collect())
}

/// Native Windows Save File dialog for JSON layout backups.
pub fn pick_save_json(default_name: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileSaveDialog, IFileSaveDialog, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH};
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dlg.SetOptions(FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST);
        let filter = [COMDLG_FILTERSPEC { pszName: w!("Smoove Layout (*.json)"), pszSpec: w!("*.json") }];
        let _ = dlg.SetFileTypes(&filter);
        let _ = dlg.SetDefaultExtension(w!("json"));
        let _ = dlg.SetFileName(&HSTRING::from(default_name));
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let pw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = pw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(pw.0 as *const _));
        path
    }
}

/// Native Windows Open File dialog for JSON layout backups.
pub fn pick_open_json() -> Option<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH};
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dlg.SetOptions(FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
        let filter = [COMDLG_FILTERSPEC { pszName: w!("Smoove Layout (*.json)"), pszSpec: w!("*.json") }];
        let _ = dlg.SetFileTypes(&filter);
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let pw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = pw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(pw.0 as *const _));
        path
    }
}

/// Native Windows Open File dialog allowing multi-select of any files (used by SmooveDrop Send).
pub fn pick_any_files() -> Vec<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH};
    let _com = crate::util::ComGuard::sta();
    let mut out = Vec::new();
    unsafe {
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return out };
        let _ = dlg.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
        if dlg.Show(None).is_err() {
            return out;
        }
        let Ok(items) = dlg.GetResults() else { return out };
        let count = items.GetCount().unwrap_or(0);
        for idx in 0..count {
            if let Ok(item) = items.GetItemAt(idx) {
                if let Ok(pw) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    if let Ok(s) = pw.to_string() {
                        out.push(PathBuf::from(s));
                    }
                    CoTaskMemFree(Some(pw.0 as *const _));
                }
            }
        }
    }
    out
}
