//! Battery, power modes and plans, screen brightness.
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
    pub minutes: Option<u32>,
}
pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128: no battery; 255: unknown.
    (s.BatteryFlag & 128 == 0 && s.BatteryFlag != 255 && s.BatteryLifePercent <= 100).then_some(Battery {
        percent: s.BatteryLifePercent,
        charging: s.BatteryFlag & 8 != 0,
        plugged: s.ACLineStatus == 1,
        saver: s.SystemStatusFlag == 1,
        minutes: (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime / 60),
    })
}

/// Amphetamine-style Keep Awake using native `SetThreadExecutionState` (zero polling, auto-clears on exit).
pub fn set_keep_awake(active: bool, keep_display: bool) {
    unsafe {
        let flags = if active {
            if keep_display {
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
            } else {
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED
            }
        } else {
            ES_CONTINUOUS
        };
        let _ = SetThreadExecutionState(flags);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Efficiency,
    Balanced,
    Performance,
}
/// Windows built-in "Balanced" power scheme GUID. Power mode overlays only take effect when this plan is active.
pub const BALANCED_PLAN: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;
const BALANCED_GUID: GUID = GUID::from_u128(BALANCED_PLAN);
const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BETTER: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f);
const BEST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    static LIB: std::sync::OnceLock<Option<isize>> = std::sync::OnceLock::new();
    let h = (*LIB.get_or_init(|| unsafe { LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(|m| m.0 as isize) }))?;
    unsafe { GetProcAddress(HMODULE(h as _), name) }
}
fn active_scheme() -> Option<GUID> {
    unsafe {
        let mut p = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p).is_ok() && !p.is_null() {
            let g = *p;
            let _ = LocalFree(Some(HLOCAL(p as _)));
            Some(g)
        } else {
            None
        }
    }
}
fn mode_from_overlay(g: GUID) -> Mode {
    match g {
        EFFICIENCY => Mode::Efficiency,
        BEST | BETTER => Mode::Performance,
        _ => Mode::Balanced,
    }
}
fn mode_for(active: Option<GUID>) -> Option<Mode> {
    // Windows only applies Power Mode overlays when the Balanced power plan is active.
    // On High performance / Power saver / Ultimate Performance / custom plans,
    // PowerGetEffectiveOverlayScheme returns GUID::zeroed(), which must NOT be shown as "Balanced".
    if active != Some(BALANCED_GUID) {
        return None;
    }
    unsafe {
        // Prefer PowerGetActualOverlayScheme so clicking a mode reflects the configured slider immediately;
        // fall back to PowerGetEffectiveOverlayScheme on older builds.
        for name in [s!("PowerGetActualOverlayScheme"), s!("PowerGetEffectiveOverlayScheme")] {
            if let Some(raw) = powrprof(name) {
                let f: unsafe extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(raw);
                let mut g = GUID::zeroed();
                if f(&mut g) == 0 {
                    return Some(mode_from_overlay(g));
                }
            }
        }
        None
    }
}
/// The slider in Windows' power settings. `None` when the current plan has no modes.
pub fn mode() -> Option<Mode> {
    mode_for(active_scheme())
}
fn set_mode(m: Mode) {
    unsafe {
        if active_scheme() != Some(BALANCED_GUID) {
            let _ = PowerSetActiveScheme(None, Some(&BALANCED_GUID));
        }
        let Some(f) = powrprof(s!("PowerSetActiveOverlayScheme")) else { return };
        // The id is passed by value; on 64-bit Windows that means a pointer to a copy.
        let f: unsafe extern "system" fn(GUID) -> u32 = std::mem::transmute(f);
        let _ = f(match m {
            Mode::Efficiency => EFFICIENCY,
            Mode::Balanced => GUID::zeroed(),
            Mode::Performance => BEST,
        });
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: u128,
    pub name: String,
    pub active: bool,
}
fn dedupe_plans(raw: Vec<Plan>) -> Vec<Plan> {
    let mut out: Vec<Plan> = Vec::with_capacity(raw.len());
    for p in raw {
        if p.name.trim().is_empty() || out.iter().any(|e| e.id == p.id) {
            continue;
        }
        out.push(p);
    }
    out
}
fn plans_for(active: Option<GUID>) -> Vec<Plan> {
    let active = active.unwrap_or_else(GUID::zeroed);
    unsafe {
        let mut out = vec![];
        for i in 0.. {
            let (mut g, mut n) = (GUID::zeroed(), 16u32);
            if PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut _ as _), &mut n).is_err() {
                break;
            }
            let (mut b, mut n) = ([0u16; 256], 512u32);
            if PowerReadFriendlyName(None, Some(&g), None, None, Some(b.as_mut_ptr() as _), &mut n).is_ok() {
                out.push(Plan { id: g.to_u128(), name: crate::util::text(&b), active: g == active });
            }
        }
        dedupe_plans(out)
    }
}
pub fn plans() -> Vec<Plan> {
    plans_for(active_scheme())
}
fn set_plan(id: u128) {
    let _ = unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(id))) };
}

