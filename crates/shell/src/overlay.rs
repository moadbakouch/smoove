//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::glass::{Shape, POP, POP_OUT};
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, GlassStyle, Layer, Thumbs};
use smooth_core::config::{Edge, Island, StartFrom, StartStyle};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// The island panels of the pill grow from; the apps when there is no pill.
pub fn home_island(st: &State, on: isize) -> Island {
    if st.face(on).order.contains(&Island::Pill) {
        Island::Pill
    } else {
        Island::Apps
    }
}
/// Whether the full Start menu opens above the apps, as it does in Windows.
pub fn start_over_apps(st: &State, on: isize) -> bool {
    !st.here && st.cfg.search.style == StartStyle::Panel && st.cfg.search.from == StartFrom::Apps && st.face(on).order.contains(&Island::Apps)
}
/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What, on: isize) -> Option<Island> {
    let home = home_island(st, on);
    match w {
        What::Home | What::PillApps | What::BarApps | What::Code | What::Shot | What::Update | What::Shutdown => Some(home),
        // Over the apps it floats, so that they stay where they are.
        What::Start | What::StartApps if start_over_apps(st, on) => None,
        What::Start | What::StartApps | What::Clips if st.start_style() == StartStyle::Panel => Some(home),
        What::Notifications => Some(Island::Notifications),
        What::Quick(_) | What::Weather | What::Calendar => Some(Island::Status),
        // They can be opened from a menu too, without an island of their own.
        What::Widget(Island::Spaces) if !st.face(on).order.contains(&Island::Spaces) => None,
        What::Widget(i) if *i != Island::Apps => Some(*i),
        // Every folder on the bar opens out of the island they are on, however many there are.
        What::FolderMenu(id) if st.face(on).order.contains(&Island::Folders) && st.folder(*id).is_some_and(|f| f.parent == 0) => Some(Island::Folders),
        _ => None,
    }
}
pub fn in_the_middle(st: &State, w: &What) -> bool {
    matches!(w, What::Welcome(_) | What::Privacy(_) | What::Tour(_) | What::Switcher | What::Run | What::Emoji | What::Preview | What::Voice)
        || (matches!(w, What::Start | What::StartApps | What::Clips) && st.start_style() == StartStyle::Pill)
}

/// Whether a panel keeps to itself in the middle and leaves the bar where it is. Over a game and whatever else is full
/// screen the bar comes with Start, as the taskbar of Windows does.
pub fn alone(st: &State, w: &What, over: bool) -> bool {
    in_the_middle(st, w) && !(over && w.start())
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Only the button a floating bar folds into.
    Folded,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
    /// Folded by hand, on a screen where that leaves a button.
    pub folded: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.folded => Side::Folded,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        self.shows_for(i, Island::Pill)
    }
    pub fn shows_for(self, i: Island, home: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill | Side::Folded => i == home,
            Side::Panel | Side::Gone => false,
        }
    }
}

pub fn other_name(i: Island, a: Island, b: Island) -> Island {
    if i == a {
        b
    } else if i == b {
        a
    } else {
        i
    }
}

