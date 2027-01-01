//! Temperatures and fans, without any driver of Smoove: what the drivers of the graphics cards tell everybody, and what a
//! running LibreHardwareMonitor shares on this PC.
//!
//! Setting the speed of a fan happens in a program of its own (`smoove.exe --fans`), because Windows wants an administrator
//! for it. It gives every fan back when Smoove ends, however it ends, and a second one does the same should it end or hang
//! itself. The two have different file names, so that ending all programs of one name always leaves somebody.
use smooth_core::fans::{decide, monitor, Chip, Fan, Heat, Hold, Order, Plan, Reading};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL, HMODULE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileNameW, FindNextFileNameW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetExitCodeProcess, OpenEventW, OpenMutexW, OpenProcess, ReleaseMutex, ResetEvent, SetEvent, SetProcessShutdownParameters, TerminateProcess, WaitForMultipleObjects,
    WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

/// Said to the program with the fans whenever the plan changed.
const CHANGED: PCWSTR = w!("Local\\SmooveFansChanged");
/// Between two looks while a fan is being looked after.
const BEAT: u32 = 2000;
/// What a fan gets that does not go back to automatic: fast enough for anything, whoever looks after it then.
const SAFE: u8 = 75;
/// The driver did not take it.
pub const REFUSED: u32 = 3;
/// A fan stood still at the speed it was told.
pub const STALLED: u32 = 5;
/// A graphics card is in the plan, and this one is no administrator.
pub const NEEDS_ADMIN: u32 = 4;
const NV: &str = "nv:";

fn library(name: PCWSTR) -> Option<HMODULE> {
    // Only ever from the folder of Windows, where the drivers put them.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}
macro_rules! entry {
    ($lib:expr, $name:literal, $t:ty) => {
        unsafe { GetProcAddress($lib, PCSTR(concat!($name, "\0").as_ptr())).map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, $t>(f)) }
    };
}

