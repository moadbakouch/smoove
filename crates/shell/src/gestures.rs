//! Fingers on the touchpad: what they do, and pad_try them out in the settings.
use crate::acts::At;
use crate::app::App;
use crate::jobs::Msg;
use crate::state::*;
use crate::ui::g;
use crate::views::topic;
use smooth_core::config::{Island, NotesPlace};
use smooth_core::gestures::{sendable, Deed, Dir, Event, Gesture};
use smooth_core::i18n::tr;
use smooth_core::shortcuts::Combo;
use smooth_platform::trackpad::{self, Pad};
use smooth_platform::{keys, media, power, shell_menu::SnapHalf, wins};
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DELETE, VK_ESCAPE};

/// What is shown while somebody tries it out. Nothing else happens then.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadTry {
    pub fingers: u8,
    pub last: Option<Event>,
}

pub fn gesture_name(x: Gesture) -> &'static str {
    use {Dir::*, Gesture::*};
    match x {
        Swipe(4, Left) => tr("Four fingers to the left"),
        Swipe(4, Right) => tr("Four fingers to the right"),
        Swipe(4, Up) => tr("Four fingers up"),
        Swipe(4, Down) => tr("Four fingers down"),
        Swipe(_, Left) => tr("Three fingers to the left"),
        Swipe(_, Right) => tr("Three fingers to the right"),
        Swipe(_, Up) => tr("Three fingers up"),
        Swipe(_, Down) => tr("Three fingers down"),
        Tap(4) => tr("Tap with four fingers"),
        Tap(_) => tr("Tap with three fingers"),
        PinchIn => tr("Three fingers together"),
        PinchOut => tr("Three fingers apart"),
    }
}
pub fn gesture_glyph(x: Gesture) -> char {
    use {Dir::*, Gesture::*};
    match x {
        Swipe(_, Left) => g::LEFT,
        Swipe(_, Right) => g::RIGHT,
        Swipe(_, Up) => g::UP,
        Swipe(_, Down) => g::DOWN,
        Tap(_) => g::TAP,
        PinchIn => g::MINIMIZE,
        PinchOut => g::RESIZE,
    }
}
pub fn deed_name(d: Deed) -> String {
    use Deed::*;
    match d {
        Nothing => tr("Nothing"),
        Keys(k) => return k.label(),
        DesktopLeft => tr("Desktop to the left"),
        DesktopRight => tr("Desktop to the right"),
        StageNext => tr("Next stage"),
        StageBack => tr("Previous stage"),
        Stage => tr("StageFlow on or off"),
        Switcher => tr("Window switcher"),
        ShowDesktop => tr("Show desktop"),
        Minimize => tr("Minimise"),
        Maximize => tr("Maximise or restore"),
        CloseWindow => tr("Close window"),
        SnapLeft => tr("Window to the left half"),
        SnapRight => tr("Window to the right half"),
        Start => tr("Start and search"),
        Quick => tr("Quick settings"),
        Pill => tr("Main pill"),
        Clipboard => tr("Clipboard"),
        Shelf => tr("File Shelf"),
        SmooveDrop => "SmooveDrop",
        Phone => tr("Phone Mirroring"),
        Notifications => tr("Notifications"),
        PlayPause => tr("Play or pause"),
        Next => tr("Next track"),
        Previous => tr("Previous track"),
        Mute => tr("Mute"),
        Louder => tr("Louder"),
        Quieter => tr("Quieter"),
        Brighter => tr("Brighter"),
        Darker => tr("Darker"),
        Screenshot => tr("Screenshot"),
    }
    .into()
}
pub fn event_name(c: &smooth_core::gestures::GestureConfig, e: Event) -> String {
    match e {
        Event::Did(x) => format!("{}: {}", gesture_name(x), deed_name(c.deeds.of(x))),
        Event::Sound(_) => tr("Slide to the side: volume").into(),
        Event::Light(_) => tr("Slide up or down: brightness").into(),
    }
}

