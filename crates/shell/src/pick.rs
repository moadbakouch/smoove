//! Picking a file, and picking a colour from the screen.
use crate::jobs::{Link, Msg};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, AtomicU8, Ordering::SeqCst};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Blocks, so call it on its own thread. Picks a single filesystem folder.
pub fn folder() -> Option<String> {
    unsafe {
        CoUninitialize();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let opts = d.GetOptions().ok()?;
        d.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(None).ok()?;
        d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(smooth_platform::util::take)
    }
}
/// Blocks, so call it on its own thread.
pub fn file() -> Option<String> {
    open_file(tr("Picture"), w!("*.png;*.ico;*.jpg;*.jpeg;*.webp;*.bmp"))
}
/// Blocks, so call it on its own thread.
pub fn sound() -> Option<String> {
    open_file(tr("Sound"), w!("*.mp3;*.wav;*.m4a;*.aac;*.flac;*.wma;*.ogg;*.opus"))
}
/// Blocks, so call it on its own thread.
pub fn exe() -> Option<String> {
    open_file(tr("Application"), w!("*.exe"))
}
/// Blocks, so call it on its own thread. A program that is used in a terminal.
pub fn tool() -> Option<String> {
    open_file(tr("Application"), w!("*.exe;*.cmd;*.bat"))
}
/// Blocks, so call it on its own thread. Keeps `.lnk` paths intact instead of resolving their targets.
pub fn app_or_shortcut() -> Option<String> {
    unsafe {
        CoUninitialize();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        if let Ok(opts) = d.GetOptions() {
            let _ = d.SetOptions(opts | FOS_NODEREFERENCELINKS);
        }
        let app_name = HSTRING::from(tr("Apps & shortcuts"));
        let all_name = HSTRING::from(tr("All files"));
        d.SetFileTypes(&[
            COMDLG_FILTERSPEC { pszName: PCWSTR(app_name.as_ptr()), pszSpec: w!("*.exe;*.lnk;*.bat;*.cmd;*.url") },
            COMDLG_FILTERSPEC { pszName: PCWSTR(all_name.as_ptr()), pszSpec: w!("*.*") },
        ])
        .ok()?;
        d.Show(None).ok()?;
        d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(smooth_platform::util::take)
    }
}
fn open_file(label: &str, spec: PCWSTR) -> Option<String> {
    unsafe {
        CoUninitialize();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let name = HSTRING::from(label);
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: spec }]).ok()?;
        d.Show(None).ok()?;
        d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(smooth_platform::util::take)
    }
}

/// As many as somebody likes. Blocks, so call it on its own thread.
pub fn several(label: &str, spec: &str) -> Vec<String> {
    let show = || unsafe {
        CoUninitialize();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        d.SetOptions(d.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
        let (name, spec) = (HSTRING::from(label), HSTRING::from(spec));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }])?;
        d.Show(None)?;
        let all = d.GetResults()?;
        (0..all.GetCount()?).map(|i| all.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH).map(smooth_platform::util::take)).collect::<Result<Vec<_>>>()
    };
    show().unwrap_or_default()
}

/// Where the pointer is while a colour is being picked: x above, y below.
static AT: AtomicI64 = AtomicI64::new(0);
static STATE: AtomicU8 = AtomicU8::new(IDLE);
static PICK_CURSOR: AtomicIsize = AtomicIsize::new(0);
static HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_TID: AtomicU32 = AtomicU32::new(0);
static HOOK_DONE: AtomicBool = AtomicBool::new(true);
const IDLE: u8 = 0;
const LOOKING: u8 = 1;
const TAKEN: u8 = 2;
const DROPPED: u8 = 3;

