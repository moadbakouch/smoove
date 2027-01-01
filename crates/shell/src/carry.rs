//! Something is being dragged over the bar: files or text from another program, or out of Smoove itself. Resting on an app brings
//! its window forward, and letting go on it opens the files with it.
use crate::app::{file, App, Tick};
use crate::incoming::Fell;
use crate::jobs;
use crate::overlay::{Panel, Slot};
use crate::state::*;
use crate::views::shelf::GLOW;
use crate::views::topic;
use crate::win;
use smooth_core::config::Island;
use smooth_core::i18n::{plural, tr};
use smooth_platform::{openers, util, wins};
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LBUTTON, VK_RBUTTON};

/// What the pointer is on, as far as it matters to what it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// An app: how many windows it has, whether it runs as administrator, and whether it opens these files.
    App { windows: usize, admin: bool, opens: bool },
    /// The picture of one window, in a preview or in the switcher.
    Window { admin: bool },
    /// The dots, or a folder.
    Door,
    /// The button a floating bar is folded into.
    House,
    /// The pill that keeps things, or what it has opened.
    Home,
    /// SmooveDrop pill, tab, or a nearby peer card inside it.
    SmooveDrop,
    /// Phone Mirroring pill, tab, or a connected Android device card inside it.
    Phone,
    /// Between the pictures, or on the button that closes a window.
    Gap,
    /// The place between two icons that has opened for it.
    Between,
    /// The corner that shows the desktop.
    Desk,
    /// Anywhere else on what is ours.
    Elsewhere,
}
/// What happens after resting on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Nothing,
    Front,
    Previews,
    Open,
    Unfold,
    Desktop,
}
/// What happens when it is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fall {
    Nothing,
    OpenWith,
    Keep,
    Pin,
    SmooveDrop,
    Phone,
}
/// Where between the icons it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gap {
    /// Before that one of the others.
    Here(usize),
    /// On its own place.
    Stay,
    /// In the middle of another icon.
    On,
    Away,
}
/// `icons`: whether it is its own, its middle, and how wide it is.
fn gap(x: f32, icons: &[(bool, f32, f32)]) -> Gap {
    let (Some(a), Some(b)) = (icons.first(), icons.last()) else { return Gap::Here(0) };
    if x < a.1 - a.2 / 2.0 - 14.0 || x > b.1 + b.2 / 2.0 + 14.0 {
        return Gap::Away;
    }
    match icons.iter().find(|i| (x - i.1).abs() <= i.2 / 2.0) {
        Some((true, ..)) => Gap::Stay,
        Some((_, mid, w)) if (x - mid).abs() < w * 0.25 => Gap::On,
        _ => Gap::Here(icons.iter().filter(|i| !i.0 && i.1 < x).count()),
    }
}
/// `ours`: it comes out of Smoove, so it is not kept a second time.
pub fn plan(over: Over, files: bool, ours: bool) -> (Rest, Fall) {
    let keep = if ours { Fall::Nothing } else { Fall::Keep };
    match over {
        Over::App { windows, admin, opens } => {
            let rest = match windows {
                _ if admin => Rest::Nothing,
                0 => Rest::Nothing,
                1 => Rest::Front,
                _ => Rest::Previews,
            };
            (rest, if opens && files { Fall::OpenWith } else { Fall::Nothing })
        }
        Over::Window { admin } => (if admin { Rest::Nothing } else { Rest::Front }, Fall::Nothing),
        Over::Door => (Rest::Open, Fall::Nothing),
        Over::House => (Rest::Unfold, Fall::Nothing),
        Over::Gap => (Rest::Nothing, Fall::Nothing),
        Over::Between => (Rest::Nothing, Fall::Pin),
        Over::Desk => (Rest::Desktop, Fall::Nothing),
        // An app of the bar is nothing to send.
        Over::SmooveDrop | Over::Phone if ours && !files => (Rest::Nothing, Fall::Nothing),
        Over::SmooveDrop => (Rest::Nothing, Fall::SmooveDrop),
        Over::Phone => (Rest::Nothing, Fall::Phone),
        Over::Home | Over::Elsewhere => (Rest::Nothing, keep),
    }
}

/// An app or a window under the pointer.
#[derive(Clone, Default)]
struct Aim {
    name: String,
    windows: Vec<isize>,
    /// How Windows may call the program: its paths, its id, the folder it lives in, its name.
    exes: Vec<String>,
    id: String,
    place: String,
}
/// Whether this entry of *Open with* is that app.
fn is_it(handler: &str, a: &Aim) -> bool {
    let h = handler.replace('/', "\\");
    if !h.contains('\\') {
        return !h.is_empty() && h.eq_ignore_ascii_case(&a.name);
    }
    let low = h.to_lowercase();
    let inside = |p: &str| p.contains(":\\") && low.starts_with(&format!("{}\\", p.trim_end_matches('\\').to_lowercase()));
    // A store app may be listed by the short way to it, which has its family in it.
    let family = a.id.split_once('!').is_some_and(|(f, _)| !f.is_empty() && low.contains(&format!("\\{}\\", f.to_lowercase())));
    family || inside(&a.place) || a.exes.iter().any(|e| openers::same(e, &h))
}

/// What is under way.
#[derive(Default)]
pub struct Carry {
    pub ours: bool,
    /// `None` until they are known, or if it is text.
    pub files: Option<Vec<String>>,
    /// Who opens all of them; `None` while Windows is still being asked.
    openers: Option<Vec<String>>,
    /// The bar of this screen was folded, and folds again.
    unfolded: Option<isize>,
    /// The app it is or starts, if that can be pinned.
    pin: Option<String>,
    /// It is between two icons, in a place of its own.
    between: bool,
    /// How the apps stood before.
    order: Option<Vec<String>>,
}

