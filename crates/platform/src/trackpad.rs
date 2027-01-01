//! Fingers on a precision touchpad. Windows reports them only while there are some, so nothing runs at rest. It also keeps
//! Windows' own gestures with three and four fingers quiet, and gives them back.
use crate::match_win;
use crate::Post;
use smooth_core::gestures::{Event, Finger, GestureConfig, Watcher};
use smooth_core::match_win::{Part, RegTarget, RegValue};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, RwLock};
use windows::core::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What comes from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pad {
    Event(Event),
    /// So many fingers are down now. Only while somebody wants to see it.
    Fingers(u8),
}

const DIGITIZER: u16 = 0x0D;
const TOUCHPAD: u16 = 0x05;
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad";

static CONFIG: RwLock<Option<GestureConfig>> = RwLock::new(None);
/// Say how many fingers there are as well.
pub static SHOW: AtomicBool = AtomicBool::new(false);
static THREAD: Mutex<Option<Running>> = Mutex::new(None);
/// Counts up with every start, so that an old thread does not report any more.
static TURN: AtomicU32 = AtomicU32::new(0);
struct Running {
    thread: u32,
}

/// Where a finger is found in a report.
struct Slot {
    link: u16,
    x: (f32, f32),
    y: (f32, f32),
    confidence: bool,
}
struct Device {
    data: Vec<u64>,
    slots: Vec<Slot>,
    count: Option<u16>,
    /// A touchpad may need several reports for all fingers.
    parts: Vec<Finger>,
    missing: u32,
}
struct Reader {
    turn: u32,
    post: Post<Pad>,
    devices: HashMap<isize, Option<Device>>,
    watcher: Watcher,
    shown: u8,
}
thread_local!(static READER: RefCell<Option<Reader>> = const { RefCell::new(None) });

fn ok(s: NTSTATUS) -> bool {
    s == HIDP_STATUS_SUCCESS
}

/// A value from the report into millimetres: `(smallest, size of one step)`.
fn scale(c: &HIDP_VALUE_CAPS, whole: f32) -> (f32, f32) {
    let logical = (c.LogicalMax - c.LogicalMin) as f32;
    let physical = (c.PhysicalMax - c.PhysicalMin) as f32;
    if logical <= 0.0 {
        return (0.0, 0.0);
    }
    // The exponent is four bits with a sign.
    let exp = ((c.UnitsExp & 0xF) as i32 + 8) % 16 - 8;
    let unit = match c.Units & 0xF {
        1 => 10.0,
        3 => 25.4,
        _ => 0.0,
    };
    let size = physical * unit * 10f32.powi(exp);
    // Nonsense or nothing: as large as most of them are.
    let size = if (20.0..400.0).contains(&size) { size } else { whole };
    (c.LogicalMin as f32, size / logical)
}

