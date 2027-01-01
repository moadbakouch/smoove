//! Bundled Android Phone Mirroring (`scrcpy` + `adb`, privately extracted inside Smoove's data folder).
//!
//! Zero external installs required on stock Windows PCs, zero console windows, and never exposes
//! `scrcpy.exe` in Windows Search or `PATH`.
use crate::util::data_dir;
use smooth_core::lanshare::{scrcpy_args, ScrcpyPreset};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BUNDLE_STAMP: &str = ".bundle-v5.2";

#[cfg(has_embedded_phone_mirror)]
const EMBEDDED_BUNDLE: &[u8] = include_bytes!(env!("SMOOVE_PHONE_MIRROR_ZIP"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub hw_serial: String,
    pub model: String,
    pub wireless: bool,
    pub has_wifi: bool,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdnsDevice {
    pub name: String,
    pub ip_port: String,
    pub pairing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorSize {
    Compact,
    Medium,
    Large,
}

#[derive(Clone, Debug)]
pub struct PhoneMirrorPaths {
    pub dir: PathBuf,
    pub mirror_exe: PathBuf,
    pub adb_exe: PathBuf,
    pub server_jar: PathBuf,
}

fn bundle_dir() -> PathBuf {
    data_dir().join("tools").join("phone-mirror")
}

/// True if the private Android Phone Mirroring bundle is compiled into `smoove.exe` or already extracted.
pub fn is_bundled() -> bool {
    if cfg!(has_embedded_phone_mirror) {
        return true;
    }
    let dir = bundle_dir();
    dir.join("smoove-mirror.exe").is_file() && dir.join("adb.exe").is_file()
}

/// Extract the embedded Android Phone Mirroring zip privately into `%LOCALAPPDATA%\Smoove\tools\phone-mirror\`.
/// Renames `scrcpy.exe` -> `smoove-mirror.exe` and skips batch/VBS helper scripts.
pub fn extract_phone_mirror_zip(bytes: &[u8], dest: &Path) -> Result<PhoneMirrorPaths, String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("Invalid phone mirror bundle: {e}"))?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else { continue };
        let Some(file_name) = enclosed.file_name().and_then(|s| s.to_str()) else { continue };
        let low = file_name.to_ascii_lowercase();
        // Skip terminal launcher helpers so nothing extraneous sits in the private bundle folder.
        if low.ends_with(".bat") || low.ends_with(".vbs") {
            continue;
        }
        let out_name = if low == "scrcpy.exe" { "smoove-mirror.exe" } else { file_name };
        let out_path = dest.join(out_name);
        let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::write(dest.join(BUNDLE_STAMP), b"ok");
    Ok(PhoneMirrorPaths { dir: dest.to_path_buf(), mirror_exe: dest.join("smoove-mirror.exe"), adb_exe: dest.join("adb.exe"), server_jar: dest.join("scrcpy-server") })
}

/// Ensure the private Phone Mirroring tools are ready on disk and return their paths.
pub fn ensure_bundle() -> Result<PhoneMirrorPaths, String> {
    let dir = bundle_dir();
    let paths = PhoneMirrorPaths { mirror_exe: dir.join("smoove-mirror.exe"), adb_exe: dir.join("adb.exe"), server_jar: dir.join("scrcpy-server"), dir: dir.clone() };
    if dir.join(BUNDLE_STAMP).is_file() && paths.mirror_exe.is_file() && paths.adb_exe.is_file() && paths.server_jar.is_file() {
        return Ok(paths);
    }
    #[cfg(has_embedded_phone_mirror)]
    {
        extract_phone_mirror_zip(EMBEDDED_BUNDLE, &dir)
    }
    #[cfg(not(has_embedded_phone_mirror))]
    {
        // Fallback when compiled from source without the embedded zip: check PATH/WinGet/Scoop.
        if let (Some(mirror_exe), Some(adb_exe)) = (find_tool("scrcpy.exe"), find_tool("adb.exe")) {
            let parent = mirror_exe.parent().unwrap_or(&dir).to_path_buf();
            return Ok(PhoneMirrorPaths { server_jar: parent.join("scrcpy-server"), dir: parent, mirror_exe, adb_exe });
        }
        Err("Phone Mirroring bundle is not embedded in this dev build".into())
    }
}

#[cfg(not(has_embedded_phone_mirror))]
fn find_tool(exe: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let p = dir.join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        for rel in [format!("scoop\\shims\\{exe}"), format!("AppData\\Local\\Microsoft\\WinGet\\Links\\{exe}")] {
            let p = PathBuf::from(&home).join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn hidden_cmd(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// List currently connected Android devices via the bundled private `adb.exe` (zero CMD flash),
/// deduplicated by hardware serial so a phone plugged in via USB + Wi-Fi never appears twice.
pub fn list_adb_devices() -> Vec<AdbDevice> {
    let Ok(bundle) = ensure_bundle() else { return Vec::new() };
    let Ok(out) = hidden_cmd(&bundle.adb_exe).args(["devices", "-l"]).output() else { return Vec::new() };
    let mut devs = parse_adb_devices(&String::from_utf8_lossy(&out.stdout));
    if devs.len() > 1 {
        for d in &mut devs {
            if let Ok(prop) = hidden_cmd(&bundle.adb_exe).args(["-s", &d.serial, "shell", "getprop", "ro.serialno"]).output() {
                let s = String::from_utf8_lossy(&prop.stdout).trim().to_string();
                if !s.is_empty() {
                    d.hw_serial = s;
                }
            }
        }
        devs = deduplicate_adb_devices(devs);
    }
    for d in &mut devs {
        d.locked = is_phone_locked_with(&bundle.adb_exe, &d.serial);
    }
    devs
}

/// Merge USB + Wi-Fi entries representing the same physical Android device (preferring USB for lowest latency).
pub fn deduplicate_adb_devices(devs: Vec<AdbDevice>) -> Vec<AdbDevice> {
    let mut out: Vec<AdbDevice> = Vec::with_capacity(devs.len());
    for d in devs {
        let existing = out.iter_mut().find(|e| {
            (!d.hw_serial.is_empty() && e.hw_serial.eq_ignore_ascii_case(&d.hw_serial))
                || (e.serial.eq_ignore_ascii_case(&d.serial))
                || (e.wireless != d.wireless && !d.model.is_empty() && e.model.eq_ignore_ascii_case(&d.model) && d.hw_serial == d.serial && e.hw_serial == e.serial)
        });
        if let Some(e) = existing {
            if e.wireless && !d.wireless {
                // Prefer USB transport while remembering Wi-Fi is also available.
                e.serial = d.serial;
                e.wireless = false;
                e.has_wifi = true;
            } else if d.wireless {
                e.has_wifi = true;
            }
            if !d.hw_serial.is_empty() && !d.hw_serial.contains(':') {
                e.hw_serial = d.hw_serial;
            }
        } else {
            out.push(d);
        }
    }
    out
}

pub fn parse_adb_devices(output: &str) -> Vec<AdbDevice> {
    let mut out = Vec::new();
    for line in output.lines().skip(1) {
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        if state != "device" {
            continue;
        }
        let model = parts.find_map(|p| p.strip_prefix("model:")).map(|m| m.replace('_', " ")).unwrap_or_else(|| serial.to_string());
        let wireless = serial.contains(':') || serial.contains("_adb-tls-connect");
        let hw_serial = extract_hw_serial_hint(serial);
        out.push(AdbDevice { serial: serial.into(), hw_serial, model, wireless, has_wifi: wireless, locked: false });
    }
    out
}

fn extract_hw_serial_hint(serial: &str) -> String {
    if let Some(rest) = serial.strip_prefix("adb-") {
        if let Some(head) = rest.split('-').next() {
            if !head.is_empty() {
                return head.to_string();
            }
        }
    }
    serial.to_string()
}

/// Auto-discover Android 11+ Wireless Debugging devices advertising over mDNS (`adb mdns services`).
pub fn discover_mdns_wireless() -> Vec<MdnsDevice> {
    let Ok(bundle) = ensure_bundle() else { return Vec::new() };
    let Ok(out) = hidden_cmd(&bundle.adb_exe).args(["mdns", "services"]).output() else { return Vec::new() };
    parse_mdns_services(&String::from_utf8_lossy(&out.stdout))
}

/// Remove mDNS wireless entries that belong to a phone already connected via USB or Wi-Fi so nothing duplicates.
pub fn filter_mdns_against_devices(mdns: Vec<MdnsDevice>, devices: &[AdbDevice]) -> Vec<MdnsDevice> {
    mdns.into_iter()
        .filter(|m| {
            let m_hint = extract_hw_serial_hint(&m.name);
            let m_ip = m.ip_port.split(':').next().unwrap_or("");
            !devices.iter().any(|d| {
                d.serial.eq_ignore_ascii_case(&m.ip_port)
                    || (!m_ip.is_empty() && d.serial.starts_with(&format!("{m_ip}:")))
                    || (!d.hw_serial.is_empty() && !d.hw_serial.contains(':') && (m.name.contains(&d.hw_serial) || m_hint.eq_ignore_ascii_case(&d.hw_serial)))
                    || (!d.serial.contains(':') && m.name.contains(&d.serial))
            })
        })
        .collect()
}

pub fn parse_mdns_services(output: &str) -> Vec<MdnsDevice> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of") {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0];
        let kind = parts[1];
        let addr = parts[2];
        if !addr.contains(':') {
            continue;
        }
        let pairing = kind.contains("_adb-tls-pairing");
        let connect = kind.contains("_adb-tls-connect");
        if (pairing || connect) && !out.iter().any(|d: &MdnsDevice| d.ip_port == addr || (d.name == name && d.pairing == pairing)) {
            out.push(MdnsDevice { name: name.into(), ip_port: addr.into(), pairing });
        }
    }
    out
}

/// Check if the phone's lock screen is currently showing or display is asleep (explains why scrcpy shows a black screen).
fn is_phone_locked_with(adb: &Path, serial: &str) -> bool {
    let Ok(out) = hidden_cmd(adb).args(["-s", serial, "shell", "dumpsys", "window"]).output() else { return false };
    let s = String::from_utf8_lossy(&out.stdout);
    s.contains("mShowingLockscreen=true") || s.contains("isStatusBarKeyguard=true") || s.contains("mDreamingLockscreen=true")
}

/// Public check for whether a connected Android device is currently locked (keyguard active).
pub fn is_device_locked(serial: &str) -> bool {
    let Ok(bundle) = ensure_bundle() else { return false };
    is_phone_locked_with(&bundle.adb_exe, serial)
}

/// 1-click USB -> Wi-Fi handoff: switches a USB-connected phone to `adb tcpip 5555`, reads its LAN IP, and connects wirelessly.
pub fn usb_to_wifi_handoff(serial: &str) -> Result<String, String> {
    let bundle = ensure_bundle()?;
    let tcp = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "tcpip", "5555"]).output().map_err(|e| e.to_string())?;
    if !tcp.status.success() {
        return Err("Could not enable wireless mode on USB device".into());
    }
    let route = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "ip", "route"]).output().map_err(|e| e.to_string())?;
    let ip = parse_ip_route(&String::from_utf8_lossy(&route.stdout)).ok_or_else(|| "The phone's Wi-Fi address was not found. Make sure it is on the same Wi-Fi.".to_string())?;
    std::thread::sleep(std::time::Duration::from_millis(750));
    let target = format!("{ip}:5555");
    connect_wireless_adb(&target).map(|_| format!("Switched to Wi-Fi ({target}). You can unplug the cable."))
}

