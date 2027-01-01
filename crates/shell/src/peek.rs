//! Live window Peek: shows a hovered window in its real place and size while dimming the rest.
//! Both windows are click-through, non-activating, excluded from Peek/Win+Tab, and automatically
//! destroyed by Windows if Smoove exits.
use smooth_core::color::{Color, Palette};
use smooth_platform::util::hwnd;
use std::sync::Once;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetStockObject, InvalidateRect, BLACK_BRUSH, HBRUSH, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("SmoovePeek");
static REGISTERED: Once = Once::new();

/// Marks that a colour was chosen: black is 0 too.
const CHOSEN: isize = 1 << 32;

unsafe extern "system" fn peek_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_ERASEBKGND {
        let c = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) };
        if c & CHOSEN != 0 {
            let mut r = RECT::default();
            unsafe {
                let _ = GetClientRect(h, &mut r);
                let b = CreateSolidBrush(COLORREF(c as u32));
                FillRect(HDC(w.0 as _), &r, b);
                let _ = DeleteObject(b.into());
            }
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn ensure_class() {
    REGISTERED.call_once(|| unsafe {
        if let Ok(hi) = GetModuleHandleW(None) {
            let wc = WNDCLASSW { lpfnWndProc: Some(peek_proc), hInstance: hi.into(), lpszClassName: CLASS, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
            let _ = RegisterClassW(&wc);
        }
    });
}

/// Manages the scrim and live DWM thumbnail window for Peek.
#[derive(Default)]
pub struct Peek {
    scrim: isize,
    preview: isize,
    thumb: isize,
    source: isize,
}

impl Peek {
    pub fn active(&self) -> Option<isize> {
        (self.source != 0).then_some(self.source)
    }

    fn ensure_windows(&mut self) -> bool {
        if self.scrim != 0 && self.preview != 0 {
            return true;
        }
        ensure_class();
        unsafe {
            let Ok(hi) = GetModuleHandleW(None) else { return false };
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            let Ok(scrim) = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None) else {
                return false;
            };
            let Ok(preview) = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None) else {
                let _ = DestroyWindow(scrim);
                return false;
            };
            let on = BOOL(1);
            for h in [scrim, preview] {
                let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
                let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
            }
            let _ = SetLayeredWindowAttributes(scrim, COLORREF(0), 140, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(preview, COLORREF(0), 255, LWA_ALPHA);
            self.scrim = scrim.0 as isize;
            self.preview = preview.0 as isize;
            true
        }
    }

    /// Show `src_hwnd` in its real visible frame, directly below `below_hwnd` (our bar/previews window).
    pub fn show(&mut self, src_hwnd: isize, below_hwnd: isize, c: &Palette) -> bool {
        if src_hwnd == 0 {
            self.hide();
            return false;
        }
        unsafe {
            let src = hwnd(src_hwnd);
            if !IsWindow(Some(src)).as_bool() || IsIconic(src).as_bool() {
                self.hide();
                return false;
            }
            let mut wr = RECT::default();
            if GetWindowRect(src, &mut wr).is_err() {
                self.hide();
                return false;
            }
            let mut vf = RECT::default();
            if DwmGetWindowAttribute(src, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vf as *mut _ as _, size_of::<RECT>() as u32).is_err() {
                vf = wr;
            }
            let vw = vf.right - vf.left;
            let vh = vf.bottom - vf.top;
            if vw <= 0 || vh <= 0 {
                self.hide();
                return false;
            }
            if !self.ensure_windows() {
                return false;
            }

            // Release any previous thumbnail first so GPU/DWM handles never accumulate.
            if self.thumb != 0 {
                let _ = DwmUnregisterThumbnail(self.thumb);
                self.thumb = 0;
            }

            let preview = hwnd(self.preview);
            let scrim = hwnd(self.scrim);
            // The veil over the rest has the colour of the glass.
            let veil = if c.dark { c.solid.mix(Color::BLACK, 0.5) } else { c.solid };
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as isize;
            let veil = CHOSEN | q(veil.b) << 16 | q(veil.g) << 8 | q(veil.r);
            if SetWindowLongPtrW(scrim, GWLP_USERDATA, veil) != veil {
                let _ = InvalidateRect(Some(scrim), None, true);
            }
            let Ok(thumb) = DwmRegisterThumbnail(preview, src) else {
                self.hide();
                return false;
            };
            let size = DwmQueryThumbnailSourceSize(thumb).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(thumb);
                self.hide();
                return false;
            }

            // Crop away invisible DWM resize borders so the visible frame maps 1:1.
            let crop_l = (vf.left - wr.left).max(0);
            let crop_t = (vf.top - wr.top).max(0);
            let crop_r = (wr.right - vf.right).max(0);
            let crop_b = (wr.bottom - vf.bottom).max(0);
            let rc_src = RECT { left: crop_l.min(size.cx - 1), top: crop_t.min(size.cy - 1), right: (size.cx - crop_r).max(crop_l + 1), bottom: (size.cy - crop_b).max(crop_t + 1) };
            let rc_dst = RECT { left: 0, top: 0, right: vw, bottom: vh };
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY,
                rcDestination: rc_dst,
                rcSource: rc_src,
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            if DwmUpdateThumbnailProperties(thumb, &props).is_err() {
                let _ = DwmUnregisterThumbnail(thumb);
                self.hide();
                return false;
            }

            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vsw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let vsh = GetSystemMetrics(SM_CYVIRTUALSCREEN);

            let after = if below_hwnd != 0 { hwnd(below_hwnd) } else { HWND_TOPMOST };
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(preview, Some(after), vf.left, vf.top, vw, vh, flags);
            let _ = SetWindowPos(scrim, Some(preview), vx, vy, vsw, vsh, flags);
            self.thumb = thumb;
            self.source = src_hwnd;
            true
        }
    }

    /// End Peek immediately and release its DWM thumbnail handle.
    pub fn hide(&mut self) {
        unsafe {
            if self.thumb != 0 {
                let _ = DwmUnregisterThumbnail(self.thumb);
                self.thumb = 0;
            }
            if self.preview != 0 {
                let _ = ShowWindow(hwnd(self.preview), SW_HIDE);
            }
            if self.scrim != 0 {
                let _ = ShowWindow(hwnd(self.scrim), SW_HIDE);
            }
        }
        self.source = 0;
    }
}

impl Drop for Peek {
    fn drop(&mut self) {
        self.hide();
        unsafe {
            if self.preview != 0 {
                let _ = DestroyWindow(hwnd(self.preview));
                self.preview = 0;
            }
            if self.scrim != 0 {
                let _ = DestroyWindow(hwnd(self.scrim));
                self.scrim = 0;
            }
        }
    }
}
