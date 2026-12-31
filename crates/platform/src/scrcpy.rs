//! Direct `scrcpy` Android mirroring + Windows Camera quick-preview launcher.
use smooth_core::lanshare::{scrcpy_args, ScrcpyPreset};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Extract a zip archive in memory into `dest`, rejecting path traversal entries.
pub fn extract_zip_bytes(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = file.enclosed_name().map(|p| p.to_path_buf()) else { continue };
        let out_path = dest.join(rel);
        if file.is_dir() {
            std::fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut file, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub model: String,
}

/// Locate `scrcpy.exe` on PATH or common Windows install locations.
pub fn find_scrcpy() -> Option<PathBuf> {
    find_tool("scrcpy.exe")
}

/// Locate `adb.exe` on PATH or common Windows install locations.
pub fn find_adb() -> Option<PathBuf> {
    find_tool("adb.exe")
}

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

/// List currently connected Android devices via `adb devices -l` (silent, no console window).
pub fn list_adb_devices() -> Vec<AdbDevice> {
    let Some(adb) = find_adb() else { return Vec::new() };
    let mut cmd = Command::new(adb);
    cmd.args(["devices", "-l"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd.output() else { return Vec::new() };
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
        out.push(AdbDevice { serial: serial.into(), model });
    }
    out
}

/// Launch `scrcpy` directly with the given preset (no flashing console window).
pub fn launch_scrcpy(serial: Option<&str>, preset: &ScrcpyPreset) -> Result<(), String> {
    let bin = find_scrcpy().ok_or_else(|| "scrcpy.exe not found on PATH".to_string())?;
    let mut cmd = Command::new(bin);
    cmd.args(scrcpy_args(serial, preset));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Open the built-in Windows Camera preview on demand (zero background webcam access at rest).
pub fn open_camera_preview() -> Result<(), String> {
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/C", "start", "", "microsoft.windows.camera:"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adb_devices_output() {
        let sample = "List of devices attached\nR58M1234 device product:dm3q model:SM_S918B device:dm3q\noffline123 offline\n";
        let devs = parse_adb_devices(sample);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].serial, "R58M1234");
        assert_eq!(devs[0].model, "SM S918B");
    }
}
