//! Per-app Windows QoS network throttling policy builder with a hardcoded strict deny-list.
//! Blocks anti-cheat executables, games, Windows system processes, security sensors, and Smoove itself.
use serde::{Deserialize, Serialize};

/// Minimum non-zero throttle rate (64 KB/s = 524,288 bps) so TLS handshakes never deadlock.
pub const MIN_BPS: u64 = 64 * 1024 * 8;
/// Maximum configurable throttle preset (1 GB/s = 8,589,934,592 bps).
pub const MAX_BPS: u64 = 1024 * 1024 * 1024 * 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetSpeedUnit {
    #[default]
    #[serde(rename = "mbps_bytes", alias = "mb/s", alias = "mbs")]
    MBps,
    #[serde(rename = "mbps")]
    Mbps,
}

/// Configurable per-app QoS speed unit and 3 quick throttle presets (stored in bits/sec).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QosCfg {
    pub unit: NetSpeedUnit,
    /// Three editable preset limits in bits/sec (defaults: 500 KB/s, 2 MB/s, 10 MB/s).
    pub presets_bps: [u64; 3],
    /// Download and upload of an app below each other instead of side by side.
    pub two_lines: bool,
}

impl Default for QosCfg {
    fn default() -> Self {
        Self { unit: NetSpeedUnit::MBps, presets_bps: [500 * 1024 * 8, 2 * 1024 * 1024 * 8, 10 * 1024 * 1024 * 8], two_lines: false }
    }
}

impl QosCfg {
    pub fn clamp(&mut self) {
        for p in &mut self.presets_bps {
            *p = (*p).clamp(MIN_BPS, MAX_BPS);
        }
    }
}

/// Deterministic Windows QoS policy name (`SmooveQoS_<stem>`) safe for PowerShell and ActiveStore.
pub fn policy_name_for_exe(exe_path: &str) -> String {
    let stem = exe_stem(exe_path);
    let safe: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(48).collect();
    if safe.is_empty() {
        "SmooveQoS_app".into()
    } else {
        format!("SmooveQoS_{safe}")
    }
}

/// Format a QoS throttle limit (in bits/sec) for buttons and labels (`0` = Unlimited).
pub fn format_limit(bps: u64, unit: NetSpeedUnit) -> String {
    if bps == 0 {
        return "Unlimited".into();
    }
    match unit {
        NetSpeedUnit::MBps => {
            let bytes_s = bps as f64 / 8.0;
            if bytes_s >= 1024.0 * 1024.0 {
                let mb = bytes_s / (1024.0 * 1024.0);
                if (mb - mb.round()).abs() < 0.05 {
                    format!("{:.0} MB/s", mb)
                } else {
                    format!("{mb:.1} MB/s")
                }
            } else {
                format!("{:.0} KB/s", (bytes_s / 1024.0).round())
            }
        }
        NetSpeedUnit::Mbps => {
            let mbps = bps as f64 / 1_000_000.0;
            if mbps >= 1.0 {
                if (mbps - mbps.round()).abs() < 0.05 {
                    format!("{:.0} Mbps", mbps)
                } else {
                    format!("{mbps:.1} Mbps")
                }
            } else {
                format!("{:.0} Kbps", (bps as f64 / 1_000.0).round())
            }
        }
    }
}

