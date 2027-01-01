//! DirectComposition 3D Stage Manager compositor:
//! - True 2-axis eye-centered 3D perspective (`IDCompositionTransform3DGroup` on GPU inside `dwm.exe`).
//! - Per-card 3D visual subtrees: soft ambient shadow + rounded live DWM thumbnails (with exact
//!   visible-frame source insets) + separate pre-rendered hover glow visual (ZERO thumbnail rebuilds
//!   or blink on hover!) + floating high-DPI App Icon badge + frosted-glass fallback.
//! - Smooth slide-in / slide-out strip visibility transitions (`animate_visibility`).
//! - Zero-flicker persistent `DragNode` (updates GPU transforms in place on every mouse move!).
//! - Full-monitor GPU 3D sideways transition animator with silky 36-step curves & crossfade handover.
use crate::gfx::Gfx;
use crate::painter::Bitmap;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::{Matrix3x2, Matrix4x4};

type SharedThumbFn = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

fn shared_thumb_fn() -> Option<SharedThumbFn> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, SharedThumbFn>(f))
    }
}

/// Silky macOS-like deceleration curve (evaluated at 36 steps for 120/144/240Hz displays).
const STAGE_EASE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];

fn bezier_along(c: [f32; 4], x: f32) -> f32 {
    let at = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let mid = (lo + hi) * 0.5;
        if at(c[0], c[2], mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(c[1], c[3], (lo + hi) * 0.5)
}

/// Optional invisible DWM border insets `(left, top, right, bottom)` to crop off the raw thumbnail source.
pub type SourceCrop = (i32, i32, i32, i32);
/// Window handle paired with its optional visible source insets.
pub type WindowThumb = (isize, Option<SourceCrop>);

/// Specification for one 3D card on a monitor's persistent Stage Strip.
#[derive(Clone)]
pub struct StageCardSpec {
    pub group_id: u64,
    /// Up to 3 window handles in this stage (frontmost last) paired with optional visible source insets.
    pub windows: Vec<WindowThumb>,
    /// Card rectangle in strip-window-local physical pixels.
    pub rect: Rect,
    pub tilt_y_deg: f32,
    pub tilt_x_deg: f32,
    /// Horizontal 3D hinge pivot (`0.0` = left outer edge, `1.0` = right outer edge) for razor-straight alignment.
    pub pivot_x: f32,
    pub hover_scale: f32,
    pub hovered: bool,
    /// Dimmed while this card is being actively dragged out of the strip (no ghost duplicate!).
    pub dimmed: bool,
    /// Just landed from an outgoing 3D flight: appear immediately at full opacity & scale with zero fade-in dip!
    pub landed: bool,
    pub count: usize,
    pub radius: f32,
    pub scale: f32,
    pub pal: Palette,
    /// Deduplicated app icons for this stage (up to 3 distinct apps, frontmost last so it sits on top).
    pub icons: Vec<Rc<Bitmap>>,
}

/// Specification for one window flying sideways in 3D across the full-monitor transition overlay.
#[derive(Clone)]
pub struct TransitionFlight {
    pub source_hwnd: isize,
    pub crop: Option<SourceCrop>,
    /// Optional immutable frozen snapshot captured before tucking (prevents DWM live-thumbnail blink on restore!).
    pub snapshot: Option<Rc<Bitmap>>,
    /// True for outgoing windows flying to the strip (removed immediately at flight end to hand off to real 3D strip cards!).
    pub is_outgoing: bool,
    /// Horizontal 3D hinge pivot (`0.0` Left / `1.0` Right) & perspective distance matching `StageStripScene`.
    pub pivot_x: f32,
    pub persp_d: f32,
    pub from_rect: Rect,
    pub to_rect: Rect,
    pub from_tilt_y: f32,
    pub to_tilt_y: f32,
    pub from_tilt_x: f32,
    pub to_tilt_x: f32,
    pub radius: f32,
    pub from_opacity: f32,
    pub to_opacity: f32,
    pub pal: Palette,
    /// Deduplicated app icons for this stage (up to 3 distinct apps, frontmost last so it sits on top).
    pub icons: Vec<Rc<Bitmap>>,
}

/// Specification for a live 3D card being dragged out of the strip toward center stage.
#[derive(Clone)]
pub struct DragPreviewSpec {
    pub source_hwnd: isize,
    pub crop: Option<SourceCrop>,
    pub rect: Rect,
    pub tilt_y_deg: f32,
    pub ready_to_merge: bool,
    pub count: usize,
    pub radius: f32,
    pub scale: f32,
    pub pal: Palette,
    /// Deduplicated app icons for this stage (up to 3 distinct apps, frontmost last so it sits on top).
    pub icons: Vec<Rc<Bitmap>>,
}

struct DCompTree {
    dev: IDCompositionDesktopDevice,
    root: IDCompositionVisual2,
    _target: IDCompositionTarget,
    generation: u64,
    has_d2d: bool,
}

impl DCompTree {
    fn new(win: HWND, gfx: &Gfx) -> Option<Self> {
        unsafe {
            let d2d = gfx.d2d_device();
            let (dev, has_d2d) = match DCompositionCreateDevice2::<_, IDCompositionDesktopDevice>(&d2d) {
                Ok(d) => (d, true),
                Err(_) => (DCompositionCreateDevice2(None).ok()?, false),
            };
            let _target = dev.CreateTargetForHwnd(win, true).ok()?;
            let root = dev.CreateVisual().ok()?;
            _target.SetRoot(&root).ok()?;
            Some(Self { dev, root, _target, generation: gfx.generation(), has_d2d })
        }
    }

    fn curve(&self, from: f32, to: f32, dur: Duration) -> Result<IDCompositionAnimation> {
        const STEPS: usize = 36;
        let t = dur.as_secs_f32().max(0.001);
        let v = |i: usize| from + (to - from) * bezier_along(STAGE_EASE, i as f32 / STEPS as f32);
        unsafe {
            let a = self.dev.CreateAnimation()?;
            for i in 0..STEPS {
                a.AddCubic((t * i as f32 / STEPS as f32) as f64, v(i), (v(i + 1) - v(i)) / (t / STEPS as f32), 0.0, 0.0)?;
            }
            a.End(t as f64, to)?;
            Ok(a)
        }
    }

    fn set_visual_opacity(&self, vis: &IDCompositionVisual2, from: f32, to: f32, dur: Duration) {
        unsafe {
            let Ok(v3) = vis.cast::<IDCompositionVisual3>() else { return };
            if !dur.is_zero() && (from - to).abs() > 0.005 {
                if let Ok(a) = self.curve(from, to, dur) {
                    let _ = v3.SetOpacity(&a);
                    return;
                }
            }
            let _ = v3.SetOpacity2(to);
        }
    }

    fn create_surface(&self, w: u32, h: u32, draw: impl FnOnce(&ID2D1DeviceContext)) -> Result<IDCompositionSurface> {
        unsafe {
            let surf = self.dev.CreateSurface(w.max(1), h.max(1), DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            let mut off = POINT::default();
            let dc: ID2D1DeviceContext = surf.BeginDraw(None, &mut off)?;
            dc.SetDpi(96.0, 96.0);
            dc.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: off.x as f32, M32: off.y as f32 });
            dc.Clear(None);
            draw(&dc);
            surf.EndDraw()?;
            Ok(surf)
        }
    }
}