impl App {
    /// Something of ours goes onto the pointer.
    pub fn carry_ours(&mut self, files: Option<Vec<String>>) {
        self.carry = Some(Carry { ours: true, ..Default::default() });
        self.after(Tick::Carried, 200);
        if let Some(f) = files {
            self.carries(f);
        }
    }
    pub fn carry_app(&mut self, id: String) {
        self.carry = Some(Carry { ours: true, pin: Some(id), ..Default::default() });
        self.after(Tick::Carried, 200);
    }
    /// It is known which files they are.
    pub fn carries(&mut self, files: Vec<String>) {
        let Some(c) = &mut self.carry else { return };
        if c.files.as_ref() == Some(&files) {
            return;
        }
        (c.files, c.openers) = (Some(files.clone()), None);
        jobs::openers(&self.link, files);
    }
    pub fn openers_known(&mut self, files: Vec<String>, v: Vec<String>, pin: Option<smooth_core::tasks::Shortcut>) {
        let Some(c) = self.carry.as_mut().filter(|c| c.files.as_ref() == Some(&files)) else { return };
        c.openers = Some(v);
        c.pin = pin.and_then(|s| {
            let apps: Vec<(&str, &str)> = self.st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
            smooth_core::tasks::mend(std::slice::from_ref(&s.id), std::slice::from_ref(&s), &apps).pop()
        });
        if let Some(id) = c.pin.clone().filter(|id| id.contains(":\\") && self.st.app(id).is_none()) {
            let name = util::file_stem(&id);
            self.st.names.entry(id).or_insert(name);
        }
        self.carry_judge(true);
        if let Some(n) = self.hover.and_then(|h| self.index(h.0)) {
            self.carry_between(n);
        }
    }
    /// Something that can be pinned finds a place between the icons, and the others make room.
    fn carry_between(&mut self, n: usize) {
        let on_apps = matches!(self.hover, Some((_, Slot::Bar(Island::Apps), _)));
        let id = self.carry.as_ref().and_then(|c| c.pin.clone()).filter(|_| on_apps);
        let (Some(id), Some((_, x, _))) = (id, self.pointer) else { return self.no_place() };
        let icons: Vec<(String, f32, f32)> =
            self.screens[n].surface(Slot::Bar(Island::Apps)).map(|s| s.page.out.spots.iter().filter_map(|p| Some((p.drag.clone()?, p.r.cx() + s.rect.x, p.r.w))).collect()).unwrap_or_default();
        let to = gap(x, &icons.iter().map(|i| (i.0 == id, i.1, i.2)).collect::<Vec<_>>());
        let between = match to {
            Gap::Away => return self.no_place(),
            Gap::On => false,
            Gap::Stay | Gap::Here(_) => true,
        };
        let st = &mut self.st;
        if let Gap::Here(k) = to {
            let others: Vec<&String> = icons.iter().map(|i| &i.0).filter(|i| **i != id).collect();
            let mut order = st.order.clone();
            order.retain(|o| *o != id);
            let place = |o: Option<&&String>| o.and_then(|o| order.iter().position(|x| x == *o));
            let at = place(others.get(k)).or_else(|| place(k.checked_sub(1).and_then(|k| others.get(k))).map(|i| i + 1)).unwrap_or(order.len());
            order.insert(at, id.clone());
            if order != st.order || st.pin_try.as_ref() != Some(&id) {
                if let Some(c) = self.carry.as_mut().filter(|c| c.order.is_none()) {
                    c.order = Some(st.order.clone());
                }
                (st.order, st.pin_try) = (order, Some(id));
                self.windows();
            }
        }
        self.set_between(between);
    }
    fn set_between(&mut self, on: bool) {
        if self.carry.as_mut().is_some_and(|c| std::mem::replace(&mut c.between, on) != on) {
            self.carry_over();
        }
    }
    /// It went on without staying, and everything is as before.
    fn no_place(&mut self) {
        let order = self.carry.as_mut().and_then(|c| c.order.take());
        self.back_to(order);
        self.set_between(false);
    }
    fn back_to(&mut self, order: Option<Vec<String>>) {
        if self.st.pin_try.take().is_some() || order.is_some() {
            if let Some(o) = order {
                self.st.order = o;
            }
            self.windows();
        }
    }
    fn pin_here(&mut self, id: String) {
        let pins: Vec<String> = self.st.order.iter().filter(|o| **o == id || self.st.pins().contains(o)).cloned().collect();
        self.st.pin_try = None;
        self.set(|c| {
            c.bar.hidden_apps.retain(|h| *h != id);
            c.bar.pins = Some(pins);
        });
        self.windows();
    }

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        let Some((sx, sy)) = at else {
            self.point(n, None);
            self.no_place();
            self.light(None);
            self.set_drop_target(None);
            self.home_again();
            // Only a panel this has opened: over a gap on the way to it, the pointer has left as well.
            return self.after(Tick::Unhover, 350);
        };
        if self.carry.is_none() {
            self.carry = Some(Carry::default());
        }
        self.after(Tick::Carried, 200);
        self.last = (sx, sy);
        self.at_the_edge(n, true);
        if self.switch_cursor.is_some_and(|p| p != (sx, sy)) {
            (self.switch_cursor, self.hover) = (None, None);
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        self.point(n, Some((x, y)));
        self.carry_between(n);
        let ours = self.carry.as_ref().is_some_and(|c| c.ours);
        let on = !ours && self.on_shelf() && self.over_panel();
        self.light(on.then_some((n, x, y)));
    }
    /// The pointer has come to something else with it.
    pub fn carry_over(&mut self) {
        self.cancel(Tick::Tip);
        self.cancel(Tick::Carry);
        for s in &mut self.screens {
            s.stop_waiting();
        }
        let over_it = match self.hover {
            Some((_, Slot::Pop | Slot::Sheet, _)) => true,
            Some((win, Slot::Bar(i), _)) => self.shown.panel.as_ref().is_some_and(|p| crate::overlay::grows_from(&self.st, &p.what, p.monitor) == Some(i) && self.is_on(win, p.monitor)),
            _ => false,
        };
        if !self.soft || over_it {
            self.cancel(Tick::Unhover);
        } else {
            self.after(Tick::Unhover, 350);
        }
        let Some((over, aim)) = self.carry_judge(false) else { return };
        let Some((win, slot, place)) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        let ours = self.carry.as_ref().is_some_and(|c| c.ours);
        match over {
            Over::Home if !ours => {
                self.set_drop_target(None);
                self.shelf_comes(n, slot);
            }
            Over::SmooveDrop => {
                let fp = (!aim.id.is_empty()).then(|| aim.id.clone());
                self.set_drop_target(Some(DropHighlight::SmooveDrop(fp)));
                self.drop_comes(n, slot);
            }
            Over::Phone => {
                let serial = (!aim.id.is_empty()).then(|| aim.id.clone());
                self.set_drop_target(Some(DropHighlight::Phone(serial)));
                self.phone_comes(n, slot);
            }
            _ => self.set_drop_target(None),
        }
        if plan(over, true, ours).0 == Rest::Nothing || self.game {
            return;
        }
        // Never so short that something jumps forward under a pointer passing by.
        let time = self.motion.dwell().max(Duration::from_millis(400));
        self.after(Tick::Carry, time.as_millis() as u64);
        if let Some(p) = place {
            let motion = self.motion;
            let _ = self.screens[n].with(&self.st, motion, slot, |cx, s| s.page.wait(cx, p, time));
        }
    }
    /// What is under the pointer and what would happen there. Tells Windows, which shows it on the pointer, and says it in words.
    fn carry_judge(&mut self, news: bool) -> Option<(Over, Aim)> {
        let c = self.carry.as_ref()?;
        let (ours, files) = (c.ours, c.files.is_some());
        let (over, aim, r) = self.under()?;
        let (rest, fall) = plan(over, files, ours);
        crate::drop::verdict(fall != Fall::Nothing, matches!(fall, Fall::Keep | Fall::SmooveDrop | Fall::Phone));
        // Files are only fetched from the program they come from once that matters.
        if (matches!(over, Over::App { .. }) || matches!(self.hover, Some((_, Slot::Bar(Island::Apps), _)))) && !ours && !files {
            crate::drop::want();
        }
        let text = match over {
            Over::Between => tr("Pin {} here").replace("{}", &aim.name),
            Over::Desk => tr("Hold to show the desktop").into(),
            Over::SmooveDrop if !aim.name.is_empty() => tr("Send to {}").replace("{}", &aim.name),
            Over::SmooveDrop => tr("Drop to send via SmooveDrop").into(),
            Over::Phone if !aim.name.is_empty() => tr("Send to {}").replace("{}", &aim.name),
            Over::Phone => tr("Drop to send to phone").into(),
            Over::App { .. } if fall == Fall::OpenWith => format!("{} {}", tr("Open with"), aim.name),
            Over::App { admin: true, windows: 1.., .. } | Over::Window { admin: true } => tr("Runs as administrator: Windows lets nothing be dropped there").into(),
            Over::App { .. } if rest != Rest::Nothing => tr("Hold to bring {} forward").replace("{}", &aim.name),
            Over::App { .. } if files && self.carry.as_ref().is_some_and(|c| c.openers.is_some()) => tr("{} cannot open this").replace("{}", &aim.name),
            _ => String::new(),
        };
        if !text.is_empty() {
            if let Some(m) = self.hover.and_then(|h| self.index(h.0)).map(|n| self.screens[n].m.id) {
                // Over a panel that has opened from it, the words would be in the way.
                if !self.soft || matches!(over, Over::Window { .. }) {
                    self.shown.tip = Some(Panel { what: What::Tip(text), monitor: m, from: r });
                    self.dirty |= topic::VIEW;
                }
            }
        } else if (!news || self.shown.tip.is_some()) && self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
        Some((over, aim))
    }
    fn under(&self) -> Option<(Over, Aim, smooth_core::Rect)> {
        let (win, slot, place) = self.hover?;
        let n = self.index(win)?;
        let on = self.screens[n].m.id;
        let home = crate::overlay::home_island(&self.st, on);
        let spot = place.and_then(|p| self.screens[n].spot(slot, p));
        let r = spot.as_ref().map(|s| s.1).unwrap_or_default();
        let st = &self.st;
        if slot == Slot::Desktop {
            return Some((Over::Desk, Aim::default(), self.screens[n].desktop_rect(st).unwrap_or_default()));
        }
        if let Some(id) = self.carry.as_ref().filter(|c| c.between && slot == Slot::Bar(Island::Apps)).and_then(|c| c.pin.as_ref()) {
            return Some((Over::Between, Aim { name: st.app_name(id), id: id.clone(), ..Default::default() }, r));
        }
        let of = |id: &str| {
            let windows = st.tasks.iter().find(|t| t.id == id).map(|t| t.windows.clone()).unwrap_or_default();
            let a = st.app(id);
            let mut exes: Vec<String> = st.wins.iter().filter(|w| windows.contains(&w.hwnd)).map(|w| w.exe.clone()).collect();
            exes.push(id.into());
            exes.extend(a.map(|a| a.target.clone()));
            Aim { name: st.app_name(id), windows, exes, id: id.into(), place: a.map(|a| a.place.clone()).unwrap_or_default() }
        };
        let judge = |aim: Aim| {
            let admin = aim.windows.first().is_some_and(|h| self.above_us(*h));
            let opens = self.carry.as_ref().and_then(|c| c.openers.as_ref()).is_some_and(|v| v.iter().any(|h| is_it(h, &aim)));
            (Over::App { windows: aim.windows.len(), admin, opens }, aim, r)
        };
        let act = spot.map(|s| s.0.act.clone());
        Some(match &act {
            Some(Act::App(id)) => judge(of(id)),
            Some(Act::FolderLaunch(f, i, _)) => {
                let item = st.folder(*f)?.items.iter().find(|x| x.id == *i)?;
                let id = item.target.strip_prefix("shell:AppsFolder\\").unwrap_or(&item.target);
                let running = st.tasks.iter().find(|t| t.id.eq_ignore_ascii_case(id) || st.wins.iter().any(|w| t.windows.contains(&w.hwnd) && openers::same(&w.exe, id)));
                judge(Aim { name: item.name.clone(), ..of(running.map_or(id, |t| &t.id)) })
            }
            Some(Act::Window(h)) => (Over::Window { admin: self.above_us(*h) }, Aim { windows: vec![*h], ..Default::default() }, r),
            Some(Act::Toggle(What::Widget(Island::Apps) | What::FolderMenu(_)) | Act::FolderEnter(_) | Act::FolderPage(_)) => (Over::Door, Aim::default(), r),
            Some(Act::Fold) if st.face(on).folded => (Over::House, Aim::default(), r),
            Some(Act::SmooveDropPeerSend(fp) | Act::SmooveDropSendPick(fp)) => {
                let name = st.lan_peers.iter().find(|p| p.fingerprint == *fp).map(|p| p.alias.clone()).unwrap_or_default();
                (Over::SmooveDrop, Aim { id: fp.clone(), name, ..Default::default() }, r)
            }
            Some(Act::PhoneLaunch(Some(serial))) => {
                let name = st.adb_devices.iter().find(|d| d.serial == *serial).map(|d| d.model.clone()).unwrap_or_default();
                (Over::Phone, Aim { id: serial.clone(), name, ..Default::default() }, r)
            }
            Some(Act::HomeTab(HomeTab::SmooveDrop)) => (Over::SmooveDrop, Aim::default(), r),
            Some(Act::HomeTab(HomeTab::Phone)) => {
                let first = st.adb_devices.first();
                let aim = Aim { id: first.map(|d| d.serial.clone()).unwrap_or_default(), name: first.map(|d| d.model.clone()).unwrap_or_default(), ..Default::default() };
                (Over::Phone, aim, r)
            }
            _ => match (slot, self.panel()) {
                (Slot::Bar(Island::SmooveDrop), _) | (Slot::Pop, Some(What::Widget(Island::SmooveDrop))) => (Over::SmooveDrop, Aim::default(), r),
                (Slot::Pop, Some(What::Home)) if st.home_tab == HomeTab::SmooveDrop => (Over::SmooveDrop, Aim::default(), r),
                (Slot::Bar(Island::PhoneMirror), _) | (Slot::Pop, Some(What::Widget(Island::PhoneMirror))) => {
                    let first = st.adb_devices.first();
                    let aim = Aim { id: first.map(|d| d.serial.clone()).unwrap_or_default(), name: first.map(|d| d.model.clone()).unwrap_or_default(), ..Default::default() };
                    (Over::Phone, aim, r)
                }
                (Slot::Pop, Some(What::Home)) if st.home_tab == HomeTab::Phone => {
                    let first = st.adb_devices.first();
                    let aim = Aim { id: first.map(|d| d.serial.clone()).unwrap_or_default(), name: first.map(|d| d.model.clone()).unwrap_or_default(), ..Default::default() };
                    (Over::Phone, aim, r)
                }
                (Slot::Bar(i), _) if i == home || i == Island::Shelf => (Over::Home, Aim::default(), r),
                (Slot::Pop, Some(What::Home | What::Widget(Island::Shelf))) => (Over::Home, Aim::default(), r),
                (Slot::Pop | Slot::Sheet, Some(What::Windows(_) | What::Switcher | What::Widget(Island::Apps) | What::FolderMenu(_))) => (Over::Gap, Aim::default(), r),
                _ => (Over::Elsewhere, Aim::default(), r),
            },
        })
    }
    /// Windows lets nothing be dropped into a program that runs as administrator, unless we do too.
    fn above_us(&self, h: isize) -> bool {
        wins::elevated(wins::pid(util::hwnd(h))) && !wins::elevated(std::process::id())
    }

