//! One-time silent Admin Helper via Windows Task Scheduler (`SmooveAdminHelper`).
//!
//! Keeps Smoove's UI at Medium integrity (so native Windows Explorer drag-and-drop always works)
//! while executing strictly allowlisted elevated operations (QoS policies with re-validated
//! deny-list, SmooveDrop Private Firewall rule, and optional Android USB driver install) with
//! zero future UAC prompts and zero flashing console windows.
use crate::system_tools;
use crate::util::data_dir;
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const TASK_NAME: &str = "SmooveAdminHelper";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const REQ_FILE: &str = "admin-req.json";
const RES_FILE: &str = "admin-res.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AdminRequest {
    /// Apply or remove a Windows `ActiveStore` outbound QoS throttle policy (`bps == 0` removes).
    /// Deny-list is ALWAYS re-validated inside the elevated process.
    UpsertQos { policy_name: String, app_path: String, bps: u64 },
    /// Remove all `SmooveQoS_*` policies from `ActiveStore`.
    ClearAllSmooveQos,
    /// Ensure Private-network inbound TCP + UDP Windows Defender Firewall rules for SmooveDrop.
    EnsureLanShareFirewall { exe_path: String, port: u16 },
    /// Ensure Private + Public inbound TCP + UDP Windows Defender Firewall rules for SmooveDrop (when user's home Wi-Fi is set to Public).
    EnsureLanShareFirewallAll { exe_path: String, port: u16 },
    /// Install an `.inf` Android USB driver silently via `pnputil.exe`.
    InstallUsbDriver { inf_path: String },
    /// Run privately downloaded Bulk Crap Uninstaller (`BCU-console.exe`) for clean leftover removal.
    RunBcuUninstall { bcu_console: String, target: String },
    /// Install or remove a validated WireGuard VPN tunnel service (`file == ""` disconnects Smoove tunnels).
    RunTunnel { file: String },
    /// Start the elevated NVIDIA/system fan control worker for `parent` PID.
    StartFans { parent: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminResponse {
    pub ok: bool,
    pub message: String,
}

fn req_path() -> PathBuf {
    data_dir().join(REQ_FILE)
}

fn res_path() -> PathBuf {
    data_dir().join(RES_FILE)
}

fn hidden_cmd(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    c
}

fn norm_exe(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    s.strip_prefix(r"\\?\").unwrap_or(&s).trim().trim_matches('"').to_ascii_lowercase()
}

/// True when the Task Scheduler XML's `<Command>` points to `exe`.
pub fn xml_matches_exe(xml: &str, exe: &Path) -> bool {
    let Some(start) = xml.find("<Command>") else { return false };
    let rest = &xml[start + "<Command>".len()..];
    let Some(end) = rest.find("</Command>") else { return false };
    let cmd = rest[..end].trim().replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    norm_exe(Path::new(&cmd)) == norm_exe(exe)
}

/// True if `SmooveAdminHelper` is registered and points to `expected_exe` (or we are already elevated).
pub fn is_installed_for(expected_exe: &Path) -> bool {
    if system_tools::is_elevated() {
        return true;
    }
    let Ok(out) = hidden_cmd("schtasks.exe").args(["/Query", "/TN", TASK_NAME, "/XML"]).output() else { return false };
    if !out.status.success() {
        return false;
    }
    let xml = String::from_utf8_lossy(&out.stdout);
    xml_matches_exe(&xml, expected_exe)
}

/// True if the `SmooveAdminHelper` Scheduled Task is registered on this PC (and matches current exe when known).
/// Call once on startup / after install and cache the result — never poll in a timer.
pub fn is_installed() -> bool {
    if system_tools::is_elevated() {
        return true;
    }
    match std::env::current_exe() {
        Ok(me) => is_installed_for(&me),
        Err(_) => hidden_cmd("schtasks.exe").args(["/Query", "/TN", TASK_NAME]).output().is_ok_and(|o| o.status.success()),
    }
}

/// Launch the single one-time UAC prompt (`ShellExecuteW("runas")`) to register `SmooveAdminHelper`.
pub fn request_install_once(exe_path: &Path) -> Result<(), String> {
    let file = HSTRING::from(exe_path.as_os_str());
    let params = w!("--install-admin-helper");
    let h = unsafe { ShellExecuteW(None, w!("runas"), &file, params, None, SW_HIDE) };
    if (h.0 as isize) > 32 {
        Ok(())
    } else {
        Err("Elevation prompt was cancelled or blocked".into())
    }
}

/// Build the Windows Task Scheduler XML for `SmooveAdminHelper` (battery-friendly, interactive user, highest privileges).
pub fn task_xml(exe_path: &Path) -> String {
    let escaped = exe_path.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Smoove one-time silent elevated helper for QoS throttling and SmooveDrop firewall rules</Description>
  </RegistrationInfo>
  <Triggers />
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT1M</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{escaped}</Command>
      <Arguments>--elevated-task</Arguments>
    </Exec>
  </Actions>
</Task>"#
    )
}

/// Handle `smoove.exe --install-admin-helper` (runs elevated once).
pub fn handle_install_subcommand(target_exe: &Path, lan_port: u16) -> Result<(), String> {
    if !system_tools::is_elevated() {
        return Err("Not running with Administrator privileges".into());
    }
    let _ = std::fs::create_dir_all(data_dir());
    let xml = task_xml(target_exe);
    let tmp = std::env::temp_dir().join(format!("smoove-task-{}.xml", std::process::id()));
    let mut utf16 = vec![0xFFu8, 0xFEu8];
    for u in xml.encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&tmp, utf16).map_err(|e| e.to_string())?;
    let out = hidden_cmd("schtasks.exe").args(["/Create", "/TN", TASK_NAME, "/XML"]).arg(&tmp).arg("/F").output().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    // Pre-configure SmooveDrop Private Firewall rule right away while we have elevation.
    let exe_str = target_exe.to_string_lossy().into_owned();
    let _ = execute_elevated(&AdminRequest::EnsureLanShareFirewall { exe_path: exe_str, port: lan_port });
    Ok(())
}