type Dev = *mut c_void;
type Ask<T> = unsafe extern "C" fn(Dev, *mut T) -> c_int;
type AskOf<T> = unsafe extern "C" fn(Dev, c_uint, *mut T) -> c_int;
type AskText = unsafe extern "C" fn(Dev, *mut c_char, c_uint) -> c_int;
#[repr(C)]
struct Rpm {
    version: c_uint,
    fan: c_uint,
    speed: c_uint,
}
/// The cards of NVIDIA.
struct Nvidia {
    shut: unsafe extern "C" fn() -> c_int,
    cards: Vec<(Dev, String, String, u32, u8)>,
    temp: AskOf<c_uint>,
    speed: AskOf<c_uint>,
    rpm: Option<Ask<Rpm>>,
    set: Option<unsafe extern "C" fn(Dev, c_uint, c_uint) -> c_int>,
    free: Option<unsafe extern "C" fn(Dev, c_uint) -> c_int>,
    /// 0: the card decides by its heat. 1: somebody fixed the speed.
    policy: Option<AskOf<c_uint>>,
    set_policy: Option<unsafe extern "C" fn(Dev, c_uint, c_uint) -> c_int>,
    limit: Option<AskOf<c_uint>>,
}
impl Nvidia {
    fn open() -> Option<Self> {
        let l = library(w!("nvml.dll"))?;
        let init = entry!(l, "nvmlInit_v2", unsafe extern "C" fn() -> c_int)?;
        let shut = entry!(l, "nvmlShutdown", unsafe extern "C" fn() -> c_int)?;
        let count = entry!(l, "nvmlDeviceGetCount_v2", unsafe extern "C" fn(*mut c_uint) -> c_int)?;
        let get = entry!(l, "nvmlDeviceGetHandleByIndex_v2", unsafe extern "C" fn(c_uint, *mut Dev) -> c_int)?;
        let name = entry!(l, "nvmlDeviceGetName", AskText)?;
        let fans = entry!(l, "nvmlDeviceGetNumFans", Ask<c_uint>)?;
        let limits = entry!(l, "nvmlDeviceGetMinMaxFanSpeed", unsafe extern "C" fn(Dev, *mut c_uint, *mut c_uint) -> c_int);
        let (temp, speed) = (entry!(l, "nvmlDeviceGetTemperature", AskOf<c_uint>)?, entry!(l, "nvmlDeviceGetFanSpeed_v2", AskOf<c_uint>)?);
        if unsafe { init() } != 0 {
            return None;
        }
        let text = |f: AskText, d: Dev| {
            let mut b = [0 as c_char; 96];
            let ok = unsafe { f(d, b.as_mut_ptr(), b.len() as u32) } == 0;
            b[95] = 0;
            if ok {
                unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned()
            } else {
                String::new()
            }
        };
        let mut n = 0;
        unsafe { count(&mut n) };
        let cards = (0..n.min(8))
            .filter_map(|i| {
                let mut d = std::ptr::null_mut();
                if unsafe { get(i, &mut d) } != 0 {
                    return None;
                }
                let (mut k, mut min, mut max) = (0, 30, 100);
                unsafe { fans(d, &mut k) };
                if let Some(f) = limits {
                    unsafe { f(d, &mut min, &mut max) };
                }
                // Not by its serial number: that is nobody's business.
                let name = text(name, d).replace("NVIDIA ", "");
                Some((d, format!("{NV}{i}:{name}"), name, k.min(8), min.min(100) as u8))
            })
            .collect();
        let rpm = entry!(l, "nvmlDeviceGetFanSpeedRPM", Ask<Rpm>);
        let set = entry!(l, "nvmlDeviceSetFanSpeed_v2", unsafe extern "C" fn(Dev, c_uint, c_uint) -> c_int);
        let free = entry!(l, "nvmlDeviceSetDefaultFanSpeed_v2", unsafe extern "C" fn(Dev, c_uint) -> c_int);
        let policy = entry!(l, "nvmlDeviceGetFanControlPolicy_v2", AskOf<c_uint>);
        let set_policy = entry!(l, "nvmlDeviceSetFanControlPolicy", unsafe extern "C" fn(Dev, c_uint, c_uint) -> c_int);
        let limit = entry!(l, "nvmlDeviceGetTemperatureThreshold", AskOf<c_uint>);
        Some(Self { shut, cards, temp, speed, rpm, set, free, policy, set_policy, limit })
    }
    fn read(&self, out: &mut Reading) {
        for (d, id, name, fans, min) in &self.cards {
            let mut t = 0;
            let temp = (unsafe { (self.temp)(*d, 0, &mut t) } == 0).then_some(t as f32);
            if let Some(temp) = temp {
                out.heats.push(Heat { chip: Chip::Gpu, name: name.clone(), temp });
            }
            if *fans == 0 {
                continue;
            }
            let mut percent = None;
            let mut rpm = vec![];
            for i in 0..*fans {
                let mut p = 0;
                if unsafe { (self.speed)(*d, i, &mut p) } == 0 {
                    percent = percent.max(Some(p.min(100) as u8));
                }
                let mut r = Rpm { version: size_of::<Rpm>() as u32 | 1 << 24, fan: i, speed: 0 };
                if self.rpm.is_some_and(|f| unsafe { f(*d, &mut r) } == 0) {
                    rpm.push(r.speed);
                }
            }
            // The heat the card aims at under load.
            const AIM: c_uint = 5;
            let mut aim = 0;
            let target = self.limit.filter(|f| unsafe { f(*d, AIM, &mut aim) } == 0).map(|_| aim as f32).filter(|t| (60.0..=100.0).contains(t)).or(Some(83.0));
            // Giving it back has to be possible, or it is never taken.
            let obeys = self.set.is_some() && self.free.is_some();
            out.fans.push(Fan { id: id.clone(), name: name.clone(), rpm, percent, min: *min, temp, target, obeys, fixed: self.fixed(*d, *fans) });
        }
    }
    fn fixed(&self, d: Dev, fans: u32) -> bool {
        let mut p = 0;
        (0..fans).any(|i| self.policy.is_some_and(|f| unsafe { f(d, i, &mut p) } == 0 && p == 1))
    }
    /// All fans of a card turn together.
    fn order(&self, id: &str, o: Order) -> bool {
        let Some((d, _, _, n, _)) = self.cards.iter().find(|c| c.1 == id) else { return false };
        let all = |f: &dyn Fn(c_uint) -> c_int| (0..*n).fold(true, |ok, i| (f(i) == 0) & ok);
        match (o, self.set, self.free) {
            (Order::Percent(p), Some(f), _) => all(&|i| unsafe { f(*d, i, p as u32) }),
            (Order::Auto, _, Some(f)) => {
                let ok = all(&|i| unsafe { f(*d, i) });
                if let Some(f) = self.set_policy.filter(|_| self.fixed(*d, *n)) {
                    all(&|i| unsafe { f(*d, i, 0) });
                }
                // Not what it answered counts, but what it does now.
                if self.policy.is_some() {
                    !self.fixed(*d, *n)
                } else {
                    ok
                }
            }
            _ => false,
        }
    }
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe { (self.shut)() };
    }
}

