//! Fast, crash-proof discovery and invocation of third-party Windows Shell context menu verbs
//! and "Open with" apps using documented Registry and Shell APIs (zero COM shell extension DLL
//! loading into `smoove.exe`, zero process injection).
use crate::util;
use smooth_core::shell_verbs::{clean_verb_label, dedup_verbs, expand_command, extract_icon_path, is_builtin_verb_key, parse_command_exe, OpenWithApp, ShellVerb};
use std::collections::HashSet;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{IShellLinkW, SHLoadIndirectString, ShellExecuteW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = [0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf)) };
    if n > 0 && (n as usize) <= buf.len() {
        String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
    } else {
        s.to_string()
    }
}

fn load_indirect(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with('@') {
        return trimmed.to_string();
    }
    let src: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = [0u16; 260];
    if unsafe { SHLoadIndirectString(PCWSTR(src.as_ptr()), &mut out, None) }.is_ok() {
        let s = util::text(&out);
        if !s.is_empty() {
            return s;
        }
    }
    String::new()
}

fn reg_string(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let (kind, bytes) = util::reg_read_typed(root, subkey, name)?;
    if kind != REG_SZ.0 && kind != REG_EXPAND_SZ.0 {
        return None;
    }
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let s = util::text(&units);
    if kind == REG_EXPAND_SZ.0 {
        Some(expand_env(&s))
    } else {
        Some(s)
    }
}

fn reg_has_value(root: HKEY, subkey: &str, name: &str) -> bool {
    util::reg_read_typed(root, subkey, name).is_some()
}

fn enum_subkeys(root: HKEY, subkey: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut hkey = HKEY::default();
    let sub_w = HSTRING::from(subkey);
    if unsafe { RegOpenKeyExW(root, &sub_w, Some(0), KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return out;
    }
    let mut idx = 0u32;
    let mut name_buf = [0u16; 256];
    loop {
        let mut len = name_buf.len() as u32;
        let rc = unsafe { RegEnumKeyExW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut len, None, None, None, None) };
        if rc != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&name_buf[..len as usize]));
        idx += 1;
        if idx >= 128 {
            break;
        }
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

fn collect_shell_verbs_at(root: HKEY, shell_key: &str, out: &mut Vec<ShellVerb>) {
    for verb_key in enum_subkeys(root, shell_key) {
        if is_builtin_verb_key(&verb_key) {
            continue;
        }
        let full = format!("{shell_key}\\{verb_key}");
        // Skip hidden, shift-only (Extended), legacy-disabled, or nested cascading subcommand menus we can't execute directly.
        if reg_has_value(root, &full, "LegacyDisable") || reg_has_value(root, &full, "ProgrammaticAccessOnly") || reg_has_value(root, &full, "Extended") || reg_has_value(root, &full, "SubCommands") {
            continue;
        }
        let cmd_key = format!("{full}\\command");
        let Some(command) = reg_string(root, &cmd_key, "").filter(|c| !c.trim().is_empty()) else {
            continue;
        };
        let command = expand_env(&command);
        let raw_label = reg_string(root, &full, "MUIVerb").or_else(|| reg_string(root, &full, "")).map(|s| load_indirect(&s)).unwrap_or_default();
        let label = clean_verb_label(if raw_label.is_empty() { &verb_key } else { &raw_label });
        if label.is_empty() || label.starts_with('@') || label.starts_with('{') {
            continue;
        }
        let icon_raw = reg_string(root, &full, "Icon");
        let icon_path = extract_icon_path(icon_raw.as_deref(), &command).map(|p| expand_env(&p)).filter(|p| Path::new(p).exists());
        out.push(ShellVerb { label, command, icon_path });
    }
}

