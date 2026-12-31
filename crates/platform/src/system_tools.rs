//! Phase 7 Windows system power tools:
//! - Admin privilege detection & on-demand UAC elevation
//! - Per-App QoS throttling (enforcing hardcoded strict deny-list)
//! - Smart VPN status detection (event-driven, zero polling)
//! - Anti-cheat-safe Fan Control / Thermal reader (zero WinRing0 / unsigned kernel drivers)
//! - Laptop Precision Touchpad 3/4-finger swipe classifier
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnStatus {
    pub name: String,
    pub provider: String,
}

/// Classify a Windows network adapter description/name as an active VPN tunnel.
pub fn classify_vpn_adapter(name: &str, desc: &str) -> Option<String> {
    let s = format!("{} {}", name.to_ascii_lowercase(), desc.to_ascii_lowercase());
    for (needle, label) in [
        ("wireguard", "WireGuard"),
        ("tailscale", "Tailscale"),
        ("mullvad", "Mullvad VPN"),
        ("nordlynx", "NordVPN"),
        ("nordvpn", "NordVPN"),
        ("protonvpn", "Proton VPN"),
        ("cloudflare", "Cloudflare WARP"),
        ("warp", "Cloudflare WARP"),
        ("openvpn", "OpenVPN"),
        ("tap-windows", "OpenVPN"),
        ("wintun", "VPN Tunnel"),
        ("zerotier", "ZeroTier"),
        ("cisco anyconnect", "Cisco AnyConnect"),
        ("globalprotect", "GlobalProtect"),
        ("vpn", "VPN"),
    ] {
        if s.contains(needle) {
            return Some(label.into());
        }
    }
    None
}

/// Detect whether an active Windows VPN network tunnel adapter is currently connected (event-driven; never poll at rest).
pub fn detect_active_vpn() -> Option<VpnStatus> {
    use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

    let mut size = 16384u32;
    let mut buf = vec![0u8; size as usize];
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let res = unsafe { GetAdaptersAddresses(0, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
    if res != 0 {
        buf.resize(size as usize, 0);
        if unsafe { GetAdaptersAddresses(0, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) } != 0 {
            return None;
        }
    }
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        let adapter = unsafe { &*cur };
        if adapter.OperStatus == IfOperStatusUp {
            let name = unsafe { adapter.FriendlyName.to_string().unwrap_or_default() };
            let desc = unsafe { adapter.Description.to_string().unwrap_or_default() };
            if let Some(provider) = classify_vpn_adapter(&name, &desc) {
                return Some(VpnStatus { name, provider });
            }
        }
        cur = adapter.Next;
    }
    None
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureSwipe {
    Left,
    Right,
    Up,
    Down,
}

/// Classify a laptop precision touchpad 3- or 4-finger swipe delta `(dx, dy)` in normalized units.
pub fn classify_touchpad_swipe(dx: f32, dy: f32, fingers: u8) -> Option<(u8, GestureSwipe)> {
    if !(3..=4).contains(&fingers) {
        return None;
    }
    let threshold = 60.0;
    if dx.abs() < threshold && dy.abs() < threshold {
        return None;
    }
    let dir = if dx.abs() >= dy.abs() {
        if dx > 0.0 {
            GestureSwipe::Right
        } else {
            GestureSwipe::Left
        }
    } else if dy > 0.0 {
        GestureSwipe::Down
    } else {
        GestureSwipe::Up
    };
    Some((fingers, dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_vpn_adapters_and_touchpad_gestures() {
        assert_eq!(classify_vpn_adapter("Tailscale", "Tailscale Tunnel"), Some("Tailscale".into()));
        assert_eq!(classify_vpn_adapter("wg0", "WireGuard Tunnel"), Some("WireGuard".into()));
        assert_eq!(classify_vpn_adapter("Ethernet", "Realtek PCIe GbE"), None);
        assert_eq!(classify_touchpad_swipe(95.0, 12.0, 3), Some((3, GestureSwipe::Right)));
        assert_eq!(classify_touchpad_swipe(10.0, -80.0, 4), Some((4, GestureSwipe::Up)));
        assert_eq!(classify_touchpad_swipe(20.0, 15.0, 3), None);
        let mut fans = Vec::new();
        parse_lhm_fans(r#"{"Text":"CPU Fan","Value":"1420 RPM","Children":[{"Text":"GPU Fan","Value":"2100 RPM"}]}"#, &mut fans);
        assert_eq!(fans.len(), 2);
        assert_eq!(fans[0].name, "CPU Fan");
        assert_eq!(fans[0].rpm, Some(1420));
    }
}