/// Build an animated or static DirectComposition 3D transform group:
/// `Translate(-px,-cy) -> Scale(sx,sy) -> RotateX(tx) -> RotateY(ty) -> Perspective(persp_d) -> Translate(dest_px, dest_cy)`.
/// Passing `pivot_x_norm = 0.0` (Left strip) or `1.0` (Right strip) with a shared `persp_d` aligns
/// every card's outer edge onto one razor-straight vertical plane while the inner edge recedes cleanly.
#[allow(clippy::too_many_arguments)]
fn build_3d_transform(
    tree: &DCompTree,
    local_size: (f32, f32),
    pivot_x_norm: f32,
    persp_d: f32,
    from_pos: (f32, f32),
    to_pos: (f32, f32),
    from_scale: (f32, f32),
    to_scale: (f32, f32),
    from_ty: f32,
    to_ty: f32,
    from_tx: f32,
    to_tx: f32,
    dur: Duration,
) -> Result<IDCompositionTransform3D> {
    unsafe {
        let (lw, lh) = (local_size.0.max(1.0), local_size.1.max(1.0));
        let (px, cy) = (lw * pivot_x_norm.clamp(0.0, 1.0), lh * 0.5);
        let animate = !dur.is_zero();

        let t0 = tree.dev.CreateTranslateTransform3D()?;
        t0.SetOffsetX2(-px)?;
        t0.SetOffsetY2(-cy)?;

        let sc = tree.dev.CreateScaleTransform3D()?;
        if animate && ((from_scale.0 - to_scale.0).abs() > 1e-3 || (from_scale.1 - to_scale.1).abs() > 1e-3) {
            sc.SetScaleX(&tree.curve(from_scale.0, to_scale.0, dur)?)?;
            sc.SetScaleY(&tree.curve(from_scale.1, to_scale.1, dur)?)?;
        } else {
            sc.SetScaleX2(to_scale.0)?;
            sc.SetScaleY2(to_scale.1)?;
        }

        let rx = tree.dev.CreateRotateTransform3D()?;
        rx.SetAxisX2(1.0)?;
        rx.SetAxisY2(0.0)?;
        rx.SetAxisZ2(0.0)?;
        if animate && (from_tx - to_tx).abs() > 0.05 {
            rx.SetAngle(&tree.curve(from_tx, to_tx, dur)?)?;
        } else {
            rx.SetAngle2(to_tx)?;
        }

        let ry = tree.dev.CreateRotateTransform3D()?;
        ry.SetAxisX2(0.0)?;
        ry.SetAxisY2(1.0)?;
        ry.SetAxisZ2(0.0)?;
        if animate && (from_ty - to_ty).abs() > 0.05 {
            ry.SetAngle(&tree.curve(from_ty, to_ty, dur)?)?;
        } else {
            ry.SetAngle2(to_ty)?;
        }

        let d = persp_d.max(600.0);
        let persp = tree.dev.CreateMatrixTransform3D()?;
        persp.SetMatrix(&Matrix4x4 {
            M11: 1.0,
            M12: 0.0,
            M13: 0.0,
            M14: 0.0,
            M21: 0.0,
            M22: 1.0,
            M23: 0.0,
            M24: 0.0,
            M31: 0.0,
            M32: 0.0,
            M33: 1.0,
            M34: -1.0 / d,
            M41: 0.0,
            M42: 0.0,
            M43: 0.0,
            M44: 1.0,
        })?;

        let t1 = tree.dev.CreateTranslateTransform3D()?;
        if animate && ((from_pos.0 - to_pos.0).abs() > 0.5 || (from_pos.1 - to_pos.1).abs() > 0.5) {
            t1.SetOffsetX(&tree.curve(from_pos.0, to_pos.0, dur)?)?;
            t1.SetOffsetY(&tree.curve(from_pos.1, to_pos.1, dur)?)?;
        } else {
            t1.SetOffsetX2(to_pos.0)?;
            t1.SetOffsetY2(to_pos.1)?;
        }

        let arr: [Option<IDCompositionTransform3D>; 6] = [Some(t0.cast()?), Some(sc.cast()?), Some(rx.cast()?), Some(ry.cast()?), Some(persp.cast()?), Some(t1.cast()?)];
        tree.dev.CreateTransform3DGroup(&arr)
    }
}

/// Exact back-to-front layer rectangles for a single or stacked StageFlow card
/// (subpixel-identical to `smooth_core::stage::stacked_layer_rects`).
pub fn stacked_layer_rects(base: Rect, layers: usize, scale: f32) -> Vec<Rect> {
    if layers == 0 {
        return Vec::new();
    }
    let n = layers.clamp(1, 3);
    if n == 1 {
        return vec![base];
    }
    let s = scale.max(1.0);
    let fan_x = 20.0 * s;
    let fan_y = 14.0 * s;
    let w_each = (base.w - fan_x * ((n - 1) as f32)).max(64.0);
    let h_each = (base.h - fan_y * ((n - 1) as f32)).max(48.0);
    (0..n).map(|li| rect(base.x + (li as f32) * fan_x, base.y + ((n - 1 - li) as f32) * fan_y, w_each, h_each)).collect()
}

/// Pure outer-hinge / centered perspective projection helper (mirrors `build_3d_transform` for unit tests).
pub fn project_hinge_3d((w, h): (f32, f32), pivot_x_norm: f32, persp_d: f32, (px, py): (f32, f32), tilt_y_deg: f32) -> (f32, f32) {
    let (ax, cy) = (w * pivot_x_norm.clamp(0.0, 1.0), h * 0.5);
    let (x0, y0) = (px - ax, py - cy);
    let ry = tilt_y_deg.to_radians();
    let (sy, cyr) = (ry.sin(), ry.cos());
    let (x2, y2, z2) = (x0 * cyr, y0, -x0 * sy);
    let d = persp_d.max(600.0);
    let w_proj = (1.0 - z2 / d).max(0.1);
    (x2 / w_proj + ax, y2 / w_proj + cy)
}

/// Exact horizontal shift (in physical pixels) that slides a monitor's 3D-tilted StageFlow strip cards
/// to the outer screen bezel leaving a crisp `~28 px` click-through sliver visible during desktop reveal.
/// Shared by both `StageStripHost` (strip cards) and `App` (desktop-reveal flight landing/launch) so they align to the subpixel!
pub fn strip_peek_offset(mon_w: f32, scale: f32, on_right: bool, cards: &[(Rect, f32)]) -> f32 {
    if cards.is_empty() || mon_w <= 0.0 {
        return 0.0;
    }
    let s = scale.max(1.0);
    let sliver = (28.0 * s).round();
    let persp_d = 920.0 * s;
    if !on_right {
        let proj_right = cards
            .iter()
            .map(|&(r, tilt_y)| {
                let tip = project_hinge_3d((r.w, r.h), 0.0, persp_d, (r.w, r.h * 0.5), tilt_y).0;
                r.x + tip
            })
            .fold(0.0f32, f32::max);
        -(proj_right - sliver).max(0.0)
    } else {
        let proj_left = cards
            .iter()
            .map(|&(r, tilt_y)| {
                let tip = project_hinge_3d((r.w, r.h), 1.0, persp_d, (0.0, r.h * 0.5), tilt_y).0;
                r.x + tip
            })
            .fold(mon_w, f32::min);
        ((mon_w - proj_left) - sliver).max(0.0)
    }
}

/// Pure 2-axis perspective projection helper (kept for compatibility with existing tests).
pub fn project_2axis_3d((w, h): (f32, f32), (px, py): (f32, f32), tilt_y_deg: f32, tilt_x_deg: f32) -> (f32, f32) {
    let (cx, cy) = (w * 0.5, h * 0.5);
    let (x0, y0) = (px - cx, py - cy);
    let rx = tilt_x_deg.to_radians();
    let (sx, cxr) = (rx.sin(), rx.cos());
    let (x1, y1, z1) = (x0, y0 * cxr, y0 * sx);
    let ry = tilt_y_deg.to_radians();
    let (sy, cyr) = (ry.sin(), ry.cos());
    let (x2, y2, z2) = (x1 * cyr + z1 * sy, y1, -x1 * sy + z1 * cyr);
    let d = w.max(h).max(340.0) * 2.55;
    let w_proj = (1.0 - z2 / d).max(0.1);
    (x2 / w_proj + cx, y2 / w_proj + cy)
}

fn d2d(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
fn d2d_color(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a.clamp(0.0, 1.0) }
}

fn draw_bitmap_on(dc: &ID2D1DeviceContext, bmp: &Bitmap, dst: D2D_RECT_F) {
    unsafe {
        let props =
            D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        if let Ok(d2b) = dc.CreateBitmap(D2D_SIZE_U { width: bmp.w, height: bmp.h }, Some(bmp.bgra.as_ptr() as _), bmp.w * 4, &props) {
            dc.DrawBitmap(&d2b, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
    }
}

/// Paint soft multi-layer ambient drop shadow onto a DirectComposition surface (tilts in 3D with the card!).
fn make_shadow_surface(tree: &DCompTree, cw: f32, ch: f32, rad: f32, pad: f32, strong: bool) -> Result<IDCompositionSurface> {
    let sw = (cw + pad * 2.0).ceil() as u32;
    let sh = (ch + pad * 2.0).ceil() as u32;
    tree.create_surface(sw, sh, |dc| unsafe {
        let rings: [(f32, f32, f32); 4] = if strong {
            [(pad * 0.85, 8.0, 0.14), (pad * 0.55, 5.0, 0.18), (pad * 0.30, 3.0, 0.22), (pad * 0.12, 1.5, 0.26)]
        } else {
            [(pad * 0.72, 6.0, 0.10), (pad * 0.45, 4.0, 0.14), (pad * 0.24, 2.0, 0.18), (pad * 0.10, 1.0, 0.22)]
        };
        for (spread, dy, alpha) in rings {
            if let Ok(brush) = dc.CreateSolidColorBrush(&d2d_color(0, 0, 0, alpha), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: pad - spread, top: pad - spread + dy, right: pad + cw + spread, bottom: pad + ch + spread + dy },
                    radiusX: rad + spread * 0.6,
                    radiusY: rad + spread * 0.6,
                };
                dc.FillRoundedRectangle(&rr, &brush);
            }
        }
    })
}

