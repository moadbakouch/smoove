//! Installed apps, their icons, and what is pinned to the Windows taskbar.
use crate::image::{self, Pixels};
use crate::util::{reg_bytes, reg_keys, reg_text, reg_u32, take};
use crate::Post;
use smooth_core::removal::{self, Entries, Entry, Remove};
use smooth_core::tasks::Shortcut;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME};
use windows::Win32::Storage::Packaging::Appx::{GetStagedPackageOrigin, PackageOrigin, PackageOrigin_Inbox};
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_NAME};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The name Windows knows it by, valid under `shell:AppsFolder`; a `steam:` link for games.
    pub id: String,
    pub name: String,
    /// The program behind the shortcut, if there is one.
    pub target: String,
    /// The folder of a package or a game.
    pub place: String,
    pub remove: Remove,
}

fn prop(i: &IShellItem2, k: &PROPERTYKEY) -> String {
    unsafe { i.GetString(k).map(take).unwrap_or_default() }
}

/// Known to Windows by these names, but not to the bindings.
const fn package(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid }
}
const PACKAGE_PLACE: PROPERTYKEY = package(15);
const PACKAGE_NAME: PROPERTYKEY = package(21);

/// Shortcuts that hand something to a common program, such as a prepared command prompt, must
/// not claim every window of that program. The flag says whether the shortcut has arguments.
fn own_targets(v: Vec<(App, bool)>) -> Vec<App> {
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let plain: std::collections::HashSet<String> = v.iter().filter(|a| !a.1).map(|a| a.0.target.to_lowercase()).collect();
    v.into_iter()
        .map(|(mut a, args)| {
            let t = a.target.to_lowercase();
            if args && (t.starts_with(&windows) || plain.contains(&t)) {
                a.target.clear();
            }
            a
        })
        .collect()
}

/// Everything in the Start menu's app list.
pub fn installed() -> Vec<App> {
    let read = || -> Result<Vec<(App, bool)>> {
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(i) = one[0].take() else { break };
                let Ok(id) = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
                let Ok(name) = i.GetDisplayName(SIGDN_NORMALDISPLAY) else { continue };
                let i = i.cast::<IShellItem2>().ok();
                let get = |k| i.as_ref().map(|i| prop(i, k)).unwrap_or_default();
                let mut a = App { id: take(id), name: take(name), target: get(&PKEY_Link_TargetParsingPath), ..Default::default() };
                if a.id.contains('!') {
                    a.place = get(&PACKAGE_PLACE);
                    a.remove = removable(get(&PACKAGE_NAME));
                }
                out.push((a, !get(&PKEY_Link_Arguments).is_empty()));
            }
            Ok(out)
        }
    };
    let mut v = own_targets(read().unwrap_or_default());
    // Manuals, web links, and dead shortcuts pointing to removed executables only clutter Search.
    v.retain(|a| {
        let t = a.target.to_lowercase();
        let bad_ext = t.starts_with("http") || a.id.starts_with("http") || [".url", ".chm", ".txt", ".pdf", ".html", ".htm", ".rtf"].iter().any(|e| t.ends_with(e));
        if bad_ext {
            return false;
        }
        // Drop broken `.lnk` shortcuts whose target executable no longer exists on disk (ghost icons of uninstalled apps).
        if !a.id.contains('!') && a.target.get(1..3) == Some(":\\") && !Path::new(&a.target).exists() {
            return false;
        }
        true
    });
    let entries = Entries::new(entries());
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase() + "\\";
    for a in v.iter_mut().filter(|a| !a.id.contains('!')) {
        // What only starts a part of Windows can still have been installed.
        let own = a.target.get(1..3) == Some(":\\") && !a.target.to_lowercase().starts_with(&windows);
        a.remove = match (a.id.strip_prefix(STEAM), entries.find(&a.name, if own { &a.target } else { "" })) {
            (Some(n), _) => Remove::Steam(n.into()),
            (_, Some(e)) => Remove::Entry(e.clone()),
            _ if own => Remove::List,
            _ => Remove::No,
        };
    }
    v
}
fn removable(full: String) -> Remove {
    // Windows says no to these, although they come from the Store.
    let needed = ["Microsoft.SecHealthUI_", "Microsoft.DesktopAppInstaller_"].iter().any(|n| full.starts_with(n));
    let mut from = PackageOrigin::default();
    let known = !full.is_empty() && unsafe { GetStagedPackageOrigin(&HSTRING::from(&full), &mut from) }.is_ok();
    if known && !needed && from != PackageOrigin_Inbox {
        Remove::Package(full)
    } else {
        Remove::No
    }
}

