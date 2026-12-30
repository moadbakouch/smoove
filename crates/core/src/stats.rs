//! Pure calculations and formatting for system monitor readings, matching Windows Task Manager.

const KB: f64 = 1024.0;
const MB: f64 = 1024.0 * KB;
const GB: f64 = 1024.0 * MB;
const TB: f64 = 1024.0 * GB;

/// Minimum sustained bandwidth (`1 MB/s`) before surfacing the top network-consuming app.
pub const NET_TOP_THRESHOLD_BPS: f64 = MB;

/// Known Windows telemetry, OS update, Defender, and spontaneous background system executables
/// that should never be reported as the user's top network app.
const NETWORK_NOISE_EXES: &[&str] = &[
    "system",
    "svchost.exe",
    "compattelrunner.exe",
    "diagtrack.exe",
    "msmpeng.exe",
    "mpdefendercoreservice.exe",
    "nisSrv.exe",
    "nissrv.exe",
    "searchhost.exe",
    "searchindexer.exe",
    "searchapp.exe",
    "tiworker.exe",
    "trustedinstaller.exe",
    "usocoreworker.exe",
    "wuauclt.exe",
    "mousocoreworker.exe",
    "sedlauncher.exe",
    "wermgr.exe",
    "werfault.exe",
    "backgroundtaskhost.exe",
    "runtimebroker.exe",
    "smartscreen.exe",
    "dosvc.exe",
    "deliveryoptimization.exe",
    "sihost.exe",
    "taskhostw.exe",
    "widgets.exe",
    "widgetservice.exe",
    "phoneexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "dllhost.exe",
    "conhost.exe",
    "smoove.exe",
];

/// Critical Windows shell/system executables and Smoove itself that must never get a one-click End task button.
const PROTECTED_PROCESS_EXES: &[&str] = &[
    "system",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "svchost.exe",
    "dwm.exe",
    "explorer.exe",
    "sihost.exe",
    "ctfmon.exe",
    "taskhostw.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
    "msmpeng.exe",
    "securityhealthservice.exe",
    "fontdrvhost.exe",
    "audiodg.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "searchhost.exe",
    "runtimebroker.exe",
    "smoove.exe",
];

/// True when an executable shown in the Processor or Memory pill can safely offer a one-click End task button.
pub fn can_end_process_exe(exe_path: &str) -> bool {
    let name = exe_path.rsplit(['\\', '/']).next().unwrap_or(exe_path).trim();
    if name.is_empty() || crate::anticheat::is_anticheat(name) {
        return false;
    }
    !PROTECTED_PROCESS_EXES.iter().any(|p| name.eq_ignore_ascii_case(p))
}