/// Paint subtle separation shadow + glass border around one individual layer in a multi-window stack
/// so dark-on-dark bundled apps (e.g. VS Code + Terminal) never blur together.
fn make_layer_frame_surface(tree: &DCompTree, lw: f32, lh: f32, rad: f32, scale: f32, pal: &Palette) -> Result<IDCompositionSurface> {
    let pad = (10.0 * scale).round();
    let sw = (lw + pad * 2.0).ceil() as u32;
    let sh = (lh + pad * 2.0).ceil() as u32;
    tree.create_surface(sw, sh, |dc| unsafe {
        if let Ok(sh_b) = dc.CreateSolidColorBrush(&d2d_color(0, 0, 0, 0.44), None) {
            let srr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: pad - 3.0, top: pad - 1.0, right: pad + lw + 3.0, bottom: pad + lh + 5.0 }, radiusX: rad + 2.0, radiusY: rad + 2.0 };
            dc.FillRoundedRectangle(&srr, &sh_b);
        }
        let stroke_col = d2d(pal.rim);
        let stroke_w = (1.25 * scale).max(1.0);
        if let Ok(brush) = dc.CreateSolidColorBrush(&stroke_col, None) {
            let inset = stroke_w * 0.5;
            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: pad + inset, top: pad + inset, right: pad + lw - inset, bottom: pad + lh - inset }, radiusX: rad, radiusY: rad };
            dc.DrawRoundedRectangle(&rr, &brush, stroke_w, None);
        }
    })
}

/// Paint base 3D card chrome (subtle glass rim, stacked floating high-DPI App Icon badges for every
/// distinct app in the stage at the bottom-outer corner, multi-window count pill, and frosted-glass fallback).
#[allow(clippy::too_many_arguments)]
fn make_base_chrome_surface(
    tree: &DCompTree,
    cw: f32,
    ch: f32,
    rad: f32,
    scale: f32,
    pal: Palette,
    count: usize,
    icons: &[Rc<Bitmap>],
    icon_on_right: bool,
    stacked_layers: usize,
    fallback_fill: bool,
) -> Result<IDCompositionSurface> {
    let overhang = (10.0 * scale).round();
    let sw = (cw + overhang * 2.0).ceil() as u32;
    let sh = (ch + overhang * 2.0).ceil() as u32;
    let (ox, oy) = (overhang, overhang);
    tree.create_surface(sw, sh, |dc| unsafe {
        if fallback_fill {
            // Nothing blurs what is behind it, so it is never as clear as the glass can be.
            let fill = d2d(pal.solid.alpha(pal.tint.0.a.clamp(0.6, 0.94)));
            if let Ok(b) = dc.CreateSolidColorBrush(&fill, None) {
                let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ox, top: oy, right: ox + cw, bottom: oy + ch }, radiusX: rad, radiusY: rad };
                dc.FillRoundedRectangle(&rr, &b);
            }
            if let Some(bmp) = icons.last() {
                let isz = (52.0 * scale).min(cw * 0.4).min(ch * 0.45);
                let (cx, cy) = (ox + cw * 0.5, oy + ch * 0.5);
                draw_bitmap_on(dc, bmp, D2D_RECT_F { left: cx - isz * 0.5, top: cy - isz * 0.5, right: cx + isz * 0.5, bottom: cy + isz * 0.5 });
            }
        }

        // For single-window cards draw the full outer glass rim; multi-window stacks draw per-layer rims!
        if stacked_layers <= 1 || fallback_fill {
            let stroke_col = d2d(pal.rim);
            let stroke_w = (1.25 * scale).max(1.0);
            if let Ok(brush) = dc.CreateSolidColorBrush(&stroke_col, None) {
                let inset = stroke_w * 0.5;
                let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ox + inset, top: oy + inset, right: ox + cw - inset, bottom: oy + ch - inset }, radiusX: rad, radiusY: rad };
                dc.DrawRoundedRectangle(&rr, &brush, stroke_w, None);
            }
        }

        if !fallback_fill && !icons.is_empty() {
            let show_n = icons.len().min(3);
            let multi_apps = show_n > 1;
            let isz = if multi_apps { (31.0 * scale).clamp(26.0, (ch * 0.30).max(26.0)) } else { (36.0 * scale).clamp(30.0, (ch * 0.34).max(30.0)) };
            let step = (isz * 0.78).round();
            let base_y = oy + ch - isz + (4.0 * scale);
            // Draw back apps first, frontmost app last so it sits cleanly on top!
            let slice = &icons[icons.len() - show_n..];
            for (idx, bmp) in slice.iter().enumerate() {
                let slot = (show_n - 1 - idx) as f32;
                let ix = if icon_on_right { ox + cw - isz - (8.0 * scale) - slot * step } else { ox + (8.0 * scale) + slot * step };
                let iy = base_y - if multi_apps { slot * (1.5 * scale) } else { 0.0 };
                if let Ok(sh_b) = dc.CreateSolidColorBrush(&d2d_color(0, 0, 0, 0.44), None) {
                    let srr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ix - 2.5, top: iy, right: ix + isz + 2.5, bottom: iy + isz + 4.5 }, radiusX: isz * 0.26, radiusY: isz * 0.26 };
                    dc.FillRoundedRectangle(&srr, &sh_b);
                }
                let plate = d2d(pal.solid.alpha(0.92));
                if let Ok(pb) = dc.CreateSolidColorBrush(&plate, None) {
                    let prr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ix - 3.0, top: iy - 3.0, right: ix + isz + 3.0, bottom: iy + isz + 3.0 }, radiusX: isz * 0.26, radiusY: isz * 0.26 };
                    dc.FillRoundedRectangle(&prr, &pb);
                }
                let rim = d2d(pal.rim);
                if let Ok(rb) = dc.CreateSolidColorBrush(&rim, None) {
                    let prr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ix - 3.0, top: iy - 3.0, right: ix + isz + 3.0, bottom: iy + isz + 3.0 }, radiusX: isz * 0.26, radiusY: isz * 0.26 };
                    dc.DrawRoundedRectangle(&prr, &rb, (1.0 * scale).max(1.0), None);
                }
                draw_bitmap_on(dc, bmp, D2D_RECT_F { left: ix, top: iy, right: ix + isz, bottom: iy + isz });
            }
        }

        if count > 1 {
            let bsz = (22.0 * scale).round();
            let bx = if icon_on_right { ox + (6.0 * scale) } else { ox + cw - bsz - (6.0 * scale) };
            let by = oy + (6.0 * scale);
            if let Ok(ab) = dc.CreateSolidColorBrush(&d2d(pal.accent), None) {
                let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: bx, top: by, right: bx + bsz, bottom: by + bsz }, radiusX: bsz * 0.5, radiusY: bsz * 0.5 };
                dc.FillRoundedRectangle(&rr, &ab);
            }
            if let Ok(fb) = dc.CreateSolidColorBrush(&d2d(pal.on_accent), None) {
                let u = bsz * 0.19;
                let (cx, cy) = (bx + bsz * 0.5, by + bsz * 0.5);
                let back = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: cx - u * 1.1, top: cy - u * 1.2, right: cx + u * 0.7, bottom: cy + u * 0.6 }, radiusX: 1.5, radiusY: 1.5 };
                let front = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: cx - u * 0.5, top: cy - u * 0.5, right: cx + u * 1.3, bottom: cy + u * 1.3 }, radiusX: 1.5, radiusY: 1.5 };
                dc.DrawRoundedRectangle(&back, &fb, (1.4 * scale).max(1.2), None);
                dc.FillRoundedRectangle(&front, &fb);
            }
        }
    })
}

/// Paint an immutable frozen window snapshot onto a rounded DirectComposition surface (immune to DWM restore blink!).
fn make_snapshot_surface(tree: &DCompTree, w: f32, h: f32, rad: f32, bmp: &Bitmap) -> Result<IDCompositionSurface> {
    let sw = w.ceil().max(1.0) as u32;
    let sh = h.ceil().max(1.0) as u32;
    tree.create_surface(sw, sh, |dc| unsafe {
        let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, radiusX: rad, radiusY: rad };
        if let Ok(factory) = dc.GetFactory() {
            if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&rr) {
                let mut layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h },
                    geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    ..Default::default()
                };
                dc.PushLayer(&layer_params, None);
                draw_bitmap_on(dc, bmp, D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h });
                dc.PopLayer();
                std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
                return;
            }
        }
        draw_bitmap_on(dc, bmp, D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h });
    })
}

