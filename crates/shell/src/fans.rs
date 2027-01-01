//! Temperatures and fans: when they are read, when somebody is told, and starting the program that turns the fans.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use crate::state::*;
use crate::views::topic;
use smooth_core::config::{Config, Island};
use smooth_core::fans::{bend, Chip, Fan, Plan, Preset, Reading, Rule, GUARD, HEAT};
use smooth_core::i18n::tr;
use smooth_platform::{fans, util};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

/// The program that turns the fans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Work {
    #[default]
    Off,
    /// Windows asks whether it may.
    Asking,
    On,
    /// Nobody allowed it yet, in this run of Smoove.
    Waits,
    /// The card did not take it.
    Refused,
    /// A fan stood still.
    Stalled,
}
#[derive(Clone, Debug, Default)]
pub struct Fans {
    pub now: Reading,
    /// The processor and the graphics card, a little while back.
    pub past: VecDeque<(f32, f32)>,
    pub work: Work,
    /// What was asked for before the warning was read.
    pub ask: Option<(String, Preset)>,
    /// The fan whose curve is open.
    pub open: Option<String>,
    /// The one that runs has no more rights than Smoove, so the cards wait.
    pub small: bool,
    /// A card kept a fixed speed from the Smoove before this one.
    pub left: bool,
    /// How often in a row a fan of the board was not there though it has a speed from here.
    gone: u8,
    again: bool,
    told: Option<Instant>,
    /// How often in a row it was too hot.
    hot: u8,
}
impl Fans {
    pub fn cpu(&self) -> Option<f32> {
        self.now.of(Chip::Cpu)
    }
    pub fn gpu(&self) -> Option<f32> {
        self.now.of(Chip::Gpu)
    }
    /// The monitor ended while a fan of the board had a speed from here.
    pub fn lost(&self, c: &Config) -> bool {
        self.work == Work::On && c.fans.active() && c.fans.rules.iter().any(|r| r.id.starts_with('/') && r.preset != Preset::Auto && !self.now.fans.iter().any(|f| f.id == r.id))
    }
    /// For pictures of it.
    pub fn example(monitor: bool) -> Self {
        use smooth_core::fans::Heat;
        let heat = |chip, name: &str, temp| Heat { chip, name: name.into(), temp };
        let fan = |id: &str, name: &str, rpm: &[u32], percent, min, temp, obeys| Fan {
            id: id.into(),
            name: name.into(),
            rpm: rpm.into(),
            percent: Some(percent),
            min,
            temp: Some(temp),
            obeys,
            ..Fan::default()
        };
        let mut now =
            Reading { heats: vec![heat(Chip::Gpu, "GeForce RTX 4060 Ti", 61.0), heat(Chip::Outer, "", 39.0)], fans: vec![fan("nv:0", "GeForce RTX 4060 Ti", &[1373, 1345], 46, 30, 61.0, true)] };
        if monitor {
            now.heats[1] = heat(Chip::Cpu, "", 72.0);
            now.fans.push(fan("/c/0", "CPU Fan", &[1420], 52, 0, 72.0, true));
            now.fans.push(fan("/c/1", "System Fan #1", &[880], 40, 0, 72.0, false));
        }
        let wave = |i: u32, a: f32| a + (i as f32 * 0.5).sin() * 4.0 + i as f32 * 0.3;
        Self { now, past: (0..60).map(|i| (wave(i, 50.0), wave(i + 5, 42.0))).collect(), work: Work::On, ..Self::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FanAct {
    Preset(String, Preset),
    /// The warning was read.
    Accept,
    Decline,
    /// Ask Windows again.
    Start,
    AllAuto,
    Curve(String),
}

/// Reads whenever it is asked, and lets go of the drivers as soon as nobody asks any more.
pub fn reader(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    util::thread("temperatures", move || {
        let mut s = fans::Sensor::open();
        while rx.recv().is_ok() {
            while rx.try_recv().is_ok() {}
            link.send(Msg::Fans(s.read()));
        }
    });
    tx
}

impl App {
    /// Whether anybody wants to know how hot it is. In a game only the warning does.
    pub fn heat_demand(&mut self, widget: Option<Island>, bar: bool) {
        let seen = matches!(widget, Some(Island::Fans | Island::Cpu)) || bar && self.st.cfg.bar.order.contains(&Island::Fans);
        let need = seen || self.st.cfg.fans.warn;
        if need && self.heat.is_none() {
            self.heat = Some(reader(&self.link));
            self.later(Tick::Heat, 0);
        } else if !need && self.heat.is_some() {
            self.heat = None;
            self.cancel(Tick::Heat);
        }
    }
    pub fn heat_tick(&mut self) {
        let Some(tx) = &self.heat else { return };
        let _ = tx.send(());
        let close = matches!(self.panel(), Some(What::Widget(Island::Fans | Island::Cpu)));
        self.after(Tick::Heat, if close { 1500 } else { 4000 });
    }
    pub fn heat_news(&mut self, now: Reading) {
        let f = &mut self.st.fans;
        let cpu = now.of(Chip::Cpu).or(now.of(Chip::Outer)).unwrap_or_default();
        f.past.push_back((cpu, now.of(Chip::Gpu).unwrap_or_default()));
        while f.past.len() > 60 {
            f.past.pop_front();
        }
        if f.now != now {
            f.now = now;
            self.dirty |= topic::STATS;
        }
        self.heat_warn();
        let gone = self.st.fans.lost(&self.st.cfg);
        self.st.fans.gone = if gone { self.st.fans.gone.saturating_add(1) } else { 0 };
        if self.st.fans.gone == 3 {
            self.say(tr("LibreHardwareMonitor is gone"), tr("Nobody looks after the fans of the board now. Start it again, or restart the PC."));
        }
    }
    /// Three times in a row, so that a single wrong number wakes nobody up, and not again for a while.
    fn heat_warn(&mut self) {
        let c = self.st.cfg.fans.clone();
        let (cpu, gpu) = (self.st.fans.cpu(), self.st.fans.gpu());
        let guard = c.active() && self.st.fans.work == Work::On;
        let over = |t: Option<f32>, warn: u8| t.filter(|t| c.warn && *t >= warn as f32);
        let hot = over(gpu, c.warn_gpu).map(|t| (tr("Graphics card"), t)).or(over(cpu, c.warn_cpu).map(|t| (tr("Processor"), t)));
        let kept = self.st.fans.now.fans.iter().filter(|f| guard && c.rule(&f.id).preset != Preset::Auto).filter_map(|f| f.temp).any(|t| t >= c.guard as f32);
        if hot.is_none() && !kept {
            self.st.fans.hot = 0;
            return;
        }
        self.st.fans.hot = self.st.fans.hot.saturating_add(1);
        if self.st.fans.hot < 3 || self.st.fans.told.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
            return;
        }
        self.st.fans.told = Some(Instant::now());
        let (what, t) = hot.unwrap_or_else(|| if gpu >= cpu { (tr("Graphics card"), gpu.unwrap_or_default()) } else { (tr("Processor"), cpu.unwrap_or_default()) });
        let body = if kept { tr("The fans turn at full speed until it is cooler.") } else { tr("Check the fans and the dust in them, or close what keeps it busy.") };
        self.say(&format!("{what}: {t:.0} °C"), body);
    }

    /// The settings changed, or Smoove just started. Only a click lets Windows ask.
    pub fn sync_fans(&mut self, clicked: bool) {
        if self.run.hands_off {
            return;
        }
        if self.st.cfg.fans.accepted && self.st.cfg.fans.pc != this_pc() {
            // Settings from another PC, where these were other fans.
            return self.set(|c| (c.fans.accepted, c.fans.rules) = (false, vec![]));
        }
        let c = &self.st.cfg.fans;
        let card = |r: &Rule| r.id.starts_with("nv:");
        // The monitor is also told which fans are its own again.
        let rules: Vec<Rule> = if c.accepted { c.rules.iter().filter(|r| r.preset != Preset::Auto || !card(r)).cloned().collect() } else { vec![] };
        let set = |r: &&Rule| r.preset != Preset::Auto;
        let left = self.st.fans.left;
        let (cards, others) = (rules.iter().filter(set).any(card), rules.iter().filter(set).any(|r| !card(r)));
        let mut plan = Plan { admin: false, rules, guard: c.guard };
        if matches!(self.st.fans.work, Work::On | Work::Asking) {
            // It stays for the next change, asleep. That way Windows asks only once.
            if self.st.fans.small && cards && clicked {
                // Another one with more rights takes its place as soon as it is gone.
                (plan.admin, self.st.fans.again) = (true, true);
            }
            self.fan_plan(&plan);
            return;
        }
        let admin = (cards || left) && clicked;
        if !admin && !others {
            self.st.fans.work = if cards { Work::Waits } else { Work::Off };
            self.fan_plan(&plan);
            return;
        }
        if !self.fan_plan(&plan) {
            self.st.fans.work = Work::Refused;
            return;
        }
        (self.st.fans.work, self.st.fans.small) = (Work::Asking, !admin);
        let link = self.link.clone();
        util::thread("fan-work", move || {
            let code = fans::work(admin, || link.send(Msg::FanWork(Work::On)));
            link.send(Msg::FanWork(match code {
                None | Some(fans::NEEDS_ADMIN) => Work::Waits,
                Some(fans::REFUSED) => Work::Refused,
                Some(fans::STALLED) => Work::Stalled,
                _ => Work::Off,
            }));
        });
    }
    /// The last Smoove may have been ended together with everybody who gives the fans back.
    pub fn fans_left(&self) {
        if self.run.hands_off || !mark().exists() {
            return;
        }
        let link = self.link.clone();
        util::thread("fans-left", move || {
            // The one from before may be just about to do it.
            std::thread::sleep(Duration::from_secs(5));
            if fans::left_behind() {
                link.send(Msg::FansLeft);
            } else {
                let _ = std::fs::remove_file(mark());
            }
        });
    }
    pub fn fans_were_left(&mut self) {
        if matches!(self.st.fans.work, Work::On | Work::Asking) {
            return;
        }
        self.st.fans.left = true;
        self.say(tr("A fan of your graphics card has a fixed speed"), tr("It does not get faster with the heat. Open Temperatures and fans to give it back."));
        self.dirty |= topic::VIEW;
    }
    /// Windows ends. Everybody else is ended in any order, so the fans go back first.
    pub fn fans_end(&mut self) {
        if self.st.fans.work == Work::On && self.fan_plan(&Plan { guard: self.st.cfg.fans.guard, ..Plan::default() }) {
            std::thread::sleep(Duration::from_millis(700));
        }
    }
    fn fan_plan(&mut self, p: &Plan) -> bool {
        if self.fan_line.is_none() {
            if p.rules.is_empty() {
                return true;
            }
            self.fan_line = fans::Line::open();
        }
        let ok = self.fan_line.as_ref().is_some_and(|l| l.plan(p));
        self.cancel(Tick::FanPlan);
        if !ok {
            self.after(Tick::FanPlan, 2000);
        }
        ok
    }
    pub fn fan_work(&mut self, w: Work) {
        self.st.fans.work = w;
        if w == Work::On && !self.st.fans.small {
            // Stays until a start at which no card is found with a fixed speed.
            let _ = std::fs::write(mark(), "");
            self.st.fans.left = false;
        }
        if w == Work::Stalled {
            self.say(tr("A fan stood still"), tr("It does not turn at the speed you chose, so all fans go back to automatic. Choose a higher one."));
        }
        if w != Work::On {
            let small = std::mem::take(&mut self.st.fans.small);
            if std::mem::take(&mut self.st.fans.again) {
                self.sync_fans(true);
            } else if w == Work::Waits && !small {
                // Not allowed. What needs no permission goes on.
                self.sync_fans(false);
            }
        }
        self.dirty |= topic::VIEW | topic::STATS;
    }
    pub fn fan(&mut self, a: FanAct) {
        match a {
            FanAct::Preset(id, p) if p != Preset::Auto && !self.st.cfg.fans.accepted => self.st.fans.ask = Some((id, p)),
            FanAct::Preset(id, p) => {
                self.set(move |c| c.fans.change(&id, |r| r.preset = p));
                if self.st.fans.work != Work::On || self.st.fans.small {
                    self.sync_fans(true);
                }
            }
            FanAct::Accept => {
                if let Some((id, p)) = self.st.fans.ask.take() {
                    // Whoever turns fans by hand wants to know when it gets hot.
                    self.set(|c| (c.fans.accepted, c.fans.warn, c.fans.pc) = (true, true, this_pc()));
                    self.fan(FanAct::Preset(id, p));
                }
            }
            FanAct::Decline => self.st.fans.ask = None,
            FanAct::Start => self.sync_fans(true),
            FanAct::AllAuto => self.set(|c| c.fans.rules.iter_mut().for_each(|r| r.preset = Preset::Auto)),
            FanAct::Curve(id) => {
                let open = self.st.fans.open.as_ref() == Some(&id);
                self.st.fans.open = (!open).then(|| id.clone());
                if !open && self.st.cfg.fans.rule(&id).preset != Preset::Curve {
                    self.fan(FanAct::Preset(id, Preset::Curve));
                }
            }
        }
        self.dirty |= topic::VIEW | topic::STATS;
    }
    pub fn fan_slide(&mut self, s: Slide, v: f32) {
        let between = |(a, b): (u8, u8)| (a as f32 + (b - a) as f32 * v).round() as u8;
        match s {
            Slide::FanSpeed(i) => {
                let Some(f) = self.st.fans.now.fans.iter().find(|f| f.key() == i).cloned() else { return };
                if !self.st.cfg.fans.accepted {
                    return self.fan(FanAct::Preset(f.id, Preset::Manual));
                }
                let p = ((v * 100.0).round() as u8).clamp(f.slowest(), 100);
                self.set(move |c| c.fans.change(&f.id, |r| (r.preset, r.percent) = (Preset::Manual, p)));
            }
            Slide::CurveHeat(i) | Slide::CurveSpeed(i) => {
                let Some(id) = self.st.fans.open.clone() else { return };
                let (heat, part) = if matches!(s, Slide::CurveHeat(_)) { (Some(between(HEAT)), None) } else { (None, Some(between((0, 100)))) };
                self.set(move |c| c.fans.change(&id, |r| (r.preset, r.curve) = (Preset::Curve, bend(r.curve, i as usize, heat, part))));
            }
            Slide::FanGuard => self.set(|c| c.fans.guard = between((GUARD.0, GUARD.1))),
            Slide::WarnCpu => self.set(|c| c.fans.warn_cpu = between(smooth_core::fans::FanCfg::WARN)),
            Slide::WarnGpu => self.set(|c| c.fans.warn_gpu = between(smooth_core::fans::FanCfg::WARN)),
            _ => {}
        }
        self.dirty |= topic::VIEW | topic::STATS;
    }
}
fn mark() -> std::path::PathBuf {
    crate::app::file("fans-held")
}
/// A number for this PC that says nothing about it, only to notice another one.
fn this_pc() -> String {
    let id = util::reg_text(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Cryptography", "MachineGuid").unwrap_or_default();
    format!("{:08x}", Fan { id, ..Fan::default() }.key())
}
/// Everything that says something about it, in one line.
pub fn told(st: &State) -> String {
    let one = |n: &str, t: Option<f32>| t.map(|t| format!("{n} {t:.0} °C"));
    let all: Vec<String> = [one("CPU", st.fans.cpu()), one("SoC", st.fans.now.of(Chip::Outer)), one("GPU", st.fans.gpu())].into_iter().flatten().collect();
    if all.is_empty() {
        tr("No temperatures yet").into()
    } else {
        all.join(", ")
    }
}
/// How many of them are not as the maker wants them.
pub fn changed(c: &Config) -> usize {
    if c.fans.accepted {
        c.fans.rules.iter().filter(|r| r.preset != Preset::Auto).count()
    } else {
        0
    }
}