    /// It has rested there long enough.
    pub fn carry_rested(&mut self) {
        let Some(ours) = self.carry.as_ref().map(|c| c.ours) else { return };
        let (Some((over, aim, r)), Some((win, slot, place))) = (self.under(), self.hover) else { return };
        let Some(n) = self.index(win) else { return };
        let mon = self.screens[n].m.id;
        for s in &mut self.screens {
            s.stop_waiting();
        }
        match plan(over, true, ours).0 {
            Rest::Nothing => {}
            Rest::Front => {
                let Some(h) = aim.windows.first().copied() else { return };
                self.hide_tip();
                if self.panel() == Some(&What::Switcher) {
                    self.end_switch();
                } else if self.soft {
                    self.close(false);
                }
                if self.run.hands_off {
                    let _ = std::fs::write(crate::app::file("forward.txt"), h.to_string());
                } else {
                    wins::activate(h);
                }
            }
            Rest::Previews => {
                self.hide_tip();
                self.open_soft(What::Windows(aim.id), mon, r);
            }
            Rest::Open => {
                let act = place.and_then(|p| self.screens[n].spot(slot, p)).map(|s| s.0.act.clone());
                match act {
                    Some(Act::Toggle(w)) => {
                        if self.panel() != Some(&w) && (self.soft || self.shown.panel.is_none()) {
                            self.open_soft(w, mon, r);
                        }
                    }
                    Some(a) => {
                        self.act(a, self.keyboard());
                        // The next page may have something else under the same number.
                        self.hover = None;
                    }
                    None => {}
                }
            }
            // It stays that way: what is let go lies on it.
            Rest::Desktop => {
                self.hide_tip();
                if self.run.hands_off {
                    let _ = std::fs::write(crate::app::file("desktop.txt"), "shown");
                } else {
                    self.bare_desktop();
                }
            }
            // Only for this drag, so it is not written down.
            Rest::Unfold => {
                let on = self.hover.and_then(|h| self.index(h.0)).map_or(self.st.monitor, |n| self.screens[n].m.id);
                self.st.face_mut(on).folded = false;
                if let Some(c) = &mut self.carry {
                    c.unfolded = Some(on);
                }
                self.dirty |= topic::VIEW;
            }
        }
    }

