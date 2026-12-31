//! Per-app Windows QoS network throttling policy builder with a hardcoded strict deny-list.
//! Blocks anti-cheat executables, games, Windows system processes, security sensors, and Smoove itself.

/// Minimum non-zero throttle rate (64 KB/s = 524,288 bps) so TLS handshakes never deadlock.
pub const MIN_BPS: u64 = 64 * 1024 * 8;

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
            "$e = Get-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -ErrorAction SilentlyContinue; if ($e) {{ Set-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -ThrottleRateActionBitsPerSecond {clamped} }} else {{ New-NetQosPolicy -Name '{safe_name}' -PolicyStore ActiveStore -AppPathNameMatchCondition '{exe_name}' -ThrottleRateActionBitsPerSecond {clamped} }}"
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
    }
}