/// Paint a separate 3D-aligned accent glow rim surface whose opacity animates `0.0 <-> 1.0` smoothly on hover/drag!
fn make_hover_rim_surface(tree: &DCompTree, cw: f32, ch: f32, rad: f32, scale: f32, accent: Color) -> Result<IDCompositionSurface> {
    let overhang = (10.0 * scale).round();
    let sw = (cw + overhang * 2.0).ceil() as u32;
    let sh = (ch + overhang * 2.0).ceil() as u32;
    let (ox, oy) = (overhang, overhang);
    tree.create_surface(sw, sh, |dc| unsafe {
        let stroke_w = (2.5 * scale).max(2.0);
        if let Ok(glow) = dc.CreateSolidColorBrush(&d2d(accent.alpha(0.32)), None) {
            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ox - 1.5, top: oy - 1.5, right: ox + cw + 1.5, bottom: oy + ch + 1.5 }, radiusX: rad + 1.5, radiusY: rad + 1.5 };
            dc.DrawRoundedRectangle(&rr, &glow, stroke_w * 2.2, None);
        }
        if let Ok(brush) = dc.CreateSolidColorBrush(&d2d(accent.alpha(0.96)), None) {
            let inset = stroke_w * 0.5;
            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: ox + inset, top: oy + inset, right: ox + cw - inset, bottom: oy + ch - inset }, radiusX: rad, radiusY: rad };
            dc.DrawRoundedRectangle(&rr, &brush, stroke_w, None);
        }
    })
}

fn round_clip(clip: &IDCompositionRectangleClip, q: f32) -> Result<()> {
    unsafe {
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)
    }
}

struct RegisteredThumb {
    id: isize,
    vis: IDCompositionVisual2,
}

impl Drop for RegisteredThumb {
    fn drop(&mut self) {
        if self.id != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.id);
            }
            self.id = 0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn attach_cropped_thumb(win: HWND, tree: &DCompTree, parent: &IDCompositionVisual2, src_hwnd: isize, crop: Option<SourceCrop>, local_rect: Rect, radius: f32, opacity: f32) -> Option<RegisteredThumb> {
    let f = shared_thumb_fn()?;
    let source = HWND(src_hwnd as _);
    unsafe {
        let probe = DwmRegisterThumbnail(win, source).ok()?;
        let size = DwmQueryThumbnailSourceSize(probe).unwrap_or_default();
        let _ = DwmUnregisterThumbnail(probe);
        if size.cx <= 2 || size.cy <= 2 {
            return None;
        }
        let (dl, dt, dr, db) = crop.unwrap_or((0, 0, 0, 0));
        let sl = dl.clamp(0, size.cx / 4);
        let st = dt.clamp(0, size.cy / 4);
        let sr = (size.cx - dr.clamp(0, size.cx / 4)).max(sl + 1);
        let sb = (size.cy - db.clamp(0, size.cy / 4)).max(st + 1);
        let (sw, sh) = ((sr - sl) as f32, (sb - st) as f32);

        const ENABLE_3D: u32 = 0x400_0000;
        let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
            rcDestination: whole,
            rcSource: whole,
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let (mut raw_v, mut tid) = (std::ptr::null_mut(), 0isize);
        if f(win, source, 2, &props, tree.dev.as_raw(), &mut raw_v, &mut tid).is_err() || raw_v.is_null() {
            return None;
        }
        // Guard `tid` immediately so any `?` failure below never leaks a DWM thumbnail handle.
        struct TidGuard(isize);
        impl Drop for TidGuard {
            fn drop(&mut self) {
                if self.0 != 0 {
                    unsafe {
                        let _ = DwmUnregisterThumbnail(self.0);
                    }
                }
            }
        }
        let mut tid_guard = TidGuard(tid);
        let thumb_vis: IDCompositionVisual2 = IUnknown::from_raw(raw_v).cast().ok()?;
        let sx = local_rect.w / sw;
        let sy = local_rect.h / sh;
        let wrap = tree.dev.CreateVisual().ok()?;
        let clip = tree.dev.CreateRectangleClip().ok()?;
        clip.SetLeft2(sl as f32).ok()?;
        clip.SetTop2(st as f32).ok()?;
        clip.SetRight2(sr as f32).ok()?;
        clip.SetBottom2(sb as f32).ok()?;
        let rx = (radius / sx.max(0.05)).min(sw * 0.45);
        let ry = (radius / sy.max(0.05)).min(sh * 0.45);
        let _ = round_clip(&clip, rx.min(ry));
        wrap.SetClip(&clip).ok()?;
        wrap.SetTransform2(&Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: local_rect.x - (sl as f32) * sx, M32: local_rect.y - (st as f32) * sy }).ok()?;
        if opacity < 0.99 {
            let _ = wrap.cast::<IDCompositionVisual3>().and_then(|v3| v3.SetOpacity2(opacity));
        }
        wrap.AddVisual(&thumb_vis, false, None).ok()?;
        parent.AddVisual(&wrap, false, None).ok()?;
        let id = tid_guard.0;
        tid_guard.0 = 0;
        Some(RegisteredThumb { id, vis: wrap })
    }
}

struct StripCardNode {
    group_id: u64,
    windows_key: Vec<isize>,
    root: IDCompositionVisual2,
    chrome_vis: Option<IDCompositionVisual2>,
    hover_rim: Option<IDCompositionVisual2>,
    thumbs: Vec<RegisteredThumb>,
    stacked_layers: usize,
    fallback_fill: bool,
    fallback_retries: u8,
    icons: Vec<Rc<Bitmap>>,
    rect: Rect,
    radius: f32,
    pivot_x: f32,
    tilt_y: f32,
    tilt_x: f32,
    scale: f32,
    hovered: bool,
    dimmed: bool,
    count: usize,
    pal: Palette,
}

fn anchor_pos(r: Rect, pivot_x: f32) -> (f32, f32) {
    (r.x + r.w * pivot_x.clamp(0.0, 1.0), r.cy())
}

fn same_icons(a: &[Rc<Bitmap>], b: &[Rc<Bitmap>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Rc::ptr_eq(x, y))
}

/// Persistent GPU 3D Stage Strip scene attached to one monitor's `strip_bg_hwnd`.
pub struct StageStripScene {
    win: HWND,
    tree: Option<DCompTree>,
    nodes: Vec<StripCardNode>,
    shown: bool,
    vis_x: f32,
    vis_op: f32,
}

impl StageStripScene {
    pub fn new(win_id: isize) -> Self {
        Self { win: HWND(win_id as _), tree: None, nodes: Vec::new(), shown: false, vis_x: 0.0, vis_op: 0.0 }
    }

    fn ensure_tree(&mut self, gfx: &Gfx) -> bool {
        if self.tree.as_ref().is_some_and(|t| t.generation == gfx.generation()) {
            return true;
        }
        self.clear();
        self.tree = DCompTree::new(self.win, gfx);
        self.shown = false;
        self.vis_x = 0.0;
        self.vis_op = 0.0;
        self.tree.is_some()
    }