    /// Update the live highlight on SmooveDrop or Phone panels while dragging files.
    fn set_drop_target(&mut self, next: Option<DropHighlight>) {
        if self.st.drop_target != next {
            self.st.drop_target = next;
            self.dirty |= topic::VIEW;
        }
    }
    /// Open SmooveDrop under dragged files so the user can drop straight onto a device card.
    fn drop_comes(&mut self, n: usize, slot: Slot) {
        if self.panel() == Some(&What::Home) && self.over_panel() {
            if self.st.home_tab != HomeTab::SmooveDrop {
                self.tab_was.get_or_insert(self.st.home_tab);
                self.st.home_tab = HomeTab::SmooveDrop;
                if let Some(svc) = &self.smoovedrop {
                    svc.announce_now();
                }
                self.dirty |= topic::VIEW;
            }
            return;
        }
        if slot == Slot::Bar(Island::SmooveDrop) {
            let m = self.screens[n].m.id;
            let what = What::Widget(Island::SmooveDrop);
            let free = self.shown.panel.as_ref().is_none_or(|p| self.soft && (p.what != what || p.monitor != m));
            if let Some(r) = self.screens[n].island(Island::SmooveDrop).filter(|_| free) {
                if let Some(svc) = &self.smoovedrop {
                    svc.announce_now();
                }
                self.open_soft(what, m, r);
            }
        }
    }
    /// Open Phone Mirroring under dragged files so the user can drop straight onto their phone.
    fn phone_comes(&mut self, n: usize, slot: Slot) {
        if self.panel() == Some(&What::Home) && self.over_panel() {
            if self.st.home_tab != HomeTab::Phone {
                self.tab_was.get_or_insert(self.st.home_tab);
                self.st.home_tab = HomeTab::Phone;
                jobs::adb_devices(&self.link);
                self.dirty |= topic::VIEW;
            }
            return;
        }
        if slot == Slot::Bar(Island::PhoneMirror) {
            let m = self.screens[n].m.id;
            let what = What::Widget(Island::PhoneMirror);
            let free = self.shown.panel.as_ref().is_none_or(|p| self.soft && (p.what != what || p.monitor != m));
            if let Some(r) = self.screens[n].island(Island::PhoneMirror).filter(|_| free) {
                jobs::adb_devices(&self.link);
                self.open_soft(what, m, r);
            }
        }
    }