impl Device {
    fn open(h: HANDLE) -> Option<Device> {
        unsafe {
            let mut len = 0u32;
            GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, None, &mut len);
            if len == 0 || len > 1 << 20 {
                return None;
            }
            let mut data = vec![0u64; (len as usize).div_ceil(8)];
            if GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, Some(data.as_mut_ptr().cast()), &mut len) == u32::MAX {
                return None;
            }
            let p = PHIDP_PREPARSED_DATA(data.as_ptr() as isize);
            let mut caps = HIDP_CAPS::default();
            if !ok(HidP_GetCaps(p, &mut caps)) || (caps.UsagePage, caps.Usage) != (DIGITIZER, TOUCHPAD) {
                return None;
            }
            let mut values = vec![HIDP_VALUE_CAPS::default(); caps.NumberInputValueCaps as usize];
            let mut n = caps.NumberInputValueCaps;
            if values.is_empty() || !ok(HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, p)) {
                return None;
            }
            values.truncate(n as usize);
            let mut buttons = vec![HIDP_BUTTON_CAPS::default(); caps.NumberInputButtonCaps as usize];
            let mut n = caps.NumberInputButtonCaps;
            if buttons.is_empty() || !ok(HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut n, p)) {
                buttons.clear();
            }
            buttons.truncate(n as usize);
            let usage = |v: &HIDP_VALUE_CAPS| if v.IsRange { v.Anonymous.Range.UsageMin } else { v.Anonymous.NotRange.Usage };
            let find = |link: u16, page: u16, u: u16| values.iter().find(|v| v.LinkCollection == link && v.UsagePage == page && usage(v) == u);
            let mut slots: Vec<Slot> = vec![];
            for id in values.iter().filter(|v| v.UsagePage == DIGITIZER && usage(v) == 0x51) {
                let link = id.LinkCollection;
                if let (Some(x), Some(y)) = (find(link, 1, 0x30), find(link, 1, 0x31)) {
                    let confidence = buttons.iter().any(|b| {
                        b.LinkCollection == link
                            && b.UsagePage == DIGITIZER
                            && if b.IsRange { (b.Anonymous.Range.UsageMin..=b.Anonymous.Range.UsageMax).contains(&0x47) } else { b.Anonymous.NotRange.Usage == 0x47 }
                    });
                    slots.push(Slot { link, x: scale(x, 105.0), y: scale(y, 65.0), confidence });
                }
            }
            let count = values.iter().find(|v| v.UsagePage == DIGITIZER && usage(v) == 0x54).map(|v| v.LinkCollection);
            (!slots.is_empty()).then_some(Device { data, slots, count, parts: vec![], missing: 0 })
        }
    }
    /// All fingers that are down, once the last part has come.
    fn read(&mut self, report: &mut [u8]) -> Option<Vec<Finger>> {
        let p = PHIDP_PREPARSED_DATA(self.data.as_ptr() as isize);
        let value = |link: u16, page: u16, usage: u16, report: &[u8]| unsafe {
            let mut v = 0u32;
            ok(HidP_GetUsageValue(HidP_Input, page, Some(link), usage, &mut v, p, report)).then_some(v)
        };
        let count = self.count.and_then(|l| value(l, DIGITIZER, 0x54, report)).unwrap_or(self.slots.len() as u32);
        // The first part says how many there are, the others say none.
        if count > 0 || self.missing == 0 {
            self.parts.clear();
            self.missing = count.min(16);
        }
        for s in &self.slots {
            if self.missing == 0 {
                break;
            }
            self.missing -= 1;
            let (Some(id), Some(x), Some(y)) = (value(s.link, DIGITIZER, 0x51, report), value(s.link, 1, 0x30, report), value(s.link, 1, 0x31, report)) else { continue };
            let mut on = [0u16; 16];
            let mut n = on.len() as u32;
            let known = unsafe { ok(HidP_GetUsages(HidP_Input, DIGITIZER, Some(s.link), on.as_mut_ptr(), &mut n, p, report)) };
            let on = &on[..if known { n.min(16) as usize } else { 0 }];
            // 0x42: it touches. 0x47: it is no palm.
            if on.contains(&0x42) {
                self.parts.push(Finger { id, x: (x as f32 - s.x.0) * s.x.1, y: (y as f32 - s.y.0) * s.y.1, sure: !s.confidence || on.contains(&0x47) });
            }
        }
        (self.missing == 0).then(|| std::mem::take(&mut self.parts))
    }
}

impl Reader {
    fn input(&mut self, l: LPARAM) {
        unsafe {
            let (h, head) = (HRAWINPUT(l.0 as _), size_of::<RAWINPUTHEADER>() as u32);
            let mut len = 0u32;
            GetRawInputData(h, RID_INPUT, None, &mut len, head);
            if len < head || len > 1 << 16 {
                return;
            }
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            if GetRawInputData(h, RID_INPUT, Some(buf.as_mut_ptr().cast()), &mut len, head) != len {
                return;
            }
            let raw = &*(buf.as_ptr() as *const RAWINPUT);
            if raw.header.dwType != RIM_TYPEHID.0 {
                return;
            }
            let (size, n) = (raw.data.hid.dwSizeHid as usize, raw.data.hid.dwCount as usize);
            let start = std::ptr::addr_of!(raw.data.hid.bRawData) as usize - buf.as_ptr() as usize;
            if size == 0 || n.checked_mul(size).and_then(|b| b.checked_add(start)).is_none_or(|end| end > len as usize) {
                return;
            }
            let at = GetMessageTime() as u32;
            let bytes = std::slice::from_raw_parts_mut((buf.as_mut_ptr() as *mut u8).add(start), n * size);
            let Some(device) = self.devices.entry(raw.header.hDevice.0 as isize).or_insert_with(|| Device::open(raw.header.hDevice)) else { return };
            let seen: Vec<Vec<Finger>> = bytes.chunks_exact_mut(size).filter_map(|r| device.read(r)).collect();
            for fingers in seen {
                self.see(&fingers, at);
            }
        }
    }
    fn see(&mut self, fingers: &[Finger], at: u32) {
        if self.turn != TURN.load(Relaxed) {
            return;
        }
        let event = match &*CONFIG.read().unwrap_or_else(|e| e.into_inner()) {
            Some(c) => self.watcher.see(fingers, at, c),
            None => None,
        };
        let n = fingers.len().min(9) as u8;
        if n != self.shown {
            self.shown = n;
            if SHOW.load(Relaxed) {
                (self.post)(Pad::Fingers(n));
            }
        }
        if let Some(e) = event {
            (self.post)(Pad::Event(e));
        }
    }
}

unsafe extern "system" fn window(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_INPUT {
        READER.with_borrow_mut(|r| {
            if let Some(r) = r {
                r.input(l);
            }
        });
    } else if m == WM_INPUT_DEVICE_CHANGE {
        READER.with_borrow_mut(|r| {
            if let Some(r) = r {
                r.devices.remove(&l.0);
                r.watcher = Watcher::default();
            }
        });
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn listen(h: HWND, on: bool) -> bool {
    let d = RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: if on { RIDEV_INPUTSINK | RIDEV_DEVNOTIFY } else { RIDEV_REMOVE }, hwndTarget: if on { h } else { HWND::default() } };
    unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32).is_ok() }
}

