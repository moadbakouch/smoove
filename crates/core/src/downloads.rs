//! Pure download progress & telemetry logic (progress velocity -> ETA, partial filename parsing,
//! browser/app matching, and clean window-title operation extraction).

/// Status of an app's active download or background task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStatus {
    Active,
    Paused,
    Error,
    Indeterminate,
}

/// Enriched live download/progress summary displayed when hovering a downloading app on the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadInfo {
    /// Clean filename or task title (e.g. `"Archive.rar"`, `"Copying 12 items"`), or empty if generic.
    pub name: String,
    /// `0.0..=1.0` when determinate, or `None` when indeterminate.
    pub fraction: Option<f32>,
    pub status: DownloadStatus,
    /// Bytes written/downloaded so far (when backed by a live file).
    pub bytes_done: Option<u64>,
    /// Estimated total bytes (inferred from `bytes_done / fraction` when available).
    pub bytes_total: Option<u64>,
    /// Smoothed live transfer speed in bytes/sec (when measurable).
    pub speed_bps: Option<f64>,
    /// Smoothed estimated time remaining in seconds.
    pub eta_secs: Option<u64>,
}

/// Which family of app typically writes a partial download extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartialApp {
    Chromium,
    Firefox,
    Opera,
    Torrent,
    Generic,
}

/// Strip known in-progress download extensions (`.crdownload`, `.part`, `.opdownload`, `.download`, `.!qb`, `.!ut`).
/// Returns `(clean_display_name, app_hint)` or `None` if not an in-progress partial file.
pub fn parse_partial_filename(file_name: &str) -> Option<(String, PartialApp)> {
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (suffix, hint) = if lower.ends_with(".crdownload") {
        (".crdownload", PartialApp::Chromium)
    } else if lower.ends_with(".opdownload") {
        (".opdownload", PartialApp::Opera)
    } else if lower.ends_with(".part") {
        (".part", PartialApp::Firefox)
    } else if lower.ends_with(".!qb") {
        (".!qb", PartialApp::Torrent)
    } else if lower.ends_with(".!ut") {
        (".!ut", PartialApp::Torrent)
    } else if lower.ends_with(".download") {
        (".download", PartialApp::Generic)
    } else {
        return None;
    };
    let stem = trimmed[..trimmed.len() - suffix.len()].trim();
    if stem.is_empty() || stem.eq_ignore_ascii_case("unconfirmed") || stem.to_ascii_lowercase().starts_with("unconfirmed ") {
        // Chromium creates "Unconfirmed 123456.crdownload" before naming the file; treat as unnamed active download.
        return Some((String::new(), hint));
    }
    Some((stem.to_string(), hint))
}

/// Check whether an app executable/id matches a `PartialApp` hint.
pub fn app_matches_partial(exe_or_id: &str, hint: PartialApp) -> bool {
    let base = exe_or_id.rsplit(['\\', '/']).next().unwrap_or(exe_or_id).to_ascii_lowercase();
    let stem = base.strip_suffix(".exe").unwrap_or(&base);
    match hint {
        PartialApp::Chromium => {
            matches!(stem, "brave" | "chrome" | "msedge" | "vivaldi" | "chromium" | "arc" | "thorium" | "helium" | "zen" | "opera")
                || base.contains("brave")
                || base.contains("chrome")
                || base.contains("msedge")
                || base.contains("vivaldi")
        }
        PartialApp::Firefox => matches!(stem, "firefox" | "librewolf" | "waterfox" | "floorp" | "zen") || base.contains("firefox"),
        PartialApp::Opera => stem.starts_with("opera") || base.contains("opera"),
        PartialApp::Torrent => matches!(stem, "qbittorrent" | "utorrent" | "bittorrent" | "deluge" | "transmission-qt" | "aria2c"),
        PartialApp::Generic => true,
    }
}

/// Extract a clean download/operation name from a window title when no partial file matched directly.
/// Examples:
/// - `"Game.RIP.com.rar - Brave"` -> `Some("Game.RIP.com.rar")`
/// - `"42% complete — Copying 12 items"` -> `Some("Copying 12 items")`
/// - `"67% archive.7z - 7-Zip"` -> `Some("archive.7z")`
pub fn extract_task_label_from_title(title: &str, app_name: &str) -> Option<String> {
    let mut s = title.trim();
    if s.is_empty() {
        return None;
    }
    // Strip trailing " - AppName" or " — AppName"
    for sep in [" - ", " — ", " – "] {
        if let Some((head, tail)) = s.rsplit_once(sep) {
            if !app_name.is_empty() && (tail.eq_ignore_ascii_case(app_name) || tail.to_ascii_lowercase().contains(&app_name.to_ascii_lowercase())) {
                s = head.trim();
                break;
            }
        }
    }
    // Strip leading percentage prefix like "42% complete - " or "67% "
    if let Some(pct) = s.find('%') {
        if pct > 0 && pct <= 4 && s[..pct].chars().all(|c| c.is_ascii_digit()) {
            let rest = s[pct + 1..].trim_start();
            let rest = rest.strip_prefix("complete").or_else(|| rest.strip_prefix("terminé")).or_else(|| rest.strip_prefix("terminée")).unwrap_or(rest).trim_start_matches([' ', '-', '—', '–', ':']);
            if !rest.is_empty() {
                s = rest.trim();
            }
        }
    }
    if s.is_empty() || s.eq_ignore_ascii_case(app_name) {
        return None;
    }
    Some(s.to_string())
}