pub fn parse_ip_route(output: &str) -> Option<String> {
    for line in output.lines() {
        let mut iter = line.split_whitespace();
        while let Some(tok) = iter.next() {
            if tok == "src" {
                if let Some(ip) = iter.next() {
                    if ip.split('.').count() == 4 && !ip.starts_with("127.") {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Escape user PIN/password safely for `adb shell input text`.
pub fn escape_adb_input_text(pin: &str) -> String {
    let mut out = String::with_capacity(pin.len());
    for ch in pin.chars() {
        match ch {
            ' ' => out.push_str("%s"),
            '\\' | '\'' | '"' | '$' | '`' | '&' | ';' | '|' | '(' | ')' | '<' | '>' | '*' | '?' | '[' | ']' | '{' | '}' | '#' | '~' | '!' => {
                out.push('\\');
                out.push(ch);
            }
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Wake and unlock a locked Android phone with the user's PIN/password in one single shot (PIN is never logged or persisted).
pub fn unlock_with_pin(serial: &str, pin: &str) -> Result<String, String> {
    let safe = escape_adb_input_text(pin.trim());
    if safe.is_empty() {
        return Err("Enter your phone PIN or password first".into());
    }
    let bundle = ensure_bundle()?;
    // 1. Wake screen cleanly if asleep.
    let _ = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "input", "keyevent", "224"]).output();
    std::thread::sleep(std::time::Duration::from_millis(140));
    // 2. Dismiss keyguard swipe to open PIN/password entry directly.
    let _ = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "input", "swipe", "500", "1600", "500", "400", "160"]).output();
    std::thread::sleep(std::time::Duration::from_millis(200));
    // 3. Inject PIN/password + Enter straight into Android so the mirror unlocks on the first try.
    let out = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "input", "text", &safe]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Could not send PIN to phone".into());
    }
    let _ = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "input", "keyevent", "66"]).output();
    // 4. Focus the live Phone Mirroring window immediately so the unlocked screen appears right away.
    if let Some(hwnd) = find_mirror_hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
        unsafe {
            let _ = SetForegroundWindow(HWND(hwnd as _));
        }
    }
    Ok("Phone unlocked".into())
}