const LISTS: [(HKEY, &str); 3] = [
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];
/// What "Installed apps" in the settings of Windows lists, except packages.
fn entries() -> Vec<Entry> {
    let mut out = vec![];
    for (n, (root, list)) in LISTS.into_iter().enumerate() {
        for k in reg_keys(root, list) {
            let at = format!("{list}\\{k}");
            let text = |v| reg_text(root, &at, v).unwrap_or_default();
            let on = |v| reg_u32(root, &at, v) == Some(1);
            let name = text("DisplayName");
            if name.is_empty() || on("SystemComponent") || on("NoRemove") || !text("ParentKeyName").is_empty() {
                continue;
            }
            let mut command = removal::msi(&text("UninstallString"));
            if command.is_empty() && on("WindowsInstaller") && k.starts_with('{') && k.ends_with('}') && k[1..k.len() - 1].bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                command = format!("MsiExec.exe /X{k}");
            }
            if !command.is_empty() {
                out.push(Entry { key: format!("{n}{k}"), name, place: text("InstallLocation"), icon: text("DisplayIcon"), command });
            }
        }
    }
    out
}
/// Look up a program registered under Windows `App Paths` (`HKCU` then `HKLM`), catching custom-drive installs.
pub fn app_path_exe(exe_name: &str) -> Option<PathBuf> {
    let sub = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(raw) = reg_text(root, &sub, "") {
            let clean = crate::util::expand_env(raw.trim().trim_matches('"'));
            let p = PathBuf::from(&clean);
            if p.is_absolute() && crate::child::is_executable_file(&p) {
                return Some(p);
            }
        }
    }
    None
}

/// The folders of the installed programs whose name has this in it, wherever they were put.
pub fn folders_of(name: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for (root, list) in LISTS {
        for k in reg_keys(root, list) {
            let at = format!("{list}\\{k}");
            let text = |v| reg_text(root, &at, v).unwrap_or_default();
            if !text("DisplayName").to_lowercase().contains(name) {
                continue;
            }
            // Some say only where their icon or the program that removes them is.
            let icon = text("DisplayIcon");
            let icon = icon.rsplit_once(',').filter(|x| x.1.trim().trim_start_matches('-').parse::<u32>().is_ok()).map_or(&*icon, |x| x.0).trim_matches('"');
            let (gone, _) = removal::split(&text("UninstallString"), |p| Path::new(p).is_file());
            let all = [Some(PathBuf::from(text("InstallLocation").trim().trim_matches('"'))), Path::new(icon).parent().map(Into::into), Path::new(&gone).parent().map(Into::into)];
            for d in all.into_iter().flatten().filter(|d| d.is_absolute()) {
                if !out.iter().any(|x| x.as_os_str().eq_ignore_ascii_case(d.as_os_str())) {
                    out.push(d);
                }
            }
        }
    }
    out
}
/// Whether an entry is still in the list.
pub fn listed(e: &Entry) -> bool {
    let list = e.key.get(..1).and_then(|n| LISTS.get(n.parse::<usize>().ok()?));
    list.is_some_and(|(root, list)| reg_text(*root, &format!("{list}\\{}", &e.key[1..]), "DisplayName").is_some())
}

/// Start whatever removes an app. `Ok(false)`: somebody has thought better of it.
/// A package is gone when this returns; everything else asks its own questions and takes its time.
pub fn uninstall(r: &Remove) -> std::result::Result<bool, String> {
    let (program, args) = match r {
        Remove::No | Remove::List => return Ok(false),
        Remove::Package(full) => {
            use windows::Management::Deployment::PackageManager;
            let gone = PackageManager::new().and_then(|m| m.RemovePackageAsync(&HSTRING::from(full))).and_then(|o| o.join());
            let error = gone.and_then(|d| Ok((d.ExtendedErrorCode()?, d.ErrorText()?))).map_err(|e| e.message())?;
            return if error.0.is_ok() { Ok(true) } else { Err(Error::from(error.0).message()) };
        }
        Remove::Steam(n) => (format!("steam://uninstall/{n}"), String::new()),
        Remove::Entry(e) => removal::split(&e.command, |p| Path::new(p).is_file()),
    };
    if crate::util::run(&program, &args, false) {
        return Ok(true);
    }
    let e = Error::from_thread();
    if e.code() == ERROR_CANCELLED.to_hresult() {
        Ok(false)
    } else {
        Err(e.message())
    }
}

