//! The look of Smoove for windows that are not one of its screens: the frame of a mirrored phone, the widgets on the
//! desktop, the zones for a dragged window. The same glass, colours and corners as everywhere else.
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::{rect, Rect};
use smooth_platform::util::{hwnd, id};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    pub pal: Palette,
    /// From 0 to 1, as it was chosen.
    pub corners: f32,
    /// Nothing shines through, because Windows or the user wants it so.
    pub solid: bool,
    /// Which typeface, as a number that changes with it.
    pub font: u32,
}

/// A window that is one piece of glass. It goes away with this.
pub struct Pane {
    pub win: isize,
    _target: DesktopWindowTarget,
    gfx: Rc<Gfx>,
    glass: Glass,
    layer: Layer,
    size: Cell<(i32, i32)>,
}

impl Pane {
    /// `size` in pixels. It is not shown yet.
    pub fn new(gfx: &Rc<Gfx>, class: PCWSTR, proc: WNDPROC, style: WINDOW_EX_STYLE, size: (i32, i32)) -> Result<Pane> {
        unsafe {
            let hi = GetModuleHandleW(None)?;
            let wc = WNDCLASSW { lpfnWndProc: proc, hInstance: hi.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let win = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | style, class, w!(""), WS_POPUP, 0, 0, size.0, size.1, None, None, Some(hi.into()), None)?;
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(win, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            // The corners are ours.
            let _ = DwmSetWindowAttribute(win, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND.0 as *const _ as _, 4);
            let made = (|| -> Result<Pane> {
                let c = &gfx.compositor;
                let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(win, false)?;
                let glass = Glass::new(gfx, (size.0 as f32, size.1 as f32))?;
                let layer = gfx.layer()?;
                glass.content.Children()?.InsertAtTop(&layer.visual)?;
                target.SetRoot(&glass.root)?;
                Ok(Pane { win: id(win), _target: target, gfx: gfx.clone(), glass, layer, size: Cell::new(size) })
            })();
            if made.is_err() {
                let _ = DestroyWindow(win);
            }
            made
        }
    }
    pub fn style(&self, skin: &Skin) -> Result<()> {
        let backdrop = if skin.solid { Backdrop::Solid } else { Backdrop::Live };
        self.glass.style(&GlassStyle::new(&self.gfx, backdrop, 1.0, 0.0)?, &skin.pal)?;
        // The window ends where the glass does.
        self.glass.shade(false, Duration::ZERO)
    }
    /// Take this size, with corners of `radius` pixels, and paint what is on it in units of `scale` pixels.
    pub fn paint(&self, size: (i32, i32), radius: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let (w, h) = (size.0 as f32, size.1 as f32);
        if self.size.replace(size) != size {
            unsafe {
                let _ = SetWindowPos(hwnd(self.win), None, 0, 0, size.0, size.1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
            }
            self.glass.rehost((w, h))?;
        }
        self.glass.move_to(Shape { rect: rect(0.0, 0.0, w, h), radius }, None)?;
        self.layer.paint_px(size.0, size.1, scale, draw)?;
        if !self.glass.visible() {
            self.glass.show()?;
        }
        Ok(())
    }
    /// The graphics device was replaced, and the picture is gone.
    pub fn stale(&self) -> bool {
        self.layer.stale()
    }
}
impl Drop for Pane {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(hwnd(self.win));
        }
    }
}

pub fn text(p: &Painter, s: &str, a: Rect, size: f32, weight: u16, align: Align, color: Color) {
    p.text(s, a, TextStyle { size, weight, align, color, wrap: false });
}

/// The places a dragged window can go to, each with its number. `zones` on the desktop, `from` the corner of the picture.
/// Nothing blurs what is behind them, so very clear glass is a little less clear here.
pub fn zones(p: &Painter, c: &Palette, scale: f32, from: (f32, f32), zones: &[Rect], hovered: Option<usize>) {
    for (n, z) in zones.iter().enumerate() {
        let r = z.offset(-from.0, -from.1);
        let on = hovered == Some(n);
        let radius = 18.0 * scale;
        let width = if on { 3.0 } else { 1.5 } * scale;
        p.fill(r, radius, c.tint.0.alpha(c.tint.0.a.clamp(0.45, 0.85)));
        if on {
            p.fill(r, radius, c.accent.alpha(0.28));
        }
        p.stroke(r, radius, width, if on { c.accent } else { c.rim });
        let d = 46.0 * scale;
        if r.w > d * 1.5 && r.h > d * 1.5 {
            let b = r.center(d, d);
            p.circle(b.cx(), b.cy(), d / 2.0, if on { c.accent } else { c.solid });
            text(p, &(n + 1).to_string(), b, 20.0 * scale, 600, Align::Center, if on { c.on_accent } else { c.text });
        }
    }
}
