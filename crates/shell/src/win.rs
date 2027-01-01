//! Windows and their messages. A window procedure only writes down what happened; the program
//! reads it later, so nothing is ever called back in the middle of something else.
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// What happened, in the order it happened. The first number is the window, points are desktop pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Move(isize, i32, i32),
    Leave(isize),
    Press(isize, Button, i32, i32),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of a drag.
    Lost,
    Wheel(isize, i32, i32, i32),
    Key(u16),
    Char(char),
    Active(isize, bool),
    /// The window of the settings was moved, or is on a screen with another scale.
    Moved(isize),
    Close(isize),
    /// The shell hook: code and window.
    Shell(u32, isize),
    Clipboard,
    Settings(u32),
    Display,
    /// Woke up from sleep.
    Resumed,
    /// A USB or hardware device was plugged in or removed (`WM_DEVICECHANGE`).
    DeviceChange,
    /// The screen went on or off, or the session was locked or unlocked.
    /// The display is on.
    Visible(bool),
    Locked(bool),
    Power,
    Explorer,
    /// Explorer reported that appbar positions changed (`ABN_POSCHANGED`).
    Strip,
    /// The session ends; keep what must be kept.
    Ending,
    /// Another instance was started with this request.
    Call(Call),
    /// Files or text dragged over a window; `None` when it leaves.
    Drag(isize, Option<(i32, i32)>),
    Drop(crate::incoming::Fell),
    Rehearse(usize, usize),
    /// Which files are being dragged over us.
    Carries(Vec<String>),
    /// A screen reader or another tool wants something from the place with this number.
    Ask(isize, usize, crate::uia::Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Show = 1,
    Quit = 2,
    PhoneMirror = 3,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static TEXT_CURSOR: Cell<bool> = const { Cell::new(false) };
    /// 0 = off, 1 = horizontal (`IDC_SIZEWE`), 2 = vertical (`IDC_SIZENS`).
    static EDGE_CURSOR: Cell<u8> = const { Cell::new(0) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
    static WATCHED: Cell<isize> = const { Cell::new(0) };
    static IDS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
    /// How tall the part is by which the window of the settings can be moved, and what in it is not.
    static TITLE: RefCell<(i32, Vec<RECT>)> = const { RefCell::new((0, Vec::new())) };
}

pub const WAKE: u32 = WM_APP + 1;
/// Callback of the reserved strips.
pub const STRIP: u32 = WM_APP + 2;

/// A step of a drag in a test.
const REHEARSE: u32 = WM_APP + 3;
/// A shortcut in a test, which has no keyboard hook.
const REHEARSE_KEY: u32 = WM_APP + 4;

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        if let (Ev::Move(a, ..), Some(Ev::Move(b, ..))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        if let (Ev::Drag(a, Some(_)), Some(Ev::Drag(b, Some(_)))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        q.push_back(e);
    });
    // Many messages are sent, not posted, and `GetMessageW` handles those without returning. A
    // posted one makes it return, so that the event is not left until something else happens.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
/// The pointer over text: a text cursor.
pub fn text_cursor(on: bool) {
    if TEXT_CURSOR.replace(on) != on {
        show_cursor();
    }
}
/// The pointer over the edge of a pill that can be resized: arrows to both sides (or top/bottom when vertical).
pub fn edge_cursor(on: bool) {
    edge_cursor_axis(on, false);
}
pub fn edge_cursor_axis(on: bool, vertical: bool) {
    let next = if !on {
        0
    } else if vertical {
        2
    } else {
        1
    };
    if EDGE_CURSOR.replace(next) != next {
        show_cursor();
    }
}
fn show_cursor() {
    let shape = match EDGE_CURSOR.get() {
        1 => IDC_SIZEWE,
        2 => IDC_SIZENS,
        _ if TEXT_CURSOR.get() => IDC_IBEAM,
        _ => IDC_ARROW,
    };
    unsafe {
        if let Ok(c) = LoadCursorW(None, shape) {
            SetCursor(Some(c));
        }
    }
}

fn call_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("SmooveShellCall")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let screen = |x: i32, y: i32| {
            let mut p = POINT { x, y };
            let _ = ClientToScreen(h, &mut p);
            (p.x, p.y)
        };
        let button = |ev: fn(isize, Button, i32, i32) -> Ev, b| {
            let (sx, sy) = screen(x, y);
            push(ev(me, b, sx, sy));
        };
        let (press, release) = (|b| button(Ev::Press, b), |b| button(Ev::Release, b));
        let [shell, explorer, call] = IDS.get();
        match m {
            WM_MOUSEMOVE => {
                if WATCHED.replace(me) != me {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                let (sx, sy) = screen(x, y);
                push(Ev::Move(me, sx, sy));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set(0);
                push(Ev::Leave(me));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => press(Button::Left),
            WM_RBUTTONDOWN => press(Button::Right),
            WM_MBUTTONDOWN => press(Button::Middle),
            WM_LBUTTONUP => release(Button::Left),
            WM_RBUTTONUP => release(Button::Right),
            WM_MBUTTONUP => release(Button::Middle),
            WM_CAPTURECHANGED => push(Ev::Lost),
            WM_MOUSEWHEEL => {
                push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, x, y));
            }
            WM_SETCURSOR => {
                show_cursor();
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(Ev::Key(w.0 as u16));
                // Block Alt+F4 and F10 menu activation, but forward all other WM_SYSKEYDOWN (e.g. Alt+Shift layout switch) to Windows.
                if m == WM_KEYDOWN || matches!(VIRTUAL_KEY(w.0 as u16), VK_F4 | VK_F10) {
                    return LRESULT(0);
                }
                return DefWindowProcW(h, m, w, l);
            }
            WM_SYSCOMMAND if matches!(w.0 & 0xfff0, x if x == SC_CLOSE as usize || x == SC_KEYMENU as usize) => return LRESULT(0),
            WM_CLOSE => return LRESULT(0),
            WM_INPUTLANGCHANGE => {
                push(Ev::Shell(8, me));
                return DefWindowProcW(h, m, w, l);
            }
            REHEARSE_KEY => push(Ev::Rehearse(w.0, l.0 as usize)),
            REHEARSE => return LRESULT(crate::drop::rehearse(me, w.0, x, y)),
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        push(Ev::Char(c));
                    }
                }
            }
            WM_ACTIVATE => {
                push(Ev::Active(me, w.0 & 0xffff != WA_INACTIVE as usize));
                // This is what gives the window the keyboard.
                return DefWindowProcW(h, m, w, l);
            }
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            WM_SETTINGCHANGE => push(Ev::Settings(w.0 as u32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(Ev::Display),
            WM_POWERBROADCAST => match w.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Ev::Resumed),
                PBT_POWERSETTINGCHANGE if l.0 != 0 => {
                    let s = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE && s.DataLength >= 1 {
                        push(Ev::Visible(s.Data[0] != 0));
                    } else {
                        push(Ev::Power);
                    }
                }
                _ => push(Ev::Power),
            },
            WM_DEVICECHANGE if w.0 == 0x0007 || w.0 == 0x8000 || w.0 == 0x8004 => {
                push(Ev::DeviceChange);
            }
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => push(Ev::Locked(true)),
                WTS_SESSION_UNLOCK => push(Ev::Locked(false)),
                _ => {}
            },
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                return LRESULT(1);
            }
            WM_ENDSESSION if w.0 != 0 => smooth_platform::taskbar::give_back(std::time::Duration::from_secs(2)),
            WM_GETOBJECT => {
                if let Some(r) = crate::uia::answer(h, w, l) {
                    return r;
                }
                return DefWindowProcW(h, m, w, l);
            }
            // ABN_POSCHANGED (1): Explorer recalculated the work area; check our strip.
            // ABN_FULLSCREENAPP (2) and friends: look at the windows again.
            STRIP if w.0 == 1 => push(Ev::Strip),
            STRIP => push(Ev::Shell(4, 0)),
            _ if m == shell && shell != 0 => push(Ev::Shell(w.0 as u32, l.0)),
            _ if m == explorer && explorer != 0 => push(Ev::Explorer),
            _ if m == call && call != 0 => push(Ev::Call(match w.0 {
                x if x == Call::Quit as usize => Call::Quit,
                x if x == Call::PhoneMirror as usize => Call::PhoneMirror,
                _ => Call::Show,
            })),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

