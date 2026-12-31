//! D: Desktop widgets (Clock, Weather, Music) anchored below all windows on the desktop.
//! Uses per-pixel alpha layered windows (`WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`)
//! kept at `HWND_BOTTOM`, movable by dragging and resizable from the bottom-right corner.
//! Completely destroyed when switched off or during games (zero cost at rest).
use crate::util::{hwnd, id};
use crate::Post;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    Clock,
    Weather,
    Music,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEvent {
    Moved(WidgetKind, f32, f32, f32, f32),
    MediaPrev,
    MediaToggle,
    MediaNext,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSpec {
    pub kind: WidgetKind,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub glass_rgb: (u8, u8, u8),
    pub tint: f32,
    pub corners: f32,
    pub font: String,
    pub title: String,
    pub subtitle: String,
    pub detail: String,
    pub playing: bool,
}

struct WinState {
    kind: WidgetKind,
    rect: (i32, i32, i32, i32),
    drag_mode: u8, // 0 = none, 1 = move, 2 = resize
    drag_origin_cursor: (i32, i32),
    drag_origin_rect: (i32, i32, i32, i32),
    last_spec: Option<WidgetSpec>,
}

thread_local! {
    static WIDGETS: RefCell<HashMap<isize, WinState>> = RefCell::new(HashMap::new());
    static POST: RefCell<Option<Post<WidgetEvent>>> = const { RefCell::new(None) };
}

/// Manages up to three desktop-layer widget windows (`Clock`, `Weather`, `Music`).
#[derive(Default)]
pub struct DesktopWidgetHost {
    handles: HashMap<WidgetKind, isize>,
}

impl DesktopWidgetHost {
    pub fn set_post(&self, post: Post<WidgetEvent>) {
        POST.set(Some(post));
    }

    pub fn sync(&mut self, specs: &[WidgetSpec]) {
        // Destroy any widgets that are no longer enabled.
        let keep: Vec<WidgetKind> = specs.iter().map(|s| s.kind).collect();
        let drop_kinds: Vec<WidgetKind> = self.handles.keys().copied().filter(|k| !keep.contains(k)).collect();
        for k in drop_kinds {
            if let Some(h) = self.handles.remove(&k) {
                destroy_widget(h);
            }
        }
        for spec in specs {
            let mut clamped = spec.clone();
            clamp_to_virtual_desktop(&mut clamped);
            let spec = &clamped;
            let h = if let Some(&existing) = self.handles.get(&spec.kind) {
                existing
            } else if let Some(created) = create_widget(spec) {
                self.handles.insert(spec.kind, created);
                created
            } else {
                continue;
            };
            let changed = WIDGETS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&h) {
                    if st.drag_mode != 0 {
                        return false;
                    }
                    if st.last_spec.as_ref() == Some(spec) {
                        return false;
                    }
                    st.rect = (spec.x, spec.y, spec.w, spec.h);
                    st.last_spec = Some(spec.clone());
                    true
                } else {
                    false
                }
            });
            if changed {
                paint_widget(hwnd(h), spec);
            }
        }
    }

    pub fn hide_all(&mut self) {
        let all: Vec<isize> = self.handles.drain().map(|(_, h)| h).collect();
        for h in all {
            destroy_widget(h);
        }
    }
}

impl Drop for DesktopWidgetHost {
    fn drop(&mut self) {
        self.hide_all();
    }
}

fn destroy_widget(h: isize) {
    WIDGETS.with_borrow_mut(|m| {
        m.remove(&h);
    });
    if h != 0 {
        unsafe {
            let _ = DestroyWindow(hwnd(h));
        }
    }
}

fn create_widget(spec: &WidgetSpec) -> Option<isize> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = w!("SmooveDesktopWidget");
        let wc = WNDCLASSW { lpfnWndProc: Some(widget_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: cls, ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls, w!("Smoove Widget"), WS_POPUP, spec.x, spec.y, spec.w, spec.h, None, None, Some(hinst.into()), None).ok()?;
        let hid = id(h);
        WIDGETS.with_borrow_mut(|m| {
            m.insert(
                hid,
                WinState {
                    kind: spec.kind,
                    rect: (spec.x, spec.y, spec.w, spec.h),
                    drag_mode: 0,
                    drag_origin_cursor: (0, 0),
                    drag_origin_rect: (spec.x, spec.y, spec.w, spec.h),
                    last_spec: Some(spec.clone()),
                },
            );
        });
        let _ = SetWindowPos(h, Some(HWND_BOTTOM), spec.x, spec.y, spec.w, spec.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        paint_widget(h, spec);
        Some(hid)
    }
}

