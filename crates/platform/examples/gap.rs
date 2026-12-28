//! Do the buttons of a program survive a restart of Smoove? Everything happens on a desktop of its own that nobody sees.
use smooth_platform::{tray, util};
use std::io::{BufRead, BufReader, Write};
use std::process::ChildStdin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows_core::link!("user32.dll" "system" fn CreateDesktopW(name: PCWSTR, device: *const u16, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize);
const DO: u32 = WM_APP + 9;
fn ms(n: u64) {
    std::thread::sleep(Duration::from_millis(n));
}
fn say(s: &str) {
    println!("{s}");
    let _ = std::io::stdout().flush();
}

unsafe extern "system" fn bar(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_USER + 76 || m == WM_USER + 77 {
            say(if m == WM_USER + 76 { "explorer got ADD" } else { "explorer got UPDATE" });
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}
static CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
thread_local!(static LIST: std::cell::RefCell<Option<ITaskbarList3>> = const { std::cell::RefCell::new(None) });
fn send(h: HWND, add: bool) {
    LIST.with_borrow(|l| unsafe {
        let icon = LoadIconW(None, IDI_APPLICATION).unwrap();
        let mut b = THUMBBUTTON { dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS, iId: 7, hIcon: icon, ..Default::default() };
        // Another one each time, like a microphone that goes on and off.
        static TURN: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
        b.szTip[0] = b'A' as u16 + TURN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let r = if add { l.as_ref().unwrap().ThumbBarAddButtons(h, &[b]) } else { l.as_ref().unwrap().ThumbBarUpdateButtons(h, &[b]) };
        if let Err(e) = r {
            say(&format!("program: {e}"))
        }
    })
}
unsafe extern "system" fn program(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if Some(&m) == CREATED.get() {
            send(h, true);
            return LRESULT(0);
        }
        if m == DO {
            send(h, false);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}
fn pump() {
    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
}
fn window(class: PCWSTR, f: WNDPROC, parent: Option<HWND>) -> HWND {
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: f, hInstance: hi, lpszClassName: class, ..Default::default() });
        CreateWindowExW(Default::default(), class, w!("x"), if parent.is_some() { WS_CHILD } else { WS_OVERLAPPEDWINDOW }, 0, 0, 9, 9, parent, None, Some(hi), None).unwrap()
    }
}

struct Kid {
    inn: Option<ChildStdin>,
    child: std::process::Child,
}
impl Kid {
    fn tell(&mut self, s: &str) {
        let _ = writeln!(self.inn.as_mut().unwrap(), "{s}");
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let role = a.get(1).map(String::as_str).unwrap_or("");
    match role {
        "" => {
            // The desktop, and this program again on it.
            use windows::Win32::System::Threading::*;
            unsafe {
                assert!(CreateDesktopW(w!("smoove-gap"), std::ptr::null(), std::ptr::null(), 0, GENERIC_ALL.0, std::ptr::null()) != 0);
                let mut line: Vec<u16> = format!("\"{}\" stage\0", a[0]).encode_utf16().collect();
                let mut name: Vec<u16> = "smoove-gap\0".encode_utf16().collect();
                let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_mut_ptr()), ..Default::default() };
                let mut pi = PROCESS_INFORMATION::default();
                CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi).unwrap();
                WaitForSingleObject(pi.hProcess, 40_000);
            }
        }
        "stage" => {
            let log = Arc::new(Mutex::new(vec![]));
            let kid = |exe: &str, role: &str| {
                let mut c = std::process::Command::new(exe).arg(role).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
                let (out, log) = (c.stdout.take().unwrap(), log.clone());
                std::thread::spawn(move || {
                    for l in BufReader::new(out).lines().map_while(std::result::Result::ok) {
                        log.lock().unwrap().push(l)
                    }
                });
                Kid { inn: c.stdin.take(), child: c }
            };
            let read = |what: &str| {
                ms(500);
                say(&format!("{what:<46} {}", std::mem::take(&mut *log.lock().unwrap()).join(", ")))
            };
            let me = a[0].clone();
            let folder = std::path::Path::new(&me).with_file_name("gap-explorer");
            let _ = std::fs::create_dir_all(&folder);
            let ex = folder.join("explorer.exe");
            std::fs::copy(&me, &ex).unwrap();
            let mut explorer = kid(ex.to_str().unwrap(), "explorer");
            ms(400);
            for touched in [false, true] {
                say(&format!("== an update while Smoove is away: {touched}"));
                let mut s = kid(&me, "smoove");
                ms(600);
                let mut p = kid(&me, "program");
                read("Smoove, then a program");
                p.tell("update");
                read("an update");
                let mut k = kid(&me, "keeper");
                ms(200);
                s.tell("stop");
                let _ = s.child.wait();
                read("Smoove ends");
                if touched {
                    p.tell("update");
                    read("an update while it is away");
                }
                let mut s = kid(&me, "smoove");
                read("Smoove starts again");
                say(&format!("   the keeper has left: {}", k.child.try_wait().unwrap().is_some()));
                p.tell("update");
                read("an update");
                s.tell("stop");
                let _ = s.child.wait();
                let _ = p.child.kill();
                read("end");
            }
            let _ = explorer.child.kill();
        }
        "keeper" => {
            let _ = tray::between(Duration::from_secs(5)).unwrap().join();
        }
        "explorer" => {
            let h = window(w!("Shell_TrayWnd"), Some(bar), None);
            let t = window(w!("MSTaskSwWClass"), Some(bar), Some(h));
            unsafe {
                SetPropW(h, w!("TaskbandHWND"), Some(HANDLE(t.0))).unwrap();
            }
            pump();
        }
        "program" => unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated"))).unwrap();
            let l: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).unwrap();
            l.HrInit().unwrap();
            LIST.set(Some(l));
            let h = util::id(window(w!("Program"), Some(program), None));
            std::thread::spawn(move || {
                for _ in std::io::stdin().lines() {
                    let _ = PostMessageW(Some(util::hwnd(h)), DO, WPARAM(0), LPARAM(0));
                }
            });
            pump();
        },
        _ => {
            tray::start(Arc::new(|e| {
                if let tray::Event::Buttons(_, b) = e {
                    say(&format!("SMOOVE has {} button: {}", b.len(), b.first().map_or("", |b| &b.tip)))
                }
            }));
            ms(200);
            unsafe {
                let f = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
                let mut pid = 0;
                GetWindowThreadProcessId(f, Some(&mut pid));
                let t = GetPropW(f, w!("TaskbandHWND"));
                say(&format!(
                    "first is ours: {}, its list {:?}, explorer's {:?}, bars {}",
                    pid == std::process::id(),
                    t.0,
                    smooth_platform::taskbar::explorer_bars().first().map(|h| GetPropW(*h, w!("TaskbandHWND")).0),
                    smooth_platform::taskbar::explorer_bars().len()
                ));
            }
            let _ = std::io::stdin().read_line(&mut String::new());
            tray::stop();
        }
    }
}
