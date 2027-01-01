//! What fingers on a touchpad mean, and what happens then. Everything here only looks at where they are, in millimetres.
use crate::shortcuts::Combo;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Finger {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    /// The touchpad takes it for a finger, not for a palm.
    pub sure: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Gesture {
    Swipe(u8, Dir),
    Tap(u8),
    PinchIn,
    PinchOut,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Did(Gesture),
    /// Rested, then moved: so many steps to the right, or upwards.
    Sound(i32),
    Light(i32),
}

impl Gesture {
    pub const ALL: [Gesture; 12] = {
        use {Dir::*, Gesture::*};
        [Swipe(3, Left), Swipe(3, Right), Swipe(3, Up), Swipe(3, Down), Tap(3), PinchIn, PinchOut, Swipe(4, Left), Swipe(4, Right), Swipe(4, Up), Swipe(4, Down), Tap(4)]
    };
    /// It is kept under this name; never change one.
    pub fn id(self) -> &'static str {
        use {Dir::*, Gesture::*};
        match self {
            Swipe(4, Left) => "4-left",
            Swipe(4, Right) => "4-right",
            Swipe(4, Up) => "4-up",
            Swipe(4, Down) => "4-down",
            Swipe(_, Left) => "3-left",
            Swipe(_, Right) => "3-right",
            Swipe(_, Up) => "3-up",
            Swipe(_, Down) => "3-down",
            Tap(4) => "4-tap",
            Tap(_) => "3-tap",
            PinchIn => "pinch-in",
            PinchOut => "pinch-out",
        }
    }
    pub fn usual(self) -> Deed {
        use {Dir::*, Gesture::*};
        match self {
            Swipe(4, Left) => Deed::StageNext,
            Swipe(4, Right) => Deed::StageBack,
            Swipe(4, Up) => Deed::Quick,
            Swipe(4, Down) => Deed::Notifications,
            Swipe(_, Left) => Deed::DesktopRight,
            Swipe(_, Right) => Deed::DesktopLeft,
            Swipe(_, Up) => Deed::Switcher,
            Swipe(_, Down) => Deed::ShowDesktop,
            Tap(4) => Deed::PlayPause,
            Tap(_) => Deed::Start,
            PinchIn => Deed::Minimize,
            PinchOut => Deed::Maximize,
        }
    }
}

macro_rules! deeds {
    ($($name:ident $id:literal $group:literal),* $(,)?) => {
        /// What a gesture can do.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Deed {
            Nothing,
            $($name,)*
            /// Press these keys.
            Keys(Combo),
        }
        impl Deed {
            /// All that can be picked from a list, with the group each belongs to.
            pub const LIST: &'static [(Deed, u8)] = &[$((Deed::$name, $group)),*];
            pub fn id(self) -> String {
                match self {
                    Deed::Nothing => "none".into(),
                    Deed::Keys(c) => format!("keys:{}", c.id()),
                    $(Deed::$name => $id.into(),)*
                }
            }
            pub fn parse(s: &str) -> Option<Deed> {
                match s {
                    "none" => Some(Deed::Nothing),
                    $($id => Some(Deed::$name),)*
                    _ => Combo::parse(s.strip_prefix("keys:")?).filter(|c| sendable(*c)).map(Deed::Keys),
                }
            }
        }
    };
}
deeds! {
    DesktopLeft "desktop-left" 0, DesktopRight "desktop-right" 0, StageNext "stage-next" 0, StageBack "stage-back" 0,
    Stage "stageflow" 0, Switcher "switcher" 0, ShowDesktop "show-desktop" 0,
    Minimize "minimize" 1, Maximize "maximize" 1, CloseWindow "close-window" 1, SnapLeft "snap-left" 1, SnapRight "snap-right" 1,
    Start "start" 2, Quick "quick-settings" 2, Pill "pill" 2, Clipboard "clipboard" 2, Shelf "shelf" 2, SmooveDrop "smoovedrop" 2,
    Phone "phone" 2, Notifications "notifications" 2,
    PlayPause "play-pause" 3, Next "next" 3, Previous "previous" 3, Mute "mute" 3, Louder "louder" 3, Quieter "quieter" 3,
    Brighter "brighter" 3, Darker "darker" 3, Screenshot "screenshot" 3,
}