/// Remove the `SmooveAdminHelper` scheduled task (used on uninstall or user toggle-off).
pub fn uninstall_task() -> Result<(), String> {
    let out = hidden_cmd("schtasks.exe").args(["/Delete", "/TN", TASK_NAME, "/F"]).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    // If not elevated and deletion requires admin, fail cleanly without popping unexpected UAC on silent uninstall paths.
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// Validate and execute a single allowlisted request directly in an elevated process.
pub fn execute_elevated(req: &AdminRequest) -> Result<String, String> {
    if !system_tools::is_elevated() {
        return Err("Administrator privileges required".into());
    }
    match req {
        AdminRequest::UpsertQos { policy_name, app_path, bps } => {
            if !policy_name.starts_with("SmooveQoS_") || policy_name.len() > 96 {
                return Err("Invalid Smoove QoS policy name".into());
            }
            // Mandatory deny-list re-validation inside elevated process.
            if let Some(reason) = smooth_core::qos::deny_reason(app_path) {
                return Err(reason.to_string());
            }
            system_tools::apply_qos_policy(policy_name, app_path, *bps)?;
            Ok(if *bps == 0 { "Throttle removed".into() } else { "Throttle applied".into() })
        }
        AdminRequest::ClearAllSmooveQos => {
            let script = "Get-NetQosPolicy -PolicyStore ActiveStore -ErrorAction SilentlyContinue | Where-Object { $_.Name -like 'SmooveQoS_*' } | Remove-NetQosPolicy -PolicyStore ActiveStore -Confirm:$false -ErrorAction SilentlyContinue";
            let out = hidden_cmd("powershell.exe").args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script]).output().map_err(|e| e.to_string())?;
            if out.status.success() {
                Ok("Cleared Smoove QoS policies".into())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
            }
        }
        AdminRequest::EnsureLanShareFirewall { exe_path, port } | AdminRequest::EnsureLanShareFirewallAll { exe_path, port } => {
            let all_profiles = matches!(req, AdminRequest::EnsureLanShareFirewallAll { .. });
            if *port < 1024 {
                return Err("Port must be >= 1024".into());
            }
            let lower = exe_path.to_ascii_lowercase();
            if !lower.ends_with("smoove.exe") {
                return Err("Firewall rule is restricted to smoove.exe".into());
            }
            let port_s = port.to_string();
            let profile_arg = if all_profiles { "profile=private,public" } else { "profile=private" };
            for (proto, name) in [("TCP", "SmooveDrop (TCP)"), ("UDP", "SmooveDrop (UDP)")] {
                let _ = hidden_cmd("netsh.exe").args(["advfirewall", "firewall", "delete", "rule", &format!("name={name}")]).output();
                let out = hidden_cmd("netsh.exe")
                    .args([
                        "advfirewall",
                        "firewall",
                        "add",
                        "rule",
                        &format!("name={name}"),
                        "dir=in",
                        "action=allow",
                        &format!("protocol={proto}"),
                        &format!("localport={port_s}"),
                        &format!("program={exe_path}"),
                        profile_arg,
                        "enable=yes",
                    ])
                    .output()
                    .map_err(|e| e.to_string())?;
                if !out.status.success() {
                    return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
                }
            }
            Ok(if all_profiles { format!("Firewall open on Private & Public networks (port {port})") } else { format!("Firewall open on Private network port {port}") })
        }
        AdminRequest::InstallUsbDriver { inf_path } => {
            let p = Path::new(inf_path);
            if !p.is_file() || !inf_path.to_ascii_lowercase().ends_with(".inf") {
                return Err("Driver .inf file not found".into());
            }
            let out = hidden_cmd("pnputil.exe").args(["/add-driver", inf_path, "/install"]).output().map_err(|e| e.to_string())?;
            if out.status.success() {
                Ok("Android USB driver installed".into())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
            }
        }
        AdminRequest::RunBcuUninstall { bcu_console, target } => {
            let p = Path::new(bcu_console);
            let low = bcu_console.to_ascii_lowercase();
            if !p.is_file() || !low.ends_with("bcu-console.exe") || !low.contains("\\smoove\\tools\\bcu\\") {
                return Err("Bulk Crap Uninstaller helper path is invalid".into());
            }
            if target.trim().is_empty() || target.len() > 260 {
                return Err("Invalid uninstall target".into());
            }
            let out = hidden_cmd(bcu_console).args(["uninstall", target.trim(), "/U", "/Q"]).output().map_err(|e| e.to_string())?;
            if out.status.success() {
                Ok("Deep uninstall completed".into())
            } else {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                Err(if !err.is_empty() {
                    err
                } else if !stdout.is_empty() {
                    stdout
                } else {
                    "BCU uninstall did not finish cleanly".into()
                })
            }
        }
        AdminRequest::RunTunnel { file } => {
            if crate::vpn::run_tunnel(file) {
                Ok(if file.is_empty() { "VPN tunnel disconnected".into() } else { "VPN tunnel connected".into() })
            } else {
                Err("WireGuard tunnel operation failed".into())
            }
        }
        AdminRequest::StartFans { parent } => {
            if *parent == 0 {
                return Err("Invalid parent process ID".into());
            }
            crate::fans::spawn_elevated_worker(*parent, &data_dir())?;
            Ok("Fan worker started".into())
        }
    }
}

