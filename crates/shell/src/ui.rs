//! The controls. A view is a function that draws itself and says what can be clicked;
//! anything that has to move is declared here and carried out by the compositor.
use crate::state::*;
use smooth_compose::parts::Piece;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub mod g {
    //! Places in `icons.ttf`; what is there stands in `tools/icons.py`.
    pub const SETTINGS: char = '\u{E713}';
    pub const MENU: char = '\u{E700}';
    pub const SEARCH: char = '\u{E721}';
    pub const WIFI: [char; 5] = ['\u{EB5E}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const POWER: char = '\u{E7E8}';
    pub const LOCK: char = '\u{E72E}';
    pub const MOON: char = '\u{E708}';
    pub const SWITCH: char = '\u{E8AB}';
    pub const RESTART: char = '\u{E777}';
    pub const SIGN_OUT: char = '\u{F3B1}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const NEXT: char = '\u{F8AD}';
    pub const PREV: char = '\u{F8AC}';
    pub const BELL: char = '\u{EA8F}';
    pub const CALENDAR: char = '\u{E787}';
    pub const ADD: char = '\u{E710}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const DELETE: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const UP: char = '\u{E70E}';
    pub const DOWN: char = '\u{E70D}';
    pub const BACK: char = '\u{E72B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const GLOBE: char = '\u{E774}';
    pub const CALC: char = '\u{E8EF}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const CAMERA: char = '\u{E722}';
    pub const MIC: char = '\u{E720}';
    pub const SUN: char = '\u{E706}';
    pub const NIGHT: char = '\u{F08C}';
    pub const TIMER: char = '\u{E916}';
    pub const CLOCK: char = '\u{E823}';
    pub const CPU: char = '\u{E950}';
    pub const MEMORY: char = '\u{EEA0}';
    pub const DISK: char = '\u{EDA2}';
    pub const NETWORK: char = '\u{E968}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const PERSON: char = '\u{E77B}';
    pub const BRUSH: char = '\u{E771}';
    pub const APPS: char = '\u{E71D}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const SHIELD: char = '\u{EA18}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const TEXT: char = '\u{E8D2}';
    pub const MORE: char = '\u{E712}';
    pub const SEND: char = '\u{E724}';
    pub const LEAF: char = '\u{EC0A}';
    pub const SPEED: char = '\u{EC4A}';
    pub const HOME: char = '\u{E80F}';
    pub const HIDE: char = '\u{ED1A}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const FOCUS: char = '\u{F272}';
    pub const TODO: char = '\u{E9D5}';
    pub const STASH: char = '\u{F0E3}';
    pub const BOLT: char = '\u{E945}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const PLACE: char = '\u{E707}';
    pub const CAST: char = '\u{EC15}';
    pub const PICKER: char = '\u{EF3C}';
    pub const ACCESS: char = '\u{E776}';
    pub const EDIT: char = '\u{E70F}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const BUG: char = '\u{EBE8}';
    pub const GAME: char = '\u{E7FC}';
    pub const DOCK: char = '\u{E90E}';
    pub const SPACES: char = '\u{E7C4}';
    pub const SAVE: char = '\u{E74E}';
    pub const KEY: char = '\u{E8D7}';
    pub const STOP: char = '\u{E71A}';
    pub const WRENCH: char = '\u{E90F}';
    pub const CODE: char = '\u{E943}';
    pub const MUSIC: char = '\u{E8D6}';
    pub const STAR: char = '\u{E734}';
    pub const TERMINAL: char = '\u{E756}';
    pub const AI: char = '\u{E99A}';
    pub const HISTORY: char = '\u{E81C}';
    pub const LAMP: char = '\u{EA80}';
    pub const PHONE: char = '\u{E8EA}';
    pub const REFRESH: char = '\u{E72C}';
    pub const QR: char = '\u{ED14}';
    pub const FLIP: char = '\u{E89E}';
    pub const PLUG: [char; 2] = ['\u{E8CD}', '\u{E8CE}'];
    pub const DROP: char = '\u{EC05}';
    pub const GAME_FULL: char = '\u{F8F1}';
    pub const KEYBOARD_FULL: char = '\u{F8F2}';
    pub const INFO_FULL: char = '\u{F8F3}';
    pub const EYE: char = '\u{F700}';
    pub const PALETTE: char = '\u{F701}';
    pub const SHAPES: char = '\u{F702}';
    pub const BLUR: char = '\u{F703}';
    pub const RESIZE: char = '\u{F704}';
    pub const TITLE_BAR: char = '\u{F705}';
    pub const CURSOR: char = '\u{F706}';
    pub const MOTION: char = '\u{F707}';
    pub const WIDTH: char = '\u{F708}';
    pub const LIST: char = '\u{F709}';
    pub const EMOJI: char = '\u{F70A}';
    pub const ZOOM: char = '\u{F70B}';
    pub const CHAT: char = '\u{F70C}';
    pub const QUIET: char = '\u{F70D}';
    pub const SCREENSHOT: char = '\u{F70E}';
    pub const FILM: char = '\u{F70F}';
    pub const CLIP: char = '\u{F70F}';
    pub const DEGREES: char = '\u{F711}';
    pub const IMPORT: char = '\u{F712}';
    pub const EXPORT: char = '\u{F713}';
    pub const TAP: char = '\u{F714}';
    pub const PEOPLE: char = '\u{F715}';
    pub const WORK: char = '\u{F716}';
    pub const BORDER: char = '\u{F717}';
    pub const HOURGLASS: char = '\u{F718}';
    pub const SORT: char = '\u{F719}';
    pub const NUMBER: char = '\u{F71A}';
    pub const QUESTION: char = '\u{F71B}';
    pub const COLUMNS: char = '\u{F71C}';
    pub const PANEL: char = '\u{F71D}';
    pub const SWIPE: char = '\u{F71E}';
    pub const SHARE_OF: char = '\u{F71F}';
    pub const DRAG: char = '\u{F720}';
    pub const LICENCE: char = '\u{F721}';
    pub const PAINTING: char = '\u{F722}';
    pub const BATTERY: [char; 11] = ['\u{E850}', '\u{E851}', '\u{E852}', '\u{E853}', '\u{E854}', '\u{E855}', '\u{E856}', '\u{E857}', '\u{E858}', '\u{E859}', '\u{E83F}'];
    pub const CHARGING: [char; 11] = ['\u{E85A}', '\u{E85B}', '\u{E85C}', '\u{E85D}', '\u{E85E}', '\u{E85F}', '\u{E860}', '\u{E861}', '\u{E862}', '\u{E83E}', '\u{EA93}'];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Toggle(bool),
    Radio(bool),
    Slider,
    Field,
    /// Only there to be read, and to be marked.
    Text,
}

#[derive(Clone)]
pub struct Spot {
    pub r: Rect,
    pub act: Act,
    /// Right click.
    pub alt: Act,
    /// For screen readers.
    pub label: String,
    /// What it shows at the moment, also for them; may change while the button is held.
    pub detail: String,
    pub role: Role,
    /// Corner radius of the hover highlight; `None`: no highlight.
    pub glow: Option<f32>,
    /// A slider's value.
    pub value: f32,
    /// Shown in a bubble while hovering.
    pub tip: Option<String>,
    /// Can be dragged along the bar.
    pub drag: Option<String>,
    /// Something of the stash that can be dragged into other programs.
    pub take: Option<Take>,
    /// The sprite that gives way when this is pressed.
    pub pic: Option<String>,
}

/// A picture that keeps its identity between redraws, so it can glide to its new place.
#[derive(Clone)]
pub struct Sprite {
    pub key: String,
    pub r: Rect,
    pub draw: Drawn,
    /// Grows when the pointer comes near.
    pub magnify: bool,
}
#[derive(Clone)]
pub enum Drawn {
    Icon(Rc<Bitmap>, f32),
    /// Name to take a letter from while there is no icon.
    Letter(String),
    /// A sign of the icon font, its size and colour.
    Glyph(char, f32, Color),
    /// A folder: its own icon, or small pictures of what is in it. `true`: something is about to be dropped into it.
    Folder(Option<Box<Drawn>>, Vec<Drawn>, bool),
    Dot(Color),
    /// With a small picture of its own in the corner.
    Badged(Box<Drawn>, Rc<Bitmap>),
    /// The mark of Start.
    Mark,
    /// A soft light, where something that is dragged would land.
    Glow(Color),
}
impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Drawn::Icon(a, x), Drawn::Icon(b, y)) => Rc::ptr_eq(a, b) && x == y,
            (Drawn::Letter(a), Drawn::Letter(b)) => a == b,
            (Drawn::Glyph(a, x, p), Drawn::Glyph(b, y, q)) => a == b && x == y && p == q,
            (Drawn::Folder(a, x, p), Drawn::Folder(b, y, q)) => a == b && x == y && p == q,
            (Drawn::Dot(a), Drawn::Dot(b)) | (Drawn::Glow(a), Drawn::Glow(b)) => a == b,
            (Drawn::Badged(a, x), Drawn::Badged(b, y)) => a == b && Rc::ptr_eq(x, y),
            (Drawn::Mark, Drawn::Mark) => true,
            _ => false,
        }
    }
}

