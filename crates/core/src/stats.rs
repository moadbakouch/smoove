//! Pure calculations and formatting for system monitor readings, matching Windows Task Manager.

const KB: f64 = 1024.0;
const MB: f64 = 1024.0 * KB;
const GB: f64 = 1024.0 * MB;
const TB: f64 = 1024.0 * GB;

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
}