/// What is currently shown inside Smoove's own desktop window (`desk`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desk {
    Settings(Page),
    Folders,
}
impl Desk {
    pub fn what(self) -> What {
        match self {
            Desk::Settings(p) => What::Settings(p),
            Desk::Folders => What::Folders,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    /// What is shown in the desktop window (Settings or App folders), while it is open.
    pub desk: Option<Desk>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    pub banner_monitor: Option<isize>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    /// The pill that is being resized: it keeps up with the pointer.
    pub sized: Option<Island>,
    /// The screen where it goes to the middle if it is let go now.
    pub centred: Option<isize>,
    /// The panel was here before, scrolled that far: it does not come in again.
    pub still: Option<f32>,
    pub cargo: Option<Cargo>,
    /// The screen and the pill where something is to be tried.
    pub ring: Option<(isize, Island)>,
}

/// The overlays of all screens, and the window of the settings while it is open. Whoever goes through
/// them all means the screens; the window is found by its number.
#[derive(Default)]
pub struct Screens {
    pub all: Vec<Overlay>,
    pub desk: Option<Overlay>,
}
/// The number of that window.
pub const DESK: usize = usize::MAX;
impl std::ops::Deref for Screens {
    type Target = Vec<Overlay>;
    fn deref(&self) -> &Vec<Overlay> {
        &self.all
    }
}
impl std::ops::DerefMut for Screens {
    fn deref_mut(&mut self) -> &mut Vec<Overlay> {
        &mut self.all
    }
}
impl std::ops::Index<usize> for Screens {
    type Output = Overlay;
    fn index(&self, n: usize) -> &Overlay {
        match &self.desk {
            Some(d) if n == DESK => d,
            _ => &self.all[n],
        }
    }
}
impl std::ops::IndexMut<usize> for Screens {
    fn index_mut(&mut self, n: usize) -> &mut Overlay {
        match &mut self.desk {
            Some(d) if n == DESK => d,
            _ => &mut self.all[n],
        }
    }
}
impl<'a> IntoIterator for &'a Screens {
    type Item = &'a Overlay;
    type IntoIter = std::slice::Iter<'a, Overlay>;
    fn into_iter(self) -> Self::IntoIter {
        self.all.iter()
    }
}
impl<'a> IntoIterator for &'a mut Screens {
    type Item = &'a mut Overlay;
    type IntoIter = std::slice::IterMut<'a, Overlay>;
    fn into_iter(self) -> Self::IntoIter {
        self.all.iter_mut()
    }
}
impl Screens {
    /// The window too.
    pub fn every(&self) -> impl Iterator<Item = &Overlay> {
        self.all.iter().chain(&self.desk)
    }
    pub fn every_mut(&mut self) -> impl Iterator<Item = &mut Overlay> {
        self.all.iter_mut().chain(&mut self.desk)
    }
    /// By its input window.
    pub fn number(&self, win: isize) -> Option<usize> {
        if self.desk.as_ref().is_some_and(|d| d.input == win) {
            return Some(DESK);
        }
        self.all.iter().position(|s| s.input == win)
    }
    /// By its monitor; the settings are one of their own.
    pub fn number_of(&self, monitor: isize) -> Option<usize> {
        if self.desk.as_ref().is_some_and(|d| d.m.id == monitor) {
            return Some(DESK);
        }
        self.all.iter().position(|s| s.m.id == monitor)
    }
    pub fn take_all(&mut self) -> Vec<Overlay> {
        std::mem::take(&mut self.all)
    }
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Banner(usize),
    Tip,
    Sheet,
    Pop,
    Desktop,
    Bar(Island),
}

pub struct Banner {
    pub id: u64,
    pub surface: Surface,
    carrier: Carrier,
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    edge: Edge,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    pub input_bounds: (i32, i32, i32, i32),
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    bars: ContainerVisual,
    panels: ContainerVisual,
    banners_layer: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    thumbs_retries: u8,
    strip: Option<Strip>,
    strip_at: Option<Instant>,
    strip_tries: u32,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    /// The pill in the hand, which has been put above the others.
    raised: Option<Island>,
    pub banners: Vec<Banner>,
    leaving_banners: Vec<(Banner, Instant)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    /// The line that marks the middle for a dragged island.
    guide: Option<Frame>,
    /// Around the pill where something is to be tried.
    ring: Option<Frame>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// It takes the place of another one like it, so it is there at once.
    still: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    /// Both `show` and `input` windows are hidden (`SW_HIDE`) so fullscreen apps get DirectFlip/MPO with zero overlay.
    vanished: bool,
    hide_at: Option<Instant>,
    /// What of this screen the settings take while they fly over it, in pixels. In their own window: they are elsewhere.
    flying: Option<Rect>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        let o = Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })?;
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    /// What is in the window of the settings, which stays when this goes. `m`: its place on the desktop.
    pub fn desk(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let mut o = Self::inside(gfx, st, m, m.id, m.id)?;
        // All of it takes clicks.
        o.input_bounds = (0, 0, m.w, m.h);
        o.kept_off = true;
        Ok(o)
    }
    fn is_desk(&self) -> bool {
        self.show == self.input
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (bars, panels, banners_layer) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        root.Children()?.InsertAtTop(&banners_layer)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            edge: st.face(m.id).edge,
            show,
            input,
            input_bounds: (0, 0, 1, 1),
            gfx: gfx.clone(),
            _target: target,
            bars,
            panels,
            banners_layer,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            thumbs_retries: 0,
            strip: None,
            strip_at: None,
            strip_tries: 0,
            bar: vec![],
            carriers: vec![],
            raised: None,
            banners: vec![],
            leaving_banners: vec![],
            pop: None,
            sheet: None,
            menu: None,
            tip: None,
            cargo: None,
            target: None,
            guide: None,
            ring: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            alone: false,
            unseen: false,
            still: false,
            kept_off: false,
            vanished: false,
            hide_at: None,
            flying: None,
        };
        Ok(o)
    }
    /// Take the place of the overlay that was on this screen.
    pub fn follow(&mut self, old: &Overlay, st: &State) {
        (self.side, self.alone) = (old.side, old.alone);
        self.still = old.edge == st.face(self.m.id).edge;
    }
    /// Another one has taken its place, or the bar has gone to the other edge. Says how long it is still needed.
    pub fn retire(&mut self, st: &State, motion: Motion) -> Duration {
        self.strip = None;
        self.thumbs.clear();
        if self.edge == st.face(self.m.id).edge {
            return Duration::from_millis(50);
        }
        for (_, c) in &self.carriers {
            let _ = c.vanish(0.0, motion.vanish());
        }
        motion.vanish()
    }
    fn shadow(st: &State) -> f32 {
        if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    /// Pixels of the desktop as units of the interface on this screen.
    pub fn desktop_point(&self, sx: i32, sy: i32) -> (f32, f32) {
        self.point(sx - self.m.x, sy - self.m.y)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.banners.iter_mut().map(|b| &mut b.surface))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            s.redo(&cx, &self.style)?;
        }
        self.target = None;
        if let Some(g) = self.ring.take() {
            self.bars.Children()?.Remove(&g.visual)?;
        }
        if let Some(g) = self.guide.take() {
            self.bars.Children()?.Remove(&g.visual)?;
        }
        Ok(())
    }

    fn bar_edge(edge: Edge) -> smooth_platform::taskbar::BarEdge {
        use smooth_platform::taskbar::BarEdge;
        match edge {
            Edge::Bottom => BarEdge::Bottom,
            Edge::Top => BarEdge::Top,
            Edge::Left => BarEdge::Left,
            Edge::Right => BarEdge::Right,
        }
    }
    fn edge_anchor(edge: Edge) -> (f32, f32) {
        match edge {
            Edge::Bottom => (0.5, 1.0),
            Edge::Top => (0.5, 0.0),
            Edge::Left => (0.0, 0.5),
            Edge::Right => (1.0, 0.5),
        }
    }
    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            self.strip_at = None;
            return;
        }
        let thickness = (layout::strip(st, self.m.id) * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, Self::bar_edge(st.face(self.m.id).edge), thickness);
        self.strip_at = Some(Instant::now());
    }
    /// Reserve the strip again if Explorer has dropped it, or was not ready for it. After some tries it is left alone.
    pub fn check_strip(&mut self, st: &State) {
        if self.strip.is_none() || self.strip_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let thickness = (layout::strip(st, self.m.id) * self.scale).round() as i32;
        let edge = Self::bar_edge(st.face(self.m.id).edge);
        if !smooth_platform::taskbar::work_area(self.m.id).is_some_and(|w| smooth_platform::taskbar::strip_uncovered(w, &self.m, edge, thickness)) {
            self.strip_tries = 0;
        } else if self.strip_tries < 8 {
            self.strip_tries += 1;
            // It may have forgotten the bar altogether, so this is a new one.
            self.strip = None;
            self.reserve(st, true);
        }
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, ((layout::strip(st, self.m.id) + 4.0 - layout::MARGIN) * self.scale).round() as i32);
        match st.face(self.m.id).edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
            Edge::Left => (m.x, m.y, m.x + h, m.y + m.h),
            Edge::Right => (m.x + m.w - h, m.y, m.x + m.w, m.y + m.h),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
        self.strip_at = None;
    }

    /// The pill `a` is `b` from now on, and the other way round. The glass stays, so what is on it changes in place.
    pub fn rename(&mut self, a: Island, b: Island) {
        for i in self.bar.iter_mut().map(|x| &mut x.0).chain(self.carriers.iter_mut().map(|x| &mut x.0)) {
            *i = other_name(*i, a, b);
        }
    }
    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let mixer = st.app_mixer.as_ref().filter(|m| m.monitor == self.m.id && m.until > Instant::now()).map(|m| Panel { what: What::AppVolume, monitor: m.monitor, from: m.from });
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or(mixer).or_else(|| mine(&shown.tip)));
        let home = home_island(st, self.m.id);
        let (mut places, grown) = layout::opened(st, &sh, &mut self.ctx, panel.as_ref().map(|p| (&p.what, p.from)));
        // What it says comes out of the button, wherever that is.
        let button = st.floating(self.m.id) && matches!(self.side, Side::Pill | Side::Folded);
        if button {
            let at = self.button(st, &places);
            if let Some(p) = places.iter_mut().find(|p| p.0 == home) {
                p.1 = match self.side {
                    Side::Folded => at,
                    _ if st.face(self.m.id).edge.vertical() => rect(p.1.x, (at.cy() - p.1.h / 2.0).clamp(layout::MARGIN, (self.ctx.h - layout::MARGIN - p.1.h).max(layout::MARGIN)), p.1.w, p.1.h),
                    _ => rect((at.cx() - p.1.w / 2.0).clamp(layout::MARGIN, (self.ctx.w - layout::MARGIN - p.1.w).max(layout::MARGIN)), p.1.y, p.1.w, p.1.h),
                };
            }
        } else if self.alone && !st.face(self.m.id).free {
            if let Some(p) = places.iter_mut().find(|p| p.0 == home) {
                if st.face(self.m.id).edge.vertical() {
                    p.1.y = ((self.ctx.h - p.1.h) / 2.0).round();
                } else {
                    p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
                }
            }
        }
        // In the hand it is where the pointer is, and its place among the others is only kept for it.
        let glides = st.glide.as_ref().is_some_and(|g| g.0 == self.m.id);
        if let Some((i, pos)) = shown.held.filter(|_| (!st.face(self.m.id).free || glides) && !button) {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                if st.face(self.m.id).edge.vertical() {
                    p.1.y = (pos - p.1.h / 2.0).clamp(layout::MARGIN, (self.ctx.h - layout::MARGIN - p.1.h).max(layout::MARGIN));
                } else {
                    p.1.x = (pos - p.1.w / 2.0).clamp(layout::MARGIN, (self.ctx.w - layout::MARGIN - p.1.w).max(layout::MARGIN));
                }
            }
        }
        let edge = Self::edge_anchor(st.face(self.m.id).edge);
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        if shown.held.is_none() && shown.sized.is_none() {
            self.raised = None;
        }
        let mut turned = None;
        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown == Some(*i)).cloned().unwrap_or(if self.side == Side::Folded && *i == home { What::Folded } else { What::Island(*i) });
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i) || shown.sized == Some(*i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    let closes = !matches!(s.what, What::Island(_) | What::Folded) && matches!(what, What::Island(_) | What::Folded);
                    // Growing swings a little, going back does not.
                    let spring = if held || unseen {
                        None
                    } else if closes || (panel.is_none() && r.w <= s.rect.w && r.h <= s.rect.h) {
                        motion.retreat()
                    } else {
                        motion.panel()
                    };
                    let folds = (s.what == What::Folded) != (what == What::Folded);
                    s.update(&cx, &what, *r, dirty, spring)?;
                    if folds {
                        turned = Some((*i, what != What::Folded));
                    }
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                    }
                    // Panels lie above the other islands, and so does the pill in the hand. Once is enough: taking it out of
                    // the picture and putting it back with every step of the mouse costs a frame now and then.
                    if opens || held && self.raised != Some(*i) {
                        self.raised = held.then_some(*i);
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps && matches!(what, What::Island(Island::Apps)) {
                        s.page.started(&cx, panel.as_ref().is_some_and(|p| p.what.start()))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    let shows = self.side.shows_for(*i, home);
                    if first || !shows {
                        if !(shows && self.still) {
                            c.stow()?;
                        }
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push((s, c));
        }

        if let Some((i, clear)) = turned {
            self.dim(i, clear, motion);
        }

        if shown.centred == Some(self.m.id) {
            if self.guide.is_none() {
                let g = Frame::new(&self.gfx, size, 0.0, st.pal.accent)?;
                self.bars.Children()?.InsertAtBottom(&g.visual)?;
                self.guide = Some(g);
            }
            if let Some(g) = &self.guide {
                g.go(px(layout::guide(st, self.ctx), self.scale), self.scale, None, motion.popover())?;
            }
        } else if let Some(g) = &self.guide {
            g.hide(motion.popover(), Duration::ZERO)?;
        }

        match shown.ring.filter(|r| r.0 == self.m.id).and_then(|(_, i)| places.iter().find(|p| p.0 == i)) {
            Some((_, at)) => {
                if self.ring.is_none() {
                    let g = Frame::new(&self.gfx, size, 3.0 * self.scale, st.pal.accent)?;
                    self.bars.Children()?.InsertAtTop(&g.visual)?;
                    self.ring = Some(g);
                }
                if let Some(g) = &self.ring {
                    let r = px(at.inset(-6.0, -6.0), self.scale);
                    g.go(r, (at.h / 2.0 + 6.0) * st.cfg.look.corners * self.scale, motion.follow(), motion.popover())?;
                }
            }
            None => {
                if let Some(g) = &self.ring {
                    g.hide(motion.popover(), Duration::ZERO)?;
                }
            }
        }

        if first && !std::mem::take(&mut self.still) {
            self.carry(st, motion, None, |i| self.side.shows_for(i, home).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(st, &p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let magnified = |p: &Panel| apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy()));
        let rect_of = |p: &Panel| layout::floating(st, &sh, cx.ctx, &p.what, p.from, magnified(p));
        let sheet = floating(&panel, true);
        let sheet_anchor = if sheet.as_ref().is_some_and(|p| p.what.start() && st.start_style() == StartStyle::Pill) { (0.5, 0.0) } else { (0.5, 0.5) };
        // The pictures of windows come and go with the glass they lie on.
        let (mut came, mut went) = (None, None);
        let slots = [(&mut self.pop, floating(&panel, false), edge), (&mut self.sheet, sheet, sheet_anchor), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, edge)];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    if s.what != p.what {
                        s.glass.set_anchor(anchor.0, anchor.1)?;
                    }
                    let spring = if jump {
                        None
                    } else if p.what.start() && st.start_style() == StartStyle::Pill {
                        if r.w <= s.rect.w && r.h <= s.rect.h {
                            motion.retreat()
                        } else {
                            motion.panel()
                        }
                    } else {
                        motion.follow().filter(|_| s.what == p.what).or(motion.panel())
                    };
                    s.update(&cx, &p.what, r, dirty, spring)?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let mut s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    if let Some(y) = shown.still {
                        s.page.scroll_to(&cx, &p.what, y)?;
                        s.glass.show()?;
                        *slot = Some(s);
                        continue;
                    }
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        w if in_the_middle(st, w) => (r.cx(), r.cy()),
                        _ => match st.face(self.m.id).edge {
                            Edge::Bottom => (p.from.cx(), r.bottom()),
                            Edge::Top => (p.from.cx(), r.y),
                            Edge::Left => (r.x, p.from.cy()),
                            Edge::Right => (r.right(), p.from.cy()),
                        },
                    };
                    let time = motion.popover();
                    let at = (at.0 * self.scale, at.1 * self.scale);
                    if in_the_middle(st, &p.what) && p.what != What::Switcher || p.what.start() {
                        s.glass.spring_in(at, motion.panel(), time)?;
                    } else {
                        let size = if p.what == What::Switcher { 0.97 } else { POP };
                        s.glass.grow_in(at, size, time)?;
                        came = Some((at, size, time));
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    let time = motion.popover().mul_f32(0.8);
                    if !s.page.out.thumbs.is_empty() {
                        went = Some(time);
                    }
                    s.glass.pop_out(time)?;
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        let now = Instant::now();
        let wanted_banners = if shown.banner_monitor == Some(self.m.id) { st.banner_ids(now) } else { vec![] };
        let b_places = layout::banners(st, &sh, cx.ctx, &wanted_banners);
        let banner_away = |r: Rect| match st.cfg.alerts.place {
            smooth_core::config::AlertPlace::TopCenter => Away { x: 0.0, y: -(r.h + 32.0) * self.scale, scale: 0.96 },
            smooth_core::config::AlertPlace::BottomCenter => Away { x: 0.0, y: (r.h + 32.0) * self.scale, scale: 0.96 },
            _ => Away { x: (r.w + 32.0) * self.scale, y: 0.0, scale: 0.96 },
        };
        let mut old_banners = std::mem::take(&mut self.banners);
        for (id, r) in b_places {
            let what = What::Banner(id);
            match old_banners.iter().position(|b| b.id == id) {
                Some(k) => {
                    let mut b = old_banners.remove(k);
                    b.surface.update(&cx, &what, r, dirty, motion.panel())?;
                    self.banners.push(b);
                }
                None => {
                    let anchor = match st.cfg.alerts.place {
                        smooth_core::config::AlertPlace::TopCenter => (0.5, 0.0),
                        smooth_core::config::AlertPlace::BottomCenter => (0.5, 1.0),
                        smooth_core::config::AlertPlace::BottomRight => (1.0, 1.0),
                        _ => (1.0, 0.0),
                    };
                    let surface = Surface::new(&cx, &self.style, size, &what, r, anchor)?;
                    let carrier = Carrier::new(&self.gfx, &surface.glass)?;
                    self.banners_layer.Children()?.InsertAtTop(&carrier.visual)?;
                    surface.glass.show()?;
                    let away = banner_away(r);
                    if motion.reduced {
                        let _ = carrier.enter(away, None, Duration::ZERO, motion.content_in());
                    } else {
                        carrier.stow()?;
                        carrier.enter(away, motion.panel(), Duration::ZERO, motion.content_in())?;
                    }
                    self.banners.push(Banner { id, surface, carrier });
                }
            }
        }
        for b in old_banners {
            let away = banner_away(b.surface.rect);
            let time = motion.popover();
            let _ = b.carrier.leave(away, motion.sink(), Duration::ZERO, time);
            self.leaving_banners.push((b, now + time));
        }
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(came, went);
        }
        // During a drag the mouse belongs to us wherever it is.
        if dirty != views::topic::PLACE {
            self.mask(st);
        }
        Ok(())
    }

    /// Where the button of a folded bar is.
    fn button(&self, st: &State, places: &[(Island, Rect)]) -> Rect {
        let vertical = st.face(self.m.id).edge.vertical();
        let pill = places.iter().find(|p| p.0 == home_island(st, self.m.id)).map_or(if vertical { self.ctx.h / 2.0 } else { self.ctx.w / 2.0 }, |p| if vertical { p.1.cy() } else { p.1.cx() });
        layout::button(st, self.ctx, st.face(self.m.id).folds.get(&self.m.name).copied(), pill)
    }
    /// Is only the button there, or what comes out of it?
    pub fn folded(&self, st: &State) -> bool {
        st.floating(self.m.id) && matches!(self.side, Side::Pill | Side::Folded)
    }

    /// What the settings grow out of: the panel they were opened from, or the pill.
    pub fn source(&self, st: &State) -> Option<Shape> {
        if self.vanished {
            return None;
        }
        let now = Instant::now();
        if let Some(s) = [&self.sheet, &self.pop].into_iter().flatten().next() {
            return Some(s.glass.shape(now));
        }
        self.pill(st).map(|s| s.glass.shape(now))
    }
    fn pill(&self, st: &State) -> Option<&Surface> {
        let home = home_island(st, self.m.id);
        self.bar.iter().find(|b| b.0 == home && self.side.shows_for(home, home)).map(|b| &b.1)
    }
    /// The settings, which have just been painted, set out from `from` on `screen`. Says how long they are on their way.
    pub fn launch(&mut self, st: &State, motion: Motion, screen: &mut Overlay, from: Shape) -> Result<Duration> {
        let at = ((self.m.x - screen.m.x) as f32, (self.m.y - screen.m.y) as f32);
        let Some(s) = &mut self.sheet else { return Ok(Duration::ZERO) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        s.rehost(&screen.panels, (screen.m.w as f32, screen.m.h as f32), at)?;
        // What is on it stays at the edge it comes from.
        let (ax, ay) = Self::edge_anchor(st.face(self.m.id).edge);
        s.glass.set_anchor(ax, ay)?;
        s.emerge(&cx, from, motion.panel())?;
        s.glass.shade(false, s.glass.rest_in(Instant::now()))?;
        let r = px(s.rect, self.scale).offset(at.0, at.1);
        (self.flying, screen.flying) = (Some(r), Some(r));
        screen.mask(st);
        Ok(s.glass.rest_in(Instant::now()))
    }
    /// They have arrived, and are in their own window from now on.
    pub fn settle_down(&mut self, st: &State, motion: Motion) -> Result<()> {
        if self.flying.take().is_none() {
            return Ok(());
        }
        let Some(s) = &mut self.sheet else { return Ok(()) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        s.rehost(&self.panels, (self.m.w as f32, self.m.h as f32), (0.0, 0.0))?;
        s.glass.shade(false, Duration::ZERO)?;
        s.arrive(&cx)
    }
    /// The settings are on their way over this screen, or no longer.
    pub fn clear_sky(&mut self, st: &State) {
        if self.flying.take().is_some() {
            self.mask(st);
        }
    }
    pub fn flying(&self) -> bool {
        self.flying.is_some()
    }
    /// They go back into the pill of `screen`. Says whether they could.
    pub fn leave_for(&mut self, st: &State, motion: Motion, screen: &mut Overlay) -> Result<bool> {
        let Some(to) = screen.pill(st).filter(|_| !screen.vanished && motion.retreat().is_some()).map(|s| s.glass.target()) else { return Ok(false) };
        let Some(mut s) = self.sheet.take() else { return Ok(false) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        if self.flying.take().is_none() {
            let at = ((self.m.x - screen.m.x) as f32, (self.m.y - screen.m.y) as f32);
            s.rehost(&screen.panels, (screen.m.w as f32, screen.m.h as f32), at)?;
            s.arrive(&cx)?;
            let (ax, ay) = Self::edge_anchor(st.face(self.m.id).edge);
            s.glass.set_anchor(ax, ay)?;
        }
        // They may turn back before they have arrived.
        s.glass.shade(true, motion.popover())?;
        s.sink(&cx, to)?;
        screen.leaving.push((s, None));
        Ok(true)
    }

    /// The same for the window of the settings (and app folders): one page as large as the window, its menus, and its bubbles.
    pub fn refresh_desk(&mut self, st: &State, motion: Motion, desk: Desk, shown: &Shown, dirty: u32) -> Result<()> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let (what, all) = (desk.what(), rect(0.0, 0.0, self.ctx.w, self.ctx.h));
        match &mut self.sheet {
            Some(s) => s.update(&cx, &what, all, dirty, motion.panel().filter(|_| self.flying.is_some()))?,
            None => {
                let mut s = Surface::new(&cx, &self.style, size, &what, all, (0.0, 0.0))?;
                s.glass.shade(false, Duration::ZERO)?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                if let Some(y) = shown.still {
                    s.page.scroll_to(&cx, &what, y)?;
                }
                s.glass.show()?;
                self.sheet = Some(s);
            }
        }
        let menu = shown.menu.as_ref().filter(|p| p.monitor == self.m.id);
        match (self.menu.as_mut(), menu) {
            (Some(s), Some(p)) => {
                let (w, h) = views::size(st, &self.gfx.shared, self.ctx, &p.what);
                let x = p.from.x.clamp(8.0, (self.ctx.w - w - 8.0).max(8.0));
                let y = if p.from.y + h + 8.0 <= self.ctx.h { p.from.y } else { (p.from.y - h).clamp(8.0, (self.ctx.h - h - 8.0).max(8.0)) };
                s.update(&cx, &p.what, rect(x, y, w, h), dirty, motion.panel())?;
            }
            (None, Some(p)) => {
                let (w, h) = views::size(st, &self.gfx.shared, self.ctx, &p.what);
                let x = p.from.x.clamp(8.0, (self.ctx.w - w - 8.0).max(8.0));
                let y = if p.from.y + h + 8.0 <= self.ctx.h { p.from.y } else { (p.from.y - h).clamp(8.0, (self.ctx.h - h - 8.0).max(8.0)) };
                let r = rect(x, y, w, h);
                let ax = ((p.from.x - x) / w.max(1.0)).clamp(0.0, 1.0);
                let ay = ((p.from.y - y) / h.max(1.0)).clamp(0.0, 1.0);
                let s = Surface::new(&cx, &self.style, size, &p.what, r, (ax, ay))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                let cx_px = p.from.x.clamp(x, x + w) * self.scale;
                let cy_px = p.from.y.clamp(y, y + h) * self.scale;
                s.glass.spring_in((cx_px, cy_px), motion.panel(), motion.popover())?;
                self.menu = Some(s);
            }
            (Some(_), None) => {
                let s = self.menu.take().unwrap();
                s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                self.leaving.push((s, None));
            }
            (None, None) => {}
        }
        let tip = shown.tip.as_ref().filter(|p| p.monitor == self.m.id);
        match (self.tip.as_mut(), tip) {
            (s, Some(p)) => {
                let (w, h) = views::size(st, &self.gfx.shared, self.ctx, &p.what);
                let y = if p.from.y > h + 12.0 { p.from.y - h - 6.0 } else { p.from.bottom() + 6.0 };
                let r = rect((p.from.cx() - w / 2.0).clamp(8.0, (self.ctx.w - w - 8.0).max(8.0)), y, w, h);
                if let Some(s) = s {
                    s.update(&cx, &p.what, r, dirty, None)?;
                } else {
                    let s = Surface::new(&cx, &self.style, size, &p.what, r, (0.5, 1.0))?;
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    s.glass.pop_in((r.cx() * self.scale, r.bottom() * self.scale), motion.popover())?;
                    self.tip = Some(s);
                }
            }
            (Some(_), None) => {
                let s = self.tip.take().unwrap();
                s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                self.leaving.push((s, None));
            }
            (None, None) => {}
        }
        // What can be clicked in the uppermost part; the rest of that moves the window.
        let tall = 62.0;
        let holes = self.sheet.iter().flat_map(|s| s.page.out.spots.iter()).filter(|s| s.r.y < tall);
        let holes = holes.map(|s| px(s.r, self.scale)).map(|r| windows::Win32::Foundation::RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 });
        win::title_bar((tall * self.scale) as i32, holes.collect());
        Ok(())
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear();
                self.thumbs_retries = 0;
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            self.thumbs_retries = 0;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover(), Duration::ZERO)?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = match st.face(self.m.id).edge {
            Edge::Bottom => rect(r.x, r.y, r.w, self.ctx.h - r.y),
            Edge::Top => rect(r.x, 0.0, r.w, r.bottom()),
            Edge::Left => rect(0.0, r.y, r.right(), r.h),
            Edge::Right => rect(r.x, r.y, self.ctx.w - r.x, r.h),
        };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    /// `came`: how the glass under them comes; `went`: how long it takes to go.
    fn pictures(&mut self, came: Option<((f32, f32), f32, Duration)>, went: Option<Duration>) {
        let list = self.wanted_pictures();
        if list.is_empty() {
            match went {
                Some(t) => self.thumbs.leave(POP_OUT, t),
                None if self.thumbs.leaving() => {}
                None => self.thumbs.clear(),
            }
            self.thumbs_at = None;
            self.thumbs_retries = 0;
            return;
        }
        self.thumbs.show(&list, 9.0 * self.scale);
        if let Some((at, size, time)) = came {
            self.thumbs.enter(at, size, time);
        }
        if self.thumbs.count() < list.len() && self.thumbs_retries < 3 && self.thumbs_at.is_none() {
            self.thumbs_retries += 1;
            self.thumbs_at = Some(Instant::now() + Duration::from_millis(120));
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        // Over the apps nothing takes a click but what can be seen.
        let floating = st.floating(self.m.id);
        if self.side != Side::Here && !self.kept_off && !floating {
            // A 4px edge strip catches fast pointer flicks without intruding into apps.
            let strip = (4.0 * k).round().max(4.0) as i32;
            match st.face(self.m.id).edge {
                Edge::Bottom => v.push((0, self.m.h - strip, self.m.w, self.m.h, 0)),
                Edge::Top => v.push((0, 0, self.m.w, strip, 0)),
                Edge::Left => v.push((0, 0, strip, self.m.h, 0)),
                Edge::Right => v.push((self.m.w - strip, 0, self.m.w, self.m.h, 0)),
            }
        }
        let home = home_island(st, self.m.id);
        let resting: Vec<Rect> = self.bar.iter().filter(|b| !floating && self.side.shows_for(b.0, home) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect).collect();
        for r in resting {
            let r = px(self.to_the_edge(st, r), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        let tip = self.tip.as_ref().filter(|s| s.what == What::AppVolume);
        for s in self
            .bar
            .iter()
            .filter(|b| self.side.shows_for(b.0, home))
            .map(|b| &b.1)
            .chain(self.banners.iter().map(|b| &b.surface))
            .chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten())
            .chain(tip)
        {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(st, &s.what, s.rect.h) * k) as i32));
        }
        if let Some(r) = self.desktop_rect(st) {
            // Square, so that the last pixel of the screen counts too (without spanning across the screen on Left/Top edges).
            let r = px(r, k);
            v.push((r.x as i32, r.y as i32, (r.right().ceil() as i32).min(self.m.w), (r.bottom().ceil() as i32).min(self.m.h), 0));
        }
        // They take no clicks before they have arrived, and neither does what is under them.
        if let Some(r) = self.flying {
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        if v != self.region {
            let bounds = smooth_core::layout::input_bounds(&v, self.m.w, self.m.h);
            if bounds != self.input_bounds {
                win::place(self.input, self.m.x + bounds.0, self.m.y + bounds.1, bounds.2, bounds.3);
                self.input_bounds = bounds;
            }
            win::region(self.input, (bounds.0, bounds.1), &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    fn to_the_edge(&self, st: &State, r: Rect) -> Rect {
        match st.face(self.m.id).edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
            Edge::Left => rect(0.0, r.y, r.cx(), r.h),
            Edge::Right => rect(r.cx(), r.y, self.ctx.w - r.cx(), r.h),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (i, b) in self.banners.iter_mut().enumerate() {
            if std::mem::take(&mut b.surface.swapped) {
                out.push(Slot::Banner(i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        if let Some(s) = &mut self.tip {
            if std::mem::take(&mut s.swapped) && s.what == What::AppVolume {
                out.push(Slot::Tip);
            }
        }
        if let Some(s) = &mut self.cargo {
            s.swapped = false;
        }
        out
    }
    pub fn desktop_rect(&self, st: &State) -> Option<Rect> {
        (st.cfg.bar.show_desktop && !self.kept_off && !st.floating(self.m.id)).then(|| layout::desktop(self.ctx, st.face(self.m.id).edge))
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Banner(i) => self.banners.get(i).map(|b| &b.surface),
            Slot::Tip => self.tip.as_ref().filter(|s| s.what == What::AppVolume),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Desktop => None,
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Banner(i) => self.banners.get_mut(i).map(|b| &mut b.surface),
            Slot::Tip => self.tip.as_mut().filter(|s| s.what == What::AppVolume),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Desktop => None,
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    /// Whatever was scrolled has come to rest.
    pub fn rest(&mut self, st: &State, motion: Motion) {
        self.each(st, motion, |cx, s| s.page.roll(cx, false));
    }
    pub fn slide(&mut self, st: &State, motion: Motion, slide: &Slide, v: f32) {
        self.each(st, motion, |cx, s| s.page.slide(cx, slide, v));
    }
    fn each(&mut self, st: &State, motion: Motion, f: impl Fn(&Cx, &mut Surface) -> Result<()>) {
        let bars: Vec<Slot> = self.bar.iter().map(|b| Slot::Bar(b.0)).collect();
        for slot in [Slot::Menu, Slot::Tip, Slot::Sheet, Slot::Pop].into_iter().chain((0..self.banners.len()).map(Slot::Banner)).chain(bars) {
            let _ = self.with(st, motion, slot, &f);
        }
    }
    /// No ring fills any more.
    pub fn stop_waiting(&mut self) {
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain(&mut self.pop).chain(&mut self.sheet) {
            s.page.stop_waiting();
        }
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Menu];
        slots.extend((0..self.banners.len()).map(Slot::Banner));
        slots.extend([Slot::Tip, Slot::Sheet, Slot::Pop]);
        // An open panel covers its neighbours.
        let home = home_island(st, self.m.id);
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows_for(b.0, home)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        if let Some(hit) = slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || {
                (matches!(f.what, What::Island(_)) && !st.floating(self.m.id)).then(|| self.to_the_edge(st, f.rect)).filter(|e| e.contains(x, y)).map(|_| {
                    if st.face(self.m.id).edge.vertical() {
                        (f.rect.w / 2.0, y - f.rect.y)
                    } else {
                        (x - f.rect.x, f.rect.h / 2.0)
                    }
                })
            };
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        }) {
            return Some(hit);
        }
        self.desktop_rect(st).filter(|r| r.contains(x, y)).map(|_| (Slot::Desktop, None))
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }
    pub fn banner_info(&self, i: usize) -> Option<(u64, f32)> {
        self.banners.get(i).map(|b| (b.id, b.surface.rect.w))
    }
    pub fn drag_banner(&self, id: u64, dx: f32, width: f32) {
        if let Some(b) = self.banners.iter().find(|b| b.id == id) {
            let offset = if dx < 0.0 { dx * 0.16 } else { dx };
            let opacity = 1.0 - (dx.max(0.0) / (width * 0.95)).clamp(0.0, 0.85);
            let _ = b.carrier.drag(offset * self.scale, opacity);
        }
    }
    pub fn snap_banner(&self, id: u64, motion: Motion) {
        if let Some(b) = self.banners.iter().find(|b| b.id == id) {
            let _ = b.carrier.snap_back(motion.panel(), motion.content_in());
        }
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let x = x.filter(|_| !motion.reduced);
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self, st: &State) -> bool {
        let home = home_island(st, self.m.id);
        self.bar.iter().any(|b| self.side.shows_for(b.0, home) && b.1.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let vertical = st.face(self.m.id).edge.vertical();
        let pos = from.unwrap_or(if vertical { self.ctx.h / 2.0 } else { self.ctx.w / 2.0 });
        let dist = (views::bar::pill_h(st, self.m.id) + layout::edge_gap(st, self.m.id) + 28.0).max(76.0);
        let (dx, dy) = match st.face(self.m.id).edge {
            Edge::Bottom => (0.0, dist * self.scale),
            Edge::Top => (0.0, -dist * self.scale),
            Edge::Left => (-dist * self.scale, 0.0),
            Edge::Right => (dist * self.scale, 0.0),
        };
        // The pill alone comes out from below itself.
        let far = |r: Rect| {
            if self.alone {
                0.0
            } else if vertical {
                (r.y - pos).max(pos - r.bottom()).max(0.0)
            } else {
                (r.x - pos).max(pos - r.right()).max(0.0)
            }
        };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let first = list.iter().map(|l| far(l.1.rect)).fold(f32::MAX, f32::min);
        for (i, s, c, on) in list {
            let f = far(s.rect);
            let pull = if self.alone {
                0.0
            } else if vertical {
                ((pos - s.rect.cy()) * 0.24).clamp(-150.0, 150.0) * self.scale
            } else {
                ((pos - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale
            };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps && !vertical {
                    let _ = s.page.emerge(&cx, pos - s.rect.x, after);
                }
                let near = (1.0 - f / 600.0).max(0.0);
                let away = if vertical { Away { x: dx, y: pull, scale: 0.66 - 0.36 * near } } else { Away { x: pull, y: dy, scale: 0.66 - 0.36 * near } };
                c.enter(away, motion.emerge(near), after, motion.content_out())
            } else {
                c.vanish(if vertical { dx } else { dy } * 0.28, motion.vanish())
            };
        }
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        let home = home_island(st, self.m.id);
        if side.shows_for(home, home) {
            let alone = matches!(side, Side::Pill | Side::Folded);
            self.unseen |= !was.shows_for(home, home) && self.alone != alone;
            self.alone = alone;
        }
        // The bar comes out of the button and goes back into it.
        let from = if st.floating(self.m.id) { self.button(st, &layout::islands(st, &self.gfx.shared, &mut self.ctx.clone())).cx().into() } else { from };
        self.carry(st, motion, from, |i| Some(side.shows_for(i, home)).filter(|on| *on != was.shows_for(i, home)));
        if side == Side::Gone {
            // Like Windows' own auto-hide taskbar, keep `self.show` alive with visuals parked off-screen
            // (never SW_HIDE/SW_SHOW thrashing on desktop; `vanish(true)` handles genuine games).
            self.hide_at = None;
            if !self.kept_off {
                win::raise(self.input);
            }
        } else {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        self.vanished = false;
        win::visible(self.show, true);
        win::visible(self.input, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.kept_off, on) != on {
            self.mask(st);
        }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
        }
        let (tx, ty) = match st.face(self.m.id).edge {
            Edge::Bottom => (x * self.scale, self.m.h as f32),
            Edge::Top => (x * self.scale, 0.0),
            Edge::Left => (0.0, x * self.scale),
            Edge::Right => (self.m.w as f32, x * self.scale),
        };
        let _ = self.touch.at(tx, ty, time);
    }
    /// The button is a little see-through until the pointer is on it.
    fn dim(&self, i: Island, clear: bool, motion: Motion) {
        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == i) {
            let _ = c.dim(if clear { 1.0 } else { 0.72 }, motion.popover());
        }
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        if self.surface(Slot::Bar(i)).is_some_and(|s| s.what == What::Folded) {
            return self.dim(i, up, motion);
        }
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        if st.face(self.m.id).edge.vertical() {
            return;
        }
        let dy = if st.face(self.m.id).edge == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let home = home_island(st, self.m.id);
        let pill = self.surface(Slot::Bar(home)).filter(|s| !time.is_zero() && self.side.shows_for(home, home) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st, self.m.id)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, st: &State, i: Island, motion: Motion) {
        let home = home_island(st, self.m.id);
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows_for(i, home)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    pub fn is_vanished(&self) -> bool {
        self.vanished
    }
    /// Hide both show and input windows completely (`SW_HIDE`) so fullscreen apps/games get untouched
    /// DirectFlip/MPO, VRR, and mouse input — matching the native Windows taskbar.
    pub fn vanish(&mut self, gone: bool) {
        if self.vanished == gone {
            return;
        }
        self.vanished = gone;
        self.hide_at = None;
        win::visible(self.show, !gone);
        win::visible(self.input, !gone);
        if !gone && self.side != Side::Gone {
            self.raise();
        }
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.banners.iter_mut().map(|b| &mut b.surface))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
        }
        let banners_layer = &self.banners_layer;
        self.leaving_banners.retain_mut(|(b, until)| {
            soon(b.surface.tick(now));
            if now >= *until {
                let _ = banners_layer.Children().and_then(|k| k.Remove(&b.carrier.visual));
                false
            } else {
                soon(Some(*until));
                true
            }
        });
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            if !list.is_empty() {
                self.thumbs.show(&list, 9.0 * self.scale);
                if self.thumbs.count() < list.len() && self.thumbs_retries < 3 {
                    self.thumbs_retries += 1;
                    self.thumbs_at = Some(now + Duration::from_millis(120));
                }
            }
        }
        soon(self.thumbs_at);
        soon(self.thumbs.tick(now));
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            // Never hide the show window if the bar became visible again while the bloom/hide timer was pending.
            if self.side == Side::Gone {
                win::visible(self.show, false);
            }
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if self.vanished {
            return;
        }
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        if self.is_desk() {
            return;
        }
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        let folded = Scene { folded: true, ..away };
        assert_eq!(Side::of(folded), Side::Folded);
        assert_eq!(Side::of(Scene { middle: true, ..folded }), Side::Folded, "it stays beside what is in the middle");
        assert_eq!(Side::of(Scene { news: true, ..folded }), Side::Pill, "news comes out of it");
        assert_eq!(Side::of(Scene { used: true, news: true, ..folded }), Side::Here);
        assert!(Side::Folded.shows(Island::Pill) && !Side::Folded.shows(Island::Apps));
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
    #[test]
    fn widgets_grow_from_their_islands_and_start_follows_style() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        assert_eq!(grows_from(&st, &What::Widget(Island::Network), 0), Some(Island::Network));
        assert_eq!(grows_from(&st, &What::Widget(Island::Cpu), 0), Some(Island::Cpu));
        assert_eq!(grows_from(&st, &What::Weather, 0), Some(Island::Status));
        assert_eq!(grows_from(&st, &What::Notifications, 0), Some(Island::Notifications));
        assert_eq!(grows_from(&st, &What::Widget(Island::Apps), 0), None);
        let games = smooth_core::folders::add_folder(&mut st.folders, "Games");
        assert_eq!(grows_from(&st, &What::FolderMenu(games), 0), Some(Island::Folders));
        let work = smooth_core::folders::add_folder(&mut st.folders, "Work");
        assert!([games, work].iter().all(|f| grows_from(&st, &What::FolderMenu(*f), 0) == Some(Island::Folders)), "one among several, too");
        // One in another, or on a bar without folders, has no pill to come out of.
        smooth_core::folders::set_parent(&mut st.folders, work, games);
        assert_eq!(grows_from(&st, &What::FolderMenu(work), 0), None);
        st.cfg.bar.face.order.retain(|i| *i != Island::Folders);
        assert_eq!(grows_from(&st, &What::FolderMenu(games), 0), None);
        st.cfg.search.style = StartStyle::Pill;
        assert_eq!(grows_from(&st, &What::Start, 0), None);
        assert!(in_the_middle(&st, &What::Start));
        assert_eq!(grows_from(&st, &What::Clips, 0), None);
        assert!(in_the_middle(&st, &What::Clips));
        // Over a game the bar comes with Start, and with nothing else.
        assert!(alone(&st, &What::Start, false) && !alone(&st, &What::Start, true) && alone(&st, &What::Clips, true) && alone(&st, &What::Switcher, true));
        st.cfg.search.style = StartStyle::Panel;
        // Over the apps it floats, and the bar stays whole.
        assert_eq!(grows_from(&st, &What::Start, 0), None);
        assert!(!in_the_middle(&st, &What::Start));
        st.cfg.search.from = StartFrom::Pill;
        assert_eq!(grows_from(&st, &What::Start, 0), Some(Island::Pill));
        assert!(!in_the_middle(&st, &What::Start));
        assert_eq!(grows_from(&st, &What::Clips, 0), Some(Island::Pill));
        assert!(!in_the_middle(&st, &What::Clips));
        st.cfg.bar.face.order.retain(|i| *i != Island::Pill);
        assert_eq!(grows_from(&st, &What::Home, 0), Some(Island::Apps));
        assert_eq!(grows_from(&st, &What::Start, 0), Some(Island::Apps));
    }
}