/// Find the live `"Phone Mirroring"` scrcpy window handle if open.
pub fn find_mirror_hwnd() -> Option<isize> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow};
    let title = windows::core::HSTRING::from("Phone Mirroring");
    let hwnd = unsafe { FindWindowW(None, &title).unwrap_or(HWND::default()) };
    if !hwnd.0.is_null() && unsafe { IsWindow(Some(hwnd)).as_bool() } {
        Some(hwnd.0 as isize)
    } else {
        None
    }
}

/// Which phone the programs started here show, by their process. Every window has the same title.
static SHOWN: std::sync::Mutex<Vec<(u32, String)>> = std::sync::Mutex::new(vec![]);

/// The phone in this window; `None` if it was not started here.
pub fn serial_of(window: isize) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(crate::util::hwnd(window), Some(&mut pid)) };
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown.iter().rev().find(|s| s.0 == pid).map(|s| s.1.clone())
}

/// The window that shows this phone, if there is one yet.
pub fn find_mirror_of(serial: &str) -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
    let title = windows::core::HSTRING::from("Phone Mirroring");
    let mut last = None;
    // Not forever: windows come and go meanwhile.
    for _ in 0..32 {
        let h = unsafe { FindWindowExW(None, last, None, &title) }.ok()?;
        if serial_of(h.0 as isize).is_some_and(|s| s == serial) {
            return Some(h.0 as isize);
        }
        last = Some(h);
    }
    None
}

