//! C5: Screenshot selection overlay (`Win + Shift + S`) — frozen multi-monitor capture,
//! area / window / full-screen modes, 4x magnifier loupe, pixel-size badge, and inline
//! pen / arrow / blur / crop annotation tools.
use crate::image::Pixels;
use smooth_core::snip::{blur_rect_bgra, crop_bgra, draw_arrow_bgra, draw_line_bgra, SnipMode, SnipRect, SnipTool};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    ACTIVE.load(Relaxed)
}

/// Snapshot of the entire virtual desktop in physical screen pixels.
pub struct VirtualCapture {
    pub ox: i32,
    pub oy: i32,
    pub pixels: Pixels,
    pub monitors: Vec<SnipRect>,
    pub windows: Vec<SnipRect>,
}

/// Capture the full virtual desktop (all monitors) into a 32-bit BGRA buffer.
/// Protected video surfaces remain black naturally (just like Windows Snipping Tool).
pub fn capture_virtual_screen() -> Option<VirtualCapture> {
    unsafe {
        let ox = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let oy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        let len = crate::image::checked_buf_len(w as u32, h as u32)?;
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(Some(screen_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        };
        let old = SelectObject(mem_dc, hbmp.into());
        let ok = BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), ox, oy, SRCCOPY).is_ok();
        let mut bgra = vec![0u8; len];
        if ok && !bits.is_null() {
            std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), len);
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        if !ok {
            return None;
        }

        // Collect monitor bounds relative to (ox, oy).
        let mut monitors: Vec<SnipRect> = Vec::new();
        unsafe extern "system" fn mon_cb(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL {
            unsafe {
                let (ox, oy, list) = &mut *(l.0 as *mut (i32, i32, Vec<SnipRect>));
                let rc = *r;
                list.push(SnipRect { x: rc.left - *ox, y: rc.top - *oy, w: rc.right - rc.left, h: rc.bottom - rc.top });
            }
            true.into()
        }
        let mut mon_ctx = (ox, oy, Vec::<SnipRect>::new());
        let _ = EnumDisplayMonitors(None, None, Some(mon_cb), LPARAM(&mut mon_ctx as *mut _ as isize));
        monitors.extend(mon_ctx.2);

        // Collect visible non-Smoove top-level window frames (front to back) for Window snip mode.
        let own_pid = std::process::id();
        let mut win_ctx = (ox, oy, w, h, own_pid, Vec::<SnipRect>::new());
        unsafe extern "system" fn win_cb(hwnd: HWND, l: LPARAM) -> BOOL {
            unsafe {
                let (ox, oy, vw, vh, own_pid, list) = &mut *(l.0 as *mut (i32, i32, i32, i32, u32, Vec<SnipRect>));
                if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                    return true.into();
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == *own_pid {
                    return true.into();
                }
                let mut cloaked = 0u32;
                if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4).is_ok() && cloaked != 0 {
                    return true.into();
                }
                let mut rc = RECT::default();
                if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rc as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(hwnd, &mut rc).is_err() {
                    return true.into();
                }
                let sr = SnipRect::from_drag(rc.left - *ox, rc.top - *oy, rc.right - *ox, rc.bottom - *oy, *vw, *vh);
                if sr.w >= 32 && sr.h >= 32 {
                    list.push(sr);
                }
            }
            true.into()
        }
        let _ = EnumWindows(Some(win_cb), LPARAM(&mut win_ctx as *mut _ as isize));

        Some(VirtualCapture { ox, oy, pixels: Pixels { w: w as u32, h: h as u32, bgra }, monitors, windows: win_ctx.5 })
    }
}

struct ButtonHit {
    rect: SnipRect,
    id: u32,
    label: &'static str,
    active: bool,
}

