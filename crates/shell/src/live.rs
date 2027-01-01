//! Films on the desktop: when they play, what follows, and what the buttons do.
use crate::acts::At;
use crate::app::App;
use crate::jobs;
use crate::overlay::Slot;
use crate::state::*;
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::live::{scene, Film, Fit, On, Rest, Screen, Show};
use smooth_core::Rect;
use smooth_platform::live::{Ask, Live, News};
use smooth_platform::{util, wins};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// What the buttons of a film do.
#[derive(Clone, Debug, PartialEq)]
pub enum Reel {
    Play,
    /// Seconds.
    Step(i32),
    /// Another one of the folder, so many places further.
    Beside(isize),
    Mute,
    Again,
    Fit(Fit),
    On(On),
    Speed(f32),
    /// Look at a film of the list before it is put up.
    Choose(String),
    /// Change the one that plays.
    Edit,
    Back,
    Put,
    Stop,
    Folder,
    NoFolder,
}
impl Reel {
    /// A menu stays open for these: one often wants them several times.
    pub fn stays(&self) -> bool {
        matches!(self, Reel::Play | Reel::Step(_) | Reel::Beside(_) | Reel::Mute | Reel::Fit(_))
    }
}
/// Which film the panel is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    New(Film),
    /// The one that plays there. What is changed can be seen at once.
    Running(On),
}
/// What the panel and the menu know about the films.
#[derive(Default)]
pub struct Films {
    /// Those of the list that move.
    pub moving: HashSet<String>,
    pub edit: Option<Edit>,
    /// The screen the menu is open on.
    pub menu_on: isize,
    /// Seconds: where each place is, and how long its film is.
    pub at: HashMap<String, (f64, f64)>,
    pub screens: Vec<(isize, Screen)>,
    /// The places that wait until somebody can see them again.
    pub resting: HashSet<String>,
    /// They could not be played.
    pub bad: HashSet<String>,
}
impl State {
    /// The film somebody at this screen means: the one there, or else any.
    pub fn film_index(&self, monitor: isize) -> Option<usize> {
        let w = &self.cfg.wallpaper;
        let here = self.films.screens.iter().find(|s| s.0 == monitor).and_then(|s| w.at(&s.1.name));
        here.or((!w.films.is_empty()).then_some(0))
    }
    pub fn film(&self, monitor: isize) -> Option<&Film> {
        self.film_index(monitor).map(|i| &self.cfg.wallpaper.films[i])
    }
    /// The film the panel is about, and whether it plays already.
    pub fn film_edit(&self) -> Option<(&Film, bool)> {
        match self.films.edit.as_ref()? {
            Edit::New(f) => Some((f, false)),
            Edit::Running(on) => self.cfg.wallpaper.films.iter().find(|f| f.on == *on).map(|f| (f, true)),
        }
    }
    /// The places a film plays in.
    pub fn film_keys(&self, f: &Film) -> Vec<String> {
        match &f.on {
            On::Span => vec!["*".into()],
            On::Screen(s) => vec![s.clone()],
            On::All => self.films.screens.iter().map(|s| s.1.name.clone()).collect(),
        }
    }
    /// Why a film that should play does not.
    pub fn film_rests(&self, f: &Film) -> Option<&'static str> {
        let keys = self.film_keys(f);
        if self.films.bad.contains(&f.path) {
            return Some(tr("This video cannot be played"));
        }
        if f.stopped || keys.is_empty() || !keys.iter().all(|k| self.films.resting.contains(k)) {
            return None;
        }
        Some(if self.playing {
            tr("Waits until the game is over")
        } else if self.battery.as_ref().is_some_and(|b| b.saver) {
            tr("Waits while the battery saver is on")
        } else {
            tr("Waits until the desktop can be seen")
        })
    }
}

