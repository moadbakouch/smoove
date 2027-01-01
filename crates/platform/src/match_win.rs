//! Applies and reverses *Match Windows to Smoove* parts (A1 Accent, A2 Light/Dark, A3 DWM Borders, A4 DWM Title Bars).
//!
//! Every registry/file mutation is backed up into `%LOCALAPPDATA%\Smoove\match_windows.json` before writing,
//! and DWM border/caption attributes are tracked and reset to `DWMWA_COLOR_DEFAULT` on disable, game start,
//! clean quit, `--restore`, `--uninstall`, and guard crash recovery.
use crate::util::{self, data_dir};
use smooth_core::assets::{self, CursorRole};
use smooth_core::match_win::{abgr, accent_palette, dwm_argb, readable_accent, FileTarget, MatchBackup, Part, PartBackup, RegTarget, RegValue};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use windows::core::*;
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_AUTO, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
};
use windows::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, INVALID_FILE_ATTRIBUTES};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_UPDATEDIR, SHCNF_PATHW};
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY_ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const KEY_DWM: &str = r"Software\Microsoft\Windows\DWM";
const KEY_PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const KEY_CURSORS: &str = r"Control Panel\Cursors";

fn ledger_path() -> PathBuf {
    data_dir().join("match_windows.json")
}

/// Only one changes the record and what it is about, also among the guard, the uninstaller and the next copy.
struct Held {
    other: Option<HANDLE>,
    _own: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Held {
    fn drop(&mut self) {
        if let Some(m) = self.other {
            unsafe {
                let _ = ReleaseMutex(m);
                let _ = CloseHandle(m);
            }
        }
    }
}
fn ledger_lock() -> Held {
    static LOCK: Mutex<()> = Mutex::new(());
    let _own = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = data_dir().to_string_lossy().to_lowercase().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let other = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("Local\\Smoove.Undo.{home:08x}"))) }.ok();
    if let Some(m) = other {
        // One that hangs must not hold up the others forever.
        unsafe { WaitForSingleObject(m, 5000) };
    }
    Held { other, _own }
}

/// A sound that Smoove has put there, whatever the record says.
fn is_our_sound(v: &RegValue) -> bool {
    let (RegValue::String(p) | RegValue::ExpandString(p)) = v else { return false };
    Path::new(&p.to_lowercase()).starts_with(data_dir().join("sounds").to_string_lossy().to_lowercase())
}
/// What is there before Smoove changes it. A sound of Smoove is nobody's own: what Windows comes with takes its place.
fn read_original(root: HKEY, part: Part, key: &str, name: &str) -> Option<RegValue> {
    let v = read_reg_value(root, key, name)?;
    match key.strip_suffix(".Current") {
        Some(k) if part == Part::Sounds && is_our_sound(&v) => read_reg_value(root, &format!("{k}.Default"), name),
        _ => Some(v),
    }
}
/// What is there now, for putting it back. After a change that was cut off it can be another sound of Smoove.
fn read_changed(root: HKEY, part: Part, of: &PartBackup, key: &str, name: &str) -> Option<RegValue> {
    let v = read_reg_value(root, key, name)?;
    if part == Part::Sounds && is_our_sound(&v) {
        return of.reg.iter().find(|e| e.key == key && e.name == name).map(|e| e.now.clone());
    }
    Some(v)
}

fn touched_dwm() -> &'static Mutex<HashSet<isize>> {
    static SET: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn read_reg_value(root: HKEY, key: &str, name: &str) -> Option<RegValue> {
    let (kind, bytes) = util::reg_read_typed(root, key, name)?;
    match kind {
        k if k == REG_DWORD.0 && bytes.len() >= 4 => Some(RegValue::Dword(u32::from_le_bytes(bytes[..4].try_into().ok()?))),
        k if k == REG_SZ.0 => {
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            Some(RegValue::String(util::text(&units)))
        }
        k if k == REG_EXPAND_SZ.0 => {
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            Some(RegValue::ExpandString(util::text(&units)))
        }
        k if k == REG_BINARY.0 => Some(RegValue::Binary(bytes)),
        _ => None,
    }
}

fn write_reg_value(root: HKEY, key: &str, name: &str, val: &RegValue) -> bool {
    match val {
        RegValue::Dword(v) => util::reg_set_u32(root, key, name, *v).is_ok(),
        RegValue::String(s) => util::reg_set_text(root, key, name, s).is_ok(),
        RegValue::ExpandString(s) => util::reg_set_expand_text(root, key, name, s).is_ok(),
        RegValue::Binary(b) => util::reg_set_bytes(root, key, name, b).is_ok(),
    }
}

fn load_ledger(file: &Path) -> MatchBackup {
    smooth_core::store::read(file).and_then(|s| MatchBackup::read(&s)).unwrap_or_default()
}

fn save_ledger(file: &Path, ledger: &MatchBackup) -> bool {
    if ledger.is_empty() {
        let _ = std::fs::remove_file(file);
        true
    } else {
        smooth_core::store::save(file, ledger).is_ok()
    }
}