#[repr(C)]
struct Sensors {
    size: c_int,
    all: [[c_int; 2]; 256],
}
/// The cards of AMD, and the graphics part of its processors. Smoove only reads them.
struct Amd {
    lib: *mut c_void,
    shut: unsafe extern "C" fn(*mut c_void) -> c_int,
    read: unsafe extern "C" fn(*mut c_void, c_int, *mut Sensors) -> c_int,
    /// `(number, is a card of its own)`
    parts: Vec<(c_int, bool)>,
}
unsafe extern "C" fn memory(n: c_int) -> *mut c_void {
    unsafe { windows::Win32::System::Com::CoTaskMemAlloc(n.max(0) as usize) }
}
impl Amd {
    const EDGE: usize = 8;
    const RPM: usize = 14;
    const PERCENT: usize = 15;
    const OUTER: usize = 29;
    const CORES: usize = 32;
    fn open() -> Option<Self> {
        let l = library(w!("atiadlxx.dll"))?;
        let make = entry!(l, "ADL2_Main_Control_Create", unsafe extern "C" fn(unsafe extern "C" fn(c_int) -> *mut c_void, c_int, *mut *mut c_void) -> c_int)?;
        let shut = entry!(l, "ADL2_Main_Control_Destroy", unsafe extern "C" fn(*mut c_void) -> c_int)?;
        let count = entry!(l, "ADL2_Adapter_NumberOfAdapters_Get", unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int)?;
        let read = entry!(l, "ADL2_New_QueryPMLogData_Get", unsafe extern "C" fn(*mut c_void, c_int, *mut Sensors) -> c_int)?;
        let mut lib = std::ptr::null_mut();
        if unsafe { make(memory, 1, &mut lib) } != 0 {
            return None;
        }
        let mut me = Self { lib, shut, read, parts: vec![] };
        let mut n = 0;
        unsafe { count(lib, &mut n) };
        // Each output of a card is listed as a card. One of each kind is enough.
        for i in 0..n.clamp(0, 64) {
            if let Some(s) = me.ask(i) {
                let own = s.all[Self::EDGE][0] != 0;
                if (own || s.all[Self::OUTER][0] != 0) && !me.parts.iter().any(|p| p.1 == own) {
                    me.parts.push((i, own));
                }
            }
        }
        (!me.parts.is_empty()).then_some(me)
    }
    fn ask(&self, i: c_int) -> Option<Box<Sensors>> {
        let mut s = Box::new(Sensors { size: size_of::<Sensors>() as c_int, all: [[0; 2]; 256] });
        (unsafe { (self.read)(self.lib, i, &mut *s) } == 0).then_some(s)
    }
    fn read(&self, out: &mut Reading) {
        for (i, own) in &self.parts {
            let Some(s) = self.ask(*i) else { continue };
            let get = |k: usize| (s.all[k][0] != 0).then_some(s.all[k][1]);
            let heat = |k: usize| get(k).filter(|t| (1..150).contains(t)).map(|t| t as f32);
            if *own {
                let temp = heat(Self::EDGE);
                if let Some(temp) = temp {
                    out.heats.push(Heat { chip: Chip::Gpu, name: "Radeon".into(), temp });
                }
                if let Some(r) = get(Self::RPM) {
                    out.fans.push(Fan {
                        id: format!("amd:{i}"),
                        name: "Radeon".into(),
                        rpm: vec![r.max(0) as u32],
                        percent: get(Self::PERCENT).map(|p| p.clamp(0, 100) as u8),
                        min: 0,
                        temp,
                        obeys: false,
                        ..Fan::default()
                    });
                }
            } else if let Some(temp) = heat(Self::CORES) {
                out.heats.push(Heat { chip: Chip::Cpu, name: String::new(), temp });
            } else if let Some(temp) = heat(Self::OUTER) {
                out.heats.push(Heat { chip: Chip::Outer, name: String::new(), temp });
            }
        }
    }
}
impl Drop for Amd {
    fn drop(&mut self) {
        unsafe { (self.shut)(self.lib) };
    }
}