    /// Smoothly slide & fade the entire Stage Strip between hidden, full view (`0.0, 1.0`),
    /// and subtle desktop-reveal bezel peek (`peek_x, 0.62`) with zero instant popping!
    pub fn animate_pose(&mut self, visible: bool, enter_from_x: f32, target_x: f32, target_op: f32, dur: Duration) {
        let same_state = self.shown == visible && (self.vis_x - target_x).abs() < 0.5 && (self.vis_op - target_op).abs() < 0.01;
        if same_state {
            return;
        }
        let was_shown = self.shown;
        let from_x = if !was_shown && visible { enter_from_x } else { self.vis_x };
        let from_op = if !was_shown && visible { 0.0 } else { self.vis_op };
        self.shown = visible;
        self.vis_x = target_x;
        self.vis_op = target_op;
        let Some(tree) = &self.tree else { return };
        unsafe {
            if let Ok(tx) = tree.dev.CreateTranslateTransform() {
                if !dur.is_zero() && (from_x - target_x).abs() > 0.5 {
                    if let Ok(ax) = tree.curve(from_x, target_x, dur) {
                        let _ = tx.SetOffsetX(&ax);
                    } else {
                        let _ = tx.SetOffsetX2(target_x);
                    }
                } else {
                    let _ = tx.SetOffsetX2(target_x);
                }
                let _ = tree.root.SetTransform(&tx);
            }
            tree.set_visual_opacity(&tree.root, from_op, target_op, dur);
            let _ = tree.dev.Commit();
        }
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn sync(&mut self, gfx: &Gfx, specs: &[StageCardSpec], window_shift: (f32, f32), anim_dur: Duration) {
        if !self.ensure_tree(gfx) {
            return;
        }
        let (dx, dy) = window_shift;
        let mut old = std::mem::take(&mut self.nodes);
        // Shift remembered rects into the new strip-window-local coordinate system so cards never jump
        // when the strip window grows/shrinks/repositions on card add/remove!
        if dx.abs() > 0.5 || dy.abs() > 0.5 {
            for n in &mut old {
                n.rect.x -= dx;
                n.rect.y -= dy;
            }
        }
        let mut next_nodes = Vec::with_capacity(specs.len());
        let shifted = window_shift.0.abs() > 0.5 || window_shift.1.abs() > 0.5;

        for spec in specs {
            let wkey: Vec<isize> = spec.windows.iter().map(|w| w.0).collect();
            let existing = old.iter().position(|n| n.group_id == spec.group_id).map(|i| old.remove(i));
            // Hover & dim NEVER rebuild the card or re-register DWM thumbnails -> zero blink!
            // Retry fallback_fill cards up to 8 times so newly-opened UWP windows recover live DWM thumbs.
            let same_content = existing.as_ref().is_some_and(|n| {
                n.windows_key == wkey
                    && (n.rect.w - spec.rect.w).abs() < 2.0
                    && (n.rect.h - spec.rect.h).abs() < 2.0
                    && (n.radius - spec.radius).abs() < 0.5
                    && (n.pivot_x - spec.pivot_x).abs() < 0.05
                    && (!n.fallback_fill || n.fallback_retries >= 8)
                    && n.count == spec.count
                    && n.pal == spec.pal
            });

            match (existing, same_content) {
                (Some(mut node), true) => {
                    let from_anchor = anchor_pos(node.rect, node.pivot_x);
                    let to_anchor = anchor_pos(spec.rect, spec.pivot_x);
                    let pose_changed = (from_anchor.0 - to_anchor.0).abs() > 0.5
                        || (from_anchor.1 - to_anchor.1).abs() > 0.5
                        || (node.tilt_y - spec.tilt_y_deg).abs() > 0.1
                        || (node.tilt_x - spec.tilt_x_deg).abs() > 0.1
                        || (node.scale - spec.hover_scale).abs() > 0.005;
                    if let Some(tree) = &self.tree {
                        // CRITICAL: When `strip_bg_hwnd` shifts by `window_shift`, we MUST re-commit the DComp
                        // transform even if `pose_changed == false` (card kept its screen pos), otherwise the GPU
                        // renders the card at its stale window-local offset inside the shifted HWND (giant gap / overlap)!
                        if pose_changed || shifted {
                            let dur = if pose_changed { anim_dur } else { Duration::ZERO };
                            let persp_d = 920.0 * spec.scale.max(1.0);
                            if let Ok(t3d) = build_3d_transform(
                                tree,
                                (node.rect.w, node.rect.h),
                                spec.pivot_x,
                                persp_d,
                                if pose_changed { from_anchor } else { to_anchor },
                                to_anchor,
                                (node.scale, node.scale),
                                (spec.hover_scale, spec.hover_scale),
                                node.tilt_y,
                                spec.tilt_y_deg,
                                node.tilt_x,
                                spec.tilt_x_deg,
                                dur,
                            ) {
                                unsafe {
                                    let _ = node.root.SetEffect(&t3d);
                                }
                            }
                            node.rect = spec.rect;
                            node.pivot_x = spec.pivot_x;
                            node.tilt_y = spec.tilt_y_deg;
                            node.tilt_x = spec.tilt_x_deg;
                            node.scale = spec.hover_scale;
                        }
                        // If any app icon in this stage finished loading asynchronously, repaint ONLY the chrome surface in-place!
                        if !same_icons(&node.icons, &spec.icons) && tree.has_d2d {
                            if let Some(cv) = &node.chrome_vis {
                                if let Ok(cs) = make_base_chrome_surface(
                                    tree,
                                    node.rect.w.max(40.0),
                                    node.rect.h.max(32.0),
                                    spec.radius,
                                    spec.scale,
                                    spec.pal,
                                    spec.count,
                                    &spec.icons,
                                    spec.pivot_x > 0.5,
                                    node.stacked_layers,
                                    node.fallback_fill,
                                ) {
                                    unsafe {
                                        let _ = cv.SetContent(&cs);
                                    }
                                    node.icons = spec.icons.clone();
                                }
                            }
                        }
                        if node.hovered != spec.hovered {
                            if let Some(rim) = &node.hover_rim {
                                tree.set_visual_opacity(rim, if node.hovered { 1.0 } else { 0.0 }, if spec.hovered { 1.0 } else { 0.0 }, anim_dur);
                            }
                            node.hovered = spec.hovered;
                        }
                        if node.dimmed != spec.dimmed {
                            tree.set_visual_opacity(&node.root, if node.dimmed { 0.42 } else { 1.0 }, if spec.dimmed { 0.42 } else { 1.0 }, Duration::from_millis(120));
                            node.dimmed = spec.dimmed;
                        }
                    }
                    next_nodes.push(node);
                }
                (existing, _) => {
                    let prev_pose = existing.as_ref().map(|n| (n.rect, n.tilt_y, n.tilt_x, n.scale));
                    let prev_retries = existing.as_ref().map_or(0, |n| if n.fallback_fill { n.fallback_retries.saturating_add(1) } else { 0 });
                    if let Some(stale) = existing {
                        self.drop_node(stale);
                    }
                    if let Some(mut node) = self.build_card_node(spec, prev_pose, anim_dur) {
                        if node.fallback_fill {
                            node.fallback_retries = prev_retries;
                        }
                        next_nodes.push(node);
                    }
                }
            }
        }

        for stale in old {
            self.drop_node(stale);
        }
        self.nodes = next_nodes;
        if let Some(tree) = &self.tree {
            unsafe {
                let _ = tree.dev.Commit();
            }
        }
    }

    fn build_card_node(&self, spec: &StageCardSpec, prev_pose: Option<(Rect, f32, f32, f32)>, anim_dur: Duration) -> Option<StripCardNode> {
        let tree = self.tree.as_ref()?;
        let (cw, ch) = (spec.rect.w.max(40.0), spec.rect.h.max(32.0));
        let root = unsafe { tree.dev.CreateVisual().ok()? };

        // 1. Soft 3D ambient drop shadow (inside `root` so it rotates in 3D with the card!).
        if tree.has_d2d {
            let pad = (22.0 * spec.scale).round();
            if let (Ok(sh_vis), Ok(sh_surf)) = (unsafe { tree.dev.CreateVisual() }, make_shadow_surface(tree, cw, ch, spec.radius, pad, false)) {
                unsafe {
                    let _ = sh_vis.SetContent(&sh_surf);
                    let _ = sh_vis.SetOffsetX2(-pad);
                    let _ = sh_vis.SetOffsetY2(-pad);
                    let _ = root.AddVisual(&sh_vis, false, None);
                }
            }
        }

        // 2. Live DWM shared thumbnails (clearly staggered 3D stack with per-layer separation shadows & rims!).
        let show_wins: Vec<WindowThumb> = spec.windows.iter().rev().take(3).rev().copied().collect();
        let layers = show_wins.len();
        let layer_rects = stacked_layer_rects(rect(0.0, 0.0, cw, ch), layers, spec.scale);
        let mut thumbs = Vec::new();
        for (li, &(wh, crop)) in show_wins.iter().enumerate() {
            let lr = layer_rects[li];
            let op = if li + 1 == layers { 1.0 } else { 0.90 };
            if let Some(t) = attach_cropped_thumb(self.win, tree, &root, wh, crop, lr, spec.radius, op) {
                thumbs.push(t);
            }
            // Add crisp per-layer glass rim ON TOP of the thumbnail so dark-on-dark stacked apps stay clearly separated!
            if layers > 1 && tree.has_d2d {
                let pad = (10.0 * spec.scale).round();
                if let (Ok(lv), Ok(ls)) = (unsafe { tree.dev.CreateVisual() }, make_layer_frame_surface(tree, lr.w, lr.h, spec.radius, spec.scale, &spec.pal)) {
                    unsafe {
                        let _ = lv.SetContent(&ls);
                        let _ = lv.SetOffsetX2(lr.x - pad);
                        let _ = lv.SetOffsetY2(lr.y - pad);
                        let _ = root.AddVisual(&lv, false, None);
                    }
                }
            }
        }

        // 3. Base 3D-aligned glass rim, stacked floating high-DPI App Icon badges & fallback fill.
        let fallback_fill = thumbs.is_empty();
        let mut chrome_vis = None;
        let mut hover_rim = None;
        if tree.has_d2d {
            let overhang = (10.0 * spec.scale).round();
            if let (Ok(ch_vis), Ok(ch_surf)) =
                (unsafe { tree.dev.CreateVisual() }, make_base_chrome_surface(tree, cw, ch, spec.radius, spec.scale, spec.pal, spec.count, &spec.icons, spec.pivot_x > 0.5, layers, fallback_fill))
            {
                unsafe {
                    let _ = ch_vis.SetContent(&ch_surf);
                    let _ = ch_vis.SetOffsetX2(-overhang);
                    let _ = ch_vis.SetOffsetY2(-overhang);
                    let _ = root.AddVisual(&ch_vis, false, None);
                }
                chrome_vis = Some(ch_vis);
            }
            // Pre-rendered separate hover glow rim (smoothly animated opacity on hover -> zero blink!).
            if let (Ok(hr_vis), Ok(hr_surf)) = (unsafe { tree.dev.CreateVisual() }, make_hover_rim_surface(tree, cw, ch, spec.radius, spec.scale, spec.pal.accent)) {
                unsafe {
                    let _ = hr_vis.SetContent(&hr_surf);
                    let _ = hr_vis.SetOffsetX2(-overhang);
                    let _ = hr_vis.SetOffsetY2(-overhang);
                    let _ = hr_vis.cast::<IDCompositionVisual3>().and_then(|v3| v3.SetOpacity2(if spec.hovered { 1.0 } else { 0.0 }));
                    let _ = root.AddVisual(&hr_vis, false, None);
                }
                hover_rim = Some(hr_vis);
            }
        }

        // 4. GPU 3D perspective transform hinged cleanly on outer edge (`pivot_x = 0.0` Left / `1.0` Right).
        let target_op = if spec.dimmed { 0.42 } else { 1.0 };
        let to_anchor = anchor_pos(spec.rect, spec.pivot_x);
        let (from_pos, from_ty, from_tx, from_sc, dur) = match prev_pose {
            Some((pr, pty, ptx, psc)) => (anchor_pos(pr, spec.pivot_x), pty, ptx, psc, anim_dur),
            None if spec.landed => {
                tree.set_visual_opacity(&root, target_op, target_op, Duration::ZERO);
                (to_anchor, spec.tilt_y_deg, spec.tilt_x_deg, spec.hover_scale, Duration::ZERO)
            }
            None => {
                tree.set_visual_opacity(&root, 0.0, target_op, anim_dur);
                (to_anchor, spec.tilt_y_deg, spec.tilt_x_deg, 0.92, anim_dur)
            }
        };
        if prev_pose.is_some() {
            tree.set_visual_opacity(&root, target_op, target_op, Duration::ZERO);
        }
        let persp_d = 920.0 * spec.scale.max(1.0);
        if let Ok(t3d) = build_3d_transform(
            tree,
            (cw, ch),
            spec.pivot_x,
            persp_d,
            from_pos,
            to_anchor,
            (from_sc, from_sc),
            (spec.hover_scale, spec.hover_scale),
            from_ty,
            spec.tilt_y_deg,
            from_tx,
            spec.tilt_x_deg,
            dur,
        ) {
            unsafe {
                let _ = root.SetEffect(&t3d);
            }
        }
        unsafe {
            let _ = tree.root.AddVisual(&root, false, None);
        }
        Some(StripCardNode {
            group_id: spec.group_id,
            windows_key: spec.windows.iter().map(|w| w.0).collect(),
            root,
            chrome_vis,
            hover_rim,
            thumbs,
            stacked_layers: layers,
            fallback_fill,
            fallback_retries: 0,
            icons: spec.icons.clone(),
            rect: spec.rect,
            radius: spec.radius,
            pivot_x: spec.pivot_x,
            tilt_y: spec.tilt_y_deg,
            tilt_x: spec.tilt_x_deg,
            scale: spec.hover_scale,
            hovered: spec.hovered,
            dimmed: spec.dimmed,
            count: spec.count,
            pal: spec.pal,
        })
    }

    fn drop_node(&self, node: StripCardNode) {
        unsafe {
            for t in &node.thumbs {
                let _ = node.root.RemoveVisual(&t.vis);
            }
            if let Some(tree) = &self.tree {
                let _ = tree.root.RemoveVisual(&node.root);
            }
        }
    }

    pub fn clear(&mut self) {
        for n in std::mem::take(&mut self.nodes) {
            self.drop_node(n);
        }
        self.shown = false;
        self.vis_x = 0.0;
        self.vis_op = 0.0;
        if let Some(tree) = &self.tree {
            unsafe {
                let _ = tree.dev.Commit();
            }
        }
    }
}

impl Drop for StageStripScene {
    fn drop(&mut self) {
        self.clear();
    }
}

struct FlightNode {
    root: IDCompositionVisual2,
    thumb: Option<RegisteredThumb>,
    content_vis: Option<IDCompositionVisual2>,
    flight: TransitionFlight,
    base_size: (f32, f32),
}

/// Persistent GPU drag card: created ONCE on drag start and updated in place at 60–1000Hz with ZERO flicker!
struct PersistentDragNode {
    source_hwnd: isize,
    root: IDCompositionVisual2,
    thumb: Option<RegisteredThumb>,
    ready_rim: Option<IDCompositionVisual2>,
    t1: IDCompositionTranslateTransform3D,
    ry: IDCompositionRotateTransform3D,
    sc: IDCompositionScaleTransform3D,
    ready: bool,
}

/// Full-monitor GPU 3D sideways transition, zero-flicker drag preview & drop-zone compositor (`fx_hwnd`).
pub struct StageTransitionScene {
    win: HWND,
    tree: Option<DCompTree>,
    flights: Vec<FlightNode>,
    drag: Option<PersistentDragNode>,
    drop_zone: Option<(IDCompositionVisual2, Rect)>,
}

impl StageTransitionScene {
    pub fn new(win_id: isize) -> Self {
        Self { win: HWND(win_id as _), tree: None, flights: Vec::new(), drag: None, drop_zone: None }
    }