    /// The shelf opens under what is being dragged.
    fn shelf_comes(&mut self, n: usize, slot: Slot) {
        // It was open at something else.
        if self.panel() == Some(&What::Home) && self.st.home_tab == HomeTab::Home && self.over_panel() {
            return self.turn_to_shelf();
        }
        let (what, island) = match slot {
            Slot::Bar(Island::Shelf) => (What::Widget(Island::Shelf), Island::Shelf),
            Slot::Bar(_) => (What::Home, crate::overlay::home_island(&self.st, self.screens[n].m.id)),
            _ => return,
        };
        let m = self.screens[n].m.id;
        let free = self.shown.panel.as_ref().is_none_or(|p| self.soft && (p.what != what || p.monitor != m));
        let Some(r) = self.screens[n].island(island).filter(|_| free) else { return };
        if what == What::Home {
            self.turn_to_shelf();
        }
        self.open_soft(what, m, r);
    }
    /// Only for this drag: afterwards the pill opens where it did before.
    fn turn_to_shelf(&mut self) {
        if self.st.home_tab != HomeTab::Shelf {
            self.tab_was = Some(std::mem::replace(&mut self.st.home_tab, HomeTab::Shelf));
            self.dirty |= topic::VIEW;
        }
    }
    pub fn tab_back(&mut self) {
        if let Some(t) = self.tab_was.take() {
            self.st.home_tab = t;
        }
    }
    /// What was open stays open, so it shows again what it did.
    fn home_again(&mut self) {
        if !self.soft && self.tab_was.is_some() {
            self.tab_back();
            self.dirty |= topic::VIEW;
        }
    }
    fn is_on(&self, win: isize, monitor: isize) -> bool {
        self.index(win).is_some_and(|n| self.screens[n].m.id == monitor)
    }
    /// The pointer is on the open panel, and not on the same pill of another screen.
    fn over_panel(&self) -> bool {
        let Some((h, p)) = self.hover.zip(self.shown.panel.as_ref()) else { return false };
        Some(h.1) == self.panel_slot() && self.is_on(h.0, p.monitor)
    }
    /// A panel grows out of its pill and then is that pill; one without a pill floats.
    pub fn panel_slot(&self) -> Option<Slot> {
        let p = self.shown.panel.as_ref()?;
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        let grown = crate::overlay::grows_from(&self.st, &p.what, p.monitor).map(Slot::Bar).filter(|s| self.screens[n].surface(*s).is_some_and(|x| x.what == p.what));
        Some(grown.unwrap_or(Slot::Pop))
    }
    fn on_shelf(&self) -> bool {
        match self.panel() {
            Some(What::Widget(Island::Shelf)) => true,
            Some(What::Home) => self.st.home_tab == HomeTab::Shelf,
            _ => false,
        }
    }
    /// The shelf lights up where it is held.
    fn light(&mut self, at: Option<(usize, f32, f32)>) {
        if self.st.shelf_drop != at.is_some() {
            self.st.shelf_drop = at.is_some();
            self.dirty |= topic::VIEW;
            if let Some(slot) = self.panel_slot().filter(|_| at.is_none()) {
                for s in &mut self.screens {
                    s.with(&self.st, self.motion, slot, |_, s| {
                        if s.page.held.as_deref() == Some(GLOW) {
                            s.page.held = None;
                        }
                    });
                }
            }
        }
        if let Some(((n, x, y), slot)) = at.zip(self.panel_slot()) {
            let scale = self.screens[n].scale;
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| {
                s.page.held = Some(GLOW.into());
                s.page.carry_to(GLOW, (x - s.rect.x, y - s.rect.y), scale)
            });
        }
    }

    /// Keep it on the shelf. `at`: where it was let go, on the panel; it goes to its place from there.
    pub fn shelve(&mut self, f: Fell, at: Option<(f32, f32)>) -> bool {
        let wanted = f.files.len() + f.link.is_some() as usize + f.text.is_some() as usize;
        self.missed(f.lost);
        let (now, before) = (util::now(), self.st.shelf.items.iter().map(|i| i.id).max().unwrap_or(0));
        let shelf = &mut self.st.shelf;
        let mut new = shelf.add_paths(&f.files, now);
        new += f.link.is_some_and(|(url, title)| shelf.add_link(&url, &title, now)) as usize;
        new += f.text.is_some_and(|t| shelf.add_text(&t, now)) as usize;
        if let Some(l) = f.later {
            self.st.shelf_waits += 1;
            jobs::read_later(&self.link, l, jobs::CameTarget::Shelf);
            self.dirty |= topic::VIEW;
        }
        if new < wanted && self.st.shelf.full() {
            self.say(tr("File Shelf"), tr("The shelf is full. Take something off it first."));
        }
        if new == 0 {
            return false;
        }
        self.unsaved.shelf = true;
        self.after(Tick::Save, 400);
        self.dirty |= topic::VIEW | topic::PILL;
        if let Some((what, slot)) = self.panel().filter(|_| self.on_shelf()).cloned().zip(self.panel_slot()) {
            for s in &mut self.screens {
                let _ = s.with(&self.st, self.motion, slot, |cx, s| s.page.scroll_to(cx, &what, 0.0));
            }
            if let Some(at) = at.filter(|_| !self.motion.reduced) {
                let ids = self.st.shelf.items.iter().map(|i| i.id).filter(|i| *i > before).take(9).collect();
                self.st.shelf_falls = Some(Falls { ids, at, landing: false });
                self.after(Tick::Falls, 30);
            }
        }
        true
    }
    /// Nobody should think that everything is here when it is not.
    pub fn missed(&mut self, n: usize) {
        if n > 0 {
            self.say(tr("File Shelf"), &tr("{} could not be read from the other program").replace("{}", &plural(n as u64, "file", "files", ["fichier", "fichiers"])));
        }
    }
    /// These are no longer on the shelf. Copies that exist only with us go to the Recycle Bin; files of the user stay where they are.
    pub fn unshelve(&mut self, gone: Vec<smooth_core::shelf::ShelfItem>) {
        if gone.is_empty() {
            return;
        }
        let root = crate::incoming::place();
        let real = std::fs::canonicalize(&root).ok();
        let ours = |p: &std::path::Path| {
            // By its name first: to ask a server that is switched off takes long.
            let inside = || p.parent().and_then(|d| std::fs::canonicalize(d).ok()).zip(real.as_ref()).is_some_and(|(d, r)| d != *r && d.starts_with(r));
            smooth_core::stash::safe_stash_path(&root, p) && inside() && std::fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink())
        };
        let list: Vec<String> = gone.into_iter().map(|i| i.path).filter(|p| !p.is_empty() && ours(std::path::Path::new(p))).collect();
        if self.run.hands_off {
            let _ = std::fs::write(file("recycled.txt"), list.join("\n"));
        } else if !list.is_empty() {
            util::thread_sta("shelf-recycle", move || {
                smooth_platform::shell_menu::recycle_quietly(&list);
                for d in list.iter().filter_map(|p| std::path::Path::new(p).parent()) {
                    // Only if nothing is left in it.
                    let _ = std::fs::remove_dir(d);
                }
            });
        }
        self.unsaved.shelf = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::VIEW | topic::PILL;
    }
    /// Send files to a specific SmooveDrop peer, the sole nearby peer, or stage them ready for 1-click send.
    pub fn beam_to(&mut self, peer_fp: Option<String>, files: Vec<String>) {
        if files.is_empty() {
            return;
        }
        if !self.st.cfg.lan_share.enabled {
            self.set(|c| c.lan_share.enabled = true);
        }
        // The one that was meant may be gone by now. Then nobody else gets them, and they wait for a choice.
        let target = match peer_fp {
            Some(fp) => self.st.lan_peers.iter().find(|p| p.fingerprint == fp).cloned(),
            None => (self.st.lan_peers.len() == 1).then(|| self.st.lan_peers[0].clone()),
        };
        match (target, &self.smoovedrop) {
            (Some(peer), Some(svc)) => {
                self.st.lan_staged.clear();
                svc.send_files(peer, files.into_iter().map(Into::into).collect());
                self.dirty |= topic::VIEW;
            }
            _ => {
                self.st.lan_staged = files;
                self.soft = false;
                if self.panel() != Some(&What::Widget(Island::SmooveDrop)) && !(self.panel() == Some(&What::Home) && self.st.home_tab == HomeTab::SmooveDrop) {
                    let m = self.here();
                    self.open(What::Widget(Island::SmooveDrop), Some(m), None);
                }
                if let Some(svc) = &self.smoovedrop {
                    svc.announce_now();
                }
                self.dirty |= topic::VIEW;
            }
        }
    }
    /// Push one or more dropped files directly to a connected Android phone.
    pub fn push_to_phone(&mut self, serial: Option<String>, files: Vec<String>) {
        if files.is_empty() {
            return;
        }
        let dev = match serial {
            Some(s) => self.st.adb_devices.iter().find(|d| d.serial == s).cloned(),
            None => self.st.adb_devices.first().cloned(),
        };
        match dev {
            Some(d) => {
                let count = plural(files.len() as u64, "file", "files", ["fichier", "fichiers"]);
                self.say(&d.model, &tr("Sending {}…").replace("{}", &count));
                jobs::phone_push_files(&self.link, d.serial, files);
            }
            None => {
                jobs::adb_devices(&self.link);
                self.say(tr("Phone Mirroring"), tr("No Android phone connected"));
            }
        }
    }

    pub fn dropped(&mut self, fell: Fell) {
        let found = self.under();
        let (over, aim) = found.map_or((Over::Elsewhere, Aim::default()), |(o, a, _)| (o, a));
        let at = self.hover.zip(self.pointer).filter(|_| self.over_panel()).and_then(|((win, slot, _), (_, x, y))| {
            let r = self.screens[self.index(win)?].surface(slot)?.rect;
            Some((x - r.x, y - r.y))
        });
        let c = self.carry.take().unwrap_or_default();
        let v: Vec<String> = c.openers.iter().flatten().filter(|h| is_it(h, &aim)).cloned().collect();
        let fall = match plan(over, !fell.files.is_empty(), c.ours).1 {
            // Only files can be sent. A link or a text is kept instead.
            Fall::SmooveDrop | Fall::Phone if fell.files.is_empty() && fell.later.is_none() => Fall::Keep,
            f => f,
        };
        match c.pin.filter(|_| fall == Fall::Pin) {
            Some(id) => self.pin_here(id),
            None => self.back_to(c.order),
        }
        self.carry_end(c.unfolded);
        match fall {
            Fall::Nothing | Fall::Pin => {}
            Fall::SmooveDrop => {
                let fp = (!aim.id.is_empty()).then_some(aim.id);
                match fell.later {
                    Some(l) => {
                        self.st.shelf_waits += 1;
                        jobs::read_later(&self.link, l, jobs::CameTarget::SmooveDrop(fp));
                    }
                    None => {
                        self.beam_to(fp, fell.files);
                        self.missed(fell.lost);
                    }
                }
            }
            Fall::Phone => {
                let serial = (!aim.id.is_empty()).then_some(aim.id);
                match fell.later {
                    Some(l) => {
                        self.st.shelf_waits += 1;
                        jobs::read_later(&self.link, l, jobs::CameTarget::Phone(serial));
                    }
                    None => {
                        self.push_to_phone(serial, fell.files);
                        self.missed(fell.lost);
                    }
                }
            }
            Fall::OpenWith => {
                self.close(false);
                wins::let_forward();
                jobs::open_with(&self.link, fell.files, v, self.run.hands_off);
            }
            Fall::Keep => {
                let seen = self.on_shelf();
                if self.shelve(fell, at) && !seen {
                    let name = self.st.shelf.items[0].name.clone();
                    self.say(tr("Added to File Shelf"), &name);
                }
            }
        }
        // Long enough to see where it has gone. Coming off it has already asked for less.
        self.later(Tick::Unhover, 2200);
    }
    /// Is it still being dragged? Nobody says so when it ends somewhere else, or when the program it came from is gone.
    pub fn carried(&mut self) {
        let Some(c) = &self.carry else { return };
        let held = if self.run.hands_off { crate::drop::rehearsed() } else { win::down(VK_LBUTTON) || win::down(VK_RBUTTON) };
        if held || c.ours && crate::take::OURS.load(std::sync::atomic::Ordering::Relaxed) {
            return self.after(Tick::Carried, 200);
        }
        let unfolded = c.unfolded;
        let order = self.carry.take().and_then(|c| c.order);
        self.back_to(order);
        self.carry_end(unfolded);
        self.home_again();
        if self.soft {
            self.after(Tick::Unhover, 350);
        }
    }
    fn carry_end(&mut self, unfolded: Option<isize>) {
        self.light(None);
        self.set_drop_target(None);
        self.cancel(Tick::Carry);
        self.cancel(Tick::Carried);
        self.hide_tip();
        for s in &mut self.screens {
            s.stop_waiting();
        }
        if let Some((win, ..)) = self.hover {
            if let Some(n) = self.index(win) {
                self.point(n, None);
            }
        }
        if let Some(on) = unfolded.filter(|on| self.st.floating(*on)) {
            self.st.face_mut(on).folded = true;
            self.dirty |= topic::VIEW;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_combination_of_what_and_where() {
        for files in [false, true] {
            for ours in [false, true] {
                let keep = if ours { Fall::Nothing } else { Fall::Keep };
                for over in [Over::Home, Over::Elsewhere] {
                    assert_eq!(plan(over, files, ours), (Rest::Nothing, keep));
                }
                assert_eq!(plan(Over::Gap, files, ours), (Rest::Nothing, Fall::Nothing), "not on the X either");
                let send = |f| if ours && !files { Fall::Nothing } else { f };
                assert_eq!(plan(Over::SmooveDrop, files, ours), (Rest::Nothing, send(Fall::SmooveDrop)));
                assert_eq!(plan(Over::Phone, files, ours), (Rest::Nothing, send(Fall::Phone)));
                assert_eq!(plan(Over::Door, files, ours), (Rest::Open, Fall::Nothing));
                assert_eq!(plan(Over::House, files, ours), (Rest::Unfold, Fall::Nothing));
                assert_eq!(plan(Over::Window { admin: false }, files, ours), (Rest::Front, Fall::Nothing));
                assert_eq!(plan(Over::Window { admin: true }, files, ours), (Rest::Nothing, Fall::Nothing));
                for opens in [false, true] {
                    let fall = if opens && files { Fall::OpenWith } else { Fall::Nothing };
                    for (windows, admin, rest) in
                        [(0, false, Rest::Nothing), (1, false, Rest::Front), (2, false, Rest::Previews), (9, false, Rest::Previews), (1, true, Rest::Nothing), (3, true, Rest::Nothing)]
                    {
                        assert_eq!(plan(Over::App { windows, admin, opens }, files, ours), (rest, fall));
                    }
                }
            }
        }
    }
    #[test]
    fn a_place_between_the_icons() {
        // Three icons of 38, 44 apart.
        let v = [(false, 100.0, 38.0), (false, 144.0, 38.0), (false, 188.0, 38.0)];
        assert_eq!(
            [gap(60.0, &v), gap(70.0, &v), gap(84.0, &v), gap(100.0, &v), gap(116.0, &v), gap(122.0, &v), gap(130.0, &v)],
            [Gap::Away, Gap::Here(0), Gap::Here(0), Gap::On, Gap::Here(1), Gap::Here(1), Gap::Here(1)]
        );
        assert_eq!((gap(204.0, &v), gap(218.0, &v), gap(230.0, &v), gap(5.0, &[])), (Gap::Here(3), Gap::Here(3), Gap::Away, Gap::Here(0)));
        // Its own place does not count, and once there it stays.
        let v = [(false, 100.0, 38.0), (true, 144.0, 38.0), (false, 188.0, 38.0)];
        assert_eq!((gap(150.0, &v), gap(172.0, &v), gap(188.0, &v), gap(203.0, &v)), (Gap::Stay, Gap::Here(1), Gap::On, Gap::Here(2)));
        for ours in [false, true] {
            assert_eq!(plan(Over::Between, true, ours), (Rest::Nothing, Fall::Pin));
            assert_eq!(plan(Over::Desk, true, ours), (Rest::Desktop, Fall::Nothing));
        }
    }
    #[test]
    fn an_app_is_found_among_those_that_open_a_file() {
        let program = Aim { name: "Word".into(), exes: vec![r"C:\Program Files\Office\WINWORD.EXE".into(), String::new()], ..Default::default() };
        assert!(is_it(r"c:\program files\office\Winword.exe", &program));
        assert!(!is_it(r"C:\Program Files\Office\EXCEL.EXE", &program) && !is_it("", &program));
        let paint = Aim { name: "Paint".into(), id: "Microsoft.Paint_8wekyb3d8bbwe!App".into(), place: r"C:\Program Files\WindowsApps\Microsoft.Paint_11".into(), ..Default::default() };
        assert!(is_it(r"C:\Program Files\WindowsApps\Microsoft.Paint_11\PaintApp\mspaint.exe", &paint));
        assert!(is_it(r"C:\x\WindowsApps\Microsoft.Paint_8wekyb3d8bbwe\mspaint.exe", &paint) && is_it("paint", &paint));
        assert!(!is_it(r"C:\Program Files\WindowsApps\Microsoft.Paint_112\a.exe", &paint), "another folder that begins the same");
        // An address is no folder.
        let game = Aim { name: "Game".into(), id: "steam:1".into(), place: "steam://run/1".into(), ..Default::default() };
        assert!(!is_it(r"C:\Windows\notepad.exe", &game));
        assert!(!is_it("Photo Viewer", &Aim::default()) && !is_it("", &Aim::default()));
    }
}
