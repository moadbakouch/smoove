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
    pub model: String,
    pub wireless: bool,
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
        return extract_phone_mirror_zip(EMBEDDED_BUNDLE, &dir);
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

/// List currently connected Android devices via the bundled private `adb.exe` (zero CMD flash).
pub fn list_adb_devices() -> Vec<AdbDevice> {
    let Ok(bundle) = ensure_bundle() else { return Vec::new() };
    let Ok(out) = hidden_cmd(&bundle.adb_exe).args(["devices", "-l"]).output() else { return Vec::new() };
    parse_adb_devices(&String::from_utf8_lossy(&out.stdout))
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
        out.push(AdbDevice { serial: serial.into(), model, wireless });
    }
    out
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
        .arg("Phone Mirroring — Smoove")
        .args(scrcpy_args(serial, preset))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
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
