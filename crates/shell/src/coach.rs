//! The introduction on the real bar, and the word about a quicker way for whoever often takes the long one.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::state::*;
use crate::views::features;
use crate::views::topic;
use crate::views::tour;
use smooth_core::config::{AlertPlace, Config, Island};
use smooth_core::habits::{Habit, Habits};
use smooth_core::i18n::tr;
use smooth_platform::{audio, util};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long the card of a page that is being tried waits.
const PATIENCE: Duration = Duration::from_secs(600);
/// Apps that were started within this time were started together.
const TOGETHER: Duration = Duration::from_secs(180);
/// A pill went and another one came: that was one change.
const SWAP: Duration = Duration::from_secs(60);
/// So many steps through the windows are a long way.
const STEPS: u32 = 6;

/// What is needed to notice a long way. The names in it are gone when Smoove ends.
#[derive(Default)]
pub struct Coach {
    pub habits: Habits,
    searched: HashMap<String, u8>,
    started: Vec<(String, Instant)>,
    gone: Option<Instant>,
    mixer: bool,
    pub steps: u32,
    /// What is to be said, and since when it waits.
    hint: Option<(Habit, Instant)>,
}

impl Coach {
    pub fn new(habits: Habits) -> Coach {
        Coach { habits, ..Default::default() }
    }
}

impl App {
    fn today(&self) -> i64 {
        util::local_now().div_euclid(86_400)
    }
    fn counts(&self) -> bool {
        self.st.cfg.general.suggest && self.st.privacy_known()
    }
    /// Something was done the long way.
    pub fn long(&mut self, h: Habit) {
        if !self.counts() {
            return;
        }
        let today = self.today();
        self.unsaved.habits = true;
        if self.coach.habits.long(h, today) {
            self.coach.hint = Some((h, Instant::now()));
            // After it, not in the middle of it.
            self.later(Tick::Hint, 3500);
        }
    }
    /// A feature was used, by the name of its page.
    pub fn way(&mut self, id: &str) {
        if let Some(h) = Habit::of(id).filter(|_| self.counts()) {
            self.unsaved.habits |= self.coach.habits.short(h);
        }
        let Some(t) = self.st.trying.as_mut().filter(|t| t.id == id && !t.done) else { return };
        t.done = true;
        let seq = t.seq;
        if let Some(t) = self.st.toasts.iter_mut().find(|t| t.seq == seq) {
            (t.note.title, t.note.body) = (tr("That is it!").into(), tr("This is how it works from now on.").into());
        }
        crate::uia::announce(self, tr("That is it!"));
        self.dirty |= topic::NOTES | topic::VIEW;
    }
    pub fn searched(&mut self, id: &str) {
        if self.st.pins().iter().any(|p| p == id) {
            return;
        }
        let n = self.coach.searched.entry(id.into()).or_default();
        *n = n.saturating_add(1);
        if *n > 1 {
            self.long(Habit::Pin);
        }
    }
    pub fn started(&mut self, id: &str) {
        let list = &mut self.coach.started;
        list.retain(|(i, at)| i != id && at.elapsed() < TOGETHER);
        list.push((id.into(), Instant::now()));
        if list.len() > 2 && self.st.spaces.is_empty() && !self.st.on_a_bar(Island::Spaces) {
            list.clear();
            self.long(Habit::Spaces);
        }
    }
    /// The mixer of Windows is a long way too.
    pub fn look_for_mixer(&mut self) {
        let on = self.st.wins.iter().any(|w| w.exe.len() > 10 && w.exe.to_ascii_lowercase().ends_with("\\sndvol.exe"));
        if on && !std::mem::replace(&mut self.coach.mixer, on) {
            self.long(Habit::Volume);
        }
        self.coach.mixer = on;
    }
    /// In the settings one pill was switched off and another one on.
    pub fn pills_changed(&mut self, was: &Config, now: &Config) {
        if self.st.desk == 0 {
            return;
        }
        let without = |a: &[Island], b: &[Island]| Island::INFO.into_iter().filter(|i| a.contains(i) && !b.contains(i)).count();
        match (without(&was.bar.face.order, &now.bar.face.order), without(&now.bar.face.order, &was.bar.face.order)) {
            (1, 0) => self.coach.gone = Some(Instant::now()),
            (0, 1) if self.coach.gone.take().is_some_and(|t| t.elapsed() < SWAP) => self.long(Habit::Turn),
            _ => {}
        }
    }
    pub fn switched(&mut self) {
        if std::mem::take(&mut self.coach.steps) >= STEPS {
            self.long(Habit::Type);
        }
    }
    /// The moment has come, or it has passed.
    pub fn say_hint(&mut self) {
        let Some((h, since)) = self.coach.hint else { return };
        let off = !self.counts() || self.st.cfg.alerts.place == AlertPlace::Off;
        if off || self.game || self.st.playing || !self.covered.is_empty() || self.quiet() || self.st.trying.is_some() || since.elapsed() > Duration::from_secs(60) {
            self.coach.hint = None;
            return;
        }
        if self.shown.panel.is_some() || self.shown.menu.is_some() || self.st.field.is_some() {
            return self.later(Tick::Hint, 2000);
        }
        self.coach.hint = None;
        if self.st.keyed(features::quicker(h)).is_empty() {
            return;
        }
        let today = self.today();
        self.coach.habits.told(h, today);
        self.unsaved.habits = true;
        self.after(Tick::Save, 500);
        self.say_update(tr("A quicker way"), &self.st.keyed(features::quicker(h)), To::Hint(h), 8);
    }
    /// It was answered: this one never comes again.
    pub fn hint_never(&mut self, h: Habit) {
        self.coach.habits.never(h);
        self.st.toasts.retain(|t| t.to != To::Hint(h));
        self.unsaved.habits = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::NOTES | topic::PILL;
    }
    pub fn forget_habits(&mut self) {
        self.coach = Coach::default();
        self.unsaved.habits = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::VIEW;
    }