#[derive(Clone, Copy, Debug)]
pub enum Pick {
    Refresh(u64),
    Mode(u64, Mode),
    Plan(u64, u128),
}
/// Sets and tells the mode and the plans away from the interface: Windows takes ~125-300 ms to switch plans.
/// Coalesces rapid clicks and tags each reply with the highest generation applied so stale refreshes never snap back.
pub fn schemes(post: Post<(u64, Option<Mode>, Vec<Plan>)>) -> Sender<Pick> {
    let (tx, rx) = channel::<Pick>();
    crate::util::thread("schemes", move || {
        let mut next = rx.recv().ok();
        while let Some(first) = next {
            let mut gen_id = 0u64;
            let mut pending_plan: Option<u128> = None;
            let mut pending_mode: Option<Mode> = None;
            for p in std::iter::once(first).chain(rx.try_iter()) {
                match p {
                    Pick::Refresh(g) => gen_id = gen_id.max(g),
                    Pick::Mode(g, m) => {
                        gen_id = gen_id.max(g);
                        pending_mode = Some(m);
                    }
                    Pick::Plan(g, id) => {
                        gen_id = gen_id.max(g);
                        pending_plan = Some(id);
                        // Switching plans supersedes any earlier queued mode click.
                        pending_mode = None;
                    }
                }
            }
            if let Some(id) = pending_plan {
                set_plan(id);
            }
            if let Some(m) = pending_mode {
                set_mode(m);
            }
            let active = active_scheme();
            let now = (gen_id, mode_for(active), plans_for(active));
            // What was picked meanwhile makes this answer an old one.
            next = rx.try_recv().ok();
            if next.is_none() {
                post(now);
                next = rx.recv().ok();
            }
        }
    });
    tx
}

/// One screen whose brightness can be changed, 0–1.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub monitor: isize,
    pub level: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Refresh,
    Set(isize, f32),
}

