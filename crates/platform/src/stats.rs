//! Processor, memory, disks, network traffic. Read only while something shows them.
use smooth_core::qos::Activity;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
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
    /// `(pid, creation_filetime)` pairs so one-click End task verifies process identity and never kills a recycled PID.
    pub pids: Vec<(u32, u64)>,
    pub cpu: f32,
    pub memory: u64,
}
/// Highest-bandwidth non-noise user app (only surfaced when sustained >= 1 MB/s).
#[derive(Clone, Debug, PartialEq)]
pub struct NetApp {
    pub exe: String,
    pub pids: Vec<(u32, u64)>,
    /// Both directions together.
    pub rate_bps: f64,
    pub down: f64,
    pub up: f64,
}
impl NetApp {
    /// An app that moves `rate` of everything that goes in and out, divided the way the whole is.
    pub fn part_of(exe: String, pids: Vec<(u32, u64)>, rate_bps: f64, nic: (f64, f64)) -> Self {
        let down = rate_bps * nic.0 / (nic.0 + nic.1).max(1.0);
        Self { exe, pids, rate_bps, down, up: (rate_bps - down).max(0.0) }
    }
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    sampled_at: Option<Instant>,
    net: Option<(u32, u64, u64, Instant)>,
    per_process: std::collections::HashMap<u32, (u64, u64)>,
    process_total: u64,
    process_at: Option<Instant>,
    /// Previous `(create_time, read_bytes, write_bytes, other_bytes, other_ops)` per PID for non-admin network attribution.
    per_proc_io: std::collections::HashMap<u32, (u64, u64, u64, u64, u64)>,
    io_at: Option<Instant>,
    net_tracker: smooth_core::stats::NetTopTracker,
    last_net_pids: (String, Vec<(u32, u64)>),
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
                                o.pids.push((pid, create));
                                o.cpu = (o.cpu + cpu).min(1.0);
                                o.memory = o.memory.saturating_add(memory);
                            }
                            None => out.push(Process { exe, pids: vec![(pid, create)], cpu, memory }),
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

    /// Identify the highest-bandwidth user app when sustained NIC traffic exceeds 1 MB/s,
    /// strictly excluding Windows telemetry, OS background services, anti-cheats, and 1-second spikes.
    /// Runs 100% non-admin using `GetExtendedTcpTable` + `GetExtendedUdpTable` + `GetProcessIoCounters`,
    /// and is invoked ONLY while the Network flyout is open (or during active high-rate download checks).
    pub fn top_network(&mut self, nic_down: f64, nic_up: f64) -> Option<NetApp> {
        let now = Instant::now();
        let nic_total = (nic_down + nic_up).max(0.0);
        let dt = self.io_at.map(|at| now.saturating_duration_since(at).as_secs_f64()).filter(|&s| s >= 0.2 && s <= STALE.as_secs_f64());
        if self.io_at.is_some() && dt.is_none() {
            self.net_tracker.reset();
        }

        // Fast-exit when NIC is quiet (< 0.75 MB/s) — still lets NetTopTracker decay cleanly with zero process scanning.
        if nic_total < smooth_core::stats::NET_TOP_THRESHOLD_BPS * 0.75 {
            self.io_at = None;
            self.per_proc_io.clear();
            return self.net_tracker.update(nic_total, None).map(|(exe, rate_bps)| {
                let pids = if self.last_net_pids.0.eq_ignore_ascii_case(&exe) { self.last_net_pids.1.clone() } else { vec![] };
                NetApp::part_of(exe, pids, rate_bps, (nic_down, nic_up))
            });
        }

        let net_pids = active_external_socket_pids();
        if net_pids.is_empty() {
            return self.net_tracker.update(nic_total, None).map(|(exe, rate_bps)| {
                let pids = if self.last_net_pids.0.eq_ignore_ascii_case(&exe) { self.last_net_pids.1.clone() } else { vec![] };
                NetApp::part_of(exe, pids, rate_bps, (nic_down, nic_up))
            });
        }

        // First map active-socket PIDs to their executable paths so multi-process apps (e.g. Brave's
        // Network Service child + main browser process) share attribution by executable!
        let mut net_exes: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut all_procs: Vec<(u32, String, u64, u64, u64, u64, u64)> = Vec::new();
        let mut seen_io: std::collections::HashMap<u32, (u64, u64, u64, u64, u64)> = std::collections::HashMap::new();

        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return self.net_tracker.update(nic_total, None).map(|(exe, rate_bps)| {
                    let pids = if self.last_net_pids.0.eq_ignore_ascii_case(&exe) { self.last_net_pids.1.clone() } else { vec![] };
                    NetApp::part_of(exe, pids, rate_bps, (nic_down, nic_up))
                });
            };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                let exe_name = crate::util::text(&e.szExeFile);
                if pid > 4 && !smooth_core::stats::is_network_noise(&exe_name) {
                    if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let (mut a, mut b, mut k, mut u) = Default::default();
                        let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                        let mut io = IO_COUNTERS::default();
                        let io_ok = GetProcessIoCounters(p, &mut io).is_ok();
                        let (mut buf, mut len) = ([0u16; 1024], 1024u32);
                        let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                        let _ = CloseHandle(p);
                        if io_ok && !exe.is_empty() && !smooth_core::stats::is_network_noise(&exe) {
                            let create = ft(a);
                            let key = exe.to_ascii_lowercase();
                            if net_pids.contains(&pid) {
                                net_exes.insert(key);
                            }
                            seen_io.insert(pid, (create, io.ReadTransferCount, io.WriteTransferCount, io.OtherTransferCount, io.OtherOperationCount));
                            all_procs.push((pid, exe, create, io.ReadTransferCount, io.WriteTransferCount, io.OtherTransferCount, io.OtherOperationCount));
                        }
                    }
                }
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }

        let mut pids_by_exe: std::collections::HashMap<String, Vec<(u32, u64)>> = std::collections::HashMap::new();
        for (pid, exe, create, ..) in &all_procs {
            pids_by_exe.entry(exe.to_ascii_lowercase()).or_default().push((*pid, *create));
        }

        let candidate = if let Some(secs) = dt {
            // Aggregate per-executable deltas strictly among apps holding live external sockets.
            // `(display_exe, write_bps, read_bps, other_bps, other_ops_ps)`
            // Note: Windows AFD/Winsock `WSARecv`/`WSASend` transfers are counted in `OtherTransferCount`
            // (and disk downloads also write to `WriteTransferCount`).
            let mut by_exe: std::collections::HashMap<String, (String, f64, f64, f64, f64)> = std::collections::HashMap::new();
            for (pid, exe, create, r_now, w_now, ob_now, o_now) in all_procs {
                let low = exe.to_ascii_lowercase();
                if !net_exes.contains(&low) {
                    continue;
                }
                let Some(&(c0, r0, w0, ob0, o0)) = self.per_proc_io.get(&pid) else { continue };
                if c0 != create {
                    continue;
                }
                let dr = r_now.saturating_sub(r0) as f64 / secs;
                let dw = w_now.saturating_sub(w0) as f64 / secs;
                let dob = ob_now.saturating_sub(ob0) as f64 / secs;
                let do_ops = o_now.saturating_sub(o0) as f64 / secs;
                let slot = by_exe.entry(low).or_insert_with(|| (exe, 0.0, 0.0, 0.0, 0.0));
                slot.1 += dw;
                slot.2 += dr;
                slot.3 += dob;
                slot.4 += do_ops;
            }

            let downloading = nic_down >= nic_up;
            // Primary signal: strongest live byte transfer (Winsock `OtherTransferCount` or matching disk direction)
            // on socket-holding apps with active control/socket I/O (`do_ops > 0 || dob > 0`).
            let score_of = |v: &(String, f64, f64, f64, f64)| -> f64 {
                if v.4 <= 0.0 && v.3 <= 0.0 {
                    return 0.0;
                }
                let dir_io = if downloading { v.1 } else { v.2 };
                dir_io.max(v.3)
            };
            let primary_sum: f64 = by_exe.values().map(score_of).sum();
            let best = if primary_sum >= smooth_core::stats::NET_TOP_THRESHOLD_BPS * 0.25 {
                by_exe
                    .into_values()
                    .filter_map(|v| {
                        let own = score_of(&v);
                        if own < smooth_core::stats::NET_TOP_THRESHOLD_BPS * 0.20 {
                            return None;
                        }
                        let share = (own / primary_sum.max(1.0)).clamp(0.0, 1.0);
                        let est = (nic_total * share).min(nic_total);
                        Some((v.0, est))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
            } else {
                // Secondary signal: Winsock socket IRP rate (`OtherOperationCount/s`) for pure RAM streaming.
                let ops_sum: f64 = by_exe.values().map(|v| v.4).sum();
                if ops_sum >= 20.0 {
                    by_exe
                        .into_values()
                        .map(|(exe, _, _, _, ops)| {
                            let share = (ops / ops_sum.max(1.0)).clamp(0.0, 1.0);
                            (exe, nic_total * share)
                        })
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                } else {
                    None
                }
            };
            best
        } else {
            None
        };

        self.per_proc_io = seen_io;
        self.io_at = Some(now);
        self.net_tracker.update(nic_total, candidate).map(|(exe, rate_bps)| {
            let pids = pids_by_exe.remove(&exe.to_ascii_lowercase()).filter(|v| !v.is_empty()).unwrap_or_else(|| {
                if self.last_net_pids.0.eq_ignore_ascii_case(&exe) {
                    self.last_net_pids.1.clone()
                } else {
                    vec![]
                }
            });
            self.last_net_pids = (exe.clone(), pids.clone());
            NetApp::part_of(exe, pids, rate_bps, (nic_down, nic_up))
        })
    }

    /// Return up to `max` user apps currently holding active external TCP/UDP sockets,
    /// ordered by live transfer rate (descending), then executable name.
    /// Invoked ONLY while the Network pill panel is open (zero idle overhead).
    pub fn active_network_apps(&mut self, nic_down: f64, nic_up: f64, max: usize) -> Vec<NetApp> {
        let net_pids = active_external_socket_pids();
        if net_pids.is_empty() {
            return Vec::new();
        }
        let now = Instant::now();
        let dt = self.io_at.map(|at| now.saturating_duration_since(at).as_secs_f64()).filter(|&s| s >= 0.2 && s <= STALE.as_secs_f64());

        type ExeNetAcc = (String, Vec<(u32, u64)>, Activity);
        let mut by_exe: std::collections::HashMap<String, ExeNetAcc> = std::collections::HashMap::new();
        let mut seen_io: std::collections::HashMap<u32, (u64, u64, u64, u64, u64)> = std::collections::HashMap::new();

        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                let exe_name = crate::util::text(&e.szExeFile);
                // Never open a handle to an anti-cheat.
                if pid > 4 && net_pids.contains(&pid) && !smooth_core::anticheat::is_anticheat(&exe_name) {
                    if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let (mut a, mut b, mut k, mut u) = Default::default();
                        let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                        let mut io = IO_COUNTERS::default();
                        let io_ok = GetProcessIoCounters(p, &mut io).is_ok();
                        let (mut buf, mut len) = ([0u16; 1024], 1024u32);
                        let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                        let _ = CloseHandle(p);
                        if !exe.is_empty() && !smooth_core::stats::is_network_noise(&exe) {
                            let create = ft(a);
                            let mut did = Activity::default();
                            if io_ok {
                                if let (Some(secs), Some(&(c0, r0, w0, ob0, _))) = (dt, self.per_proc_io.get(&pid)) {
                                    if c0 == create {
                                        let per = |now: u64, was: u64| now.saturating_sub(was) as f64 / secs;
                                        did = Activity { read: per(io.ReadTransferCount, r0), write: per(io.WriteTransferCount, w0), other: per(io.OtherTransferCount, ob0) };
                                    }
                                }
                                seen_io.insert(pid, (create, io.ReadTransferCount, io.WriteTransferCount, io.OtherTransferCount, io.OtherOperationCount));
                            }
                            let low = exe.to_ascii_lowercase();
                            let slot = by_exe.entry(low).or_insert_with(|| (exe, Vec::new(), Activity::default()));
                            slot.1.push((pid, create));
                            (slot.2.read, slot.2.write, slot.2.other) = (slot.2.read + did.read, slot.2.write + did.write, slot.2.other + did.other);
                        }
                    }
                }
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }

        if !seen_io.is_empty() {
            for (k, v) in seen_io {
                self.per_proc_io.insert(k, v);
            }
            self.io_at = Some(now);
        }

        let apps: Vec<ExeNetAcc> = by_exe.into_values().collect();
        let did: Vec<Activity> = apps.iter().map(|a| a.2).collect();
        let split = smooth_core::qos::split_traffic(nic_down, nic_up, &did);
        let mut list: Vec<NetApp> = apps.into_iter().zip(split).map(|((exe, pids, _), (down, up))| NetApp { exe, pids, rate_bps: down + up, down, up }).collect();
        list.sort_by(|a, b| b.rate_bps.total_cmp(&a.rate_bps).then_with(|| a.exe.to_lowercase().cmp(&b.exe.to_lowercase())));
        list.truncate(max);
        list
    }
}