/// Keep the window of the phone above the others, or not. It is asked and not waited for: it belongs to another program.
pub fn set_mirror_topmost(window: isize, topmost: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
    let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(crate::util::hwnd(window), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_ok() }
}

/// Send an official scrcpy `Alt (+Shift) + VK` keyboard shortcut directly to the `"Phone Mirroring"` window.
pub fn send_scrcpy_shortcut(h: isize, vk: u16, shift: bool) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LMENU, VK_LSHIFT};
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe {
        let _ = SetForegroundWindow(HWND(h as _));
        std::thread::sleep(std::time::Duration::from_millis(25));
        let mk = |code: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(code), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, time: 0, dwExtraInfo: 0 } },
        };
        let mut seq = vec![mk(VK_LMENU.0, false)];
        if shift {
            seq.push(mk(VK_LSHIFT.0, false));
        }
        seq.push(mk(vk, false));
        seq.push(mk(vk, true));
        if shift {
            seq.push(mk(VK_LSHIFT.0, true));
        }
        seq.push(mk(VK_LMENU.0, true));
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32) > 0
    }
}

/// Send an Android hardware/navigation keyevent (`3`=Home, `4`=Back, `187`=Recents, `26`=Power, `24`=Vol+, `25`=Vol-).
pub fn send_keyevent(serial: &str, keycode: u32) -> Result<(), String> {
    let bundle = ensure_bundle()?;
    let code = keycode.to_string();
    let out = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "input", "keyevent", &code]).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err("Device did not accept keyevent".into())
    }
}

/// Expand the Android notification shade on `serial`.
pub fn expand_notifications(serial: &str) -> Result<(), String> {
    let bundle = ensure_bundle()?;
    let out = hidden_cmd(&bundle.adb_exe).args(["-s", serial, "shell", "cmd", "statusbar", "expand-notifications"]).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err("Could not expand notifications".into())
    }
}