    pub fn is_busy(&self) -> bool {
        !self.flights.is_empty() || self.drag.is_some() || self.drop_zone.is_some()
    }

    fn ensure_tree(&mut self, gfx: &Gfx) -> bool {
        if self.tree.as_ref().is_some_and(|t| t.generation == gfx.generation()) {
            return true;
        }
        self.clear();
        self.tree = DCompTree::new(self.win, gfx);
        self.tree.is_some()
    }

    /// Phase 1 (Frame 0): Place all outgoing & incoming thumbnails at their exact starting rects/tilts
    /// and commit BEFORE tucking real windows so there is zero flash!
    pub fn prepare_frame_zero(&mut self, gfx: &Gfx, items: &[TransitionFlight]) -> bool {
        self.clear();
        if !self.ensure_tree(gfx) || items.is_empty() {
            return false;
        }
        let Some(tree) = self.tree.as_ref() else { return false };

        for f in items {
            let base_w = f.from_rect.w.max(f.to_rect.w).max(64.0);
            let base_h = f.from_rect.h.max(f.to_rect.h).max(48.0);
            let Ok(root) = (unsafe { tree.dev.CreateVisual() }) else { continue };

            // Prefer immutable frozen snapshot (immune to DWM iconic->live surface invalidation blink!).
            // Skip creating a full-window D2D shadow surface on every switch (eliminates frame-0 allocation hitch!).
            let mut thumb = None;
            let mut content_vis = None;
            if let (Some(bmp), true) = (f.snapshot.as_deref(), tree.has_d2d) {
                if let (Ok(cv), Ok(cs)) = (unsafe { tree.dev.CreateVisual() }, make_snapshot_surface(tree, base_w, base_h, f.radius, bmp)) {
                    unsafe {
                        let _ = cv.SetContent(&cs);
                        let _ = root.AddVisual(&cv, false, None);
                    }
                    content_vis = Some(cv);
                }
            }
            if content_vis.is_none() {
                thumb = attach_cropped_thumb(self.win, tree, &root, f.source_hwnd, f.crop, rect(0.0, 0.0, base_w, base_h), f.radius, 1.0);
                if thumb.is_none() && tree.has_d2d {
                    if let (Ok(cv), Ok(cs)) = (unsafe { tree.dev.CreateVisual() }, make_base_chrome_surface(tree, base_w, base_h, f.radius, 1.0, f.pal, f.icons.len().max(1), &f.icons, false, 1, true))
                    {
                        unsafe {
                            let _ = cv.SetContent(&cs);
                            let _ = cv.SetOffsetX2(-10.0);
                            let _ = cv.SetOffsetY2(-10.0);
                            let _ = root.AddVisual(&cv, false, None);
                        }
                        content_vis = Some(cv);
                    }
                }
            }

            let sx0 = f.from_rect.w / base_w;
            let sy0 = f.from_rect.h / base_h;
            let from_anchor = anchor_pos(f.from_rect, f.pivot_x);
            if let Ok(t3d) = build_3d_transform(
                tree,
                (base_w, base_h),
                f.pivot_x,
                f.persp_d,
                from_anchor,
                from_anchor,
                (sx0, sy0),
                (sx0, sy0),
                f.from_tilt_y,
                f.from_tilt_y,
                f.from_tilt_x,
                f.from_tilt_x,
                Duration::ZERO,
            ) {
                unsafe {
                    let _ = root.SetEffect(&t3d);
                    let _ = root.cast::<IDCompositionVisual3>().and_then(|v3| v3.SetOpacity2(f.from_opacity));
                    let _ = tree.root.AddVisual(&root, false, None);
                }
            }
            self.flights.push(FlightNode { root, thumb, content_vis, flight: f.clone(), base_size: (base_w, base_h) });
        }
        unsafe {
            let _ = tree.dev.Commit();
        }
        !self.flights.is_empty()
    }