const QUERY: u32 = 0x23_0498;
const SET: u32 = 0x23_049C;
/// The laptop's own panel.
fn panel(set: Option<f32>) -> Option<f32> {
    unsafe {
        let h = CreateFileW(w!(r"\\.\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let mut n = 0u32;
        let r = if let Some(v) = set {
            let b = [3u8, (v * 100.0).round() as u8, (v * 100.0).round() as u8];
            DeviceIoControl(h, SET, Some(b.as_ptr() as _), 3, None, 0, Some(&mut n), None).ok().map(|_| v)
        } else {
            let mut b = [0u8; 3];
            DeviceIoControl(h, QUERY, None, 0, Some(b.as_mut_ptr() as _), 3, Some(&mut n), None).ok().filter(|_| n == 3).map(|_| if b[0] == 1 { b[1] } else { b[2] } as f32 / 100.0)
        };
        let _ = CloseHandle(h);
        r
    }
}
/// A monitor on a cable, through DDC/CI. Each call takes tens of milliseconds.
fn external(m: isize, set: Option<f32>) -> Option<f32> {
    unsafe {
        let m = HMONITOR(m as _);
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut v).ok()?;
        let mut out = None;
        for p in &v {
            let h = p.hPhysicalMonitor;
            let (mut lo, mut now, mut hi) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut lo, &mut now, &mut hi) != 0 && hi > lo {
                out = Some((now.saturating_sub(lo)) as f32 / (hi - lo) as f32);
                if let Some(x) = set {
                    SetMonitorBrightness(h, lo + ((hi - lo) as f32 * x).round() as u32);
                    out = set;
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        out
    }
}

/// Is a screen wired into the computer itself, going by how Windows says it is connected?
fn built_in(t: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> bool {
    [DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED].contains(&t)
}
/// The names (`\\.\DISPLAY1`) of the screens in use that are built in. `None` when Windows does not say.
fn built_in_names() -> Option<Vec<String>> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize]);
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
        paths.truncate(np as usize);
        let mut out = vec![];
        for p in paths.iter().filter(|p| built_in(p.targetInfo.outputTechnology)) {
            let mut n = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            n.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            n.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            n.header.adapterId = p.sourceInfo.adapterId;
            n.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut n.header) == 0 {
                out.push(crate::util::text(&n.viewGdiDeviceName));
            }
        }
        Some(out)
    }
}
/// The monitor that is the laptop's own panel. It need not be the main one: with a big screen on the desk it seldom is.
fn own_panel(all: &[crate::util::Monitor], names: Option<&[String]>) -> Option<isize> {
    match names {
        Some(n) => all.iter().find(|m| n.contains(&m.name)).map(|m| m.id),
        None => all.iter().find(|m| m.primary || all.len() == 1).map(|m| m.id),
    }
}

