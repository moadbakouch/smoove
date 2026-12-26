//! Processor, memory, disks, network traffic. Read only while something shows them.
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;

/// A baseline older than this is reset rather than averaged over an idle stretch.
const STALE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// True once CPU and network rates come from a fresh pair of samples.
    pub ready: bool,
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    sampled_at: Option<Instant>,
    net: Option<(u32, u64, u64, Instant)>,
    per_process: std::collections::HashMap<u32, (u64, u64)>,
    process_total: u64,
    process_at: Option<Instant>,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

/// Active private working set, matching Task Manager's Memory column; falls back to WorkingSetSize on older builds.
unsafe fn process_memory(p: HANDLE) -> u64 {
    let mut c2 = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    if GetProcessMemoryInfo(p, &mut c2 as *mut _ as _, c2.cb).is_ok() {
        return c2.PrivateWorkingSetSize as u64;
    }
    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    if GetProcessMemoryInfo(p, &mut c as *mut _ as _, c.cb).is_ok() {
        return c.WorkingSetSize as u64;
    }
    0
}

impl Sampler {
    pub fn sample(&mut self) -> Stats {
        let now = Instant::now();
        let fresh = self.sampled_at.is_some_and(|at| now.saturating_duration_since(at) <= STALE);
        let cur = cpu_times();
        let cpu = if fresh { smooth_core::stats::cpu_fraction(self.cpu, cur) } else { None };
        self.cpu = cur;
        self.sampled_at = Some(now);

        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }

        let (mut down, mut up) = (0.0, 0.0);
        if let Some((iface, rx, tx)) = traffic() {
            if let Some((i0, r0, t0, at)) = self.net.filter(|_| fresh) {
                let s = now.saturating_duration_since(at).as_secs_f64();
                down = smooth_core::stats::rate(i0, r0, iface, rx, s).unwrap_or(0.0);
                up = smooth_core::stats::rate(i0, t0, iface, tx, s).unwrap_or(0.0);
            }
            self.net = Some((iface, rx, tx, now));
        } else {
            self.net = None;
        }

        Stats { ready: cpu.is_some(), cpu: cpu.unwrap_or(0.0), mem_used: m.ullTotalPhys.saturating_sub(m.ullAvailPhys), mem_total: m.ullTotalPhys, disks: disks(), down, up }
    }

    /// The hungriest programs, processes of one program added together.
    /// Returns `None` while seeding a fresh CPU baseline so the UI does not flash zeros or stale averages.
    pub fn top(&mut self, n: usize, by_memory: bool) -> Option<Vec<Process>> {
        let now = Instant::now();
        let fresh = self.process_at.is_some_and(|at| now.saturating_duration_since(at) <= STALE);
        let mut out: Vec<Process> = vec![];
        let mut seen = std::collections::HashMap::new();
        let (_, total) = cpu_times();
        let dt = total.saturating_sub(self.process_total);
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Some(out) };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                let exe_name = crate::util::text(&e.szExeFile);
                // Never open a handle to an anti-cheat.
                if pid <= 4 || smooth_core::anticheat::is_anticheat(&exe_name) {
                    more = Process32NextW(s, &mut e).is_ok();
                    continue;
                }
                if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let memory = process_memory(p);
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                    let (mut buf, mut len) = ([0u16; 1024], 1024u32);
                    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(p);
                    let create = ft(a);
                    let used = ft(k) + ft(u);
                    let cpu = if fresh { smooth_core::stats::process_cpu(self.per_process.get(&pid).copied(), create, used, dt) } else { 0.0 };
                    seen.insert(pid, (create, used));
                    if !exe.is_empty() {
                        match out.iter_mut().find(|o| o.exe.eq_ignore_ascii_case(&exe)) {
                            Some(o) => {
                                o.cpu = (o.cpu + cpu).min(1.0);
                                o.memory = o.memory.saturating_add(memory);
                            }
                            None => out.push(Process { exe, cpu, memory }),
                        }
                    }
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        self.per_process = seen;
        self.process_total = total;
        self.process_at = Some(now);
        if !by_memory && !fresh {
            return None;
        }
        if by_memory {
            out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        }
        out.truncate(n);
        Some(out)
    }
}

fn traffic() -> Option<(u32, u64, u64)> {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return None;
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return None;
        }
        Some((i, row.InOctets, row.OutOctets))
    }
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == FIXED }).collect()
}
pub fn disks() -> Vec<Disk> {
    fixed()
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { letter, label: crate::util::text(&b), free, total })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_private_working_set_is_reported() {
        unsafe {
            let p = GetCurrentProcess();
            let private_ws = process_memory(p);
            let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            GetProcessMemoryInfo(p, &mut c as *mut _ as _, c.cb).unwrap();
            assert!(private_ws > 0);
            assert!(private_ws <= c.WorkingSetSize as u64);
        }
    }

    #[test]
    fn sampler_warms_up_before_reporting_cpu_and_top_cpu() {
        let mut s = Sampler::default();
        assert!(!s.sample().ready);
        assert!(s.top(4, false).is_none());
        // Memory ranking works immediately without waiting for two samples.
        assert!(s.top(4, true).is_some_and(|v| !v.is_empty()));
        std::thread::sleep(Duration::from_millis(60));
        let second = s.sample();
        assert!(second.ready);
        assert!((0.0..=1.0).contains(&second.cpu));
        assert!(s.top(4, false).is_some());
    }
}