/// Handle `smoove.exe --elevated-task`: execute pending `admin-req.json` silently and write `admin-res.json`.
pub fn handle_elevated_task() -> Result<(), String> {
    let rp = req_path();
    let raw = std::fs::read_to_string(&rp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&rp);
    let resp = match serde_json::from_str::<AdminRequest>(&raw) {
        Ok(req) => match execute_elevated(&req) {
            Ok(message) => AdminResponse { ok: true, message },
            Err(message) => AdminResponse { ok: false, message },
        },
        Err(e) => AdminResponse { ok: false, message: format!("Invalid admin request: {e}") },
    };
    if let Ok(json) = serde_json::to_string(&resp) {
        let _ = smooth_core::store::write_atomic(&res_path(), json.as_bytes());
    }
    Ok(())
}

/// Execute an allowlisted admin request silently (in-process if already elevated, otherwise via `SmooveAdminHelper`).
pub fn run_request(req: &AdminRequest) -> Result<String, String> {
    // Fast pre-validation before touching disk or Task Scheduler.
    if let AdminRequest::UpsertQos { app_path, .. } = req {
        if let Some(reason) = smooth_core::qos::deny_reason(app_path) {
            return Err(reason.to_string());
        }
    }
    if system_tools::is_elevated() {
        return execute_elevated(req);
    }
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::remove_file(res_path());
    let body = serde_json::to_string(req).map_err(|e| e.to_string())?;
    smooth_core::store::write_atomic(&req_path(), body.as_bytes()).map_err(|e| e.to_string())?;

    let out = hidden_cmd("schtasks.exe").args(["/Run", "/TN", TASK_NAME]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let _ = std::fs::remove_file(req_path());
        return Err("Admin Helper is not enabled yet. Click Enable Admin Helper once.".into());
    }

    let wait = match req {
        AdminRequest::RunTunnel { .. } | AdminRequest::RunBcuUninstall { .. } | AdminRequest::InstallUsbDriver { .. } => Duration::from_secs(40),
        _ => Duration::from_secs(6),
    };
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        if let Ok(raw) = std::fs::read_to_string(res_path()) {
            let _ = std::fs::remove_file(res_path());
            if let Ok(resp) = serde_json::from_str::<AdminResponse>(&raw) {
                return if resp.ok { Ok(resp.message) } else { Err(resp.message) };
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = std::fs::remove_file(req_path());
    Err("Admin Helper timed out".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_xml_is_battery_friendly_and_highest_privilege() {
        let exe = Path::new(r"C:\Users\demo\AppData\Local\Programs\Smoove\smoove.exe");
        let xml = task_xml(exe);
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<Arguments>--elevated-task</Arguments>"));
        assert!(xml.contains("smoove.exe"));
        assert!(xml_matches_exe(&xml, exe));
        assert!(!xml_matches_exe(&xml, Path::new(r"C:\Users\demo\Downloads\smoove.exe")));
    }

    #[test]
    fn request_serialization_and_deny_list_precheck() {
        let req = AdminRequest::UpsertQos { policy_name: "SmooveQoS_vgc".into(), app_path: r"C:\Program Files\Riot Vanguard\vgc.exe".into(), bps: 1_000_000 };
        let s = serde_json::to_string(&req).unwrap();
        let back: AdminRequest = serde_json::from_str(&s).unwrap();
        assert_eq!(back, req);
        assert!(run_request(&req).is_err(), "anti-cheat must be rejected immediately");
    }
}
