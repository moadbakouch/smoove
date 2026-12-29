//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::{Matrix3x2, Matrix4x4};

/// A live thumbnail positioned inside a host window with optional GPU 3D Y-axis perspective tilt
/// (used by Stage Manager's edge strip).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TiltedThumb {
    pub source: isize,
    pub at: Rect,
    /// Degrees to tilt around the Y axis (`+12.0` on left edge, `-12.0` on right edge, `0.0` flat on hover).
    pub tilt_deg: f32,
    pub opacity: f32,
}

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The point around which they grow and shrink, and until when they are on their way out.
    centre: (f32, f32),
    out: Option<Instant>,
}

/// The two ways things move in `glass`: `ease` for what comes, `drift` for what goes.
const EASE: [f32; 4] = [0.16, 1.0, 0.3, 1.0];
const DRIFT: [f32; 4] = [0.35, 0.0, 0.65, 1.0];
/// Where a Bézier curve from 0 to 1 is at `x`.
fn along(c: [f32; 4], x: f32) -> f32 {
    let at = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if at(c[0], c[2], mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(c[1], c[3], (lo + hi) / 2.0)
}
impl Tree {
    /// The same movement the glass makes, in the words of this other compositor.
    fn curve(&self, c: [f32; 4], from: f32, to: f32, time: Duration) -> Result<IDCompositionAnimation> {
        const STEPS: usize = 24;
        let t = time.as_secs_f32().max(0.001);
        let v = |i: usize| from + (to - from) * along(c, i as f32 / STEPS as f32);
        unsafe {
            let a = self.dev.CreateAnimation()?;
            for i in 0..STEPS {
                a.AddCubic((t * i as f32 / STEPS as f32) as f64, v(i), (v(i + 1) - v(i)) / (t / STEPS as f32), 0.0, 0.0)?;
            }
            a.End(t as f64, to)?;
            Ok(a)
        }
    }
    fn go(&self, c: [f32; 4], centre: (f32, f32), size: (f32, f32), see: (f32, f32), time: Duration) -> Result<()> {
        unsafe {
            let s = self.dev.CreateScaleTransform()?;
            s.SetCenterX2(centre.0)?;
            s.SetCenterY2(centre.1)?;
            s.SetScaleX(&self.curve(c, size.0, size.1, time)?)?;
            s.SetScaleY(&self.curve(c, size.0, size.1, time)?)?;
            self.host.SetTransform(&s)?;
            self.host.cast::<IDCompositionVisual3>()?.SetOpacity(&self.curve(c, see.0, see.1, time)?)?;
            self.dev.Commit()
        }
    }
    fn still(&self) -> Result<()> {
        unsafe {
            self.host.SetTransform(None)?;
            self.host.cast::<IDCompositionVisual3>()?.SetOpacity2(1.0)
        }
    }
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    /// Of the window itself.
    size: (f32, f32),
    id: isize,
    /// Only with rounded corners, which have to be as round at every size.
    page: Option<(IDCompositionVisual2, IDCompositionRectangleClip)>,
    tilt_deg: f32,
    opacity: f32,
}
/// How much smaller it gets, and where it goes, to fit into `at`.
fn fit(at: Rect, (w, h): (f32, f32)) -> (f32, Rect) {
    let k = (at.w / w).min(at.h / h).min(1.0);
    let q = at.center((w * k).round(), (h * k).round());
    (k, rect(q.x.round(), q.y.round(), q.w, q.h))
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], centre: (0.0, 0.0), out: None }
    }
    pub fn leaving(&self) -> bool {
        self.out.is_some()
    }
    pub fn count(&self) -> usize {
        self.shown.len()
    }
    pub fn matches(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.len() == list.len() && self.shown.iter().zip(list).all(|(a, b)| a.source == b.0 && a.at == b.1)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if self.tree.is_none() {
            self.tree = unsafe {
                (|| -> Result<Tree> {
                    let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                    let _target = dev.CreateTargetForHwnd(self.win, true)?;
                    let host = dev.CreateVisual()?;
                    _target.SetRoot(&host)?;
                    Ok(Tree { dev, host, _target })
                })()
                .ok()
            };
        }
        self.tree.as_ref()
    }
    /// They come together with the glass they are on, which grows around `centre` from `size`.
    pub fn enter(&mut self, centre: (f32, f32), size: f32, time: Duration) {
        self.centre = centre;
        if let Some(t) = self.tree.as_ref().filter(|_| !time.is_zero()) {
            let _ = t.go(EASE, centre, (size, 1.0), (0.0, 1.0), time);
        }
    }
    /// And they leave with it.
    pub fn leave(&mut self, size: f32, time: Duration) {
        if self.shown.is_empty() || self.out.is_some() {
            return;
        }
        match self.tree.as_ref().filter(|_| !time.is_zero() && self.shown.iter().all(|p| p.page.is_some())) {
            Some(t) if t.go(DRIFT, self.centre, (1.0, size), (1.0, 0.0), time).is_ok() => self.out = Some(Instant::now() + time),
            _ => self.clear(),
        }
    }
    /// Returns when to call again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        if self.out.is_some_and(|t| now >= t) {
            self.clear();
        }
        self.out
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if self.out.is_some() {
            self.clear();
        }
        if self.matches(list) {
            return;
        }
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that is there already goes to its new place.
            let pic = match old.iter().position(|p| p.source == *source) {
                Some(i) => Some(old.remove(i).moved(*at, radius)),
                None => self.add(*source, *at, radius),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.dev.Commit();
            }
        }
    }
    /// Stage Manager: display live thumbnails with optional GPU 3D Y-axis perspective tilt.
    /// Reuses existing DWM thumbnails in place so hover straighten & reordering never flicker.
    pub fn show_tilted(&mut self, list: &[TiltedThumb], radius: f32) {
        if self.out.is_some() {
            self.clear();
        }
        let mut old = std::mem::take(&mut self.shown);
        for item in list {
            let op = item.opacity.clamp(0.0, 1.0);
            let existing = old.iter().position(|p| p.source == item.source).map(|i| old.remove(i));
            let pic = match existing {
                Some(mut p) => {
                    let moved = p.at != item.at;
                    let tilted = (p.tilt_deg - item.tilt_deg).abs() > 0.05;
                    let op_changed = (p.opacity - op).abs() > 0.01;
                    if moved {
                        p = p.moved(item.at, radius);
                    }
                    if moved || tilted {
                        p.tilt_deg = item.tilt_deg;
                        if let (Some((vis, _)), Some(t)) = (&p.page, &self.tree) {
                            let _ = apply_tilt(t, vis, p.size, item.tilt_deg);
                        }
                    }
                    if op_changed {
                        p.opacity = op;
                        if let Some((vis, _)) = &p.page {
                            unsafe {
                                let _ = vis.cast::<IDCompositionVisual3>().and_then(|v3| v3.SetOpacity2(op));
                            }
                        }
                    }
                    Some(p)
                }
                None => self.add(item.source, item.at, radius).map(|mut p| {
                    p.tilt_deg = item.tilt_deg;
                    p.opacity = op;
                    if let (Some((vis, _)), Some(t)) = (&p.page, &self.tree) {
                        let _ = apply_tilt(t, vis, p.size, item.tilt_deg);
                        unsafe {
                            let _ = vis.cast::<IDCompositionVisual3>().and_then(|v3| v3.SetOpacity2(op));
                        }
                    }
                    p
                }),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.dev.Commit();
            }
        }
    }
    /// At once.
    pub fn clear(&mut self) {
        if self.out.take().is_some() {
            if let Some(t) = &self.tree {
                let _ = t.still();
            }
        }
        if self.shown.is_empty() {
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.dev.Commit();
            }
        }
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some((v, _)), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let (k, q) = fit(at, (w, h));
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if let (Some(f), Some(t)) = (shared(), self.tree()) {
                const ENABLE_3D: u32 = 0x400_0000;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                    rcDestination: whole,
                    rcSource: whole,
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                    let v = IUnknown::from_raw(v);
                    if let Ok(page) = place(t, &v, q, k, (w, h), radius) {
                        let _ = DwmUnregisterThumbnail(plain);
                        return Some(Pic { source: src, at, fills: q, k, size: (w, h), id, page: Some(page), tilt_deg: 0.0, opacity: 1.0 });
                    }
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
            let p = Pic { source: src, at, fills: q, k, size: (w, h), id: plain, page: None, tilt_deg: 0.0, opacity: 1.0 };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect, radius: f32) -> Pic {
        if self.at != at {
            (self.k, self.fills) = fit(at, self.size);
            self.at = at;
            if let Some((_, clip)) = &self.page {
                let _ = round(clip, radius / self.k.max(0.01));
            }
            self.put();
        }
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some((v, _)) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x, M32: q.y }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

