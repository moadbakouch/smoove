//! Querying installed Windows keyboard layouts and switching the active window's layout.
use crate::util::{hwnd, reg_text, text};
use smooth_core::kbd::Layout;
use windows::core::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST};

/// Installed keyboard layouts in Windows, in order.
pub fn layouts() -> Vec<Layout> {
    unsafe {
        let count = GetKeyboardLayoutList(None);
        if count <= 0 {
            return Vec::new();
        }
        let mut list = vec![HKL::default(); count as usize];
        let got = GetKeyboardLayoutList(Some(&mut list));
        if got <= 0 {
            return Vec::new();
        }
        list.truncate(got as usize);
        let mut out = Vec::with_capacity(list.len());
        for hkl in list {
            let raw = hkl.0 as isize;
            if out.iter().any(|l: &Layout| l.hkl == raw) {
                continue;
            }
            let lang_id = (raw as usize & 0xFFFF) as u32;
            let tag = locale_tag(lang_id);
            let name = locale_display_name(&tag);
            let layout_name = layout_display_name(raw);
            out.push(Layout { hkl: raw, tag, name, layout_name });
        }
        out
    }
}

/// Read the active keyboard layout (`HKL`) for `target_hwnd` (or the foreground window when 0).
/// Returns `None` if Windows does not report one (e.g. elevated or special windows) so callers keep the last known one.
pub fn active_for(target_hwnd: isize) -> Option<isize> {
    unsafe {
        let h = if target_hwnd != 0 { hwnd(target_hwnd) } else { GetForegroundWindow() };
        if h.0.is_null() {
            return None;
        }
        let real = resolve_input_window(h);
        let tid = GetWindowThreadProcessId(real, None);
        if tid == 0 {
            return None;
        }
        let hkl = GetKeyboardLayout(tid);
        if hkl.0.is_null() {
            None
        } else {
            Some(hkl.0 as isize)
        }
    }
}

/// Ask `target_hwnd` (or the foreground window when 0) to switch to `hkl` via `WM_INPUTLANGCHANGEREQUEST`.
/// Returns `false` if the target window cannot be reached or refuses the posted message.
pub fn switch_to(target_hwnd: isize, hkl: isize) -> bool {
    unsafe {
        let h = if target_hwnd != 0 { hwnd(target_hwnd) } else { GetForegroundWindow() };
        if h.0.is_null() {
            return false;
        }
        let real = resolve_input_window(h);
        PostMessageW(Some(real), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl)).is_ok()
    }
}

/// For UWP / Store apps hosted inside `ApplicationFrameWindow`, locate the inner `Windows.UI.Core.CoreWindow`.
unsafe fn resolve_input_window(h: windows::Win32::Foundation::HWND) -> windows::Win32::Foundation::HWND {
    let mut cls = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut cls) };
    if n > 0 && text(&cls[..n as usize]) == "ApplicationFrameWindow" {
        if let Ok(core) = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) } {
            if !core.0.is_null() {
                return core;
            }
        }
    }
    h
}

unsafe fn locale_tag(lcid: u32) -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(lcid, Some(&mut buf), 0) };
    if n > 1 {
        text(&buf[..n as usize])
    } else {
        String::new()
    }
}

unsafe fn locale_display_name(tag: &str) -> String {
    if tag.is_empty() {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(tag), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut buf)) };
    if n > 1 {
        text(&buf[..n as usize])
    } else {
        String::new()
    }
}

fn layout_display_name(hkl: isize) -> String {
    let device = ((hkl as usize >> 16) & 0xFFFF) as u32;
    let lang = (hkl as usize & 0xFFFF) as u32;
    let keys = [format!("{:08X}", device), format!("{:08X}", lang)];
    for k in keys {
        let path = format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{k}");
        if let Some(dn) = reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Display Name") {
            let resolved = resolve_indirect(&dn);
            if !resolved.is_empty() {
                return resolved;
            }
        }
        if let Some(t) = reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text") {
            if !t.is_empty() {
                return t;
            }
        }
    }
    String::new()
}

fn resolve_indirect(s: &str) -> String {
    if !s.starts_with('@') {
        return s.to_string();
    }
    let mut out = [0u16; 256];
    if unsafe { SHLoadIndirectString(&HSTRING::from(s), &mut out, None) }.is_ok() {
        let r = text(&out);
        if !r.is_empty() {
            return r;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_installed_layouts_cleanly() {
        let list = layouts();
        assert!(!list.is_empty());
        assert!(!smooth_core::kbd::short_code(&list[0].tag).is_empty());
    }
}