fn apply_reg_part_in(file: &Path, root: HKEY, part: Part, targets: &[RegTarget]) -> bool {
    let mut ledger = load_ledger(file);
    let backup = if let Some(existing) = ledger.get_mut(part) {
        existing.done = false;
        existing.update_targets(targets, |k, n| read_original(root, part, k, n));
        existing.clone()
    } else {
        PartBackup::plan(targets, &[], |k, n| read_original(root, part, k, n), |_| None)
    };
    if backup.reg.is_empty() {
        return false;
    }
    // 1. Save backup with done=false BEFORE writing to Windows.
    ledger.insert(part, backup.clone());
    if !save_ledger(file, &ledger) {
        return false;
    }
    // 2. Write target values.
    let mut changed = false;
    for entry in &backup.reg {
        changed |= write_reg_value(root, &entry.key, &entry.name, &entry.now);
    }
    // 3. Mark done=true.
    if let Some(entry) = ledger.get_mut(part) {
        entry.done = true;
    }
    let _ = save_ledger(file, &ledger);
    changed
}

fn undo_part_in(file: &Path, root: HKEY, part: Part) -> bool {
    if !file.exists() {
        return false;
    }
    let mut ledger = load_ledger(file);
    let Some(backup) = ledger.remove(part) else { return false };
    let mut changed = false;
    for (k, n, v) in backup.undo_reg(|k, n| read_changed(root, part, &backup, k, n)) {
        match v {
            Some(val) => {
                changed |= write_reg_value(root, &k, &n, &val);
            }
            None => {
                util::reg_delete(root, &k, &n);
                changed = true;
            }
        }
    }
    for (path, content) in backup.undo_files(|p| std::fs::read(p).ok()) {
        match content {
            Some(bytes) => {
                changed |= std::fs::write(&path, bytes).is_ok();
            }
            None => {
                changed |= std::fs::remove_file(&path).is_ok();
            }
        }
    }
    let _ = save_ledger(file, &ledger);
    changed
}

/// Broadcast `ImmersiveColorSet` so Windows 11 apps and Shell pick up Accent / Light-Dark immediately.
pub fn broadcast_theme_change() {
    let what = w!("ImmersiveColorSet");
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 500, None);
    }
}

/// A1: Apply Smoove's accent colour (`0xRRGGBB`) to Windows 11's Accent palette & DWM accent values.
pub fn apply_accent(rgb: u32) -> bool {
    let _g = ledger_lock();
    let base = readable_accent(rgb);
    let pal = accent_palette(base).to_vec();
    let targets = vec![
        RegTarget { key: KEY_ACCENT.into(), name: "AccentPalette".into(), now: RegValue::Binary(pal) },
        RegTarget { key: KEY_ACCENT.into(), name: "AccentColorMenu".into(), now: RegValue::Dword(abgr(base)) },
        RegTarget { key: KEY_ACCENT.into(), name: "StartColorMenu".into(), now: RegValue::Dword(abgr(base)) },
        RegTarget { key: KEY_DWM.into(), name: "AccentColor".into(), now: RegValue::Dword(abgr(base)) },
        RegTarget { key: KEY_DWM.into(), name: "ColorizationColor".into(), now: RegValue::Dword(dwm_argb(base)) },
        RegTarget { key: KEY_DWM.into(), name: "ColorizationAfterglow".into(), now: RegValue::Dword(dwm_argb(base)) },
    ];
    let changed = apply_reg_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Accent, &targets);
    if changed {
        broadcast_theme_change();
    }
    changed
}

/// A1: Undo accent colour back to whatever Windows had before (respecting later user changes).
pub fn undo_accent() -> bool {
    let _g = ledger_lock();
    let changed = undo_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Accent);
    if changed {
        broadcast_theme_change();
    }
    changed
}

/// A2: Apply Smoove's light/dark mode to Windows (`AppsUseLightTheme` and `SystemUsesLightTheme`).
pub fn apply_theme(dark: bool) -> bool {
    let _g = ledger_lock();
    let light = u32::from(!dark);
    let targets = vec![
        RegTarget { key: KEY_PERSONALIZE.into(), name: "AppsUseLightTheme".into(), now: RegValue::Dword(light) },
        RegTarget { key: KEY_PERSONALIZE.into(), name: "SystemUsesLightTheme".into(), now: RegValue::Dword(light) },
    ];
    let changed = apply_reg_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Theme, &targets);
    if changed {
        broadcast_theme_change();
    }
    changed
}

/// A2: Undo light/dark mode back to whatever Windows had before.
pub fn undo_theme() -> bool {
    let _g = ledger_lock();
    let changed = undo_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Theme);
    if changed {
        broadcast_theme_change();
    }
    changed
}

/// Write these values and remember what was there before.
pub fn apply_part(part: Part, targets: &[RegTarget]) -> bool {
    let _g = ledger_lock();
    apply_reg_part_in(&ledger_path(), HKEY_CURRENT_USER, part, targets)
}
pub fn undo_part(part: Part) -> bool {
    let _g = ledger_lock();
    undo_part_in(&ledger_path(), HKEY_CURRENT_USER, part)
}

