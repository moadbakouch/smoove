//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Field, Quick, Slide, State, What};
use crate::ui::{door, doorway, draw_sprite, house, Ctx, Drawn, Moving, Out, Spot, Sprite, Ui};
use crate::views;
use smooth_compose::glass::{cross, fade, go, scale, zoom};
use smooth_compose::parts::{glide, soft_edges, Caret, Frame, Lens, Marquee, Piece, Pieces, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::Color;
use smooth_core::config::{Control, Edge, MagnifyStyle};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Matrix4x4, Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

/// The moving pieces of the controls, below and above what is painted. They outlive a repaint, and
/// even the page getting longer, so a switch glides whatever else its click has changed.
struct Moves {
    low: ContainerVisual,
    high: ContainerVisual,
    list: HashMap<String, (Pieces, bool)>,
    /// The tiles of the quick settings while they are arranged, each in a layer of its own, and above all else what holds them.
    deck: ContainerVisual,
    cards: HashMap<Control, Card>,
}
struct Card {
    layer: Layer,
    size: Rect,
    held: bool,
}
/// As the compositor wants them: in pixels, with the corners that were chosen.
fn pieces(cx: &Cx, list: &[Piece]) -> Vec<Piece> {
    let k = cx.scale;
    let one = |(p, q, c): &Piece| {
        let full = p.w.min(p.h) / 2.0;
        let q = if q + 0.5 >= full { full } else { q * cx.st.cfg.look.corners };
        (rect(p.x * k, p.y * k, p.w * k, p.h * k), q * k, *c)
    };
    list.iter().map(one).collect()
}
impl Moves {
    /// A slider is at `v`. Nothing is painted, so it is there with the next picture on the screen.
    fn slide(&mut self, cx: &Cx, list: &[Moving], s: &Slide, v: f32) -> Result<()> {
        for m in list.iter().filter(|m| m.rail.as_ref().is_some_and(|r| r.0 == *s)) {
            if let Some((p, _)) = self.list.get_mut(&m.key) {
                p.go(px(m.r, cx.scale), &pieces(cx, &m.at(v)), None, Duration::ZERO)?;
            }
        }
        Ok(())
    }
    fn new(cx: &Cx) -> Result<Moves> {
        let c = &cx.gfx.compositor;
        Ok(Moves { low: c.CreateContainerVisual()?, high: c.CreateContainerVisual()?, list: HashMap::new(), deck: c.CreateContainerVisual()?, cards: HashMap::new() })
    }
    /// `soft`: the scrolled view they are in: what moves it, its height and that of all of it.
    fn update(&mut self, cx: &Cx, list: &[Moving], soft: Option<(&Visual, f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let mut old = std::mem::take(&mut self.list);
        for m in list {
            let r = px(m.r, k);
            let pieces = pieces(cx, &m.list);
            let was = match old.remove(&m.key) {
                Some((mut p, under)) => match p.go(r, &pieces, if m.level { cx.motion.level(cx.st.sliding.is_some()) } else { cx.motion.follow() }, cx.motion.content_in())? {
                    true => Some(p),
                    false => {
                        self.host(under).Children()?.Remove(&p.visual)?;
                        None
                    }
                },
                None => None,
            };
            let p = match was {
                Some(p) => p,
                None => {
                    let p = Pieces::new(cx.gfx, r, &pieces)?;
                    self.host(m.under).Children()?.InsertAtTop(&p.visual)?;
                    p
                }
            };
            if let Some((scroller, view, total)) = soft.filter(|s| s.2 >= s.1 + k) {
                p.soften(scroller, view, total, SOFT * k)?;
            } else {
                p.unsoften()?;
            }
            self.list.insert(m.key.clone(), (p, m.under));
        }
        for (p, under) in old.into_values() {
            self.host(under).Children()?.Remove(&p.visual)?;
        }
        Ok(())
    }
    /// Every tile glides to its place, and the one on the pointer is where the pointer is. Its place is all that changes while it
    /// is carried, so nothing is painted for that. `again`: what is on them may have changed.
    fn deal(&mut self, cx: &Cx, w: &What, area: Rect, total: f32, again: bool) -> Result<()> {
        let list = match w {
            What::Quick(Quick::Main) => views::quick::cards(cx.st, cx.ctx, area.w, total),
            _ => vec![],
        };
        let (k, room) = (cx.scale, views::quick::CARD_ROOM);
        let kids = self.deck.Children()?;
        self.cards.retain(|c, card| {
            let stays = list.iter().any(|x| x.0 == *c);
            if !stays {
                let _ = kids.Remove(&card.layer.visual);
            }
            stays
        });
        let carrying = list.iter().any(|x| x.3);
        for (ctrl, span, r, held) in list {
            let size = rect(0.0, 0.0, r.w, r.h);
            let fresh = !self.cards.contains_key(&ctrl);
            if fresh {
                let layer = cx.gfx.layer()?;
                kids.InsertAtTop(&layer.visual)?;
                self.cards.insert(ctrl, Card { layer, size: Rect::default(), held });
            }
            let card = self.cards.get_mut(&ctrl).unwrap();
            if held && !card.held {
                kids.Remove(&card.layer.visual)?;
                kids.InsertAtTop(&card.layer.visual)?;
            }
            if card.size != size || card.held != held || card.layer.stale() || again && !carrying {
                card.layer.paint(r.w + 2.0 * room, r.h + 2.0 * room, k, |p| views::quick::card(&mut Ui::new(p, cx.st, cx.ctx), ctrl, span, size.offset(room, room), held))?;
                (card.size, card.held) = (size, held);
            }
            glide(&card.layer.visual, ((r.x - room) * k).round(), ((r.y - room) * k).round(), if held || fresh { None } else { cx.motion.follow() })?;
        }
        Ok(())
    }
    fn host(&self, under: bool) -> &ContainerVisual {
        if under {
            &self.low
        } else {
            &self.high
        }
    }
}

/// How much of a scrolled view is soft at its ends.
const SOFT: f32 = 26.0;

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    moves: Moves,
    strips: BTreeMap<i32, Layer>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    area: Rect,
    total: f32,
    scroll: f32,
    /// Painted in colours that are no longer right.
    stale: bool,
    out: Out,
}

impl Body {
    /// `moves`: those of the list whose place this one takes.
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32, moves: Option<Moves>) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let moves = moves.map_or_else(|| Moves::new(cx), Ok)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.st.pal.glow)?;
        for v in [&moves.low.cast::<Visual>()?, &moves.high.cast()?, &moves.deck.cast()?, &hover.visual.cast()?] {
            if let Ok(p) = v.Parent() {
                p.Children()?.Remove(v)?;
            }
            scroller.Children()?.InsertAtTop(v)?;
        }
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Body { clip, scroller, moves, strips: BTreeMap::new(), hover, ring: None, focus: None, caret: None, thumb, area, total, scroll: 0.0, stale: false, out: Out::default() })
    }
    /// The moving pieces go over to the list that follows.
    fn part(mut self, cx: &Cx) -> Result<(Body, Moves)> {
        let m = std::mem::replace(&mut self.moves, Moves::new(cx)?);
        Ok((self, m))
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let total_px = (self.total * k).ceil().max(1.0);
        // One layer for all but very long pages, and whole pixels for those, so that no seam shows.
        let tile_px = if total_px <= 2400.0 { total_px } else { (TILE * k).round().max(64.0) };
        let last = ((total_px / tile_px).ceil() as i32 - 1).max(0);
        let scroll_px = self.scroll * k;
        let view_px = self.area.h * k;
        let from = (((scroll_px - tile_px * 0.5) / tile_px).floor() as i32).clamp(0, last);
        let to = (((scroll_px + view_px + tile_px * 0.5) / tile_px).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        let pw = (self.area.w * k).ceil().max(1.0) as i32;
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let top_px = (i as f32 * tile_px).round();
            let bot_px = ((i + 1) as f32 * tile_px).round().min(total_px);
            let h_px = (bot_px - top_px).round().max(1.0) as i32;
            let y_dip = top_px / k;
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint_px(pw, h_px, k, |p| {
                p.inner(rect(0.0, -y_dip, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    views::body(&mut ui, w);
                    *out = ui.out;
                })
            })?;
            if fresh {
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top_px, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top_px, view_px, total_px, SOFT * k)?;
                }
                kids.InsertAbove(&l.visual, &self.moves.low)?;
            }
        }
        self.moves.update(cx, &self.out.moving, Some((&self.scroller.cast()?, view_px, total_px)))?;
        self.moves.deal(cx, w, self.area, self.total, again)?;
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.st.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * cx.st.cfg.look.corners * k, cx.motion.pointer(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    /// Less than a pixel is a rounding error and nothing to scroll.
    fn limit(&self) -> f32 {
        Some(self.total - self.area.h).filter(|l| *l >= 1.0).unwrap_or(0.0)
    }
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        self.thumb.SetSize(Vector2 { X: (3.0 * k).round(), Y: h * k })?;
        glide(&self.thumb, ((self.area.w - 4.0) * k).round(), y * k, spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        // Show for a moment where we are.
        self.mark(cx.scale, spring)?;
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
    door: Option<Door>,
}

/// The door of the house. It hangs on its left side and swings inwards.
struct Door {
    depth: ContainerVisual,
    leaf: Layer,
}
impl Door {
    fn new(cx: &Cx, house: &Layer) -> Result<Door> {
        let (depth, leaf) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
        leaf.visual.SetRotationAxis(Vector3 { X: 0.0, Y: 1.0, Z: 0.0 })?;
        depth.Children()?.InsertAtTop(&leaf.visual)?;
        house.visual.Children()?.InsertAtTop(&depth)?;
        Ok(Door { depth, leaf })
    }
    /// `size`: of the house, in units; `r`: the same in pixels.
    fn paint(&self, cx: &Cx, size: Rect, r: Rect, scale: f32) -> Result<()> {
        let d = doorway(rect(0.0, 0.0, size.w, size.h));
        self.leaf.paint(d.w, d.h, scale, |p| {
            let a = p.area();
            door(p, &cx.st.pal, a)
        })?;
        self.leaf.stretch()?;
        let (kx, ky) = (r.w / size.w, r.h / size.h);
        let (w, h) = (d.w * kx, d.h * ky);
        self.leaf.visual.SetSize(Vector2 { X: w, Y: h })?;
        self.leaf.visual.SetOffset(Vector3 { X: d.x * kx, Y: d.y * ky, Z: 0.0 })?;
        // What is further away gets smaller, towards the middle of the door.
        let far = -1.0 / (w * 2.0);
        let (x, y) = (d.cx() * kx, d.cy() * ky);
        self.depth.SetTransformMatrix(Matrix4x4 { M31: x * far, M32: y * far, M34: far, ..Matrix4x4::translation(0.0, 0.0, 0.0) })
    }
    fn swing(&self, cx: &Cx, degrees: f32) -> Result<()> {
        go(&self.leaf.visual, h!("RotationAngleInDegrees"), None, degrees, cx.motion.panel(), Duration::ZERO)
    }
}
/// What the door has noticed.
#[derive(Clone, Copy, Default)]
struct Visit {
    near: bool,
    pressed: bool,
    started: bool,
}
impl Visit {
    fn degrees(self) -> f32 {
        match self {
            Visit { pressed: true, .. } | Visit { started: true, .. } => 80.0,
            Visit { near: true, .. } => 45.0,
            _ => 0.0,
        }
    }
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    /// It is not cut off by the glass.
    free: Cell<bool>,
    chrome: Layer,
    size: Rect,
    moves: Moves,
    body: Option<Body>,
    /// What the pointer is on.
    over: Option<Place>,
    /// The list is on its way, so nothing in it is lit: the light would be where a row is going, and not where it is.
    rolling: bool,
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    /// Fills while something that is dragged rests on a place.
    wait: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// Where the next list comes from: 1 from below, -1 from above, 0 from nowhere.
    toward: f32,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    visit: Visit,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    /// Where its middle is, on this page.
    pub held_at: Cell<Option<(f32, f32)>>,
    /// The picture that was last put above the others.
    raised: std::cell::RefCell<String>,
    pub out: Out,
}

impl Page {
    fn new(cx: &Cx, glass: &Glass, what: &What) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        let moves = Moves::new(cx)?;
        for v in [&moves.low.cast::<Visual>()?, &chrome.visual.cast()?, &moves.high.cast()?] {
            root.Children()?.InsertAtTop(v)?;
        }
        glass.content.Children()?.InsertAtTop(&root)?;
        // Icons on the bar grow past it. Those in a panel are a part of it: otherwise they would hang in the air while it opens.
        let out = matches!(what, What::Island(_));
        if out { &glass.above } else { &glass.content }.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            free: Cell::new(out),
            chrome,
            size: Rect::default(),
            moves,
            body: None,
            over: None,
            rolling: false,
            hover: None,
            ring: None,
            focus: None,
            wait: None,
            caret: None,
            wave: None,
            marquee: None,
            sprites: HashMap::new(),
            toward: 0.0,
            gone: vec![],
            visit: Visit::default(),
            held: None,
            held_at: Cell::new(None),
            raised: Default::default(),
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        // Highlights that have to be made again.
        let mut lost = false;
        if (p.w, p.h) != (self.size.w, self.size.h) {
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
            lost = true;
        }
        let mut out = Out::default();
        // The heading of another page comes up as the old one goes, like the page itself.
        let time = cx.motion.content_in();
        if swap && !lost && self.toward != 0.0 && !time.is_zero() {
            let next = cx.gfx.layer()?;
            self.root.Children()?.InsertAbove(&next.visual, &self.chrome.visual)?;
            cross(&next.visual, true, time)?;
            let was = std::mem::replace(&mut self.chrome, next);
            cross(&was.visual, false, time)?;
            self.gone.push((self.root.clone(), was.visual.cast()?, Instant::now() + time));
        }
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.moves.update(cx, &self.out.moving, None)?;
        self.parts(cx)?;
        self.sprites(cx)?;
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.stale || b.area != area || b.total != total) {
                    let was = self.body.take();
                    // Rows came or went: the new list comes up as the old one goes, in the same place.
                    let longer = was.as_ref().is_some_and(|b| !b.stale && b.area == area) && views::settles(w);
                    let (was, moves) = match was {
                        Some(b) if !swap => {
                            let (b, m) = b.part(cx)?;
                            (Some(b), Some(m))
                        }
                        b => (b, None),
                    };
                    let mut b = Body::new(cx, &self.root, area, total, moves)?;
                    lost = true;
                    if swap {
                        b.scroll = 0.0;
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        if let Some(s) = cx.motion.panel().filter(|_| self.toward != 0.0) {
                            let y = (area.y * k).round();
                            go(&b.clip, h!("Offset.Y"), Some(y + (self.toward * 22.0 * k).round()), y, Some(s), Duration::ZERO)?;
                        }
                        if let Some(old) = was {
                            self.retire(cx, old)?;
                        }
                    } else if let Some(old) = was {
                        b.scroll = old.scroll.clamp(0.0, b.limit());
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                        if longer {
                            let time = cx.motion.content_in();
                            cross(&b.clip, true, time)?;
                            cross(&old.clip, false, time)?;
                            self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + time));
                        } else {
                            self.drop_part(&old.clip);
                        }
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                let b = self.body.as_mut().unwrap();
                if let Some(y) = self.out.scroll_to {
                    let to = y.clamp(0.0, b.limit());
                    b.scroll = to;
                    b.paint(cx, w, true)?;
                    glide(&b.scroller, 0.0, -(to * k).round(), None)?;
                    b.mark(k, None)?;
                } else {
                    b.paint(cx, w, true)?;
                }
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        } else if lost {
            self.light(cx, self.over.filter(|p| self.spot(*p).is_some()), Duration::ZERO)?;
        }
        Ok(())
    }
    /// Other colours: everything that has one is made again, without moving anything.
    fn renew(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
            self.drop_part(&f.visual);
        }
        if let Some(c) = self.caret.take() {
            self.drop_part(&c.visual);
        }
        if let Some(m) = self.marquee.take() {
            self.drop_part(&m.2.visual);
        }
        for (_, l) in self.sprites.drain() {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, _)), _) => holder.cast()?,
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            self.above.Children()?.Remove(&v)?;
        }
        if let Some(b) = &mut self.body {
            b.stale = true;
        }
        self.paint(cx, glass, w, at, swap)?;
        self.light(cx, self.over.filter(|p| self.spot(*p).is_some()), Duration::ZERO)
    }

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * cx.st.cfg.look.corners * k, cx.motion.pointer(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None, door: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        // It lies above what was carried before, so that has to be raised again.
                        self.raised.borrow_mut().clear();
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            match s.draw {
                                Drawn::Mark => house(p, &cx.st.pal, a),
                                _ => draw_sprite(p, &cx.st.pal, &s.draw, a),
                            }
                        })?;
                        if s.draw == Drawn::Mark {
                            if live.door.is_none() {
                                let d = Door::new(cx, l)?;
                                d.swing(cx, self.visit.degrees())?;
                                live.door = Some(d);
                            }
                            live.door.as_ref().unwrap().paint(cx, s.r, r, k * more)?;
                        }
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh {
                        // It stands on the edge of the screen.
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: self.ground(cx, r.h), Z: 0.0 })?;
                    }
                    if fresh && s.magnify {
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: self.ground(cx, r.h), Z: 0.0 })?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            let focused = cx.st.cfg.bar.magnify_style == MagnifyStyle::Focused;
                            let reach = if focused { 64.0 } else { 92.0 };
                            cx.lens.attach(&holder.cast()?, reach * k, GROWTH, focused)?;
                        }
                    }
                    // One that is held and new here has come over from another page: it is where the pointer is.
                    let held = self.held.as_deref() == Some(&s.key);
                    match self.held_at.get().filter(|_| held && fresh) {
                        Some((x, y)) => glide(holder, (x * k - r.w / 2.0).round(), (y * k - r.h / 2.0).round(), None)?,
                        None if held => {}
                        None => glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?,
                    }
                    if fresh && !first && !held {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (key, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                // It has gone over to another page, and is there already.
                (Some((holder, _)), _) if self.held.as_ref() == Some(&key) => {
                    kids.Remove(holder)?;
                    continue;
                }
                // It has landed, and the same picture is under it.
                (Some((holder, _)), _) if key.starts_with(crate::state::FALL) => {
                    kids.Remove(holder)?;
                    continue;
                }
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.4, out)?;
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// The same in both directions, and above the others.
    pub fn carry_to(&self, key: &str, (x, y): (f32, f32), k: f32) -> Result<()> {
        self.held_at.set(Some((x, y)));
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            self.raise(key, &l.0)?;
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), ((y - s.r.h / 2.0) * k).round(), None)?;
        }
        Ok(())
    }
    /// What is carried glides above the others. Once for each, not with every step of the mouse.
    fn raise(&self, key: &str, l: &ContainerVisual) -> Result<()> {
        if *self.raised.borrow() != key {
            if let Ok(p) = l.Parent() {
                p.Children()?.Remove(l)?;
                p.Children()?.InsertAtTop(l)?;
            }
            *self.raised.borrow_mut() = key.to_string();
        }
        Ok(())
    }
    /// Put a held sprite under the pointer (horizontal bar).
    pub fn carry(&self, key: &str, x: f32, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            self.raise(key, &l.0)?;
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }
    /// Put a held sprite under the pointer along Y (vertical bar).
    pub fn carry_y(&self, key: &str, y: f32, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            self.raise(key, &l.0)?;
            glide(&l.0, (s.r.x * k).round(), ((y - s.r.h / 2.0) * k).round(), None)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if cx.st.face(cx.ctx.monitor).edge == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&mut self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        if self.is_mark(key) && matches!(p, Poke::Down | Poke::Up) {
            self.visit(cx, Visit { pressed: p == Poke::Down, ..self.visit })?;
        }
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if cx.st.face(cx.ctx.monitor).edge == Edge::Bottom { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if cx.st.face(cx.ctx.monitor).edge == Edge::Bottom { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The door stays open for as long as Start is.
    pub fn started(&mut self, cx: &Cx, on: bool) -> Result<()> {
        self.visit(cx, Visit { started: on, ..self.visit })
    }
    fn is_mark(&self, key: &str) -> bool {
        self.sprites.get(key).is_some_and(|l| l.door.is_some())
    }
    fn visit(&mut self, cx: &Cx, now: Visit) -> Result<()> {
        let was = std::mem::replace(&mut self.visit, now);
        if was.degrees() == now.degrees() {
            return Ok(());
        }
        self.sprites.values().filter_map(|l| l.door.as_ref()).try_for_each(|d| d.swing(cx, now.degrees()))
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// From the surface to the scrolled body.
    pub fn body_point(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let b = self.body.as_ref()?;
        Some((x - b.area.x, y - b.area.y + b.scroll))
    }
    /// All spots inside the scrolled body, in body coordinates.
    pub fn body_spots(&self) -> &[Spot] {
        self.body.as_ref().map_or(&[], |b| &b.out.spots)
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            return crate::ui::pick(&b.out.spots, bx, by).map(Place::Body);
        }
        crate::ui::pick(&self.out.spots, x, y).map(Place::Chrome)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
    }
    /// The window onto the scrolled part.
    pub fn view(&self) -> Option<Rect> {
        self.body.as_ref().map(|b| b.area)
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        self.over = p;
        self.light(cx, p, cx.motion.light())
    }
    /// Light up a place, or nothing. The highlight glides from place to place, also over the gaps between them.
    fn light(&mut self, cx: &Cx, p: Option<Place>, time: Duration) -> Result<()> {
        let near = p.and_then(|p| self.spot(p)).and_then(|s| s.pic.as_ref()).is_some_and(|key| self.is_mark(key));
        self.visit(cx, Visit { near, ..self.visit })?;
        let k = cx.scale;
        let glow = p.filter(|p| !self.rolling || matches!(p, Place::Chrome(_))).and_then(|p| self.spot(p).and_then(|s| Some((p, s.r, s.glow?))));
        let spring = cx.motion.pointer();
        // Between two places the pointer is on nothing for a moment.
        let (wait, out) = (if glow.is_none() { time } else { Duration::ZERO }, time * 2);
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.st.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.moves.high)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                f.go(px(r, k), q * k, spring, time)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    b.hover.go(px(r, k), q * k, spring, time)?;
                    done[1] = true;
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            f.hide(out, wait)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            b.hover.hide(out, wait)?;
        }
        Ok(())
    }

    /// The ring that fills around a place while something dragged rests on it.
    pub fn wait(&mut self, cx: &Cx, p: Place, time: Duration) -> Result<()> {
        self.stop_waiting();
        let Some((r, q)) = self.place(p).zip(self.spot(p)).map(|(r, s)| (r, s.glow.unwrap_or(11.0))) else { return Ok(()) };
        let k = cx.scale;
        let f = Frame::new(cx.gfx, (self.size.w, self.size.h), (2.0 * k).round(), cx.st.pal.accent)?;
        self.above.Children()?.InsertAtTop(&f.visual)?;
        f.go(px(r, k), q * k, None, Duration::ZERO)?;
        f.fill(time)?;
        self.wait = Some(f);
        Ok(())
    }
    pub fn stop_waiting(&mut self) {
        if let Some(f) = self.wait.take() {
            let _ = self.above.Children().and_then(|c| c.Remove(&f.visual));
        }
    }
    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        let to = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0))));
        if let Some(f) = self.focus.as_ref().filter(|_| !matches!(to, Some((Place::Chrome(_), ..)))) {
            f.hide(Duration::ZERO, Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()).filter(|_| !matches!(to, Some((Place::Body(_), ..)))) {
            f.hide(Duration::ZERO, Duration::ZERO)?;
        }
        let Some((p, r, q)) = to else { return Ok(()) };
        let spring = cx.motion.pointer();
        let k = cx.scale;
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.st.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, spring, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, spring, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.caret.or(b.out.ring.map(|r| r.0))?, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    pub fn scrolled(&self) -> f32 {
        self.body.as_ref().map_or(0.0, |b| b.scroll)
    }
    /// Be scrolled that far, without going there.
    pub fn scroll_to(&mut self, cx: &Cx, w: &What, y: f32) -> Result<()> {
        self.body.as_mut().map_or(Ok(()), |b| b.go(cx, w, y, None))
    }
    /// Returns whether it moved. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        let Some(b) = self.body.as_mut().filter(|b| b.limit() > 0.0) else { return Ok(false) };
        let was = b.scroll;
        b.go(cx, w, was + by, spring)?;
        Ok(b.scroll != was)
    }
    /// The list starts to roll, or has come to rest.
    pub fn roll(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if self.rolling == on {
            return Ok(());
        }
        self.rolling = on;
        self.light(cx, self.over.filter(|p| self.spot(*p).is_some()), if on { Duration::ZERO } else { cx.motion.light() })
    }
    /// Only the tile on the pointer has moved.
    pub fn carry_card(&mut self, cx: &Cx, w: &What) -> Result<()> {
        self.body.as_mut().map_or(Ok(()), |b| b.moves.deal(cx, w, b.area, b.total, false))
    }

    /// A slider that is held is at `v`.
    pub fn slide(&mut self, cx: &Cx, s: &Slide, v: f32) -> Result<()> {
        self.moves.slide(cx, &self.out.moving, s, v)?;
        self.body.as_mut().map_or(Ok(()), |b| b.moves.slide(cx, &b.out.moving, s, v))
    }

    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = if self.free.get() { &glass.above } else { &glass.content }.Children().and_then(|c| c.Remove(&self.above));
    }
    /// Whether its icons may leave the glass.
    fn free(&self, glass: &Glass, on: bool) -> Result<()> {
        if self.free.replace(on) == on {
            return Ok(());
        }
        let (from, to) = if on { (&glass.content, &glass.above) } else { (&glass.above, &glass.content) };
        from.Children()?.Remove(&self.above)?;
        to.Children()?.InsertAtTop(&self.above)
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// The colours have changed since it was painted.
    stale: bool,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
    /// The corner of its own window within the one that shows it for now, in pixels.
    pub origin: (f32, f32),
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.st.pal)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(cx, &glass, what)?, glass, old: vec![], stale: false, rect: r, origin: (0.0, 0.0) };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale).offset(self.origin.0, self.origin.1), radius: views::radius(cx.st, &self.what, r.h) * cx.scale }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        self.page.toward = views::toward(&self.what, what);
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        let panel = !matches!(self.what, What::Island(_));
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        let stale = std::mem::take(&mut self.stale);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            if stale {
                self.page.renew(cx, &self.glass, what, r, true)?;
            } else {
                self.page.paint(cx, &self.glass, what, r, true)?;
            }
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass, what)?;
            // The selection frame crosses over from the old page.
            if let Some(at) = ring {
                let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.st.pal.accent)?;
                f.go(at, 12.0 * cx.st.cfg.look.corners * cx.scale, None, Duration::ZERO)?;
                next.root.Children()?.InsertAtTop(&f.visual)?;
                next.size = px(r, cx.scale);
                self.glass.pin(&next.root, next.size.w, next.size.h)?;
                self.glass.pin(&next.above, next.size.w, next.size.h)?;
                next.ring = Some(f);
            }
            next.paint(cx, &self.glass, what, r, false)?;
            let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
            if !into.is_zero() {
                let (ax, ay) = self.glass.anchor();
                let slide_x = if matches!(what, What::Menu(_)) && self.page.toward != 0.0 { Some((self.page.toward * 16.0 * cx.scale).round()) } else { None };
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    if let Some(dx) = slide_x {
                        // Its offset ties it to the glass. A number of its own there would send it to the edge of the screen.
                        go(v, h!("AnchorPoint.X"), Some(-dx / next.size.w.max(1.0)), 0.0, cx.motion.panel(), Duration::ZERO)?;
                    } else {
                        // It opens up together with the glass.
                        v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                        zoom(v, Some(0.95), 1.0, into * 3)?;
                    }
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            if panel {
                was.free(&self.glass, false)?;
            }
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
        } else if stale {
            self.page.renew(cx, &self.glass, what, r, false)?;
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// Hand it over to `to`, a layer of a window of `size`, in which its own window starts at `origin`.
    pub fn rehost(&mut self, to: &ContainerVisual, size: (f32, f32), origin: (f32, f32)) -> Result<()> {
        if let Ok(p) = self.glass.root.Parent() {
            p.Children()?.Remove(&self.glass.root)?;
        }
        to.Children()?.InsertAtTop(&self.glass.root)?;
        self.glass.rehost(size)?;
        self.origin = origin;
        Ok(())
    }
    /// Grow out of `from` to its place.
    pub fn emerge(&self, cx: &Cx, from: Shape, spring: Option<Spring>) -> Result<()> {
        self.glass.move_to(from, None)?;
        self.glass.move_to(self.shape(cx, self.rect), spring)?;
        for v in [&self.page.root, &self.page.above] {
            fade(v, Some(0.0), 1.0, cx.motion.content_in(), cx.motion.content_out())?;
        }
        Ok(())
    }
    /// Be in its place at once.
    pub fn arrive(&self, cx: &Cx) -> Result<()> {
        self.glass.move_to(self.shape(cx, self.rect), None)
    }
    /// Shrink into `to` and be gone.
    pub fn sink(&self, cx: &Cx, to: Shape) -> Result<()> {
        self.page.leave(cx.motion.content_out())?;
        self.glass.move_to(to, cx.motion.retreat())?;
        let all = self.glass.rest_in(Instant::now());
        self.glass.dissolve(all.mul_f32(0.72), all.mul_f32(0.25))
    }
    /// One of its icons is being dragged, and may leave the panel. The next page is whole again.
    pub fn let_out(&self) {
        let _ = self.page.free(&self.glass, true);
    }
    /// Colours changed: with the next update everything is painted again, where it is and scrolled as it is.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.glass.style(style, &cx.st.pal)?;
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        self.stale = true;
        Ok(())
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}
