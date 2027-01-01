//! A second, tiny process that waits for the first one to end. However that happens, the
//! Windows taskbar comes back.
use smooth_platform::{notify, taskbar, tray, util};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// What a program that has panicked ends with.
pub const PANIC: u32 = 101;

fn spawn(how: &str, pid: u32) {
    if let Ok(exe) = std::env::current_exe() {
        // Its own process group, so closing a console does not take it along.
        let _ = Command::new(exe).args([how, &pid.to_string()]).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    }
}
pub fn start() {
    spawn("--guard", std::process::id());
}
/// The guard is started by a process that ends at once. That way it belongs to nobody, and
/// "End process tree" in Task Manager does not reach it.
pub fn detach(pid: u32) {
    spawn("--watch", pid);
}

/// How long the place of the taskbar is kept for the next copy. The file of this one is in use for that long, and
/// installing waits six seconds for it.
const KEEP: Duration = Duration::from_secs(5);
fn leaves(pid: u32) -> HSTRING {
    HSTRING::from(format!("Local\\SmooveLeaves-{pid}"))
}
/// About to end: let the guard take the place of the taskbar first.
pub fn leaving() {
    unsafe {
        let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &leaves(std::process::id())) else { return };
        let _ = SetEvent(e);
        let _ = CloseHandle(e);
    }
    for _ in 0..60 {
        if tray::kept() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// "Do not disturb" ends with Smoove.
fn sounds_back() {
    // The next copy looks after that itself.
    if running() {
        return;
    }
    smooth_platform::sounds::leave(&smooth_core::config::Config::load(&crate::app::file("config.toml")).sounds);
}

/// The guard itself.
pub fn watch(pid: u32) {
    let mut place = None;
    look_after(pid, &mut place);
    if let Some(t) = place {
        let _ = t.join();
    }
}
fn look_after(pid: u32, place: &mut Option<std::thread::JoinHandle<()>>) {
    let code = unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            smooth_platform::match_win::reset_all_dwm();
            smooth_platform::trackpad::quiet_windows(false);
            sounds_back();
            notify::restore_banners();
            return taskbar::restore();
        };
        // Holds almost nothing in memory while it waits.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        let started = util::now();
        // It says so before it leaves, unless it has crashed.
        let said = CreateEventW(None, true, false, &leaves(pid));
        let intentional = match &said {
            Ok(e) => WaitForMultipleObjects(&[p, *e], false, INFINITE) == WAIT_EVENT(WAIT_OBJECT_0.0 + 1),
            Err(_) => {
                WaitForSingleObject(p, INFINITE);
                false
            }
        };
        if intentional && taskbar::hidden() {
            *place = tray::between(KEEP);
        }
        WaitForSingleObject(p, INFINITE);
        if let Ok(e) = said {
            let _ = CloseHandle(e);
        }
        let mut code = 0;
        let _ = GetExitCodeProcess(p, &mut code);
        let _ = CloseHandle(p);
        (code, util::now() - started, intentional)
    };
    let (code, lived, intentional) = code;
    // On an intentional handover/restart, give the newly spawned copy a brief moment to acquire its mutex
    // so the exiting guard never restores Explorer's taskbar or banners underneath the new copy.
    if intentional {
        for _ in 0..8 {
            if running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // The next copy may be there already. It looks after the taskbar itself.
    if !running() {
        smooth_platform::match_win::reset_all_dwm();
        smooth_platform::trackpad::quiet_windows(false);
        sounds_back();
        notify::restore_banners();
        taskbar::restore();
    }
    let second = Duration::from_secs(1);
    std::thread::sleep(second * 2);
    taskbar::settle();
    // Come back after a crash, but not in circles, and not when somebody ended it on purpose.
    if (code == PANIC || code >= 0xC000_0000) && lived > 60 {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).spawn();
        }
        return;
    }
    // Explorer itself may be down, or just starting. Wait until there is a taskbar to give back,
    // unless another copy has taken over.
    for _ in 0..600 {
        if !taskbar::hidden() || running() {
            break;
        }
        std::thread::sleep(second);
        taskbar::restore();
        if !taskbar::hidden() {
            std::thread::sleep(second * 2);
            taskbar::settle();
        }
    }
}

/// Each data folder has its own instance.
fn name() -> HSTRING {
    let id = util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\SmooveShell-{id:016x}"))
}
pub fn running() -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name()).map(|m| CloseHandle(m)).is_ok() }
}
/// `true` when this is the only instance using this data folder.
pub fn alone() -> bool {
    unsafe {
        let Ok(m) = CreateMutexW(None, false, &name()) else { return false };
        // Kept open until the process ends, but not if it belongs to somebody else: it would outlive them.
        let ours = GetLastError() != ERROR_ALREADY_EXISTS;
        if !ours {
            let _ = CloseHandle(m);
        }
        ours
    }
}
/// Wait for a process to end, but not for longer than that.
pub fn ended(pid: u32, time: Duration) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let gone = WaitForSingleObject(p, time.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}
