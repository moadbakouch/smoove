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
    pub fn show(&mut self, work: Rect, zones: &[Rect], hovered: Option<usize>, accent_rgb: (u8, u8, u8), dark: bool) {
        let wx = work.x.round() as i32;
        let wy = work.y.round() as i32;
        let ww = work.w.round().max(1.0) as i32;
        let wh = work.h.round().max(1.0) as i32;
        let key = (wx, wy, ww, wh, hovered, zones.len());
        if self.hwnd != 0 && self.last_key == key {
            return;
        }
        self.last_key = key;
        if self.hwnd == 0 {
            let Some(h) = create_overlay_window() else { return };
            self.hwnd = h;
        }
        let buf = render_zones_bgra((wx, wy), (ww as u32, wh as u32), zones, hovered, accent_rgb, dark);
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

/// Snap an external top-level window into `target` (visible screen pixels), compensating invisible DWM borders.
pub fn snap_window(h: isize, target: Rect) {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindow(Some(w)).as_bool() {
            return;
        }
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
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

/// Premultiplied BGRA renderer for translucent rounded glass zone cards.
pub(crate) fn render_zones_bgra(origin: (i32, i32), size: (u32, u32), zones: &[Rect], hovered: Option<usize>, accent: (u8, u8, u8), dark: bool) -> Vec<u8> {
    let (ox, oy) = origin;
    let (w, h) = size;
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let premul = |r: u8, g: u8, b: u8, a: u8| -> [u8; 4] {
        let a32 = a as u32;
        [((b as u32 * a32) / 255) as u8, ((g as u32 * a32) / 255) as u8, ((r as u32 * a32) / 255) as u8, a]
    };
    let idle_fill = if dark { premul(24, 24, 28, 128) } else { premul(245, 245, 250, 148) };
    let idle_border = if dark { premul(255, 255, 255, 110) } else { premul(30, 30, 36, 95) };
    let hot_fill = premul(accent.0, accent.1, accent.2, 92);
    let hot_border = premul(accent.0, accent.1, accent.2, 235);

    for (idx, z) in zones.iter().enumerate() {
        let hot = hovered == Some(idx);
        let fill = if hot { hot_fill } else { idle_fill };
        let border = if hot { hot_border } else { idle_border };
        let x0 = (z.x.round() as i32 - ox).clamp(0, w as i32) as usize;
        let y0 = (z.y.round() as i32 - oy).clamp(0, h as i32) as usize;
        let x1 = (z.right().round() as i32 - ox).clamp(0, w as i32) as usize;
        let y1 = (z.bottom().round() as i32 - oy).clamp(0, h as i32) as usize;
        if x1 <= x0 + 8 || y1 <= y0 + 8 {
            continue;
        }
        let rad = 16i32;
        let bw = if hot { 3 } else { 2 };
        for py in y0..y1 {
            let dy_top = (py - y0) as i32;
            let dy_bot = (y1 - 1 - py) as i32;
            let row_off = py * (w as usize);
            for px in x0..x1 {
                let dx_l = (px - x0) as i32;
                let dx_r = (x1 - 1 - px) as i32;
                let edge_dist = dx_l.min(dx_r).min(dy_top).min(dy_bot);
                // Rounded corner clip check.
                let cx = if dx_l < rad {
                    rad - dx_l
                } else if dx_r < rad {
                    rad - dx_r
                } else {
                    0
                };
                let cy = if dy_top < rad {
                    rad - dy_top
                } else if dy_bot < rad {
                    rad - dy_bot
                } else {
                    0
                };
                let d2 = cx * cx + cy * cy;
                if cx > 0 && cy > 0 && d2 > rad * rad {
                    continue;
                }
                let is_border = if cx > 0 && cy > 0 { d2 >= (rad - bw) * (rad - bw) } else { edge_dist < bw };
                let off = (row_off + px) * 4;
                buf[off..off + 4].copy_from_slice(if is_border { &border } else { &fill });
            }
        }
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::ZoneLayout;
    use smooth_core::rect;

    #[test]
    fn renders_distinct_hovered_and_idle_zones() {
        let work = rect(0.0, 0.0, 400.0, 200.0);
        let zs = smooth_core::snap_zones::zones_for(work, ZoneLayout::Halves, 8.0);
        let buf = render_zones_bgra((0, 0), (400, 200), &zs, Some(1), (0x7A, 0xA2, 0xF7), true);
        let p0 = &buf[(100 * 400 + 80) * 4..(100 * 400 + 80) * 4 + 4];
        let p1 = &buf[(100 * 400 + 300) * 4..(100 * 400 + 300) * 4 + 4];
        assert!(p0[3] > 0 && p1[3] > 0);
        assert_ne!(p0, p1, "hovered zone should differ visually from idle zone");
    }
}
