//! A small vocabulary for drawing interface: rounded boxes, text, icons, rings, charts.
//! All coordinates are device-independent pixels.
use crate::gfx::Gfx;
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_numerics::{Matrix3x2, Vector2};

/// Fluent UI System Icons of Microsoft, as many as are used (`tools/icons.py`).
static OWN_ICONS: &[u8] = include_bytes!("../assets/icons.ttf");
/// They have a margin that the icons of Windows do not have.
const OWN_SIZE: f32 = 1.2;
/// Should that font not load.
const ICONS: &str = "Segoe Fluent Icons";
const ICONS_FALLBACK: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

type Key = (u32, u16, Align, bool, bool);

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    icons: Option<IDWriteFontCollection>,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    family: RefCell<(HSTRING, HSTRING)>,
    typeface: Cell<u32>,
    round: ID2D1StrokeStyle,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
    /// How round corners are, from 0 to 1. What is round as a whole stays so.
    pub corners: Cell<f32>,
    /// While screens are checked: every text that did not fit, its place, and how much it needs.
    pub cuts: RefCell<Option<Vec<Cut>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub text: String,
    pub has: (f32, f32),
    pub needs: (f32, f32),
}

/// The size of a line of text, by its text, size and weight.
type Widths = HashMap<(String, u32, u16), (f32, f32)>;

fn own_icons(f: &IDWriteFactory) -> Result<IDWriteFontCollection> {
    unsafe {
        let f: IDWriteFactory5 = f.cast()?;
        let loader = f.CreateInMemoryFontFileLoader()?;
        f.RegisterFontFileLoader(&loader)?;
        // Without an owner it makes a copy of the font for itself.
        let file = loader.CreateInMemoryFontFileReference(&f, OWN_ICONS.as_ptr() as _, OWN_ICONS.len() as u32, None)?;
        let set = f.CreateFontSetBuilder()?;
        set.AddFontFile(&file)?;
        f.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?.cast()
    }
}