/// The settings are a window like any other: it can be moved, minimised, covered and left open. Only its
/// frame is ours, because the whole of it is painted.
unsafe extern "system" fn desk_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        match m {
            WM_NCCALCSIZE => LRESULT(0),
            WM_NCHITTEST => {
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                let bar = TITLE.with_borrow(|(tall, holes)| p.y < *tall && !holes.iter().any(|r| (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)));
                LRESULT(if bar { HTCAPTION } else { HTCLIENT } as isize)
            }
            // Without this Windows paints its own title over ours.
            WM_NCACTIVATE => DefWindowProcW(h, m, w, LPARAM(-1)),
            WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
            WM_CLOSE => {
                push(Ev::Close(me));
                LRESULT(0)
            }
            // Alt alone would open a menu that is not there.
            WM_SYSCOMMAND if w.0 & 0xfff0 == SC_KEYMENU as usize => LRESULT(0),
            WM_SYSCOMMAND => DefWindowProcW(h, m, w, l),
            WM_SYSKEYDOWN => {
                push(Ev::Key(w.0 as u16));
                if matches!(VIRTUAL_KEY(w.0 as u16), VK_F4 | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LMENU | VK_RMENU | VK_MENU) {
                    DefWindowProcW(h, m, w, l)
                } else {
                    LRESULT(0)
                }
            }
            WM_MOVE | WM_SIZE | WM_DPICHANGED => {
                push(Ev::Moved(me));
                LRESULT(0)
            }
            _ => proc(h, m, w, l),
        }
    }
}
/// `tall`: from the top of the window; `holes`: what can be clicked there.
pub fn title_bar(tall: i32, holes: Vec<RECT>) {
    TITLE.set((tall, holes));
}
/// Not shown yet, so that nobody sees it empty.
pub fn desk(name: &str, x: i32, y: i32, w: i32, h: i32, dark: bool) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let win = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            DESK,
            &HSTRING::from(name),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hi.into()),
            None,
        )?;
        use windows::Win32::Graphics::Dwm::*;
        let set = |what, v: u32| {
            let _ = DwmSetWindowAttribute(win, what, &v as *const _ as _, 4);
        };
        set(DWMWA_USE_HOSTBACKDROPBRUSH, 1);
        // The corners are ours. What Windows cuts off is smaller, and its shadow would show in what is left.
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32);
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
        // Ours is part of the picture.
        set(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let _ = SetWindowPos(win, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        Ok(id(win))
    }
}
/// Out of sight, though Windows takes it for open: it can have the keyboard and is painted.
pub fn cloak(h: isize, on: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let v = on as u32;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_CLOAK, &v as *const _ as _, 4);
    }
}
/// `None` while it is minimised.
pub fn bounds(h: isize) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd(h), &mut r).ok()?;
        (!IsIconic(hwnd(h)).as_bool()).then_some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}