/// EWMA velocity tracker over monotonic `ITaskbarList3` progress fractions (`0.0..=1.0`),
/// providing smooth ETA estimates for ANY app reporting taskbar progress.
#[derive(Clone, Debug, Default)]
pub struct ProgressVelocity {
    last_val: Option<f32>,
    last_ms: u64,
    /// Smoothed rate in fraction-per-second (`0.0..`).
    rate_per_sec: f64,
    samples: u32,
}

impl ProgressVelocity {
    pub fn update(&mut self, fraction: f32, now_ms: u64) {
        let f = fraction.clamp(0.0, 1.0);
        if let Some(prev) = self.last_val {
            // Reset if a new download/task started (progress went backwards noticeably).
            if f + 0.02 < prev {
                self.rate_per_sec = 0.0;
                self.samples = 0;
                self.last_val = Some(f);
                self.last_ms = now_ms;
                return;
            }
            let dt_ms = now_ms.saturating_sub(self.last_ms);
            let df = (f - prev) as f64;
            if dt_ms >= 250 && df > 1e-5 {
                let inst = df / (dt_ms as f64 / 1000.0);
                if self.samples == 0 {
                    self.rate_per_sec = inst;
                } else {
                    self.rate_per_sec = self.rate_per_sec * 0.65 + inst * 0.35;
                }
                self.samples = self.samples.saturating_add(1);
                self.last_val = Some(f);
                self.last_ms = now_ms;
            }
        } else {
            self.last_val = Some(f);
            self.last_ms = now_ms;
        }
    }

    /// Estimated seconds remaining, once at least 1 positive progress delta has been observed.
    pub fn eta_secs(&self, current_fraction: f32) -> Option<u64> {
        let rem = (1.0 - current_fraction.clamp(0.0, 1.0) as f64).max(0.0);
        if rem <= 1e-4 {
            return Some(0);
        }
        if self.samples == 0 || self.rate_per_sec <= 1e-7 {
            return None;
        }
        let secs = (rem / self.rate_per_sec).round();
        if !secs.is_finite() || secs > 86_400.0 * 7.0 {
            return None;
        }
        Some(secs as u64)
    }
}

/// Infer total size from downloaded bytes + progress fraction (`0.01..=0.999`).
pub fn estimate_total_bytes(bytes_done: u64, fraction: f32) -> Option<u64> {
    if bytes_done < 4096 || !fraction.is_finite() || fraction < 0.01 || fraction > 1.0 {
        return None;
    }
    let total = (bytes_done as f64 / fraction as f64).round();
    if !total.is_finite() || total < bytes_done as f64 {
        return None;
    }
    Some(total as u64)
}

/// Compact human-friendly ETA string (`~4m 12s left` / `~4 min 12 s`).
pub fn format_eta(secs: u64, french: bool) -> String {
    if secs < 2 {
        return if french { "Presque terminé".into() } else { "Almost done".into() };
    }
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if french {
        if h > 0 {
            format!("~{h} h {m} min")
        } else if m > 0 {
            format!("~{m} min {s} s")
        } else {
            format!("~{s} s")
        }
    } else if h > 0 {
        format!("~{h}h {m}m left")
    } else if m > 0 {
        format!("~{m}m {s}s left")
    } else {
        format!("~{s}s left")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_partial_download_filenames_and_matches_apps() {
        assert_eq!(parse_partial_filename("Game.RIP.com.rar.crdownload"), Some(("Game.RIP.com.rar".into(), PartialApp::Chromium)));
        assert_eq!(parse_partial_filename("ubuntu.iso.part"), Some(("ubuntu.iso".into(), PartialApp::Firefox)));
        assert_eq!(parse_partial_filename("movie.mkv.!qb"), Some(("movie.mkv".into(), PartialApp::Torrent)));
        assert_eq!(parse_partial_filename("Unconfirmed 991234.crdownload"), Some((String::new(), PartialApp::Chromium)));
        assert_eq!(parse_partial_filename("finished.zip"), None);

        assert!(app_matches_partial(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", PartialApp::Chromium));
        assert!(app_matches_partial("firefox.exe", PartialApp::Firefox));
        assert!(!app_matches_partial("notepad.exe", PartialApp::Chromium));
    }

    #[test]
    fn extracts_clean_task_labels_from_titles() {
        assert_eq!(extract_task_label_from_title("Game.RIP.com.rar - Brave", "Brave"), Some("Game.RIP.com.rar".into()));
        assert_eq!(extract_task_label_from_title("42% complete — Copying 12 items", "File Explorer"), Some("Copying 12 items".into()));
        assert_eq!(extract_task_label_from_title("67% archive.7z - 7-Zip", "7-Zip"), Some("archive.7z".into()));
        assert_eq!(extract_task_label_from_title("Brave", "Brave"), None);
    }

    #[test]
    fn velocity_tracker_computes_eta_and_resets_on_new_task() {
        let mut v = ProgressVelocity::default();
        v.update(0.10, 1_000);
        assert_eq!(v.eta_secs(0.10), None);
        // +10% in 2 seconds -> 5%/sec -> 80% remaining = 16s.
        v.update(0.20, 3_000);
        assert_eq!(v.eta_secs(0.20), Some(16));
        // New download starts at 0.02 -> resets velocity cleanly!
        v.update(0.02, 4_000);
        assert_eq!(v.eta_secs(0.02), None);
    }

    #[test]
    fn estimates_total_and_formats_eta() {
        assert_eq!(estimate_total_bytes(500_000, 0.5), Some(1_000_000));
        assert_eq!(estimate_total_bytes(500_000, 0.0), None);
        assert_eq!(format_eta(95, false), "~1m 35s left");
        assert_eq!(format_eta(95, true), "~1 min 35 s");
        assert_eq!(format_eta(1, false), "Almost done");
    }
}
