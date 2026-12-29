//! Reading an app's tasks (`CustomDestinations`) and recent files (`IApplicationDocumentLists` + recent shortcuts).
//! Never writes to Windows' folders.
use crate::util::{reg_u32, take, text};
use smooth_core::jump::{custom_destinations_names, normalize_path_id, parse_custom_destinations_full, MAX_CATEGORY_ITEMS, MAX_CUSTOM_TOTAL, MAX_FILES, MAX_TASKS};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::{PKEY_Link_TargetParsingPath, PKEY_Title};
use windows::Win32::System::Com::StructuredStorage::PropVariantToBoolean;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// One task from an app's Jump List (e.g. *New private window*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEntry {
    pub name: String,
    pub target: String,
    pub args: String,
    pub dir: String,
}

/// One recent file belonging to an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    pub name: String,
    pub path: String,
}

/// One custom category from an app's Jump List (e.g. *Most visited* or *Recently closed*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpCategory {
    pub name: String,
    pub items: Vec<TaskEntry>,
}

/// Tasks, custom categories, and recent files shown above an app's right-click menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpList {
    pub tasks: Vec<TaskEntry>,
    pub categories: Vec<JumpCategory>,
    pub files: Vec<RecentFile>,
}

impl JumpList {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.categories.is_empty() && self.files.is_empty()
    }
}

/// `PKEY_AppUserModel_IsDestListSeparator`: `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 6`.
const PKEY_SEPARATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 6 };

/// Windows setting: *Show recently opened items in Start, Jump Lists, and File Explorer*.
/// Absent means enabled (Windows default).
pub fn track_docs_enabled() -> bool {
    reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_TrackDocs") != Some(0)
}

/// Load tasks, custom categories (e.g. *Most visited*, *Recently closed*), and recent files for `app_id`.
/// `extra_ids` may hold running-window AUMIDs or exe paths for the same app.
/// Call on a background thread (never on the UI thread).
pub fn load(app_id: &str, app_target: &str, extra_ids: &[String], include_recent: bool) -> JumpList {
    if app_id.is_empty() || app_id.starts_with("steam:") {
        return JumpList::default();
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let allow_recent = include_recent && track_docs_enabled();
    let (tasks, categories) = load_destinations(app_id, app_target, extra_ids, allow_recent);
    let files = if allow_recent { load_recent(app_id, app_target, extra_ids) } else { Vec::new() };
    unsafe {
        CoUninitialize();
    }
    JumpList { tasks, categories, files }
}

fn known_folder_prefixes() -> Vec<(String, &'static str)> {
    let mut pairs = Vec::new();
    let folders: [(&GUID, &str); 6] = [
        (&FOLDERID_System, "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"),
        (&FOLDERID_SystemX86, "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}"),
        (&FOLDERID_Windows, "{F38BF404-1D43-42F2-9305-67DE0B28FC23}"),
        (&FOLDERID_ProgramFilesX86, "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"),
        (&FOLDERID_ProgramFiles, "{6D809377-6AF0-444B-8957-A3773F02200E}"),
        (&FOLDERID_LocalAppData, "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}"),
    ];
    for (id, guid) in folders {
        if let Ok(p) = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) } {
            let s = take(p);
            if !s.is_empty() {
                pairs.push((s, guid));
            }
        }
    }
    // Longest prefix first so System32 matches before Windows.
    pairs.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
    pairs
}

fn load_destinations(app_id: &str, app_target: &str, extra_ids: &[String], include_categories: bool) -> (Vec<TaskEntry>, Vec<JumpCategory>) {
    let Some(appdata) = std::env::var_os("APPDATA") else { return (Vec::new(), Vec::new()) };
    let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent\CustomDestinations");

    let mut candidates = vec![app_id.to_string()];
    let mut push = |s: String| {
        if !s.is_empty() && !candidates.iter().any(|c| c.eq_ignore_ascii_case(&s)) {
            candidates.push(s);
        }
    };
    let prefixes = known_folder_prefixes();
    let refs: Vec<(&str, &str)> = prefixes.iter().map(|(p, g)| (p.as_str(), *g)).collect();
    for raw in std::iter::once(app_target).chain(extra_ids.iter().map(String::as_str)) {
        if raw.is_empty() {
            continue;
        }
        if let Some(norm) = normalize_path_id(raw, &refs) {
            push(norm);
        }
        push(raw.to_string());
    }

    let Some(bytes) = candidates.iter().find_map(|id| {
        custom_destinations_names(id).into_iter().find_map(|file| {
            let path = dir.join(file);
            let meta = std::fs::metadata(&path).ok()?;
            if meta.len() == 0 || meta.len() > 512 * 1024 {
                return None;
            }
            std::fs::read(path).ok()
        })
    }) else {
        return (Vec::new(), Vec::new());
    };

    let parsed = parse_custom_destinations_full(&bytes);
    let mut tasks = Vec::new();
    let mut seen = HashSet::new();
    for slice in parsed.tasks {
        if tasks.len() >= MAX_TASKS {
            break;
        }
        if let Some(entry) = decode_task_link(slice) {
            let key = format!("{}|{}|{}", entry.name.to_lowercase(), entry.target.to_lowercase(), entry.args.to_lowercase());
            if seen.insert(key) {
                tasks.push(entry);
            }
        }
    }

    let mut categories = Vec::new();
    if include_categories {
        let mut total = 0usize;
        for cat in parsed.categories {
            if total >= MAX_CUSTOM_TOTAL {
                break;
            }
            let name = resolve_indirect(&cat.title).trim().to_string();
            if name.is_empty() {
                continue;
            }
            let mut items = Vec::new();
            let mut cat_seen = HashSet::new();
            for slice in cat.links {
                if items.len() >= MAX_CATEGORY_ITEMS || total >= MAX_CUSTOM_TOTAL {
                    break;
                }
                if let Some(entry) = decode_task_link(slice) {
                    let key = format!("{}|{}|{}", entry.name.to_lowercase(), entry.target.to_lowercase(), entry.args.to_lowercase());
                    if cat_seen.insert(key) {
                        items.push(entry);
                        total += 1;
                    }
                }
            }
            if !items.is_empty() {
                categories.push(JumpCategory { name, items });
            }
        }
    }
    (tasks, categories)
}