/// Windows keeps these two, so pressing them for somebody does nothing.
pub fn sendable(c: Combo) -> bool {
    use crate::config::{MOD_ALT, MOD_CTRL, MOD_WIN};
    !c.is_none() && !crate::shortcuts::is_modifier(c.vk) && !(c.vk == 0x4C && c.mods & MOD_WIN != 0) && !(c.vk == 0x2E && c.mods & (MOD_CTRL | MOD_ALT) == MOD_CTRL | MOD_ALT)
}

/// Only what differs from the usual.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deeds(BTreeMap<Gesture, Deed>);
impl Deeds {
    pub fn of(&self, g: Gesture) -> Deed {
        self.0.get(&g).copied().unwrap_or(g.usual())
    }
    pub fn put(&mut self, g: Gesture, d: Deed) {
        if d == g.usual() {
            self.0.remove(&g);
        } else {
            self.0.insert(g, d);
        }
    }
    pub fn is_usual(&self) -> bool {
        self.0.is_empty()
    }
}
impl Serialize for Deeds {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(g, d)| (g.id(), d.id())))
    }
}
impl<'de> Deserialize<'de> for Deeds {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = BTreeMap::<String, String>::deserialize(d)?;
        let mut out = Self::default();
        for (k, v) in raw {
            // Written by hand or by a newer version: what makes no sense stays as usual.
            if let (Some(g), Some(d)) = (Gesture::ALL.iter().find(|g| g.id() == k), Deed::parse(&v)) {
                out.put(*g, d);
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GestureConfig {
    pub enabled: bool,
    /// Windows' own gestures with three and four fingers are off meanwhile.
    pub quiet_windows: bool,
    /// How far a swipe has to go, in millimetres.
    pub distance: f32,
    /// How short a tap is, in milliseconds.
    pub tap: u32,
    pub reversed: bool,
    /// Rest three fingers, then slide: volume and brightness.
    pub slide: bool,
    pub deeds: Deeds,
}
impl Default for GestureConfig {
    fn default() -> Self {
        Self { enabled: false, quiet_windows: true, distance: 14.0, tap: 220, reversed: false, slide: false, deeds: Deeds::default() }
    }
}
impl GestureConfig {
    pub const DISTANCE: (f32, f32) = (6.0, 34.0);
    pub const TAP: (u32, u32) = (100, 400);
    pub fn sane(mut self) -> Self {
        self.distance = if self.distance.is_finite() { self.distance.clamp(Self::DISTANCE.0, Self::DISTANCE.1) } else { Self::default().distance };
        self.tap = self.tap.clamp(Self::TAP.0, Self::TAP.1);
        self
    }
}

/// Fingers that rest this long are there to slide.
const REST: u32 = 260;
const STILL: f32 = 2.5;
/// One step of the volume or the brightness.
const STEP: f32 = 3.0;
/// So much closer together, or further apart.
const PINCH: f32 = 0.38;
/// No word from the touchpad for so long: whatever it was is over.
const GAP: u32 = 400;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Watching,
    /// Three fingers lie still, ready to slide.
    Resting,
    /// True: to the side.
    Sliding(bool, i32),
    /// Nothing more until all fingers are up.
    Done,
}

/// Follows the fingers from the first one down to the last one up.
#[derive(Clone, Debug, Default)]
pub struct Watcher {
    from: Vec<Finger>,
    most: usize,
    began: u32,
    /// When the number of fingers last changed.
    since: u32,
    last: u32,
    moved: bool,
    phase: Phase,
    down: bool,
}

fn middle(f: &[Finger]) -> (f32, f32) {
    let n = f.len().max(1) as f32;
    (f.iter().map(|f| f.x).sum::<f32>() / n, f.iter().map(|f| f.y).sum::<f32>() / n)
}
fn spread(f: &[Finger]) -> f32 {
    let (x, y) = middle(f);
    f.iter().map(|f| (f.x - x).hypot(f.y - y)).sum::<f32>() / f.len().max(1) as f32
}

impl Watcher {
    /// All fingers that are down now; none once the last one is up. `at` is in milliseconds and may wrap around.
    pub fn see(&mut self, fingers: &[Finger], at: u32, c: &GestureConfig) -> Option<Event> {
        if self.down && at.wrapping_sub(self.last) > GAP {
            *self = Self::default();
        }
        self.last = at;
        let now: Vec<Finger> = fingers.iter().copied().filter(|f| f.sure).collect();
        if fingers.is_empty() {
            let was = std::mem::take(self);
            let tap = was.down && was.phase == Phase::Watching && !was.moved && (3..=4).contains(&was.most) && at.wrapping_sub(was.began) <= c.tap;
            return tap.then_some(Event::Did(Gesture::Tap(was.most as u8)));
        }
        if !self.down {
            *self = Self { down: true, began: at, since: at, last: at, ..Self::default() };
        }
        // A palm beside the fingers, or a whole hand, means nothing.
        if fingers.len() > 4 || now.len() < fingers.len() && now.len() != 3 && now.len() != 4 {
            self.phase = Phase::Done;
        }
        if self.phase == Phase::Done {
            return None;
        }
        let same = now.len() == self.from.len() && now.iter().all(|f| self.from.iter().any(|o| o.id == f.id));
        if !same {
            // One more finger starts it over. One less: they are on their way up, and only a tap can come of it.
            if now.len() < self.most {
                if self.phase != Phase::Watching {
                    self.phase = Phase::Done;
                }
                return None;
            }
            // In the middle of sliding, one more finger came there by accident.
            if self.phase != Phase::Watching {
                self.phase = Phase::Done;
                return None;
            }
            self.most = now.len();
            (self.from, self.since) = (now, at);
            return None;
        }
        let pairs: Vec<(Finger, Finger)> = now.iter().filter_map(|f| self.from.iter().find(|o| o.id == f.id).map(|o| (*o, *f))).collect();
        let n = pairs.len() as f32;
        let (dx, dy) = (pairs.iter().map(|(o, f)| f.x - o.x).sum::<f32>() / n, pairs.iter().map(|(o, f)| f.y - o.y).sum::<f32>() / n);
        let furthest = pairs.iter().map(|(o, f)| (f.x - o.x).hypot(f.y - o.y)).fold(0.0, f32::max);
        self.moved |= furthest > STILL;
        if let Phase::Sliding(side, done) = self.phase {
            let steps = ((if side { dx } else { -dy }) / STEP) as i32;
            self.phase = Phase::Sliding(side, steps);
            return (steps != done).then_some(if side { Event::Sound(steps - done) } else { Event::Light(steps - done) });
        }
        if !(3..=4).contains(&now.len()) {
            return None;
        }
        if self.phase == Phase::Resting {
            if dx.hypot(dy) >= STILL {
                // The way it goes first decides which of the two it is.
                self.phase = Phase::Sliding(dx.abs() >= dy.abs(), 0);
                self.from = now;
            }
            return None;
        }
        if c.slide && now.len() == 3 && !self.moved && at.wrapping_sub(self.since) >= REST {
            self.phase = Phase::Resting;
            self.from = now;
            return None;
        }
        let (was, is) = (spread(&self.from), spread(&now));
        let way = dx.hypot(dy);
        if now.len() == 3 && was > 1.0 && way < c.distance * 0.7 && (is - was).abs() >= (was * PINCH).max(c.distance * 0.3) {
            self.phase = Phase::Done;
            return Some(Event::Did(if is < was { Gesture::PinchIn } else { Gesture::PinchOut }));
        }
        // All of them have to go along, not only most of them.
        let together = pairs.iter().all(|(o, f)| if dx.abs() >= dy.abs() { (f.x - o.x) * dx > 0.0 } else { (f.y - o.y) * dy > 0.0 });
        if way < c.distance || !together || dx.abs().max(dy.abs()) < 1.4 * dx.abs().min(dy.abs()) {
            return None;
        }
        self.phase = Phase::Done;
        let (dx, dy) = if c.reversed { (-dx, -dy) } else { (dx, dy) };
        let dir = if dx.abs() >= dy.abs() { [Dir::Left, Dir::Right][(dx > 0.0) as usize] } else { [Dir::Up, Dir::Down][(dy > 0.0) as usize] };
        Some(Event::Did(Gesture::Swipe(now.len() as u8, dir)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Dir::*;
    fn hand(n: u32, x: f32, y: f32, wide: f32) -> Vec<Finger> {
        (0..n).map(|i| Finger { id: i, x: x + (i as f32 - (n - 1) as f32 / 2.0) * wide, y: y + (i % 2) as f32 * 4.0, sure: true }).collect()
    }
    /// From one place to another in so many milliseconds, one look every 8, then up.
    fn go(w: &mut Watcher, c: &GestureConfig, n: u32, (x, y): (f32, f32), wide: (f32, f32), ms: u32, t: &mut u32) -> Vec<Event> {
        let mut out = vec![];
        let steps = ms / 8;
        for i in 0..=steps {
            let p = i as f32 / steps.max(1) as f32;
            out.extend(w.see(&hand(n, 50.0 + x * p, 30.0 + y * p, wide.0 + (wide.1 - wide.0) * p), *t, c));
            *t = t.wrapping_add(8);
        }
        out.extend(w.see(&[], *t, c));
        *t = t.wrapping_add(8);
        out
    }
    #[test]
    fn swipes_taps_and_pinches_are_told_apart() {
        let (mut w, c, mut t) = (Watcher::default(), GestureConfig::default(), u32::MAX - 500);
        let w18 = (18.0, 18.0);
        for (n, to, want) in [(3, (-20.0, 2.0), Left), (3, (20.0, -3.0), Right), (4, (1.0, -20.0), Up), (4, (0.0, 20.0), Down)] {
            assert_eq!(go(&mut w, &c, n, to, w18, 160, &mut t), vec![Event::Did(Gesture::Swipe(n as u8, want))]);
        }
        let back = GestureConfig { reversed: true, ..c.clone() };
        assert_eq!(go(&mut w, &back, 3, (-20.0, 0.0), w18, 160, &mut t), vec![Event::Did(Gesture::Swipe(3, Right))]);
        assert_eq!(go(&mut w, &c, 3, (0.5, 0.0), w18, 80, &mut t), vec![Event::Did(Gesture::Tap(3))]);
        assert_eq!(go(&mut w, &c, 4, (0.0, 0.5), w18, 80, &mut t), vec![Event::Did(Gesture::Tap(4))]);
        assert_eq!(go(&mut w, &c, 3, (0.0, 0.0), (24.0, 10.0), 200, &mut t), vec![Event::Did(Gesture::PinchIn)]);
        assert_eq!(go(&mut w, &c, 3, (0.0, 0.0), (14.0, 30.0), 200, &mut t), vec![Event::Did(Gesture::PinchOut)]);
        // Too slow for a tap, too short for a swipe, askew, or with one or two fingers: nothing.
        assert!(go(&mut w, &c, 3, (0.5, 0.0), w18, 400, &mut t).is_empty());
        assert!(go(&mut w, &c, 3, (8.0, 0.0), w18, 100, &mut t).is_empty());
        assert!(go(&mut w, &c, 3, (16.0, 15.0), w18, 100, &mut t).is_empty());
        for n in [1, 2, 5] {
            assert!(go(&mut w, &c, n, (30.0, 0.0), w18, 100, &mut t).is_empty());
            assert!(go(&mut w, &c, n, (0.0, 0.0), w18, 60, &mut t).is_empty());
        }
    }
    #[test]
    fn fingers_land_and_leave_one_after_another() {
        let (mut w, c) = (Watcher::default(), GestureConfig::default());
        // The fourth comes 20 ms after the others, which have moved a little by then.
        assert_eq!(w.see(&hand(3, 50.0, 30.0, 18.0), 0, &c), None);
        assert_eq!(w.see(&hand(3, 52.0, 30.0, 18.0), 20, &c), None);
        let mut got = vec![];
        for i in 0..20 {
            got.extend(w.see(&hand(4, 52.0 + i as f32, 30.0, 18.0), 28 + i * 8, &c));
        }
        got.extend(w.see(&hand(3, 72.0, 30.0, 18.0), 200, &c));
        got.extend(w.see(&[], 208, &c));
        assert_eq!(got, vec![Event::Did(Gesture::Swipe(4, Right))]);
        // A tap does not lift all at once either.
        w.see(&hand(3, 50.0, 30.0, 18.0), 300, &c);
        w.see(&hand(2, 50.0, 30.0, 18.0), 350, &c);
        assert_eq!(w.see(&[], 360, &c), Some(Event::Did(Gesture::Tap(3))));
        // A palm with them.
        let mut with = hand(3, 50.0, 30.0, 18.0);
        with[2].sure = false;
        w.see(&with, 400, &c);
        assert_eq!(w.see(&hand(3, 80.0, 30.0, 18.0), 420, &c), None);
        // It went silent in the middle of it, so what comes next is something new.
        assert_eq!(w.see(&hand(3, 50.0, 30.0, 18.0), 2000, &c), None);
        assert_eq!(w.see(&[], 2050, &c), Some(Event::Did(Gesture::Tap(3))));
    }
    #[test]
    fn a_fourth_finger_does_not_turn_the_volume_back() {
        let c = GestureConfig { slide: true, ..Default::default() };
        let (mut w, mut t) = (Watcher::default(), 0);
        let mut sum = 0;
        let mut see = |f: &[Finger], t: &mut u32| {
            if let Some(Event::Sound(n)) = w.see(f, *t, &c) {
                sum += n;
            }
            *t += 8;
            sum
        };
        for _ in 0..40 {
            see(&hand(3, 50.0, 30.0, 18.0), &mut t);
        }
        for i in 0..=30 {
            see(&hand(3, 50.0 + i as f32, 30.0, 18.0), &mut t);
        }
        let before = see(&hand(3, 80.0, 30.0, 18.0), &mut t);
        assert!(before > 3);
        for _ in 0..10 {
            assert_eq!(see(&hand(4, 80.0, 30.0, 18.0), &mut t), before);
        }
    }
    #[test]
    fn three_resting_fingers_slide() {
        let c = GestureConfig { slide: true, ..Default::default() };
        let run = |x: f32, y: f32| {
            let (mut w, mut t, mut sum) = (Watcher::default(), 0, vec![]);
            for _ in 0..40 {
                sum.extend(w.see(&hand(3, 50.0, 30.0, 18.0), t, &c));
                t += 8;
            }
            for i in 0..=30 {
                let p = i as f32 / 30.0;
                sum.extend(w.see(&hand(3, 50.0 + x * p, 30.0 + y * p, 18.0), t, &c));
                t += 8;
            }
            sum.extend(w.see(&[], t, &c));
            sum
        };
        let total = |v: Vec<Event>| {
            v.iter().fold((0, 0), |a, e| match e {
                Event::Sound(n) => (a.0 + n, a.1),
                Event::Light(n) => (a.0, a.1 + n),
                _ => (100, 100),
            })
        };
        assert_eq!(total(run(36.0, 1.0)), (10, 0));
        assert_eq!(total(run(-36.0, 1.0)), (-10, 0));
        // Up is brighter.
        assert_eq!(total(run(0.0, -36.0)), (0, 10));
        // Without a rest it is still a swipe.
        let (mut w, mut t) = (Watcher::default(), 0);
        assert_eq!(go(&mut w, &c, 3, (-20.0, 0.0), (18.0, 18.0), 160, &mut t), vec![Event::Did(Gesture::Swipe(3, Left))]);
    }
    #[test]
    fn what_was_chosen_is_kept() {
        for g in Gesture::ALL {
            assert!(Gesture::ALL.iter().filter(|o| o.id() == g.id()).count() == 1);
        }
        for (d, _) in Deed::LIST {
            assert_eq!(Deed::parse(&d.id()), Some(*d));
        }
        let mut c = GestureConfig::default();
        let w = Combo::parse("ctrl+w").unwrap();
        c.deeds.put(Gesture::Tap(4), Deed::Keys(w));
        c.deeds.put(Gesture::PinchIn, Deed::Nothing);
        c.deeds.put(Gesture::Tap(3), Gesture::Tap(3).usual());
        let text = toml::to_string(&c).unwrap();
        assert!(text.contains("keys:ctrl+w") && !text.contains("3-tap"), "{text}");
        assert_eq!(toml::from_str::<GestureConfig>(&text).unwrap(), c);
        let odd: GestureConfig = toml::from_str("distance = nan\ntap = 9\n[deeds]\n4-tap = \"fly\"\n9-up = \"mute\"\n3-up = \"keys:win+l\"").unwrap();
        assert!(odd.deeds.is_usual());
        assert_eq!((odd.clone().sane().distance, odd.sane().tap), (14.0, 100));
    }
}