/// Discover fast third-party static shell verbs for one or more selected filesystem paths (files or folders).
pub fn verbs_for_paths(paths: &[String]) -> Vec<ShellVerb> {
    let Some(first) = paths.first() else { return Vec::new() };
    let p = Path::new(first);
    let is_dir = p.is_dir();
    let mut out = Vec::new();
    if is_dir {
        collect_shell_verbs_at(HKEY_CLASSES_ROOT, r"Directory\shell", &mut out);
        collect_shell_verbs_at(HKEY_CLASSES_ROOT, r"Folder\shell", &mut out);
    } else {
        collect_shell_verbs_at(HKEY_CLASSES_ROOT, r"*\shell", &mut out);
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let dot_ext = format!(".{}", ext.to_ascii_lowercase());
            collect_shell_verbs_at(HKEY_CLASSES_ROOT, &format!(r"{dot_ext}\shell"), &mut out);
            if let Some(progid) = reg_string(HKEY_CLASSES_ROOT, &dot_ext, "").filter(|s| !s.is_empty()) {
                collect_shell_verbs_at(HKEY_CLASSES_ROOT, &format!(r"{progid}\shell"), &mut out);
            }
        }
    }
    collect_shell_verbs_at(HKEY_CLASSES_ROOT, r"AllFilesystemObjects\shell", &mut out);
    dedup_verbs(out, 8)
}

/// Discover fast third-party static shell verbs for an empty folder or Desktop background.
pub fn verbs_for_background() -> Vec<ShellVerb> {
    let mut out = Vec::new();
    collect_shell_verbs_at(HKEY_CLASSES_ROOT, r"Directory\Background\shell", &mut out);
    dedup_verbs(out, 6)
}

fn friendly_app_name(exe_key: &str, exe_path: &str) -> String {
    let app_key = format!(r"Applications\{exe_key}");
    if let Some(raw) = reg_string(HKEY_CLASSES_ROOT, &app_key, "FriendlyAppName") {
        let s = clean_verb_label(&load_indirect(&raw));
        if !s.is_empty() && !s.starts_with('@') {
            return s;
        }
    }
    Path::new(exe_path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| exe_key.trim_end_matches(".exe").to_string())
}