const STEAM: &str = "steam://rungameid/";
pub fn steam_library_paths() -> Vec<PathBuf> {
    steam_libs()
}
fn steam_libs() -> Vec<PathBuf> {
    use smooth_core::feeds::vdf;
    let Some(root) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return vec![] };
    let mut libs = vec![PathBuf::from(&root)];
    if let Ok(t) = std::fs::read_to_string(PathBuf::from(&root).join("steamapps/libraryfolders.vdf")) {
        libs.extend(vdf(&t, "path").into_iter().map(|p| PathBuf::from(p.replace("\\\\", "\\"))));
    }
    let mut seen = std::collections::HashSet::new();
    libs.retain(|p| seen.insert(p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()));
    libs
}
/// Installed Steam games.
pub fn steam() -> Vec<App> {
    use smooth_core::feeds::vdf;
    let mut out: Vec<App> = vec![];
    for l in steam_libs() {
        for f in std::fs::read_dir(l.join("steamapps")).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
            if let (Some(id), Some(name)) = (vdf(&t, "appid").first(), vdf(&t, "name").first()) {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let place = vdf(&t, "installdir").first().map(|d| l.join("steamapps/common").join(d).to_string_lossy().replace('/', "\\")).unwrap_or_default();
                let remove = Remove::Steam(id.to_string());
                let id = format!("{STEAM}{id}");
                if !name.starts_with("Steamworks") && !out.iter().any(|a| a.id == id) {
                    out.push(App { id, name: name.to_string(), place, remove, ..Default::default() });
                }
            }
        }
    }
    out
}

/// Parse an Epic Games Launcher `.item` manifest JSON into an `App` entry (discovers Rocket League & all Epic titles).
pub fn parse_epic_manifest(json: &str) -> Option<App> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.get("bIsIncompleteInstall").and_then(|x| x.as_bool()).unwrap_or(false) {
        return None;
    }
    let name = v.get("DisplayName")?.as_str()?.trim();
    let loc = v.get("InstallLocation")?.as_str()?.trim();
    let launch_exe = v.get("LaunchExecutable").and_then(|x| x.as_str()).unwrap_or("").trim();
    if name.is_empty() || loc.is_empty() {
        return None;
    }
    let exe_path = if !launch_exe.is_empty() { PathBuf::from(loc).join(launch_exe.replace('/', "\\")) } else { PathBuf::new() };
    let target = if exe_path.is_file() { exe_path.to_string_lossy().into_owned() } else { String::new() };
    let id = if !target.is_empty() {
        target.clone()
    } else if let (Some(ns), Some(item), Some(app)) = (v.get("CatalogNamespace").and_then(|x| x.as_str()), v.get("CatalogItemId").and_then(|x| x.as_str()), v.get("AppName").and_then(|x| x.as_str())) {
        format!("com.epicgames.launcher://apps/{ns}%3A{item}%3A{app}?action=launch&silent=true")
    } else {
        return None;
    };
    Some(App { id, name: name.into(), target, place: loc.replace('/', "\\"), remove: Remove::List })
}

/// Installed Epic Games titles (Rocket League, Fortnite, etc.) from `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests`.
pub fn epic_games() -> Vec<App> {
    let mut out = Vec::new();
    let prog_data = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let dir = prog_data.join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("item")) {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Some(app) = parse_epic_manifest(&raw) {
                    if !out.iter().any(|x: &App| x.name.eq_ignore_ascii_case(&app.name)) {
                        out.push(app);
                    }
                }
            }
        }
    }
    out
}

/// Additional installed apps/games registered in Windows Uninstall keys (GOG, Riot, EA, Ubisoft, portable installs)
/// that lack a Start Menu shortcut, with verified existing executables so dead uninstall entries never leak in.
pub fn extra_installed_apps() -> Vec<App> {
    let mut out = Vec::new();
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase() + "\\";
    for e in entries() {
        let low_name = e.name.to_ascii_lowercase();
        if low_name.contains("redistributable") || low_name.contains("runtime") || low_name.contains("sdk") || low_name.contains("driver") || low_name.contains("update for") {
            continue;
        }
        // Derive an executable from DisplayIcon when it points to a real non-uninstaller `.exe`.
        let raw_icon = e.icon.rsplit_once(',').filter(|x| x.1.trim().trim_start_matches('-').parse::<i32>().is_ok()).map_or(e.icon.as_str(), |x| x.0).trim().trim_matches('"');
        let low_icon = raw_icon.to_ascii_lowercase();
        if !low_icon.ends_with(".exe") || low_icon.starts_with(&windows) || low_icon.contains("unins") || low_icon.contains("uninstall") || low_icon.contains("setup") {
            continue;
        }
        let p = Path::new(raw_icon);
        if !p.is_file() {
            continue;
        }
        let place = if !e.place.is_empty() { e.place.clone() } else { p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default() };
        out.push(App { id: raw_icon.to_string(), name: e.name.clone(), target: raw_icon.to_string(), place, remove: Remove::Entry(e) });
    }
    out
}

fn item(id: &str) -> Result<IShellItem> {
    unsafe {
        let direct = id.contains(":\\") || id.starts_with("\\\\") || id.starts_with("::");
        let p = if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") };
        SHCreateItemFromParsingName(&HSTRING::from(p), None)
    }
}

