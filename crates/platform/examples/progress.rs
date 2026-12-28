//! What does `ITaskbarList` send for progress, badges, attention and tabs? Everything happens on a desktop of its own that nobody sees.
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows_core::link!("user32.dll" "system" fn CreateDesktopW(name: PCWSTR, device: *const u16, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize);
windows_core::link!("user32.dll" "system" fn SetThreadDesktop(h: isize) -> BOOL);

unsafe extern "system" fn bar(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m >= WM_USER {
            println!("   WM_USER + {}  w {:#x}  l {:#x}", m as i64 - WM_USER as i64, w.0, l.0);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}
unsafe fn window(class: PCWSTR, style: WINDOW_STYLE) -> HWND {
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(bar), lpszClassName: class, ..Default::default() });
        CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("x"), style, 0, 0, 200, 100, None, None, None, None).unwrap()
    }
}
fn main() {
    unsafe {
        let d = CreateDesktopW(w!("smoove-progress"), std::ptr::null(), std::ptr::null(), 0, 0x1ff, std::ptr::null());
        let run = move || {
            assert!(SetThreadDesktop(d).as_bool());
            let t = window(w!("Shell_TrayWnd"), WS_POPUP);
            let list = window(w!("MSTaskSwWClass"), WS_POPUP);
            SetPropW(t, w!("TaskbandHWND"), Some(HANDLE(list.0))).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        };
        std::thread::spawn(run);
        std::thread::sleep(Duration::from_millis(300));
        let work = std::thread::spawn(move || {
            assert!(SetThreadDesktop(d).as_bool());
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let h = window(w!("Program"), WS_OVERLAPPEDWINDOW);
            let tab = window(w!("Program2"), WS_OVERLAPPEDWINDOW);
            println!("window {:#x} tab {:#x}", h.0 as usize, tab.0 as usize);
            let l: ITaskbarList4 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).unwrap();
            l.HrInit().unwrap();
            let icon = LoadIconW(None, IDI_APPLICATION).unwrap();
            println!("icon {:#x}", icon.0 as usize);
            let step = |s: &str, r: Result<()>| {
                std::thread::sleep(Duration::from_millis(60));
                println!("{s} {}", if r.is_ok() { "" } else { "FAILED" });
            };
            for (a, b) in [(0u64, 100u64), (1, 3), (50, 100), (100, 100), (3_000_000_000, 4_000_000_000), (200, 100)] {
                step(&format!("^ value {a} of {b}"), l.SetProgressValue(h, a, b));
            }
            for (n, s) in [("nothing", TBPF_NOPROGRESS), ("unknown length", TBPF_INDETERMINATE), ("normal", TBPF_NORMAL), ("error", TBPF_ERROR), ("paused", TBPF_PAUSED)] {
                step(&format!("^ state {n}"), l.SetProgressState(h, s));
            }
            step("^ badge", l.SetOverlayIcon(h, icon, w!("3 new")));
            step("^ badge without text", l.SetOverlayIcon(h, icon, None));
            step("^ no badge", l.SetOverlayIcon(h, HICON::default(), None));
            step("^ register tab", l.RegisterTab(tab, h));
            step("^ tab order", l.SetTabOrder(tab, HWND::default()));
            step("^ tab active", l.SetTabActive(tab, h, 0));
            step("^ unregister tab", l.UnregisterTab(tab));
            step("^ mark full screen", l.MarkFullscreenWindow(h, true));
            step("^ delete", l.DeleteTab(h));
            step("^ add", l.AddTab(h));
        });
        let _ = work.join();
    }
}