impl App {
    /// Listen to the touchpad, or stop that. Windows' own gestures are only quiet while Smoove has some.
    pub fn sync_trackpad(&mut self) {
        self.st.touchpad = trackpad::present();
        let c = &self.st.cfg.gestures;
        let mine = !self.run.trial && !self.run.hands_off;
        let on = mine && c.enabled && !self.game;
        trackpad::SHOW.store(on && self.st.pad_try.is_some(), Relaxed);
        if on {
            trackpad::start(c.clone(), self.link.post(Msg::Pad));
        } else {
            trackpad::stop();
        }
        if mine {
            trackpad::want_quiet(c.enabled && c.quiet_windows);
        }
        if !on {
            self.st.pad_try = None;
        }
    }
    /// Nobody waits for keys or fingers in the settings any more.
    pub fn pad_done(&mut self) {
        self.record_gesture(None);
        self.try_gestures(false);
    }
    pub fn try_gestures(&mut self, on: bool) {
        if self.st.pad_try.is_some() != on {
            self.st.pad_try = on.then(PadTry::default);
            self.sync_trackpad();
            self.dirty |= topic::VIEW;
        }
    }
    pub fn pad(&mut self, p: Pad) {
        if let Some(t) = &mut self.st.pad_try {
            match p {
                Pad::Fingers(n) => t.fingers = n,
                Pad::Event(e) => t.last = Some(e),
            }
            self.dirty |= topic::VIEW;
            return;
        }
        let Pad::Event(e) = p else { return };
        if self.game || self.run.hands_off || !self.st.cfg.gestures.enabled {
            return;
        }
        // Smoove may stay in games if somebody wants that, but the fingers belong to the game.
        let front = smooth_platform::wins::foreground();
        if !self.st.cfg.games.step_aside && self.plays(front, smooth_platform::wins::fullscreen(front).is_some()).2 {
            return;
        }
        match e {
            Event::Did(x) => self.deed(self.st.cfg.gestures.deeds.of(x)),
            Event::Sound(n) => self.volume(n * 2),
            Event::Light(n) => self.lighter(n as f32 * 0.04),
        }
    }
    fn lighter(&mut self, by: f32) {
        let here = self.here();
        let Some(s) = self.st.screens.iter().find(|s| s.monitor == here).or(self.st.screens.first()) else {
            // Nobody has asked the screens yet. The next one finds them.
            let _ = self.to.light.send(power::Cmd::Refresh);
            return;
        };
        let (m, v) = (s.monitor, (s.level + by).clamp(0.0, 1.0));
        self.slide_to(&Slide::Brightness(m), v);
    }
    /// The stage that comes after this one, always in the same order.
    fn next_stage(&mut self, back: bool) {
        let here = self.here();
        let now = self.stage_mgr.active_group_id(here);
        let mut all: Vec<u64> = self.stage_mgr.strip_groups(here).iter().map(|x| x.id).chain(now).collect();
        all.sort_unstable();
        all.dedup();
        if all.is_empty() {
            return;
        }
        let at = now.and_then(|n| all.iter().position(|x| *x == n)).unwrap_or(0);
        let to = (at + if back { all.len() - 1 } else { 1 }) % all.len();
        self.stage_switch_group(here, all[to]);
    }
    fn deed(&mut self, d: Deed) {
        use Deed::*;
        let here = self.here();
        let at: At = self.keyboard();
        let front = wins::root_owner(wins::foreground());
        // Only a window of the user, never the bar or something that fills the screen.
        let window = Some(front).filter(|h| self.st.wins.iter().any(|w| w.hwnd == *h));
        let press = |k: &str| {
            if let Some(k) = Combo::parse(k) {
                keys::send(k);
            }
        };
        match d {
            Nothing => {}
            Keys(k) => keys::send(k),
            DesktopLeft => press("ctrl+win+left"),
            DesktopRight => press("ctrl+win+right"),
            StageNext => self.next_stage(false),
            StageBack => self.next_stage(true),
            Stage => self.stage_toggle(),
            Switcher => self.key(keys::Key::SwitchStay),
            ShowDesktop => self.act(Act::ShowDesktop, at),
            Minimize => window.into_iter().for_each(wins::minimize),
            Maximize => {
                if let Some(h) = window {
                    let big = wins::frame_info(h).is_some_and(|f| f.1);
                    wins::command(h, if big { wins::Command::Restore } else { wins::Command::Maximize });
                }
            }
            CloseWindow => window.into_iter().for_each(wins::close),
            SnapLeft | SnapRight => {
                if let Some(h) = window {
                    self.act(Act::TitlebarSnap(h, if d == SnapLeft { SnapHalf::Left } else { SnapHalf::Right }), at);
                }
            }
            Start => self.key(keys::Key::Search),
            Quick => self.key(keys::Key::Quick),
            Clipboard => self.key(keys::Key::Clips),
            Pill => self.act(Act::Toggle(What::Home), at),
            Shelf => self.act(Act::OpenInMainPill(HomeTab::Shelf), at),
            SmooveDrop => self.act(Act::OpenInMainPill(HomeTab::SmooveDrop), at),
            Phone => self.act(Act::OpenInMainPill(HomeTab::Phone), at),
            Notifications => {
                let on_bar = self.st.cfg.alerts.center != NotesPlace::Home && self.st.cfg.bar.order.contains(&Island::Notifications);
                let what = if on_bar { What::Notifications } else { What::Home };
                self.open(what, Some(here), None);
            }
            PlayPause => self.act(Act::Media(media::Cmd::Toggle), at),
            Next => self.act(Act::Media(media::Cmd::Next), at),
            Previous => self.act(Act::Media(media::Cmd::Prev), at),
            Mute => self.key(keys::Key::Mute),
            Louder => self.volume(4),
            Quieter => self.volume(-4),
            Brighter => self.lighter(0.1),
            Darker => self.lighter(-0.1),
            Screenshot => press("win+shift+s"),
        }
    }
    /// Wait for the keys this gesture shall press, or stop waiting.
    pub fn record_gesture(&mut self, x: Option<Gesture>) {
        self.record_keys(None);
        if self.st.gesture_keys != x {
            self.st.gesture_keys = x;
            self.sync_keys();
            self.dirty |= topic::VIEW;
        }
    }
    /// Pressed while it waits for them. False: nobody did.
    pub fn gesture_recorded(&mut self, k: Combo) -> bool {
        let Some(x) = self.st.gesture_keys else { return false };
        let cancel = k.mods == 0 && [VK_ESCAPE.0, VK_BACK.0, VK_DELETE.0].contains(&k.vk);
        if cancel {
            self.record_gesture(None);
        } else if sendable(k) {
            self.record_gesture(None);
            self.set(move |c| c.gestures.deeds.put(x, Deed::Keys(k)));
        }
        true
    }
}
