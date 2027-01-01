//! What was copied: keeping it, choosing from it, putting it where the user was writing, and offering
//! a screenshot in the pill.
use crate::app::{file, App, Tick};
use crate::icons::BIG;
use crate::jobs::Copied;
use crate::overlay::Slot;
use crate::state::*;
use crate::surface::Place;
use crate::take::{self, Load};
use crate::ui::Ui;
use crate::views::{clips, topic};
use crate::win;
use smooth_compose::Bitmap;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::stash::{is_shot, Picture, Sort, StashItem, StashKind};
use smooth_platform::image::Pixels;
use smooth_platform::{apps, clipboard, keys, util, wins};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// On its way to where the user was writing.
pub struct Pasting {
    what: Option<StashKind>,
    to: isize,
    since: Instant,
    /// Since when that window has the keyboard.
    there: Option<Instant>,
}
/// On the pointer, on its way into another program.
pub struct Taking {
    /// `None`: it is not one of those that are kept.
    id: Option<u64>,
    /// What hangs on the pointer, and how large.
    look: Rc<Bitmap>,
    pub size: (f32, f32),
    /// The picture itself, if it is one.
    face: Option<Rc<Bitmap>>,
    pub at: (i32, i32),
    when: Instant,
    /// How fast it goes to the right, in pixels a second, and how far it leans for that.
    speed: f32,
    lean: f32,
}
/// A picture that is about to fly into the pill, and from where.
pub struct Flight {
    pub picture: Rc<Bitmap>,
    pub at: (i32, i32),
    pub width: f32,
    /// It has not been seen yet.
    pub fresh: bool,
}
/// How long a screenshot stays after somebody looked at it, and after a drag that came to nothing.
const LINGER: Duration = Duration::from_millis(2500);
const AGAIN: Duration = Duration::from_secs(5);
/// How many large pictures stay in memory while the list is open.
const LARGE: usize = 12;