/// The player and what it was told.
#[derive(Default)]
pub struct Reels {
    live: Option<Live>,
    shown: Vec<Show>,
    watched: bool,
    /// How often it has ended by itself lately.
    falls: u32,
    fell: Option<Instant>,
    /// It does not work here; nothing more is tried until somebody chooses a film.
    off: bool,
}

/// Is so little of a screen left that nobody looks at the desktop? `tops`: the windows on it.
pub fn hides(screen: Rect, tops: &[Rect]) -> bool {
    const N: (usize, usize) = (16, 10);
    !tops.is_empty()
        && (0..N.0 * N.1).all(|i| {
            let (x, y) = (screen.x + screen.w * ((i % N.0) as f32 + 0.5) / N.0 as f32, screen.y + screen.h * ((i / N.0) as f32 + 0.5) / N.1 as f32);
            tops.iter().any(|t| t.contains(x, y))
        })
}

impl App {
    /// Tell the player what is to be seen now. Cheap when nothing has changed.
    pub fn sync_films(&mut self) {
        let any = !self.st.cfg.wallpaper.films.is_empty();
        // A check can say that nothing covers its desktop, whatever the windows of the person at the computer do.
        let bare = self.run.hands_off && std::env::var_os("SMOOVE_TEST_BARE").is_some();
        let mut screens = vec![];
        for s in &self.screens {
            let m = &s.m;
            let hidden = any
                && !bare
                && (self.covered.contains(&m.id) || {
                    let tops: Vec<Rect> = self.st.wins.iter().filter(|w| !w.minimized && w.monitor == m.id).filter_map(|w| wins::frame_info(w.hwnd)).map(|f| f.0).collect();
                    hides(smooth_core::rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), &tops)
                });
            screens.push((m.id, Screen { name: m.name.clone(), x: m.x, y: m.y, w: m.w, h: m.h, hidden }));
        }
        let rest = if self.game {
            Rest::Game
        } else if !self.visible || self.st.battery.as_ref().is_some_and(|b| b.saver) {
            Rest::Pause
        } else {
            Rest::No
        };
        let only: Vec<Screen> = screens.iter().map(|s| s.1.clone()).collect();
        self.st.films.screens = screens;
        // Automatic checks leave the desktop alone, unless they bring one of their own.
        let may = !self.run.hands_off || std::env::var_os("SMOOVE_TEST_DESKTOP").is_some();
        let mut want = if may && !self.reels.off { scene(&self.st.cfg.wallpaper, &only, rest) } else { vec![] };
        want.retain(|s| !self.st.films.bad.contains(&s.film.path));
        let resting: HashSet<String> =
            if rest == Rest::Game { only.iter().map(|s| s.name.clone()).chain(["*".into()]).collect() } else { want.iter().filter(|s| s.paused).map(|s| s.key.clone()).collect() };
        if resting != self.st.films.resting {
            self.st.films.resting = resting;
            self.dirty |= topic::WALL;
        }
        if !any || !may {
            self.reels.live = None;
            self.reels.shown.clear();
            self.reels.watched = false;
            return;
        }
        // During a game it stays, without any film: it knows where they were.
        if want.is_empty() && self.reels.live.is_none() {
            return;
        }
        if self.reels.live.is_none() {
            match Live::start(self.link.post(jobs::Msg::Film)) {
                Ok(l) => self.reels.live = Some(l),
                Err(e) => return self.films_off(&e.to_string()),
            }
            self.reels.shown.clear();
            self.reels.watched = false;
        }
        let watch = self.visible && matches!(self.panel(), Some(What::Widget(Island::Wallpaper)));
        let r = &mut self.reels;
        if want != r.shown {
            if let Some(l) = &mut r.live {
                l.ask(&Ask::Scene(want.clone()));
            }
            r.shown = want;
        }
        if watch != r.watched {
            if let Some(l) = &mut r.live {
                l.ask(&Ask::Watch(watch));
            }
            r.watched = watch;
        }
    }
    fn films_off(&mut self, why: &str) {
        self.reels = Reels { off: true, ..Default::default() };
        self.say(tr("Live wallpapers do not work here"), why);
    }
    /// The player has something to say.
    pub fn film_news(&mut self, n: News) {
        match n {
            News::At { key, pos, len } => {
                self.st.films.at.insert(key, (pos, len));
                if self.reels.watched {
                    self.dirty |= topic::WALL;
                }
            }
            News::Over(key) => {
                let Some(f) = self.st.cfg.wallpaper.films.iter().find(|f| !f.again && self.st.film_keys(f).contains(&key)).cloned() else { return };
                // The same film on several screens is over on all of them.
                if self.reels.shown.iter().find(|s| s.film.on == f.on).is_some_and(|s| s.key == key) {
                    jobs::film_beside(&self.link, self.st.cfg.wallpaper.folder.clone(), f.path, 1, f.on);
                }
            }
            News::Bad { path, .. } => {
                if self.st.films.bad.insert(path.clone()) {
                    self.say(tr("This video cannot be played"), &util::file_stem(&path));
                }
                self.sync_films();
            }
            News::Cannot(why) => self.films_off(&why),
            News::Gone => {
                let r = &mut self.reels;
                if r.fell.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
                    r.falls = 0;
                }
                (r.fell, r.falls, r.live) = (Some(Instant::now()), r.falls + 1, None);
                r.shown.clear();
                if r.falls > 3 {
                    return self.films_off(tr("The player has ended several times."));
                }
                self.sync_films();
            }
        }
    }
    fn film_ask(&mut self, f: &Film, ask: impl Fn(String) -> Ask) {
        for k in self.st.film_keys(f) {
            if let Some(l) = &mut self.reels.live {
                l.ask(&ask(k));
            }
        }
    }
    fn screen_names(&self) -> Vec<String> {
        self.st.films.screens.iter().map(|s| s.1.name.clone()).collect()
    }
    /// Change the film the panel is about, or the one that plays. `panel`: not from a menu.
    fn film_change(&mut self, monitor: isize, panel: bool, f: impl FnOnce(&mut Film)) {
        if let (true, Some(Edit::New(d))) = (panel, &mut self.st.films.edit) {
            f(d);
            self.dirty |= topic::WALL;
            return;
        }
        let w = &self.st.cfg.wallpaper;
        let i = match &self.st.films.edit {
            Some(Edit::Running(on)) if panel => w.films.iter().position(|x| x.on == *on),
            _ => self.st.film_index(monitor),
        };
        let Some(i) = i else { return };
        let (old, mut new) = (w.films[i].clone(), w.films[i].clone());
        f(&mut new);
        if matches!(&self.st.films.edit, Some(Edit::Running(on)) if *on == old.on) {
            self.st.films.edit = Some(Edit::Running(new.on.clone()));
        }
        let names = self.screen_names();
        self.set(move |c| {
            if new.on == old.on {
                c.wallpaper.films[i] = new;
            } else {
                // It moves, and leaves nothing behind.
                c.wallpaper.films.remove(i);
                c.wallpaper.put(new, &names);
            }
        });
        self.dirty |= topic::WALL | topic::VIEW;
    }
    pub fn film_put(&mut self, f: Film) {
        self.st.films.bad.remove(&f.path);
        (self.reels.off, self.reels.falls) = (false, 0);
        let names = self.screen_names();
        self.set(move |c| c.wallpaper.put(f, &names));
        self.sync_films();
        self.dirty |= topic::WALL | topic::VIEW;
    }
    /// A picture or a film for this screen, with what was set for the one before it.
    pub fn wall_pick(&mut self, monitor: isize, path: String, film: bool) {
        if film {
            let was = self.st.film(monitor).cloned().unwrap_or_default();
            self.film_put(Film { path, stopped: false, ..was });
            return;
        }
        if self.run.hands_off {
            return;
        }
        let here = self.st.films.screens.iter().find(|s| s.0 == monitor).map(|s| s.1.name.clone()).unwrap_or_default();
        self.set(|c| {
            if let Some(i) = c.wallpaper.at(&here) {
                c.wallpaper.films.remove(i);
            }
        });
        jobs::set_wallpaper(&self.link, path, self.st.cfg.wallpaper.folder.clone());
    }
    pub fn next_wall(&mut self, monitor: isize) {
        let now = self.st.film(monitor).map(|f| f.path.clone());
        jobs::next_wall(&self.link, self.st.cfg.wallpaper.folder.clone(), now, monitor);
    }
    /// The film that follows was found.
    pub fn film_follows(&mut self, on: On, path: String) {
        let Some(i) = self.st.cfg.wallpaper.films.iter().position(|f| f.on == on) else { return };
        if self.st.cfg.wallpaper.films[i].path == path {
            // There is no other: once more.
            let f = self.st.cfg.wallpaper.films[i].clone();
            return self.film_ask(&f, |k| Ask::To(k, 0.0));
        }
        self.st.films.bad.remove(&path);
        self.set(move |c| {
            (c.wallpaper.films[i].path, c.wallpaper.films[i].stopped) = (path, false);
        });
    }
    pub fn wall_folder(&mut self, to: Option<String>, back: Option<isize>) {
        if let Some(d) = to {
            self.set(|c| c.wallpaper.folder = d);
        }
        if let Some(m) = back {
            self.open(What::Widget(Island::Wallpaper), Some(m), None);
        }
    }
    pub fn reel(&mut self, r: Reel, at: At) {
        let m = at.monitor;
        let panel = at.slot != Slot::Menu;
        match r {
            Reel::Play => self.film_change(m, panel, |f| f.stopped ^= true),
            Reel::Mute => self.film_change(m, panel, |f| f.muted ^= true),
            Reel::Again => self.film_change(m, panel, |f| f.again ^= true),
            Reel::Fit(x) => self.film_change(m, panel, |f| f.fit = x),
            Reel::On(x) => self.film_change(m, panel, |f| f.on = x),
            Reel::Speed(x) => self.film_change(m, panel, |f| f.speed = x),
            Reel::Step(by) => {
                if let Some(f) = self.st.film(m).cloned() {
                    self.film_ask(&f, |k| Ask::Step(k, by as f64));
                }
            }
            Reel::Beside(n) => {
                if let Some(f) = self.st.film(m).cloned() {
                    jobs::film_beside(&self.link, self.st.cfg.wallpaper.folder.clone(), f.path, n, f.on);
                }
            }
            Reel::Choose(path) => {
                let runs = self.st.cfg.wallpaper.films.iter().find(|f| f.path == path).map(|f| f.on.clone());
                self.st.films.edit = Some(runs.map_or_else(|| Edit::New(Film { path, ..Default::default() }), Edit::Running));
                self.dirty |= topic::WALL;
            }
            Reel::Edit => {
                let Some(on) = self.st.film(m).map(|f| f.on.clone()) else { return };
                if self.panel() != Some(&What::Widget(Island::Wallpaper)) {
                    self.open(What::Widget(Island::Wallpaper), Some(m), None);
                }
                self.st.films.edit = Some(Edit::Running(on));
                self.dirty |= topic::WALL;
            }
            Reel::Back => {
                self.st.films.edit = None;
                self.dirty |= topic::WALL;
            }
            Reel::Put => {
                if let Some(Edit::New(f)) = self.st.films.edit.take() {
                    self.film_put(f);
                }
            }
            Reel::Stop => {
                let w = &self.st.cfg.wallpaper;
                let i = match &self.st.films.edit {
                    Some(Edit::Running(on)) if panel => w.films.iter().position(|x| x.on == *on),
                    _ => self.st.film_index(m),
                };
                self.st.films.edit = None;
                if let Some(i) = i {
                    self.set(|c| drop(c.wallpaper.films.remove(i)));
                }
                self.dirty |= topic::WALL | topic::VIEW;
            }
            Reel::Folder => {
                let back = (!panel || self.panel() == Some(&What::Widget(Island::Wallpaper))).then_some(m);
                jobs::pick_wall_folder(&self.link, back);
            }
            Reel::NoFolder => self.set(|c| c.wallpaper.folder.clear()),
        }
    }
    pub fn film_slide(&mut self, s: &Slide, v: f32) {
        let m = self.shown.panel.as_ref().map_or(0, |p| p.monitor);
        match s {
            Slide::FilmSeek => {
                let Some(f) = self.st.film(m).cloned() else { return };
                for k in self.st.film_keys(&f) {
                    if let Some(a) = self.st.films.at.get_mut(&k) {
                        a.0 = a.1 * v as f64;
                    }
                }
                self.film_ask(&f, |k| Ask::To(k, v as f64));
                self.dirty |= topic::WALL;
            }
            Slide::FilmZoom => self.film_change(m, true, |f| f.zoom = from_zoom(v)),
            Slide::FilmX => self.film_change(m, true, |f| f.x = from_place(v)),
            Slide::FilmY => self.film_change(m, true, |f| f.y = from_place(v)),
            Slide::FilmVolume => self.film_change(m, true, |f| (f.volume, f.muted) = (v, v <= 0.001)),
            _ => {}
        }
    }
    /// After any change to the settings.
    pub fn walls_changed(&mut self, was: &smooth_core::live::WallCfg) {
        let now = &self.st.cfg.wallpaper;
        if was == now {
            return;
        }
        let paths = |w: &smooth_core::live::WallCfg| w.films.iter().map(|f| (f.path.clone(), f.on.clone())).collect::<Vec<_>>();
        let (folder, films) = (was.folder != now.folder, paths(was) != paths(now));
        self.sync_films();
        if folder {
            jobs::wallpapers(&self.link, self.st.cfg.wallpaper.folder.clone());
        }
        if films {
            // The pill and the colours follow what is on the desktop.
            self.wallpaper();
        }
        self.dirty |= topic::WALL;
    }
}