struct SnipSession {
    cap: VirtualCapture,
    /// Working copy of the frozen capture (annotations are drawn directly into this buffer).
    work: Vec<u8>,
    /// Pre-darkened copy of the frozen capture for fast repainting.
    dimmed: Vec<u8>,
    /// Accent color in `0x00BBGGRR` (`COLORREF`) and BGRA.
    accent_ref: u32,
    accent_bgra: [u8; 4],
    mode: SnipMode,
    tool: SnipTool,
    /// True after an Area selection is finalized and inline annotation tools are shown.
    editing: bool,
    dragging: bool,
    drag_start: (i32, i32),
    drag_prev: (i32, i32),
    cursor: (i32, i32),
    sel: SnipRect,
    /// Pending preview rect for Arrow / Blur / Crop while dragging in edit mode.
    tool_drag: Option<(i32, i32, i32, i32)>,
    /// Undo stack of `(work_bgra, sel)` snapshots for `Ctrl + Z` (up to 10 steps).
    undo: Vec<(Vec<u8>, SnipRect)>,
    result: Option<Pixels>,
    done: bool,
}

impl SnipSession {
    fn new(cap: VirtualCapture, accent_rgb: (u8, u8, u8)) -> Self {
        let work = cap.pixels.bgra.clone();
        let mut dimmed = work.clone();
        for px in dimmed.as_chunks_mut::<4>().0 {
            px[0] = (px[0] as u16 * 120 / 255) as u8;
            px[1] = (px[1] as u16 * 120 / 255) as u8;
            px[2] = (px[2] as u16 * 120 / 255) as u8;
        }
        let accent_ref = (accent_rgb.0 as u32) | ((accent_rgb.1 as u32) << 8) | ((accent_rgb.2 as u32) << 16);
        let accent_bgra = [accent_rgb.2, accent_rgb.1, accent_rgb.0, 255];
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let cx = pt.x - cap.ox;
        let cy = pt.y - cap.oy;
        Self {
            cap,
            work,
            dimmed,
            accent_ref,
            accent_bgra,
            mode: SnipMode::Area,
            tool: SnipTool::None,
            editing: false,
            dragging: false,
            drag_start: (cx, cy),
            drag_prev: (cx, cy),
            cursor: (cx, cy),
            sel: SnipRect::default(),
            tool_drag: None,
            undo: Vec::new(),
            result: None,
            done: false,
        }
    }

    fn push_undo(&mut self) {
        if self.undo.len() >= 10 {
            self.undo.remove(0);
        }
        self.undo.push((self.work.clone(), self.sel));
    }

    fn pop_undo(&mut self) -> bool {
        if let Some((prev_work, prev_sel)) = self.undo.pop() {
            self.work = prev_work;
            self.sel = prev_sel;
            true
        } else {
            false
        }
    }

    fn current_monitor(&self) -> SnipRect {
        self.cap.monitors.iter().copied().find(|m| m.contains(self.cursor.0, self.cursor.1)).or_else(|| self.cap.monitors.first().copied()).unwrap_or(SnipRect {
            x: 0,
            y: 0,
            w: self.cap.pixels.w as i32,
            h: self.cap.pixels.h as i32,
        })
    }