/// The part of a control that moves when it is used.
#[derive(Clone)]
pub struct Moving {
    /// Says which one it is, after it was painted again.
    pub key: String,
    pub r: Rect,
    /// Relative to `r`.
    pub list: Vec<Piece>,
    /// Below what is painted, for words that stand on it.
    pub under: bool,
    /// How much there is of something: that must not swing past its end.
    pub level: bool,
    /// What a slider moves, at its beginning and at its end: with those it follows the pointer without being painted again.
    pub rail: Option<(Slide, Vec<Piece>, Vec<Piece>)>,
}
impl Moving {
    /// What a slider looks like when it is at `v`.
    pub fn at(&self, v: f32) -> Vec<Piece> {
        let mid = |a: f32, b: f32| a + (b - a) * v;
        let Some((_, from, to)) = &self.rail else { return self.list.clone() };
        from.iter().zip(to).map(|(a, b)| (rect(mid(a.0.x, b.0.x), mid(a.0.y, b.0.y), mid(a.0.w, b.0.w), mid(a.0.h, b.0.h)), mid(a.1, b.1), a.2)).collect()
    }
}

/// Everything a view declares besides what it paints.
#[derive(Default, Clone)]
pub struct Out {
    pub moving: Vec<Moving>,
    pub spots: Vec<Spot>,
    /// Where the scrolled part goes and how tall it is.
    pub body: Option<(Rect, f32)>,
    /// Optional one-shot scroll target applied after layout (used when jumping to a specific setting).
    pub scroll_to: Option<f32>,
    pub caret: Option<Rect>,
    /// The selection frame; it glides between places.
    pub ring: Option<(Rect, f32)>,
    pub sprites: Vec<Sprite>,
    /// The line of apps: where it is, and how wide one of them.
    pub strip: Option<(Rect, f32)>,
    pub wave: Option<(Rect, Color)>,
    pub thumbs: Vec<(isize, Rect)>,
    /// Text too long for its place: it scrolls by.
    pub marquee: Option<(Rect, String, TextStyle)>,
    /// Text fields: where the text starts, how wide it is, its size.
    pub edits: Vec<(Field, Rect, f32)>,
}

