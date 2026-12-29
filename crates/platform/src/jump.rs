//! Reading an app's tasks (`CustomDestinations`) and recent files (`IApplicationDocumentLists` + recent shortcuts).
//! Never writes to Windows' folders.
use crate::util::{reg_u32, take, text};
use smooth_core::jump::{custom_destinations_names, normalize_path_id, parse_custom_destinations_full, MAX_CATEGORY_ITEMS, MAX_CUSTOM_TOTAL, MAX_FILES, MAX_TASKS};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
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

/// One task from an app's Jump List (e.g. *New private window*, a WhatsApp chat, or a Spotify playlist).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEntry {
    pub name: String,
    /// Packaged AppUserModelId for Modern Jump List items (e.g. WhatsApp, ChatGPT), empty for classic Win32 links.
    pub aumid: String,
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

/// `PKEY_AppUserModel_ID`: `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5`.
const PKEY_AUMID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
/// `PKEY_AppUserModel_IsDestListSeparator`: `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 6`.
const PKEY_SEPARATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 6 };
/// `PKEY_AppUserModel_ActivationContext`: `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 20` (used by Modern Jump Lists & Spotify).
const PKEY_ACTIVATION_ARGS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 20 };
/// `PKEY_Link_Arguments`: `{436F2667-14E2-4FEB-B30A-146C53B5B674}, 100`.
const PKEY_LINK_ARGS: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x436F2667_14E2_4FEB_B30A_146C53B5B674), pid: 100 };

/// Windows setting: *Show recently opened items in Start, Jump Lists, and File Explorer*.
/// Absent means enabled (Windows default).
pub fn track_docs_enabled() -> bool {
    reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_TrackDocs") != Some(0)
}

/// Hard time budget for the fallback `.lnk` scan so `load()` always finishes well inside the 100 ms menu wait.
const FALLBACK_BUDGET: Duration = Duration::from_millis(55);
const FALLBACK_BUDGET_WITH_TASKS: Duration = Duration::from_millis(25);