impl Shared {
    /// Whether there is an icon of our own in that place.
    pub fn has_icon(&self, glyph: char) -> bool {
        let Some(c) = &self.icons else { return false };
        (|| unsafe { c.GetFontFamily(0)?.GetFont(0)?.HasCharacter(glyph as u32) })().is_ok_and(|b| b.as_bool())
    }
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Self {
                icons: own_icons(&dwrite).ok(),
                dwrite,
                tabular,
                widths: Default::default(),
                corners: Cell::new(1.0),
                cuts: Default::default(),
                formats: Default::default(),
                typeface: Default::default(),
                family: RefCell::new(("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into())),
                round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)?,
            })
        }
    }
    /// Empty name: the system's own typeface.
    pub fn set_family(&self, name: &str) {
        self.typeface.set(self.typeface.get() + 1);
        let sys = name.is_empty() || !self.has_family(name);
        *self.family.borrow_mut() = if sys { ("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into()) } else { (name.into(), name.into()) };
        self.formats.borrow_mut().clear();
        self.widths.borrow_mut().clear();
    }
    /// Changes with every `set_family`.
    pub fn typeface(&self) -> u32 {
        self.typeface.get()
    }
    fn has_family(&self, name: &str) -> bool {
        unsafe {
            let mut c = None;
            let (mut i, mut ok) = (0, BOOL(0));
            self.dwrite.GetSystemFontCollection(&mut c, false).is_ok() && c.is_some_and(|c: IDWriteFontCollection| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).is_ok()) && ok.as_bool()
        }
    }
    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool, icon: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align, wrap, icon);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let fam = self.family.borrow();
            let own = self.icons.as_ref().filter(|_| icon);
            let name = if own.is_some() {
                h!("Smoove Icons").clone()
            } else if icon {
                HSTRING::from(if self.has_family(ICONS) { ICONS } else { ICONS_FALLBACK })
            } else if size >= 18.0 {
                fam.1.clone()
            } else {
                fam.0.clone()
            };
            let f = self.dwrite.CreateTextFormat(&name, own, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if !icon {
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some(), false)?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (text.to_string(), (size * 100.0) as u32, weight);
        if let Some(m) = self.widths.borrow().get(&key).filter(|_| wrap.is_none()) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        if wrap.is_none() {
            let mut w = self.widths.borrow_mut();
            if w.len() > 2000 {
                w.clear();
            }
            w.insert(key, out);
        }
        out
    }
    /// Where the caret stands before character `at` of a wrapped text: its left edge, the top of its line and how tall that is.
    pub fn caret_in(&self, text: &str, size: f32, weight: u16, wrap: f32, at: usize) -> Rect {
        let line = self.measure("x", size, weight, None).1;
        let at: usize = text.chars().take(at).map(char::len_utf16).sum();
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        match self.layout(text, size, weight, Some(wrap)).and_then(|l| unsafe { l.HitTestTextPosition(at as u32, false, &mut x, &mut y, &mut m) }) {
            Ok(()) => rect(x, y, 0.0, if m.height > 0.0 { m.height } else { line }),
            Err(_) => rect(0.0, 0.0, 0.0, line),
        }
    }
    /// Which character of a wrapped text is at that point.
    pub fn char_in(&self, text: &str, size: f32, weight: u16, wrap: f32, (x, y): (f32, f32)) -> usize {
        let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        if self.layout(text, size, weight, Some(wrap)).and_then(|l| unsafe { l.HitTestPoint(x, y, &mut trail, &mut inside, &mut m) }).is_err() {
            return 0;
        }
        let at = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
        let all: Vec<char> = text.chars().collect();
        let mut n = 0;
        let i = all
            .iter()
            .take_while(|c| {
                n += c.len_utf16();
                n <= at
            })
            .count();
        // Past the end of a line is before its break, not at the start of the next one.
        if trail.as_bool() && i > 0 && all[i - 1] == '\n' {
            i - 1
        } else {
            i
        }
    }
    /// The places that a part of a wrapped text covers, one for each line.
    pub fn marks_in(&self, text: &str, size: f32, weight: u16, wrap: f32, (a, b): (usize, usize)) -> Vec<Rect> {
        let to16 = |n: usize| text.chars().take(n).map(char::len_utf16).sum::<usize>() as u32;
        let (a, b) = (to16(a), to16(b));
        let mut v = vec![DWRITE_HIT_TEST_METRICS::default(); 512];
        let mut n = 0;
        let r = self.layout(text, size, weight, Some(wrap)).and_then(|l| unsafe { l.HitTestTextRange(a, b.saturating_sub(a), 0.0, 0.0, Some(&mut v), &mut n) });
        // An empty line in between is still marked.
        v.iter().take(if r.is_ok() { n as usize } else { 0 }).map(|m| rect(m.left, m.top, m.width.max(4.0), m.height)).collect()
    }
    /// Which character is at `x`.
    pub fn char_at(&self, text: &str, size: f32, weight: u16, x: f32) -> usize {
        if text.is_empty() || x <= 0.0 {
            return 0;
        }
        unsafe {
            let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
            let Ok(l) = self.layout(text, size, weight, None) else { return 0 };
            let mut tm = DWRITE_TEXT_METRICS::default();
            let y = if l.GetMetrics(&mut tm).is_ok() { tm.top + tm.height * 0.5 } else { 50_000.0 };
            if l.HitTestPoint(x, y, &mut trail, &mut inside, &mut m).is_err() {
                return 0;
            }
            let u16s = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
            let mut n = 0;
            text.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= u16s
                })
                .count()
        }
    }
}

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    gpu: RefCell<Option<(u64, ID2D1Bitmap1)>>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Rc::new(Bitmap { w, h, bgra, gpu: RefCell::new(None) })
    }
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    pub size: (f32, f32),
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, size: (f32, f32)) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, size, seen: rect(0.0, 0.0, size.0, size.1), clips: vec![] }
    }
    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }
    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        // To check a screen is to check all of it.
        if self.gfx.shared.cuts.borrow().is_some() {
            return true;
        }
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let col = self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    fn corner(&self, a: Rect, radius: f32) -> f32 {
        let full = a.w.min(a.h) / 2.0;
        if radius + 0.5 >= full {
            full
        } else {
            radius * self.gfx.shared.corners.get()
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = self.corner(a, radius);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        let q = self.corner(a, radius);
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        if let Some(b) = self.gradient(stops, (a.x, a.y), end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        let q = (self.corner(a, radius) - width / 2.0).max(0.0);
        let a = a.inset(width / 2.0, width / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    /// Hardware-accelerated rotating linear-gradient border stroke for fluid voice/AI glow.
    pub fn stroke_gradient_angle(&self, a: Rect, radius: f32, width: f32, stops: &[(f32, Color)], angle_rad: f32) {
        if a.w <= 0.0 || a.h <= 0.0 || stops.is_empty() {
            return;
        }
        let q = (self.corner(a, radius) - width / 2.0).max(0.0);
        let inset = a.inset(width / 2.0, width / 2.0);
        let cx = inset.x + inset.w * 0.5;
        let cy = inset.y + inset.h * 0.5;
        let rx = inset.w * 0.55;
        let ry = inset.h * 0.55;
        let (s, c) = angle_rad.sin_cos();
        let start = (cx - rx * c, cy - ry * s);
        let end = (cx + rx * c, cy + ry * s);
        if let Some(b) = self.gradient(stops, start, end) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(inset), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    /// An arc from twelve o'clock, clockwise; `from` and `to` in 0..=1.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, radius: f32, width: f32, from: f32, to: f32, col: Color) {
        let len = (to - from).clamp(0.0, 1.0);
        if len <= 0.002 {
            return;
        }
        if len >= 0.999 {
            if let Some(b) = self.brush(col) {
                unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b, width, None) }
            }
            return;
        }
        let at = |t: f32| {
            let (s, c) = (t * std::f32::consts::TAU).sin_cos();
            v2(x + radius * s, y - radius * c)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(from + len),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if len > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, value: f32, col: Color, track: Color) {
        self.arc(x, y, radius, width, 0.0, 1.0, track);
        self.arc(x, y, radius, width, 0.0, value.clamp(0.0, 1.0), col);
    }
    /// Draining progress border around a rounded pill rectangle, clockwise from 12 o'clock (`fraction` in 0..=1).
    #[allow(clippy::too_many_arguments)]
    pub fn pill_progress(&self, a: Rect, radius: f32, width: f32, fraction: f32, col: Color, track: Color) {
        let frac = fraction.clamp(0.0, 1.0);
        let r = radius.clamp(0.0, (a.w.min(a.h) / 2.0).max(0.0));
        if track.a > 0.001 {
            self.stroke(a, r, width, track);
        }
        if frac <= 0.002 {
            return;
        }
        if frac >= 0.999 {
            self.stroke(a, r, width, col);
            return;
        }
        let hl = (a.w - 2.0 * r).max(0.0);
        let vl = (a.h - 2.0 * r).max(0.0);
        let arc_len = std::f32::consts::FRAC_PI_2 * r;
        let perim = 2.0 * hl + 2.0 * vl + 4.0 * arc_len;
        if perim <= 0.01 {
            return;
        }
        let mut rem = perim * frac;
        let g = self.path(|s| unsafe {
            let cx = a.x + a.w / 2.0;
            s.BeginFigure(v2(cx, a.y), D2D1_FIGURE_BEGIN_HOLLOW);
            let line = |rem: &mut f32, x0: f32, y0: f32, x1: f32, y1: f32, len: f32| {
                if *rem <= 0.0 || len <= 0.001 {
                    return;
                }
                let t = (*rem / len).min(1.0);
                s.AddLine(v2(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
                *rem -= len;
            };
            let corner = |rem: &mut f32, ox: f32, oy: f32, a0: f32| {
                if *rem <= 0.0 || arc_len <= 0.001 {
                    return;
                }
                let t = (*rem / arc_len).min(1.0);
                let ang = a0 + std::f32::consts::FRAC_PI_2 * t;
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: v2(ox + r * ang.cos(), oy + r * ang.sin()),
                    size: D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                *rem -= arc_len;
            };
            // 1. Top-right half-straight
            line(&mut rem, cx, a.y, a.right() - r, a.y, hl * 0.5);
            // 2. Top-right arc (-PI/2 -> 0)
            corner(&mut rem, a.right() - r, a.y + r, -std::f32::consts::FRAC_PI_2);
            // 3. Right straight
            line(&mut rem, a.right(), a.y + r, a.right(), a.bottom() - r, vl);
            // 4. Bottom-right arc (0 -> PI/2)
            corner(&mut rem, a.right() - r, a.bottom() - r, 0.0);
            // 5. Bottom straight
            line(&mut rem, a.right() - r, a.bottom(), a.x + r, a.bottom(), hl);
            // 6. Bottom-left arc (PI/2 -> PI)
            corner(&mut rem, a.x + r, a.bottom() - r, std::f32::consts::FRAC_PI_2);
            // 7. Left straight
            line(&mut rem, a.x, a.bottom() - r, a.x, a.y + r, vl);
            // 8. Top-left arc (PI -> 3PI/2)
            corner(&mut rem, a.x + r, a.y + r, std::f32::consts::PI);
            // 9. Top-left half-straight
            line(&mut rem, a.x + r, a.y, cx, a.y, hl * 0.5);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// A filled shape through `points`, its corners rounded by `round`. `col` has to be opaque.
    pub fn shape(&self, points: &[(f32, f32)], round: f32, col: Color) {
        let Some((first, rest)) = points.split_first() else { return };
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(first.0, first.1), D2D1_FIGURE_BEGIN_FILLED);
            for p in rest {
                s.AddLine(v2(p.0, p.1));
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe {
                self.dc.FillGeometry(&g, &b, None);
                self.dc.DrawGeometry(&g, &b, round * 2.0, &self.gfx.shared.round);
            }
        }
    }
    /// A smooth line through `values` (0..=1, left to right), optionally with a soft fill below.
    pub fn chart(&self, a: Rect, values: &[f32], width: f32, col: Color, fill: bool) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (values.len() - 1) as f32;
        let p = |i: usize| (a.x + i as f32 * step, a.bottom() - values[i].clamp(0.0, 1.0) * a.h);
        let curve = |s: &ID2D1GeometrySink| unsafe {
            for i in 1..values.len() {
                let (p0, p1) = (p(i - 1), p(i));
                let mx = (p0.0 + p1.0) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(mx, p0.1), point2: v2(mx, p1.1), point3: v2(p1.0, p1.1) });
            }
        };
        if fill {
            let g = self.path(|s| unsafe {
                s.BeginFigure(v2(a.x, a.bottom()), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v2(p(0).0, p(0).1));
                curve(s);
                s.AddLine(v2(a.right(), a.bottom()));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            if let (Some(g), Some(b)) = (g, self.gradient(&[(0.0, col.alpha(col.a * 0.35)), (1.0, col.alpha(0.0))], (a.x, a.y), (a.x, a.bottom()))) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(p(0).0, p(0).1), D2D1_FIGURE_BEGIN_HOLLOW);
            curve(s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap, false) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            if let Some(v) = sh.cuts.borrow_mut().as_mut() {
                let needs = sh.measure(s, t.size, t.weight, t.wrap.then_some(a.w));
                if !t.wrap && needs.0 > a.w + 0.5 || t.wrap && needs.1 > a.h + 2.0 {
                    v.push(Cut { text: s.into(), has: (a.w, a.h), needs });
                }
            }
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// How high the text gets when it is broken into lines of this width.
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.gfx.shared.measure(s, size, weight, Some(w)).1
    }
    /// A drawing in colour, an SVG file of paths and gradients, as large as fits into `a`.
    pub fn drawing(&self, svg: &'static [u8], a: Rect) {
        if !self.sees(a) {
            return;
        }
        let side = a.w.min(a.h);
        let _ = (|| -> Result<()> {
            unsafe {
                let dc: ID2D1DeviceContext5 = self.dc.cast()?;
                let (gen, key) = (self.gfx.generation(), svg.as_ptr() as usize);
                let known = self.gfx.drawings.borrow().get(&key).filter(|d| d.0 == gen).map(|d| d.1.clone());
                let doc = match known {
                    Some(d) => d,
                    None => {
                        let bytes = SHCreateMemStream(Some(svg)).ok_or(E_OUTOFMEMORY)?;
                        let d = dc.CreateSvgDocument(&bytes, D2D_SIZE_F { width: side, height: side })?;
                        self.gfx.drawings.borrow_mut().insert(key, (gen, d.clone()));
                        d
                    }
                };
                doc.SetViewportSize(D2D_SIZE_F { width: side, height: side })?;
                let root = doc.GetRoot()?;
                let length = D2D1_SVG_LENGTH { value: 100.0, units: D2D1_SVG_LENGTH_UNITS_PERCENTAGE };
                for name in [w!("width"), w!("height")] {
                    root.SetAttributeValue2(name, D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH, &length as *const _ as _, size_of_val(&length) as u32)?;
                }
                let mut was = Matrix3x2::default();
                dc.GetTransform(&mut was);
                dc.SetTransform(&(Matrix3x2::translation(a.cx() - side / 2.0, a.cy() - side / 2.0) * was));
                dc.DrawSvgDocument(&doc);
                dc.SetTransform(&was);
                Ok(())
            }
        })();
    }
    /// An icon, centred in `a`.
    pub fn icon(&self, glyph: char, a: Rect, size: f32, col: Color) {
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let size = if self.gfx.shared.icons.is_some() { size * OWN_SIZE } else { size };
            let Ok(f) = self.gfx.shared.format(size, 400, Align::Center, false, true) else { return };
            let mut buf = [0u16; 2];
            let grow = a.inset(-size, -size);
            self.dc.DrawText(glyph.encode_utf16(&mut buf), &f, &r(grow), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    fn upload(&self, b: &Bitmap) -> Option<ID2D1Bitmap1> {
        let gen = self.gfx.generation();
        if let Some((g, x)) = b.gpu.borrow().as_ref() {
            if *g == gen {
                return Some(x.clone());
            }
        }
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: b.w, height: b.h },
                Some(b.bgra.as_ptr() as _),
                b.w * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        *b.gpu.borrow_mut() = Some((gen, made.clone()));
        Some(made)
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let radius = self.corner(a, radius);
        let k = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k, b.h as f32 * k);
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: a.cx() - w / 2.0, M32: a.cy() - h / 2.0 };
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: m };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    /// The whole image stretched to `to`, of which only what lies in the frame can be seen.
    pub fn image_at(&mut self, b: &Bitmap, to: Rect, frame: Rect, radius: f32) {
        if !self.sees(frame) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let radius = self.corner(frame, radius);
        let m = Matrix3x2 { M11: to.w / b.w as f32, M12: 0.0, M21: 0.0, M22: to.h / b.h as f32, M31: to.x, M32: to.y };
        // Beside the image there is nothing, instead of its last row of pixels.
        self.clip(to);
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: m })) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(frame), radiusX: radius, radiusY: radius }, &br);
            }
        }
        self.unclip();
    }
    /// The whole image inside `a`, keeping its shape.
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let to = r(a.center(b.w as f32 * k, b.h as f32 * k));
        unsafe { self.dc.DrawBitmap(&img, Some(&to), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// Draw inside `r` as if it were a painter of its own.
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        let base = Matrix3x2 { M31: self.base.M31 + r.x * self.scale, M32: self.base.M32 + r.y * self.scale, ..self.base };
        let mut p = Painter::new(self.dc, self.gfx, base, self.scale, (r.w, r.h));
        // Things may stick out of `r`, so only the outer limits count.
        p.seen = self.seen.offset(-r.x, -r.y);
        draw(&mut p);
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
    /// Black pixels of a rounded, blurred box: the shadow texture.
    pub(crate) fn raw(&self, w: u32, h: u32, bgra: &[u8]) {
        let b = Bitmap { w, h, bgra: bgra.to_vec(), gpu: RefCell::new(None) };
        if let Some(img) = self.upload(&b) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn char_at_tracks_horizontal_positions() {
        let sh = crate::Gfx::fonts().unwrap();
        let text = "hello world";
        let full = sh.measure(text, 16.0, 400, None).0;
        assert_eq!(sh.char_at(text, 16.0, 400, -5.0), 0);
        assert_eq!(sh.char_at(text, 16.0, 400, 0.0), 0);
        let mid = sh.char_at(text, 16.0, 400, full * 0.5);
        assert!(mid > 2 && mid < text.len() - 2, "mid={mid} full={full}");
        assert_eq!(sh.char_at(text, 16.0, 400, full + 20.0), text.len());
    }
}