/// Ask the LibreHardwareMonitor on this PC, if its web server runs.
fn ask_monitor(request: &str) -> Option<String> {
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], 8085));
    let mut s = std::net::TcpStream::connect_timeout(&at, Duration::from_millis(150)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(500))).ok()?;
    s.write_all(format!("{request} HTTP/1.0\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let (mut b, mut part, until) = (vec![], [0u8; 1 << 14], Instant::now() + Duration::from_secs(2));
    // Some versions leave the line open. What came until then counts. And whoever sends one byte a second stops nobody.
    while b.len() < 8 << 20 && Instant::now() < until {
        match s.read(&mut part) {
            Ok(n) if n > 0 => b.extend_from_slice(&part[..n]),
            _ => break,
        }
    }
    let t = String::from_utf8_lossy(&b).into_owned();
    let (head, body) = t.split_once("\r\n\r\n")?;
    head.lines().next()?.contains(" 200").then(|| body.to_string())
}
fn escaped(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub struct Sensor {
    nvidia: Option<Nvidia>,
    amd: Option<Amd>,
    monitor: bool,
    looked: Option<Instant>,
    /// The fans of the board that turned at some time. The other places have none.
    seen: HashSet<String>,
    /// How often in a row the cards did not answer, and when they were opened again.
    silent: u8,
    opened: Instant,
    /// The fans somebody wants something of.
    keep: HashSet<String>,
    /// What the monitor said last, and since when it is exactly that.
    said: (u64, Instant),
}
impl Sensor {
    pub fn open() -> Self {
        Self { nvidia: Nvidia::open(), amd: Amd::open(), monitor: false, looked: None, seen: HashSet::new(), silent: 0, opened: Instant::now(), keep: HashSet::new(), said: (0, Instant::now()) }
    }
    pub fn read(&mut self) -> Reading {
        let mut out = Reading::default();
        if let Some(n) = &self.nvidia {
            n.read(&mut out);
            self.silent = if out.heats.is_empty() && !n.cards.is_empty() { self.silent.saturating_add(1) } else { 0 };
        }
        // A new driver knows nothing of what the old one was asked.
        if self.silent >= 5 && self.opened.elapsed() > Duration::from_secs(20) {
            self.nvidia = None;
            self.nvidia = Nvidia::open();
            (self.silent, self.opened) = (if self.nvidia.is_some() { 0 } else { 5 }, Instant::now());
        }
        if let Some(a) = &self.amd {
            a.read(&mut out);
        }
        // While it is not there, looking for it now and then is enough.
        if self.monitor || self.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
            self.looked = Some(Instant::now());
            let text = ask_monitor("GET /data.json").unwrap_or_default();
            let sum = {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut h = DefaultHasher::new();
                text.hash(&mut h);
                h.finish()
            };
            if sum != self.said.0 {
                self.said = (sum, Instant::now());
            }
            let said = Some(monitor(&text)).filter(|r| *r != Reading::default());
            self.monitor = said.is_some();
            if let Some(mut r) = said {
                // Some number always moves. When none does, it stopped looking, and its temperatures are from another time.
                if self.said.1.elapsed() > STALE {
                    r.heats.clear();
                    r.fans.iter_mut().for_each(|f| f.temp = None);
                }
                // The heat of a card stays in the case, so the fans of the case follow whoever is hotter.
                let card = out.of(Chip::Gpu);
                for f in r.fans.iter_mut().filter(|f| !f.of_cpu()) {
                    f.temp = f.temp.map(|t| card.map_or(t, |c| t.max(c)));
                }
                // The real cores make the outer part of the processor uninteresting.
                if r.of(Chip::Cpu).is_some() {
                    out.heats.retain(|h| h.chip == Chip::Gpu);
                }
                out.heats.extend(r.heats);
                self.seen.extend(r.fans.iter().filter(|f| f.rpm.iter().any(|r| *r > 0)).map(|f| f.id.clone()));
                out.fans.extend(r.fans.into_iter().filter(|f| self.seen.contains(&f.id) || self.keep.contains(&f.id)));
            }
        }
        out
    }
    /// Back to automatic, or at least to a speed that harms nobody.
    fn give_back(&self, id: &str) -> bool {
        // The monitor says yes before it has done it. If that gets lost, this speed stays and not a slow one.
        if !id.starts_with(NV) {
            self.order(id, Order::Percent(SAFE));
        }
        if self.order(id, Order::Auto) || self.order(id, Order::Auto) {
            return true;
        }
        self.order(id, Order::Percent(SAFE));
        false
    }
    fn order(&self, id: &str, o: Order) -> bool {
        if id.starts_with(NV) {
            return self.nvidia.as_ref().is_some_and(|n| n.order(id, o));
        }
        let value = match o {
            Order::Auto => "null".to_string(),
            Order::Percent(p) => p.to_string(),
        };
        ask_monitor(&format!("POST /Sensor?action=Set&id={}&value={value}", escaped(id))).is_some_and(|s| !s.contains("fail"))
    }
}

/// How long the monitor may say exactly the same.
const STALE: Duration = Duration::from_secs(30);

/// The plan of Smoove, where the program with the fans reads it.
fn plan_file(dir: &Path) -> PathBuf {
    dir.join("fans.json")
}
/// What Smoove holds of it: the event it says changes with.
pub struct Line(HANDLE);
unsafe impl Send for Line {}
impl Line {
    pub fn open() -> Option<Self> {
        unsafe { CreateEventW(None, false, false, CHANGED) }.ok().map(Self)
    }
    pub fn plan(&self, p: &Plan) -> bool {
        let dir = crate::util::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let (file, new) = (plan_file(&dir), dir.join("fans.new"));
        let ok = serde_json::to_vec(p).is_ok_and(|v| std::fs::write(&new, v).is_ok()) && std::fs::rename(&new, &file).is_ok();
        ok && unsafe { SetEvent(self.0) }.is_ok()
    }
}
impl Drop for Line {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The name of the program with the fans: another one for the same file, which takes no room.
const HELPER: &str = "smoove-fans.exe";
fn helper(me: &Path) -> PathBuf {
    let it = me.with_file_name(HELPER);
    if it == me || links(me).contains(&it) {
        return it;
    }
    // From another version, or not there yet.
    let _ = std::fs::remove_file(&it);
    if std::fs::hard_link(me, &it).is_ok() {
        it
    } else {
        me.into()
    }
}
/// The other names of this file in the same folder, and its own.
fn links(file: &Path) -> Vec<PathBuf> {
    // `FindFirstFileNameW` always returns long NTFS names, while `file` may carry an 8.3 short path
    // (e.g. `C:\Users\RUNNER~1\...`). Canonicalize once so `same_folder` compares matching long names.
    let canon = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let mut out = vec![];
    let (mut buf, mut n) = ([0u16; 1024], 1024);
    unsafe {
        let Ok(h) = FindFirstFileNameW(&HSTRING::from(file.as_os_str()), 0, &mut n, PWSTR(buf.as_mut_ptr())) else { return out };
        loop {
            // They come without the drive.
            let link = PathBuf::from(String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1).min(buf.len())]));
            if let Some(name) = link.file_name().filter(|_| same_folder(&link, &canon)) {
                out.push(file.with_file_name(name));
            }
            n = buf.len() as u32;
            if FindNextFileNameW(h, &mut n, PWSTR(buf.as_mut_ptr())).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    out
}
/// `link` has no drive, `file` may have one.
fn same_folder(link: &Path, file: &Path) -> bool {
    let plain = |p: &Path| p.parent().map(|d| d.components().filter(|c| !matches!(c, Component::Prefix(_))).collect::<PathBuf>().to_string_lossy().to_lowercase());
    plain(link) == plain(file)
}
/// Before Smoove is removed, and when a new version came. One that still gives the fans back gets a moment.
pub fn forget_helper(exe: &Path, wait: Duration) {
    let (it, since) = (exe.with_file_name(HELPER), Instant::now());
    while it != exe && it.exists() && std::fs::remove_file(&it).is_err() && since.elapsed() < wait {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// How the one with the fans shows the other that it is still there.
struct Life {
    /// Set for as long as a fan is not on automatic.
    holds: HANDLE,
    /// Said at every look.
    beat: HANDLE,
}
impl Life {
    fn names(of: u32) -> [HSTRING; 2] {
        ["Holds", "Beat"].map(|n| HSTRING::from(format!("Local\\SmooveFans{n}-{of}")))
    }
    fn make() -> Option<Self> {
        let [holds, beat] = Self::names(std::process::id());
        unsafe { Some(Self { holds: CreateEventW(None, true, false, &holds).ok()?, beat: CreateEventW(None, false, false, &beat).ok()? }) }
    }
    fn find(of: u32) -> Option<Self> {
        let [holds, beat] = Self::names(of);
        unsafe { Some(Self { holds: OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &holds).ok()?, beat: OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &beat).ok()? }) }
    }
    /// Before the first fan is taken, and after the last one is back.
    fn say(&self, holds: bool) {
        unsafe {
            let _ = SetEvent(self.beat);
            let _ = if holds { SetEvent(self.holds) } else { ResetEvent(self.holds) };
        }
    }
}
/// Long enough for a driver that wakes up with the PC.
const HANGS: u32 = 15_000;

/// Cross-integrity mutex held by `--fans` while alive so Medium-integrity Smoove can wait for
/// an elevated worker started via `SmooveAdminHelper` without a second UAC prompt.
struct RunLock(HANDLE);
impl RunLock {
    fn name(parent: u32) -> HSTRING {
        HSTRING::from(format!("Local\\SmooveFansRun-{parent}"))
    }
    fn acquire(parent: u32) -> Option<Self> {
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            // Interactive user may synchronize; Medium integrity label lets non-elevated Smoove open & wait.
            let ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;0x00100001;;;IU)(A;;GA;;;SY)(A;;GA;;;BA)S:(ML;;NW;;;ME)"), SDDL_REVISION_1, &mut sd, None).is_ok();
            let sa = ok.then_some(SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() });
            let h = CreateMutexW(sa.as_ref().map(|s| s as *const _), true, &Self::name(parent)).ok();
            if ok && !sd.0.is_null() {
                let _ = LocalFree(Some(HLOCAL(sd.0)));
            }
            h.map(Self)
        }
    }
}
impl Drop for RunLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn exit_file(dir: &Path) -> PathBuf {
    dir.join("fans.exit")
}