fn decode_task_link(slice: &[u8]) -> Option<TaskEntry> {
    unsafe {
        let stream = SHCreateMemStream(Some(slice))?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistStream>().ok()?.Load(&stream).ok()?;

        // Skip Jump List separators.
        let mut title = String::new();
        if let Ok(store) = link.cast::<IPropertyStore>() {
            if let Ok(sep) = store.GetValue(&PKEY_SEPARATOR) {
                if PropVariantToBoolean(&sep).ok().is_some_and(|b| b.as_bool()) {
                    return None;
                }
            }
            if let Ok(v) = store.GetValue(&PKEY_Title) {
                let s = v.to_string();
                if !s.is_empty() {
                    title = resolve_indirect(&s);
                }
            }
        }

        let mut target_buf = [0u16; 1024];
        let _ = link.GetPath(&mut target_buf, std::ptr::null_mut(), 0);
        let target = text(&target_buf);
        if target.is_empty() || target.starts_with("\\\\") {
            return None;
        }

        let mut args_buf = [0u16; 2048];
        let _ = link.GetArguments(&mut args_buf);
        let args = text(&args_buf);

        let mut dir_buf = [0u16; 1024];
        let _ = link.GetWorkingDirectory(&mut dir_buf);
        let dir = text(&dir_buf);

        if title.is_empty() {
            let mut desc_buf = [0u16; 512];
            let _ = link.GetDescription(&mut desc_buf);
            let d = text(&desc_buf);
            if !d.is_empty() {
                title = resolve_indirect(&d);
            }
        }
        if title.is_empty() {
            title = Path::new(&target).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
        let name = title.trim().to_string();
        if name.is_empty() {
            return None;
        }
        Some(TaskEntry { name, target, args, dir })
    }
}

fn resolve_indirect(s: &str) -> String {
    if !s.starts_with('@') {
        return s.to_string();
    }
    let mut out = [0u16; 512];
    let ok = unsafe { SHLoadIndirectString(&HSTRING::from(s), &mut out, None) }.is_ok();
    if ok {
        let resolved = text(&out);
        if !resolved.is_empty() {
            return resolved;
        }
    }
    s.to_string()
}

fn load_recent(app_id: &str, app_target: &str, extra_ids: &[String]) -> Vec<RecentFile> {
    let allow_dirs = app_id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER);
    for id in std::iter::once(app_id).chain(extra_ids.iter().map(String::as_str)) {
        if id.is_empty() {
            continue;
        }
        let from_shell = load_recent_from_shell(id, allow_dirs);
        if !from_shell.is_empty() {
            return from_shell;
        }
    }
    if app_target.is_empty() || allow_dirs {
        return Vec::new();
    }
    load_recent_fallback(app_target)
}

fn load_recent_from_shell(app_id: &str, allow_dirs: bool) -> Vec<RecentFile> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    unsafe {
        let Ok(lists): Result<IApplicationDocumentLists> = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else {
            return out;
        };
        if lists.SetAppID(&HSTRING::from(app_id)).is_err() {
            return out;
        }
        let Ok(arr): Result<IObjectArray> = lists.GetList(ADLT_RECENT, 24) else {
            return out;
        };
        let count = arr.GetCount().unwrap_or(0).min(64);
        for idx in 0..count {
            if out.len() >= MAX_FILES {
                break;
            }
            let path = if let Ok(item) = arr.GetAt::<IShellItem>(idx) {
                item.GetDisplayName(SIGDN_FILESYSPATH).map(take).unwrap_or_default()
            } else if let Ok(link) = arr.GetAt::<IShellLinkW>(idx) {
                let mut buf = [0u16; 1024];
                let _ = link.GetPath(&mut buf, std::ptr::null_mut(), 0);
                text(&buf)
            } else {
                String::new()
            };
            push_recent(&mut out, &mut seen, path, allow_dirs);
        }
    }
    out
}