/// Load tasks, custom categories (e.g. *Most visited*, *Recently closed*), and recent files for `app_id`.
/// `extra_ids` may hold running-window AUMIDs or exe paths for the same app.
/// Call on a background thread (never on the UI thread).
pub fn load(app_id: &str, app_target: &str, extra_ids: &[String], include_recent: bool) -> JumpList {
    if app_id.is_empty() || app_id.starts_with("steam:") {
        return JumpList::default();
    }
    let started = Instant::now();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let allow_recent = include_recent && track_docs_enabled();
    let (tasks, categories) = load_destinations(app_id, app_target, extra_ids, allow_recent);
    let files = if allow_recent {
        let budget = if !tasks.is_empty() { FALLBACK_BUDGET_WITH_TASKS } else { FALLBACK_BUDGET };
        let allow_fallback = categories.is_empty();
        load_recent(app_id, app_target, extra_ids, allow_fallback, started + budget)
    } else {
        Vec::new()
    };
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
    let fallback_aumid = candidates.iter().find(|c| c.contains('!')).map(String::as_str).unwrap_or("");
    let mut tasks = Vec::new();
    let mut seen = HashSet::new();
    for slice in parsed.tasks {
        if tasks.len() >= MAX_TASKS {
            break;
        }
        if let Some(entry) = decode_task_link(slice, fallback_aumid) {
            let key = format!("{}|{}|{}|{}", entry.name.to_lowercase(), entry.aumid.to_lowercase(), entry.target.to_lowercase(), entry.args.to_lowercase());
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
                if let Some(entry) = decode_task_link(slice, fallback_aumid) {
                    let key = format!("{}|{}|{}|{}", entry.name.to_lowercase(), entry.aumid.to_lowercase(), entry.target.to_lowercase(), entry.args.to_lowercase());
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

fn decode_task_link(slice: &[u8], fallback_aumid: &str) -> Option<TaskEntry> {
    unsafe {
        let stream = SHCreateMemStream(Some(slice))?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistStream>().ok()?.Load(&stream).ok()?;

        // Skip Jump List separators and read modern Jump List properties (AUMID + activation args).
        let mut title = String::new();
        let mut aumid = String::new();
        let mut prop_args = String::new();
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
            if let Ok(v) = store.GetValue(&PKEY_AUMID) {
                let s = v.to_string();
                if !s.trim().is_empty() {
                    aumid = s.trim().to_string();
                }
            }
            for key in [&PKEY_ACTIVATION_ARGS, &PKEY_LINK_ARGS] {
                if !prop_args.is_empty() {
                    break;
                }
                if let Ok(v) = store.GetValue(key) {
                    let s = v.to_string();
                    if !s.trim().is_empty() {
                        prop_args = s.trim().to_string();
                    }
                }
            }
        }

        let mut target_buf = [0u16; 1024];
        let _ = link.GetPath(&mut target_buf, std::ptr::null_mut(), 0);
        let mut target = text(&target_buf);

        let mut args_buf = [0u16; 2048];
        let _ = link.GetArguments(&mut args_buf);
        let mut args = text(&args_buf);
        if args.is_empty() && !prop_args.is_empty() {
            args = prop_args;
        }

        let mut dir_buf = [0u16; 1024];
        let _ = link.GetWorkingDirectory(&mut dir_buf);
        let dir = text(&dir_buf);

        // Packaged MSIX apps inside WindowsApps cannot be executed directly via ShellExecuteW on their .exe;
        // remember their AUMID so run_task can use protocol launch or IApplicationActivationManager.
        if aumid.is_empty() && !fallback_aumid.is_empty() && target.to_ascii_lowercase().contains("\\windowsapps\\") {
            aumid = fallback_aumid.to_string();
        }
        // Modern Jump List entries (WhatsApp, ChatGPT) synthesize a non-existent Desktop\<AUMID> path in GetPath().
        if !aumid.is_empty() && (!Path::new(&target).exists() || target.starts_with("\\\\")) {
            target.clear();
        }
        if aumid.is_empty() && (target.is_empty() || target.starts_with("\\\\")) {
            return None;
        }

        if title.is_empty() {
            let mut desc_buf = [0u16; 512];
            let _ = link.GetDescription(&mut desc_buf);
            let d = text(&desc_buf);
            if !d.is_empty() {
                title = resolve_indirect(&d);
            }
        }
        if title.is_empty() && !target.is_empty() {
            title = Path::new(&target).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
        let name = title.trim().to_string();
        if name.is_empty() {
            return None;
        }
        Some(TaskEntry { name, aumid, target, args, dir })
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

fn load_recent(app_id: &str, app_target: &str, extra_ids: &[String], allow_fallback: bool, deadline: Instant) -> Vec<RecentFile> {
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
    if !allow_fallback || app_target.is_empty() || allow_dirs || Instant::now() >= deadline {
        return Vec::new();
    }
    load_recent_fallback(app_target, deadline)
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
        for list_type in [ADLT_RECENT, ADLT_FREQUENT] {
            if out.len() >= MAX_FILES {
                break;
            }
            let Ok(arr): Result<IObjectArray> = lists.GetList(list_type, 24) else {
                continue;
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
    }
    out
}

type LnkCache = Mutex<HashMap<PathBuf, (SystemTime, Option<String>)>>;

/// In-memory cache of resolved `.lnk` targets keyed by `(path, mtime)` so repeated right-clicks stay under a few ms.
/// Never written to disk.
fn lnk_cache() -> &'static LnkCache {
    static CACHE: OnceLock<LnkCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// In-memory cache of file-extension to executable associations.
fn assoc_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn resolve_lnk_cached(lnk: &Path, modified: SystemTime) -> Option<String> {
    if let Ok(g) = lnk_cache().lock() {
        if let Some((m, val)) = g.get(lnk) {
            if *m == modified {
                return val.clone();
            }
        }
    }
    let resolved = resolve_lnk(lnk);
    if let Ok(mut g) = lnk_cache().lock() {
        if g.len() > 256 {
            g.clear();
        }
        g.insert(lnk.to_path_buf(), (modified, resolved.clone()));
    }
    resolved
}

fn assoc_executable_cached(ext: &str) -> String {
    if let Ok(g) = assoc_cache().lock() {
        if let Some(v) = g.get(ext) {
            return v.clone();
        }
    }
    let exe = assoc_executable(ext).replace('/', "\\").to_lowercase();
    if let Ok(mut g) = assoc_cache().lock() {
        if g.len() > 128 {
            g.clear();
        }
        g.insert(ext.to_string(), exe.clone());
    }
    exe
}

/// Fallback: scan the newest 60 `.lnk` shortcuts in Windows' Recent folder within `deadline` and keep those whose
/// associated executable matches `app_target`.
fn load_recent_fallback(app_target: &str, deadline: Instant) -> Vec<RecentFile> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent");
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if Instant::now() >= deadline {
        return Vec::new();
    }
    entries.sort_by_key(|x| std::cmp::Reverse(x.0));

    let want = app_target.replace('/', "\\").to_lowercase();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for (modified, lnk) in entries.into_iter().take(60) {
        if out.len() >= MAX_FILES || Instant::now() >= deadline {
            break;
        }
        let Some(target) = resolve_lnk_cached(&lnk, modified) else { continue };
        if target.starts_with("\\\\") {
            continue;
        }
        let p = Path::new(&target);
        let Some(ext) = p.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())) else {
            continue;
        };
        let assoc = assoc_executable_cached(&ext);
        if assoc == want {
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

fn is_protocol_uri(s: &str) -> bool {
    let s = s.trim();
    let Some((scheme, rest)) = s.split_once("://") else { return false };
    !scheme.is_empty() && !rest.is_empty() && !s.contains(char::is_whitespace) && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// Execute a Jump List task shortcut (classic Win32 `.exe` + args, MSIX protocol task, or Modern Jump List AUMID + args).
pub fn run_task(aumid: &str, target: &str, args: &str, dir: &str) -> bool {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    crate::util::earn_foreground();
    crate::wins::let_forward();

    let ok = (|| {
        // 1. MSIX apps whose Jump List passes a registered protocol URL (e.g. Claude `claude://...`)
        //    cannot be ShellExecuted directly from `C:\Program Files\WindowsApps\...`; open the protocol URI directly.
        if target.to_ascii_lowercase().contains("\\windowsapps\\")
            && is_protocol_uri(args)
            && unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(args.trim()), None, None, SW_SHOWNORMAL).0 as usize > 32 }
        {
            return true;
        }

        // 2. Modern Jump List items (WhatsApp conversations, ChatGPT chats) carry a packaged AUMID + activation args.
        if !aumid.is_empty() {
            let activated = unsafe {
                let res = (|| -> Result<u32> {
                    let mgr: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
                    mgr.ActivateApplication(&HSTRING::from(aumid), &HSTRING::from(args), AO_NONE)
                })();
                res.is_ok()
            };
            if activated {
                return true;
            }
        }

        // 3. Classic Win32 Jump List items (Brave, Chrome, Edge, Spotify playlists, Terminal, editors).
        if target.is_empty() || target.starts_with("\\\\") {
            return false;
        }
        let effective_dir = if !dir.is_empty() { dir.to_string() } else { Path::new(target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() };
        let dir_h = (!effective_dir.is_empty()).then(|| HSTRING::from(effective_dir));
        let dir_p = dir_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        let args_h = (!args.is_empty()).then(|| HSTRING::from(args));
        let args_p = args_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), args_p, dir_p, SW_SHOWNORMAL).0 as usize > 32 }
    })();

    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    ok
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
        // Exercise the real Brave executable target as well to prove fallback stays well inside the 100 ms menu budget.
        let started = Instant::now();
        let brave = load("Brave", r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", &[], true);
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_millis(95), "Brave jump list took {elapsed:?}, exceeding menu wait budget");
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let cd = PathBuf::from(&appdata).join(r"Microsoft\Windows\Recent\CustomDestinations");
            if cd.join("407962ce3d4220f.customDestinations-ms").is_file() {
                assert!(!brave.tasks.is_empty(), "expected Brave tasks (e.g. New private window), got {brave:?}");
            }
            // Modern Jump List apps (WhatsApp, ChatGPT) must decode their AUMID + activation args from IPropertyStore.
            if cd.join("c830762833f50d19.customDestinations-ms").is_file() {
                let wa = load("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", "", &[], true);
                assert!(wa.tasks.iter().any(|t| t.aumid == "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App" && !t.args.is_empty()), "WhatsApp jump list should decode AUMID + args: {wa:?}");
            }
            if cd.join("3c6e5c18e9f546e6.customDestinations-ms").is_file() {
                let gpt = load("OpenAI.Codex_2p2nqsd0c76g0!App", "", &[], true);
                assert!(
                    gpt.tasks.iter().chain(gpt.categories.iter().flat_map(|c| &c.items)).any(|t| t.aumid == "OpenAI.Codex_2p2nqsd0c76g0!App" && !t.args.is_empty()),
                    "ChatGPT jump list should decode AUMID + args: {gpt:?}"
                );
            }
            // Spotify stores --uri=spotify:playlist:... in IPropertyStore rather than IShellLink::GetArguments.
            if cd.join("25adeb876e923b30.customDestinations-ms").is_file() {
                let spot_exe = PathBuf::from(&appdata).join(r"Spotify\Spotify.exe");
                let sp = load(&spot_exe.to_string_lossy(), &spot_exe.to_string_lossy(), &[], true);
                assert!(sp.categories.iter().flat_map(|c| &c.items).any(|t| t.args.contains("spotify:")), "Spotify jump list should decode playlist URI args: {sp:?}");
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