/// Push files to `/sdcard/Download/` or install `.apk` files directly onto the phone.
pub fn push_files(serial: &str, paths: &[PathBuf]) -> Result<String, String> {
    if paths.is_empty() {
        return Ok(String::new());
    }
    let bundle = ensure_bundle()?;
    let mut pushed = 0usize;
    let mut apks = 0usize;
    for p in paths {
        let is_apk = p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("apk"));
        let out = if is_apk {
            hidden_cmd(&bundle.adb_exe).args(["-s", serial, "install", "-r"]).arg(p).output().map_err(|e| e.to_string())?
        } else {
            hidden_cmd(&bundle.adb_exe).args(["-s", serial, "push"]).arg(p).arg("/sdcard/Download/").output().map_err(|e| e.to_string())?
        };
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() { "Transfer to phone failed".into() } else { err });
        }
        if is_apk {
            apks += 1;
        } else {
            pushed += 1;
        }
    }
    Ok(match (pushed, apks) {
        (0, a) => format!("Installed {a} APK(s) on phone"),
        (p, 0) => format!("Sent {p} file(s) to Phone / Download"),
        (p, a) => format!("Sent {p} file(s) and installed {a} APK(s)"),
    })
}

/// Snap the window of the phone to a clean aspect-preserving preset width so resizing never distorts.
pub fn resize_mirror_window(window: isize, preset: MirrorSize) -> Result<(), String> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER};
    let hwnd = crate::util::hwnd(window);
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return Err("Could not read mirror window size".into());
    }
    let cur_w = (rc.right - rc.left).max(160) as f32;
    let cur_h = (rc.bottom - rc.top).max(200) as f32;
    let aspect = cur_h / cur_w;
    let target_w = match preset {
        MirrorSize::Compact => 360.0f32,
        MirrorSize::Medium => 480.0f32,
        MirrorSize::Large => 640.0f32,
    };
    let target_h = (target_w * aspect).round().clamp(360.0, 1200.0) as i32;
    unsafe {
        let _ = SetWindowPos(hwnd, None, 0, 0, target_w as i32, target_h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
    Ok(())
}

/// Apply Smoove's modern `phone-mirror.ico` to the newly spawned `"Phone Mirroring"` window so the taskbar
/// shows our sleek smartphone + waves icon instead of the old green Android-on-monitor icon.
fn apply_smoove_icon_to_mirror_window() {
    let ico_path = data_dir().join("phone-mirror.ico");
    if !ico_path.is_file() {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(&ico_path, smooth_core::assets::phone_mirror_ico());
    }
    std::thread::spawn(move || {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, WM_SETICON};
        let title = HSTRING::from("Phone Mirroring");
        for _ in 0..14 {
            let hwnd = unsafe { FindWindowW(None, &title).unwrap_or(HWND::default()) };
            if !hwnd.0.is_null() {
                let path_h = HSTRING::from(ico_path.as_os_str());
                unsafe {
                    if let Ok(h_big) = LoadImageW(None, &path_h, IMAGE_ICON, 48, 48, LR_LOADFROMFILE) {
                        let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(h_big.0 as isize)));
                    }
                    if let Ok(h_small) = LoadImageW(None, &path_h, IMAGE_ICON, 24, 24, LR_LOADFROMFILE | LR_DEFAULTSIZE) {
                        let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(h_small.0 as isize)));
                    }
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
}

/// Pair an Android 11+ device over Wi-Fi using Wireless Debugging (`ip:port` + 6-digit pairing code).
pub fn pair_wireless_adb(ip_port: &str, code: &str) -> Result<String, String> {
    let target = ip_port.trim();
    let pin = code.trim();
    if target.is_empty() || pin.is_empty() {
        return Err("Enter both IP:Port and the 6-digit pairing code".into());
    }
    let bundle = ensure_bundle()?;
    let out = hidden_cmd(&bundle.adb_exe).args(["pair", target, pin]).output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let msg = if !stdout.is_empty() { stdout } else { stderr };
    if out.status.success() && !msg.to_ascii_lowercase().contains("failed") {
        Ok(if msg.is_empty() { "Paired successfully".into() } else { msg })
    } else {
        Err(if msg.is_empty() { "Wireless pairing failed".into() } else { msg })
    }
}

/// Connect to an already-paired Android device over Wi-Fi (`ip:port`).
pub fn connect_wireless_adb(ip_port: &str) -> Result<String, String> {
    let target = ip_port.trim();
    if target.is_empty() {
        return Err("Enter the phone's IP:Port shown under Wireless Debugging".into());
    }
    let bundle = ensure_bundle()?;
    let out = hidden_cmd(&bundle.adb_exe).args(["connect", target]).output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let msg = if !stdout.is_empty() { stdout } else { stderr };
    if out.status.success() && msg.to_ascii_lowercase().contains("connected") && !msg.to_ascii_lowercase().contains("cannot") {
        Ok(msg)
    } else {
        Err(if msg.is_empty() { "Could not connect over Wi-Fi".into() } else { msg })
    }
}

/// Launch bundled Phone Mirroring directly with the given preset (zero console windows).
pub fn launch_scrcpy(serial: Option<&str>, preset: &ScrcpyPreset) -> Result<(), String> {
    let bundle = ensure_bundle()?;
    let mut cmd = Command::new(&bundle.mirror_exe);
    cmd.current_dir(&bundle.dir)
        .env("ADB", &bundle.adb_exe)
        .env("SCRCPY_SERVER_PATH", &bundle.server_jar)
        .arg("--window-title")
        .arg("Phone Mirroring")
        .args(scrcpy_args(serial, preset))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown.push((child.id(), serial.unwrap_or_default().into()));
    let old = shown.len().saturating_sub(32);
    shown.drain(..old);
    drop(shown);
    apply_smoove_icon_to_mirror_window();
    Ok(())
}

/// Fallback: open the built-in Windows Camera app if needed.
pub fn open_camera_preview() -> Result<(), String> {
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/C", "start", "", "microsoft.windows.camera:"]).creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_and_wireless_adb_devices() {
        let sample = "List of devices attached\nR58M1234 device product:dm3q model:SM_S918B device:dm3q\n192.168.1.55:41234 device product:husky model:Pixel_8_Pro\noffline123 offline\n";
        let devs = parse_adb_devices(sample);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].serial, "R58M1234");
        assert_eq!(devs[0].model, "SM S918B");
        assert!(!devs[0].wireless);
        assert_eq!(devs[1].model, "Pixel 8 Pro");
        assert!(devs[1].wireless);

        let mdns = parse_mdns_services("List of discovered mdns services\nadb-R58M1234-abc _adb-tls-connect._tcp 192.168.1.55:41234\nstudio-xyz _adb-tls-pairing._tcp 192.168.1.55:39881\n");
        assert_eq!(mdns.len(), 2);
        assert!(!mdns[0].pairing && mdns[0].ip_port == "192.168.1.55:41234");
        assert!(mdns[1].pairing && mdns[1].ip_port == "192.168.1.55:39881");

        let ip = parse_ip_route("192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.55\n");
        assert_eq!(ip.as_deref(), Some("192.168.1.55"));

        // USB + Wi-Fi for the same phone collapse into one entry (USB preferred, has_wifi = true).
        let mut dup = vec![
            AdbDevice { serial: "192.168.1.55:5555".into(), hw_serial: "R58M1234".into(), model: "SM S918B".into(), wireless: true, has_wifi: true, locked: false },
            AdbDevice { serial: "R58M1234".into(), hw_serial: "R58M1234".into(), model: "SM S918B".into(), wireless: false, has_wifi: false, locked: false },
        ];
        dup = deduplicate_adb_devices(dup);
        assert_eq!(dup.len(), 1);
        assert_eq!(dup[0].serial, "R58M1234");
        assert!(!dup[0].wireless && dup[0].has_wifi);

        // mDNS entries matching an already-connected device are filtered out cleanly.
        let filtered = filter_mdns_against_devices(mdns, &dup);
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].pairing);

        assert_eq!(escape_adb_input_text("My Pin! 42"), "My%sPin\\!%s42");
    }

    #[test]
    fn embedded_bundle_extracts_privately_without_exposing_scrcpy_exe() {
        #[cfg(has_embedded_phone_mirror)]
        {
            let tmp = std::env::temp_dir().join(format!("smoove-pm-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&tmp);
            let paths = extract_phone_mirror_zip(EMBEDDED_BUNDLE, &tmp).unwrap();
            assert!(paths.mirror_exe.is_file(), "smoove-mirror.exe must exist");
            assert!(paths.adb_exe.is_file(), "adb.exe must exist");
            assert!(paths.server_jar.is_file(), "scrcpy-server must exist");
            assert!(!tmp.join("scrcpy.exe").exists(), "scrcpy.exe must never be exposed on disk");
            let _ = std::fs::remove_dir_all(&tmp);
        }
    }
}
