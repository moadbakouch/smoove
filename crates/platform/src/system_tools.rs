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

#[derive(Clone, Debug, PartialEq)]
pub struct FanSensor {
    pub name: String,
    pub rpm: Option<u32>,
    pub temp_c: Option<f32>,
}

/// Read thermal/fan info safely without loading any unsigned kernel driver (`WinRing0` is NEVER used).
/// Checks optional local LibreHardwareMonitor / FanControl web server on `127.0.0.1:8085` if running.
pub fn read_safe_fan_sensors() -> Vec<FanSensor> {
    // Only queries localhost if user already runs LibreHardwareMonitor / FanControl web bridge.
    let mut out = Vec::new();
    if let Ok(mut stream) = std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], 8085)), std::time::Duration::from_millis(80)) {
        use std::io::{Read, Write};
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(150)));
        if stream.write_all(b"GET /data.json HTTP/1.0\r\nHost: localhost\r\n\r\n").is_ok() {
            let mut buf = String::new();
            let _ = stream.read_to_string(&mut buf);
            if let Some((_, body)) = buf.split_once("\r\n\r\n") {
                parse_lhm_fans(body, &mut out);
            }
        }
    }
    out
}

fn parse_lhm_fans(body: &str, out: &mut Vec<FanSensor>) {
    let mut rest = body;
    while let Some(pos) = rest.find("\"Text\"") {
        rest = &rest[pos + 6..];
        let Some(text) = next_json_str(rest) else { break };
        let window = &rest[..rest.len().min(320)];
        if let Some(vpos) = window.find("\"Value\"") {
            if let Some(val) = next_json_str(&window[vpos + 7..]) {
                if let Some(num) = val.strip_suffix(" RPM") {
                    if let Ok(rpm) = num.trim().replace(',', ".").parse::<f32>() {
                        out.push(FanSensor { name: text, rpm: Some(rpm.round() as u32), temp_c: None });
                    }
                }
            }
        }
    }
}

fn next_json_str(s: &str) -> Option<String> {
    let s = s.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut esc = false;
    for ch in s.chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fans_of_a_monitor_are_read() {
        let mut fans = Vec::new();
        parse_lhm_fans(r#"{"Text":"CPU Fan","Value":"1420 RPM","Children":[{"Text":"GPU Fan","Value":"2100 RPM"}]}"#, &mut fans);
        assert_eq!(fans.len(), 2);
        assert_eq!(fans[0].name, "CPU Fan");
        assert_eq!(fans[0].rpm, Some(1420));
    }
}