/// The program behind a shortcut, and the arguments it is started with.
fn behind(id: &str) -> (String, String) {
    let Some(i) = item(id).ok().and_then(|i| i.cast::<IShellItem2>().ok()) else { return Default::default() };
    // Windows fills in `%windir%` and the like for a shortcut, but not for a program.
    let mut args = vec![0u16; 32_768];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(prop(&i, &PKEY_Link_Arguments)), Some(&mut args)) };
    (prop(&i, &PKEY_Link_TargetParsingPath), crate::util::text(&args))
}

/// The icon of an app id or of any file. `px` is the wanted size in pixels.
pub fn icon(id: &str, px: i32) -> Option<Pixels> {
    if let Some(app) = id.strip_prefix(STEAM) {
        return steam_icon(app, px);
    }
    unsafe {
        let it = item(id).ok()?;
        if let Some(p) = drawn(&it, px) {
            return Some(image::trim(p));
        }
        let f: IShellItemImageFactory = it.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p.map(image::trim)
    }
}
/// The icon straight from the file it is in. The usual way leaves every icon it has touched in a
/// list of the shell's, at 256×256 and for as long as the process lives: 48 MB for all apps here.
fn drawn(it: &IShellItem, px: i32) -> Option<Pixels> {
    unsafe {
        let x: IExtractIconW = it.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let (mut path, mut index, mut flags) = ([0u16; 1024], 0, 0);
        x.GetIconLocation(GIL_FORSHELL, &mut path, &mut index, &mut flags).ok()?;
        let mut h = HICON::default();
        if flags & GIL_NOTFILENAME == 0 {
            let file = crate::util::text(&path);
            if file.to_ascii_lowercase().ends_with(".ico") {
                return image::load(&file, px as u32).ok();
            }
            if let Some((p, _)) = crate::icon::from_program(&file, index, px as u32) {
                return Some(p);
            }
            SHDefExtractIconW(PCWSTR(path.as_ptr()), index, 0, Some(&mut h), None, px as u32).ok().ok()?;
        } else {
            x.Extract(PCWSTR(path.as_ptr()), index as u32, Some(&mut h), None, px as u32).ok()?;
        }
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p
    }
}
/// The picture Windows shows for a file, if it has one that is more than an icon.
pub fn thumbnail(path: &str, px: i32) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = item(path).ok()?.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}
/// A small preview of a file: the picture itself, a page, a video frame, or else its icon.
pub fn preview(path: &str, px: i32) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = item(path).ok()?.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_RESIZETOFIT).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}
/// Open a file the way "Open with" does, in the program whose name has `part` in it. Newer versions of the Snipping
/// Tool take files in no other way.
fn open_with(path: &str, part: &str) -> bool {
    let (path, part) = (path.to_string(), part.to_string());
    // The handlers refuse to work on a thread that shares its objects with others.
    let own = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = invoke(&path, &part).is_ok();
        if done {
            // Leaving at once would take the request along.
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        CoUninitialize();
        done
    });
    own.join().unwrap_or(false)
}
fn invoke(path: &str, part: &str) -> Result<()> {
    unsafe {
        let ext = path.rfind('.').map(|i| &path[i..]).unwrap_or_default();
        let all: IEnumAssocHandlers = SHAssocEnumHandlers(&HSTRING::from(ext), ASSOC_FILTER_NONE)?;
        loop {
            let (mut one, mut n) = ([None], 0);
            if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Err(E_FAIL.into());
            }
            let Some(h) = one[0].take() else { continue };
            if h.GetName().map(take).is_ok_and(|name| name.to_lowercase().contains(part)) {
                let data: IDataObject = item(path)?.BindToHandler(None, &BHID_DataObject)?;
                return h.Invoke(&data);
            }
        }
    }
}
/// Open a picture where it can be drawn on: in the Snipping Tool, or in whatever edits pictures here.
pub fn draw_on(path: &str) -> bool {
    unsafe {
        let snip = || -> Result<u32> {
            let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            let one: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item(path)?)?;
            m.ActivateForFile(w!("Microsoft.ScreenSketch_8wekyb3d8bbwe!App"), &one, w!("open"))
        };
        snip().is_ok() || open_with(path, "screensketch") || crate::util::edit(path)
    }
}
/// What a program that sends notifications calls itself, or what can be read from its id if nobody knows.
pub fn sender_name(id: &str) -> String {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let own = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "DisplayName"));
    own.filter(|n| !n.is_empty() && !n.starts_with("ms-resource:") && !n.starts_with('@'))
        .or_else(|| unsafe { item(id).ok()?.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(take) })
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| readable(id))
}
/// `Some.Company.TheirApp_8wekyb3d8bbwe!App` and `{GUID}\Their\TheirApp.exe` are both `TheirApp`.
fn readable(id: &str) -> String {
    let own = id.rsplit('\\').next().unwrap_or(id);
    let own = own.split('!').next().unwrap_or(own);
    let own = own.split('_').next().unwrap_or(own);
    let end = own.len().saturating_sub(4);
    let own = if own.get(end..).is_some_and(|e| e.eq_ignore_ascii_case(".exe")) { &own[..end] } else { own };
    let last = own.rsplit('.').find(|p| !p.trim().is_empty()).unwrap_or(own);
    if last.trim().is_empty() {
        id.trim().to_string()
    } else {
        last.trim().to_string()
    }
}
/// The picture a program registered for its notifications, when it is no app Windows knows.
pub fn sender_icon(id: &str) -> Option<Pixels> {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let path = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "IconUri"))?;
    image::load(&path, 128).ok()
}
/// The folder and the name of an installed game.
fn steam_game(app: &str) -> Option<(PathBuf, String)> {
    use smooth_core::feeds::vdf;
    steam_libs().into_iter().find_map(|l| {
        let t = std::fs::read_to_string(l.join(format!("steamapps/appmanifest_{app}.acf"))).ok()?;
        let dir = l.join("steamapps/common").join(vdf(&t, "installdir").first().filter(|d| !d.is_empty())?);
        Some((dir, vdf(&t, "name").first()?.to_string()))
    })
}
fn steam_icon(app: &str, px: i32) -> Option<Pixels> {
    if app.is_empty() || !app.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let root = PathBuf::from(reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?);
    // What Steam shows in its list is tiny. For the desktop it has a better one, and so has the game itself.
    if let Some(p) = crate::icon::of_steam(&root, app, px as u32).or_else(|| steam_game(app).and_then(|(dir, name)| crate::icon::of_game(&dir, &name, px as u32))) {
        return Some(image::trim(p));
    }
    let dir = root.join("appcache/librarycache").join(app);
    // Newer Steam keeps the square icon under a hashed name.
    let hashed = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "jpg") && p.file_stem().is_some_and(|s| s.len() == 40));
    let old = root.join(format!("appcache/librarycache/{app}_icon.jpg"));
    let file = hashed.or(old.exists().then_some(old));
    match file {
        Some(f) => image::load(&f.to_string_lossy(), px as u32).ok(),
        None => icon(&root.join("steam.exe").to_string_lossy().replace('/', "\\"), px),
    }
}