/// Format a live network speed (given in **bytes/sec**) in the user's preferred unit (`MB/s` or `Mbps`).
pub fn format_live_rate(bytes_per_sec: f64, unit: NetSpeedUnit) -> String {
    let s = live_rate(bytes_per_sec, unit);
    if crate::i18n::french() {
        in_french(&s)
    } else {
        s
    }
}
/// `2,3 Mo/s`, `12,0 Mbit/s`
fn in_french(s: &str) -> String {
    s.replace('.', ",").replace("B/s", "o/s").replace("bps", "bit/s")
}
fn live_rate(bytes_per_sec: f64, unit: NetSpeedUnit) -> String {
    let v = bytes_per_sec.max(0.0);
    match unit {
        NetSpeedUnit::MBps => {
            const K: f64 = 1024.0;
            if v >= K * K * K {
                format!("{:.1} GB/s", v / (K * K * K))
            } else if v >= K * K {
                format!("{:.1} MB/s", v / (K * K))
            } else if v >= K {
                format!("{:.0} KB/s", v / K)
            } else {
                format!("{v:.0} B/s")
            }
        }
        NetSpeedUnit::Mbps => {
            let bits = v * 8.0;
            if bits >= 1_000_000_000.0 {
                format!("{:.1} Gbps", bits / 1_000_000_000.0)
            } else if bits >= 1_000_000.0 {
                format!("{:.1} Mbps", bits / 1_000_000.0)
            } else if bits >= 1_000.0 {
                format!("{:.0} Kbps", bits / 1_000.0)
            } else {
                format!("{bits:.0} bps")
            }
        }
    }
}

/// Both directions of one app in the same unit, for a single line: `("4.2", "0.3", "MB/s")`.
pub fn format_pair(down: f64, up: f64, unit: NetSpeedUnit) -> (String, String, String) {
    let all = format_live_rate(down.max(up), unit);
    let name = all.rsplit(' ').next().unwrap_or_default().to_string();
    let size = match (unit, name.as_bytes().first()) {
        (NetSpeedUnit::MBps, Some(b'G')) => 1024f64.powi(3),
        (NetSpeedUnit::MBps, Some(b'M')) => 1024f64.powi(2),
        (NetSpeedUnit::MBps, Some(b'K')) => 1024.0,
        (NetSpeedUnit::Mbps, Some(b'G')) => 1e9 / 8.0,
        (NetSpeedUnit::Mbps, Some(b'M')) => 1e6 / 8.0,
        (NetSpeedUnit::Mbps, Some(b'K')) => 1e3 / 8.0,
        (NetSpeedUnit::Mbps, _) => 1.0 / 8.0,
        _ => 1.0,
    };
    let part = |v: f64| {
        let v = v.max(0.0) / size;
        if v > 0.0 && matches!(name.as_bytes().first(), Some(b'G' | b'M')) {
            let s = format!("{v:.1}");
            if crate::i18n::french() {
                s.replace('.', ",")
            } else {
                s
            }
        } else {
            format!("{v:.0}")
        }
    };
    (part(down), part(up), name)
}

/// What each app has read, written and passed on otherwise, in bytes per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Activity {
    pub read: f64,
    pub write: f64,
    pub other: f64,
}
/// How the traffic of the PC divides among the apps with a connection, as `(down, up)`. Windows tells nobody but administrators
/// how much an app really moves, so this goes by what each one does: what comes in is written somewhere, what goes out was read.
pub fn split_traffic(down: f64, up: f64, apps: &[Activity]) -> Vec<(f64, f64)> {
    let share = |all: f64, of: fn(&Activity) -> f64| -> Vec<f64> {
        let sum: f64 = apps.iter().map(of).sum();
        apps.iter().map(|a| if sum > 1024.0 { all.max(0.0) * of(a) / sum } else { 0.0 }).collect()
    };
    let (d, u) = (share(down, |a| a.other.max(a.write)), share(up, |a| a.other.max(a.read)));
    d.into_iter().zip(u).collect()
}

/// Parse user text (e.g. `"2"`, `"500 KB/s"`, `"16 Mbps"`) into bits/sec, clamped to `[MIN_BPS, MAX_BPS]`.
pub fn parse_preset_input(raw: &str, default_unit: NetSpeedUnit) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    let num_str: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let val: f64 = num_str.replace(',', ".").parse().ok()?;
    if !val.is_finite() || val <= 0.0 {
        return None;
    }
    let rest = s[num_str.len()..].trim();
    let bps = if rest.starts_with("kb/s") || rest.starts_with("kib") {
        val * 1024.0 * 8.0
    } else if rest.starts_with("mb/s") || rest.starts_with("mib") {
        val * 1024.0 * 1024.0 * 8.0
    } else if rest.starts_with("kbps") {
        val * 1_000.0
    } else if rest.starts_with("mbps") {
        val * 1_000_000.0
    } else {
        match default_unit {
            NetSpeedUnit::MBps => val * 1024.0 * 1024.0 * 8.0,
            NetSpeedUnit::Mbps => val * 1_000_000.0,
        }
    };
    Some((bps.round() as u64).clamp(MIN_BPS, MAX_BPS))
}