pub fn minimize(h: isize) {
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_MINIMIZE);
    }
}

pub const CLASS: PCWSTR = w!("SmooveShell");
const DESK: PCWSTR = w!("SmooveWindow");
const HOST: PCWSTR = w!("SmooveShellHost");

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        IDS.set([RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated")), call_message()]);
        for name in [CLASS, HOST] {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        let icon = LoadIconW(Some(hi.into()), PCWSTR(1 as _)).unwrap_or_default();
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(desk_proc), hInstance: hi.into(), lpszClassName: DESK, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: icon, ..Default::default() };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        Ok(())
    }
}

/// Instances with different data are different programs.
fn home() -> HSTRING {
    smooth_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        let _ = RegisterShellHookWindow(h);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_POWERSCHEME_PERSONALITY, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        // Another instance may run without our rights, or with more.
        let _ = ChangeWindowMessageFilterEx(h, call_message(), MSGFLT_ALLOW, None);
        smooth_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}

/// A pair of windows for one screen: one covering it that shows things and lets every click through,
/// and one invisible window sized tightly to its active region so fullscreen detectors (such as live
/// wallpaper engines and Windows itself) do not mistake a focused panel for a fullscreen app.
pub fn pair(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize)> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let common = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let show = CreateWindowExW(common | WS_EX_TRANSPARENT | WS_EX_LAYERED, CLASS, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA);
        let input = CreateWindowExW(common, CLASS, &HSTRING::from(smooth_core::APP), WS_POPUP, x, y, 1, 1, None, None, Some(hi.into()), None).inspect_err(|_| destroy(id(show)))?;
        SetWindowRgn(input, Some(CreateRectRgn(0, 0, 0, 0)), false);
        for h in [show, input] {
            // They cover the whole screen, but are not a program in full screen. Without this mark Windows takes them for one,
            // turns on "do not disturb" by itself, and notifications arrive without a sound.
            let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let on = BOOL(1);
            use windows::Win32::Graphics::Dwm::*;
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            // Neither shows up in Win+Tab, and "show desktop" leaves them alone.
            let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
        }
        Ok((id(show), id(input)))
    }
}
/// Move and resize a window without activating or redrawing it.
pub fn place(h: isize, x: i32, y: i32, w: i32, h_px: i32) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), None, x, y, w, h_px, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOOWNERZORDER);
    }
}
/// Let the window take clicks in these rounded boxes (`left, top, right, bottom, radius`) only.
pub fn region(input: isize, origin: (i32, i32), boxes: &[(i32, i32, i32, i32, i32)]) {
    let (ox, oy) = origin;
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for (l, t, r, b, q) in boxes {
            let one = CreateRoundRectRgn(*l - ox, *t - oy, *r - ox + 1, *b - oy + 1, *q * 2, *q * 2);
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        SetWindowRgn(hwnd(input), Some(all), false);
    }
}
pub fn visible(h: isize, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd(h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn raise(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
pub fn destroy(h: isize) {
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// Make the thread that owns a window look at the list of events.
pub fn nudge(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_NULL, WPARAM(0), LPARAM(0));
    }
}
/// Does one of our windows hold the mouse?
pub fn captured() -> bool {
    holder() != 0
}
/// Which one, or 0.
pub fn holder() -> isize {
    id(unsafe { GetCapture() })
}
pub fn capture(h: Option<isize>) {
    unsafe {
        match h {
            Some(h) => {
                SetCapture(hwnd(h));
            }
            None => {
                let _ = ReleaseCapture();
            }
        }
    }
}
/// Take the keyboard.
pub fn focus(h: isize) {
    unsafe {
        let w = hwnd(h);
        smooth_platform::util::earn_foreground();
        if !SetForegroundWindow(w).as_bool() || GetForegroundWindow() != w {
            SwitchToThisWindow(w, true);
        }
        let _ = SetFocus(Some(w));
    }
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Global physical key/button state across all processes (unlike `GetKeyState`, works when another app owns input).
pub fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}
/// Logical primary mouse button state (respects Windows' swapped left/right mouse buttons setting).
pub fn primary_mouse_down() -> bool {
    let vk = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 } { VK_RBUTTON } else { VK_LBUTTON };
    down(vk)
}
/// Tell the input method where the caret is, so its window opens next to it.
pub fn caret(h: isize, x: i32, y: i32, height: i32) {
    use windows::Win32::UI::Input::Ime::*;
    unsafe {
        let c = ImmGetContext(hwnd(h));
        if !c.is_invalid() {
            let p = POINT { x, y };
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, rcArea: Default::default() });
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: p, rcArea: RECT { left: x, top: y, right: x + 1, bottom: y + height } });
            let _ = ImmReleaseContext(hwnd(h), c);
        }
    }
}

/// Whether an instance is running and has come far enough to be spoken to.
pub fn there() -> bool {
    unsafe { FindWindowW(HOST, &home()).is_ok() }
}
/// Send a request to the instance that is already running.
pub fn call(c: Call) -> Option<u32> {
    unsafe {
        let h = FindWindowW(HOST, &home()).ok()?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        PostMessageW(Some(h), call_message(), WPARAM(c as usize), LPARAM(0)).ok().map(|_| pid)
    }
}