/// Called from `--elevated-task` (`SmooveAdminHelper`) to start the long-lived elevated fan worker
/// detached from Task Scheduler's execution limit.
pub fn spawn_elevated_worker(parent: u32, dir: &Path) -> std::result::Result<(), String> {
    use std::os::windows::process::CommandExt;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = helper(&me);
    std::process::Command::new(exe)
        .args(["--fans", &parent.to_string(), &dir.to_string_lossy()])
        .creation_flags(0x0800_0000 | 0x0000_0200) // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Start the program with the fans and wait until it ends. `admin`: uses `SmooveAdminHelper` silently when installed,
/// falling back to a UAC prompt otherwise. `began` is called as soon as it runs. `None`: nobody allowed it.
pub fn work(admin: bool, began: impl FnOnce()) -> Option<u32> {
    let pid = std::process::id();
    let dir = crate::util::data_dir();
    if admin && crate::admin_helper::is_installed() {
        let _ = std::fs::remove_file(exit_file(&dir));
        if crate::admin_helper::run_request(&crate::admin_helper::AdminRequest::StartFans { parent: pid }).is_ok() {
            let since = Instant::now();
            let lock_name = RunLock::name(pid);
            let mut held = None;
            while since.elapsed() < Duration::from_secs(6) {
                if let Ok(h) = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &lock_name) } {
                    held = Some(h);
                    break;
                }
                if exit_file(&dir).is_file() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            if let Some(h) = held {
                began();
                let wait = unsafe { WaitForSingleObject(h, INFINITE) };
                unsafe {
                    let _ = ReleaseMutex(h);
                    let _ = CloseHandle(h);
                }
                let saved = std::fs::read_to_string(exit_file(&dir)).ok().and_then(|s| s.trim().parse::<u32>().ok());
                let _ = std::fs::remove_file(exit_file(&dir));
                return Some(saved.unwrap_or(if wait == WAIT_ABANDONED { 1 } else { 0 }));
            }
            if let Some(code) = std::fs::read_to_string(exit_file(&dir)).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
                let _ = std::fs::remove_file(exit_file(&dir));
                began();
                return Some(code);
            }
        }
    }
    let me = HSTRING::from(helper(&std::env::current_exe().ok()?).as_os_str());
    let args = HSTRING::from(format!("--fans {pid} \"{}\"", dir.display()));
    unsafe {
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: if admin { w!("runas") } else { w!("open") },
            lpFile: PCWSTR(me.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            ..Default::default()
        };
        ShellExecuteExW(&mut i).ok()?;
        began();
        WaitForSingleObject(i.hProcess, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(i.hProcess, &mut code);
        let _ = CloseHandle(i.hProcess);
        Some(code)
    }
}