pub struct Ui<'a, 'p> {
    pub p: &'a mut Painter<'p>,
    pub st: &'a State,
    pub c: Palette,
    pub out: Out,
    pub ctx: Ctx,
    /// Everything is painted here, also what would move on its own.
    pub plain: bool,
    /// Lines that end in dots. Pointing at them shows all of it.
    short: std::cell::RefCell<Vec<(Rect, String)>>,
}

/// What depends on the screen the view is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// How many app buttons fit in the bar.
    pub apps: usize,
    pub monitor: isize,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Quiet,
}

fn level_pieces(r: Rect, all: Rect, fill: Rect, track: Color, col: Color, knob: Option<(f32, Color)>) -> Vec<Piece> {
    let q = r.w.min(r.h) / 2.0;
    let at = |x: Rect| x.offset(-all.x, -all.y);
    let mut list = vec![(at(r), q, track), (at(fill), q.min(fill.w.min(fill.h) / 2.0), col)];
    if let Some((k, c)) = knob {
        list.push((at(rect(fill.right() - k, r.cy() - k, 2.0 * k, 2.0 * k)), k, c));
    }
    list
}

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx) -> Self {
        Ui { p, st, c: st.pal, out: Out::default(), ctx, plain: st.flat, short: Default::default() }
    }
    pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
        TextStyle { size, weight, align, color, wrap: false }
    }
    fn fits(&self, s: &str, r: Rect, size: f32, weight: u16) {
        if r.w > 0.0 && self.p.sees(r) && self.p.measure(s, size, weight) > r.w + 0.5 {
            self.short.borrow_mut().push((r, s.chars().take(400).collect()));
        }
    }
    /// When everything is drawn: what was too long for its place is shown in full when pointed at.
    pub fn settle(&mut self) {
        let mut mine: Vec<usize> = vec![];
        for (r, s) in self.short.take() {
            match self.out.spots.iter().rposition(|p| p.r.contains(r.cx(), r.cy())) {
                Some(i) if mine.contains(&i) => {
                    let t = self.out.spots[i].tip.get_or_insert_default();
                    if !t.contains(&s) {
                        *t = format!("{t}\n{s}");
                    }
                }
                Some(i) if self.out.spots[i].tip.is_none() => {
                    self.out.spots[i].tip = Some(s);
                    mine.push(i);
                }
                _ => {}
            }
        }
    }
    pub fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.fits(s, r, size, weight);
        self.p.text(s, r, Self::style(size, weight, color, Align::Left));
    }
    pub fn center(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.fits(s, r, size, weight);
        self.p.text(s, r, Self::style(size, weight, color, Align::Center));
    }
    pub fn right(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.fits(s, r, size, weight);
        self.p.text(s, r, Self::style(size, weight, color, Align::Right));
    }
    /// A name in the middle, on a second line if it needs one. File names have no spaces to break at, so it breaks where it must.
    pub fn two_lines(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.broken(s, [rect(r.x, r.y, r.w, r.h / 2.0), rect(r.x, r.cy(), r.w, r.h / 2.0)], None, Self::style(size, weight, color, Align::Center));
    }
    /// On the left, in the middle of `r`, and on a second line if it needs one.
    pub fn lines(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        let h = (size * 1.35).ceil();
        self.broken(s, [rect(r.x, r.cy() - h, r.w, h), rect(r.x, r.cy(), r.w, h)], Some(r), Self::style(size, weight, color, Align::Left));
    }
    /// `alone`: where it goes when one line is enough.
    fn broken(&self, s: &str, [a, b]: [Rect; 2], alone: Option<Rect>, t: TextStyle) {
        if !self.p.sees(rect(a.x, a.y, a.w, b.bottom() - a.y)) {
            return;
        }
        let fits = |s: &str| self.p.measure(s, t.size, t.weight) <= a.w;
        let (one, two) = break_at(s, fits);
        self.p.text(one, alone.filter(|_| two.is_empty()).unwrap_or(a), t);
        self.p.text(two, b, t);
        if !fits(two) {
            // All of it, and not only what was left for the second line.
            self.short.borrow_mut().push((a, s.chars().take(400).collect()));
        }
    }
    /// Wrapped text, each line in the middle.
    pub fn middle(&self, s: &str, r: Rect, size: f32, color: Color) {
        self.p.text(s, r, TextStyle { size, weight: 400, align: Align::Center, color, wrap: true });
    }
    /// Wrapped text. Returns its height.
    pub fn para(&self, s: &str, r: Rect, size: f32, color: Color) -> f32 {
        let h = self.p.shared().measure(s, size, 400, Some(r.w)).1;
        self.p.text(s, rect(r.x, r.y, r.w, h.min(r.h) + 1.0), TextStyle { size, weight: 400, align: Align::Left, color, wrap: true });
        h
    }
    pub fn card(&self, r: Rect) {
        self.p.fill(r, 16.0, self.c.card);
    }
    /// Make an area clickable.
    pub fn spot(&mut self, r: Rect, label: &str, glow: f32, act: Act) -> &mut Spot {
        // What is round as a whole stays so, like everything the painter fills.
        let glow = if glow + 0.5 < r.w.min(r.h) / 2.0 { glow * self.st.cfg.look.corners } else { glow };
        self.out.spots.push(Spot {
            r,
            act,
            alt: Act::None,
            label: label.into(),
            detail: String::new(),
            role: Role::Button,
            glow: Some(glow),
            value: 0.0,
            tip: None,
            drag: None,
            take: None,
            pic: None,
        });
        self.out.spots.last_mut().unwrap()
    }
    /// A button that has become as wide as the work is long, and fills up.
    pub fn progress(&mut self, r: Rect, v: f32, label: &str) {
        let (c, done) = (self.c, r.w * v);
        for (x, w, back, ink) in [(done, r.w - done, c.track, c.text), (0.0, done, c.accent, c.on_accent)] {
            self.p.clip(rect(r.x + x, r.y, w, r.h));
            self.p.fill(r, 14.0, back);
            self.center(label, r, 13.0, 600, ink);
            self.p.unclip();
        }
        self.spot(r, label, 14.0, Act::None).glow = None;
    }
    pub fn icon_button(&mut self, r: Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        self.p.icon(glyph, r, 15.0, self.c.dim);
        self.spot(r, label, r.h / 2.0, act)
    }
    /// What `button` needs to show all of its label.
    pub fn button_width(&self, glyph: bool, label: &str) -> f32 {
        (self.p.measure(label, 13.0, 600) + if glyph { 48.0 } else { 26.0 }).ceil()
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, kind: Kind, act: Act) -> &mut Spot {
        let (bg, fg) = match kind {
            Kind::Primary => (self.c.accent, self.c.on_accent),
            Kind::Normal => (self.c.track, self.c.text),
            Kind::Quiet => (Color::BLACK.alpha(0.0), self.c.dim),
        };
        let q = (r.h / 2.0).min(14.0);
        self.p.fill(r, q, bg);
        match glyph {
            Some(gl) if label.is_empty() => self.p.icon(gl, r, 14.0, fg),
            Some(gl) => {
                let w = self.p.measure(label, 13.0, 600) + 22.0;
                let mut row = r.center(w.min(r.w - 12.0), r.h);
                self.p.icon(gl, row.cut_left(16.0), 14.0, fg);
                row.cut_left(6.0);
                self.text(label, row, 13.0, 600, fg);
            }
            None => self.center(label, r.inset(8.0, 0.0), 13.0, 600, fg),
        }
        self.spot(r, label, q, act)
    }
    /// The whole row is interactive. Padding positions only the switch itself.
    pub fn toggle(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) {
        let t = rect(r.right() - pad - 42.0, r.cy() - 12.0, 42.0, 24.0);
        let (back, knob, x) = if on { (self.c.accent, self.c.on_accent, 30.0) } else { (self.c.track, self.c.dim, 12.0) };
        self.moving("t", label, t, vec![(rect(0.0, 0.0, t.w, t.h), 12.0, back), (rect(x - 8.5, 3.5, 17.0, 17.0), 8.5, knob)], false);
        self.spot(r, label, radius, act).role = Role::Toggle(on);
    }
    /// One of several. The whole row is interactive, and the mark on its right grows.
    pub fn choice(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) {
        let t = rect(r.right() - pad - 20.0, r.cy() - 10.0, 20.0, 20.0);
        let (back, dot) = if on { (self.c.accent, 4.0) } else { (self.c.track, 0.5) };
        let inner = if on { self.c.on_accent } else { self.c.track };
        self.moving("c", label, t, vec![(rect(0.0, 0.0, 20.0, 20.0), 10.0, back), (rect(10.0 - dot, 10.0 - dot, 2.0 * dot, 2.0 * dot), dot, inner)], false);
        self.spot(r, label, radius, act).role = Role::Radio(on);
    }
    pub fn moving(&mut self, kind: &str, name: &str, r: Rect, list: Vec<Piece>, under: bool) {
        if self.plain {
            return list.iter().for_each(|(p, q, c)| self.p.fill(p.offset(r.x, r.y), *q, *c));
        }
        let start = format!("{kind}{name}#");
        let n = self.out.moving.iter().filter(|m| m.key.starts_with(&start)).count();
        self.out.moving.push(Moving { key: format!("{start}{n}"), r, list, under, level: kind == "l", rail: None });
    }
    /// The moving part of a slider. `list`: its pieces for a value.
    pub fn rail(&mut self, name: &str, r: Rect, list: impl Fn(f32) -> Vec<Piece>, under: bool, slide: &Slide, value: f32) {
        self.moving("l", name, r, list(self.held(slide, value)), under);
        if !self.plain {
            // Nothing at all may look different from very little.
            self.out.moving.last_mut().unwrap().rail = Some((slide.clone(), list(1e-4), list(1.0)));
        }
    }
    /// A `level` that is set with the pointer. `fill`: its filled part for a value.
    #[allow(clippy::too_many_arguments)]
    pub fn track(&mut self, name: &str, r: Rect, fill: impl Fn(f32) -> Rect, col: Color, knob: Option<(f32, Color)>, under: bool, slide: &Slide, value: f32) {
        let (all, c) = (r.inset(-knob.map_or(0.0, |k| k.0), -knob.map_or(0.0, |k| k.0)), self.c.track);
        self.rail(name, all, |v| level_pieces(r, all, fill(v), c, col, knob), under, slide, value);
    }
    /// How full something is. `knob`: the radius of the handle at the end, if it has one, and its colour.
    pub fn level(&mut self, name: &str, r: Rect, fill: Rect, col: Color, knob: Option<(f32, Color)>, under: bool) {
        let all = r.inset(-knob.map_or(0.0, |k| k.0), -knob.map_or(0.0, |k| k.0));
        let list = level_pieces(r, all, fill, self.c.track, col, knob);
        self.moving("l", name, all, list, under);
    }
    /// Where a slider stands: on the pointer while it is held.
    pub fn held(&self, s: &Slide, value: f32) -> f32 {
        self.st.sliding.as_ref().filter(|h| h.0 == *s).map_or(value, |h| h.1).clamp(0.0, 1.0)
    }
    /// A thick slider with an icon inside.
    pub fn slider(&mut self, r: Rect, value: f32, glyph: Option<char>, label: &str, slide: Slide) {
        let v = value.clamp(0.0, 1.0);
        let q = r.h / 2.0;
        self.track(label, r, |v| rect(r.x, r.y, r.h + (r.w - r.h) * v, r.h), self.c.accent, None, true, &slide, v);
        if let Some(gl) = glyph {
            self.p.icon(gl, rect(r.x, r.y, r.h, r.h), (r.h * 0.44).min(17.0), self.c.on_accent);
        }
        let s = self.spot(r, label, q, Act::Slide(slide));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
    pub fn segments(&mut self, r: Rect, items: &[(String, bool, Act)]) {
        self.p.fill(r, 12.0, self.c.well);
        let cells = r.inset(3.0, 3.0).columns(items.len(), 3.0);
        if let Some(at) = items.iter().position(|i| i.1) {
            let names: String = items.iter().map(|i| i.0.as_str()).collect();
            let plate = (cells[at].offset(-r.x, -r.y), 9.5, self.c.raised);
            self.moving("s", &names, r, vec![plate], true);
        }
        for ((label, on, act), cell) in items.iter().zip(cells) {
            let weight = if *on { 600 } else { 400 };
            let clipped = self.p.measure(label, 12.5, weight) > cell.w - 8.0;
            self.center(label, cell.inset(4.0, 0.0), 12.5, weight, if *on { self.c.text } else { self.c.dim });
            let s = self.spot(cell, label, 9.5, act.clone());
            s.role = Role::Radio(*on);
            if clipped {
                s.tip = Some(label.clone());
            }
        }
    }
    pub fn field(&mut self, r: Rect, f: Field, placeholder: &str, glyph: Option<char>, size: f32) {
        let on = self.st.field == Some(f);
        self.p.fill(r, (r.h / 2.0).min(14.0), if on { self.c.raised } else { self.c.well });
        let mut a = r.inset(14.0, 0.0);
        if let Some(gl) = glyph {
            self.p.icon(gl, a.cut_left(18.0), 15.0, self.c.dim);
            a.cut_left(8.0);
        }
        let s = self.spot(r, placeholder, 14.0, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        self.edit(a, f, placeholder, size);
    }
    /// How tall a field with several lines has to be for its text.
    pub fn area_height(sh: &smooth_compose::painter::Shared, text: &str, size: f32, w: f32) -> f32 {
        sh.measure(&format!("{text}x"), size, 400, Some(w - 28.0)).1 + 24.0
    }
    /// A field with several lines, as tall as `r`.
    pub fn area(&mut self, r: Rect, f: Field, placeholder: &str, size: f32) {
        let on = self.st.field == Some(f);
        self.p.fill(r, 14.0, if on { self.c.raised } else { self.c.well });
        let s = self.spot(r, placeholder, 14.0, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        let a = r.inset(14.0, 12.0);
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        self.out.edits.push((f, a, size));
        if t.is_empty() {
            self.para(placeholder, a, size, self.c.faint);
        }
        let sh = self.p.shared();
        let marked = t.selection();
        if on && marked.0 != marked.1 {
            for m in sh.marks_in(&t.text, size, 400, a.w, marked) {
                self.p.fill(m.offset(a.x, a.y), 3.0, self.c.accent.alpha(0.35));
            }
        }
        if !t.is_empty() {
            self.para(&t.text, a, size, self.c.text);
        }
        if on {
            let q = sh.caret_in(&t.text, size, 400, a.w, t.caret);
            self.out.caret = Some(rect(a.x + q.x, a.y + q.y + q.h * 0.08, 1.6, q.h * 0.84));
        }
    }
    /// The text of a field, its selection and caret.
    pub fn edit(&mut self, a: Rect, f: Field, placeholder: &str, size: f32) {
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        let on = self.st.field == Some(f);
        let secret = f.is_secret();
        let mask = |s: String| if secret { "•".repeat(s.chars().count()) } else { s };
        let shown = mask(t.text.clone());
        if shown.is_empty() {
            self.text(placeholder, a, size, 400, self.c.faint);
        }
        let x = |at: usize| self.p.measure(&mask(t.before(at)), size, 400);
        let caret = x(t.caret);
        let marked = t.selection();
        let marked = (marked.0 != marked.1).then(|| (x(marked.0), x(marked.1)));
        // Keep the caret in view.
        let shift = (caret - a.w + 4.0).max(0.0);
        self.out.edits.push((f, rect(a.x - shift, a.y, a.w + shift, a.h), size));
        self.p.clip(a.inset(-1.0, 0.0));
        if let Some((l, r)) = marked.filter(|_| on) {
            self.p.fill(rect(a.x + l - shift, a.cy() - size * 0.75, r - l, size * 1.5), 4.0, self.c.accent.alpha(0.35));
        }
        if !shown.is_empty() {
            self.text(&shown, rect(a.x - shift, a.y, a.w + shift + 1000.0, a.h), size, 400, self.c.text);
        }
        self.p.unclip();
        if on {
            self.out.caret = Some(rect(a.x + caret - shift, a.cy() - size * 0.7, 1.6, size * 1.4));
        }
    }
    /// Draw an app or file picture, or its first letter until it arrives.
    pub fn picture(&self, i: &IconRef, r: Rect) {
        // Out of sight there is no need to load anything either.
        if !self.p.sees(r) {
            return;
        }
        match i {
            IconRef::Glyph(gl) => self.p.icon(*gl, r, r.h * 0.56, self.c.text),
            IconRef::App(k) | IconRef::File(k) => match self.st.icon(k) {
                Some(b) => self.p.image_fit(&b, r, 1.0),
                None => letter(self.p, &self.c, &self.st.app_name(k), r),
            },
        }
    }
    /// A picture from a film, or a sign for one until that is there.
    pub fn film(&self, path: &str, r: Rect, round: f32) {
        let picture = self.p.sees(r).then(|| self.st.icon(&format!("preview:{path}"))).flatten();
        match &picture {
            Some(b) => self.p.image(b, r, round, 1.0),
            None => self.p.fill(r, round, self.c.track),
        }
        self.p.stroke(r, round, 1.0, self.c.line);
        let d = (r.h * 0.46).round();
        if picture.is_some() {
            self.p.fill(r.center(d, d), d / 2.0, smooth_core::color::rgb(0x000000).alpha(0.55));
        }
        self.p.icon(g::PLAY, r.center(d, d), (d * 0.5).round(), if picture.is_some() { smooth_core::color::rgb(0xffffff) } else { self.c.dim });
    }
    /// Who a notification is from: their picture with the app in the corner, or just the app.
    pub fn sender(&self, n: &smooth_platform::notify::Note, r: Rect) {
        let app = if n.aumid.is_empty() { IconRef::Glyph(g::BELL) } else { IconRef::App(self.st.sender(n)) };
        match n.face.as_ref().filter(|_| self.p.sees(r)).and_then(|f| Some((self.st.icon(&format!("{}{}", crate::icons::FACE, f.path))?, f.round))) {
            Some((b, round)) => {
                self.p.image(&b, r, if round { r.h / 2.0 } else { r.h * 0.26 }, 1.0);
                if !n.aumid.is_empty() {
                    let s = (r.h * 0.5).round();
                    self.picture(&app, rect(r.right() - s + 3.0, r.bottom() - s + 3.0, s, s));
                }
            }
            None => self.picture(&app, r),
        }
    }
    pub fn empty(&self, r: Rect, glyph: char, title: &str, sub: &str) {
        let a = r.center(r.w - 40.0, if sub.is_empty() { 52.0 } else { 78.0 });
        self.p.icon(glyph, rect(a.x, a.y, a.w, 26.0), 22.0, self.c.faint);
        self.center(title, rect(a.x, a.y + 32.0, a.w, 20.0), 13.0, 600, self.c.dim);
        self.center(sub, rect(a.x, a.y + 52.0, a.w, 18.0), 12.0, 400, self.c.faint);
    }
}

/// Which of `spots` is meant. Small ones take a little of the room around them, but nothing from a neighbour, only from a
/// larger one they lie in.
pub fn pick(spots: &[Spot], x: f32, y: f32) -> Option<usize> {
    const LEAST: f32 = 32.0;
    let on = spots.iter().rposition(|s| s.r.contains(x, y));
    let holds = |a: Rect, b: Rect| a.x <= b.x && a.y <= b.y && a.right() >= b.right() && a.bottom() >= b.bottom();
    let near = |s: &Spot| {
        let (w, h) = (s.r.w.max(LEAST), s.r.h.max(LEAST));
        (w > s.r.w || h > s.r.h) && !matches!(s.act, Act::None) && s.r.center(w, h).contains(x, y)
    };
    let far = |s: &Spot| (s.r.cx() - x).powi(2) + (s.r.cy() - y).powi(2);
    let small = spots.iter().enumerate().filter(|(i, s)| near(s) && on.is_none_or(|o| o < *i && holds(spots[o].r, s.r)));
    small.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|s| s.0).or(on)
}

/// As much as fits on the first line, and the rest.
pub fn break_at(s: &str, fits: impl Fn(&str) -> bool) -> (&str, &str) {
    let s = s.trim();
    if fits(s) {
        return (s, "");
    }
    let ends: Vec<usize> = s.char_indices().map(|c| c.0).skip(1).collect();
    let n = ends.partition_point(|e| fits(&s[..*e]));
    let Some(&end) = ends.get(n.saturating_sub(1)) else { return (s, "") };
    // Rather after a word, if that does not leave the line half empty.
    let word = s[..end].char_indices().filter(|(_, c)| " -_.,+".contains(*c)).map(|(i, c)| i + c.len_utf8()).next_back().filter(|w| *w * 2 > end);
    let at = word.unwrap_or(end);
    (s[..at].trim_end(), s[at..].trim_start())
}

pub fn letter(p: &Painter, c: &Palette, name: &str, r: Rect) {
    p.fill(r, r.h * 0.26, c.track);
    let l: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(&l, r, Ui::style(r.h * 0.5, 600, c.dim, Align::Center));
}

pub fn draw_sprite(p: &Painter, c: &Palette, d: &Drawn, r: Rect) {
    match d {
        Drawn::Icon(b, o) => p.image_fit(b, r, *o),
        Drawn::Letter(n) => letter(p, c, n, r),
        Drawn::Glyph(gl, size, col) => p.icon(*gl, r, *size, *col),
        Drawn::Folder(own, small, chosen) => {
            let q = r.w * 0.29;
            p.fill(r, q, if *chosen { c.accent.alpha(0.35) } else { c.track });
            if *chosen {
                p.stroke(r, q, 1.6, c.accent);
            }
            if let Some(d) = own {
                return draw_sprite(p, c, d, r.center(r.w * 0.65, r.h * 0.65));
            }
            let (gap, side) = (r.w * 0.09, r.w * 0.38);
            for (i, d) in small.iter().take(4).enumerate() {
                let at = |n: usize| gap + n as f32 * (side + r.w * 0.06);
                draw_sprite(p, c, d, rect(r.x + at(i % 2), r.y + at(i / 2), side, side));
            }
        }
        Drawn::Dot(col) => p.fill(r, r.h / 2.0, *col),
        Drawn::Badged(d, b) => {
            draw_sprite(p, c, d, r);
            let side = r.w * 0.54;
            p.image_fit(b, rect(r.right() - side, r.bottom() - side, side, side), 1.0);
        }
        Drawn::Glow(col) => {
            for i in 0..40 {
                let d = r.w * (1.0 - i as f32 / 40.0);
                p.fill(r.center(d, d), d / 2.0, col.alpha(0.012));
            }
        }
        Drawn::Mark => {
            house(p, c, r);
            door(p, c, doorway(r));
        }
    }
}
/// The house of Start without its door, exactly in the middle of `r`. Measured in parts of 26.
pub fn house(p: &Painter, c: &Palette, r: Rect) {
    const ROUND: f32 = 1.2;
    const HALF: [(f32, f32); 5] = [(0.0, -8.5), (8.8, -1.4), (8.8, 8.5), (4.0, 8.5), (4.0, 0.0)];
    let k = r.h / 26.0;
    let left = HALF[1..].iter().rev().map(|(x, y)| (-x, *y));
    let points: Vec<_> = HALF.iter().copied().chain(left).map(|(x, y)| (r.cx() + x * k, r.cy() + y * k)).collect();
    p.shape(&points, ROUND * k, c.accent);
}
/// Where the door goes, with a thin gap around it.
pub fn doorway(r: Rect) -> Rect {
    let k = r.h / 26.0;
    rect(r.cx() - 2.4 * k, r.cy() + 1.7 * k, 4.8 * k, 8.0 * k)
}
pub fn door(p: &Painter, c: &Palette, r: Rect) {
    p.fill(r, r.w * 0.1, c.accent.mix(c.solid, 0.38));
    p.circle(r.right() - r.w * 0.22, r.cy() + r.h * 0.04, r.w * 0.1, c.solid);
}

/// `1,5 GB` style, short.
pub fn bytes(n: u64) -> String {
    smooth_core::stats::format_bytes(n, smooth_core::i18n::french())
}

pub const FOLDER_GLYPHS: &[(&str, char)] = &[
    ("glyph:folder", g::FOLDER),
    ("glyph:apps", g::APPS),
    ("glyph:game", g::GAME),
    ("glyph:globe", g::GLOBE),
    ("glyph:wrench", g::WRENCH),
    ("glyph:code", g::CODE),
    ("glyph:music", g::MUSIC),
    ("glyph:star", g::STAR),
    ("glyph:bolt", g::BOLT),
    ("glyph:terminal", g::TERMINAL),
    ("glyph:file", g::FILE),
    ("glyph:home", g::HOME),
];

pub fn folder_glyph(icon: &str) -> char {
    FOLDER_GLYPHS.iter().find(|(k, _)| *k == icon).map_or(g::FOLDER, |(_, ch)| *ch)
}

pub fn icon_for_folder(icon: &str) -> IconRef {
    if icon.contains(":\\") || icon.starts_with("\\\\") {
        IconRef::File(icon.to_string())
    } else {
        IconRef::Glyph(folder_glyph(icon))
    }
}

pub fn icon_for_folder_item(item: &smooth_core::folders::FolderItem) -> IconRef {
    if item.icon.starts_with("glyph:") {
        IconRef::Glyph(folder_glyph(&item.icon))
    } else if item.icon.contains(":\\") || item.icon.starts_with("\\\\") {
        IconRef::File(item.icon.clone())
    } else if smooth_core::folders::classify_target(&item.target) == smooth_core::folders::TargetKind::Url {
        IconRef::Glyph(g::GLOBE)
    } else {
        IconRef::App(item.target.clone())
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn every_icon_is_in_the_font() {
        let src = include_str!("ui.rs");
        let list = &src[src.find("pub mod g {").unwrap()..src.find("pub enum Role").unwrap()];
        let all: Vec<char> = list.split("'\\u{").skip(1).filter_map(|t| char::from_u32(u32::from_str_radix(t.split('}').next()?, 16).ok()?)).collect();
        assert!(all.len() > 120);
        let fonts = smooth_compose::Gfx::fonts().unwrap();
        let missing: Vec<_> = all.iter().filter(|c| !fonts.has_icon(**c)).map(|c| format!("{:X}", *c as u32)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn a_small_button_is_easy_to_hit_and_takes_nothing_from_its_neighbour() {
        let spot = |r: Rect| Spot {
            r,
            act: Act::CopyCode,
            alt: Act::None,
            label: String::new(),
            detail: String::new(),
            role: Role::Button,
            glow: None,
            value: 0.0,
            tip: None,
            drag: None,
            take: None,
            pic: None,
        };
        // A row, a small cross in it, and a button beside the cross.
        let v = [spot(rect(0.0, 0.0, 200.0, 50.0)), spot(rect(150.0, 15.0, 20.0, 20.0)), spot(rect(172.0, 10.0, 28.0, 30.0))];
        let at = |x, y| pick(&v, x, y);
        assert_eq!((at(160.0, 25.0), at(146.0, 25.0), at(160.0, 11.0)), (Some(1), Some(1), Some(1)));
        assert_eq!((at(174.0, 25.0), at(140.0, 25.0), at(160.0, 5.0), at(300.0, 5.0)), (Some(2), Some(0), Some(0), None));
    }

    #[test]
    fn a_long_name_goes_on_below() {
        let fits = |n: usize| move |t: &str| t.chars().count() <= n;
        assert_eq!(break_at("short.txt", fits(10)), ("short.txt", ""));
        assert_eq!(break_at("holiday pictures.zip", fits(10)), ("holiday", "pictures.zip"));
        assert_eq!(break_at("annual-report-2026.pdf", fits(15)), ("annual-report-", "2026.pdf"));
        // Nothing to break at, and letters of more than one byte.
        assert_eq!(break_at("éééééééééééé", fits(5)), ("ééééé", "ééééééé"));
        assert_eq!(break_at("a veryveryverylongword", fits(10)), ("a veryvery", "verylongword"));
        assert_eq!(break_at("", fits(0)), ("", ""));
        assert_eq!(break_at("ab", fits(0)), ("a", "b"));
    }
}