pub fn launch(id: &str, admin: bool) -> bool {
    let id = id.trim();
    if id.is_empty() {
        return false;
    }
    if id.starts_with("steam:") {
        return crate::util::open(id);
    }
    let direct = id.contains(":\\") || id.starts_with("\\\\");
    if admin && !direct {
        // Only a real program can be started as administrator.
        let (target, args) = behind(id);
        if !target.is_empty() {
            return crate::util::run(&target, &args, true);
        }
        return crate::util::run(&format!("shell:AppsFolder\\{id}"), "", true);
    }
    crate::util::run(&if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") }, "", admin)
}

/// Launch an additional window of an app that already has at least one window open (used when a
/// Workspace saves 2+ split-screen windows of the same browser, editor, terminal, or Explorer).
pub fn launch_new_window(app: &str, exe: &str) -> bool {
    let exe = exe.trim();
    if !exe.is_empty() && Path::new(exe).is_file() {
        let stem = Path::new(exe).file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let flag = match stem.as_str() {
            "chrome" | "brave" | "msedge" | "vivaldi" | "opera" | "arc" | "firefox" | "zen" | "waterfox" => Some("--new-window"),
            "code" | "code - insiders" | "cursor" | "windsurf" | "antigravity" | "antigravity ide" => Some("-n"),
            "wt" | "windowsterminal" => Some("-w new"),
            "explorer" => Some(""),
            _ => None,
        };
        if let Some(args) = flag {
            if crate::util::run(exe, args, false) {
                return true;
            }
        }
    }
    (!app.is_empty() && launch(app, false)) || (!exe.is_empty() && !exe.eq_ignore_ascii_case(app) && launch(exe, false))
}

/// Launch a custom folder item: URLs/Steam via `util::open` (without admin), `.lnk` shortcuts
/// resolved via `behind()` when `admin` is true, filesystem/executable targets via `util::run`,
/// and AUMIDs via `launch`.
pub fn launch_item(target: &str, args: &str, admin: bool) -> bool {
    let target = target.trim();
    if target.is_empty() {
        return false;
    }
    let lower = target.to_ascii_lowercase();
    if lower.starts_with("steam:") || lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ms-settings:") || lower.starts_with("mailto:") {
        return crate::util::open(target);
    }
    let args = args.trim();
    // Normalize forward-slash drive/UNC paths (e.g. `C:/Tools/app.exe`) to Windows backslashes.
    let normalized;
    let target = if (target.len() >= 3 && target.as_bytes()[0].is_ascii_alphabetic() && target.as_bytes()[1] == b':' && target.as_bytes()[2] == b'/') || target.starts_with("//") {
        normalized = target.replace('/', "\\");
        normalized.as_str()
    } else {
        target
    };
    let lower = target.to_ascii_lowercase();
    if (admin || !args.is_empty()) && lower.ends_with(".lnk") {
        let (resolved_target, resolved_args) = behind(target);
        if !resolved_target.is_empty() {
            let effective_args = if args.is_empty() { resolved_args.as_str() } else { args };
            return crate::util::run(&resolved_target, effective_args, admin);
        }
        return crate::util::run(target, args, admin);
    }
    if target.contains(":\\") || target.starts_with("\\\\") || [".exe", ".bat", ".cmd", ".com", ".msi"].iter().any(|ext| lower.ends_with(ext)) {
        return crate::util::run(target, args, admin);
    }
    launch(target, admin)
}