/// Is there a touchpad that tells where the fingers are?
pub fn present() -> bool {
    unsafe {
        let size = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut n = 0u32;
        GetRawInputDeviceList(None, &mut n, size);
        let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize + 8];
        n = list.len() as u32;
        let got = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, size);
        if got == u32::MAX {
            return false;
        }
        list.iter().take(got as usize).filter(|d| d.dwType == RIM_TYPEHID).any(|d| {
            let mut i = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
            let mut len = i.cbSize;
            let n = GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some((&raw mut i).cast()), &mut len);
            n != u32::MAX && n > 0 && (i.Anonymous.hid.usUsagePage, i.Anonymous.hid.usUsage) == (DIGITIZER, TOUCHPAD)
        })
    }
}

/// Listen with these settings, or take them over if it listens already.
pub fn start(c: GestureConfig, post: Post<Pad>) {
    *CONFIG.write().unwrap_or_else(|e| e.into_inner()) = Some(c.sane());
    let mut running = THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if running.is_some() {
        return;
    }
    let turn = TURN.fetch_add(1, Relaxed) + 1;
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("trackpad", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let class = w!("SmooveTrackpad");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
        let Ok(h) = CreateWindowExW(Default::default(), class, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hi.into()), None) else { return };
        READER.set(Some(Reader { turn, post, devices: HashMap::new(), watcher: Watcher::default(), shown: 0 }));
        if listen(h, true) {
            let _ = tx.send(GetCurrentThreadId());
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            // Somebody may have started it anew by now, and there is only one for the whole program.
            if turn == TURN.load(Relaxed) {
                listen(h, false);
            }
        }
        READER.set(None);
        let _ = DestroyWindow(h);
    });
    if let Ok(thread) = rx.recv_timeout(std::time::Duration::from_secs(2)) {
        *running = Some(Running { thread });
    }
}
pub fn stop() {
    if let Some(r) = THREAD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        unsafe {
            let _ = PostThreadMessageW(r.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    *CONFIG.write().unwrap_or_else(|e| e.into_inner()) = None;
}

fn windows_gestures() -> Vec<RegTarget> {
    ["ThreeFingerSlideEnabled", "FourFingerSlideEnabled", "ThreeFingerTapEnabled", "FourFingerTapEnabled"]
        .into_iter()
        .map(|n| RegTarget { key: KEY.into(), name: n.into(), now: RegValue::Dword(0) })
        .collect()
}
/// As it was last asked for: 1 on, 2 off.
static QUIET: AtomicU32 = AtomicU32::new(0);
/// The same as `quiet_windows`, as often as anybody likes and without waiting for it.
pub fn want_quiet(on: bool) {
    let want = if on { 1 } else { 2 };
    if QUIET.swap(want, Relaxed) != want {
        crate::util::thread("touchpad", || {
            static ONE: Mutex<()> = Mutex::new(());
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            // What counts is what is wanted once it is its turn.
            quiet_windows(QUIET.load(Relaxed) == 1);
        });
    }
}
/// Smoove leaves, and Windows gets its gestures back.
pub fn end() {
    QUIET.store(2, Relaxed);
    stop();
    quiet_windows(false);
}
/// Switch off what Windows does with three and four fingers, or give back what was there.
pub fn quiet_windows(on: bool) {
    if on {
        match_win::apply_part(Part::Trackpad, &windows_gestures());
    } else if match_win::is_part_active(Part::Trackpad) {
        match_win::undo_part(Part::Trackpad);
    } else {
        return;
    }
    let what = w!("PrecisionTouchPad");
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 300, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_come_out_in_millimetres() {
        let caps = |lo, hi, phys, exp, unit| HIDP_VALUE_CAPS { LogicalMin: lo, LogicalMax: hi, PhysicalMax: phys, UnitsExp: exp, Units: unit, ..Default::default() };
        // 10.5 cm in hundredths of a centimetre, 4.1 inches in hundredths, and one that says nothing.
        assert!((scale(&caps(0, 2100, 1050, 0xE, 0x11), 1.0).1 * 2100.0 - 105.0).abs() < 0.01);
        assert!((scale(&caps(0, 1000, 410, 0xE, 0x13), 1.0).1 * 1000.0 - 104.14).abs() < 0.01);
        assert!((scale(&caps(0, 1000, 0, 0, 0), 105.0).1 * 1000.0 - 105.0).abs() < 0.01);
        assert_eq!(scale(&caps(5, 5, 0, 0, 0), 105.0), (0.0, 0.0));
    }
    #[test]
    fn it_starts_and_stops_without_a_touchpad() {
        let _ = present();
        for _ in 0..3 {
            start(GestureConfig::default(), std::sync::Arc::new(|_| {}));
            stop();
        }
        assert!(THREAD.lock().unwrap().is_none());
    }
}