unsafe extern "system" fn widget_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hid = id(h);
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_WINDOWPOSCHANGING => {
            // Keep desktop widgets strictly below all normal windows at all times.
            unsafe {
                let wp = &mut *(l.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let mut media_evt = None;
            let mut capture = false;
            WIDGETS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                let (_, _, rw, rh) = st.rect;
                // Music transport buttons along the bottom row.
                if st.kind == WidgetKind::Music && py >= rh - 36 && px < rw - 24 {
                    if px < rw / 3 {
                        media_evt = Some(WidgetEvent::MediaPrev);
                    } else if px < (rw * 2) / 3 {
                        media_evt = Some(WidgetEvent::MediaToggle);
                    } else {
                        media_evt = Some(WidgetEvent::MediaNext);
                    }
                    return;
                }
                st.drag_mode = if px >= rw - 20 && py >= rh - 20 { 2 } else { 1 };
                st.drag_origin_cursor = (pt.x, pt.y);
                st.drag_origin_rect = st.rect;
                capture = true;
            });
            if let Some(ev) = media_evt {
                POST.with_borrow(|p| {
                    if let Some(p) = p {
                        p(ev);
                    }
                });
            } else if capture {
                unsafe {
                    SetCapture(h);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let mut repaint: Option<WidgetSpec> = None;
            WIDGETS.with_borrow_mut(|map| {
                let Some(st) = map.get_mut(&hid) else { return };
                if st.drag_mode == 0 {
                    return;
                }
                let dx = pt.x - st.drag_origin_cursor.0;
                let dy = pt.y - st.drag_origin_cursor.1;
                let (ox, oy, ow, oh) = st.drag_origin_rect;
                if st.drag_mode == 1 {
                    st.rect = (ox + dx, oy + dy, ow, oh);
                } else {
                    st.rect = (ox, oy, (ow + dx).clamp(180, 560), (oh + dy).clamp(84, 340));
                }
                if let Some(spec) = st.last_spec.as_mut() {
                    (spec.x, spec.y, spec.w, spec.h) = st.rect;
                    clamp_to_virtual_desktop(spec);
                    st.rect = (spec.x, spec.y, spec.w, spec.h);
                    repaint = Some(spec.clone());
                }
            });
            if let Some(spec) = repaint {
                paint_widget(h, &spec);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let mut done = None;
            WIDGETS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    if st.drag_mode != 0 {
                        st.drag_mode = 0;
                        let (x, y, w, h_px) = st.rect;
                        done = Some(WidgetEvent::Moved(st.kind, x as f32, y as f32, w as f32, h_px as f32));
                    }
                }
            });
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(ev) = done {
                POST.with_borrow(|p| {
                    if let Some(p) = p {
                        p(ev);
                    }
                });
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            let mut done = None;
            WIDGETS.with_borrow_mut(|map| {
                if let Some(st) = map.get_mut(&hid) {
                    if st.drag_mode != 0 {
                        st.drag_mode = 0;
                        let (x, y, w, h_px) = st.rect;
                        done = Some(WidgetEvent::Moved(st.kind, x as f32, y as f32, w as f32, h_px as f32));
                    }
                }
            });
            if let Some(ev) = done {
                POST.with_borrow(|p| {
                    if let Some(p) = p {
                        p(ev);
                    }
                });
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}

/// Render a Smoove glass desktop widget into a premultiplied 32-bit BGRA surface and present it.
fn paint_widget(h: HWND, spec: &WidgetSpec) {
    let w = spec.w.max(120);
    let h_px = spec.h.max(70);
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
                let buf = std::slice::from_raw_parts_mut(bits as *mut u8, (w as usize) * (h_px as usize) * 4);
                draw_glass_card(buf, w as u32, h_px as u32, spec);
                let old_bmp = SelectObject(mem_dc, hbmp.into());

                // Draw crisp typography on top via GDI, then restore opaque alpha on drawn glyph pixels.
                SetBkMode(mem_dc, TRANSPARENT);
                let fg_main = if spec.dark { COLORREF(0x00F5F5F7) } else { COLORREF(0x0016161A) };
                let fg_dim = if spec.dark { COLORREF(0x00B4B4BE) } else { COLORREF(0x00585864) };
                let fg_acc = COLORREF((spec.accent.0 as u32) | ((spec.accent.1 as u32) << 8) | ((spec.accent.2 as u32) << 16));

                let title_h = match spec.kind {
                    WidgetKind::Clock => ((h_px as f32 * 0.44).clamp(24.0, 54.0)) as i32,
                    WidgetKind::Weather => ((h_px as f32 * 0.36).clamp(22.0, 42.0)) as i32,
                    WidgetKind::Music => 20,
                };
                draw_text_line(mem_dc, &spec.title, RECT { left: 18, top: 14, right: w - 18, bottom: 14 + title_h + 6 }, title_h, 700, fg_main, &spec.font);
                if !spec.subtitle.is_empty() {
                    let top = 16 + title_h + 4;
                    draw_text_line(mem_dc, &spec.subtitle, RECT { left: 18, top, right: w - 18, bottom: top + 22 }, 15, 400, fg_dim, &spec.font);
                }
                if !spec.detail.is_empty() {
                    let top = 16 + title_h + 26;
                    draw_text_line(mem_dc, &spec.detail, RECT { left: 18, top, right: w - 18, bottom: top + 20 }, 13, 600, fg_acc, &spec.font);
                }
                if spec.kind == WidgetKind::Music {
                    let btn_y = h_px - 34;
                    let play_txt = if spec.playing { "Pause" } else { "Play" };
                    draw_text_line(mem_dc, "Prev", RECT { left: 12, top: btn_y, right: w / 3, bottom: h_px - 8 }, 13, 600, fg_dim, &spec.font);
                    draw_text_line(mem_dc, play_txt, RECT { left: w / 3, top: btn_y, right: (w * 2) / 3, bottom: h_px - 8 }, 13, 700, fg_acc, &spec.font);
                    draw_text_line(mem_dc, "Next", RECT { left: (w * 2) / 3, top: btn_y, right: w - 20, bottom: h_px - 8 }, 13, 600, fg_dim, &spec.font);
                }

                // GDI text clears alpha byte to 0 on painted pixels; restore full alpha inside the rounded card.
                fix_card_alpha(buf, w as u32, h_px as u32, spec);

                let dst = POINT { x: spec.x, y: spec.y };
                let sz = SIZE { cx: w, cy: h_px };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let _ = UpdateLayeredWindow(h, Some(screen_dc), Some(&dst), Some(&sz), Some(mem_dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                SelectObject(mem_dc, old_bmp);
            }
            let _ = DeleteObject(hbmp.into());
        }
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }
}

unsafe fn draw_text_line(dc: HDC, text: &str, mut rc: RECT, height: i32, weight: i32, color: COLORREF, face: &str) {
    unsafe {
        let face_h = HSTRING::from(if face.trim().is_empty() { "Segoe UI" } else { face.trim() });
        let font = CreateFontW(-height, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, &face_h);
        let old = SelectObject(dc, font.into());
        SetTextColor(dc, color);
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let _ = DrawTextW(dc, &mut wide, &mut rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
    }
}

fn card_radius(spec: &WidgetSpec, w: u32, h: u32) -> i32 {
    ((22.0 * spec.corners).round() as i32).clamp(0, (w.min(h) / 2) as i32)
}

fn inside_card(px: i32, py: i32, w: i32, h: i32, rad: i32) -> (bool, bool) {
    let dx = px.min(w - 1 - px);
    let dy = py.min(h - 1 - py);
    let cx = if px < rad {
        rad - px
    } else if px >= w - rad {
        px - (w - 1 - rad)
    } else {
        0
    };
    let cy = if py < rad {
        rad - py
    } else if py >= h - rad {
        py - (h - 1 - rad)
    } else {
        0
    };
    if cx > 0 && cy > 0 {
        let d2 = cx * cx + cy * cy;
        if d2 > rad * rad {
            return (false, false);
        }
        return (true, d2 >= (rad - 1) * (rad - 1));
    }
    (true, dx == 0 || dy == 0)
}

pub(crate) fn draw_glass_card(buf: &mut [u8], w: u32, h: u32, spec: &WidgetSpec) {
    let rad = card_radius(spec, w, h);
    let premul = |r: u8, g: u8, b: u8, a: u8| -> [u8; 4] {
        let a32 = a as u32;
        [((b as u32 * a32) / 255) as u8, ((g as u32 * a32) / 255) as u8, ((r as u32 * a32) / 255) as u8, a]
    };
    let alpha = (spec.tint.clamp(0.35, 0.96) * 255.0).round() as u8;
    let fill = premul(spec.glass_rgb.0, spec.glass_rgb.1, spec.glass_rgb.2, alpha);
    let border = if spec.dark { premul(255, 255, 255, 42) } else { premul(20, 20, 24, 36) };
    let grip = premul(spec.accent.0, spec.accent.1, spec.accent.2, 120);

    for py in 0..h as i32 {
        let row = (py as usize) * (w as usize);
        for px in 0..w as i32 {
            let (inside, edge) = inside_card(px, py, w as i32, h as i32, rad);
            if !inside {
                continue;
            }
            let off = (row + px as usize) * 4;
            // Subtle bottom-right resize grip dot.
            let is_grip = px >= w as i32 - 12 && px <= w as i32 - 8 && py >= h as i32 - 12 && py <= h as i32 - 8;
            buf[off..off + 4].copy_from_slice(if edge {
                &border
            } else if is_grip {
                &grip
            } else {
                &fill
            });
        }
    }
}

fn clamp_to_virtual_desktop(spec: &mut WidgetSpec) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw > 0 && vh > 0 {
            let max_x = (vx + vw - spec.w.min(vw)).max(vx);
            let max_y = (vy + vh - spec.h.min(vh)).max(vy);
            spec.x = spec.x.clamp(vx, max_x);
            spec.y = spec.y.clamp(vy, max_y);
        }
    }
}