/// Collect PIDs that currently hold at least one live non-loopback TCP (`ESTABLISHED`) or UDP socket (IPv4 & IPv6).
/// Uses `GetExtendedTcpTable` & `GetExtendedUdpTable` (100% documented, works without administrator rights).
fn active_external_socket_pids() -> std::collections::HashSet<u32> {
    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;
    const MIB_TCP_STATE_ESTAB: u32 = 5;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

    fn fetch_table(mut call: impl FnMut(Option<*mut std::ffi::c_void>, &mut u32) -> u32, min_sz: usize) -> Option<Vec<u8>> {
        let mut sz = 0u32;
        let _ = call(None, &mut sz);
        if (sz as usize) < min_sz {
            return None;
        }
        for _ in 0..3 {
            let cap = (sz as usize).saturating_add(4096);
            let mut buf = vec![0u8; cap];
            sz = cap as u32;
            let rc = call(Some(buf.as_mut_ptr() as _), &mut sz);
            if rc == 0 {
                buf.truncate((sz as usize).min(buf.len()));
                return Some(buf);
            }
            if rc != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
        }
        None
    }

    let mut pids = std::collections::HashSet::new();
    unsafe {
        // 1. IPv4 TCP ESTABLISHED (non-loopback remote: remote_addr != 127.x.x.x && != 0).
        if let Some(buf) = fetch_table(|p, s| GetExtendedTcpTable(p, s, false, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0), size_of::<MIB_TCPTABLE_OWNER_PID>()) {
            let n = u32::from_ne_bytes(buf[0..4].try_into().unwrap_or([0; 4])) as usize;
            let row_sz = size_of::<MIB_TCPROW_OWNER_PID>();
            for i in 0..n {
                let off = 4 + i * row_sz;
                if off + row_sz > buf.len() {
                    break;
                }
                let row = std::ptr::read_unaligned(buf.as_ptr().add(off) as *const MIB_TCPROW_OWNER_PID);
                let remote_b0 = (row.dwRemoteAddr & 0xFF) as u8;
                if row.dwState == MIB_TCP_STATE_ESTAB && row.dwRemoteAddr != 0 && remote_b0 != 127 && row.dwOwningPid > 4 {
                    pids.insert(row.dwOwningPid);
                }
            }
        }
        // 2. IPv6 TCP ESTABLISHED (exclude :: and ::1 loopback).
        if let Some(buf) = fetch_table(|p, s| GetExtendedTcpTable(p, s, false, AF_INET6, TCP_TABLE_OWNER_PID_CONNECTIONS, 0), size_of::<MIB_TCP6TABLE_OWNER_PID>()) {
            let n = u32::from_ne_bytes(buf[0..4].try_into().unwrap_or([0; 4])) as usize;
            let row_sz = size_of::<MIB_TCP6ROW_OWNER_PID>();
            for i in 0..n {
                let off = 4 + i * row_sz;
                if off + row_sz > buf.len() {
                    break;
                }
                let row = std::ptr::read_unaligned(buf.as_ptr().add(off) as *const MIB_TCP6ROW_OWNER_PID);
                let is_zero = row.ucRemoteAddr == [0u8; 16];
                let is_loop = row.ucRemoteAddr[..15] == [0u8; 15] && row.ucRemoteAddr[15] == 1;
                if row.dwState == MIB_TCP_STATE_ESTAB && !is_zero && !is_loop && row.dwOwningPid > 4 {
                    pids.insert(row.dwOwningPid);
                }
            }
        }
        // 3. IPv4 UDP (captures QUIC/HTTP3 browsers, games, Discord voice/video, torrents).
        if let Some(buf) = fetch_table(|p, s| GetExtendedUdpTable(p, s, false, AF_INET, UDP_TABLE_OWNER_PID, 0), size_of::<MIB_UDPTABLE_OWNER_PID>()) {
            let n = u32::from_ne_bytes(buf[0..4].try_into().unwrap_or([0; 4])) as usize;
            let row_sz = size_of::<MIB_UDPROW_OWNER_PID>();
            for i in 0..n {
                let off = 4 + i * row_sz;
                if off + row_sz > buf.len() {
                    break;
                }
                let row = std::ptr::read_unaligned(buf.as_ptr().add(off) as *const MIB_UDPROW_OWNER_PID);
                let local_b0 = (row.dwLocalAddr & 0xFF) as u8;
                if local_b0 != 127 && row.dwOwningPid > 4 {
                    pids.insert(row.dwOwningPid);
                }
            }
        }
        // 4. IPv6 UDP (captures QUIC/HTTP3 over IPv6 on modern ISPs).
        if let Some(buf) = fetch_table(|p, s| GetExtendedUdpTable(p, s, false, AF_INET6, UDP_TABLE_OWNER_PID, 0), size_of::<MIB_UDP6TABLE_OWNER_PID>()) {
            let n = u32::from_ne_bytes(buf[0..4].try_into().unwrap_or([0; 4])) as usize;
            let row_sz = size_of::<MIB_UDP6ROW_OWNER_PID>();
            for i in 0..n {
                let off = 4 + i * row_sz;
                if off + row_sz > buf.len() {
                    break;
                }
                let row = std::ptr::read_unaligned(buf.as_ptr().add(off) as *const MIB_UDP6ROW_OWNER_PID);
                let is_loop = row.ucLocalAddr[..15] == [0u8; 15] && row.ucLocalAddr[15] == 1;
                if !is_loop && row.dwOwningPid > 4 {
                    pids.insert(row.dwOwningPid);
                }
            }
        }
    }
    pids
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

/// Largest dedicated GPU VRAM on this PC in bytes (cached one-shot via DXGI, 100% non-admin).
/// Returns `0` if only software/integrated adapters with no dedicated VRAM are present.
pub fn gpu_vram_bytes() -> u64 {
    static VRAM: OnceLock<u64> = OnceLock::new();
    *VRAM.get_or_init(|| unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return 0 };
        let mut best = 0u64;
        let mut idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters(idx) {
            if let Ok(desc) = adapter.GetDesc() {
                best = best.max(desc.DedicatedVideoMemory as u64);
            }
            idx += 1;
        }
        best
    })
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
        // Quiet NIC (< 1 MB/s) returns None immediately without surfacing spikes.
        assert_eq!(s.top_network(120_000.0, 20_000.0), None);
    }
}