/// What is pinned to the Windows taskbar, in its order.
pub fn taskbar_pins() -> Vec<Shortcut> {
    let blob = reg_bytes(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband", "Favorites").unwrap_or_default();
    let mut out: Vec<Shortcut> = vec![];
    let mut at = 0;
    // Records of: one byte, a length, an item id list. 0xFF ends them.
    while at + 5 <= blob.len() && blob[at] != 0xFF {
        let n = u32::from_le_bytes(blob[at + 1..at + 5].try_into().unwrap()) as usize;
        let Some(list) = blob.get(at + 5..at + 5 + n) else { break };
        if let Some(p) = pin(list) {
            if !out.iter().any(|o| o.id == p.id) {
                out.push(p);
            }
        }
        at += 5 + n;
    }
    out
}
fn pin(list: &[u8]) -> Option<Shortcut> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    // Check the chain of lengths before letting the shell walk it.
    let mut at = 0;
    loop {
        let n = u16::from_le_bytes(list.get(at..at + 2)?.try_into().ok()?) as usize;
        if n == 0 {
            break;
        }
        if n < 2 {
            return None;
        }
        at += n;
    }
    unsafe {
        let i: IShellItem2 = SHCreateItemFromIDList(list.as_ptr() as *const ITEMIDLIST).ok()?;
        let target = prop(&i, &PKEY_Link_TargetParsingPath);
        let mut id = prop(&i, &PKEY_AppUserModel_ID);
        if id.is_empty() {
            id = target.clone();
        }
        let file = i.GetDisplayName(SIGDN_FILESYSPATH).map(take).unwrap_or_default();
        if id.is_empty() {
            id = file.clone();
        }
        let plain = prop(&i, &PKEY_Link_Arguments).is_empty();
        (!id.is_empty()).then_some(Shortcut { id, program: if plain { target } else { String::new() }, file })
    }
}

/// What this file starts, if it can have a place among the apps: a program, a shortcut to one, or the shortcut of a game.
pub fn pinnable(file: &str) -> Option<Shortcut> {
    let end = Path::new(file).extension()?.to_string_lossy().to_lowercase();
    match end.as_str() {
        "exe" => Some(Shortcut { id: file.into(), program: file.into(), file: file.into() }),
        "lnk" => unsafe {
            let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(file), None).ok()?;
            let target = prop(&i, &PKEY_Link_TargetParsingPath);
            let id = [prop(&i, &PKEY_AppUserModel_ID), target.clone(), file.to_string()].into_iter().find(|s| !s.is_empty())?;
            // A shortcut to a folder or a document is not an app.
            let known = prop(&i, &PKEY_AppUserModel_ID) == id;
            if !known && !target.to_lowercase().ends_with(".exe") {
                return None;
            }
            let plain = prop(&i, &PKEY_Link_Arguments).is_empty();
            Some(Shortcut { id, program: if plain { target } else { String::new() }, file: file.into() })
        },
        "url" => {
            let text = std::fs::read(file).ok().filter(|b| b.len() < 100_000)?;
            let id = game(&String::from_utf8_lossy(&text))?;
            Some(Shortcut { id, program: String::new(), file: file.into() })
        }
        _ => None,
    }
}
/// The game a shortcut of Steam starts.
fn game(text: &str) -> Option<String> {
    let url = text.lines().find_map(|l| l.trim().strip_prefix("URL="))?;
    let n = url.strip_prefix(STEAM)?.trim_end_matches('/');
    (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then(|| format!("{STEAM}{n}"))
}

/// Recently used documents, newest first: name and full path.
pub fn recent(max: usize) -> Vec<(String, String)> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let dir = PathBuf::from(dir).join(r"Microsoft\Windows\Recent");
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "lnk"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut out: Vec<(String, String)> = vec![];
    for (_, p) in v.into_iter().take(max * 4) {
        if let Some(t) = link_target(&p.to_string_lossy()) {
            let path = Path::new(&t);
            // Do not wake a sleeping network share just to list it.
            if !t.starts_with("\\\\") && path.is_file() && !out.iter().any(|o| o.1 == t) {
                out.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), t));
            }
        }
        if out.len() == max {
            break;
        }
    }
    out
}
fn link_target(lnk: &str) -> Option<String> {
    unsafe {
        let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(lnk), None).ok()?;
        Some(prop(&i, &PKEY_Link_TargetParsingPath)).filter(|t| !t.is_empty())
    }
}