/// Build a 32×32 high-contrast precision crosshair cursor (hotspot `(16, 16)`) with an open 3×3
/// transparent center so the exact target pixel is completely unobstructed, framed by crisp 1-px
/// white arms with a 1-px black outline for maximum contrast on both dark and light surfaces.
fn create_crosshair_cursor() -> Option<HCURSOR> {
    const N: i32 = 32;
    const CENTER: i32 = 16;
    const WHITE: u32 = 0xFFFF_FFFF;
    const BLACK: u32 = 0xFF00_0000;
    const CLEAR: u32 = 0x0000_0000;

    let mut pixels = [CLEAR; (N * N) as usize];
    let mut set = |x: i32, y: i32, color: u32| {
        if (0..N).contains(&x) && (0..N).contains(&y) {
            pixels[(y * N + x) as usize] = color;
        }
    };

    // Draw black 1-px outline around all 4 arms (leaving a crisp open 3×3 center 15..=17).
    for x in (3..=14).chain(18..=29) {
        for dy in -1..=1 {
            set(x, CENTER + dy, BLACK);
        }
    }
    for y in (3..=14).chain(18..=29) {
        for dx in -1..=1 {
            set(CENTER + dx, y, BLACK);
        }
    }
    // Draw crisp 1-px white core lines inside the arms.
    for x in (4..=13).chain(19..=28) {
        set(x, CENTER, WHITE);
    }
    for y in (4..=13).chain(19..=28) {
        set(CENTER, y, WHITE);
    }

    // Monochrome AND mask: bit=1 where transparent, bit=0 where opaque (4 bytes per 32-px row).
    let mut mask = [0xFFu8; (N * (N / 8)) as usize];
    for y in 0..N {
        for x in 0..N {
            if pixels[(y * N + x) as usize] != CLEAR {
                let byte_idx = (y * (N / 8) + x / 8) as usize;
                mask[byte_idx] &= !(0x80 >> (x % 8));
            }
        }
    }

    unsafe {
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = N;
        bmi.bmiHeader.biHeight = -N; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits = std::ptr::null_mut();
        let Ok(color_bmp) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());

        let mask_bmp = CreateBitmap(N, N, 1, 1, Some(mask.as_ptr() as _));
        if mask_bmp.is_invalid() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }

        let info = ICONINFO { fIcon: BOOL(0), xHotspot: CENTER as u32, yHotspot: CENTER as u32, hbmMask: mask_bmp, hbmColor: color_bmp };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        icon.map(|ic| HCURSOR(ic.0))
    }
}

unsafe extern "system" fn cursor_wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            let cur = PICK_CURSOR.load(SeqCst);
            if cur != 0 {
                unsafe { SetCursor(Some(HCURSOR(cur as _))) };
                return LRESULT(1);
            }
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        // Fallback click handlers directly on the overlay window so picking/cancelling STILL works
        // even if Windows UIPI blocks `WH_MOUSE_LL` when an elevated window has focus!
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if STATE.load(SeqCst) == LOOKING => return LRESULT(0),
        WM_LBUTTONUP if STATE.load(SeqCst) == LOOKING => {
            let (x, y) = smooth_platform::util::cursor();
            AT.store((x as i64) << 32 | y as u32 as i64, SeqCst);
            return finish(TAKEN);
        }
        WM_RBUTTONUP if STATE.load(SeqCst) == LOOKING => {
            return finish(DROPPED);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Invisible topmost window spanning the entire virtual desktop that routes `WM_SETCURSOR`
/// to our precision crosshair without modifying global system cursors and without tinting
/// screen reads (`WDA_EXCLUDEFROMCAPTURE` excludes it from `GetPixel`).
unsafe fn create_cursor_overlay(cursor: HCURSOR) -> Option<HWND> {
    let class = w!("SmooveColorPickerCursor");
    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None).ok()?.into() };
    // Leave `hCursor` null on the class so a destroyed cursor handle is never cached across runs;
    // `WM_SETCURSOR` always sets the live `PICK_CURSOR`.
    let wc = WNDCLASSW { style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(cursor_wnd_proc), hInstance: hinst, lpszClassName: class, ..Default::default() };
    unsafe {
        let _ = RegisterClassW(&wc);
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP | WS_VISIBLE, vx, vy, vw, vh, None, None, Some(hinst), None).ok()?;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        SetCursor(Some(cursor));
        Some(hwnd)
    }
}