/// `--fans <pid> <folder>`: turn the fans as the plan says, for as long as that Smoove runs.
pub fn run_worker(parent_pid: u32, dir: &str) -> u32 {
    let _run_lock = RunLock::acquire(parent_pid);
    let finish = |code: u32| {
        let _ = std::fs::write(exit_file(Path::new(dir)), code.to_string());
        code
    };
    let Ok(parent) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) }) else { return finish(1) };
    let Ok(changed) = (unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, CHANGED) }) else { return finish(1) };
    let Some(life) = Life::make() else { return finish(1) };
    let admin = crate::system_tools::is_elevated();
    unsafe {
        // When somebody logs off, the others end first.
        let _ = SetProcessShutdownParameters(0x100, 0);
    }
    // Before anything else: somebody has to be there to give the fans back.
    let Some(other) = Other::of_this() else { return finish(1) };
    if !other.start(dir) {
        return finish(1);
    }
    let mut sensor = Sensor::open();
    let (mut taken, mut freed, mut failed) = (HashMap::<String, Hold>::new(), HashSet::<String>::new(), HashMap::<String, u8>::new());
    // What was ordered, how often in a row something else was seen, and how often it stood still.
    let mut seen = HashMap::<String, (u8, u8, u8)>::new();
    let mut first = true;
    let code = loop {
        let round = Instant::now();
        let read = read_plan(dir);
        let broken = read.is_none();
        let plan = read.unwrap_or_default();
        if !admin && plan.admin {
            break NEEDS_ADMIN;
        }
        if !taken.is_empty() && !other.there() && !other.start(dir) {
            break REFUSED;
        }
        if !plan.rules.is_empty() || !taken.is_empty() || first {
            sensor.keep = plan.rules.iter().map(|r| r.id.clone()).chain(taken.keys().cloned()).collect();
            let now = sensor.read();
            let mut mine: Vec<String> = vec![];
            let mut still = false;
            for fan in &now.fans {
                let rule = plan.rule(&fan.id).filter(|r| admin || !r.id.starts_with(NV));
                // One that a Smoove before this one left behind.
                if first && admin && fan.fixed && fan.obeys && rule.is_none_or(|r| r.preset == Default::default()) {
                    sensor.give_back(&fan.id);
                }
                let Some(rule) = rule else { continue };
                let mut next = taken.get(&fan.id).copied().unwrap_or_default();
                match decide(rule, fan, plan.guard, &mut next) {
                    Order::Percent(p) => {
                        life.say(true);
                        let s = seen.entry(fan.id.clone()).or_insert((p, 0, 0));
                        // Cards only tell what they were told, so there is nothing to compare.
                        if fan.board() && taken.contains_key(&fan.id) {
                            s.1 = if fan.percent.is_some_and(|n| n.abs_diff(s.0) > 8) { s.1 + 1 } else { 0 };
                            s.2 = if fan.rpm.iter().all(|r| *r == 0) { s.2 + 1 } else { 0 };
                        }
                        if s.0.abs_diff(p) > 5 {
                            s.1 = 0;
                        }
                        s.0 = p;
                        still |= s.2 >= 8;
                        if s.1 > 0 && s.1.is_multiple_of(3) {
                            // The monitor only passes on what is new to it.
                            sensor.order(&fan.id, Order::Percent(if p == 100 { 99 } else { p + 1 }));
                        }
                        let lost = s.1 >= 12;
                        taken.insert(fan.id.clone(), next);
                        if sensor.order(&fan.id, Order::Percent(p)) && !lost {
                            failed.remove(&fan.id);
                            mine.push(fan.id.clone());
                        } else {
                            // It goes back at once, and is tried again the next time.
                            s.1 = 0;
                            *failed.entry(fan.id.clone()).or_default() += if lost { 5 } else { 1 };
                        }
                    }
                    // The monitor remembers what it was told, also from another day.
                    Order::Auto if !taken.contains_key(&fan.id) && fan.obeys && !fan.id.starts_with(NV) && !freed.contains(&fan.id) => {
                        if sensor.order(&fan.id, Order::Auto) {
                            freed.insert(fan.id.clone());
                        }
                    }
                    Order::Auto => {}
                }
            }
            first = false;
            if still {
                break STALLED;
            }
            if failed.values().any(|n| *n >= 5) {
                break REFUSED;
            }
            let back: Vec<String> = taken.keys().filter(|k| !mine.contains(k)).cloned().collect();
            for id in &back {
                if sensor.give_back(id) {
                    taken.remove(id);
                    seen.remove(id);
                }
            }
        }
        life.say(!taken.is_empty());
        // With nothing wanted, it sleeps until somebody wants something. A fan that is not there now may come back.
        let wanted = plan.rules.iter().any(|r| r.preset != Default::default());
        let wait = match (taken.is_empty(), wanted) {
            (false, _) => BEAT,
            _ if broken => BEAT,
            (true, true) => BEAT * 3,
            _ => INFINITE,
        };
        if unsafe { WaitForMultipleObjects(&[parent, changed], false, wait) } == WAIT_OBJECT_0 {
            break 0;
        }
        // Whoever calls without a pause does not keep it busy.
        std::thread::sleep(Duration::from_millis(150).saturating_sub(round.elapsed()));
    };
    for id in taken.keys() {
        sensor.give_back(id);
    }
    finish(code)
}
/// The other name of this very file, for the one that only waits for this one to end.
struct Other {
    /// This program. Whatever happens to its name, this stays the file that Windows allowed.
    this: std::fs::File,
    me: PathBuf,
}
impl Other {
    fn of_this() -> Option<Self> {
        let me = std::env::current_exe().ok()?;
        Some(Self { this: std::fs::File::open(&me).ok()?, me })
    }
    fn name(of: u32) -> HSTRING {
        HSTRING::from(format!("Local\\SmooveFansGuard-{of}"))
    }
    fn there(&self) -> bool {
        unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &Self::name(std::process::id())).map(|h| CloseHandle(h)).is_ok() }
    }
    /// The folder belongs to the user, so nobody may put another program there between looking and starting.
    fn start(&self, dir: &str) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        let helper = self.me.with_file_name(HELPER);
        let to = if self.me == helper { links(&self.me).into_iter().find(|l| *l != helper).unwrap_or(helper) } else { self.me.clone() };
        let Ok(held) = std::fs::OpenOptions::new().read(true).share_mode(1).open(&to) else { return false };
        if identity(&held).is_none() || identity(&held) != identity(&self.this) || !start_guard(&to, "--fans-guard", std::process::id(), dir) {
            return false;
        }
        // The first one starts a second and ends. It is held until that one is there.
        let since = Instant::now();
        while !self.there() {
            if since.elapsed() > Duration::from_secs(8) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}