fn fix_card_alpha(buf: &mut [u8], w: u32, h: u32, spec: &WidgetSpec) {
    let rad = card_radius(spec, w, h);
    let base_a = (spec.tint.clamp(0.35, 0.96) * 255.0).round() as u8;
    for py in 0..h as i32 {
        let row = (py as usize) * (w as usize);
        for px in 0..w as i32 {
            let (inside, _) = inside_card(px, py, w as i32, h as i32, rad);
            if !inside {
                continue;
            }
            let off = (row + px as usize) * 4;
            if buf[off + 3] == 0 {
                // Pixel was painted by GDI DrawTextW: full opaque alpha preserves valid premultiplied RGB <= A.
                buf[off + 3] = 255;
            } else if buf[off + 3] < base_a && buf[off + 3] > 60 {
                buf[off + 3] = base_a;
            }
            // Enforce strict premultiplied alpha invariant (B, G, R <= A) for crisp DWM compositing.
            let a = buf[off + 3];
            buf[off] = buf[off].min(a);
            buf[off + 1] = buf[off + 1].min(a);
            buf[off + 2] = buf[off + 2].min(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_card_renders_rounded_corners_and_opaque_interior() {
        let spec = WidgetSpec {
            kind: WidgetKind::Clock,
            x: 40,
            y: 40,
            w: 240,
            h: 110,
            dark: true,
            accent: (0x7A, 0xA2, 0xF7),
            glass_rgb: (18, 18, 22),
            tint: 0.82,
            corners: 1.0,
            font: String::new(),
            title: "12:34".into(),
            subtitle: "Tuesday, 29 December".into(),
            detail: String::new(),
            playing: false,
        };
        let mut buf = vec![0u8; 240 * 110 * 4];
        draw_glass_card(&mut buf, 240, 110, &spec);
        // Corner pixel (0,0) is transparent outside rounded corner.
        assert_eq!(buf[3], 0);
        // Center pixel is translucent glass.
        assert!(buf[(55 * 240 + 120) * 4 + 3] > 180);
        // Simulate GDI text overwriting a pixel with alpha=0, RGB=255, then run fix_card_alpha.
        let mid = (55 * 240 + 120) * 4;
        buf[mid..mid + 4].copy_from_slice(&[255, 255, 255, 0]);
        fix_card_alpha(&mut buf, 240, 110, &spec);
        for px in buf.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3], "premultiplied alpha violated: {px:?}");
        }
        // Offscreen coordinates clamp cleanly into virtual desktop.
        let mut off = spec.clone();
        off.x = -99_999;
        off.y = 99_999;
        clamp_to_virtual_desktop(&mut off);
        assert!(off.x > -50_000 && off.y < 50_000);
    }
}