fn under(x: i32, y: i32) -> Option<Color> {
    unsafe {
        let dc = GetDC(None);
        if dc.is_invalid() {
            return None;
        }
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        if c == 0xFFFF_FFFF {
            return None;
        }
        Some(smooth_core::color::rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff)))
    }
}
fn finish(state: u8) -> LRESULT {
    let _ = STATE.compare_exchange(LOOKING, state, SeqCst, SeqCst);
    unsafe { PostQuitMessage(0) };
    LRESULT(1)
}
// Reading a pixel can take a whole frame, and every movement of the mouse waits for this
// function. So it only writes down where the pointer is.
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && STATE.load(SeqCst) == LOOKING {
            let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
            AT.store((p.x as i64) << 32 | p.y as u32 as i64, SeqCst);
            match w.0 as u32 {
                // Both the press and the release are ours, so nothing under the pointer is clicked.
                WM_LBUTTONDOWN | WM_RBUTTONDOWN => return LRESULT(1),
                WM_LBUTTONUP => return finish(TAKEN),
                WM_RBUTTONUP => return finish(DROPPED),
                _ => {}
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let msg = w.0 as u32;
        if code == HC_ACTION as i32 && STATE.load(SeqCst) == LOOKING && matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) && (*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode == VK_ESCAPE.0 as u32 {
            return finish(DROPPED);
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn signal_hook_stop() {
    let h = HOOK_HWND.load(SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    let tid = HOOK_TID.load(SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Follow the pointer until a click, Esc or the right button.
pub fn colour(link: &Link) {
    if STATE.compare_exchange(IDLE, LOOKING, SeqCst, SeqCst).is_err() {
        return;
    }
    let (x, y) = smooth_platform::util::cursor();
    AT.store((x as i64) << 32 | y as u32 as i64, SeqCst);
    HOOK_DONE.store(false, SeqCst);
    HOOK_HWND.store(0, SeqCst);
    HOOK_TID.store(0, SeqCst);
    smooth_platform::util::thread("colour hook", || unsafe {
        let mut m = MSG::default();
        // Force creation of the thread message queue BEFORE publishing HOOK_TID / HOOK_HWND.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let custom_cursor = create_crosshair_cursor();
        let active_cursor = custom_cursor.or_else(|| LoadCursorW(None, IDC_CROSS).ok());
        if let Some(cur) = active_cursor {
            PICK_CURSOR.store(cur.0 as isize, SeqCst);
        }
        let overlay = active_cursor.and_then(|cur| create_cursor_overlay(cur));
        if let Some(hwnd) = overlay {
            HOOK_HWND.store(hwnd.0 as isize, SeqCst);
        }
        HOOK_TID.store(GetCurrentThreadId(), SeqCst);
        let hooks = [SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0), SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0)];
        if hooks.iter().all(|h| h.is_ok()) && STATE.load(SeqCst) == LOOKING {
            while STATE.load(SeqCst) == LOOKING && GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        } else if !hooks.iter().all(|h| h.is_ok()) {
            let _ = STATE.compare_exchange(LOOKING, DROPPED, SeqCst, SeqCst);
        }
        for h in hooks.into_iter().flatten() {
            let _ = UnhookWindowsHookEx(h);
        }
        if let Some(hwnd) = overlay {
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
        }
        HOOK_HWND.store(0, SeqCst);
        PICK_CURSOR.store(0, SeqCst);
        HOOK_TID.store(0, SeqCst);
        if let Some(cur) = custom_cursor {
            let _ = DestroyIcon(HICON(cur.0));
        }
        HOOK_DONE.store(true, SeqCst);
    });
    let link = link.clone();
    smooth_platform::util::thread("colour", move || {
        let mut last = None;
        loop {
            // Escape backup: even if Windows UIPI blocks `WH_KEYBOARD_LL` over an elevated window,
            // polling `GetAsyncKeyState(VK_ESCAPE)` guarantees Esc ALWAYS exits and destroys the overlay!
            if STATE.load(SeqCst) == LOOKING && unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0 {
                let _ = STATE.compare_exchange(LOOKING, DROPPED, SeqCst, SeqCst);
                signal_hook_stop();
            }
            let state = STATE.load(SeqCst);
            let at = AT.load(SeqCst);
            let (x, y) = ((at >> 32) as i32, at as i32);
            if state == DROPPED {
                signal_hook_stop();
                link.send(Msg::Picked(None));
                break;
            }
            // What is under a resting pointer may change as well.
            if let Some(col) = under(x, y) {
                let now = (col, x, y, state == TAKEN);
                if last != Some(now) {
                    last = Some(now);
                    link.send(Msg::Picked(last));
                }
            } else if state == TAKEN {
                link.send(Msg::Picked(None));
            }
            if state == TAKEN {
                signal_hook_stop();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        // Wait until the hook thread finishes destroying the overlay & cursor before resetting STATE to IDLE.
        for _ in 0..100 {
            if HOOK_DONE.load(SeqCst) {
                break;
            }
            signal_hook_stop();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        STATE.store(IDLE, SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precision_crosshair_cursor_creates_and_destroys_cleanly() {
        let cur = create_crosshair_cursor().expect("CreateIconIndirect should succeed");
        assert!(!cur.0.is_null());
        unsafe {
            assert!(DestroyIcon(HICON(cur.0)).is_ok());
        }
    }
}