/// Windows counts the brightness of ordinary content on an HDR screen in thousandths of 80 nits.
/// Its own slider has a hundred steps, from 80 to 480 nits.
const DIMMEST: u32 = 1000;
const STEP: u32 = 50;
fn level_of(white: u32) -> f32 {
    (white.saturating_sub(DIMMEST) as f32 / STEP as f32 / 100.0).min(1.0)
}
fn white_of(level: f32) -> u32 {
    DIMMEST + STEP * (level.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2`, which tells HDR from a wide range of colours.
#[repr(C)]
struct ColorInfo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    encoding: u32,
    bits: u32,
    mode: u32,
}
#[repr(C)]
struct SetWhite {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    white: u32,
    last: u8,
}
const COLOR_INFO: i32 = 15;
const HDR: u32 = 2;
/// Not documented, though Twinkle Tray uses it too. So the answer is always checked.
const SET_WHITE: i32 = 0xFFFF_FFEE_u32 as i32;
static REFUSED: AtomicBool = AtomicBool::new(false);

fn header<T>(kind: i32, t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(kind), size: size_of::<T>() as u32, adapterId: t.adapterId, id: t.id }
}
/// Whether a target shows HDR right now. Versions of Windows without the newer question only know "advanced colour".
fn shows_hdr(t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> bool {
    unsafe {
        let mut c = ColorInfo { header: header::<ColorInfo>(COLOR_INFO, t), flags: 0, encoding: 0, bits: 0, mode: 0 };
        if DisplayConfigGetDeviceInfo(&mut c.header) == 0 {
            return c.mode == HDR;
        }
        let kind = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO.0;
        let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO { header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(kind, t), ..Default::default() };
        DisplayConfigGetDeviceInfo(&mut c.header) == 0 && c.Anonymous.value & 2 != 0
    }
}
/// The targets behind a screen on a cable that shows HDR; more than one when it is duplicated.
fn hdr_targets(m: isize) -> Vec<DISPLAYCONFIG_PATH_TARGET_INFO> {
    let Some(screen) = crate::util::monitors().into_iter().find(|s| s.id == m) else { return vec![] };
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut k) != ERROR_SUCCESS {
            return vec![];
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return vec![];
        }
        paths.truncate(n as usize);
        let here = |p: &DISPLAYCONFIG_PATH_INFO| {
            let header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header, ..Default::default() };
            DisplayConfigGetDeviceInfo(&mut s.header) == 0 && crate::util::text(&s.viewGdiDeviceName) == screen.name
        };
        // The panel of a laptop keeps its own brightness, with HDR too.
        paths.iter().filter(|p| here(p)).map(|p| p.targetInfo).filter(|t| !built_in(t.outputTechnology) && shows_hdr(t)).collect()
    }
}
/// A screen that shows HDR. Some of them take a brightness over the cable and then do nothing with it, so
/// this is the one Windows has for ordinary content, as in Settings → Display → HDR.
fn hdr(m: isize, set: Option<f32>) -> Option<f32> {
    if REFUSED.load(Ordering::Relaxed) {
        return None;
    }
    let mut out = None;
    for t in hdr_targets(m) {
        unsafe {
            if let Some(v) = set {
                let s = SetWhite { header: header::<SetWhite>(SET_WHITE, &t), white: white_of(v), last: 1 };
                let code = DisplayConfigSetDeviceInfo(&s.header);
                if code != 0 {
                    // Only latch REFUSED permanently when Windows explicitly reports ERROR_NOT_SUPPORTED (50);
                    // transient wake/HDR/mode-switch errors must not disable HDR brightness until restart.
                    if code == 50 {
                        REFUSED.store(true, Ordering::Relaxed);
                    }
                    return None;
                }
                out = set;
            } else {
                let kind = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL.0;
                let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL { header: header::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(kind, &t), ..Default::default() };
                if DisplayConfigGetDeviceInfo(&mut w.header) == 0 {
                    out = Some(level_of(w.SDRWhiteLevel));
                }
            }
        }
    }
    out
}

/// The laptop panel is asked as such first; everything else only by way of its own cable, never by way of the panel.
fn level(m: isize, own: Option<isize>, set: Option<f32>) -> Option<f32> {
    (own == Some(m)).then(|| panel(set)).flatten().or_else(|| hdr(m, set)).or_else(|| external(m, set))
}

pub fn brightness(post: Post<Vec<Screen>>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    crate::util::thread("brightness", move || {
        let mut screens: Vec<Screen> = vec![];
        let own = |all: &[crate::util::Monitor]| own_panel(all, built_in_names().as_deref());
        while let Ok(first) = rx.recv() {
            // A dragged slider sends many values; only the last one for each screen matters.
            let (mut look, mut set) = (false, vec![]);
            for c in std::iter::once(first).chain(rx.try_iter()) {
                match c {
                    Cmd::Refresh => look = true,
                    Cmd::Set(m, v) => {
                        set.retain(|s: &(isize, f32)| s.0 != m);
                        set.push((m, v.clamp(0.0, 1.0)));
                    }
                }
            }
            let mine = if set.is_empty() { None } else { own(&crate::util::monitors()) };
            for (m, v) in set {
                if level(m, mine, Some(v)).is_some() {
                    if let Some(s) = screens.iter_mut().find(|s| s.monitor == m) {
                        s.level = v;
                    }
                }
            }
            if look {
                let all = crate::util::monitors();
                let mine = own(&all);
                screens = all.iter().filter_map(|m| level(m.id, mine, None).map(|level| Screen { monitor: m.id, level })).collect();
                post(screens.clone());
            }
        }
    });
    tx
}

const NIGHT_LIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
const NIGHT_LIGHT_PREFIX: [u8; 10] = [0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06];
const NIGHT_LIGHT_MID: [u8; 3] = [0x2A, 0x2B, 0x0E];
const NIGHT_LIGHT_INNER: [u8; 4] = [0x43, 0x42, 0x01, 0x00];

fn decode_leb128(data: &[u8]) -> Option<(u64, usize)> {
    let (mut val, mut shift) = (0u64, 0u32);
    for (i, &b) in data.iter().take(10).enumerate() {
        val |= u64::from(b & 0x7F).checked_shl(shift)?;
        if b & 0x80 == 0 {
            return Some((val, i + 1));
        }
        shift += 7;
    }
    None
}

fn encode_leb128(mut val: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        if val == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

struct NightLightLayout {
    ts: u64,
    len_idx: usize,
    flag_idx: usize,
    is_on: bool,
}

fn parse_night_light(data: &[u8]) -> Option<NightLightLayout> {
    if data.len() < 26 || data[..10] != NIGHT_LIGHT_PREFIX {
        return None;
    }
    let (ts, ts_len) = decode_leb128(&data[10..])?;
    let mid = 10 + ts_len;
    if mid + 8 > data.len() || data[mid..mid + 3] != NIGHT_LIGHT_MID || data[mid + 4..mid + 8] != NIGHT_LIGHT_INNER {
        return None;
    }
    let len_idx = mid + 3;
    let flag_idx = mid + 8;
    let is_on = data.get(flag_idx..flag_idx + 2) == Some(&[0x10, 0x00]);
    Some(NightLightLayout { ts, len_idx, flag_idx, is_on })
}

/// Pure decoder for Windows 10/11 Night Light CloudStore `Data` binary blob.
pub fn night_light_is_on(data: &[u8]) -> Option<bool> {
    parse_night_light(data).map(|l| l.is_on)
}

/// Pure encoder that flips the Windows 10/11 Night Light CloudStore `Data` blob to `on`
/// and advances the CloudStore LEB128 timestamp so Windows applies the change immediately.
pub fn night_light_toggle_bytes(data: &[u8], on: bool, now_unix: u64) -> Option<Vec<u8>> {
    let layout = parse_night_light(data)?;
    let new_len = match (layout.is_on, on) {
        (false, true) => data[layout.len_idx].checked_add(2)?,
        (true, false) => data[layout.len_idx].checked_sub(2)?,
        _ => data[layout.len_idx],
    };
    let new_ts = layout.ts.saturating_add(1).max(now_unix);
    let mut out = Vec::with_capacity(data.len() + 4);
    out.extend_from_slice(&data[..10]);
    encode_leb128(new_ts, &mut out);
    out.extend_from_slice(&NIGHT_LIGHT_MID);
    out.push(new_len);
    out.extend_from_slice(&NIGHT_LIGHT_INNER);
    if on {
        out.extend_from_slice(&[0x10, 0x00]);
    }
    let tail_start = if layout.is_on { layout.flag_idx + 2 } else { layout.flag_idx };
    out.extend_from_slice(data.get(tail_start..)?);
    Some(out)
}

/// Current Windows Night Light state, or `None` if the CloudStore entry is absent/unrecognized.
pub fn night_light() -> Option<bool> {
    let data = crate::util::reg_bytes(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY, "Data")?;
    night_light_is_on(&data)
}

/// Directly toggles Windows Night Light via its CloudStore state key without opening Settings.
/// Returns `false` if the registry format is missing or unexpected so the caller can fall back.
pub fn set_night_light(on: bool) -> bool {
    let Some(data) = crate::util::reg_bytes(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY, "Data") else {
        return false;
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let Some(next) = night_light_toggle_bytes(&data, on, now) else {
        return false;
    };
    crate::util::reg_set_bytes(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY, "Data", &next).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(id: isize, name: &str, primary: bool) -> crate::util::Monitor {
        crate::util::Monitor { id, name: name.into(), x: 0, y: 0, w: 1920, h: 1200, scale: 1.0, primary }
    }
    #[test]
    fn the_laptop_panel_need_not_be_the_main_screen() {
        let desk = [screen(1, "D2", true), screen(2, "D1", false)];
        assert_eq!(own_panel(&desk, Some(&["D1".to_string()])), Some(2));
        assert_eq!(own_panel(&desk, Some(&[])), None, "lid shut, or a desktop computer");
        assert_eq!(own_panel(&desk, None), Some(1));
        assert_eq!(own_panel(&desk[1..], None), Some(2));
    }
    #[test]
    fn brightness_of_an_hdr_screen_is_that_of_the_windows_slider() {
        assert_eq!((level_of(1000), level_of(3500), level_of(6000)), (0.0, 0.5, 1.0));
        assert_eq!((white_of(0.0), white_of(0.5), white_of(1.0)), (1000, 3500, 6000));
        assert_eq!((level_of(0), level_of(9000), white_of(-1.0), white_of(2.0)), (0.0, 1.0, 1000, 6000));
        for n in 0..=100 {
            assert_eq!(white_of(level_of(1000 + 50 * n)), 1000 + 50 * n);
        }
    }
    #[test]
    fn structures_have_the_size_windows_expects() {
        assert_eq!((size_of::<ColorInfo>(), size_of::<SetWhite>()), (36, 28));
    }
    #[test]
    fn power_plan_dedupes_and_overlay_only_applies_to_balanced() {
        assert_eq!(GUID::from_u128(BALANCED_PLAN).to_u128(), BALANCED_PLAN);
        let custom = GUID::from_u128(0xaa482549_9d94_4c46_89ce_731329507509);
        assert_eq!(mode_for(Some(custom)), None, "non-Balanced plans must not fake a Balanced overlay mode");
        assert_eq!(mode_for(None), None);
        assert_eq!(mode_from_overlay(EFFICIENCY), Mode::Efficiency);
        assert_eq!(mode_from_overlay(BEST), Mode::Performance);
        assert_eq!(mode_from_overlay(GUID::zeroed()), Mode::Balanced);
        let raw = vec![
            Plan { id: BALANCED_PLAN, name: "Balanced".into(), active: false },
            Plan { id: custom.to_u128(), name: "Ultimate Performance".into(), active: true },
            Plan { id: custom.to_u128(), name: "Ultimate Performance".into(), active: true },
            Plan { id: 42, name: "   ".into(), active: false },
        ];
        let deduped = dedupe_plans(raw);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[1].name, "Ultimate Performance");
    }
    #[test]
    fn night_light_blob_roundtrips_cleanly_and_advances_timestamp() {
        // Real Windows 11 CloudStore Night Light OFF blob (41 bytes).
        let off: [u8; 41] = [
            0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0xA8, 0xEB, 0xCF, 0xD9, 0x06, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xF1, 0xE8, 0xF5,
            0xEB, 0xEB, 0xF7, 0xE5, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(night_light_is_on(&off), Some(false));

        let on_blob = night_light_toggle_bytes(&off, true, 1_798_567_400).unwrap();
        assert_eq!(on_blob.len(), 43);
        assert_eq!(on_blob[18], 0x15);
        assert_eq!(&on_blob[23..25], &[0x10, 0x00]);
        assert_eq!(night_light_is_on(&on_blob), Some(true));
        let ts_on = parse_night_light(&on_blob).unwrap().ts;
        assert!(ts_on >= 1_798_567_400);

        let off_again = night_light_toggle_bytes(&on_blob, false, 1_798_567_400).unwrap();
        assert_eq!(off_again.len(), 41);
        assert_eq!(off_again[18], 0x13);
        assert_eq!(night_light_is_on(&off_again), Some(false));
        assert_eq!(&off_again[19..], &off[19..]);
        assert!(parse_night_light(&off_again).unwrap().ts > ts_on, "timestamp must strictly advance even within the same second");

        // Corrupt or truncated blobs fail safely so the caller falls back to Settings.
        assert_eq!(night_light_is_on(&[]), None);
        assert_eq!(night_light_is_on(&off[..20]), None);
        assert_eq!(night_light_toggle_bytes(&[0u8; 41], true, 100), None);
    }
}
