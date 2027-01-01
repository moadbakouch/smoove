//! Phase 7 Windows system power tools:
//! - Admin privilege detection & on-demand UAC elevation
//! - Per-App QoS throttling (enforcing hardcoded strict deny-list)
//! - Anti-cheat-safe Fan Control / Thermal reader (zero WinRing0 / unsigned kernel drivers)
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// True if Smoove is currently running with Administrator privileges.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut elev as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

/// Apply or remove a Windows QoS outbound throttle policy for `app_path` (blocks deny-listed apps).
pub fn apply_qos_policy(policy_name: &str, app_path: &str, bps: u64) -> Result<(), String> {
    let script = smooth_core::qos::build_upsert_script(policy_name, app_path, bps)?;
    if !is_elevated() {
        return Err("Administrator privileges are required to modify Windows QoS policies".into());
    }
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}