/// Hardcoded system, security sensor, and self-protection deny-list (lowercase without `.exe`).
const PROTECTED_SYSTEM_EXES: &[&str] = &[
    "smoove",
    "system",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "svchost",
    "dwm",
    "explorer",
    "taskhostw",
    "sihost",
    "ctfmon",
    "audiodg",
    "spoolsv",
    "msmpeng",
    "mpdefendercoreservice",
    "nissrv",
    "securityhealthservice",
    "securityhealthsystray",
    "senseir",
    "mssense",
    "csfalconservice",
    "csfalconcontainer",
    "sentinelagent",
    "sentinelone",
    "bdagent",
    "ekrn",
    "avp",
    "mcshield",
    "mbamservice",
    "localsend_app",
];

fn exe_stem(path_or_name: &str) -> String {
    let base = path_or_name.rsplit(['\\', '/']).next().unwrap_or(path_or_name).trim().to_ascii_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_string()
}

/// Hardcoded strict deny-list enforced in BOTH UI and backend.
/// Returns `Some(reason)` if `app_path` MUST NEVER be throttled by `New-NetQosPolicy`.
pub fn deny_reason(app_path: &str) -> Option<&'static str> {
    let trimmed = app_path.trim();
    if trimmed.is_empty() {
        return Some("Empty executable path");
    }
    let stem = exe_stem(trimmed);
    if stem.is_empty() {
        return Some("Invalid executable name");
    }
    if PROTECTED_SYSTEM_EXES.iter().any(|&p| stem == p || stem.starts_with(p)) {
        return Some("Protected Windows system, security sensor, or Smoove process");
    }
    if crate::anticheat::is_anticheat(trimmed) {
        return Some("Anti-cheat service cannot be throttled");
    }
    if crate::anticheat::is_game_exe(trimmed, &[]) {
        return Some("Games cannot be throttled by QoS");
    }
    None
}

/// True when `app_path` is allowed to have a Windows QoS outbound throttle policy applied.
pub fn is_allowed(app_path: &str) -> bool {
    deny_reason(app_path).is_none()
}

/// Convert KB/s to integer bits/sec, enforcing `MIN_BPS` for any non-zero rate (`0` = remove policy).
pub fn kbps_to_bps(kbps: u64) -> u64 {
    if kbps == 0 {
        0
    } else {
        kbps.saturating_mul(1024 * 8).max(MIN_BPS)
    }
}