    fn top_toolbar(&self) -> Vec<ButtonHit> {
        let mon = self.current_monitor();
        let fr = smooth_core::i18n::french();
        let labels: [(u32, &'static str, bool); 4] = [
            (1, if fr { "Zone" } else { "Area" }, self.mode == SnipMode::Area),
            (2, if fr { "Fenêtre" } else { "Window" }, self.mode == SnipMode::Window),
            (3, if fr { "Écran" } else { "Screen" }, self.mode == SnipMode::Screen),
            (4, if fr { "Annuler" } else { "Cancel" }, false),
        ];
        let bw = 88;
        let bh = 36;
        let gap = 6;
        let total = labels.len() as i32 * bw + (labels.len() as i32 - 1) * gap;
        let sx = mon.x + (mon.w - total) / 2;
        let sy = mon.y + 20;
        labels.iter().enumerate().map(|(i, &(id, label, active))| ButtonHit { rect: SnipRect { x: sx + i as i32 * (bw + gap), y: sy, w: bw, h: bh }, id, label, active }).collect()
    }

    fn edit_toolbar(&self) -> Vec<ButtonHit> {
        if !self.editing || !self.sel.is_valid() {
            return Vec::new();
        }
        let fr = smooth_core::i18n::french();
        let mut labels: Vec<(u32, &'static str, bool)> = vec![
            (10, if fr { "Stylo" } else { "Pen" }, self.tool == SnipTool::Pen),
            (11, if fr { "Flèche" } else { "Arrow" }, self.tool == SnipTool::Arrow),
            (12, if fr { "Flou" } else { "Blur" }, self.tool == SnipTool::Blur),
            (13, if fr { "Recadrer" } else { "Crop" }, self.tool == SnipTool::Crop),
        ];
        if !self.undo.is_empty() {
            labels.push((16, if fr { "Annuler" } else { "Undo" }, false));
        }
        labels.push((14, if fr { "Copier" } else { "Copy" }, true));
        labels.push((15, if fr { "Fermer" } else { "Cancel" }, false));
        let bw = 74;
        let bh = 34;
        let gap = 6;
        let total = labels.len() as i32 * bw + (labels.len() as i32 - 1) * gap;
        let vw = self.cap.pixels.w as i32;
        let vh = self.cap.pixels.h as i32;
        let sx = (self.sel.x + (self.sel.w - total) / 2).clamp(12, (vw - total - 12).max(12));
        let sy = if self.sel.y + self.sel.h + bh + 16 < vh { self.sel.y + self.sel.h + 10 } else { (self.sel.y - bh - 10).max(12) };
        labels.iter().enumerate().map(|(i, &(id, label, active))| ButtonHit { rect: SnipRect { x: sx + i as i32 * (bw + gap), y: sy, w: bw, h: bh }, id, label, active }).collect()
    }

    fn confirm(&mut self) {
        if let Some((w, h, bgra)) = crop_bgra(&self.work, self.cap.pixels.w, self.cap.pixels.h, self.sel) {
            self.result = Some(Pixels { w, h, bgra });
        }
        self.done = true;
    }

    fn hovered_rect(&self) -> SnipRect {
        if self.editing || self.dragging {
            return self.sel;
        }
        match self.mode {
            SnipMode::Area => SnipRect::default(),
            SnipMode::Window => self.cap.windows.iter().copied().find(|r| r.contains(self.cursor.0, self.cursor.1)).unwrap_or_else(|| self.current_monitor()),
            SnipMode::Screen => self.current_monitor(),
        }
    }
}

thread_local! {
    static SESSION: RefCell<Option<SnipSession>> = const { RefCell::new(None) };
}

fn paint_snip(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        SESSION.with_borrow(|slot| {
            let Some(s) = slot.as_ref() else { return };
            let vw = s.cap.pixels.w as i32;
            let vh = s.cap.pixels.h as i32;
            let mem_dc = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, vw, vh);
            let old_bmp = SelectObject(mem_dc, bmp.into());

            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: vw, biHeight: -vh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            // 1. Paint dimmed full virtual desktop.
            let _ = StretchDIBits(mem_dc, 0, 0, vw, vh, 0, 0, vw, vh, Some(s.dimmed.as_ptr() as _), &bi, DIB_RGB_COLORS, SRCCOPY);

            // Create a top-down source DC for `s.work` so BitBlt/StretchBlt use exact top-down (x, y) coords on every GPU/driver.
            let work_dc = CreateCompatibleDC(Some(dc));
            let mut work_bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let work_hbmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut work_bits, None, 0).ok();
            let old_work = if let Some(wb) = work_hbmp {
                if !work_bits.is_null() {
                    std::ptr::copy_nonoverlapping(s.work.as_ptr(), work_bits as *mut u8, s.work.len());
                }
                Some(SelectObject(work_dc, wb.into()))
            } else {
                None
            };

            // 2. Paint bright selection area from working buffer via exact top-down BitBlt.
            let active_rect = s.hovered_rect();
            if active_rect.is_valid() {
                if old_work.is_some() {
                    let _ = BitBlt(mem_dc, active_rect.x, active_rect.y, active_rect.w, active_rect.h, Some(work_dc), active_rect.x, active_rect.y, SRCCOPY);
                }
                // Crisp 2px accent border around the selection.
                let pen = CreatePen(PS_SOLID, 2, COLORREF(s.accent_ref));
                let old_pen = SelectObject(mem_dc, pen.into());
                let old_br = SelectObject(mem_dc, GetStockObject(HOLLOW_BRUSH));
                let _ = Rectangle(mem_dc, active_rect.x, active_rect.y, active_rect.x + active_rect.w, active_rect.y + active_rect.h);
                SelectObject(mem_dc, old_br);
                SelectObject(mem_dc, old_pen);
                let _ = DeleteObject(pen.into());

                // Live pixel dimensions badge.
                let label = active_rect.size_label();
                let w_badge = 104;
                let h_badge = 24;
                let bx = active_rect.x.clamp(8, (vw - w_badge - 8).max(8));
                let by = if active_rect.y >= h_badge + 10 { active_rect.y - h_badge - 6 } else { active_rect.y + 8 };
                let br = CreateSolidBrush(COLORREF(0x00181818));
                let rc = RECT { left: bx, top: by, right: bx + w_badge, bottom: by + h_badge };
                FillRect(mem_dc, &rc, br);
                let _ = DeleteObject(br.into());
                SetBkMode(mem_dc, TRANSPARENT);
                SetTextColor(mem_dc, COLORREF(0x00FFFFFF));
                let mut wide: Vec<u16> = label.encode_utf16().collect();
                let mut trc = rc;
                let _ = DrawTextW(mem_dc, &mut wide, &mut trc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }

            // 3. Preview ongoing Arrow / Blur / Crop drag in edit mode.
            if let Some((x0, y0, x1, y1)) = s.tool_drag {
                let pen = CreatePen(PS_SOLID, 2, COLORREF(s.accent_ref));
                let old_pen = SelectObject(mem_dc, pen.into());
                let old_br = SelectObject(mem_dc, GetStockObject(HOLLOW_BRUSH));
                match s.tool {
                    SnipTool::Arrow => {
                        let _ = MoveToEx(mem_dc, x0, y0, None);
                        let _ = LineTo(mem_dc, x1, y1);
                    }
                    SnipTool::Blur | SnipTool::Crop => {
                        let r = SnipRect::from_drag(x0, y0, x1, y1, vw, vh);
                        let _ = Rectangle(mem_dc, r.x, r.y, r.x + r.w, r.y + r.h);
                    }
                    _ => {}
                }
                SelectObject(mem_dc, old_br);
                SelectObject(mem_dc, old_pen);
                let _ = DeleteObject(pen.into());
            }

            // 4. 4x Magnifier loupe during Area selection (before entering edit mode).
            if !s.editing && s.mode == SnipMode::Area {
                let loupe_src = 29;
                let zoom = 4;
                let lw = loupe_src * zoom;
                let lh = loupe_src * zoom;
                let lx = if s.cursor.0 + lw + 28 < vw { s.cursor.0 + 22 } else { (s.cursor.0 - lw - 22).max(8) };
                let ly = if s.cursor.1 + lh + 48 < vh { s.cursor.1 + 22 } else { (s.cursor.1 - lh - 48).max(8) };
                let sx = (s.cursor.0 - loupe_src / 2).clamp(0, (vw - loupe_src).max(0));
                let sy = (s.cursor.1 - loupe_src / 2).clamp(0, (vh - loupe_src).max(0));
                SetStretchBltMode(mem_dc, COLORONCOLOR);
                if old_work.is_some() {
                    let _ = StretchBlt(mem_dc, lx, ly, lw, lh, Some(work_dc), sx, sy, loupe_src, loupe_src, SRCCOPY);
                }
                let pen = CreatePen(PS_SOLID, 2, COLORREF(s.accent_ref));
                let old_pen = SelectObject(mem_dc, pen.into());
                let old_br = SelectObject(mem_dc, GetStockObject(HOLLOW_BRUSH));
                let _ = Rectangle(mem_dc, lx, ly, lx + lw, ly + lh);
                let cx = lx + lw / 2;
                let cy = ly + lh / 2;
                let _ = MoveToEx(mem_dc, cx - 10, cy, None);
                let _ = LineTo(mem_dc, cx + 10, cy);
                let _ = MoveToEx(mem_dc, cx, cy - 10, None);
                let _ = LineTo(mem_dc, cx, cy + 10);
                SelectObject(mem_dc, old_br);
                SelectObject(mem_dc, old_pen);
                let _ = DeleteObject(pen.into());
                // Pixel hex readout under loupe.
                let px_x = s.cursor.0.clamp(0, vw - 1) as usize;
                let px_y = s.cursor.1.clamp(0, vh - 1) as usize;
                let off = (px_y * vw as usize + px_x) * 4;
                let hex = format!("#{:02X}{:02X}{:02X}", s.work[off + 2], s.work[off + 1], s.work[off]);
                let rc = RECT { left: lx, top: ly + lh + 2, right: lx + lw, bottom: ly + lh + 24 };
                let br = CreateSolidBrush(COLORREF(0x00181818));
                FillRect(mem_dc, &rc, br);
                let _ = DeleteObject(br.into());
                SetBkMode(mem_dc, TRANSPARENT);
                SetTextColor(mem_dc, COLORREF(0x00E8E8E8));
                let mut wide: Vec<u16> = hex.encode_utf16().collect();
                let mut trc = rc;
                let _ = DrawTextW(mem_dc, &mut wide, &mut trc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }

            // 5. Paint rounded glass pill toolbar with crisp Segoe UI font.
            let buttons = if s.editing { s.edit_toolbar() } else { s.top_toolbar() };
            let ui_font = CreateFontW(-14, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let old_font = SelectObject(mem_dc, ui_font.into());
            SetBkMode(mem_dc, TRANSPARENT);
            if let (Some(first), Some(last)) = (buttons.first(), buttons.last()) {
                // Dark glass pill backdrop behind the whole toolbar.
                let pad = 6;
                let bg_br = CreateSolidBrush(COLORREF(0x0016161A));
                let border_pen = CreatePen(PS_SOLID, 1, COLORREF(0x003A3A44));
                let ob = SelectObject(mem_dc, bg_br.into());
                let op = SelectObject(mem_dc, border_pen.into());
                let _ = RoundRect(mem_dc, first.rect.x - pad, first.rect.y - pad, last.rect.x + last.rect.w + pad, last.rect.y + last.rect.h + pad, 16, 16);
                SelectObject(mem_dc, ob);
                SelectObject(mem_dc, op);
                let _ = DeleteObject(bg_br.into());
                let _ = DeleteObject(border_pen.into());
            }
            for b in buttons {
                let bg = if b.active { s.accent_ref } else { 0x0024242A };
                let br = CreateSolidBrush(COLORREF(bg));
                let pen = CreatePen(PS_SOLID, 1, COLORREF(if b.active { s.accent_ref } else { 0x0034343E }));
                let ob = SelectObject(mem_dc, br.into());
                let op = SelectObject(mem_dc, pen.into());
                let _ = RoundRect(mem_dc, b.rect.x, b.rect.y, b.rect.x + b.rect.w, b.rect.y + b.rect.h, 12, 12);
                SelectObject(mem_dc, ob);
                SelectObject(mem_dc, op);
                let _ = DeleteObject(br.into());
                let _ = DeleteObject(pen.into());
                let fg = if b.active { 0x00101012 } else { 0x00F4F4F6 };
                SetTextColor(mem_dc, COLORREF(fg));
                let mut wide: Vec<u16> = b.label.encode_utf16().collect();
                let mut trc = RECT { left: b.rect.x, top: b.rect.y, right: b.rect.x + b.rect.w, bottom: b.rect.y + b.rect.h };
                let _ = DrawTextW(mem_dc, &mut wide, &mut trc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            SelectObject(mem_dc, old_font);
            let _ = DeleteObject(ui_font.into());

            let _ = BitBlt(dc, 0, 0, vw, vh, Some(mem_dc), 0, 0, SRCCOPY);
            if let (Some(old_w), Some(wb)) = (old_work, work_hbmp) {
                SelectObject(work_dc, old_w);
                let _ = DeleteObject(wb.into());
            }
            let _ = DeleteDC(work_dc);
            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem_dc);
        });
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn snip_wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pt_from = |lp: LPARAM| ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            paint_snip(hwnd);
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(w.0 as u16);
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let mut close = false;
            SESSION.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else { return };
                match vk {
                    VK_ESCAPE => {
                        s.done = true;
                        close = true;
                    }
                    VK_RETURN if s.editing && s.sel.is_valid() => {
                        s.confirm();
                        close = true;
                    }
                    VK_C if ctrl && s.editing && s.sel.is_valid() => {
                        s.confirm();
                        close = true;
                    }
                    VK_Z if ctrl && s.editing => {
                        let _ = s.pop_undo();
                    }
                    _ => {}
                }
            });
            if close {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            } else {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            SESSION.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.done = true;
                }
            });
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (px, py) = pt_from(l);
            let mut close = false;
            let mut capture = false;
            SESSION.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else { return };
                s.cursor = (px, py);
                let btns = if s.editing { s.edit_toolbar() } else { s.top_toolbar() };
                if let Some(hit) = btns.into_iter().find(|b| b.rect.contains(px, py)) {
                    match hit.id {
                        1 => s.mode = SnipMode::Area,
                        2 => s.mode = SnipMode::Window,
                        3 => s.mode = SnipMode::Screen,
                        4 | 15 => {
                            s.done = true;
                            close = true;
                        }
                        10 => s.tool = SnipTool::Pen,
                        11 => s.tool = SnipTool::Arrow,
                        12 => s.tool = SnipTool::Blur,
                        13 => s.tool = SnipTool::Crop,
                        16 => {
                            let _ = s.pop_undo();
                        }
                        14 => {
                            s.confirm();
                            close = true;
                        }
                        _ => {}
                    }
                    return;
                }
                if s.editing {
                    if s.sel.contains(px, py) {
                        s.push_undo();
                        s.dragging = true;
                        capture = true;
                        s.drag_start = (px, py);
                        s.drag_prev = (px, py);
                        if s.tool == SnipTool::None {
                            s.tool = SnipTool::Pen;
                        }
                        if s.tool == SnipTool::Pen {
                            draw_line_bgra(&mut s.work, s.cap.pixels.w, s.cap.pixels.h, (px, py), (px, py), 3, s.accent_bgra);
                        } else {
                            s.tool_drag = Some((px, py, px, py));
                        }
                    }
                    return;
                }
                match s.mode {
                    SnipMode::Area => {
                        s.dragging = true;
                        capture = true;
                        s.drag_start = (px, py);
                        s.sel = SnipRect { x: px, y: py, w: 0, h: 0 };
                    }
                    SnipMode::Window | SnipMode::Screen => {
                        s.sel = s.hovered_rect();
                        s.confirm();
                        close = true;
                    }
                }
            });
            unsafe {
                if close {
                    let _ = DestroyWindow(hwnd);
                } else {
                    if capture {
                        SetCapture(hwnd);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let (px, py) = pt_from(l);
            SESSION.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else { return };
                s.cursor = (px, py);
                if s.dragging {
                    if s.editing {
                        match s.tool {
                            SnipTool::Pen => {
                                let (x0, y0) = s.drag_prev;
                                draw_line_bgra(&mut s.work, s.cap.pixels.w, s.cap.pixels.h, (x0, y0), (px, py), 3, s.accent_bgra);
                                s.drag_prev = (px, py);
                            }
                            SnipTool::Arrow | SnipTool::Blur | SnipTool::Crop => {
                                s.tool_drag = Some((s.drag_start.0, s.drag_start.1, px, py));
                            }
                            SnipTool::None => {}
                        }
                    } else {
                        let (x0, y0) = s.drag_start;
                        s.sel = SnipRect::from_drag(x0, y0, px, py, s.cap.pixels.w as i32, s.cap.pixels.h as i32);
                    }
                }
            });
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let (px, py) = pt_from(l);
            SESSION.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else { return };
                s.cursor = (px, py);
                if !s.dragging {
                    return;
                }
                s.dragging = false;
                if s.editing {
                    if let Some((x0, y0, x1, y1)) = s.tool_drag.take() {
                        match s.tool {
                            SnipTool::Arrow => draw_arrow_bgra(&mut s.work, s.cap.pixels.w, s.cap.pixels.h, (x0, y0), (x1, y1), 3, s.accent_bgra),
                            SnipTool::Blur => {
                                let r = SnipRect::from_drag(x0, y0, x1, y1, s.cap.pixels.w as i32, s.cap.pixels.h as i32);
                                blur_rect_bgra(&mut s.work, s.cap.pixels.w, s.cap.pixels.h, r, 10);
                            }
                            SnipTool::Crop => {
                                let r = SnipRect::from_drag(x0, y0, x1, y1, s.cap.pixels.w as i32, s.cap.pixels.h as i32);
                                if r.is_valid() {
                                    s.sel = r;
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    let (x0, y0) = s.drag_start;
                    s.sel = SnipRect::from_drag(x0, y0, px, py, s.cap.pixels.w as i32, s.cap.pixels.h as i32);
                    if s.sel.is_valid() {
                        s.editing = true;
                    }
                }
            });
            unsafe {
                let _ = ReleaseCapture();
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Spawn the interactive frozen-screen screenshot selection overlay on a dedicated UI thread.
/// Calls `on_done` with `Some(Pixels)` when confirmed, or `None` when cancelled.
/// All capture memory is freed immediately once the overlay closes.
pub fn run_overlay(accent_rgb: (u8, u8, u8), on_done: impl FnOnce(Option<Pixels>) + Send + 'static) {
    if ACTIVE.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let result = run_blocking(accent_rgb);
        ACTIVE.store(false, Relaxed);
        on_done(result);
    });
}

fn run_blocking(accent_rgb: (u8, u8, u8)) -> Option<Pixels> {
    let cap = capture_virtual_screen()?;
    let (ox, oy, vw, vh) = (cap.ox, cap.oy, cap.pixels.w as i32, cap.pixels.h as i32);
    SESSION.with_borrow_mut(|slot| *slot = Some(SnipSession::new(cap, accent_rgb)));

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = w!("SmooveSnipOverlay");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(snip_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: cls,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, cls, w!("Smoove Snip"), WS_POPUP | WS_VISIBLE, ox, oy, vw, vh, None, None, Some(hinst.into()), None).ok()?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        crate::util::earn_foreground();
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    SESSION.with_borrow_mut(|slot| slot.take().and_then(|s| s.result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_screen_capture_returns_valid_buffer() {
        let cap = capture_virtual_screen().expect("virtual screen capture should succeed");
        assert!(cap.pixels.w > 0 && cap.pixels.h > 0);
        assert_eq!(cap.pixels.bgra.len(), (cap.pixels.w * cap.pixels.h * 4) as usize);
        assert!(!cap.monitors.is_empty());
    }

    #[test]
    fn stretch_dibits_top_down_subrect_matches_expected_row() {
        // 4x4 top-down BGRA image: top half (rows 0..2) = pure RED, bottom half (rows 2..4) = pure BLUE.
        let (w, h) = (4i32, 4i32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            let px: [u8; 4] = if y < 2 { [0, 0, 255, 255] } else { [255, 0, 0, 255] };
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                bgra[off..off + 4].copy_from_slice(&px);
            }
        }
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bmp.into());
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let work_dc = CreateCompatibleDC(Some(screen));
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let work_bmp = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
            let old_w = SelectObject(work_dc, work_bmp.into());
            let _ = BitBlt(dc, 0, 0, 4, 2, Some(work_dc), 0, 0, SRCCOPY);
            let top_px = GetPixel(dc, 1, 0).0;
            let _ = BitBlt(dc, 0, 2, 4, 2, Some(work_dc), 0, 2, SRCCOPY);
            let bot_px = GetPixel(dc, 1, 2).0;
            SelectObject(work_dc, old_w);
            let _ = DeleteObject(work_bmp.into());
            let _ = DeleteDC(work_dc);
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            // COLORREF is 0x00BBGGRR: red = 0x000000FF, blue = 0x00FF0000.
            assert_eq!(top_px, 0x0000_00FF, "top subrect should be RED (0xFF), got 0x{top_px:08X}");
            assert_eq!(bot_px, 0x00FF_0000, "bottom subrect should be BLUE (0xFF0000), got 0x{bot_px:08X}");
        }
    }

    #[test]
    fn undo_stack_restores_pixels_and_selection_and_caps_at_ten() {
        let cap = VirtualCapture { ox: 0, oy: 0, pixels: Pixels { w: 4, h: 4, bgra: vec![10u8; 64] }, monitors: vec![SnipRect { x: 0, y: 0, w: 4, h: 4 }], windows: Vec::new() };
        let mut s = SnipSession::new(cap, (0x7A, 0xA2, 0xF7));
        s.sel = SnipRect { x: 0, y: 0, w: 4, h: 4 };
        for step in 0..14u8 {
            s.push_undo();
            s.work[0] = step + 100;
            s.sel.w = (step as i32) + 1;
        }
        assert_eq!(s.undo.len(), 10, "undo stack should be capped at 10 snapshots");
        assert!(s.pop_undo());
        assert_eq!(s.work[0], 112);
        assert_eq!(s.sel.w, 13);
        while s.pop_undo() {}
        assert!(!s.pop_undo());
    }
}