/// Fallback: scan the newest 60 `.lnk` shortcuts in Windows' Recent folder and keep those whose associated
/// executable matches `app_target`.
fn load_recent_fallback(app_target: &str) -> Vec<RecentFile> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent");
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    entries.sort_by_key(|x| std::cmp::Reverse(x.0));

    let want = app_target.replace('/', "\\").to_lowercase();
    let mut ext_cache: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for (_, lnk) in entries.into_iter().take(60) {
        if out.len() >= MAX_FILES {
            break;
        }
        let Some(target) = resolve_lnk(&lnk) else { continue };
        if target.starts_with("\\\\") {
            continue;
        }
        let p = Path::new(&target);
        let Some(ext) = p.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())) else {
            continue;
        };
        let assoc = ext_cache.entry(ext.clone()).or_insert_with(|| assoc_executable(&ext).replace('/', "\\").to_lowercase());
        if *assoc == want {
            push_recent(&mut out, &mut seen, target, false);
        }
    }
    out
}

fn push_recent(out: &mut Vec<RecentFile>, seen: &mut HashSet<String>, path: String, allow_dirs: bool) {
    if path.is_empty() || path.starts_with("\\\\") {
        return;
    }
    let p = Path::new(&path);
    let exists = if allow_dirs { p.is_file() || p.is_dir() } else { p.is_file() };
    if !exists {
        return;
    }
    let key = path.to_lowercase();
    if !seen.insert(key) {
        return;
    }
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !name.is_empty() {
        out.push(RecentFile { name, path });
    }
}

fn resolve_lnk(lnk: &Path) -> Option<String> {
    unsafe {
        let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(lnk.as_os_str()), None).ok()?;
        let s = i.GetString(&PKEY_Link_TargetParsingPath).map(take).ok()?;
        (!s.is_empty()).then_some(s)
    }
}

fn assoc_executable(ext: &str) -> String {
    unsafe {
        let mut len = 0u32;
        let ext_h = HSTRING::from(ext);
        let _ = AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, &ext_h, None, None, &mut len);
        if len == 0 || len > 1024 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize];
        if AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, &ext_h, None, Some(PWSTR(buf.as_mut_ptr())), &mut len).is_ok() {
            text(&buf)
        } else {
            String::new()
        }
    }
}

/// Open `file` specifically with `app_id` / `app_target`.
pub fn open_file_with(app_id: &str, app_target: &str, file: &str) -> bool {
    if file.is_empty() {
        return false;
    }
    if Path::new(file).is_dir() && app_id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
        return crate::util::open(file);
    }
    if app_id.contains('!') {
        let ok = unsafe {
            let res = (|| -> Result<u32> {
                let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None)?;
                let one: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
                m.ActivateForFile(&HSTRING::from(app_id), &one, w!("open"))
            })();
            res.is_ok()
        };
        if ok {
            return true;
        }
    }
    if !app_target.is_empty() && Path::new(app_target).is_file() {
        let quoted = format!("\"{}\"", file.replace('"', ""));
        if crate::util::run(app_target, &quoted, false) {
            return true;
        }
    }
    crate::util::open(file)
}

/// Execute a Jump List task shortcut.
pub fn run_task(target: &str, args: &str, dir: &str) -> bool {
    if target.is_empty() || target.starts_with("\\\\") {
        return false;
    }
    let dir_h = (!dir.is_empty()).then(|| HSTRING::from(dir));
    let dir_p = dir_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
    let args_h = (!args.is_empty()).then(|| HSTRING::from(args));
    let args_p = args_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), args_p, dir_p, SW_SHOWNORMAL).0 as usize > 32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_without_panicking_for_known_and_unknown_apps() {
        let _ = load("NoSuchApp.DoesNotExist", "", &[], true);
        let _ = load("steam://rungameid/123", "", &[], true);
        let _ = load("Microsoft.Windows.Explorer", "", &[], true);
        let _ = load("Chrome", "", &[], true);
        let brave = load("Brave", "", &[], true);
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let p = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent\CustomDestinations\407962ce3d4220f.customDestinations-ms");
            if p.is_file() {
                assert!(!brave.tasks.is_empty(), "expected Brave tasks (e.g. New private window), got {brave:?}");
                assert!(!brave.categories.is_empty(), "expected Brave custom categories (e.g. Most visited / Recently closed), got {brave:?}");
            }
        }
        let _ = load("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "", &[], true);
    }

    #[test]
    fn every_local_custom_destination_parses_cleanly() {
        let Some(appdata) = std::env::var_os("APPDATA") else { return };
        let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent\CustomDestinations");
        let Ok(read) = std::fs::read_dir(dir) else { return };
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "customDestinations-ms") {
                if let Ok(bytes) = std::fs::read(&path) {
                    let parsed = parse_custom_destinations_full(&bytes);
                    assert!(parsed.tasks.len() <= MAX_TASKS);
                    let total_cat: usize = parsed.categories.iter().map(|c| c.links.len()).sum();
                    assert!(total_cat <= MAX_CUSTOM_TOTAL);
                }
            }
        }
    }
}