/// List registered third-party "Open with" applications for `path`, each with its real executable icon path.
pub fn open_with_apps(path: &str) -> Vec<OpenWithApp> {
    let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) else {
        return Vec::new();
    };
    let dot_ext = format!(".{}", ext.to_ascii_lowercase());
    let mut candidates: Vec<(String, String)> = Vec::new(); // (display_hint_key, command)

    // 1. User's per-extension MRU OpenWithList (`HKCU\...\FileExts\.ext\OpenWithList`)
    let mru_key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot_ext}\OpenWithList");
    if let Some(mru) = reg_string(HKEY_CURRENT_USER, &mru_key, "MRUList") {
        for ch in mru.chars().take(12) {
            let val_name = ch.to_string();
            if let Some(exe_name) = reg_string(HKEY_CURRENT_USER, &mru_key, &val_name) {
                let cmd_key = format!(r"Applications\{exe_name}\shell\open\command");
                if let Some(cmd) = reg_string(HKEY_CLASSES_ROOT, &cmd_key, "") {
                    candidates.push((exe_name, expand_env(&cmd)));
                }
            }
        }
    }

    // 2. ProgIDs under `HKCR\.ext\OpenWithProgids` and `HKCU\...\FileExts\.ext\OpenWithProgids`
    let mut progids = Vec::new();
    for (root, key) in
        [(HKEY_CURRENT_USER, format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot_ext}\OpenWithProgids")), (HKEY_CLASSES_ROOT, format!(r"{dot_ext}\OpenWithProgids"))]
    {
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(root, &HSTRING::from(key.as_str()), Some(0), KEY_READ, &mut hkey) } == ERROR_SUCCESS {
            let mut idx = 0u32;
            let mut name_buf = [0u16; 256];
            loop {
                let mut len = name_buf.len() as u32;
                let rc = unsafe { RegEnumValueW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut len, None, None, None, None) };
                if rc != ERROR_SUCCESS {
                    break;
                }
                let pid = String::from_utf16_lossy(&name_buf[..len as usize]);
                if !pid.is_empty() {
                    progids.push(pid);
                }
                idx += 1;
                if idx >= 32 {
                    break;
                }
            }
            unsafe {
                let _ = RegCloseKey(hkey);
            }
        }
    }
    for progid in progids {
        if let Some(cmd) = reg_string(HKEY_CLASSES_ROOT, &format!(r"{progid}\shell\open\command"), "") {
            candidates.push((progid, expand_env(&cmd)));
        }
    }

    // 3. `HKCR\.ext\OpenWithList` subkeys
    for exe_name in enum_subkeys(HKEY_CLASSES_ROOT, &format!(r"{dot_ext}\OpenWithList")) {
        if let Some(cmd) = reg_string(HKEY_CLASSES_ROOT, &format!(r"Applications\{exe_name}\shell\open\command"), "") {
            candidates.push((exe_name, expand_env(&cmd)));
        }
    }

    let mut seen_exes = HashSet::new();
    let mut out = Vec::new();
    for (hint, command) in candidates {
        let Some(exe) = parse_command_exe(&command).map(|e| expand_env(&e)) else {
            continue;
        };
        if !Path::new(&exe).is_file() {
            continue;
        }
        let exe_key = exe.to_ascii_lowercase();
        if exe_key.ends_with("rundll32.exe") || exe_key.ends_with("openwith.exe") || !seen_exes.insert(exe_key) {
            continue;
        }
        let name = friendly_app_name(&hint, &exe);
        if name.is_empty() {
            continue;
        }
        out.push(OpenWithApp { name, command, icon_path: exe });
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// Invoke a discovered Windows Shell verb command against `target_path`.
pub fn invoke_verb(command: &str, target_path: &str) -> bool {
    let Some((exe, args)) = expand_command(command, target_path) else {
        return false;
    };
    let exe = expand_env(&exe);
    let args = expand_env(&args);
    let work_dir = {
        let p = Path::new(target_path);
        if p.is_dir() {
            Some(target_path.to_string())
        } else {
            p.parent().map(|d| d.to_string_lossy().into_owned())
        }
    };
    util::earn_foreground();
    crate::wins::let_forward();
    let file_h = HSTRING::from(exe);
    let args_h = HSTRING::from(args);
    let dir_h = work_dir.as_deref().map(HSTRING::from);
    let res = unsafe {
        ShellExecuteW(None, w!("open"), &file_h, if args_h.is_empty() { PCWSTR::null() } else { PCWSTR(args_h.as_ptr()) }, dir_h.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())), SW_SHOWNORMAL)
    };
    res.0 as isize > 32
}

/// Launch `path` elevated using Windows' standard UAC `runas` verb.
pub fn run_as_admin(path: &str) -> bool {
    util::earn_foreground();
    crate::wins::let_forward();
    let file_h = HSTRING::from(path);
    let res = unsafe { ShellExecuteW(None, w!("runas"), &file_h, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    res.0 as isize > 32
}

/// Resolve a `.lnk` shortcut's target path (using documented `IShellLinkW`), returning `None` if not a shortcut.
pub fn resolve_shortcut_target(lnk_path: &str) -> Option<String> {
    let _com = util::ComGuard::sta();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(lnk_path), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        let mut data = Default::default();
        link.GetPath(&mut buf, &mut data, 0).ok()?;
        let s = util::text(&buf);
        (!s.is_empty()).then_some(s)
    }
}

/// Open File Explorer selecting either the shortcut's target (for `.lnk`) or `path` itself.
pub fn open_file_location(path: &str) {
    let target = if smooth_core::shell_verbs::is_shortcut(path) { resolve_shortcut_target(path).unwrap_or_else(|| path.to_string()) } else { path.to_string() };
    util::earn_foreground();
    crate::wins::let_forward();
    let arg = format!(r#"/select,"{target}""#);
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), w!("explorer.exe"), &HSTRING::from(arg), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_and_file_verbs_query_cleanly_without_panicking() {
        let _ = verbs_for_background();
        let _ = verbs_for_paths(&[r"C:\Windows\notepad.exe".into()]);
        let _ = open_with_apps(r"C:\Windows\win.ini");
    }
}