/// Put a shortcut to a program in a folder.
pub fn write_link(at: &Path, exe: &str, args: &str, about: &str) -> Result<()> {
    write_link_with_icon(at, exe, args, about, None)
}

pub fn write_link_with_icon(at: &Path, exe: &str, args: &str, about: &str, icon: Option<&str>) -> Result<()> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetArguments(&HSTRING::from(args))?;
        l.SetDescription(&HSTRING::from(about))?;
        if let Some(ico) = icon {
            l.SetIconLocation(&HSTRING::from(ico), 0)?;
        }
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

enum Source {
    Dir(HANDLE),
    Reg(HKEY, HANDLE),
}
impl Source {
    fn dir(path: &Path, subtree: bool) -> Option<Source> {
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(path.as_os_str()), subtree, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME) }.ok()?;
        (!h.is_invalid()).then_some(Source::Dir(h))
    }
    fn reg(root: HKEY, path: &str) -> Option<Source> {
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_NOTIFY | KEY_READ, &mut key).ok().ok()?;
            let Ok(event) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(key);
                return None;
            };
            let s = Source::Reg(key, event);
            s.arm().then_some(s)
        }
    }
    fn handle(&self) -> HANDLE {
        match *self {
            Source::Dir(h) | Source::Reg(_, h) => h,
        }
    }
    fn arm(&self) -> bool {
        unsafe {
            match *self {
                Source::Dir(h) => FindNextChangeNotification(h).is_ok(),
                Source::Reg(key, event) => RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_NAME, Some(event), true).is_ok(),
            }
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            match *self {
                Source::Dir(h) => {
                    let _ = FindCloseChangeNotification(h);
                }
                Source::Reg(key, event) => {
                    // Cancel any pending notification on the key before closing its event handle.
                    let _ = RegCloseKey(key);
                    let _ = CloseHandle(event);
                }
            }
        }
    }
}

fn known_dir(id: &GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}
fn steam_dirs() -> Vec<PathBuf> {
    steam_libs().into_iter().map(|l| l.join("steamapps")).filter(|d| d.is_dir()).take(8).collect()
}

fn wait_loop(mut sources: Vec<Source>, stop: Option<HANDLE>, post: Post<()>) {
    while !sources.is_empty() {
        let mut handles: Vec<HANDLE> = sources.iter().map(Source::handle).collect();
        if let Some(s) = stop {
            handles.push(s);
        }
        let r = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if i >= sources.len() {
            break;
        }
        if !sources[i].arm() {
            sources.remove(i);
        }
        post(());
    }
}

