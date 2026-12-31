//! Bulk Crap Uninstaller (BCU) integration — private on-demand download into
//! `%LOCALAPPDATA%\Smoove\tools\bcu\` (Apache 2.0, hidden from Windows Search & PATH).
use crate::admin_helper::{self, AdminRequest};
use crate::util::data_dir;
use std::path::{Path, PathBuf};

const BCU_RELEASE_API: &str = "https://api.github.com/repos/Klocman/Bulk-Crap-Uninstaller/releases/latest";
const BCU_STAMP: &str = ".bcu-ready";

pub fn bcu_dir() -> PathBuf {
    data_dir().join("tools").join("bcu")
}

/// Path to privately installed `BCU-console.exe` if already downloaded.
pub fn bcu_console_path() -> Option<PathBuf> {
    let dir = bcu_dir();
    let exe = dir.join("BCU-console.exe");
    if dir.join(BCU_STAMP).is_file() && exe.is_file() {
        Some(exe)
    } else {
        None
    }
}

/// Find the portable `.zip` asset download URL from a GitHub Releases API JSON response.
pub fn find_portable_zip_url(release_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(release_json).ok()?;
    let assets = v.get("assets")?.as_array()?;
    for a in assets {
        let name = a.get("name")?.as_str()?.to_ascii_lowercase();
        let url = a.get("browser_download_url")?.as_str()?;
        if name.ends_with(".zip") && name.contains("portable") {
            return Some(url.to_string());
        }
    }
    for a in assets {
        let name = a.get("name")?.as_str()?.to_ascii_lowercase();
        let url = a.get("browser_download_url")?.as_str()?;
        if name.ends_with(".zip") {
            return Some(url.to_string());
        }
    }
    None
}

/// Download and extract official Bulk Crap Uninstaller portable zip privately into `%LOCALAPPDATA%\Smoove\tools\bcu\`.
pub fn ensure_bcu_installed(on_progress: impl Fn(f32)) -> Result<PathBuf, String> {
    if let Some(exe) = bcu_console_path() {
        return Ok(exe);
    }
    on_progress(0.05);
    let json = crate::web::get(BCU_RELEASE_API).map_err(|e| format!("Could not reach GitHub for BCU: {e}"))?;
    let url = find_portable_zip_url(&json).ok_or_else(|| "Could not find BCU portable package in latest release".to_string())?;
    on_progress(0.12);

    let dir = bcu_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp_zip = dir.join("bcu-download.zip");
    let _ = std::fs::remove_file(&tmp_zip);

    let mut file = std::fs::File::create(&tmp_zip).map_err(|e| e.to_string())?;
    let (code, body) = crate::web::send("GET", &url, "Accept: application/octet-stream\r\n", &[], 200 << 20, |bytes| {
        let est = (bytes as f32 / (115.0 * 1024.0 * 1024.0)).clamp(0.0, 1.0);
        on_progress(0.12 + est * 0.68);
    })
    .map_err(|e| format!("BCU download failed: {e}"))?;
    if code != 200 || body.is_empty() {
        let _ = std::fs::remove_file(&tmp_zip);
        return Err(format!("BCU download returned HTTP {code}"));
    }
    std::io::Write::write_all(&mut file, &body).map_err(|e| e.to_string())?;
    drop(file);
    on_progress(0.84);

    extract_bcu_zip(&tmp_zip, &dir)?;
    let _ = std::fs::remove_file(&tmp_zip);
    let exe = dir.join("BCU-console.exe");
    if !exe.is_file() {
        return Err("BCU-console.exe was not found in downloaded archive".into());
    }
    let _ = std::fs::write(dir.join(BCU_STAMP), b"ok");
    on_progress(1.0);
    Ok(exe)
}

fn extract_bcu_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| format!("Invalid BCU archive: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else { continue };
        let out_path = dest.join(rel);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&out_path);
            continue;
        }
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Run a clean deep uninstall with leftover removal via privately installed `BCU-console.exe`.
pub fn deep_uninstall(app_name: &str, on_progress: impl Fn(f32)) -> Result<String, String> {
    let exe = ensure_bcu_installed(on_progress)?;
    admin_helper::run_request(&AdminRequest::RunBcuUninstall { bcu_console: exe.to_string_lossy().into_owned(), target: app_name.trim().to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_portable_zip_from_github_release_json() {
        let sample = r#"{
            "assets": [
                {"name": "BCUninstaller_5.8_setup.exe", "browser_download_url": "https://github.com/Klocman/Bulk-Crap-Uninstaller/releases/download/v5.8/setup.exe"},
                {"name": "BCUninstaller_5.8_portable.zip", "browser_download_url": "https://github.com/Klocman/Bulk-Crap-Uninstaller/releases/download/v5.8/portable.zip"}
            ]
        }"#;
        assert_eq!(
            find_portable_zip_url(sample).as_deref(),
            Some("https://github.com/Klocman/Bulk-Crap-Uninstaller/releases/download/v5.8/portable.zip")
        );
    }
}
