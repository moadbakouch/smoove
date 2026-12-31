//! Windows LAN File Sharing ("Beam" — LocalSend v2 UDP multicast discovery + port conflict guard).
use smooth_core::lanshare::{Announcement, LanShareCfg, Peer};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::str::FromStr;

/// Check whether `port` (default 53317) is available or already bound (e.g. by standalone LocalSend).
pub fn check_port_available(port: u16) -> Result<(), String> {
    match TcpListener::bind(("0.0.0.0", port)) {
        Ok(listener) => {
            drop(listener);
            Ok(())
        }
        Err(_) => Err(format!("Port {port} is already in use (another LocalSend app may be running). Change the LAN Share port in Settings.")),
    }
}

/// Broadcast a single LocalSend v2 multicast announcement on the LAN.
pub fn send_multicast_announce(cfg: &LanShareCfg) -> Result<(), String> {
    let mcast = Ipv4Addr::from_str(&cfg.multicast_addr).unwrap_or(Ipv4Addr::new(224, 0, 0, 167));
    let ann = Announcement::from_cfg(cfg, true);
    let payload = format!(
        "{{\"alias\":\"{}\",\"version\":\"{}\",\"deviceModel\":\"{}\",\"deviceType\":\"{}\",\"fingerprint\":\"{}\",\"port\":{},\"protocol\":\"{}\",\"download\":false,\"announce\":true}}",
        esc_json(&ann.alias),
        ann.version,
        esc_json(&ann.device_model),
        esc_json(&ann.device_type),
        esc_json(&ann.fingerprint),
        ann.port,
        ann.protocol
    );
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    sock.set_multicast_ttl_v4(4).ok();
    sock.send_to(payload.as_bytes(), SocketAddrV4::new(mcast, cfg.port)).map_err(|e| e.to_string())?;
    Ok(())
}

/// Parse a raw LocalSend v2 JSON announcement packet into a `Peer`.
pub fn parse_peer_announcement(json: &str, ip: &str) -> Option<Peer> {
    let alias = extract_json_str(json, "alias")?;
    let fingerprint = extract_json_str(json, "fingerprint")?;
    let device_model = extract_json_str(json, "deviceModel").unwrap_or_else(|| "Device".into());
    let device_type = extract_json_str(json, "deviceType").unwrap_or_else(|| "mobile".into());
    let https = extract_json_str(json, "protocol").is_some_and(|p| p.eq_ignore_ascii_case("https"));
    let port = extract_json_u16(json, "port").unwrap_or(smooth_core::lanshare::DEFAULT_PORT);
    Some(Peer { alias, device_model, device_type, fingerprint, ip: ip.into(), port, https })
}

fn esc_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = json[pos + needle.len()..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut esc = false;
    for ch in rest.chars() {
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

fn extract_json_u16(json: &str, key: &str) -> Option<u16> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = json[pos + needle.len()..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localsend_v2_peer_announcement() {
        let raw = r#"{"alias":"Pixel 9","version":"2.0","deviceModel":"Pixel 9","deviceType":"mobile","fingerprint":"abc123","port":53317,"protocol":"https","download":false,"announce":true}"#;
        let peer = parse_peer_announcement(raw, "192.168.1.42").unwrap();
        assert_eq!(peer.alias, "Pixel 9");
        assert_eq!(peer.port, 53317);
        assert!(peer.https);
        assert_eq!(peer.ip, "192.168.1.42");
    }
}