/// Reports whenever apps are installed or removed; sleeps in between.
pub fn watch(post: Post<()>) {
    crate::util::thread("apps-watch", move || {
        let mut sources = vec![];
        for id in [&FOLDERID_StartMenu, &FOLDERID_CommonStartMenu] {
            if let Some(dir) = known_dir(id) {
                sources.extend(Source::dir(&dir, true));
            }
        }
        for dir in steam_dirs() {
            sources.extend(Source::dir(&dir, false));
        }
        const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
        for (root, path) in [(HKEY_CURRENT_USER, PACKAGES)].into_iter().chain(LISTS) {
            sources.extend(Source::reg(root, path));
        }
        wait_loop(sources, None, post);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_can_be_pinned() {
        let id = |f: &str| pinnable(f).map(|s| s.id);
        assert_eq!(id(r"C:\Tools\a.EXE").as_deref(), Some(r"C:\Tools\a.EXE"));
        assert!(id(r"C:\Tools\a.txt").is_none() && id(r"C:\Tools").is_none() && id("").is_none());
        assert_eq!(game("[InternetShortcut]\r\nIDList=\r\nURL=steam://rungameid/440\r\n").as_deref(), Some("steam://rungameid/440"));
        assert!(game("[InternetShortcut]\r\nURL=https://example.com/").is_none() && game("URL=steam://rungameid/x&y").is_none());
        let dir = std::env::temp_dir().join(format!("smoove-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let windows = std::env::var("SystemRoot").unwrap();
        let link = |name: &str, to: &str, args: &str| {
            let at = dir.join(name);
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            write_link(&at, to, args, "").unwrap();
            pinnable(&at.to_string_lossy())
        };
        let exe = format!(r"{windows}\System32\charmap.exe");
        let plain = link("plain.lnk", &exe, "").unwrap();
        assert!(plain.program.eq_ignore_ascii_case(&exe));
        assert!(link("more.lnk", &exe, "/x").unwrap().program.is_empty(), "it is more than its program");
        assert!(link("folder.lnk", &windows, "").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_sender_nobody_knows_still_has_a_name() {
        for (id, name) in [
            ("Some.Company.TheirApp_8wekyb3d8bbwe!App", "TheirApp"),
            (r"{6D809377-6AF0-444B-8957-A3773F02200E}\Their\TheirApp.exe", "TheirApp"),
            ("TheirApp", "TheirApp"),
            ("com.squirrel.TheirApp.TheirApp", "TheirApp"),
            ("Żółć.EXE", "Żółć"),
            ("...", "..."),
            ("_x", "_x"),
        ] {
            assert_eq!(super::readable(id), name, "{id}");
        }
        assert_eq!(super::sender_name("No.Such.Program.Anywhere"), "Anywhere");
    }
    #[test]
    fn a_shortcut_with_arguments_does_not_own_the_program() {
        let a = |n: &str, t: &str| App { id: n.into(), name: n.into(), target: t.into(), ..Default::default() };
        let cmd = format!("{}\\system32\\cmd.exe", std::env::var("SystemRoot").unwrap());
        let v = own_targets(vec![(a("Build prompt", &cmd), true), (a("Mail", r"C:\B\brave.exe"), true), (a("Brave", r"C:\B\brave.exe"), false), (a("Discord", r"C:\D\Update.exe"), true)]);
        assert_eq!(v.iter().map(|a| a.target.is_empty()).collect::<Vec<_>>(), [true, true, false, false]);
    }
    #[test]
    fn dir_watcher_hears_added_and_removed_shortcuts() {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        use windows::Win32::System::Threading::SetEvent;
        let dir = std::env::temp_dir().join(format!("smooth-apps-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stop = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let stop_raw = stop.0 as isize;
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let watch_dir = dir.clone();
        let handle = std::thread::spawn(move || {
            let src = Source::dir(&watch_dir, true).unwrap();
            let _ = ready_tx.send(());
            wait_loop(
                vec![src],
                Some(HANDLE(stop_raw as _)),
                std::sync::Arc::new(move |()| {
                    let _ = tx.send(());
                }),
            );
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let file = dir.join("demo.lnk");
        std::fs::write(&file, b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "adding a shortcut notifies");
        while rx.try_recv().is_ok() {}
        std::fs::remove_file(&file).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "removing a shortcut notifies");
        unsafe {
            let _ = SetEvent(stop);
        }
        handle.join().unwrap();
        unsafe {
            let _ = CloseHandle(stop);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_shortcut_keeps_its_arguments() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let windows = std::env::var("SystemRoot").unwrap();
        let at = std::env::temp_dir().join(format!("smoove-arguments-{}.lnk", std::process::id()));
        write_link(&at, &format!(r"{windows}\System32\cmd.exe"), r#"/k dir "%SystemRoot%\Fonts""#, "").unwrap();
        let (target, args) = behind(&at.to_string_lossy());
        let _ = std::fs::remove_file(&at);
        assert_eq!(target.to_lowercase(), format!(r"{windows}\System32\cmd.exe").to_lowercase());
        assert_eq!(args, format!(r#"/k dir "{windows}\Fonts""#));
    }
    #[test]
    fn parses_epic_games_manifest_for_rocket_league() {
        let json = r#"{
            "DisplayName": "Rocket League®",
            "InstallLocation": "C:\\Program Files\\Epic Games\\rocketleague",
            "LaunchExecutable": "Binaries/Win64/RocketLeague.exe",
            "CatalogNamespace": "9773aa1aa54f4f7b80e44bef04986cea",
            "CatalogItemId": "530145df28a24424923f5828cc9031a1",
            "AppName": "Sugar",
            "bIsIncompleteInstall": false
        }"#;
        let app = parse_epic_manifest(json).unwrap();
        assert_eq!(app.name, "Rocket League®");
        assert!(app.id.contains("com.epicgames.launcher://apps/"));
        assert_eq!(app.place, r"C:\Program Files\Epic Games\rocketleague");
        assert!(parse_epic_manifest(r#"{"DisplayName":"X","InstallLocation":"C:\\X","bIsIncompleteInstall":true}"#).is_none());
    }
}
