//! Zero-idle scanner for in-progress downloads in the user's Downloads folder
//! (`.crdownload`, `.part`, `.opdownload`, `.download`, `.!qb`, `.!ut`).
//! Called ONLY when an app reports taskbar progress, while hovering a downloading app,
//! or during sustained > 1 MB/s traffic — never runs in the background at rest.
use smooth_core::downloads::{parse_partial_filename, PartialApp};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// One currently active partial download file on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveFileDownload {
    pub clean_name: String,
    pub path: String,
    pub hint: PartialApp,
    pub bytes_done: u64,
    /// Smoothed write speed in bytes/sec (computed from consecutive file-size samples).
    pub speed_bps: Option<f64>,
    /// True if file size increased during the last scan interval (or modified within 5 s).
    pub growing: bool,
}

fn downloads_dir() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.filter(|d| !d.is_empty()).map(PathBuf::from)
    }
}

/// Stateful partial-file scanner tracking EWMA write speed per active partial file.
#[derive(Default)]
pub struct DownloadScanner {
    prev: HashMap<String, (u64, Instant, f64)>,
}

impl DownloadScanner {
    /// Scan the user's Downloads directory for active partial download files modified in the last 45 s.
    pub fn scan(&mut self) -> Vec<ActiveFileDownload> {
        let Some(dir) = downloads_dir() else { return Vec::new() };
        self.scan_dir(&dir)
    }

    pub fn scan_dir(&mut self, dir: &std::path::Path) -> Vec<ActiveFileDownload> {
        let now = Instant::now();
        let sys_now = SystemTime::now();
        let mut out = Vec::new();
        let mut live_keys = Vec::new();

        let Ok(entries) = std::fs::read_dir(dir) else { return out };
        for entry in entries.flatten().take(16_384) {
            let fname = entry.file_name();
            let Some(fname_str) = fname.to_str() else { continue };
            let Some((clean_name, hint)) = parse_partial_filename(fname_str) else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            // If the browser wrote a chunk after `sys_now` was sampled (or NTP stepped back), `duration_since`
            // returns `Err` — that file is actively being written right now (`age == 0`), never stale!
            let age = match meta.modified() {
                Ok(m) => sys_now.duration_since(m).unwrap_or(Duration::ZERO),
                Err(_) => Duration::from_secs(999),
            };
            // Ignore stale abandoned partial files older than 45 seconds.
            if age > Duration::from_secs(45) {
                continue;
            }
            let path_str = entry.path().to_string_lossy().into_owned();
            let bytes_done = meta.len();
            live_keys.push(path_str.clone());

            let (speed_bps, growing) = match self.prev.get(&path_str).copied() {
                Some((prev_bytes, prev_at, prev_ewma)) => {
                    let dt = now.saturating_duration_since(prev_at).as_secs_f64();
                    if (0.35..=10.0).contains(&dt) {
                        let inst = bytes_done.saturating_sub(prev_bytes) as f64 / dt;
                        let ewma = if prev_ewma <= 1.0 { inst } else { prev_ewma * 0.55 + inst * 0.45 };
                        self.prev.insert(path_str.clone(), (bytes_done, now, ewma));
                        ((ewma >= 1024.0).then_some(ewma), bytes_done > prev_bytes || age <= Duration::from_secs(5))
                    } else if dt > 10.0 {
                        self.prev.insert(path_str.clone(), (bytes_done, now, 0.0));
                        (None, age <= Duration::from_secs(5))
                    } else {
                        ((prev_ewma >= 1024.0).then_some(prev_ewma), age <= Duration::from_secs(5))
                    }
                }
                None => {
                    self.prev.insert(path_str.clone(), (bytes_done, now, 0.0));
                    (None, age <= Duration::from_secs(5))
                }
            };

            out.push(ActiveFileDownload { clean_name, path: path_str, hint, bytes_done, speed_bps, growing });
            if out.len() >= 32 {
                break;
            }
        }

        self.prev.retain(|k, _| live_keys.iter().any(|lk| lk == k));
        // Prefer actively growing files with a real filename and highest speed/size first.
        out.sort_by(|a, b| {
            b.growing
                .cmp(&a.growing)
                .then_with(|| (!b.clean_name.is_empty()).cmp(&!a.clean_name.is_empty()))
                .then_with(|| b.speed_bps.unwrap_or(0.0).total_cmp(&a.speed_bps.unwrap_or(0.0)))
                .then_with(|| b.bytes_done.cmp(&a.bytes_done))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_detects_partial_file_and_measures_growth_rate() {
        let dir = std::env::temp_dir().join(format!("smoove_dl_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Sample.iso.crdownload");
        std::fs::write(&file, vec![0u8; 64 * 1024]).unwrap();

        let mut scanner = DownloadScanner::default();
        let first = scanner.scan_dir(&dir);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].clean_name, "Sample.iso");
        assert_eq!(first[0].hint, PartialApp::Chromium);
        assert_eq!(first[0].bytes_done, 64 * 1024);

        std::thread::sleep(Duration::from_millis(400));
        std::fs::write(&file, vec![0u8; 576 * 1024]).unwrap();
        let second = scanner.scan_dir(&dir);
        assert_eq!(second.len(), 1);
        assert!(second[0].growing);
        assert!(second[0].speed_bps.is_some_and(|s| s > 200_000.0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
