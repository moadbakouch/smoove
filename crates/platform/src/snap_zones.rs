//! C6: Translucent click-through glass overlay for Window Zones (`Shift + drag`) and DWM-compensated window snapping.
use crate::util::hwnd;
use smooth_core::Rect;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Click-through, per-pixel alpha layered overlay window showing snap zones while Shift+dragging.
/// Allocated lazily on first use and destroyed when hidden/dropped so it uses 0 bytes at rest.
#[derive(Default)]
pub struct ZoneOverlay {
    hwnd: isize,
    last_key: (i32, i32, i32, i32, Option<usize>, usize),
}

impl ZoneOverlay {
    /// `draw` paints them in so many pixels, as premultiplied BGRA.
    pub fn show(&mut self, work: Rect, count: usize, hovered: Option<usize>, draw: impl FnOnce(u32, u32) -> Option<Vec<u8>>) {
        let wx = work.x.round() as i32;
        let wy = work.y.round() as i32;
        let ww = work.w.round().max(1.0) as i32;
        let wh = work.h.round().max(1.0) as i32;
        let key = (wx, wy, ww, wh, hovered, count);
        if self.hwnd != 0 && self.last_key == key {
            return;
        }
        if self.hwnd == 0 {
            let Some(h) = create_overlay_window() else { return };
            self.hwnd = h;
        }
        let Some(buf) = draw(ww as u32, wh as u32).filter(|b| b.len() == ww as usize * wh as usize * 4) else { return };
        self.last_key = key;
        present_layered(hwnd(self.hwnd), wx, wy, ww, wh, &buf);
    }

    pub fn hide(&mut self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = DestroyWindow(hwnd(self.hwnd));
            }
            self.hwnd = 0;
            self.last_key = (0, 0, 0, 0, None, 0);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.hwnd != 0
    }
}

impl Drop for ZoneOverlay {
    fn drop(&mut self) {
        self.hide();
    }
}

/// Snap an external top-level window into `target` (visible screen pixels), compensating invisible DWM borders
/// and re-applying once if crossing monitors with different DPI scales changed the frame insets.
pub fn snap_window(h: isize, target: Rect) {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindow(Some(w)).as_bool() {
            return;
        }
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        let apply = || {
            let (mut wr, mut vf) = (RECT::default(), RECT::default());
            let (dl, dt, dr, db) = if GetWindowRect(w, &mut wr).is_ok() && DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vf as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                ((vf.left - wr.left).max(0), (vf.top - wr.top).max(0), (wr.right - vf.right).max(0), (wr.bottom - vf.bottom).max(0))
            } else {
                (0, 0, 0, 0)
            };
            let x = target.x.round() as i32 - dl;
            let y = target.y.round() as i32 - dt;
            let width = (target.w.round() as i32 + dl + dr).max(120);
            let height = (target.h.round() as i32 + dt + db).max(90);
            let _ = SetWindowPos(w, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        };
        apply();
        let mut vf = RECT::default();
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vf as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
            let mismatch = (vf.left - target.x.round() as i32).abs() > 2
                || (vf.top - target.y.round() as i32).abs() > 2
                || ((vf.right - vf.left) - target.w.round() as i32).abs() > 2
                || ((vf.bottom - vf.top) - target.h.round() as i32).abs() > 2;
            if mismatch {
                apply();
            }
        }
    }
}

unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, w, l) }
}

fn create_overlay_window() -> Option<isize> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = w!("SmooveZonesOverlay");
        let wc = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: hinst.into(), lpszClassName: cls, ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            cls,
            w!("Smoove Zones"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        Some(crate::util::id(h))
    }
}

fn present_layered(h: HWND, x: i32, y: i32, w: i32, h_px: i32, bgra: &[u8]) {
    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h_px, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(Some(screen_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
            }
            let old = SelectObject(mem_dc, hbmp.into());
            let dst = POINT { x, y };
            let sz = SIZE { cx: w, cy: h_px };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(h, Some(screen_dc), Some(&dst), Some(&sz), Some(mem_dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(mem_dc, old);
            let _ = DeleteObject(hbmp.into());
        }
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }
}