/// The sliders go from 0 to 1. The middle holds on to what is in the middle.
pub fn to_zoom(z: f32) -> f32 {
    (z - 1.0) / (smooth_core::live::LARGEST_ZOOM - 1.0)
}
fn from_zoom(v: f32) -> f32 {
    ((1.0 + v * (smooth_core::live::LARGEST_ZOOM - 1.0)) * 20.0).round() / 20.0
}
pub fn to_place(x: f32) -> f32 {
    (x + 1.0) / 2.0
}
fn from_place(v: f32) -> f32 {
    let x = v * 2.0 - 1.0;
    if x.abs() < 0.04 {
        0.0
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;

    #[test]
    fn a_desktop_is_hidden_when_windows_cover_it_together() {
        let s = rect(0.0, 0.0, 1920.0, 1080.0);
        let (left, right) = (rect(0.0, 0.0, 960.0, 1040.0), rect(960.0, 0.0, 960.0, 1040.0));
        assert!(hides(s, &[rect(0.0, 0.0, 1920.0, 1040.0)]) && hides(s, &[left, right]));
        assert!(!hides(s, &[left]) && !hides(s, &[]) && !hides(s, &[rect(200.0, 100.0, 1500.0, 900.0)]));
    }
    #[test]
    fn the_sliders_say_what_they_set() {
        for z in [1.0, 1.25, 2.5] {
            assert!((from_zoom(to_zoom(z)) - z).abs() < 1e-4);
        }
        assert_eq!((from_place(0.0), from_place(0.51), from_place(1.0), to_place(0.0)), (-1.0, 0.0, 1.0, 0.5));
    }
}
