//! Applies and reverses *Match Windows to Smoove* parts (A1 Accent, A2 Light/Dark, A3 DWM Borders, A4 DWM Title Bars).
//!
//! Every registry/file mutation is backed up into `%LOCALAPPDATA%\Smoove\match_windows.json` before writing,
//! and DWM border/caption attributes are tracked and reset to `DWMWA_COLOR_DEFAULT` on disable, game start,
//! clean quit, `--restore`, `--uninstall`, and guard crash recovery.
use crate::util::{self, data_dir};
use smooth_core::match_win::{abgr, accent_palette, dwm_argb, readable_accent, MatchBackup, Part, PartBackup, RegTarget, RegValue};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY_ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const KEY_DWM: &str = r"Software\Microsoft\Windows\DWM";
const KEY_PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

fn ledger_path() -> PathBuf {
    data_dir().join("match_windows.json")
}

fn ledger_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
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
        existing.update_targets(targets, |k, n| read_reg_value(root, k, n));
        existing.clone()
    } else {
        PartBackup::plan(targets, &[], |k, n| read_reg_value(root, k, n), |_| None)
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
    for (k, n, v) in backup.undo_reg(|k, n| read_reg_value(root, k, n)) {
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
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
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
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
    let changed = undo_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Accent);
    if changed {
        broadcast_theme_change();
    }
    changed
}

/// A2: Apply Smoove's light/dark mode to Windows (`AppsUseLightTheme` and `SystemUsesLightTheme`).
pub fn apply_theme(dark: bool) -> bool {
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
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
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
    let changed = undo_part_in(&ledger_path(), HKEY_CURRENT_USER, Part::Theme);
    if changed {
        broadcast_theme_change();
    }
    changed
}

/// Whether `part` currently has an active backup in `match_windows.json`.
pub fn is_part_active(part: Part) -> bool {
    let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = ledger_path();
    path.exists() && load_ledger(&path).get(part).is_some()
}

/// Undo EVERY active part in `match_windows.json` and reset all DWM border/title-bar attributes.
/// Safe to call from `--restore`, `--uninstall`, or Settings.
pub fn undo_all() {
    let mut any_theme_reg = false;
    {
        let _g = ledger_lock().lock().unwrap_or_else(|e| e.into_inner());
        let path = ledger_path();
        if path.exists() {
            for part in Part::ALL {
                let changed = undo_part_in(&path, HKEY_CURRENT_USER, part);
                if changed && matches!(part, Part::Accent | Part::Theme) {
                    any_theme_reg = true;
                }
            }
        }
    }
    if any_theme_reg {
        broadcast_theme_change();
    }
    reset_all_dwm();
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

/// A3/A4: Synchronize DWM border and title bar colours on open normal windows.
///
/// - `borders`: `Some((active_bgr, inactive_bgr))` when A3 is enabled, `None` when off.
/// - `caption`: `Some(caption_bgr)` when A4 is enabled, `None` when off.
/// - `in_game`: when true, immediately resets all touched windows to `DWMWA_COLOR_DEFAULT` and does nothing.
pub fn sync_dwm(hwnds: &[isize], active: isize, borders: Option<(u32, u32)>, caption: Option<u32>, in_game: bool) {
    let mut set = touched_dwm().lock().unwrap_or_else(|e| e.into_inner());
    if in_game || (borders.is_none() && caption.is_none()) {
        for &h in set.iter() {
            let _ = set_dwm_attr(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
            let _ = set_dwm_attr(h, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
        }
        set.clear();
        return;
    }

    let own_pid = std::process::id();
    let live: HashSet<isize> = hwnds.iter().copied().collect();
    // Drop closed windows from our tracking set.
    set.retain(|h| live.contains(h));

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
        if touched {
            set.insert(h);
        }
    }
}

/// Reset `DWMWA_BORDER_COLOR` and `DWMWA_CAPTION_COLOR` back to `DWMWA_COLOR_DEFAULT` on every visible
/// top-level window. Called on clean exit, `--restore`, `--uninstall`, and by the guard process on crash.
pub fn reset_all_dwm() {
    if let Ok(mut set) = touched_dwm().lock() {
        for &h in set.iter() {
            let _ = set_dwm_attr(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
            let _ = set_dwm_attr(h, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
        }
        set.clear();
    }
    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let def = DWMWA_COLOR_DEFAULT;
                let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &def as *const u32 as _, 4);
                let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &def as *const u32 as _, 4);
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
}