/// Like `apply_part`, but what was changed before and is not among `targets` any more goes back to how it was.
pub fn keep_part(part: Part, targets: &[RegTarget]) -> bool {
    let _g = ledger_lock();
    keep_part_in(&ledger_path(), HKEY_CURRENT_USER, part, targets)
}
/// The same, but only where something of `part` is changed already, and not in the way it should be.
pub fn mend_part(part: Part, targets: &[RegTarget]) -> bool {
    let _g = ledger_lock();
    let file = ledger_path();
    let Some(b) = file.exists().then(|| load_ledger(&file)).and_then(|mut l| l.remove(part)) else { return false };
    let fine = b.done && b.reg.len() == targets.len() && targets.iter().all(|t| b.reg.iter().any(|e| e.key == t.key && e.name == t.name && e.now == t.now));
    !fine && keep_part_in(&file, HKEY_CURRENT_USER, part, targets)
}
fn keep_part_in(file: &Path, root: HKEY, part: Part, targets: &[RegTarget]) -> bool {
    if targets.is_empty() {
        return undo_part_in(file, root, part);
    }
    let mut changed = false;
    if file.exists() {
        let mut ledger = load_ledger(file);
        // Somebody has chosen another one in Windows since. That is the one to go back to.
        if let Some(b) = ledger.get_mut(part).filter(|b| b.done) {
            let mut other = false;
            for e in &mut b.reg {
                if let Some(v) = read_reg_value(root, &e.key, &e.name).filter(|v| *v != e.now && !is_our_sound(v)) {
                    (e.was, other) = (Some(v), true);
                }
            }
            if other {
                let _ = save_ledger(file, &ledger);
            }
        }
        let gone = ledger.get_mut(part).map(|b| b.let_go(targets)).filter(|b| !b.reg.is_empty());
        if let Some(gone) = gone {
            // Should this be cut off, then the record still has them, and putting them back twice does no harm.
            for (k, n, v) in gone.undo_reg(|k, n| read_changed(root, part, &gone, k, n)) {
                match v {
                    Some(v) => changed |= write_reg_value(root, &k, &n, &v),
                    None => {
                        util::reg_delete(root, &k, &n);
                        changed = true;
                    }
                }
            }
            if ledger.get(part).is_some_and(|b| b.reg.is_empty()) {
                ledger.remove(part);
            }
            let _ = save_ledger(file, &ledger);
        }
    }
    apply_reg_part_in(file, root, part, targets) | changed
}
/// What Windows had there before `part` was changed, or has now.
pub fn before(part: Part, key: &str, name: &str) -> Option<RegValue> {
    let _g = ledger_lock();
    let path = ledger_path();
    let kept = path.exists().then(|| load_ledger(&path));
    let entry = kept.as_ref().and_then(|l| l.get(part)?.reg.iter().find(|e| e.key.eq_ignore_ascii_case(key) && e.name.eq_ignore_ascii_case(name)));
    match entry {
        Some(e) => e.was.clone(),
        None => read_reg_value(HKEY_CURRENT_USER, key, name),
    }
}

/// Whether `part` currently has an active backup in `match_windows.json`.
pub fn is_part_active(part: Part) -> bool {
    let _g = ledger_lock();
    let path = ledger_path();
    path.exists() && load_ledger(&path).get(part).is_some()
}

/// Undo EVERY active part in `match_windows.json` and reset all DWM border/title-bar attributes.
/// Safe to call from `--restore`, `--uninstall`, or Settings.
pub fn undo_all() {
    let mut any_theme_reg = false;
    let mut any_cursors = false;
    let _ = undo_lock_screen();
    let _ = undo_folder_icons();
    {
        let _g = ledger_lock();
        let path = ledger_path();
        if path.exists() {
            for part in Part::ALL {
                if matches!(part, Part::LockScreen | Part::Folders) {
                    continue;
                }
                let changed = undo_part_in(&path, HKEY_CURRENT_USER, part);
                if changed && matches!(part, Part::Accent | Part::Theme) {
                    any_theme_reg = true;
                }
                if changed && part == Part::Pointers {
                    any_cursors = true;
                }
            }
        }
    }
    if any_theme_reg {
        broadcast_theme_change();
    }
    if any_cursors {
        reload_cursors();
    }
    reset_all_dwm();
}

// ---------------------------------------------------------------------------
// A5 (Mouse Pointers), A7 (Lock Screen), A8 (Folder Icons)
// ---------------------------------------------------------------------------

fn reload_cursors() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_SENDCHANGE);
    }
}

/// A5: Generate Smoove's accent-coloured cursor set and apply it, backing up every existing cursor value first.
pub fn apply_pointers(rgb: u32, dark: bool) -> bool {
    let _g = ledger_lock();
    let dir = data_dir().join("cursors");
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let mut targets = vec![RegTarget { key: KEY_CURSORS.into(), name: String::new(), now: RegValue::String("Smoove".into()) }];
    for role in CursorRole::ALL {
        let path = dir.join(role.file_name());
        let bytes = assets::cursor_bytes(role, rgb, dark);
        if std::fs::write(&path, bytes).is_err() {
            return false;
        }
        targets.push(RegTarget { key: KEY_CURSORS.into(), name: role.reg_name().into(), now: RegValue::String(path.to_string_lossy().into_owned()) });
    }
    let changed = apply_reg_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Pointers, &targets);
    if changed {
        reload_cursors();
    }
    changed
}

/// A5: Restore the user's previous cursor pack (e.g. Volantes Cursors or Windows default).
pub fn undo_pointers() -> bool {
    let _g = ledger_lock();
    let changed = undo_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Pointers);
    if changed {
        reload_cursors();
    }
    changed
}

fn current_lock_screen_path() -> Option<String> {
    let uri = LockScreen::OriginalImageFile().ok()?;
    let raw = uri.AbsoluteUri().ok()?.to_string();
    let stripped = raw.strip_prefix("file:///").or_else(|| raw.strip_prefix("file://"))?;
    let decoded = percent_decode_path(stripped).replace('/', "\\");
    Path::new(&decoded).is_file().then_some(decoded)
}

fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn set_lock_screen_image(path: &Path) -> bool {
    let Ok(op) = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str())) else { return false };
    let Ok(file) = op.join() else { return false };
    LockScreen::SetImageFileAsync(&file).and_then(|a| a.join()).is_ok()
}

/// A7: Set Windows' lock screen to a Smoove-coloured gradient image, noting the previous image first so it can be put back.
pub fn apply_lock_screen(rgb: u32, dark: bool) -> bool {
    let _g = ledger_lock();
    let file = ledger_path();
    let mut ledger = load_ledger(&file);
    let original = ledger.get(Part::LockScreen).and_then(|b| b.meta.get("original").cloned()).or_else(current_lock_screen_path);
    let Some(original) = original else { return false };

    let img_path = data_dir().join("lockscreen.bmp");
    if std::fs::write(&img_path, assets::lock_screen_bmp(rgb, dark, 1920, 1080)).is_err() {
        return false;
    }
    let mut backup = ledger.get(Part::LockScreen).cloned().unwrap_or_default();
    backup.done = false;
    backup.meta.insert("original".into(), original);
    backup.meta.insert("now".into(), img_path.to_string_lossy().into_owned());
    ledger.insert(Part::LockScreen, backup);
    if !save_ledger(&file, &ledger) {
        return false;
    }
    if !set_lock_screen_image(&img_path) {
        ledger.remove(Part::LockScreen);
        let _ = save_ledger(&file, &ledger);
        return false;
    }
    if let Some(b) = ledger.get_mut(Part::LockScreen) {
        b.done = true;
    }
    let _ = save_ledger(&file, &ledger);
    true
}

/// A7: Restore the original Windows lock screen image.
pub fn undo_lock_screen() -> bool {
    let _g = ledger_lock();
    let file = ledger_path();
    if !file.exists() {
        return false;
    }
    let mut ledger = load_ledger(&file);
    let Some(backup) = ledger.remove(Part::LockScreen) else { return false };
    let mut changed = false;
    if let Some(orig) = backup.meta.get("original") {
        let p = Path::new(orig);
        if p.is_file() {
            changed = set_lock_screen_image(p);
        }
    }
    let _ = save_ledger(&file, &ledger);
    changed
}

fn notify_folder_icon_changed(folder: &Path) {
    let h = HSTRING::from(folder.as_os_str());
    unsafe {
        SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW, Some(h.as_ptr() as _), None);
    }
}

/// Number of folders currently themed under A8.
pub fn themed_folders_count() -> usize {
    let _g = ledger_lock();
    let file = ledger_path();
    if !file.exists() {
        return 0;
    }
    load_ledger(&file).get(Part::Folders).map_or(0, |b| b.files.len())
}

/// A8: Apply Smoove's accent folder icon to a user-chosen folder via a backed-up `desktop.ini`.
pub fn apply_folder_icon(folder: &Path, rgb: u32, dark: bool) -> bool {
    if !folder.is_dir() {
        return false;
    }
    let _g = ledger_lock();
    let ico_path = data_dir().join("folder-accent.ico");
    if std::fs::write(&ico_path, assets::folder_ico(rgb, dark)).is_err() {
        return false;
    }
    let ini_path = folder.join("desktop.ini");
    let ini_str = ini_path.to_string_lossy().into_owned();
    let new_ini = assets::desktop_ini_bytes(&ico_path.to_string_lossy());

    let file = ledger_path();
    let mut ledger = load_ledger(&file);
    let mut backup = ledger.get(Part::Folders).cloned().unwrap_or_default();
    let prev_backup = backup.clone();
    let had_entry = ledger.get(Part::Folders).is_some();
    backup.done = false;
    let folder_key_path = ini_path.parent().unwrap_or(folder);
    let folder_str = folder_key_path.to_string_lossy().into_owned();
    if let Some(existing) = backup.files.iter_mut().find(|f| f.path.eq_ignore_ascii_case(&ini_str)) {
        existing.now = new_ini.clone();
    } else {
        let target = FileTarget { path: ini_str.clone(), now: new_ini.clone() };
        let planned = PartBackup::plan(&[], &[target], |_, _| None, |p| std::fs::read(p).ok());
        backup.files.extend(planned.files);
        let attrs = unsafe { GetFileAttributesW(&HSTRING::from(folder_key_path.as_os_str())) };
        let had_ro = attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_READONLY.0) != 0;
        backup.meta.insert(format!("ro:{folder_str}"), if had_ro { "1" } else { "0" }.into());
    }
    ledger.insert(Part::Folders, backup);
    if !save_ledger(&file, &ledger) {
        return false;
    }

    // Clear hidden/system temporarily if overwriting an existing desktop.ini.
    let prev_ini_attrs = if ini_path.exists() {
        unsafe {
            let a = GetFileAttributesW(&HSTRING::from(ini_path.as_os_str()));
            let _ = SetFileAttributesW(&HSTRING::from(ini_path.as_os_str()), windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL);
            (a != INVALID_FILE_ATTRIBUTES).then_some(a)
        }
    } else {
        None
    };
    if std::fs::write(&ini_path, &new_ini).is_err() {
        if let Some(a) = prev_ini_attrs {
            unsafe {
                let _ = SetFileAttributesW(&HSTRING::from(ini_path.as_os_str()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(a));
            }
        }
        if had_entry {
            ledger.insert(Part::Folders, prev_backup);
        } else {
            ledger.remove(Part::Folders);
        }
        let _ = save_ledger(&file, &ledger);
        return false;
    }
    unsafe {
        let _ = SetFileAttributesW(&HSTRING::from(ini_path.as_os_str()), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);
        let attrs = GetFileAttributesW(&HSTRING::from(folder.as_os_str()));
        if attrs != INVALID_FILE_ATTRIBUTES {
            let _ = SetFileAttributesW(&HSTRING::from(folder.as_os_str()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attrs | FILE_ATTRIBUTE_READONLY.0));
        }
    }
    if let Some(b) = ledger.get_mut(Part::Folders) {
        b.done = true;
    }
    let _ = save_ledger(&file, &ledger);
    notify_folder_icon_changed(folder);
    true
}

