//! Event-driven detection of connected Bluetooth & USB game controllers (Xbox, PS5 DualSense,
//! PS4 DualShock 4, Nintendo Switch Pro) and their battery percentage via Windows PnP / DeviceInformation.
use std::collections::HashSet;
use windows::core::{Interface, HSTRING};
use windows::Devices::Enumeration::DeviceInformation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerKind {
    Xbox,
    Ps5DualSense,
    Ps4DualShock,
    SwitchPro,
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionKind {
    Bluetooth,
    Usb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControllerInfo {
    pub id: String,
    pub name: String,
    pub kind: ControllerKind,
    pub connection: ConnectionKind,
    pub battery: Option<u8>,
}

/// Classify a PnP/Bluetooth device name into a known controller family (returns `None` for non-controllers).
pub fn classify_controller(name: &str, id: &str) -> Option<(ControllerKind, ConnectionKind)> {
    let low = name.to_ascii_lowercase();
    let id_low = id.to_ascii_lowercase();
    let bt = id_low.contains("bthenum") || id_low.contains("bthle") || low.contains("bluetooth") || low.contains("wireless");
    let conn = if bt { ConnectionKind::Bluetooth } else { ConnectionKind::Usb };
    if low.contains("dualsense") || id_low.contains("vid_054c&pid_0ce6") || id_low.contains("vid_054c&pid_0df2") {
        Some((ControllerKind::Ps5DualSense, conn))
    } else if low.contains("dualshock") || low.contains("wireless controller") && id_low.contains("054c") {
        Some((ControllerKind::Ps4DualShock, conn))
    } else if low.contains("xbox") && (low.contains("controller") || low.contains("gamepad") || low.contains("wireless")) || id_low.contains("vid_045e&pid_0b1") || id_low.contains("vid_045e&pid_02fd")
    {
        Some((ControllerKind::Xbox, conn))
    } else if low.contains("pro controller") || id_low.contains("vid_057e&pid_2009") {
        Some((ControllerKind::SwitchPro, conn))
    } else if low.contains("gamepad") || low.contains("game controller") {
        Some((ControllerKind::Generic, conn))
    } else {
        None
    }
}

/// Query currently connected Bluetooth & USB controllers with battery % (when reported by Windows PnP).
/// Call on-demand (e.g. when Control Center opens or on device-change events) — never poll in a tight loop.
pub fn list_controllers() -> Vec<ControllerInfo> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let props: windows_collections::IIterable<HSTRING> =
        vec![HSTRING::from("System.Devices.Aep.IsConnected"), HSTRING::from("System.Devices.BatteryLifePercent"), HSTRING::from("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2")].into();
    let aqs = HSTRING::from("System.Devices.Aep.IsConnected:=System.StructuredQueryType.Boolean#True");
    let found = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&aqs, &props, windows::Devices::Enumeration::DeviceInformationKind::AssociationEndpoint)
        .ok()
        .and_then(|op| op.join().ok());
    let Some(list) = found else { return out };
    for dev in list {
        let name = dev.Name().map(|s| s.to_string()).unwrap_or_default();
        let id = dev.Id().map(|s| s.to_string()).unwrap_or_default();
        let Some((kind, connection)) = classify_controller(&name, &id) else { continue };
        let key = format!("{:?}|{}", kind, name.to_ascii_lowercase());
        if !seen.insert(key) {
            continue;
        }
        let battery = dev.Properties().ok().and_then(|map| {
            for k in ["System.Devices.BatteryLifePercent", "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2"] {
                if let Ok(val) = map.Lookup(&HSTRING::from(k)) {
                    if let Ok(n) = val.cast::<windows::Foundation::IReference<u8>>().and_then(|r| r.Value()) {
                        if n <= 100 {
                            return Some(n);
                        }
                    }
                    if let Ok(n) = val.cast::<windows::Foundation::IReference<i32>>().and_then(|r| r.Value()) {
                        if (0..=100).contains(&n) {
                            return Some(n as u8);
                        }
                    }
                }
            }
            None
        });
        out.push(ControllerInfo { id, name, kind, connection, battery });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_xbox_ps5_ps4_and_switch_controllers() {
        assert_eq!(classify_controller("Xbox Wireless Controller", "BTHENUM\\DEV_1234"), Some((ControllerKind::Xbox, ConnectionKind::Bluetooth)));
        assert_eq!(classify_controller("DualSense Wireless Controller", "BTHENUM\\VID_054C&PID_0CE6"), Some((ControllerKind::Ps5DualSense, ConnectionKind::Bluetooth)));
        assert_eq!(classify_controller("Pro Controller", "USB\\VID_057E&PID_2009"), Some((ControllerKind::SwitchPro, ConnectionKind::Usb)));
        assert_eq!(classify_controller("Logitech MX Master 3S", "BTHLE\\DEV_9999"), None);
    }
}