/// Build an idempotent PowerShell QoS upsert command (`ActiveStore` so rules clean up on reboot).
/// Rejects any executable on the hardcoded deny-list.
pub fn build_upsert_script(policy_name: &str, app_path: &str, bps: u64) -> Result<String, String> {
    if let Some(reason) = deny_reason(app_path) {
        return Err(reason.to_string());
    }
    let safe_name = policy_name.replace('\'', "''");
    let exe_name = app_path.rsplit(['\\', '/']).next().unwrap_or(app_path).trim().replace('\'', "''");
    if bps == 0 {
        Ok(format!(
            "$e = Get-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -ErrorAction SilentlyContinue; if ($e) {{ Remove-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -Confirm:$false }}"
        ))
    } else {
        let clamped = bps.max(MIN_BPS);
        Ok(format!(
            "$e = Get-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -ErrorAction SilentlyContinue; if ($e) {{ Set-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -ThrottleRateActionBitsPerSecond {clamped} -ErrorAction Stop }} else {{ New-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -NetworkProfile All -AppPathNameMatchCondition '{exe_name}' -ThrottleRateActionBitsPerSecond {clamped} -ErrorAction Stop }}; $v = Get-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -ErrorAction SilentlyContinue; if (-not $v) {{ throw 'Windows QoS policy could not be activated on this Windows edition' }}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_deny_list_blocks_anticheats_games_system_and_smoove() {
        for blocked in [
            r"C:\Program Files\Riot Vanguard\vgc.exe",
            r"C:\Program Files (x86)\EasyAntiCheat_EOS\EasyAntiCheat_EOS.exe",
            r"C:\Program Files (x86)\Common Files\BattlEye\BEService.exe",
            r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe",
            r"C:\Windows\System32\svchost.exe",
            r"C:\Windows\System32\lsass.exe",
            r"C:\ProgramData\Microsoft\Windows Defender\Platform\MsMpEng.exe",
            r"C:\Users\me\AppData\Local\Programs\Smoove\smoove.exe",
        ] {
            assert!(!is_allowed(blocked), "MUST be blocked by QoS deny-list: {blocked}");
            assert!(build_upsert_script("SmooveTest", blocked, 1_000_000).is_err());
        }
    }

    #[test]
    fn allows_browsers_and_updaters_with_tls_floor_and_idempotent_upsert() {
        assert!(is_allowed(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"));
        assert_eq!(kbps_to_bps(0), 0);
        assert_eq!(kbps_to_bps(10), MIN_BPS);
        let up = build_upsert_script("Smoove_Brave", r"C:\Apps\brave.exe", kbps_to_bps(500)).unwrap();
        assert!(up.contains("Set-NetQosPolicy") && up.contains("New-NetQosPolicy") && up.contains("ActiveStore"));
        let rm = build_upsert_script("Smoove_Brave", r"C:\Apps\brave.exe", 0).unwrap();
        assert!(rm.contains("Remove-NetQosPolicy"));
        assert_eq!(policy_name_for_exe(r"C:\Apps\brave.exe"), "SmooveQoS_brave");
        assert_eq!(format_limit(0, NetSpeedUnit::MBps), "Unlimited");
        assert_eq!(format_limit(500 * 1024 * 8, NetSpeedUnit::MBps), "500 KB/s");
        assert_eq!(format_limit(2 * 1024 * 1024 * 8, NetSpeedUnit::MBps), "2 MB/s");
        assert_eq!(format_limit(16_000_000, NetSpeedUnit::Mbps), "16 Mbps");
        assert_eq!(parse_preset_input("2", NetSpeedUnit::MBps), Some(2 * 1024 * 1024 * 8));
        assert_eq!(parse_preset_input("16", NetSpeedUnit::Mbps), Some(16_000_000));
        assert_eq!(parse_preset_input("500 KB/s", NetSpeedUnit::Mbps), Some(500 * 1024 * 8));
    }

    #[test]
    fn both_directions_share_a_unit_and_add_up() {
        let m = 1024.0 * 1024.0;
        assert_eq!(format_pair(4.2 * m, 0.3 * m, NetSpeedUnit::MBps), ("4.2".into(), "0.3".into(), "MB/s".into()));
        assert_eq!(format_pair(0.0, 90.0 * 1024.0, NetSpeedUnit::MBps), ("0".into(), "90".into(), "KB/s".into()));
        assert_eq!(format_pair(1e6, 1e5, NetSpeedUnit::Mbps), ("8.0".into(), "0.8".into(), "Mbps".into()));
        // One app saves a download, another sends a file it reads.
        let apps = [Activity { write: 9.0 * m, other: m, read: 0.0 }, Activity { read: 2.0 * m, other: m, write: 0.0 }];
        let v = split_traffic(10.0 * m, 3.0 * m, &apps);
        assert!(v[0].0 > v[1].0 && v[1].1 > v[0].1);
        assert!((v.iter().map(|x| x.0).sum::<f64>() - 10.0 * m).abs() < 1.0 && (v.iter().map(|x| x.1).sum::<f64>() - 3.0 * m).abs() < 1.0);
        assert_eq!(split_traffic(m, m, &[Activity::default()]), [(0.0, 0.0)]);
    }
}