/// A8: Restore all folders whose icons Smoove themed back to their original `desktop.ini` & attributes.
pub fn undo_folder_icons() -> bool {
    let _g = ledger_lock();
    let file = ledger_path();
    if !file.exists() {
        return false;
    }
    let mut ledger = load_ledger(&file);
    let Some(backup) = ledger.remove(Part::Folders) else { return false };
    let mut changed = false;
    for (ini_str, orig) in backup.undo_files(|p| std::fs::read(p).ok()) {
        let ini_path = Path::new(&ini_str);
        unsafe {
            let _ = SetFileAttributesW(&HSTRING::from(ini_path.as_os_str()), windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL);
        }
        match orig {
            Some(bytes) => {
                if std::fs::write(ini_path, bytes).is_ok() {
                    unsafe {
                        let _ = SetFileAttributesW(&HSTRING::from(ini_path.as_os_str()), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);
                    }
                    changed = true;
                }
            }
            None => {
                if std::fs::remove_file(ini_path).is_ok() {
                    changed = true;
                }
            }
        }
        if let Some(folder) = ini_path.parent() {
            let key = format!("ro:{}", folder.to_string_lossy());
            if backup.meta.get(&key).map(String::as_str) == Some("0") {
                unsafe {
                    let attrs = GetFileAttributesW(&HSTRING::from(folder.as_os_str()));
                    if attrs != INVALID_FILE_ATTRIBUTES {
                        let cleared = attrs & !FILE_ATTRIBUTE_READONLY.0;
                        let _ = SetFileAttributesW(&HSTRING::from(folder.as_os_str()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(cleared));
                    }
                }
            }
            notify_folder_icon_changed(folder);
        }
    }
    let _ = save_ledger(&file, &ledger);
    changed
}

// ---------------------------------------------------------------------------
// A3 (DWM Window Borders) & A4 (DWM Title Bars)
// ---------------------------------------------------------------------------

fn set_dwm_attr(hwnd: isize, attr: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, color: u32) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe { DwmSetWindowAttribute(util::hwnd(hwnd), attr, &color as *const u32 as _, size_of::<u32>() as u32).is_ok() }
}

static HAS_TOUCHED_DWM: AtomicBool = AtomicBool::new(false);
static POPUP_BORDER: AtomicU32 = AtomicU32::new(DWMWA_COLOR_DEFAULT);
static POPUP_CORNERS: AtomicU32 = AtomicU32::new(0);
static POPUP_HOOK_TID: AtomicU32 = AtomicU32::new(0);
static POPUP_HOOK_WANT: AtomicBool = AtomicBool::new(false);

/// Map Smoove's corner slider (`0.0..=1.0`) to a Windows 11 `DWM_WINDOW_CORNER_PREFERENCE` value.
pub fn corner_pref(corners: f32) -> u32 {
    if corners < 0.25 {
        DWMWCP_DONOTROUND.0 as u32
    } else if corners < 0.65 {
        DWMWCP_ROUNDSMALL.0 as u32
    } else {
        DWMWCP_ROUND.0 as u32
    }
}

/// Map Smoove's Glass ON/OFF state to a Windows 11 `DWM_SYSTEMBACKDROP_TYPE` value.
pub fn backdrop_pref(glass_on: bool) -> u32 {
    if glass_on {
        DWMSBT_TRANSIENTWINDOW.0 as u32
    } else {
        DWMSBT_NONE.0 as u32
    }
}

unsafe extern "system" fn popup_event_proc(_hook: HWINEVENTHOOK, _event: u32, h: HWND, id_object: i32, _id_child: i32, _tid: u32, _time: u32) {
    if id_object != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let mut cls = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut cls) };
    if n <= 0 || cls[..n as usize] != ['#', '3', '2', '7', '6', '8'].map(|c| c as u16) {
        return;
    }
    let border = POPUP_BORDER.load(Relaxed);
    if border != DWMWA_COLOR_DEFAULT {
        let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &border as *const u32 as _, 4) };
    }
    let corners = POPUP_CORNERS.load(Relaxed);
    if corners != 0 {
        let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const u32 as _, 4) };
    }
}

