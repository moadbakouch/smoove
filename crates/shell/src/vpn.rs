//! The VPN pill: what it knows, and what its buttons do.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use crate::state::*;
use crate::views::topic;
use smooth_core::config::{Config, Island};
use smooth_core::i18n::tr;
use smooth_core::vpn::{code_in, Kind, Place, Said};
use smooth_platform::{util, vpn};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Vpn {
    pub apps: Vec<vpn::App>,
    pub tunnels: Vec<vpn::Tunnel>,
    /// Since when, if Smoove was there when it began.
    pub since: Option<Instant>,
    pub said: Option<Said>,
    pub places: Vec<Place>,
    pub busy: bool,
    pub error: String,
    /// The address and the country others see.
    pub address: Option<(String, String)>,
    pub looking: bool,
    /// Goes up whenever the way out may be another one.
    turn: u32,
    pub uncovered: bool,
    pub rate: (f64, f64),
    octets: Option<(u64, (u64, u64), Instant)>,
    /// What was last asked for, to connect again.
    last: Option<(Kind, String)>,
}
impl Vpn {
    /// The one the pill is about.
    pub fn kind(&self, c: &Config) -> Option<Kind> {
        let there = |k: &Kind| self.apps.iter().any(|a| a.kind == *k);
        c.vpn.kind.filter(there).or_else(|| self.tunnels.iter().map(|t| t.kind).find(there)).or(self.tunnels.first().map(|t| t.kind)).or(self.apps.first().map(|a| a.kind))
    }
    pub fn app(&self, c: &Config) -> Option<&vpn::App> {
        let k = self.kind(c)?;
        self.apps.iter().find(|a| a.kind == k)
    }
    pub fn tunnel(&self, c: &Config) -> Option<&vpn::Tunnel> {
        let k = self.kind(c)?;
        self.tunnels.iter().find(|t| t.kind == k)
    }
    /// The app itself knows better than its adapter, which may be there without a connection.
    pub fn connected(&self, c: &Config) -> bool {
        self.said.as_ref().map_or_else(|| self.tunnel(c).is_some(), |s| s.connected)
    }
    pub fn code(&self, c: &Config) -> String {
        if !self.connected(c) {
            return String::new();
        }
        let said = self.said.as_ref().map(|s| s.code.clone()).filter(|s| !s.is_empty());
        said.or_else(|| self.address.as_ref().map(|a| a.1.clone()).filter(|s| !s.is_empty())).unwrap_or_else(|| self.tunnel(c).map_or("", |t| code_in(&t.name)).into())
    }
    /// The server, the city or the profile, as far as anybody says.
    pub fn place(&self, c: &Config) -> String {
        let said = self.said.as_ref().map(|s| [s.country.as_str(), s.server.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        if !said.is_empty() {
            return said;
        }
        let named = self.tunnel(c).filter(|t| matches!(t.kind, Kind::WireGuard | Kind::Windows)).map(|t| t.name.clone());
        named.or_else(|| smooth_core::vpn::country(&self.code(c)).map(|c| tr(c).to_string())).unwrap_or_default()
    }
    /// For pictures of it.
    pub fn example() -> Self {
        let app = |kind| vpn::App::named(kind);
        let place = |id: &str, name: &str, sub: &str, code: &str| Place { id: id.into(), name: name.into(), sub: sub.into(), code: code.into() };
        Self {
            apps: [Kind::Proton, Kind::Nord, Kind::Mullvad, Kind::Tailscale, Kind::Warp].map(app).into(),
            tunnels: vec![vpn::Tunnel { kind: Kind::Mullvad, name: "Mullvad".into(), luid: 1 }],
            since: Instant::now().checked_sub(Duration::from_secs(4210)),
            said: Some(Said { connected: true, server: "nl-ams-wg-003".into(), country: "Netherlands".into(), code: "NL".into() }),
            places: vec![
                place("al", "Albania", "", "AL"),
                place("fr", "France", "", "FR"),
                place("fr par", "Paris", "France", "FR"),
                place("nl", "Netherlands", "", "NL"),
                place("nl ams", "Amsterdam", "Netherlands", "NL"),
                place("se", "Sweden", "", "SE"),
                place("se got", "Gothenburg", "Sweden", "SE"),
                place("us nyc", "New York, NY", "United States", "US"),
            ],
            address: Some(("203.0.113.24".into(), "NL".into())),
            rate: (2.4e6, 1.8e5),
            ..Self::default()
        }
    }
    #[cfg(test)]
    pub fn sample() -> Self {
        Self { tunnels: vec![vpn::Tunnel { kind: Kind::Tailscale, name: "Tailscale".into(), luid: 1 }], ..Self::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VpnAct {
    /// Connect or disconnect.
    Turn,
    Again,
    Go(Place),
    Favourite(Place),
    Pick(Kind),
    OpenApp,
    /// Choose files with tunnels for WireGuard.
    Import,
    LookUp,
    Uncover,
}

/// What comes back from the apps.
#[derive(Clone, Debug)]
pub enum VpnNews {
    Here(Vec<vpn::App>, Vec<vpn::Tunnel>),
    Says(Kind, vpn::Answer),
    Done(Result<(), String>),
    /// Asked for at which turn, and what it is.
    Address(u32, Option<(String, String)>),
    Added(usize, usize),
}

pub fn folder() -> PathBuf {
    util::data_dir().join("tunnels")
}
/// Which there are and which are up. Cheap: no app is asked anything.
pub fn detect(link: &Link) {
    let link = link.clone();
    util::thread("vpn-detect", move || link.send(Msg::Vpn(VpnNews::Here(vpn::installed(), vpn::tunnels(&folder())))));
}

impl App {
    fn vpn_ask(&self) {
        let Some(app) = self.st.vpn.app(&self.st.cfg).cloned() else { return };
        if self.run.hands_off {
            return;
        }
        let link = self.link.clone();
        util::thread("vpn-ask", move || link.send(Msg::Vpn(VpnNews::Says(app.kind, vpn::ask(&app, &folder())))));
    }
    fn vpn_address(&mut self) {
        if self.st.vpn.looking || self.run.hands_off {
            return;
        }
        self.st.vpn.looking = true;
        let link = self.link.clone();
        let turn = self.st.vpn.turn;
        util::thread("vpn-address", move || link.send(Msg::Vpn(VpnNews::Address(turn, vpn::look_up()))));
    }
    /// The panel opens: everything may have changed.
    pub fn vpn_opens(&mut self) {
        self.st.vpn.error.clear();
        self.st.vpn.uncovered = false;
        self.st.drafts.remove(&Field::VpnSearch);
        detect(&self.link);
        self.vpn_ask();
        self.later(Tick::Vpn, 0);
    }
    /// Look now, and three more times.
    pub fn vpn_look(&mut self, n: u8) {
        detect(&self.link);
        self.vpn_ask();
        if let Some(ms) = [1000, 2500, 5000].get(n as usize) {
            self.after(Tick::VpnLook(n + 1), *ms);
        }
    }
    /// How fast the tunnel is, for as long as somebody looks.
    pub fn vpn_tick(&mut self) {
        if self.panel() != Some(&What::Widget(Island::Vpn)) {
            self.st.vpn.octets = None;
            return;
        }
        let now = Instant::now();
        if let Some((luid, v)) = self.st.vpn.tunnel(&self.st.cfg).and_then(|t| Some((t.luid, vpn::octets(t.luid)?))) {
            if let Some((was, old, at)) = self.st.vpn.octets.filter(|o| o.0 == luid) {
                let secs = now.saturating_duration_since(at).as_secs_f64().max(0.2);
                let per = |a: u64, b: u64| a.saturating_sub(b) as f64 / secs;
                debug_assert_eq!(was, luid);
                self.st.vpn.rate = (per(v.0, old.0), per(v.1, old.1));
            }
            self.st.vpn.octets = Some((luid, v, now));
            self.dirty |= topic::VIEW;
        } else {
            (self.st.vpn.octets, self.st.vpn.rate) = (None, (0.0, 0.0));
        }
        self.after(Tick::Vpn, 1000);
    }
    fn vpn_order(&mut self, what: vpn::Order) {
        let Some(app) = self.st.vpn.app(&self.st.cfg).cloned().filter(|_| !self.st.vpn.busy && !self.run.hands_off) else { return };
        if !app.kind.obeys() {
            return self.vpn(VpnAct::OpenApp);
        }
        if let vpn::Order::Connect(to) = &what {
            self.st.vpn.last = Some((app.kind, to.clone()));
        }
        // Another server has another address.
        (self.st.vpn.busy, self.st.vpn.error, self.st.vpn.address) = (true, String::new(), None);
        self.st.vpn.turn += 1;
        self.dirty |= topic::VIEW | topic::NET;
        let (link, now) = (self.link.clone(), self.st.vpn.tunnels.clone());
        util::thread("vpn-order", move || link.send(Msg::Vpn(VpnNews::Done(vpn::order(&app, &what, &now, &folder())))));
    }
    /// Where a plain click on Connect goes: where it went last, or the first favourite.
    fn vpn_usual(&self, kind: Kind) -> Option<String> {
        let last = self.st.vpn.last.as_ref().filter(|l| l.0 == kind).map(|l| l.1.clone());
        let liked = self.st.cfg.vpn.favourites.iter().find(|f| f.kind == kind).map(|f| f.place.id.clone());
        let only = self.st.vpn.places.first().filter(|_| kind.needs_place()).map(|p| p.id.clone());
        last.or(liked).or(only).or((!kind.needs_place()).then(String::new))
    }
    pub fn vpn(&mut self, a: VpnAct) {
        let kind = self.st.vpn.kind(&self.st.cfg);
        match a {
            VpnAct::Turn if self.st.vpn.connected(&self.st.cfg) => self.vpn_order(vpn::Order::Disconnect),
            VpnAct::Turn | VpnAct::Again => {
                if let Some(to) = kind.and_then(|k| self.vpn_usual(k)) {
                    self.vpn_order(vpn::Order::Connect(to));
                }
            }
            VpnAct::Go(p) => self.vpn_order(vpn::Order::Connect(p.id)),
            VpnAct::Favourite(p) => {
                if let Some(k) = kind {
                    self.set(move |c| c.vpn.turn_favourite(k, p));
                }
            }
            VpnAct::Pick(k) => {
                (self.st.vpn.said, self.st.vpn.places, self.st.vpn.error, self.st.vpn.octets) = (None, vec![], String::new(), None);
                self.set(move |c| c.vpn.kind = Some(k));
                self.vpn_ask();
            }
            VpnAct::OpenApp => {
                if let Some(app) = self.st.vpn.app(&self.st.cfg) {
                    let to = if app.kind == Kind::Windows { "ms-settings:network-vpn".to_string() } else { app.app.to_string_lossy().into_owned() };
                    self.act(Act::Url(to), self.keyboard());
                }
            }
            VpnAct::Import => {
                let link = self.link.clone();
                util::thread("vpn-files", move || {
                    let files = crate::pick::several("WireGuard", "*.conf");
                    if !files.is_empty() {
                        link.send(Msg::Vpn(VpnNews::Added(vpn::take_in(&files, &folder()), files.len())));
                    }
                });
            }
            VpnAct::LookUp => self.vpn_address(),
            VpnAct::Uncover => self.st.vpn.uncovered ^= true,
        }
        self.dirty |= topic::VIEW | topic::NET;
    }
    pub fn vpn_news(&mut self, n: VpnNews) {
        match n {
            VpnNews::Here(apps, tunnels) => {
                let was = self.st.vpn.tunnel(&self.st.cfg).cloned();
                let first = self.st.vpn.apps.is_empty() && self.st.vpn.tunnels.is_empty();
                let same = self.st.vpn.apps == apps && self.st.vpn.tunnels == tunnels;
                (self.st.vpn.apps, self.st.vpn.tunnels) = (apps, tunnels);
                let now = self.st.vpn.tunnel(&self.st.cfg).cloned();
                if was != now {
                    self.st.vpn.since = (now.is_some() && !first).then(Instant::now);
                    (self.st.vpn.address, self.st.vpn.octets) = (None, None);
                    self.st.vpn.turn += 1;
                    if now.is_some() && self.st.cfg.vpn.look_up {
                        // The way out is not open from the first moment on.
                        self.after(Tick::VpnAddress, 1500);
                    }
                }
                if was != now {
                    // It was true of the other one.
                    self.st.vpn.said = None;
                }
                let seen = self.st.cfg.bar.order.contains(&Island::Vpn) || self.panel() == Some(&What::Widget(Island::Vpn));
                if (seen || self.st.cfg.bar.order.contains(&Island::Network)) && (was != now || first) {
                    self.vpn_ask();
                }
                if same {
                    return;
                }
            }
            VpnNews::Says(kind, a) => {
                if self.st.vpn.kind(&self.st.cfg) != Some(kind) {
                    return;
                }
                (self.st.vpn.said, self.st.vpn.places) = (a.said, a.places);
            }
            VpnNews::Done(r) => {
                self.st.vpn.busy = false;
                if let Err(e) = r {
                    self.st.vpn.error = if e.is_empty() { tr("That did not work. Try it in the app itself.").into() } else { e };
                }
                self.vpn_look(0);
                if self.st.cfg.vpn.look_up {
                    self.later(Tick::VpnAddress, 2500);
                }
            }
            VpnNews::Address(turn, a) => {
                self.st.vpn.looking = false;
                if turn != self.st.vpn.turn {
                    // It was the address of before.
                    if self.st.cfg.vpn.look_up && !self.st.vpn.busy {
                        self.later(Tick::VpnAddress, 1500);
                    }
                    return;
                }
                if a.is_none() && self.panel() == Some(&What::Widget(Island::Vpn)) {
                    self.st.vpn.error = tr("The address could not be found out").into();
                }
                self.st.vpn.address = a;
            }
            VpnNews::Added(n, of) => {
                self.st.vpn.error = if n == of { String::new() } else { tr("Some files are no tunnels for WireGuard, or contain commands. They were left out.").into() };
                if n > 0 && self.st.vpn.apps.iter().any(|a| a.kind == Kind::WireGuard) {
                    self.vpn(VpnAct::Pick(Kind::WireGuard));
                }
            }
        }
        self.dirty |= topic::VIEW | topic::NET;
    }
    pub fn vpn_look_up_later(&mut self) {
        if self.st.vpn.connected(&self.st.cfg) {
            self.vpn_address();
        }
    }
}

/// How long it has been up, as on a clock.
pub fn lasted(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