    /// Phase 2: Launch the GPU 60–240Hz 3D sideways fly-out & fly-in animation (`from -> to`).
    pub fn launch_flight(&mut self, duration: Duration) {
        let Some(tree) = self.tree.as_ref() else { return };
        for node in &self.flights {
            let f = &node.flight;
            let (bw, bh) = node.base_size;
            let sx0 = f.from_rect.w / bw;
            let sy0 = f.from_rect.h / bh;
            let sx1 = f.to_rect.w / bw;
            let sy1 = f.to_rect.h / bh;
            let from_anchor = anchor_pos(f.from_rect, f.pivot_x);
            let to_anchor = anchor_pos(f.to_rect, f.pivot_x);
            if let Ok(t3d) = build_3d_transform(tree, (bw, bh), f.pivot_x, f.persp_d, from_anchor, to_anchor, (sx0, sy0), (sx1, sy1), f.from_tilt_y, f.to_tilt_y, f.from_tilt_x, f.to_tilt_x, duration)
            {
                unsafe {
                    let _ = node.root.SetEffect(&t3d);
                    tree.set_visual_opacity(&node.root, f.from_opacity, f.to_opacity, duration);
                }
            }
        }
        unsafe {
            let _ = tree.dev.Commit();
        }
    }

    /// Immediately remove landed outgoing flight visuals (so the real 3D strip card takes over at `t = dur`
    /// with ZERO 200ms frozen ghost overlap while incoming windows finish waking up in center stage!).
    pub fn clear_outgoing_flights(&mut self) {
        if !self.flights.iter().any(|n| n.flight.is_outgoing) {
            return;
        }
        let mut keep = Vec::with_capacity(self.flights.len());
        for node in std::mem::take(&mut self.flights) {
            if node.flight.is_outgoing {
                unsafe {
                    if let Some(t) = &node.thumb {
                        let _ = node.root.RemoveVisual(&t.vis);
                    }
                    if let Some(tree) = &self.tree {
                        let _ = tree.root.RemoveVisual(&node.root);
                    }
                }
            } else {
                keep.push(node);
            }
        }
        self.flights = keep;
        if let Some(tree) = &self.tree {
            unsafe {
                let _ = tree.dev.Commit();
            }
        }
    }

    /// Replace any live-DWM-thumbnail flight visual with an immutable frozen bitmap surface right
    /// before `restore_silent(h)` wakes the target window, preventing DWM iconic->live invalidation blink!
    pub fn freeze_flights(&mut self, captures: &[(isize, Rc<Bitmap>)]) {
        let Some(tree) = self.tree.as_ref() else { return };
        if !tree.has_d2d || captures.is_empty() {
            return;
        }
        let mut changed = false;
        for node in &mut self.flights {
            if node.thumb.is_none() {
                continue;
            }
            let Some((_, bmp)) = captures.iter().find(|(h, _)| *h == node.flight.source_hwnd) else { continue };
            let (bw, bh) = node.base_size;
            if let (Ok(cv), Ok(cs)) = (unsafe { tree.dev.CreateVisual() }, make_snapshot_surface(tree, bw, bh, node.flight.radius, bmp)) {
                unsafe {
                    let _ = cv.SetContent(&cs);
                    let _ = node.root.AddVisual(&cv, false, None);
                    if let Some(old_t) = node.thumb.take() {
                        let _ = node.root.RemoveVisual(&old_t.vis);
                    }
                    if let Some(old_c) = node.content_vis.replace(cv) {
                        let _ = node.root.RemoveVisual(&old_c);
                    }
                }
                changed = true;
            }
        }
        if changed {
            unsafe {
                let _ = tree.dev.Commit();
            }
        }
    }

    /// Smoothly crossfade landed transition visuals (`1.0 -> 0.0`) over `dur` right after the real window appears!
    pub fn fade_out_flights(&mut self, dur: Duration) {
        let Some(tree) = self.tree.as_ref() else { return };
        if self.flights.is_empty() {
            return;
        }
        for node in &self.flights {
            tree.set_visual_opacity(&node.root, node.flight.to_opacity, 0.0, dur);
        }
        unsafe {
            let _ = tree.dev.Commit();
        }
    }

    /// Zero-flicker live 3D floating card preview while dragging a card out of the strip toward center stage!
    /// Creates the visual subtree ONCE and updates only GPU transform properties on every mouse move.
    pub fn show_drag_card(&mut self, gfx: &Gfx, spec: &DragPreviewSpec) {
        if !self.ensure_tree(gfx) {
            return;
        }
        let lift = if spec.ready_to_merge { 1.07 } else { 1.02 };

        // Fast path: reuse persistent drag node in place -> ZERO thumbnail re-registration, ZERO flicker!
        if let Some(d) = self.drag.as_mut().filter(|d| d.source_hwnd == spec.source_hwnd) {
            if let Some(tree) = &self.tree {
                unsafe {
                    let _ = d.t1.SetOffsetX2(spec.rect.cx());
                    let _ = d.t1.SetOffsetY2(spec.rect.cy());
                    let _ = d.ry.SetAngle2(spec.tilt_y_deg);
                    if d.ready != spec.ready_to_merge {
                        let prev_lift = if d.ready { 1.07 } else { 1.02 };
                        let dur = Duration::from_millis(120);
                        if let (Ok(ax), Ok(ay)) = (tree.curve(prev_lift, lift, dur), tree.curve(prev_lift, lift, dur)) {
                            let _ = d.sc.SetScaleX(&ax);
                            let _ = d.sc.SetScaleY(&ay);
                        } else {
                            let _ = d.sc.SetScaleX2(lift);
                            let _ = d.sc.SetScaleY2(lift);
                        }
                        if let Some(rim) = &d.ready_rim {
                            tree.set_visual_opacity(rim, if d.ready { 1.0 } else { 0.0 }, if spec.ready_to_merge { 1.0 } else { 0.0 }, dur);
                        }
                        d.ready = spec.ready_to_merge;
                    }
                    let _ = tree.dev.Commit();
                }
            }
            return;
        }

        // First frame of drag: build visual subtree ONCE!
        self.clear_drag();
        let Some(tree) = self.tree.as_ref() else { return };
        let (cw, ch) = (spec.rect.w.max(60.0), spec.rect.h.max(44.0));
        let Ok(root) = (unsafe { tree.dev.CreateVisual() }) else { return };

        if tree.has_d2d {
            let pad = (24.0 * spec.scale).round();
            if let (Ok(sv), Ok(ss)) = (unsafe { tree.dev.CreateVisual() }, make_shadow_surface(tree, cw, ch, spec.radius, pad, true)) {
                unsafe {
                    let _ = sv.SetContent(&ss);
                    let _ = sv.SetOffsetX2(-pad);
                    let _ = sv.SetOffsetY2(-pad);
                    let _ = root.AddVisual(&sv, false, None);
                }
            }
        }
        let thumb = attach_cropped_thumb(self.win, tree, &root, spec.source_hwnd, spec.crop, rect(0.0, 0.0, cw, ch), spec.radius, 0.97);
        let mut ready_rim = None;
        if tree.has_d2d {
            let overhang = (10.0 * spec.scale).round();
            let icon_on_right = spec.tilt_y_deg < -0.5;
            if let (Ok(cv), Ok(cs)) =
                (unsafe { tree.dev.CreateVisual() }, make_base_chrome_surface(tree, cw, ch, spec.radius, spec.scale, spec.pal, spec.count.max(1), &spec.icons, icon_on_right, 1, thumb.is_none()))
            {
                unsafe {
                    let _ = cv.SetContent(&cs);
                    let _ = cv.SetOffsetX2(-overhang);
                    let _ = cv.SetOffsetY2(-overhang);
                    let _ = root.AddVisual(&cv, false, None);
                }
            }
            if let (Ok(rv), Ok(rs)) = (unsafe { tree.dev.CreateVisual() }, make_hover_rim_surface(tree, cw, ch, spec.radius, spec.scale, spec.pal.accent)) {
                unsafe {
                    let _ = rv.SetContent(&rs);
                    let _ = rv.SetOffsetX2(-overhang);
                    let _ = rv.SetOffsetY2(-overhang);
                    let _ = rv.cast::<IDCompositionVisual3>().and_then(|v3| v3.SetOpacity2(if spec.ready_to_merge { 1.0 } else { 0.0 }));
                    let _ = root.AddVisual(&rv, false, None);
                }
                ready_rim = Some(rv);
            }
        }

        // Build persistent transform handles so subsequent mouse moves update ONLY scalars on the GPU!
        let made: Result<(IDCompositionTranslateTransform3D, IDCompositionRotateTransform3D, IDCompositionScaleTransform3D, IDCompositionTransform3D)> = unsafe {
            (|| {
                let t0 = tree.dev.CreateTranslateTransform3D()?;
                t0.SetOffsetX2(-cw * 0.5)?;
                t0.SetOffsetY2(-ch * 0.5)?;
                let sc = tree.dev.CreateScaleTransform3D()?;
                sc.SetScaleX2(lift)?;
                sc.SetScaleY2(lift)?;
                let ry = tree.dev.CreateRotateTransform3D()?;
                ry.SetAxisX2(0.0)?;
                ry.SetAxisY2(1.0)?;
                ry.SetAxisZ2(0.0)?;
                ry.SetAngle2(spec.tilt_y_deg)?;
                let d = cw.max(ch).max(340.0) * 2.55;
                let persp = tree.dev.CreateMatrixTransform3D()?;
                persp.SetMatrix(&Matrix4x4 {
                    M11: 1.0,
                    M12: 0.0,
                    M13: 0.0,
                    M14: 0.0,
                    M21: 0.0,
                    M22: 1.0,
                    M23: 0.0,
                    M24: 0.0,
                    M31: 0.0,
                    M32: 0.0,
                    M33: 1.0,
                    M34: -1.0 / d,
                    M41: 0.0,
                    M42: 0.0,
                    M43: 0.0,
                    M44: 1.0,
                })?;
                let t1 = tree.dev.CreateTranslateTransform3D()?;
                t1.SetOffsetX2(spec.rect.cx())?;
                t1.SetOffsetY2(spec.rect.cy())?;
                let arr: [Option<IDCompositionTransform3D>; 5] = [Some(t0.cast()?), Some(sc.cast()?), Some(ry.cast()?), Some(persp.cast()?), Some(t1.cast()?)];
                let grp = tree.dev.CreateTransform3DGroup(&arr)?;
                Ok((t1, ry, sc, grp))
            })()
        };
        if let Ok((t1, ry, sc, grp)) = made {
            unsafe {
                let _ = root.SetEffect(&grp);
                tree.set_visual_opacity(&root, 0.0, 1.0, Duration::from_millis(90));
                let _ = tree.root.AddVisual(&root, false, None);
                let _ = tree.dev.Commit();
            }
            self.drag = Some(PersistentDragNode { source_hwnd: spec.source_hwnd, root, thumb, ready_rim, t1, ry, sc, ready: spec.ready_to_merge });
        }
    }