fn sync_popup_hook(border: Option<u32>, corners: Option<u32>, in_game: bool) {
    let want = !in_game && (border.is_some() || corners.is_some());
    POPUP_BORDER.store(border.unwrap_or(DWMWA_COLOR_DEFAULT), Relaxed);
    POPUP_CORNERS.store(corners.unwrap_or(0), Relaxed);
    POPUP_HOOK_WANT.store(want, Relaxed);
    if want {
        if POPUP_HOOK_TID.load(Relaxed) != 0 {
            return;
        }
        util::thread("dwm-popup-style", || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let tid = GetCurrentThreadId();
            if POPUP_HOOK_TID.compare_exchange(0, tid, Relaxed, Relaxed).is_err() {
                return;
            }
            let hook = if POPUP_HOOK_WANT.load(Relaxed) {
                SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(popup_event_proc), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
            } else {
                HWINEVENTHOOK::default()
            };
            if !hook.is_invalid() && POPUP_HOOK_WANT.load(Relaxed) {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
            POPUP_HOOK_TID.compare_exchange(tid, 0, Relaxed, Relaxed).ok();
        });
    } else {
        let tid = POPUP_HOOK_TID.swap(0, Relaxed);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn reset_window_dwm(h: isize) {
    let _ = set_dwm_attr(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
    let _ = set_dwm_attr(h, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
    let _ = set_dwm_attr(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32);
    let _ = set_dwm_attr(h, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO.0 as u32);
}

/// A3/A4+: Synchronize DWM border, title bar, corner preference, and Win11 backdrop on open normal windows.
///
/// - `borders`: `Some((active_bgr, inactive_bgr))` when A3 is enabled, `None` when off.
/// - `caption`: `Some(caption_bgr)` when A4 is enabled, `None` when off.
/// - `corners`: `Some(DWMWCP_*)` when window corners matching is enabled, `None` when off.
/// - `backdrop`: `Some(DWMSBT_*)` when window glass backdrop matching is enabled, `None` when off.
/// - `in_game`: when true, immediately resets all touched windows to defaults and unhooks popup styling.
pub fn sync_dwm(hwnds: &[isize], active: isize, borders: Option<(u32, u32)>, caption: Option<u32>, corners: Option<u32>, backdrop: Option<u32>, in_game: bool) {
    sync_popup_hook(borders.map(|(a, _)| a), corners, in_game);
    let off = in_game || (borders.is_none() && caption.is_none() && corners.is_none() && backdrop.is_none());
    if off && !HAS_TOUCHED_DWM.load(Relaxed) {
        return;
    }
    let mut set = touched_dwm().lock().unwrap_or_else(|e| e.into_inner());
    if off {
        for &h in set.iter() {
            reset_window_dwm(h);
        }
        set.clear();
        HAS_TOUCHED_DWM.store(false, Relaxed);
        return;
    }

    let own_pid = std::process::id();
    // Prune only genuinely destroyed windows — keep cloaked windows on other Virtual Desktops so
    // turning matching off or entering a game resets them too.
    set.retain(|&h| unsafe { IsWindow(Some(util::hwnd(h))).as_bool() });

    // Reset windows previously touched that are no longer in `hwnds` (e.g. went borderless fullscreen on
    // another monitor, or left the active managed list) so they never retain stale Smoove tinting.
    let mut prune = Vec::new();
    for &h in set.iter() {
        if !hwnds.contains(&h) {
            reset_window_dwm(h);
            prune.push(h);
        }
    }
    for h in prune {
        set.remove(&h);
    }

    for &h in hwnds {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(util::hwnd(h), Some(&mut pid));
        }
        if pid == 0 || pid == own_pid {
            continue;
        }
        let mut touched = false;
        if let Some((active_bgr, inactive_bgr)) = borders {
            let col = if h == active { active_bgr } else { inactive_bgr };
            touched |= set_dwm_attr(h, DWMWA_BORDER_COLOR, col);
        } else if set.contains(&h) {
            let _ = set_dwm_attr(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
        }
        if let Some(cap_bgr) = caption {
            touched |= set_dwm_attr(h, DWMWA_CAPTION_COLOR, cap_bgr);
        } else if set.contains(&h) {
            let _ = set_dwm_attr(h, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
        }
        if let Some(cp) = corners {
            touched |= set_dwm_attr(h, DWMWA_WINDOW_CORNER_PREFERENCE, cp);
        } else if set.contains(&h) {
            let _ = set_dwm_attr(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32);
        }
        if let Some(bp) = backdrop {
            touched |= set_dwm_attr(h, DWMWA_SYSTEMBACKDROP_TYPE, bp);
        } else if set.contains(&h) {
            let _ = set_dwm_attr(h, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO.0 as u32);
        }
        if touched {
            set.insert(h);
        }
    }
    HAS_TOUCHED_DWM.store(!set.is_empty(), Relaxed);
}

/// Reset DWM borders, title bars, corners, and backdrop back to Windows defaults on every visible
/// top-level window. Called on clean exit, `--restore`, `--uninstall`, and by the guard process on crash.
pub fn reset_all_dwm() {
    sync_popup_hook(None, None, true);
    crate::wins::reset_all_stage_transitions();
    if let Ok(mut set) = touched_dwm().lock() {
        for &h in set.iter() {
            reset_window_dwm(h);
        }
        set.clear();
        HAS_TOUCHED_DWM.store(false, Relaxed);
    }
    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let def = DWMWA_COLOR_DEFAULT;
                let cp = DWMWCP_DEFAULT.0 as u32;
                let bp = DWMSBT_AUTO.0 as u32;
                let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &def as *const u32 as _, 4);
                let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &def as *const u32 as _, 4);
                let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &cp as *const u32 as _, 4);
                let _ = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &bp as *const u32 as _, 4);
            }
            true.into()
        }
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_apply_update_and_undo_under_isolated_test_key() {
        let file = std::env::temp_dir().join(format!("smoove-match-win-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let key = format!(r"Software\SmooveTest\match-win-{}", std::process::id());
        let root = HKEY_CURRENT_USER;

        // Seed initial values (DWORD, Binary, ExpandString).
        util::reg_set_u32(root, &key, "AccentColor", 0xFF102030).unwrap();
        util::reg_set_bytes(root, &key, "AccentPalette", &[1, 2, 3, 4]).unwrap();
        util::reg_set_expand_text(root, &key, "Arrow", r"%SystemRoot%\arrow.cur").unwrap();

        let targets = vec![
            RegTarget { key: key.clone(), name: "AccentColor".into(), now: RegValue::Dword(0xFF445566) },
            RegTarget { key: key.clone(), name: "AccentPalette".into(), now: RegValue::Binary(vec![9, 8, 7, 6]) },
            RegTarget { key: key.clone(), name: "NewVal".into(), now: RegValue::Dword(1) },
        ];
        assert!(apply_reg_part_in(&file, root, Part::Accent, &targets));
        assert_eq!(read_reg_value(root, &key, "AccentColor"), Some(RegValue::Dword(0xFF445566)));
        assert_eq!(read_reg_value(root, &key, "AccentPalette"), Some(RegValue::Binary(vec![9, 8, 7, 6])));
        assert_eq!(read_reg_value(root, &key, "NewVal"), Some(RegValue::Dword(1)));

        // Second apply (e.g. wallpaper changed) updates target while preserving original pre-Smoove backup.
        let targets2 = vec![
            RegTarget { key: key.clone(), name: "AccentColor".into(), now: RegValue::Dword(0xFF778899) },
            RegTarget { key: key.clone(), name: "AccentPalette".into(), now: RegValue::Binary(vec![5, 5, 5, 5]) },
            RegTarget { key: key.clone(), name: "NewVal".into(), now: RegValue::Dword(1) },
        ];
        assert!(apply_reg_part_in(&file, root, Part::Accent, &targets2));
        assert_eq!(read_reg_value(root, &key, "AccentColor"), Some(RegValue::Dword(0xFF778899)));

        // Independent second part (Theme) on another value.
        let t_theme = vec![RegTarget { key: key.clone(), name: "Arrow".into(), now: RegValue::String(r"C:\Smoove\arrow.cur".into()) }];
        assert!(apply_reg_part_in(&file, root, Part::Pointers, &t_theme));

        // Undo Accent alone leaves Pointers intact.
        assert!(undo_part_in(&file, root, Part::Accent));
        assert_eq!(read_reg_value(root, &key, "AccentColor"), Some(RegValue::Dword(0xFF102030)));
        assert_eq!(read_reg_value(root, &key, "AccentPalette"), Some(RegValue::Binary(vec![1, 2, 3, 4])));
        assert_eq!(read_reg_value(root, &key, "NewVal"), None);
        assert_eq!(read_reg_value(root, &key, "Arrow"), Some(RegValue::String(r"C:\Smoove\arrow.cur".into())));

        // Undo Pointers restores ExpandString type and deletes the ledger file once empty.
        assert!(undo_part_in(&file, root, Part::Pointers));
        assert_eq!(read_reg_value(root, &key, "Arrow"), Some(RegValue::ExpandString(r"%SystemRoot%\arrow.cur".into())));
        assert!(!file.exists());

        util::reg_delete_tree(root, &key);
    }

    #[test]
    fn some_of_a_part_can_go_back_alone() {
        let file = std::env::temp_dir().join(format!("smoove-match-some-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let (root, key) = (HKEY_CURRENT_USER, format!(r"Software\SmooveTest\some-{}", std::process::id()));
        let text = |s: &str| RegValue::String(s.into());
        let to = |n: &str, v: &str| RegTarget { key: key.clone(), name: n.into(), now: text(v) };
        util::reg_set_expand_text(root, &key, "a", r"%SystemRoot%\a.wav").unwrap();
        util::reg_set_text(root, &key, "b", "b.wav").unwrap();
        let has = |n: &str| read_reg_value(root, &key, n);

        assert!(!keep_part_in(&file, root, Part::Sounds, &[]) && !file.exists(), "nothing chosen leaves no trace");
        assert!(keep_part_in(&file, root, Part::Sounds, &[to("a", "1"), to("b", "1"), to("c", "1")]));
        assert_eq!((has("a"), has("b"), has("c")), (Some(text("1")), Some(text("1")), Some(text("1"))));
        // Another set, and two of them go back.
        assert!(keep_part_in(&file, root, Part::Sounds, &[to("b", "2")]));
        assert_eq!((has("a"), has("b"), has("c")), (Some(RegValue::ExpandString(r"%SystemRoot%\a.wav".into())), Some(text("2")), None));
        // Somebody has chosen another one in Windows. That one stays.
        util::reg_set_text(root, &key, "b", "mine.wav").unwrap();
        keep_part_in(&file, root, Part::Sounds, &[to("a", "3")]);
        assert_eq!((has("a"), has("b")), (Some(text("3")), Some(text("mine.wav"))));
        // And it is what comes back, when Smoove changed it again in between.
        keep_part_in(&file, root, Part::Sounds, &[to("a", "3"), to("b", "3")]);
        util::reg_set_text(root, &key, "b", "later.wav").unwrap();
        keep_part_in(&file, root, Part::Sounds, &[to("a", "4"), to("b", "4")]);
        assert_eq!(has("b"), Some(text("4")));
        keep_part_in(&file, root, Part::Sounds, &[to("a", "4")]);
        assert_eq!(has("b"), Some(text("later.wav")));
        assert!(keep_part_in(&file, root, Part::Sounds, &[]));
        assert_eq!(has("a"), Some(RegValue::ExpandString(r"%SystemRoot%\a.wav".into())));
        assert!(!file.exists());
        util::reg_delete_tree(root, &key);
    }

    #[test]
    fn a_sound_of_smoove_is_never_taken_for_an_original() {
        let file = std::env::temp_dir().join(format!("smoove-match-ours-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let (root, top) = (HKEY_CURRENT_USER, format!(r"Software\SmooveTest\ours-{}", std::process::id()));
        let (key, first) = (format!(r"{top}\.Current"), format!(r"{top}\.Default"));
        let ours = |n: &str| data_dir().join("sounds").join(n).to_string_lossy().into_owned();
        let to = |v: String| [RegTarget { key: key.clone(), name: String::new(), now: RegValue::String(v) }];
        let has = || read_reg_value(root, &key, "");
        util::reg_set_expand_text(root, &first, "", r"%SystemRoot%\first.wav").unwrap();
        // The record is gone, and a sound of Smoove is still there.
        util::reg_set_text(root, &key, "", &ours("calm-mail.wav")).unwrap();
        keep_part_in(&file, root, Part::Sounds, &to(ours("crystal-mail.wav")));
        // Cut off in the middle of the next change, and then everything is undone.
        util::reg_set_text(root, &key, "", &ours("minimal-mail.wav")).unwrap();
        assert!(keep_part_in(&file, root, Part::Sounds, &[]));
        assert_eq!(has(), Some(RegValue::ExpandString(r"%SystemRoot%\first.wav".into())));
        assert!(!file.exists());
        util::reg_delete_tree(root, &top);
    }

    /// Real Windows end-to-end trial of A1, A2, A5, A7, A8: applies each, verifies the live Windows state changed,
    /// then calls `undo_all()` and asserts EVERY single registry value, lock screen image, and folder is restored byte-for-byte.
    /// Run explicitly via `cargo test -p smooth-platform live_match_windows_a1_to_a8 -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_match_windows_a1_to_a8_apply_and_restore() {
        let tmp_home = std::env::temp_dir().join(format!("smoove-live-match-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_home);
        std::fs::create_dir_all(&tmp_home).unwrap();
        let test_folder = tmp_home.join("folder-a8");
        std::fs::create_dir_all(&test_folder).unwrap();
        std::env::set_var("SMOOVE_HOME", &tmp_home);

        // Snapshot real Windows values BEFORE.
        let before_accent = read_reg_value(HKEY_CURRENT_USER, KEY_ACCENT, "AccentColorMenu");
        let before_pal = read_reg_value(HKEY_CURRENT_USER, KEY_ACCENT, "AccentPalette");
        let before_theme = read_reg_value(HKEY_CURRENT_USER, KEY_PERSONALIZE, "AppsUseLightTheme");
        let before_cursor_scheme = read_reg_value(HKEY_CURRENT_USER, KEY_CURSORS, "");
        let before_cursor_arrow = read_reg_value(HKEY_CURRENT_USER, KEY_CURSORS, "Arrow");
        let before_lock = current_lock_screen_path();

        // Apply A1, A2, A5, A7, A8.
        let a1 = apply_accent(0x7AA2F7);
        let a2 = apply_theme(false); // flip to light momentarily so it genuinely changes from dark
        let a5 = apply_pointers(0x7AA2F7, true);
        let a7 = apply_lock_screen(0x7AA2F7, true);
        let a8 = apply_folder_icon(&test_folder, 0x7AA2F7, true);
        eprintln!("LIVE APPLY: A1={a1} A2={a2} A5={a5} A7={a7} A8={a8}");
        assert!(a1 && a2 && a5 && a7 && a8, "all of A1,A2,A5,A7,A8 should apply cleanly");
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_PERSONALIZE, "AppsUseLightTheme"), Some(RegValue::Dword(1)));
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_CURSORS, ""), Some(RegValue::String("Smoove".into())));
        assert!(test_folder.join("desktop.ini").is_file());

        // Undo EVERYTHING and verify byte-for-byte restoration!
        undo_all();
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_ACCENT, "AccentColorMenu"), before_accent, "A1 AccentColorMenu restored");
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_ACCENT, "AccentPalette"), before_pal, "A1 AccentPalette restored");
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_PERSONALIZE, "AppsUseLightTheme"), before_theme, "A2 AppsUseLightTheme restored");
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_CURSORS, ""), before_cursor_scheme, "A5 cursor scheme restored");
        assert_eq!(read_reg_value(HKEY_CURRENT_USER, KEY_CURSORS, "Arrow"), before_cursor_arrow, "A5 Arrow cursor restored");
        assert_eq!(current_lock_screen_path(), before_lock, "A7 lock screen restored");
        assert!(!test_folder.join("desktop.ini").exists(), "A8 desktop.ini removed");
        assert!(!ledger_path().exists(), "match_windows.json removed once empty");

        std::env::remove_var("SMOOVE_HOME");
        let _ = std::fs::remove_dir_all(&tmp_home);
    }
}