impl App {
    /// Something was copied somewhere.
    pub fn copied(&mut self, c: Copied) {
        if clipboard::is_suppressed() {
            return;
        }
        // A code that was just offered is already there.
        if let (StashKind::Text(t), Some(code)) = (&c.kind, &self.st.code) {
            if *t == code.digits {
                return;
            }
        }
        if !self.st.cfg.feeds.clipboard {
            return;
        }
        let shot = c.picture.is_some_and(|p| p.shot);
        // Its editor copies after every stroke. Only the last version is worth keeping.
        let front = wins::foreground();
        let editing = shot && self.st.wins.iter().any(|w| w.hwnd == front && is_shot(&w.exe, None));
        if let Some(old) = self.sketch.take().filter(|_| editing) {
            if self.st.stash.items.first().is_some_and(|i| i.id == old && !i.pinned && i.kind != c.kind) {
                let gone = self.st.stash.remove(old);
                self.forget_pictures(gone);
            }
        }
        self.keep_as(c.kind, c.picture);
        let Some(id) = self.st.stash.items.first().map(|i| i.id) else { return };
        if editing {
            self.sketch = Some(id);
        } else if let Some(p) = c.small.filter(|_| shot) {
            self.offer(id, p);
        }
    }
    pub fn keep(&mut self, k: StashKind) {
        self.keep_as(k, None);
    }
    fn keep_as(&mut self, k: StashKind, p: Option<Picture>) {
        if matches!(&k, StashKind::Text(t) if self.st.stash.is_code(t)) {
            return;
        }
        let gone = self.st.stash.push(k, util::now(), p);
        self.forget_pictures(gone);
    }
    /// The list has changed, and these pictures are no longer in it.
    pub fn forget_pictures(&mut self, gone: Vec<String>) {
        let ours = file("stash");
        let ours_real = std::fs::canonicalize(&ours).ok();
        for p in gone {
            let path = std::path::Path::new(&p);
            if !smooth_core::stash::safe_stash_path(&ours, path) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(path) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if let (Some(root), Some(parent)) = (&ours_real, path.parent().and_then(|d| std::fs::canonicalize(d).ok())) {
                if !parent.starts_with(root) {
                    continue;
                }
            }
            let mut icons = self.st.icons.borrow_mut();
            icons.remove(&format!("preview:{p}"));
            icons.remove(&format!("{BIG}{p}"));
            let _ = std::fs::remove_file(path);
            // Its folder goes with it; one that is not empty stays by itself.
            if let Some(dir) = path.parent().filter(|d| *d != ours) {
                let _ = std::fs::remove_dir(dir);
            }
        }
        if self.st.shot.is_some_and(|s| self.st.stash.get(s.id).is_none()) {
            self.drop_shot();
        }
        if self.panel() == Some(&What::Clips) {
            self.list_clips();
        }
        self.unsaved.stash = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    /// Large pictures come in one by one while somebody goes through the list.
    pub fn thin_out(&mut self) {
        let shot = self.st.shot.and_then(|s| Some(format!("{BIG}{}", self.st.stash.get(s.id)?.face()?)));
        let open = matches!(self.panel(), Some(What::Clips | What::Shot));
        let walls = self.panel() == Some(&What::Widget(smooth_core::config::Island::Wallpaper));
        let mut icons = self.st.icons.borrow_mut();
        if !walls {
            icons.retain(|k, _| !k.starts_with("wall:") && !k.starts_with("film:"));
        }
        let n = icons.keys().filter(|k| k.starts_with(BIG)).count();
        if !open && n > 0 || n > LARGE {
            icons.retain(|k, _| !k.starts_with(BIG) || shot.as_ref() == Some(k));
        }
    }

    // The list.

    /// Look up what the list shows, and stay with what was selected.
    pub fn list_clips(&mut self) {
        let st = &mut self.st;
        if st.cfg.general.clips_extras && st.clips_tab != ClipsTab::Clipboard {
            st.clips_extra_sel = 0;
            self.dirty |= topic::LISTS | topic::VIEW;
            return;
        }
        let on = st.clips.get(st.selected).copied();
        st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
        let at = on.and_then(|o| st.clips.iter().position(|c| *c == o));
        st.selected = at.unwrap_or(st.selected.min(st.clips.len().saturating_sub(1)));
        self.dirty |= topic::LISTS;
    }
    pub fn open_clips(&mut self) {
        self.st.drafts.insert(Field::Clips, TextBox::default());
        self.st.now = util::local_now();
        self.st.clips_extra_sel = 0;
        self.st.clip_selected.clear();
        self.st.clip_anchor = None;
        self.sort_clips(Sort::All);
        self.set_field(Some(Field::Clips));
    }
    /// Explorer-style multi-select inside Clipboard (`Ctrl+Click` toggles individual items, `Shift+Click` selects contiguous range).
    pub fn select_clip(&mut self, id: u64, ctrl: bool, shift: bool) {
        let Some(idx) = self.st.clips.iter().position(|c| *c == id) else { return };
        if shift {
            let anchor = self.st.clip_anchor.unwrap_or(self.st.selected).min(self.st.clips.len().saturating_sub(1));
            let (lo, hi) = if anchor <= idx { (anchor, idx) } else { (idx, anchor) };
            if !ctrl {
                self.st.clip_selected.clear();
            }
            for &cid in &self.st.clips[lo..=hi] {
                if !self.st.clip_selected.contains(&cid) {
                    self.st.clip_selected.push(cid);
                }
            }
        } else if ctrl {
            if let Some(pos) = self.st.clip_selected.iter().position(|c| *c == id) {
                self.st.clip_selected.remove(pos);
            } else {
                // Include currently focused item if starting a new Ctrl-multi-select from an unselected state.
                if self.st.clip_selected.is_empty() {
                    if let Some(&cur) = self.st.clips.get(self.st.selected) {
                        if cur != id {
                            self.st.clip_selected.push(cur);
                        }
                    }
                }
                self.st.clip_selected.push(id);
            }
            self.st.clip_anchor = Some(idx);
        }
        self.st.selected = idx;
        self.dirty |= topic::VIEW;
    }
    fn combined_selected_kind(&self) -> Option<StashKind> {
        // Respect visual order in `st.clips`.
        let items: Vec<&StashItem> = self.st.clips.iter().filter(|id| self.st.clip_selected.contains(id)).filter_map(|id| self.st.stash.get(*id)).collect();
        if items.is_empty() {
            return None;
        }
        if items.iter().all(|i| matches!(i.kind, StashKind::Files(_))) {
            let mut all_files = Vec::new();
            for i in items {
                if let StashKind::Files(fs) = &i.kind {
                    for f in fs {
                        if !all_files.contains(f) {
                            all_files.push(f.clone());
                        }
                    }
                }
            }
            return (!all_files.is_empty()).then_some(StashKind::Files(all_files));
        }
        let mut lines = Vec::new();
        for i in items {
            match &i.kind {
                StashKind::Text(t) => lines.push(t.clone()),
                StashKind::Code { code, .. } => lines.push(code.clone()),
                StashKind::Files(fs) => lines.extend(fs.iter().cloned()),
                StashKind::Image(p) => lines.push(p.clone()),
            }
        }
        (!lines.is_empty()).then(|| StashKind::Text(lines.join("\n")))
    }
    pub fn copy_many_clips(&mut self) {
        let Some(k) = self.combined_selected_kind() else { return };
        let count = self.st.clip_selected.len();
        self.st.clip_selected.clear();
        self.st.clip_anchor = None;
        if self.put(&k) {
            self.close(true);
            self.say(tr("Copied"), &format!("{count} {}", tr("items")));
        }
    }
    pub fn paste_many_clips(&mut self) {
        let Some(k) = self.combined_selected_kind() else { return };
        self.st.clip_selected.clear();
        self.st.clip_anchor = None;
        let to = self.before();
        let target_exe = self.st.wins.iter().find(|w| w.hwnd == to).map(|w| w.exe.as_str()).unwrap_or("");
        let protected = !target_exe.is_empty()
            && (smooth_core::anticheat::is_anticheat(target_exe) || smooth_core::anticheat::is_game_exe(target_exe, &self.st.cfg.games.exes) || wins::listed_game(&target_exe.to_lowercase()));
        let blocked = to == 0 || !wins::exists(to) || protected || wins::is_shell(wins::pid(util::hwnd(to))) || wins::elevated(wins::pid(util::hwnd(to))) && !wins::elevated(std::process::id());
        if blocked || self.run.hands_off {
            if self.put(&k) {
                self.close(true);
                self.say(tr("Copied"), tr("Ctrl+V puts it where you want it"));
            }
            return;
        }
        self.close(false);
        self.pasting = Some(Pasting { what: Some(k), to, since: Instant::now(), there: None });
        self.later(Tick::Paste, 0);
    }
    pub fn pin_many_clips(&mut self) {
        let ids = std::mem::take(&mut self.st.clip_selected);
        self.st.clip_anchor = None;
        for id in ids {
            if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                i.pinned = true;
            }
        }
        self.forget_pictures(vec![]);
    }
    pub fn delete_many_clips(&mut self) {
        let ids = std::mem::take(&mut self.st.clip_selected);
        self.st.clip_anchor = None;
        let mut gone = Vec::new();
        for id in ids {
            gone.extend(self.st.stash.remove(id));
        }
        self.forget_pictures(gone);
    }
    pub fn sort_clips(&mut self, s: Sort) {
        self.st.sort = s;
        self.first_clip();
    }
    /// Another list: begin at its top.
    pub fn first_clip(&mut self) {
        self.st.clips.clear();
        self.list_clips();
        self.st.selected = self.st.newest();
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    /// The pointer has moved: what it is on is selected.
    pub fn point_clip(&mut self) {
        if self.panel() != Some(&What::Clips) || self.shown.menu.is_some() {
            return;
        }
        let Some((h, slot, Some(place @ Place::Body(_)))) = self.hover else { return };
        let Some(Act::Paste(id)) = self.screens.iter().find(|s| s.input == h).and_then(|s| s.spot(slot, place)).map(|(s, _)| s.act.clone()) else { return };
        if let Some(i) = self.st.clips.iter().position(|c| *c == id).filter(|i| *i != self.st.selected) {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    /// The keyboard in the list; `false` when the key means nothing there.
    pub fn clips_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        if self.panel() != Some(&What::Clips) || self.focus.is_some() || self.shown.menu.is_some() {
            return false;
        }
        if self.st.cfg.general.clips_extras && k == VK_TAB && ctrl {
            let i = ClipsTab::ALL.iter().position(|t| *t == self.st.clips_tab).unwrap_or(0);
            self.act(Act::ClipsTab(ClipsTab::ALL[(i + 1) % ClipsTab::ALL.len()]), self.keyboard());
            return true;
        }
        if self.st.cfg.general.clips_extras && self.st.clips_tab != ClipsTab::Clipboard {
            let hits = clips::extra_hits(&self.st);
            let cols = clips::extra_cols(self.st.clips_tab);
            let n = hits.len();
            let last = n.saturating_sub(1);
            let at = self.st.clips_extra_sel.min(last);
            match k {
                VK_LEFT => {
                    self.st.clips_extra_sel = at.saturating_sub(1);
                    self.dirty |= topic::VIEW;
                    return true;
                }
                VK_RIGHT => {
                    self.st.clips_extra_sel = (at + 1).min(last);
                    self.dirty |= topic::VIEW;
                    return true;
                }
                VK_UP => {
                    self.st.clips_extra_sel = at.saturating_sub(cols);
                    self.dirty |= topic::VIEW;
                    return true;
                }
                VK_DOWN => {
                    self.st.clips_extra_sel = (at + cols).min(last);
                    self.dirty |= topic::VIEW;
                    return true;
                }
                VK_RETURN => {
                    if let Some(hit) = hits.get(at) {
                        let act = if ctrl { Act::Copy(hit.glyph.clone()) } else { Act::EmojiPick(hit.glyph.clone()) };
                        self.act(act, self.keyboard());
                    }
                    return true;
                }
                _ => return false,
            }
        }
        let (n, at) = (self.st.clips.len(), self.st.selected);
        let grid = self.st.sort == Sort::Pictures;
        let row = if grid { clips::COLS } else { 1 };
        let last = n.saturating_sub(1);
        let on = self.st.clips.get(at).copied();
        let to = match k {
            VK_UP if at >= row => at - row,
            // The last row may be a short one.
            VK_DOWN if at / row < last / row => (at + row).min(last),
            VK_UP | VK_DOWN => at,
            VK_LEFT if grid => at.saturating_sub(1),
            VK_RIGHT if grid => (at + 1).min(last),
            VK_PRIOR => at.saturating_sub(row * clips::PAGE),
            VK_NEXT => (at + row * clips::PAGE).min(last),
            VK_HOME if ctrl => 0,
            VK_END if ctrl => last,
            VK_TAB if ctrl => {
                let i = Sort::ALL.iter().position(|s| *s == self.st.sort).unwrap_or(0);
                self.sort_clips(Sort::ALL[(i + 1) % Sort::ALL.len()]);
                return true;
            }
            _ => {
                let Some(id) = on else { return false };
                let text = self.st.drafts.get(&Field::Clips);
                let multi = self.st.clip_selected.len() > 1;
                let act = match k {
                    VK_RETURN if ctrl && multi => Act::ClipsMultiCopy,
                    VK_RETURN if multi => Act::ClipsMultiPaste,
                    VK_RETURN if ctrl => Act::StashCopy(id),
                    VK_RETURN => Act::Paste(id),
                    VK_P if ctrl && multi => Act::ClipsMultiPin,
                    VK_P if ctrl => Act::StashPin(id),
                    // These belong to the text of the search as long as they can do something there.
                    VK_C if ctrl && text.is_none_or(|t| t.selected().is_empty()) => {
                        if multi {
                            Act::ClipsMultiCopy
                        } else {
                            Act::StashCopy(id)
                        }
                    }
                    VK_DELETE if text.is_none_or(|t| t.selected().is_empty() && t.caret == t.len()) => {
                        if multi {
                            Act::ClipsMultiDelete
                        } else {
                            Act::StashDelete(id)
                        }
                    }
                    _ => return false,
                };
                self.act(act, self.keyboard());
                return true;
            }
        };
        self.st.selected = to;
        self.reveal = true;
        self.dirty |= topic::VIEW;
        true
    }

    // Using it.

    /// Put it on the clipboard, if it is still there.
    fn put(&mut self, k: &StashKind) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        let clip = match k {
            StashKind::Text(t) | StashKind::Code { code: t, .. } => Some(clipboard::Clip::Text(t.clone())),
            StashKind::Files(f) => Some(f.iter().filter(|f| std::path::Path::new(f).exists()).cloned().collect::<Vec<_>>()).filter(|f| !f.is_empty()).map(clipboard::Clip::Files),
            StashKind::Image(p) => std::fs::read(p).ok().map(clipboard::Clip::Png),
        };
        match clip {
            Some(c) => clipboard::write(self.link_host(), &c),
            None => {
                self.say(tr("It is no longer there"), tr("The file was moved or deleted"));
                false
            }
        }
    }
    pub fn copy_item(&mut self, id: u64) {
        let Some(k) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        if self.put(&k) {
            self.keep(k);
            self.close(true);
            self.say(tr("Copied"), "");
        }
    }
    /// Copy it, go back to the window the user was in, and press Ctrl+V there.
    pub fn paste(&mut self, id: u64) {
        let Some(k) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        let to = self.before();
        // Nothing is typed into games and anti-cheats.
        let target_exe = self.st.wins.iter().find(|w| w.hwnd == to).map(|w| w.exe.as_str()).unwrap_or("");
        let protected = !target_exe.is_empty()
            && (smooth_core::anticheat::is_anticheat(target_exe) || smooth_core::anticheat::is_game_exe(target_exe, &self.st.cfg.games.exes) || wins::listed_game(&target_exe.to_lowercase()));
        // Windows does not pass keys on to a program that may do more than we may.
        let blocked = to == 0 || !wins::exists(to) || protected || wins::is_shell(wins::pid(util::hwnd(to))) || wins::elevated(wins::pid(util::hwnd(to))) && !wins::elevated(std::process::id());
        if blocked || self.run.hands_off {
            return self.copy_item(id);
        }
        // Moving up is for when nobody is looking any more.
        self.close(false);
        self.keep(k.clone());
        self.pasting = Some(Pasting { what: Some(k), to, since: Instant::now(), there: None });
        self.later(Tick::Paste, 0);
    }
    /// The next step on the way. It waits for the keys that chose it to be released: an Enter that is
    /// still down would repeat in the other window, and in a chat that sends the message.
    pub fn go_on_pasting(&mut self) {
        let Some(mut p) = self.pasting.take() else { return };
        if let Some(k) = p.what.take() {
            if !self.put(&k) {
                return;
            }
            wins::activate(p.to);
        }
        if p.since.elapsed() > Duration::from_secs(3) || !wins::exists(p.to) {
            return self.say(tr("Copied"), tr("Ctrl+V puts it where you want it"));
        }
        if wins::foreground() != p.to {
            p.there = None;
        } else if !keys::busy() {
            // The window needs a moment to give the keyboard to the field that had it.
            if p.there.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(30) {
                return keys::paste();
            }
        }
        self.pasting = Some(p);
        self.after(Tick::Paste, 12);
    }

    // A screenshot on offer.

    fn offer(&mut self, id: u64, p: Pixels) {
        if !self.st.cfg.alerts.shots || self.game {
            return;
        }
        let Some(path) = self.st.stash.get(id).and_then(|i| i.face()).map(str::to_string) else { return };
        let now = Instant::now();
        if !self.shots.accept(id, now) {
            return;
        }
        self.stop_flight();
        let b = Bitmap::new(p.w, p.h, p.bgra);
        self.st.icons.borrow_mut().insert(format!("{BIG}{path}"), Some(b.clone()));
        // Only deduplicate Snipping Tool inside the pill; top-right banners still show it through Smoove.
        if self.st.cfg.alerts.place == smooth_core::config::AlertPlace::Pill && !self.st.bannered() {
            self.st.toasts.retain(|t| !smooth_core::toast::is_snipping_aumid(&t.note.aumid));
        }
        // The old one makes room.
        if self.panel() == Some(&What::Shot) {
            self.close(false);
        }
        let away = !self.motion.flight().is_zero();
        let until = now + Duration::from_secs(self.st.cfg.alerts.seconds as u64) + self.motion.flight();
        self.st.shot = Some(Shot { id, until, away });
        self.flight = away.then(|| Flight { picture: b, at: self.pointer(), width: 230.0, fresh: true });
        self.dirty |= topic::PILL | topic::NOTES;
    }
    /// The pill knows where the picture goes, so off it flies.
    pub fn take_off(&mut self) {
        let Some(f) = self.flight.take() else { return };
        let m = util::monitor_at(f.at.0, f.at.1);
        let (st, motion) = (&self.st, self.motion);
        let time = self.screens.iter_mut().find(|s| s.m.id == m).and_then(|s| s.fly(st, motion, &f));
        // Switch from the moving picture to the thumbnail in the same compositor update.
        self.at(Tick::Land, Instant::now() + time.unwrap_or_default());
    }
    pub fn land(&mut self) {
        let Some(s) = self.st.shot.as_mut().filter(|s| s.away) else { return };
        s.away = false;
        self.dirty |= topic::PILL;
        for screen in &mut self.screens {
            if screen.end_flight() {
                let home = crate::overlay::home_island(&self.st, screen.m.id);
                screen.land(&self.st, home, self.motion);
            }
        }
    }

    fn stop_flight(&mut self) {
        self.cancel(Tick::Land);
        self.flight = None;
        for screen in &mut self.screens {
            screen.end_flight();
        }
    }

    /// Its time is up, unless somebody is busy with it.
    pub fn shot_expires(&mut self) {
        let now = Instant::now();
        let Some(s) = self.st.shot.filter(|s| s.until <= now) else { return };
        let home = self.hover.and_then(|h| self.index(h.0)).map(|n| crate::overlay::home_island(&self.st, self.screens[n].m.id));
        let looking = self.panel() == Some(&What::Shot) || self.taking.is_some() || matches!(self.hover, Some((_, Slot::Bar(i), _)) if Some(i) == home);
        if looking {
            self.st.shot = Some(Shot { until: now + LINGER, ..s });
        } else {
            self.drop_shot();
        }
    }
    pub fn drop_shot(&mut self) {
        if self.st.shot.take().is_some() {
            self.stop_flight();
            if self.panel() == Some(&What::Shot) {
                self.close(false);
            }
            self.dirty |= topic::PILL | topic::NOTES;
            self.thin_out();
        }
    }
    /// Is this the Snipping Tool duplicating what the pill is already showing right now?
    pub fn told_by_shot(&self, aumid: &str) -> bool {
        self.st.cfg.alerts.place == smooth_core::config::AlertPlace::Pill && smooth_core::toast::is_snipping_aumid(aumid) && self.shots.recent(Instant::now())
    }
    /// The path of the newest screenshot taken recently, so clicking a Snipping Tool notification opens it for markup.
    pub fn recent_shot_path(&self) -> Option<String> {
        let now = util::now();
        self.st.stash.items.iter().find(|i| i.shot() && now.saturating_sub(i.at) <= 300).and_then(|i| i.face()).map(str::to_string)
    }
    pub fn draw_on(&mut self, path: String) {
        self.expect();
        self.close(false);
        self.drop_shot();
        util::thread("edit", move || {
            apps::draw_on(&path);
        });
    }

    // Dragging it into another program.

    pub fn take_out(&mut self, what: Take, scale: f32) {
        if let Take::App(id) = what {
            return self.take_app(id, scale);
        }
        let (id, item) = match what {
            Take::Kept(id) => match self.st.stash.get(id).cloned() {
                Some(i) => (Some(id), i),
                None => return,
            },
            // As if it were kept: it looks the same on the pointer.
            Take::App(_) => return,
            Take::File(p) => (None, StashItem { id: 0, at: 0, pinned: false, kind: StashKind::Files(vec![p]), picture: None }),
            Take::Text(t) => (None, StashItem { id: 0, at: 0, pinned: false, kind: StashKind::Text(t), picture: None }),
            Take::Files(ps) => (None, StashItem { id: 0, at: 0, pinned: false, kind: StashKind::Files(ps), picture: None }),
        };
        let load = match &item.kind {
            StashKind::Text(t) | StashKind::Code { code: t, .. } => Load::Text(t.clone()),
            StashKind::Files(f) => Load::Files(f.clone()),
            StashKind::Image(p) => Load::Files(vec![p.clone()]),
        };
        // What hangs on the pointer: the picture, or a scrap with the text or the name on it.
        let face = item.face().and_then(|p| [BIG, "preview:"].iter().find_map(|k| self.st.icons.borrow().get(&format!("{k}{p}")).cloned().flatten()));
        let (w, h) = match &face {
            Some(b) => {
                let k = (200.0 / b.w as f32).min(150.0 / b.h as f32).min(1.0);
                ((b.w as f32 * k).max(24.0), (b.h as f32 * k).max(24.0))
            }
            None => ((self.gfx.shared.measure(&clips::title(&item), 13.0, 400, None).0 + 62.0).clamp(90.0, 280.0), 44.0),
        };
        let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        let (st, monitor) = (&self.st, self.st.monitor);
        let drawn = self.gfx.offscreen(pw, ph, scale, |p| {
            let a = p.area();
            match &face {
                Some(b) => {
                    p.image(b, a, 12.0, 1.0);
                    p.stroke(a, 12.0, 1.0, st.pal.line);
                }
                None => {
                    let mut ui = Ui::new(p, st, crate::ui::Ctx { apps: 0, monitor, w, h });
                    let c = ui.c;
                    ui.p.fill(a, 13.0, c.solid);
                    ui.p.stroke(a, 13.0, 1.0, c.rim);
                    let mut r = a.inset(7.0, 7.0);
                    clips::tile(&ui, &item, r.cut_left(30.0), 9.0);
                    r.cut_left(9.0);
                    ui.text(&clips::title(&item), rect(r.x, r.y, r.w, r.h), 13.0, 400, c.text);
                    ui.out = Default::default();
                }
            }
        });
        let Ok(bgra) = drawn else { return };
        win::capture(None);
        // Back to the program the user came from, which is often where it goes.
        self.close(true);
        // It is on the pointer now, and no longer in the pill.
        if let Some(s) = self.st.shot.as_mut().filter(|s| Some(s.id) == id) {
            s.away = true;
            self.stop_flight();
            self.dirty |= topic::PILL;
        }
        self.taking = Some(Taking { id, look: Bitmap::new(pw, ph, bgra), size: (w, h), face, at: self.pointer(), when: Instant::now(), speed: 0.0, lean: 0.0 });
        self.aside();
        self.hang();
        self.carry_ours(if let Load::Files(f) = &load { Some(f.clone()) } else { None });
        if self.run.hands_off || !take::start(&self.link, load) {
            self.taken(false);
        }
    }
    /// An app out of Start: its icon hangs on the pointer, and between the icons on the bar there is a place for it.
    fn take_app(&mut self, id: String, scale: f32) {
        const SIZE: f32 = 40.0;
        let icon = self.st.icon(self.st.cfg.bar.icons.get(&id).unwrap_or(&id));
        let px = (SIZE * scale).ceil() as u32;
        let st = &self.st;
        let drawn = self.gfx.offscreen(px, px, scale, |p| {
            let a = p.area();
            match &icon {
                Some(b) => p.image(b, a, 0.0, 1.0),
                None => p.fill(a, 11.0, st.pal.accent),
            }
        });
        let Ok(bgra) = drawn else { return };
        win::capture(None);
        self.close(true);
        self.taking = Some(Taking { id: None, look: Bitmap::new(px, px, bgra), size: (SIZE, SIZE), face: None, at: self.pointer(), when: Instant::now(), speed: 0.0, lean: 0.0 });
        self.aside();
        self.hang();
        self.carry_app(id.clone());
        if self.run.hands_off || !take::start(&self.link, Load::App(id)) {
            self.taken(false);
        }
    }
    /// The pointer goes somewhere with it.
    pub fn drag_on(&mut self) {
        let (at, calm) = (self.pointer(), self.motion.flight().is_zero());
        let Some(t) = self.taking.as_mut().filter(|t| t.at != at) else { return };
        let secs = t.when.elapsed().as_secs_f32().max(0.001);
        // Smoothed over some 50 ms, because single steps of a mouse say little.
        t.speed += ((at.0 - t.at.0) as f32 / secs - t.speed) * (secs / 0.05).min(1.0);
        let lean = if calm { 0.0 } else { (t.speed * -0.006).clamp(-10.0, 10.0) };
        // Small differences are not worth a new start of the spring.
        if (lean - t.lean).abs() > 1.0 {
            t.lean = lean;
        }
        let other = util::monitor_at(at.0, at.1) != util::monitor_at(t.at.0, t.at.1);
        (t.at, t.when) = (at, Instant::now());
        self.later(Tick::Level, 70);
        if other {
            self.aside();
        }
        self.hang();
    }
    /// The pointer has stopped.
    pub fn level(&mut self) {
        if let Some(t) = &mut self.taking {
            (t.speed, t.lean) = (0.0, 0.0);
            self.hang();
        }
    }
    fn hang(&mut self) {
        let Some(t) = &self.taking else { return };
        for s in &mut self.screens {
            let _ = s.hold(self.motion, &t.look, t.size, t.at, t.lean);
        }
    }
    /// It was let go of, over a program that took it or not.
    pub fn taken(&mut self, yes: bool) {
        let Some(t) = self.taking.take() else { return };
        self.cancel(Tick::Level);
        self.after(Tick::Carried, 0);
        let shot = self.st.shot.filter(|s| Some(s.id) == t.id);
        // A screenshot nobody wanted returns to the pill.
        let back = t.face.filter(|_| shot.is_some() && !yes && !self.motion.flight().is_zero());
        for s in &mut self.screens {
            s.let_go(self.motion, back.is_none());
        }
        if let Some(s) = shot {
            if yes {
                self.drop_shot();
            } else {
                self.st.shot = Some(Shot { until: Instant::now() + AGAIN, away: back.is_some(), ..s });
                self.flight = back.map(|picture| Flight { picture, at: self.pointer(), width: t.size.0, fresh: false });
                self.dirty |= topic::PILL | topic::NOTES;
            }
        }
        self.aside();
    }
}