    pub fn tour_go(&mut self, r: Round, at: At) {
        self.st.tour = tour::round(&self.st, r);
        self.st.tour_whole = !matches!(r, Round::Chapter(_));
        let unseen = self.st.tour.iter().position(|id| !self.st.seen.iter().any(|s| s == id));
        // Who left in the middle goes on there.
        let from = if r == Round::All { unseen.unwrap_or(0) } else { 0 };
        self.open(What::Tour(from as u8 + 1), Some(at.monitor), None);
    }
    /// The page of one feature, among those of its chapter.
    pub fn tour_show(&mut self, id: &str, at: At) {
        let Some(f) = features::all(&self.st).into_iter().find(|f| f.id == id) else { return };
        if let Some(h) = Habit::of(id).filter(|h| self.st.toasts.iter().any(|t| t.to == To::Hint(*h))) {
            self.hint_never(h);
        }
        self.st.tour = tour::round(&self.st, Round::Chapter(f.chapter));
        self.st.tour_whole = false;
        let n = self.st.tour.iter().position(|t| *t == id).unwrap_or(0);
        self.open(What::Tour(n as u8 + 1), Some(at.monitor), None);
    }
    /// A page has come up: it was seen, and its picture starts from the beginning.
    pub fn tour_page(&mut self, n: u8) {
        self.stop_trying();
        self.st.beat = 0;
        let today = self.today();
        self.coach.habits.rest(today);
        self.unsaved.habits |= self.counts();
        if let Some(f) = tour::page(&self.st, n) {
            if !self.memory.seen.iter().any(|s| s == f.id) {
                self.memory.seen.push(f.id.into());
                self.remember();
            }
            if self.st.animations() {
                self.later(Tick::Scene, tour::beat(&self.st).as_millis() as u64);
            }
        }
    }
    /// The next step of the picture, for as long as somebody can see it.
    pub fn next_beat(&mut self) {
        if !matches!(self.panel(), Some(What::Tour(1..))) || !self.st.animations() {
            return;
        }
        if self.game || !self.run.hands_off && util::idle_seconds() >= 90 {
            return self.later(Tick::Scene, 3000);
        }
        self.st.beat = (self.st.beat + 1) % tour::BEATS;
        self.dirty |= topic::SCENE;
        self.later(Tick::Scene, tour::beat(&self.st).as_millis() as u64);
    }

