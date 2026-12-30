//! B1: Reading Windows' Win+X Power User shortcuts from `%LOCALAPPDATA%\Microsoft\Windows\WinX`
//! and expanding/running commands for C2 (*Run*).
use crate::util::take;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// One shortcut entry inside a Win+X group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinXEntry {
    pub label: String,
    pub path: String,
}

/// Read the three Win+X shortcut groups in Windows' display order (`Group3`, `Group2`, `Group1`).
pub fn load() -> Vec<Vec<WinXEntry>> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return Vec::new() };
    let base = PathBuf::from(local).join(r"Microsoft\Windows\WinX");
    let mut groups = Vec::new();
    for dir_name in ["Group3", "Group2", "Group1"] {
        let dir = base.join(dir_name);
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))).collect();
        // Windows lists higher numbered items at the top of each group.
        files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
        let mut items = Vec::new();
        for p in files {
            let label = display_name(&p);
            if !label.is_empty() {
                items.push(WinXEntry { label, path: p.to_string_lossy().into_owned() });
            }
        }
        if !items.is_empty() {
            groups.push(items);
        }
    }
    groups
}

fn display_name(path: &Path) -> String {
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path.as_os_str()), None) {
            if let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(take) {
                let name = name.trim().trim_end_matches(".lnk").trim();
                if !name.is_empty() {
                    return clean_prefix(name);
                }
            }
        }
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    clean_prefix(&stem)
}

fn clean_prefix(s: &str) -> String {
    if let Some((head, tail)) = s.split_once(" - ") {
        if head.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !tail.trim().is_empty() {
            return tail.trim().to_string();
        }
    }
    s.trim().to_string()
}

/// Expand `%ENV%` variables in a Run command string.
pub fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let src = HSTRING::from(s);
    let mut buf = [0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(&src, Some(&mut buf)) } as usize;
    if n > 0 && n <= buf.len() {
        crate::util::text(&buf[..n])
    } else {
        s.to_string()
    }
}

/// Execute a C2 *Run* command line (supports `%ENV%`, quoted paths, unquoted spaced paths with args, URIs, and Run as administrator).
pub fn execute_run(raw: &str, admin: bool) -> bool {
    let expanded = expand_env(raw.trim());
    if expanded.is_empty() {
        return false;
    }
    // 1) Whole string is an existing file or folder.
    // 2) Longest existing file prefix before a space (handles unquoted `C:\Program Files\App\app.exe --flag`).
    // 3) Fallback to standard command splitting.
    let (target, args) = if Path::new(&expanded).exists() {
        (expanded, String::new())
    } else if !expanded.starts_with('"') {
        let mut longest = None;
        for (idx, ch) in expanded.char_indices() {
            if ch.is_whitespace() && idx > 0 {
                let prefix = &expanded[..idx];
                if Path::new(prefix).is_file() {
                    longest = Some((prefix.to_string(), expanded[idx..].trim().to_string()));
                }
            }
        }
        longest.unwrap_or_else(|| smooth_core::run::split_command(&expanded))
    } else {
        smooth_core::run::split_command(&expanded)
    };
    if target.is_empty() {
        return false;
    }
    crate::util::earn_foreground();
    crate::wins::let_forward();
    let dir = Path::new(&target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let verb = if admin { w!("runas") } else { w!("open") };
    let args_h = (!args.is_empty()).then(|| HSTRING::from(args));
    let args_p = args_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
    let dir_h = (!dir.is_empty()).then(|| HSTRING::from(dir));
    let dir_p = dir_h.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
    unsafe { ShellExecuteW(None, verb, &HSTRING::from(target), args_p, dir_p, SW_SHOWNORMAL).0 as usize > 32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_winx_groups_cleanly() {
        let groups = load();
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            if PathBuf::from(local).join(r"Microsoft\Windows\WinX\Group3").is_dir() {
                assert!(!groups.is_empty(), "expected WinX groups on Windows");
                let total: usize = groups.iter().map(Vec::len).sum();
                assert!(total >= 5, "expected multiple WinX entries, got {total}");
            }
        }
        assert_eq!(clean_prefix("01a - Windows PowerShell"), "Windows PowerShell");
        assert_eq!(clean_prefix("Task Manager"), "Task Manager");
        assert!(!expand_env("%SystemRoot%").contains('%'));
    }
}