/// The disk and the number of a file on it.
fn identity(f: &std::fs::File) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i) }.ok()?;
    Some((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
}
fn start_guard(exe: &Path, how: &str, of: u32, dir: &str) -> bool {
    use std::os::windows::process::CommandExt;
    // Without a window, and in a group of its own.
    std::process::Command::new(exe).args([how, &of.to_string(), dir]).creation_flags(0x0800_0000 | 0x0000_0200).spawn().is_ok()
}
/// `--fans-guard <pid> <folder>`: ends at once. The guard then belongs to nobody, and "End process tree" does not reach it.
pub fn detach_guard(of: u32, dir: &str) {
    if let Ok(me) = std::env::current_exe() {
        start_guard(&me, "--fans-watch", of, dir);
    }
}
/// `--fans-watch <pid> <folder>`: give back what that one may have had. Doing so twice changes nothing.
///
/// Neither of the two ever writes a file: they may be administrators, and the folders belong to everybody.
pub fn run_guard(of: u32, dir: &str) {
    unsafe {
        let _ = SetProcessShutdownParameters(0x100, 0);
        // It says that there is one, for as long as this runs.
        let _ = CreateEventW(None, true, false, &Other::name(of));
    }
    if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, of) } {
        unsafe {
            match Life::find(of) {
                // Asleep while it has no fan. With one, it has to show up again and again.
                Some(l) => {
                    while WaitForMultipleObjects(&[h, l.holds], false, INFINITE) != WAIT_OBJECT_0 {
                        let r = WaitForMultipleObjects(&[h, l.beat], false, HANGS);
                        if r == WAIT_OBJECT_0 {
                            break;
                        }
                        if r == WAIT_TIMEOUT && WaitForSingleObject(l.holds, 0) == WAIT_OBJECT_0 {
                            let _ = TerminateProcess(h, REFUSED);
                            WaitForSingleObject(h, 2000);
                            break;
                        }
                    }
                }
                None => {
                    WaitForSingleObject(h, INFINITE);
                }
            }
            let _ = CloseHandle(h);
        }
    }
    let sensor = Sensor::open();
    // Without the rights, the other one could not touch a card either.
    let admin = crate::system_tools::is_elevated();
    let cards = sensor.nvidia.iter().filter(|_| admin).flat_map(|n| n.cards.iter().filter(|c| c.3 > 0).map(|c| c.1.clone()));
    let others = read_plan(dir).unwrap_or_default().rules.into_iter().map(|r| r.id).filter(|id| !id.starts_with(NV));
    for id in cards.chain(others) {
        sensor.give_back(&id);
    }
}
/// A card whose speed is fixed though no Smoove holds it.
pub fn left_behind() -> bool {
    Nvidia::open().is_some_and(|n| n.cards.iter().any(|c| n.fixed(c.0, c.3)))
}
/// Half a file is no plan: everything goes back until there is a whole one.
fn read_plan(dir: &str) -> Option<Plan> {
    let text = std::fs::File::open(plan_file(Path::new(dir))).and_then(|f| {
        let mut s = String::new();
        f.take(1 << 16).read_to_string(&mut s).map(|_| s)
    });
    Plan::read(&text.ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_is_there() {
        let mut s = Sensor::open();
        let r = s.read();
        for h in &r.heats {
            assert!((1.0..150.0).contains(&h.temp), "{h:?}");
        }
        for f in &r.fans {
            assert!(f.slowest() >= smooth_core::fans::SLOWEST && !f.id.is_empty(), "{f:?}");
        }
    }
    #[test]
    fn the_helper_is_the_same_file_by_another_name() {
        let d = std::env::temp_dir().join(format!("smoove-helper-{}", std::process::id()));
        std::fs::create_dir_all(d.join("else")).unwrap();
        let me = d.join("Smoove (1).exe");
        std::fs::write(&me, "one").unwrap();
        // One of an older version is there, and the file has a name in another folder too.
        std::fs::write(d.join(HELPER), "old").unwrap();
        std::fs::hard_link(&me, d.join("else").join("x.exe")).unwrap();
        for _ in 0..2 {
            let it = helper(&me);
            assert_eq!((it.file_name().unwrap().to_str(), std::fs::read_to_string(&it).unwrap()), (Some(HELPER), "one".into()));
            let mut all = links(&it);
            all.sort();
            assert_eq!(all, [me.clone(), it]);
        }
        forget_helper(&me, Duration::ZERO);
        assert_eq!(links(&me), std::slice::from_ref(&me));
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn names_go_through_an_address() {
        assert_eq!(escaped("/lpc/nct6687d/0/control/1"), "/lpc/nct6687d/0/control/1");
        assert_eq!(escaped("a&value=0 x"), "a%26value%3D0%20x");
    }
    #[test]
    #[ignore = "prints what this PC tells"]
    fn show() {
        let t = Instant::now();
        let mut s = Sensor::open();
        println!("open {:?}", t.elapsed());
        for _ in 0..3 {
            let t = Instant::now();
            println!("{:#?} {:?}", s.read(), t.elapsed());
        }
    }
}