    /// The introduction makes room for the real thing, and a card says what to do.
    pub fn tour_try(&mut self, n: u8) {
        let Some(f) = tour::page(&self.st, n).filter(|f| f.real.is_some() && tour::missing(&self.st, f).is_none()) else { return };
        self.close(true);
        let was = Box::new(self.st.cfg.bar.clone());
        let on = self.here();
        if self.st.floating(on) && self.st.face(on).folded {
            self.fold(on);
        }
        self.say_update(&f.title, &f.text, To::Try, 0);
        let Some(t) = self.st.toasts.first_mut() else { return };
        t.until = Instant::now() + PATIENCE;
        self.st.trying = Some(Trying { id: f.id, page: n, real: f.real, seq: t.seq, done: false, was, volume: None });
        self.dirty |= topic::VIEW;
    }
    pub fn stop_trying(&mut self) {
        if self.st.trying.take().is_some() {
            self.st.toasts.retain(|t| t.to != To::Try);
            self.dirty |= topic::NOTES | topic::VIEW | topic::PILL;
        }
    }
    /// Tried or skipped: the introduction goes on.
    pub fn try_on(&mut self, at: At) {
        let Some(n) = self.st.trying.as_ref().map(|t| t.page) else { return };
        self.stop_trying();
        self.act(tour::next(&self.st, n), at);
    }
    pub fn try_undo(&mut self) {
        let Some(t) = self.st.trying.as_mut() else { return };
        let (bar, volume) = ((*t.was).clone(), t.volume.take());
        if let Some((exe, v)) = volume {
            let _ = self.to.audio.send(audio::Cmd::Session(exe, v));
        }
        self.set(|c| c.bar = bar);
        self.dirty |= topic::NOTES | topic::VIEW;
    }
    /// Remember how loud an app was before the first turn of the wheel.
    pub fn before_volume(&mut self, exe: &str) {
        let was = self.st.sound.sessions.iter().find(|s| s.exe.eq_ignore_ascii_case(exe)).map(|s| s.volume);
        if let Some(t) = self.st.trying.as_mut().filter(|t| t.id == "volume" && t.volume.is_none()) {
            t.volume = was.map(|v| (exe.to_string(), v));
        }
    }
    /// The ring around what is to be tried, if its card is still there.
    pub fn ring(&mut self) {
        if self.st.trying.as_ref().is_some_and(|t| self.st.toast_by_seq(t.seq).is_none()) {
            self.st.trying = None;
            self.dirty |= topic::VIEW;
        }
        let ring = self.st.trying.as_ref().filter(|t| !t.done).and_then(|t| t.real).zip(self.shown.banner_monitor).map(|(i, m)| (m, i));
        if self.shown.ring != ring {
            self.shown.ring = ring;
            self.dirty |= topic::VIEW;
        }
    }
}

impl App {
    /// No suggestions on a day on which something else was told.
    pub fn rest_today(&mut self) {
        let today = self.today();
        self.coach.habits.rest(today);
        self.unsaved.habits |= self.counts();
    }
    /// Something has opened, by whatever way.
    pub fn opened(&mut self, what: &What) {
        match what {
            What::Home => self.way("pill"),
            What::Start | What::StartApps => self.way("search"),
            What::Quick(_) => self.way("quick"),
            What::Windows(_) => self.way("peek"),
            What::Tour(n) => self.tour_page(*n),
            _ => {}
        }
    }
}