/// Compute a row-vector 4×4 perspective Y-rotation matrix around `(w/2, h/2)` for DirectComposition.
fn tilt_matrix_4x4((w, h): (f32, f32), deg: f32) -> [[f32; 4]; 4] {
    if deg.abs() < 0.05 {
        return [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    }
    let mul = |a: [[f32; 4]; 4], b: [[f32; 4]; 4]| -> [[f32; 4]; 4] {
        let mut out = [[0.0f32; 4]; 4];
        for i in 0..4 {
            for j in 0..4 {
                out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + a[i][3] * b[3][j];
            }
        }
        out
    };
    let (cx, cy) = (w * 0.5, h * 0.5);
    let rad = deg.to_radians();
    let (s, c) = (rad.sin(), rad.cos());
    let d = w.max(h).max(200.0) * 3.0;
    let t0 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-cx, -cy, 0.0, 1.0]];
    let ry = [[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let persp = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, -1.0 / d], [0.0, 0.0, 0.0, 1.0]];
    let t1 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [cx, cy, 0.0, 1.0]];
    mul(mul(mul(t0, ry), persp), t1)
}

fn apply_tilt(t: &Tree, vis: &IDCompositionVisual2, size: (f32, f32), deg: f32) -> Result<()> {
    unsafe {
        if deg.abs() < 0.05 {
            return vis.SetEffect(None);
        }
        let m = tilt_matrix_4x4(size, deg);
        let mat = Matrix4x4 {
            M11: m[0][0],
            M12: m[0][1],
            M13: m[0][2],
            M14: m[0][3],
            M21: m[1][0],
            M22: m[1][1],
            M23: m[1][2],
            M24: m[1][3],
            M31: m[2][0],
            M32: m[2][1],
            M33: m[2][2],
            M34: m[2][3],
            M41: m[3][0],
            M42: m[3][1],
            M43: m[3][2],
            M44: m[3][3],
        };
        let eff = t.dev.CreateMatrixTransform3D()?;
        eff.SetMatrix(&mat)?;
        vis.SetEffect(&eff)
    }
}

