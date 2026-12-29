//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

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
/// Per-window glide target for Powerboard (coordinates in physical pixels of the host window).
#[derive(Clone, Copy, Debug)]
pub struct GlideItem {
    pub source: isize,
    pub from: Rect,
    pub to: Rect,
    pub opacity: f32,
}

impl Tree {
    /// The same movement the glass makes, in the words of this other compositor.
    fn curve(&self, c: [f32; 4], from: f32, to: f32, time: Duration) -> Result<IDCompositionAnimation> {
        self.sampled(|u| along(c, u), from, to, time)
    }
    /// Sample an arbitrary easing function `f: [0,1] -> f32` into a 24-segment DWM animation.
    fn sampled(&self, f: impl Fn(f32) -> f32, from: f32, to: f32, time: Duration) -> Result<IDCompositionAnimation> {
        const STEPS: usize = 24;
        let t = time.as_secs_f32().max(0.001);
        let v = |i: usize| from + (to - from) * f(i as f32 / STEPS as f32);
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
    /// Powerboard: glide every window independently from `from` to `to` on the GPU using DWM
    /// animations (macOS cosine curve `(1 - cos(pi*t))/2`, zero CPU per frame).
    /// Existing thumbnails are reused in place so nothing ever flickers.
    pub fn glide(&mut self, items: &[GlideItem], radius: f32, time: Duration, springy: bool) {
        if self.out.is_some() {
            self.clear();
        }
        let mut old = std::mem::take(&mut self.shown);
        let ease = move |u: f32| {
            let base = 0.5 * (1.0 - (std::f32::consts::PI * u).cos());
            if springy {
                (base + (std::f32::consts::PI * u).sin() * u * (1.0 - u) * 0.14).clamp(0.0, 1.035)
            } else {
                base
            }
        };
        for item in items {
            let op = item.opacity.clamp(0.0, 1.0);
            let existing = old.iter().position(|p| p.source == item.source).map(|i| old.remove(i));
            let pic = match existing {
                Some(mut p) => {
                    let prev_q = p.fills;
                    let prev_k = p.k;
                    let prev_op = p.opacity;
                    let (k1, q1) = fit(item.to, p.size);
                    p.at = item.to;
                    p.fills = q1;
                    p.k = k1;
                    p.opacity = op;
                    if let (Some((vis, clip)), Some(t)) = (&p.page, &self.tree) {
                        let _ = round(clip, radius / k1.max(0.05));
                        if time.is_zero() || (prev_q == q1 && (prev_k - k1).abs() < 1e-4 && (prev_op - op).abs() < 1e-3) {
                            let _ = set_static_visual(vis, q1, k1, op);
                        } else {
                            let _ = animate_visual(t, vis, (prev_q, q1), (prev_k, k1), (prev_op, op), time, ease);
                        }
                    } else {
                        p.put();
                    }
                    Some(p)
                }
                None => {
                    let mut p = match self.add(item.source, item.from, radius) {
                        Some(p) => p,
                        None => continue,
                    };
                    let (k0, q0) = fit(item.from, p.size);
                    let (k1, q1) = fit(item.to, p.size);
                    p.at = item.to;
                    p.fills = q1;
                    p.k = k1;
                    p.opacity = op;
                    if let (Some((vis, clip)), Some(t)) = (&p.page, &self.tree) {
                        let _ = round(clip, radius / k1.max(0.05));
                        if time.is_zero() {
                            let _ = set_static_visual(vis, q1, k1, op);
                        } else {
                            let _ = animate_visual(t, vis, (q0, q1), (k0, k1), (op, op), time, ease);
                        }
                    } else {
                        p.put();
                    }
                    Some(p)
                }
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
                        return Some(Pic { source: src, at, fills: q, k, size: (w, h), id, page: Some(page), opacity: 1.0 });
                    }
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
            let p = Pic { source: src, at, fills: q, k, size: (w, h), id: plain, page: None, opacity: 1.0 };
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
                let _ = round(clip, radius / self.k);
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

fn set_static_visual(vis: &IDCompositionVisual2, q: Rect, k: f32, opacity: f32) -> Result<()> {
    unsafe {
        vis.SetOffsetX2(0.0)?;
        vis.SetOffsetY2(0.0)?;
        vis.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: q.x, M32: q.y })?;
        vis.cast::<IDCompositionVisual3>()?.SetOpacity2(opacity)
    }
}

fn animate_visual(t: &Tree, vis: &IDCompositionVisual2, pos: (Rect, Rect), scale: (f32, f32), op: (f32, f32), time: Duration, ease: impl Fn(f32) -> f32 + Copy) -> Result<()> {
    unsafe {
        let s = t.dev.CreateScaleTransform()?;
        s.SetCenterX2(0.0)?;
        s.SetCenterY2(0.0)?;
        s.SetScaleX(&t.sampled(ease, scale.0, scale.1, time)?)?;
        s.SetScaleY(&t.sampled(ease, scale.0, scale.1, time)?)?;
        vis.SetTransform(&s)?;
        vis.SetOffsetX(&t.sampled(ease, pos.0.x, pos.1.x, time)?)?;
        vis.SetOffsetY(&t.sampled(ease, pos.0.y, pos.1.y, time)?)?;
        if (op.0 - op.1).abs() > 1e-3 {
            vis.cast::<IDCompositionVisual3>()?.SetOpacity(&t.sampled(ease, op.0, op.1, time)?)?;
        } else {
            vis.cast::<IDCompositionVisual3>()?.SetOpacity2(op.1)?;
        }
        Ok(())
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
        round(&clip, radius / k)?;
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
}
