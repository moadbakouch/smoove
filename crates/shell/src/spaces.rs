//! Saving a workspace, and bringing one back: what is open moves to its place, what is not is started
//! and goes there once its window has come.
use crate::app::{App, Tick};
use crate::state::*;
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::spaces::{assign, fresh_name, Kept, Screen, Space};
use smooth_platform::{apps, util, wins};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long to wait for windows that do not come.
const PATIENCE: Duration = Duration::from_secs(40);
/// Programs that had several windows often open them all by themselves, so the next is asked for late.
const AGAIN: Duration = Duration::from_secs(4);
const LOOK: u64 = 350;
/// Many programs go back to their own place right after they have started.
const PASSES: u8 = 6;

pub struct Bringing {
    space: Space,
    got: Vec<Option<isize>>,
    asked: HashMap<String, (usize, Instant)>,
    settling: HashMap<isize, u8>,
    refused: Vec<String>,
    until: Instant,
}

fn screens() -> Vec<Screen> {
    util::monitors().into_iter().map(|m| Screen { name: m.name, at: rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), primary: m.primary }).collect()
}

impl App {
    fn open_now(&self) -> Vec<Kept> {
        let monitors = util::monitors();
        let kept = |w: &wins::Win| {
            // What fills the screen is a game or a video, and neither is a place to come back to.
            // The settings are no part of it either.
            if w.hwnd == self.st.desk || w.minimized || wins::fullscreen(w.hwnd).is_some() {
                return None;
            }
            let m = monitors.iter().find(|m| m.id == w.monitor)?;
            let on = Screen { name: m.name.clone(), at: rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), primary: m.primary };
            let (place, maximized) = wins::place_of(w.hwnd)?;
            Some(Kept::new(self.st.owner.get(&w.hwnd)?, &w.title, place, maximized, &on))
        };
        self.st.wins.iter().filter_map(kept).collect()
    }
    fn spaces_changed(&mut self) {
        self.unsaved.spaces = true;
        self.after(Tick::Save, 300);
        self.dirty |= topic::VIEW | topic::LISTS;
    }
    pub fn space_save(&mut self, name: &str) {
        self.windows();
        let windows = self.open_now();
        if windows.is_empty() {
            return self.say(tr("There is no window to save"), tr("Open and arrange your apps first."));
        }
        let name = if name.is_empty() { fresh_name(tr("Workspace"), &self.st.spaces) } else { name.to_string() };
        let id = self.st.spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.st.spaces.push(Space { id, name, windows });
        self.st.space_now = Some(id);
        self.spaces_changed();
    }
    pub fn space_update(&mut self, id: u64) {
        self.windows();
        let windows = self.open_now();
        if windows.is_empty() {
            return self.say(tr("There is no window to save"), tr("Open and arrange your apps first."));
        }
        if let Some(s) = self.st.spaces.iter_mut().find(|s| s.id == id) {
            s.windows = windows;
            let name = s.name.clone();
            self.st.space_now = Some(id);
            self.say(&name, tr("Now remembers what is open"));
            self.spaces_changed();
        }
    }
    pub fn space_rename(&mut self, id: Option<u64>) {
        (self.st.space_edit, self.st.space_doomed) = (id, None);
        if let Some(s) = id.and_then(|id| self.st.spaces.iter().find(|s| s.id == id)) {
            self.st.drafts.insert(Field::SpaceRename, TextBox::new(&s.name));
            self.set_field(Some(Field::SpaceRename));
        }
        self.dirty |= topic::VIEW;
    }
    pub fn space_renamed(&mut self, name: &str) {
        let id = self.st.space_edit.take();
        self.set_field(None);
        if let Some(s) = self.st.spaces.iter_mut().find(|s| Some(s.id) == id && !name.is_empty()) {
            s.name = name.into();
        }
        self.spaces_changed();
    }
    /// The first time it only asks.
    pub fn space_delete(&mut self, id: u64, sure: bool) {
        self.st.space_edit = None;
        self.st.space_doomed = (!sure).then_some(id);
        self.dirty |= topic::VIEW;
        if sure {
            self.st.spaces.retain(|s| s.id != id);
            self.st.space_now = self.st.space_now.filter(|n| *n != id);
            self.spaces_changed();
        }
    }

    pub fn space_open(&mut self, id: u64) {
        let Some(space) = self.st.spaces.iter().find(|s| s.id == id).cloned() else { return };
        self.close(false);
        self.windows();
        self.st.space_now = Some(id);
        self.dirty |= topic::VIEW | topic::LISTS;
        let got = vec![None; space.windows.len()];
        self.bringing = Some(Bringing { space, got, asked: HashMap::new(), settling: HashMap::new(), refused: vec![], until: Instant::now() + PATIENCE });
        self.bring();
    }
    /// Another look: place what has come, start what is missing.
    pub fn bring(&mut self) {
        let Some(mut b) = self.bringing.take() else { return };
        let first = b.asked.is_empty() && b.got.iter().all(|g| g.is_none());
        self.windows();
        // A splash screen is gone by now, and its place is free again.
        b.got.iter_mut().for_each(|g| *g = g.filter(|h| wins::exists(*h)));
        b.settling.retain(|h, _| b.got.contains(&Some(*h)));

        let missing: Vec<usize> = (0..b.got.len()).filter(|i| b.got[*i].is_none()).collect();
        let wanted: Vec<Kept> = missing.iter().map(|i| b.space.windows[*i].clone()).collect();
        let st = &self.st;
        let open: Vec<_> = st.wins.iter().filter(|w| !b.got.contains(&Some(w.hwnd))).filter_map(|w| Some((w.hwnd, st.owner.get(&w.hwnd)?.as_str(), w.title.as_str()))).collect();
        let screens = screens();
        let mut fresh = vec![];
        // From the back, so that the first one ends up on top.
        for (i, h) in missing.into_iter().zip(assign(&wanted, &open)).rev() {
            let Some(h) = h else { continue };
            b.got[i] = Some(h);
            let k = &b.space.windows[i];
            if k.place(&screens).is_none_or(|r| wins::put(h, r, k.maximized)) {
                b.settling.insert(h, if first { 3 } else { PASSES });
                fresh.push(h);
                wins::raise(h);
            } else {
                b.refused.push(k.app.clone());
            }
        }
        for (i, h) in b.got.iter().enumerate().filter_map(|(i, g)| Some((i, (*g)?))) {
            let Some(left) = b.settling.get_mut(&h).filter(|_| !fresh.contains(&h)) else { continue };
            *left -= 1;
            if *left == 0 {
                b.settling.remove(&h);
            }
            if let Some(r) = b.space.windows[i].place(&screens) {
                wins::settle(h, r, b.space.windows[i].maximized);
            }
        }
        if first {
            if let Some(h) = b.got.iter().flatten().next().filter(|_| !self.run.hands_off) {
                wins::front(*h);
            }
        }

        let mut short: Vec<String> = vec![];
        for (k, _) in b.space.windows.iter().zip(&b.got).filter(|(_, g)| g.is_none()) {
            if !short.contains(&k.app) {
                short.push(k.app.clone());
            }
        }
        for app in &short {
            let need = b.space.windows.iter().zip(&b.got).filter(|(k, g)| k.app == *app && g.is_none()).count();
            let had = b.space.windows.iter().filter(|k| k.app == *app).count();
            let (times, last) = b.asked.get(app).copied().unwrap_or((had - need, Instant::now() - AGAIN));
            if times < had && last.elapsed() >= AGAIN {
                b.asked.insert(app.clone(), (times + 1, Instant::now()));
                self.starts(app);
                let id = app.clone();
                util::thread("launch", move || {
                    apps::launch(&id, false);
                });
            }
        }

        if short.is_empty() && b.settling.is_empty() || Instant::now() > b.until {
            let names = |ids: &[String]| ids.iter().map(|a| self.st.app_name(a)).collect::<Vec<_>>().join(", ");
            if !short.is_empty() {
                let who = names(&short);
                self.say(tr("Some windows did not come"), &who);
            } else if !b.refused.is_empty() {
                let who = names(&b.refused);
                self.say(tr("Windows did not allow it"), &who);
            }
            return;
        }
        self.bringing = Some(b);
        self.later(Tick::Spaces, LOOK);
    }
}

/// The apps of a workspace, each one once.
pub fn apps_of(s: &Space) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for k in &s.windows {
        if !out.contains(&k.app.as_str()) {
            out.push(&k.app);
        }
    }
    out
}