fn round(clip: &IDCompositionRectangleClip, q: f32) -> Result<()> {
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
fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<(IDCompositionVisual2, IDCompositionRectangleClip)> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        round(&clip, radius / k.max(0.01))?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok((page, clip))
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curves_go_all_the_way_and_never_back() {
        for c in [EASE, DRIFT] {
            assert!(along(c, 0.0).abs() < 1e-3 && (along(c, 1.0) - 1.0).abs() < 1e-3);
            assert!((1..=50).all(|i| along(c, i as f32 / 50.0) >= along(c, (i - 1) as f32 / 50.0) - 1e-4));
        }
        // What comes is there almost at once, what goes takes its time.
        assert!(along(EASE, 0.3) > 0.8 && along(DRIFT, 0.3) < 0.25);
    }
    #[test]
    fn pictures_keep_their_shape() {
        let (k, r) = fit(rect(10.0, 20.0, 320.0, 200.0), (1920.0, 1080.0));
        assert!((r.w / r.h - 16.0 / 9.0).abs() < 0.01 && (r.cx() - 170.0).abs() <= 1.0 && (r.w - 1920.0 * k).abs() < 1.0);
        // A small one is not made larger.
        assert_eq!(fit(rect(0.0, 0.0, 300.0, 200.0), (100.0, 50.0)).0, 1.0);
    }
    #[test]
    fn tilt_matrix_preserves_center_and_is_identity_at_zero() {
        let id = tilt_matrix_4x4((400.0, 300.0), 0.0);
        for (i, row) in id.iter().enumerate() {
            for (j, &v) in row.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((v - want).abs() < 1e-4, "id[{i}][{j}] = {v}");
            }
        }
        let tilted = tilt_matrix_4x4((400.0, 300.0), 12.0);
        // Center point (200, 150, 0, 1) must stay fixed under center-origin Y rotation.
        let project = |px: f32, py: f32| {
            let x = px * tilted[0][0] + py * tilted[1][0] + tilted[3][0];
            let y = px * tilted[0][1] + py * tilted[1][1] + tilted[3][1];
            let w = px * tilted[0][3] + py * tilted[1][3] + tilted[3][3];
            (x / w, y / w)
        };
        let (cx, cy) = project(200.0, 150.0);
        assert!((cx - 200.0).abs() < 0.5 && (cy - 150.0).abs() < 0.5);
        // Positive tilt (+12° for left strip): left edge appears taller than receding right edge.
        let left_h = project(0.0, 300.0).1 - project(0.0, 0.0).1;
        let right_h = project(400.0, 300.0).1 - project(400.0, 0.0).1;
        assert!(left_h > right_h, "left_h={left_h} should be taller than right_h={right_h}");
    }
}
