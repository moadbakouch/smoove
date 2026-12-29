//! 0.9.0 *Powerboard*: Windows Virtual Desktops (read-only registry list + documented
//! `IVirtualDesktopManager` query + official Windows `Win+Ctrl+D / Left / Right / F4` shortcuts).
//! Never writes to undocumented desktop registry keys and never injects into Explorer.
use crate::util::{self, hwnd};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

const KEY_VD: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";
const OURS: usize = 0x534d_4f4f;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopInfo {
    pub guid: String,
    pub name: String,
    pub current: bool,
}

/// Format a 16-byte Windows binary GUID (little-endian Data1/Data2/Data3, big-endian Data4)
/// into uppercase `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
pub fn guid_from_bytes(b: &[u8]) -> Option<String> {
    if b.len() < 16 {
        return None;
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    Some(format!("{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}", d1, d2, d3, b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]))
}

/// Read the ordered list of Windows virtual desktops and their user-assigned names (read-only).
/// Returns an empty list if Windows does not expose the key or format differs.
pub fn list() -> Vec<DesktopInfo> {
    let Some((_, ids_raw)) = util::reg_read_typed(HKEY_CURRENT_USER, KEY_VD, "VirtualDesktopIDs") else {
        return Vec::new();
    };
    if ids_raw.len() < 16 || ids_raw.len() % 16 != 0 {
        return Vec::new();
    }
    let current = util::reg_read_typed(HKEY_CURRENT_USER, KEY_VD, "CurrentVirtualDesktop").and_then(|(_, b)| guid_from_bytes(&b));
    let fr = smooth_core::i18n::french();
    let mut out = Vec::with_capacity(ids_raw.len() / 16);
    for (idx, chunk) in ids_raw.as_chunks::<16>().0.iter().enumerate() {
        let Some(guid) = guid_from_bytes(chunk) else { continue };
        let sub = format!(r"{KEY_VD}\Desktops\{guid}");
        let custom = util::reg_text(HKEY_CURRENT_USER, &sub, "Name").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let name = custom.unwrap_or_else(|| if fr { format!("Bureau {}", idx + 1) } else { format!("Desktop {}", idx + 1) });
        let is_cur = current.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&guid)) || (current.is_none() && idx == 0);
        out.push(DesktopInfo { guid, name, current: is_cur });
    }
    out
}

/// Check via documented `IVirtualDesktopManager` whether a top-level window is on the active desktop.
/// Returns `true` on any COM failure so no window is ever accidentally hidden.
pub fn is_on_current_desktop(h: isize) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(mgr): windows::core::Result<IVirtualDesktopManager> = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) else {
            return true;
        };
        mgr.IsWindowOnCurrentVirtualDesktop(hwnd(h)).map(|b| b.as_bool()).unwrap_or(true)
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { Default::default() };
    if matches!(vk, VK_LWIN | VK_RWIN | VK_LEFT | VK_RIGHT) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } }
}

fn send_win_ctrl(vk: VIRTUAL_KEY) {
    let seq = [key_input(VK_LWIN, false), key_input(VK_CONTROL, false), key_input(vk, false), key_input(vk, true), key_input(VK_CONTROL, true), key_input(VK_LWIN, true)];
    unsafe {
        let _ = SendInput(&seq, size_of::<INPUT>() as i32);
    }
}

/// Official Windows shortcut: `Win + Ctrl + D` (new virtual desktop).
pub fn create_new() {
    send_win_ctrl(VK_D);
}

/// Official Windows shortcut: `Win + Ctrl + F4` (close active virtual desktop).
pub fn close_current() {
    send_win_ctrl(VK_F4);
}

/// Official Windows shortcuts: `Win + Ctrl + Left / Right` to move `steps` desktops away.
pub fn switch_by(steps: i32) {
    let count = steps.unsigned_abs().min(16);
    let vk = if steps > 0 { VK_RIGHT } else { VK_LEFT };
    for _ in 0..count {
        send_win_ctrl(vk);
        std::thread::sleep(std::time::Duration::from_millis(45));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_windows_binary_guid_correctly() {
        // {B692762F-CAF5-4E48-A54B-7CDE6AA863D0}
        let bytes: [u8; 16] = [0x2F, 0x76, 0x92, 0xB6, 0xF5, 0xCA, 0x48, 0x4E, 0xA5, 0x4B, 0x7C, 0xDE, 0x6A, 0xA8, 0x63, 0xD0];
        assert_eq!(guid_from_bytes(&bytes).as_deref(), Some("{B692762F-CAF5-4E48-A54B-7CDE6AA863D0}"));
        assert_eq!(guid_from_bytes(&[1, 2, 3]), None);
    }

    #[test]
    fn reads_virtual_desktops_cleanly_on_this_pc() {
        let ds = list();
        // On Windows 11 there is at least 1 desktop; never panics even if empty.
        for d in &ds {
            assert!(d.guid.starts_with('{') && d.guid.ends_with('}'));
            assert!(!d.name.is_empty());
        }
    }
}
