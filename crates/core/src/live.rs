//! Films on the desktop: which one plays on which screen, how it is framed, and when it rests.
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Every ending here was played with the player that comes with Smoove.
pub const FILMS: [&str; 16] = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "mts", "ogv", "gif", "3gp"];
/// Pictures Windows can always show, and those that need a decoder it may not have.
pub const PICTURES: [&str; 7] = ["jpg", "jpeg", "jfif", "png", "bmp", "tif", "tiff"];
pub const MAYBE_PICTURES: [&str; 5] = ["webp", "jxl", "heic", "heif", "avif"];
pub const SPEEDS: [f32; 5] = [0.5, 0.75, 1.0, 1.5, 2.0];
pub const LARGEST_ZOOM: f32 = 2.5;

fn ending(path: &str) -> String {
    Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
pub fn is_film(path: &str) -> bool {
    FILMS.contains(&ending(path).as_str())
}
/// A WebP can be either; `head` is how the file begins.
pub fn webp_moves(head: &[u8]) -> bool {
    head.len() > 20 && &head[..4] == b"RIFF" && &head[8..16] == b"WEBPVP8X" && head[20] & 2 != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fit {
    /// Covers the screen; what does not fit is cut off.
    #[default]
    Fill,
    /// All of it can be seen, with black beside it.
    Whole,
    Stretch,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum On {
    /// The same on every screen.
    #[default]
    All,
    /// One film across all of them.
    Span,
    /// By the name Windows has for it.
    Screen(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Film {
    pub path: String,
    pub on: On,
    pub fit: Fit,
    /// 1 to 2.5.
    pub zoom: f32,
    /// -1 shows the left or upper end of what does not fit, 1 the other.
    pub x: f32,
    pub y: f32,
    pub speed: f32,
    pub volume: f32,
    pub muted: bool,
    /// Begins again when it is over; otherwise the next one of the folder follows.
    pub again: bool,
    /// Paused by hand.
    pub stopped: bool,
}
impl Default for Film {
    fn default() -> Self {
        Self { path: String::new(), on: On::All, fit: Fit::Fill, zoom: 1.0, x: 0.0, y: 0.0, speed: 1.0, volume: 0.5, muted: true, again: true, stopped: false }
    }
}
impl Film {
    fn repair(&mut self) {
        let keep = |v: f32, low: f32, high: f32, or: f32| if v.is_finite() { v.clamp(low, high) } else { or };
        self.zoom = keep(self.zoom, 1.0, LARGEST_ZOOM, 1.0);
        (self.x, self.y) = (keep(self.x, -1.0, 1.0, 0.0), keep(self.y, -1.0, 1.0, 0.0));
        self.speed = keep(self.speed, SPEEDS[0], SPEEDS[4], 1.0);
        self.volume = keep(self.volume, 0.0, 1.0, 0.5);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallCfg {
    /// Empty: `Pictures\Wallpapers`, what is next to the current picture, and what comes with Windows.
    pub folder: String,
    pub films: Vec<Film>,
}
impl WallCfg {
    pub fn repair(&mut self) {
        self.films.retain(|f| !f.path.trim().is_empty());
        self.films.iter_mut().for_each(Film::repair);
        // One film for each screen, and nothing beside one that is on all of them.
        if let Some(i) = self.films.iter().position(|f| !matches!(f.on, On::Screen(_))) {
            self.films = vec![self.films.swap_remove(i)];
        }
        let mut seen = std::collections::HashSet::new();
        self.films.retain(|f| !matches!(&f.on, On::Screen(s) if !seen.insert(s.clone())));
    }
    /// The one that is to be seen on a screen.
    pub fn at(&self, screen: &str) -> Option<usize> {
        self.films.iter().position(|f| !matches!(&f.on, On::Screen(s) if s != screen))
    }
    /// Put a film up. The other screens keep what they have. `screens`: the names of all.
    pub fn put(&mut self, film: Film, screens: &[String]) {
        let On::Screen(here) = &film.on else {
            self.films = vec![film];
            return;
        };
        self.clear(here, screens);
        self.films.push(film);
    }
    /// Take the film off one screen.
    pub fn clear(&mut self, screen: &str, screens: &[String]) {
        let Some(i) = self.at(screen) else { return };
        let old = self.films.remove(i);
        // One film across all screens cannot lose a part of itself.
        if old.on == On::All {
            self.films.extend(screens.iter().filter(|s| *s != screen).map(|s| Film { on: On::Screen(s.clone()), ..old.clone() }));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Something covers the desktop there.
    pub hidden: bool,
}
/// What the player has to show. The key stays the same for a place, whatever plays in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Show {
    pub key: String,
    pub film: Film,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub paused: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    No,
    /// The computer is locked, or its battery has to last.
    Pause,
    /// A game needs the memory of the graphics card more than a film behind it.
    Game,
}
/// What is to be seen now.
pub fn scene(cfg: &WallCfg, screens: &[Screen], rest: Rest) -> Vec<Show> {
    let (free, rest) = (rest == Rest::Game, rest != Rest::No);
    let mut out: Vec<Show> = vec![];
    if let Some(f) = cfg.films.iter().find(|f| f.on == On::Span).filter(|_| !screens.is_empty()) {
        let (x, y) = (screens.iter().map(|s| s.x).min().unwrap_or(0), screens.iter().map(|s| s.y).min().unwrap_or(0));
        let (r, b) = (screens.iter().map(|s| s.x + s.w).max().unwrap_or(0), screens.iter().map(|s| s.y + s.h).max().unwrap_or(0));
        let hidden = screens.iter().all(|s| s.hidden);
        if free && hidden {
            return vec![];
        }
        let paused = rest || f.stopped || hidden;
        return vec![Show { key: "*".into(), film: f.clone(), x, y, w: r - x, h: b - y, paused }];
    }
    for s in screens {
        let Some(f) = cfg.at(&s.name).map(|i| &cfg.films[i]).filter(|_| !(free && s.hidden)) else { continue };
        let mut film = f.clone();
        // The same film on several screens is heard once.
        film.muted |= out.iter().any(|o| o.film.on == film.on);
        out.push(Show { key: s.name.clone(), paused: rest || film.stopped || s.hidden, film, x: s.x, y: s.y, w: s.w, h: s.h });
    }
    out
}

/// What can be played once and seen in several places. Each has a picture of its own, but moves and is heard as one.
pub fn together(shows: &[Show]) -> Vec<Vec<Show>> {
    let mut out: Vec<Vec<Show>> = vec![];
    for s in shows {
        let f = &s.film;
        // Two that each go on with the next film by themselves would come apart at the end.
        let same = |o: &&mut Vec<Show>| {
            let g = &o[0].film;
            (&g.path, g.speed, g.again, g.stopped) == (&f.path, f.speed, f.again, f.stopped) && (f.again || g.on == f.on)
        };
        match out.iter_mut().find(same) {
            Some(o) => o.push(s.clone()),
            None => out.push(vec![s.clone()]),
        }
    }
    out
}
/// What the player of such a group is told: it is heard when one of them is, and rests when all do.
pub fn as_one(shows: &[Show]) -> (Film, bool) {
    // One that rests, because something covers it, is not heard: then the others decide.
    let goes = |s: &&Show| !s.paused;
    let heard = shows.iter().filter(goes).find(|s| !s.film.muted).or(shows.iter().find(goes)).unwrap_or(&shows[0]);
    (heard.film.clone(), shows.iter().all(|s| s.paused))
}

/// How a film is played, in the words of mpv. All of it can change while it plays.
pub fn settings(f: &Film) -> Vec<(&'static str, String)> {
    let zoom = if f.fit == Fit::Stretch { 1.0 } else { f.zoom };
    vec![
        ("keepaspect", if f.fit == Fit::Stretch { "no" } else { "yes" }.into()),
        ("panscan", if f.fit == Fit::Fill { "1" } else { "0" }.into()),
        ("video-zoom", format!("{:.4}", zoom.log2())),
        ("video-align-x", format!("{:.3}", f.x)),
        ("video-align-y", format!("{:.3}", f.y)),
        ("speed", format!("{:.2}", f.speed)),
        // What nobody hears is not decoded, and has no line in the volume mixer.
        ("aid", if f.muted { "no" } else { "auto" }.into()),
        ("volume", format!("{:.0}", f.volume * 100.0)),
        ("loop-file", if f.again { "inf" } else { "no" }.into()),
    ]
}

/// Where the picture of a film lies on a screen, for showing it before it is chosen: x, y, width and height, with the
/// screen going from 0 to 1. The sums are those of mpv.
pub fn lies(f: &Film, film: (f32, f32), screen: (f32, f32)) -> (f32, f32, f32, f32) {
    if f.fit == Fit::Stretch || film.0 <= 0.0 || film.1 <= 0.0 {
        return (0.0, 0.0, 1.0, 1.0);
    }
    let (a, b) = (screen.0 / film.0, screen.1 / film.1);
    let k = if f.fit == Fit::Fill { a.max(b) } else { a.min(b) } * f.zoom;
    let (w, h) = (film.0 * k / screen.0, film.1 * k / screen.1);
    ((1.0 - w) * (f.x + 1.0) / 2.0, (1.0 - h) * (f.y + 1.0) / 2.0, w, h)
}

/// The film `step` places further in the list, going round.
pub fn beside<'a>(list: &'a [String], now: &str, step: isize) -> Option<&'a String> {
    let n = list.len() as isize;
    let i = list.iter().position(|p| p.eq_ignore_ascii_case(now)).map_or(if step < 0 { 0 } else { -1 }, |i| i as isize);
    (n > 0).then(|| &list[(i + step).rem_euclid(n) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        let s = |name: &str, x, w, h| Screen { name: name.into(), x, y: 0, w, h, hidden: false };
        vec![s("A", 0, 1920, 1080), s("B", -1080, 1080, 1920)]
    }
    fn film(path: &str, on: On) -> Film {
        Film { path: path.into(), on, ..Film::default() }
    }

    #[test]
    fn films_and_pictures_are_told_apart() {
        assert!(is_film(r"C:\a\b.MP4") && is_film("x.webm") && is_film("x.gif") && !is_film("x.webp") && !is_film("mp4") && !is_film("a.html"));
        let mut head = *b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0";
        assert!(webp_moves(&head));
        head[20] = 0x10;
        assert!(!webp_moves(&head) && !webp_moves(b"RIFF"));
    }
    #[test]
    fn every_screen_has_a_film_of_its_own() {
        let names = ["A".to_string(), "B".to_string()];
        let mut c = WallCfg::default();
        c.put(film("1", On::All), &names);
        c.put(film("2", On::Screen("B".into())), &names);
        let paths = |c: &WallCfg| names.iter().map(|n| c.at(n).map(|i| c.films[i].path.clone()).unwrap_or_default()).collect::<Vec<_>>();
        assert_eq!(paths(&c), ["1", "2"]);
        c.clear("A", &names);
        assert_eq!(paths(&c), ["", "2"]);
        c.put(film("3", On::Span), &names);
        assert_eq!(paths(&c), ["3", "3"]);
        c.clear("B", &names);
        assert!(c.films.is_empty());
    }
    #[test]
    fn a_film_rests_where_nobody_sees_it() {
        let mut s = screens();
        let mut c = WallCfg { films: vec![film("1", On::All)], ..Default::default() };
        c.films[0].muted = false;
        let at = |c: &WallCfg, s: &[Screen], rest: Rest| scene(c, s, rest).iter().map(|x| (x.key.clone(), x.paused, x.film.muted)).collect::<Vec<_>>();
        assert_eq!(at(&c, &s, Rest::No), [("A".into(), false, false), ("B".into(), false, true)]);
        s[0].hidden = true;
        assert_eq!(at(&c, &s, Rest::No), [("A".into(), true, false), ("B".into(), false, true)]);
        assert!(at(&c, &s, Rest::Pause).iter().all(|x| x.1) && at(&c, &s, Rest::Pause).len() == 2);
        assert_eq!(at(&c, &s, Rest::Game), [("B".into(), true, false)]);
        c.films[0].on = On::Span;
        let one = scene(&c, &s, Rest::No);
        assert_eq!((one.len(), one[0].paused, one[0].x, one[0].w, one[0].h), (1, false, -1080, 3000, 1920));
        s[1].hidden = true;
        assert!(scene(&c, &s, Rest::No)[0].paused && scene(&c, &s, Rest::Game).is_empty());
        assert!(scene(&c, &[], Rest::No).is_empty());
    }
    #[test]
    fn the_same_film_is_played_once() {
        let mut c = WallCfg { films: vec![film("1", On::Screen("A".into())), film("1", On::Screen("B".into()))], ..Default::default() };
        let groups = |c: &WallCfg| together(&scene(c, &screens(), Rest::No)).iter().map(|g| g.len()).collect::<Vec<_>>();
        // Another cut-out is no other film, and one of them can be heard.
        (c.films[1].zoom, c.films[1].fit, c.films[1].muted) = (2.0, Fit::Whole, false);
        assert_eq!(groups(&c), [2]);
        let mut all = scene(&c, &screens(), Rest::No);
        assert!(!as_one(&all).0.muted && !as_one(&all).1);
        all[0].paused = true;
        assert!(!as_one(&all).1);
        // What is covered is not heard either, as if it had a player of its own.
        (all[0].paused, all[1].paused) = (false, true);
        assert!(as_one(&all).0.muted && !as_one(&all).1);
        (all[0].paused, all[1].paused) = (true, false);
        all[1].paused = true;
        assert!(as_one(&all).1);
        for change in [|f: &mut Film| f.stopped = true, |f: &mut Film| f.speed = 2.0, |f: &mut Film| f.path = "2".into()] {
            let mut c = c.clone();
            change(&mut c.films[1]);
            assert_eq!(groups(&c), [1, 1]);
        }
        // Each looks for its own next film, unless it is one and the same setting.
        c.films.iter_mut().for_each(|f| f.again = false);
        assert_eq!(groups(&c), [1, 1]);
        c.films = vec![Film { again: false, ..film("1", On::All) }];
        assert_eq!(groups(&c), [2]);
    }
    #[test]
    fn what_was_written_by_hand_is_made_right() {
        let mut c: WallCfg = toml::from_str("[[films]]\npath=\"a\"\nzoom=9.0\nspeed=nan\non={screen=\"A\"}\n[[films]]\npath=\"b\"\non={screen=\"A\"}\n[[films]]\n").unwrap();
        c.repair();
        assert_eq!((c.films.len(), c.films[0].zoom, c.films[0].speed), (1, LARGEST_ZOOM, 1.0));
        let back: WallCfg = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        c.films.push(film("c", On::Span));
        c.repair();
        assert_eq!((c.films.len(), c.films[0].path.as_str()), (1, "c"));
    }
    #[test]
    fn the_picture_lies_as_it_will_be_played() {
        let mut f = film("a", On::All);
        // A wide film on a tall screen: the full height, and the middle of the width.
        let (x, y, w, h) = lies(&f, (1920.0, 1080.0), (1080.0, 1920.0));
        assert!((h - 1.0).abs() < 1e-4 && y.abs() < 1e-4 && w > 3.0 && (x + (w - 1.0) / 2.0).abs() < 1e-4);
        f.x = -1.0;
        assert!(lies(&f, (1920.0, 1080.0), (1080.0, 1920.0)).0.abs() < 1e-4);
        f.fit = Fit::Whole;
        assert!((lies(&f, (1920.0, 1080.0), (1080.0, 1920.0)).2 - 1.0).abs() < 1e-4);
        f.fit = Fit::Stretch;
        assert_eq!(lies(&f, (1920.0, 1080.0), (1080.0, 1920.0)), (0.0, 0.0, 1.0, 1.0));
    }
    #[test]
    fn the_list_goes_round() {
        let v = ["a", "b", "c"].map(String::from);
        let go = |now: &str, n| beside(&v, now, n).map(|s| s.as_str());
        assert_eq!((go("a", 1), go("C", 1), go("a", -1), go("gone", 1), go("gone", -1)), (Some("b"), Some("a"), Some("c"), Some("a"), Some("c")));
        assert_eq!(beside(&[], "a", 1), None);
    }
}