    pub fn clear_drag(&mut self) {
        if let Some(d) = self.drag.take() {
            unsafe {
                if let Some(t) = &d.thumb {
                    let _ = d.root.RemoveVisual(&t.vis);
                }
                if let Some(tree) = &self.tree {
                    let _ = tree.root.RemoveVisual(&d.root);
                    let _ = tree.dev.Commit();
                }
            }
        }
    }

    /// Show a sleek persistent frosted-glass glowing drop zone along the Stage Strip while dragging
    /// any active window toward the edge to park it in Stage Manager (reused in place -> zero flicker!).
    pub fn show_drop_zone(&mut self, gfx: &Gfx, zone: Rect, radius: f32, scale: f32, pal: &Palette) {
        let accent = pal.accent;
        if !self.ensure_tree(gfx) || zone.w < 40.0 || zone.h < 60.0 {
            return;
        }
        if self.drop_zone.as_ref().is_some_and(|(_, r)| (r.x - zone.x).abs() < 2.0 && (r.y - zone.y).abs() < 2.0 && (r.w - zone.w).abs() < 2.0 && (r.h - zone.h).abs() < 2.0) {
            return;
        }
        self.clear_drop_zone();
        let Some(tree) = self.tree.as_ref() else { return };
        if !tree.has_d2d {
            return;
        }
        let Ok(vis) = (unsafe { tree.dev.CreateVisual() }) else { return };
        let (zw, zh) = (zone.w.ceil().max(1.0), zone.h.ceil().max(1.0));
        let surf = tree.create_surface(zw as u32, zh as u32, |dc| unsafe {
            let fill = d2d(accent.alpha(0.15));
            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 2.0, top: 2.0, right: zw - 2.0, bottom: zh - 2.0 }, radiusX: radius, radiusY: radius };
            if let Ok(fb) = dc.CreateSolidColorBrush(&fill, None) {
                dc.FillRoundedRectangle(&rr, &fb);
            }
            if let Ok(glow) = dc.CreateSolidColorBrush(&d2d(accent.alpha(0.34)), None) {
                dc.DrawRoundedRectangle(&rr, &glow, (5.0 * scale).max(4.0), None);
            }
            if let Ok(rim) = dc.CreateSolidColorBrush(&d2d(accent.alpha(0.92)), None) {
                dc.DrawRoundedRectangle(&rr, &rim, (2.2 * scale).max(2.0), None);
            }
        });
        if let Ok(s) = surf {
            unsafe {
                let _ = vis.SetContent(&s);
                let _ = vis.SetOffsetX2(zone.x);
                let _ = vis.SetOffsetY2(zone.y);
                tree.set_visual_opacity(&vis, 0.0, 1.0, Duration::from_millis(120));
                let _ = tree.root.AddVisual(&vis, false, None);
                let _ = tree.dev.Commit();
            }
            self.drop_zone = Some((vis, zone));
        }
    }

    pub fn clear_drop_zone(&mut self) {
        if let Some((vis, _)) = self.drop_zone.take() {
            unsafe {
                if let Some(tree) = &self.tree {
                    let _ = tree.root.RemoveVisual(&vis);
                    let _ = tree.dev.Commit();
                }
            }
        }
    }

    /// Clear ONLY landed flight visuals without disturbing an active card drag or drop-zone highlight.
    pub fn clear_flights(&mut self) {
        if self.flights.is_empty() {
            return;
        }
        for node in std::mem::take(&mut self.flights) {
            unsafe {
                if let Some(t) = &node.thumb {
                    let _ = node.root.RemoveVisual(&t.vis);
                }
                if let Some(tree) = &self.tree {
                    let _ = tree.root.RemoveVisual(&node.root);
                }
            }
        }
        if let Some(tree) = &self.tree {
            unsafe {
                let _ = tree.dev.Commit();
            }
        }
    }

    pub fn clear(&mut self) {
        self.clear_drag();
        self.clear_drop_zone();
        self.clear_flights();
    }
}

impl Drop for StageTransitionScene {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_axis_perspective_projects_trapezoid_and_eye_fan() {
        let sz = (260.0, 150.0);
        let (x, y) = project_2axis_3d(sz, (260.0, 150.0), 0.0, 0.0);
        assert!((x - 260.0).abs() < 0.01 && (y - 150.0).abs() < 0.01);

        let left_h = project_2axis_3d(sz, (0.0, 150.0), 24.0, 0.0).1 - project_2axis_3d(sz, (0.0, 0.0), 24.0, 0.0).1;
        let right_h = project_2axis_3d(sz, (260.0, 150.0), 24.0, 0.0).1 - project_2axis_3d(sz, (260.0, 0.0), 24.0, 0.0).1;
        assert!(left_h > right_h * 1.05, "left_h={left_h} should be noticeably taller than right_h={right_h}");

        let r_left_h = project_2axis_3d(sz, (0.0, 150.0), -24.0, 0.0).1 - project_2axis_3d(sz, (0.0, 0.0), -24.0, 0.0).1;
        let r_right_h = project_2axis_3d(sz, (260.0, 150.0), -24.0, 0.0).1 - project_2axis_3d(sz, (260.0, 0.0), -24.0, 0.0).1;
        assert!(r_right_h > r_left_h * 1.05);

        let top_w = project_2axis_3d(sz, (260.0, 0.0), 0.0, 5.5).0 - project_2axis_3d(sz, (0.0, 0.0), 0.0, 5.5).0;
        let bot_w = project_2axis_3d(sz, (260.0, 150.0), 0.0, 5.5).0 - project_2axis_3d(sz, (0.0, 150.0), 0.0, 5.5).0;
        assert!(bot_w > top_w, "bot_w={bot_w} should exceed top_w={top_w} under positive eye-line pitch");

        // Outer-edge hinge alignment: left edge stays pinned at x=0 with exact crisp height, right edge recedes inward!
        let l_top = project_hinge_3d(sz, 0.0, 920.0, (0.0, 0.0), 18.0);
        let l_bot = project_hinge_3d(sz, 0.0, 920.0, (0.0, 150.0), 18.0);
        let r_top = project_hinge_3d(sz, 0.0, 920.0, (260.0, 0.0), 18.0);
        let r_bot = project_hinge_3d(sz, 0.0, 920.0, (260.0, 150.0), 18.0);
        assert!(l_top.0.abs() < 0.01 && l_bot.0.abs() < 0.01, "left outer edge must stay razor-straight");
        assert!(((l_bot.1 - l_top.1) - 150.0).abs() < 0.01, "outer hinge keeps exact height");
        assert!((r_bot.1 - r_top.1) < 146.0, "inner edge recedes cleanly toward center stage");
    }

    #[test]
    fn stacked_layer_rects_matches_strip_fan_geometry() {
        let base = rect(0.0, 0.0, 240.0, 150.0);
        assert!(stacked_layer_rects(base, 0, 1.0).is_empty());
        assert_eq!(stacked_layer_rects(base, 1, 1.0), vec![base]);
        assert_eq!(stacked_layer_rects(base, 2, 1.0), vec![rect(0.0, 14.0, 220.0, 136.0), rect(20.0, 0.0, 220.0, 136.0)]);
        assert_eq!(stacked_layer_rects(base, 4, 1.0).len(), 3);
    }
}
