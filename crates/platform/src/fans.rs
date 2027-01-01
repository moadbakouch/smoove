//! Temperatures and fans, without any driver of Smoove: what the drivers of the graphics cards tell everybody, and what a
//! running LibreHardwareMonitor shares on this PC.
//!
//! Setting the speed of a fan happens in a program of its own (`smoove.exe --fans`), because Windows wants an administrator
//! for it. It gives every fan back when Smoove ends, however it ends, and a second one does the same should it end itself.
use smooth_core::fans::{decide, monitor, Chip, Fan, Heat, Hold, Order, Plan, Reading};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Threading::{
    CreateEventW, GetExitCodeProcess, OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

/// Said to the program with the fans whenever the plan changed.
const CHANGED: PCWSTR = w!("Local\\SmooveFansChanged");
/// Between two looks while a fan is being looked after.
const BEAT: u32 = 2000;
/// The driver did not take it.
pub const REFUSED: u32 = 3;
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
        Some(Self { shut, cards, temp, speed, rpm, set, free })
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
            // Giving it back has to be possible, or it is never taken.
            out.fans.push(Fan { id: id.clone(), name: name.clone(), rpm, percent, min: *min, temp, obeys: self.set.is_some() && self.free.is_some() });
        }
    }
    /// All fans of a card turn together.
    fn order(&self, id: &str, o: Order) -> bool {
        let Some((d, _, _, n, _)) = self.cards.iter().find(|c| c.1 == id) else { return false };
        (0..*n)
            .map(|i| match (o, self.set, self.free) {
                (Order::Percent(p), Some(f), _) => unsafe { f(*d, i, p as u32) == 0 },
                (Order::Auto, _, Some(f)) => unsafe { f(*d, i) == 0 },
                _ => false,
            })
            .fold(true, |a, b| a & b)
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
    let mut b = vec![];
    // Some versions leave the line open. What came until then counts.
    let _ = s.take(8 << 20).read_to_end(&mut b);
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
}
impl Sensor {
    pub fn open() -> Self {
        Self { nvidia: Nvidia::open(), amd: Amd::open(), monitor: false, looked: None, seen: HashSet::new(), silent: 0, opened: Instant::now() }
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
            let said = ask_monitor("GET /data.json").map(|s| monitor(&s)).filter(|r| *r != Reading::default());
            self.monitor = said.is_some();
            if let Some(r) = said {
                // The real cores make the outer part of the processor uninteresting.
                if r.of(Chip::Cpu).is_some() {
                    out.heats.retain(|h| h.chip == Chip::Gpu);
                }
                out.heats.extend(r.heats);
                self.seen.extend(r.fans.iter().filter(|f| f.rpm.iter().any(|r| *r > 0)).map(|f| f.id.clone()));
                out.fans.extend(r.fans.into_iter().filter(|f| self.seen.contains(&f.id)));
            }
        }
        out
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

/// Start the program with the fans and wait until it ends. `admin`: Windows asks first.
/// `began` is called as soon as it runs. `None`: nobody allowed it.
pub fn work(admin: bool, began: impl FnOnce()) -> Option<u32> {
    let me = HSTRING::from(std::env::current_exe().ok()?.as_os_str());
    let args = HSTRING::from(format!("--fans {} \"{}\"", std::process::id(), crate::util::data_dir().display()));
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
pub fn run_worker(parent: u32, dir: &str) -> u32 {
    let Ok(parent) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent) }) else { return 1 };
    let Ok(changed) = (unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, CHANGED) }) else { return 1 };
    // Before anything else: somebody has to be there to give the fans back, and the program is still the one that was allowed.
    if !start_guard("--fans-guard", std::process::id(), dir) {
        return 1;
    }
    let mut sensor = Sensor::open();
    let (mut taken, mut freed, mut failed) = (HashMap::<String, Hold>::new(), HashSet::<String>::new(), HashMap::<String, u8>::new());
    let admin = crate::system_tools::is_elevated();
    let code = loop {
        let read = read_plan(dir);
        let broken = read.is_none();
        let plan = read.unwrap_or_default();
        if !admin && plan.admin {
            break NEEDS_ADMIN;
        }
        if !plan.rules.is_empty() || !taken.is_empty() {
            let now = sensor.read();
            let mut mine: Vec<String> = vec![];
            for fan in &now.fans {
                let Some(rule) = plan.rule(&fan.id).filter(|r| admin || !r.id.starts_with(NV)) else { continue };
                let mut next = taken.get(&fan.id).copied().unwrap_or_default();
                match decide(rule, fan, plan.guard, &mut next) {
                    Order::Percent(p) => {
                        taken.insert(fan.id.clone(), next);
                        if sensor.order(&fan.id, Order::Percent(p)) {
                            failed.remove(&fan.id);
                            mine.push(fan.id.clone());
                        } else {
                            // It goes back at once, and is tried again the next time.
                            *failed.entry(fan.id.clone()).or_default() += 1;
                        }
                    }
                    // The monitor remembers what it was told, also from another day.
                    Order::Auto if !taken.contains_key(&fan.id) && !fan.id.starts_with(NV) && !freed.contains(&fan.id) => {
                        if sensor.order(&fan.id, Order::Auto) {
                            freed.insert(fan.id.clone());
                        }
                    }
                    Order::Auto => {}
                }
            }
            if failed.values().any(|n| *n >= 5) {
                break REFUSED;
            }
            let back: Vec<String> = taken.keys().filter(|k| !mine.contains(k)).cloned().collect();
            for id in &back {
                if sensor.order(id, Order::Auto) {
                    taken.remove(id);
                }
            }
        }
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
    };
    for id in taken.keys() {
        let _ = sensor.order(id, Order::Auto) || sensor.order(id, Order::Auto);
    }
    code
}
/// Another one that only waits for this one to end.
fn start_guard(how: &str, of: u32, dir: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let Ok(me) = std::env::current_exe() else { return false };
    // Without a window, and in a group of its own.
    std::process::Command::new(me).args([how, &of.to_string(), dir]).creation_flags(0x0800_0000 | 0x0000_0200).spawn().is_ok()
}
/// `--fans-guard <pid> <folder>`: ends at once. The guard then belongs to nobody, and "End process tree" does not reach it.
pub fn detach_guard(of: u32, dir: &str) {
    start_guard("--fans-watch", of, dir);
}
/// `--fans-watch <pid> <folder>`: give back what that one may have had. Doing so twice changes nothing.
///
/// Neither of the two ever writes a file: they may be administrators, and the folders belong to everybody.
pub fn run_guard(of: u32, dir: &str) {
    if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, of) } {
        unsafe {
            WaitForSingleObject(h, INFINITE);
            let _ = CloseHandle(h);
        }
    }
    let sensor = Sensor::open();
    // Without the rights, the other one could not touch a card either.
    let admin = crate::system_tools::is_elevated();
    let cards = sensor.nvidia.iter().filter(|_| admin).flat_map(|n| n.cards.iter().filter(|c| c.3 > 0).map(|c| c.1.clone()));
    let others = read_plan(dir).unwrap_or_default().rules.into_iter().map(|r| r.id).filter(|id| !id.starts_with(NV));
    for id in cards.chain(others) {
        let _ = sensor.order(&id, Order::Auto) || sensor.order(&id, Order::Auto);
    }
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