/// True when `exe_path` is Windows telemetry, system update, background host, or anti-cheat noise.
pub fn is_network_noise(exe_path: &str) -> bool {
    let name = exe_path.rsplit(['\\', '/']).next().unwrap_or(exe_path).trim();
    if name.is_empty() {
        return true;
    }
    if crate::anticheat::is_anticheat(name) {
        return true;
    }
    NETWORK_NOISE_EXES.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Sustained per-app network attribution tracker:
/// - Requires `>= 1 MB/s` over at least `2` consecutive 1-second samples (eliminates spontaneous bursts!).
/// - Applies EWMA smoothing and a short `2`-sample hold so the Network flyout never flickers.
#[derive(Clone, Debug, Default)]
pub struct NetTopTracker {
    candidate_exe: String,
    candidate_streak: u8,
    smoothed_bps: f64,
    shown: Option<(String, f64)>,
    hold_left: u8,
}

impl NetTopTracker {
    /// Feed one 1-second sample: the NIC's true total `(down + up)` and the best non-noise candidate `(exe, rate_bps)`.
    /// Returns `Some((exe, rate_bps))` only when sustained NIC traffic is `>= 1 MB/s` and a non-noise app clearly dominates it.
    pub fn update(&mut self, nic_total_bps: f64, candidate: Option<(String, f64)>) -> Option<(String, f64)> {
        let min_app_bps = NET_TOP_THRESHOLD_BPS * 0.65;
        let valid = candidate.filter(|(exe, rate)| !is_network_noise(exe) && nic_total_bps >= NET_TOP_THRESHOLD_BPS && *rate >= min_app_bps);
        match valid {
            Some((exe, rate)) => {
                let capped = rate.min(nic_total_bps);
                if self.candidate_exe.eq_ignore_ascii_case(&exe) {
                    self.candidate_streak = self.candidate_streak.saturating_add(1);
                    self.smoothed_bps = self.smoothed_bps * 0.45 + capped * 0.55;
                } else {
                    self.candidate_exe = exe.clone();
                    self.candidate_streak = 1;
                    self.smoothed_bps = capped;
                }
                if self.candidate_streak >= 2 && self.smoothed_bps >= min_app_bps {
                    self.shown = Some((self.candidate_exe.clone(), self.smoothed_bps));
                    self.hold_left = 2;
                } else if let Some((_, prev_rate)) = &mut self.shown {
                    // Keep previously shown app cleanly during brief 1-second candidate transition.
                    if self.hold_left > 0 {
                        self.hold_left -= 1;
                        *prev_rate = (*prev_rate * 0.5 + nic_total_bps * 0.5).min(nic_total_bps);
                    } else {
                        self.shown = None;
                    }
                }
            }
            None => {
                self.candidate_exe.clear();
                self.candidate_streak = 0;
                if nic_total_bps >= NET_TOP_THRESHOLD_BPS * 0.75 && self.hold_left > 0 {
                    self.hold_left -= 1;
                } else {
                    self.shown = None;
                    self.hold_left = 0;
                }
            }
        }
        self.shown.clone()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Overall CPU utilisation (0–1) from two `(idle, total)` 100 ns counters, matching `% Processor Time`.
pub fn cpu_fraction(prev: (u64, u64), now: (u64, u64)) -> Option<f32> {
    let dt = now.1.saturating_sub(prev.1);
    if dt == 0 {
        return None;
    }
    let di = now.0.saturating_sub(prev.0);
    Some((1.0 - di as f64 / dt as f64).clamp(0.0, 1.0) as f32)
}

/// One process's share of total CPU (0–1) across all logical processors.
/// Guards against PID reuse by comparing the process creation timestamp.
pub fn process_cpu(prev: Option<(u64, u64)>, create: u64, used: u64, dt: u64) -> f32 {
    if dt == 0 {
        return 0.0;
    }
    match prev {
        Some((prev_create, prev_used)) if prev_create == create => (used.saturating_sub(prev_used) as f64 / dt as f64).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

/// Bytes per second between two counter reads on the same network interface.
/// Returns `None` if the active interface changed, the counter reset, or no time elapsed.
pub fn rate(prev_iface: u32, prev_bytes: u64, now_iface: u32, now_bytes: u64, seconds: f64) -> Option<f64> {
    if now_iface != prev_iface || now_bytes < prev_bytes || seconds <= 0.0 {
        return None;
    }
    Some((now_bytes - prev_bytes) as f64 / seconds)
}

/// Binary byte formatting (`KB`, `MB`, `GB`, `TB`) using exact powers of 1024, matching Windows.
pub fn format_bytes(n: u64, french: bool) -> String {
    let n = n as f64;
    let (v, u) = if n >= TB {
        (n / TB, "TB")
    } else if n >= GB {
        (n / GB, "GB")
    } else if n >= MB {
        (n / MB, "MB")
    } else {
        (n / KB, "KB")
    };
    let s = if v >= 99.95 || u == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
    if french {
        // Ko, Mo, Go: "octets".
        return format!("{} {}", s.replace('.', ","), u.replace('B', "o"));
    }
    format!("{s} {u}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_fraction_computes_and_clamps() {
        assert_eq!(cpu_fraction((100, 100), (100, 100)), None);
        assert!((cpu_fraction((0, 0), (75, 100)).unwrap() - 0.25).abs() < 1e-6);
        assert_eq!(cpu_fraction((0, 0), (0, 100)), Some(1.0));
        assert_eq!(cpu_fraction((0, 0), (120, 100)), Some(0.0));
    }

    #[test]
    fn process_cpu_handles_first_sample_and_pid_reuse() {
        assert_eq!(process_cpu(None, 10, 50, 100), 0.0);
        assert!((process_cpu(Some((10, 20)), 10, 45, 100) - 0.25).abs() < 1e-6);
        // Same PID, different creation time -> new process, must not compute a bogus delta.
        assert_eq!(process_cpu(Some((10, 20)), 99, 45, 100), 0.0);
        assert_eq!(process_cpu(Some((10, 0)), 10, 200, 100), 1.0);
        assert_eq!(process_cpu(Some((10, 0)), 10, 50, 0), 0.0);
    }

    #[test]
    fn network_rate_rejects_interface_switch_and_reset() {
        assert_eq!(rate(5, 1000, 5, 3000, 2.0), Some(1000.0));
        assert_eq!(rate(5, 1000, 12, 5000, 1.0), None);
        assert_eq!(rate(5, 5000, 5, 1000, 1.0), None);
        assert_eq!(rate(5, 1000, 5, 2000, 0.0), None);
    }

    #[test]
    fn format_bytes_uses_binary_thresholds() {
        assert_eq!(format_bytes(0, false), "0 KB");
        assert_eq!(format_bytes(1024 * 500, false), "500 KB");
        // 1,000,000,000 bytes is 953.7 MiB, not 0.9 GB.
        assert_eq!(format_bytes(1_000_000_000, false), "954 MB");
        assert_eq!(format_bytes(1 << 30, false), "1.0 GB");
        assert_eq!(format_bytes(1_000_000_000_000, false), "931 GB");
        assert_eq!(format_bytes(1 << 40, false), "1.0 TB");
        assert_eq!(format_bytes((1536u64) << 20, true), "1,5 Go");
        // Avoids "100.0 MB" right below 100.
        assert_eq!(format_bytes((99.96 * MB) as u64, false), "100 MB");
    }

    #[test]
    fn network_noise_filter_and_spike_suppression_work() {
        assert!(is_network_noise(r"C:\Windows\System32\svchost.exe"));
        assert!(is_network_noise(r"C:\Windows\System32\CompatTelRunner.exe"));
        assert!(is_network_noise("MsMpEng.exe"));
        assert!(is_network_noise("smoove.exe"));
        assert!(!is_network_noise(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"));
        assert!(!is_network_noise("steam.exe"));

        let mut tr = NetTopTracker::default();
        let brave = r"C:\Program Files\Brave\brave.exe".to_string();
        // Below 1 MB/s -> never shown.
        assert_eq!(tr.update(500_000.0, Some((brave.clone(), 500_000.0))), None);
        // Single 1-second spontaneous spike -> rejected!
        assert_eq!(tr.update(2.5 * MB, Some((brave.clone(), 2.5 * MB))), None);
        // Drops back below 1 MB/s -> still None!
        assert_eq!(tr.update(100_000.0, None), None);
        // Sustained >= 1 MB/s across 2 consecutive samples -> shown cleanly!
        assert_eq!(tr.update(1.4 * MB, Some((brave.clone(), 1.4 * MB))), None);
        let top = tr.update(1.6 * MB, Some((brave.clone(), 1.6 * MB))).expect("sustained >1 MB/s must surface");
        assert_eq!(top.0, brave);
        assert!(top.1 >= NET_TOP_THRESHOLD_BPS && top.1 <= 1.6 * MB + 1.0);
        // Telemetry process even at 5 MB/s -> always filtered out!
        let mut tr2 = NetTopTracker::default();
        assert_eq!(tr2.update(5.0 * MB, Some(("svchost.exe".into(), 5.0 * MB))), None);
        assert_eq!(tr2.update(5.0 * MB, Some(("svchost.exe".into(), 5.0 * MB))), None);
    }

    #[test]
    fn protected_system_and_anticheat_exes_cannot_be_ended_from_pills() {
        assert!(!can_end_process_exe(r"C:\Windows\explorer.exe"));
        assert!(!can_end_process_exe(r"C:\Windows\System32\dwm.exe"));
        assert!(!can_end_process_exe(r"C:\Windows\System32\svchost.exe"));
        assert!(!can_end_process_exe(r"C:\Users\me\AppData\Local\Programs\Smoove\smoove.exe"));
        assert!(!can_end_process_exe("vgc.exe"));
        assert!(!can_end_process_exe(""));
        assert!(can_end_process_exe(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"));
        assert!(can_end_process_exe("Discord.exe"));
    }
}
