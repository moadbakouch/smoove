//! The panel of the VPN pill.
use super::widgets::title_settings;
use crate::state::*;
use crate::ui::{Kind as Kind2, *};
use crate::vpn::{lasted, VpnAct};
use smooth_core::i18n::tr;
use smooth_core::qos::format_live_rate;
use smooth_core::vpn::{country, listed, Kind, Place};
use smooth_core::{rect, Rect};

const ROW: f32 = 42.0;
const GAP: f32 = 10.0;

/// The ones to choose from, as they are searched for now.
fn shown(st: &State) -> Vec<Place> {
    let Some(kind) = st.vpn.kind(&st.cfg) else { return vec![] };
    listed(&st.vpn.places, &st.cfg.vpn, kind, st.draft(Field::VpnSearch)).into_iter().cloned().collect()
}
/// Somebody with Proton can choose the country here with the files of their account.
fn hint(st: &State) -> Option<(&'static str, &'static str, Act)> {
    let has = st.vpn.apps.iter().any(|a| a.kind == Kind::WireGuard);
    match st.vpn.kind(&st.cfg)? {
        Kind::WireGuard => Some((tr("Tunnels come as .conf files. Windows asks before each change."), tr("Add files…"), Act::Vpn(VpnAct::Import))),
        Kind::Proton if has => Some((tr("Proton has no commands for other apps. Add WireGuard files from your Proton account to pick countries here."), tr("Add files…"), Act::Vpn(VpnAct::Import))),
        Kind::Proton => Some((
            tr("Proton has no commands for other apps. With the WireGuard app and files from your Proton account, you can pick countries here."),
            tr("Get WireGuard"),
            Act::Url("https://www.wireguard.com/install/".into()),
        )),
        Kind::Surfshark | Kind::Express => Some((tr("This app has no commands for other apps, so Smoove only opens it."), tr("Open"), Act::Vpn(VpnAct::OpenApp))),
        _ => None,
    }
}
fn chips(st: &State) -> Vec<(Kind, bool)> {
    let now = st.vpn.kind(&st.cfg);
    if st.vpn.apps.len() < 2 {
        vec![]
    } else {
        st.vpn.apps.iter().map(|a| (a.kind, now == Some(a.kind))).collect()
    }
}
/// Their places in lines of this width, and how high all of them are.
fn chip_places(names: &[&str], w: f32, width: impl Fn(&str) -> f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let v = names
        .iter()
        .map(|n| {
            let cw = width(n).min(w);
            if x > 0.0 && x + cw > w {
                (x, y) = (0.0, y + 36.0);
            }
            let r = rect(x, y, cw, 30.0);
            x += cw + 6.0;
            r
        })
        .collect();
    (v, y + 30.0)
}
/// Good enough to know how many lines there are before anything is drawn.
fn about(s: &str) -> f32 {
    s.chars().count() as f32 * 7.4 + 26.0
}

pub fn height(st: &State) -> f32 {
    let v = &st.vpn;
    let mut h = 30.0;
    if v.kind(&st.cfg).is_none() {
        return h + 210.0;
    }
    h += 76.0 + GAP;
    if v.connected(&st.cfg) {
        h += 58.0 + GAP + 44.0 + GAP;
    }
    if !v.error.is_empty() {
        h += 40.0 + GAP;
    }
    let chips = chips(st);
    if !chips.is_empty() {
        h += chip_places(&chips.iter().map(|c| c.0.name()).collect::<Vec<_>>(), 348.0, about).1 + GAP;
    }
    if hint(st).is_some() {
        h += 112.0 + GAP;
    }
    if !v.places.is_empty() {
        if v.places.len() > 6 {
            h += 36.0 + 8.0;
        }
        h += (v.places.len().min(6)) as f32 * ROW;
    }
    h - GAP + 2.0
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let v = &st.vpn;
    title_settings(ui, &mut a, "VPN", v.kind(&st.cfg).map_or("", |k| k.name()), Some((Page::Tools, "VPN")));
    let Some(kind) = v.kind(&st.cfg) else {
        let mut foot = a.cut_bottom(44.0);
        foot.cut_top(8.0);
        ui.button(foot, None, tr("VPN settings of Windows"), Kind2::Normal, Act::Url("ms-settings:network-vpn".into()));
        return ui.empty(a, g::SHIELD, tr("No VPN found on this PC"), tr("Install one, or add one in the settings of Windows."));
    };
    let on = v.connected(&st.cfg);
    // How it stands, with the one button that matters.
    let r = a.cut_top(76.0);
    a.cut_top(GAP);
    ui.card(r);
    let mut q = r.inset(14.0, 0.0);
    let ring = q.cut_left(38.0).center(38.0, 38.0);
    ui.p.fill(ring, 19.0, if on { c.good.alpha(0.18) } else { c.track });
    ui.p.icon(g::SHIELD, ring, 17.0, if on { c.good } else { c.dim });
    q.cut_left(12.0);
    let label = if !kind.obeys() {
        tr("Open app")
    } else if v.busy {
        tr("One moment…")
    } else if on {
        tr("Disconnect")
    } else {
        tr("Connect")
    };
    let w = ui.button_width(false, label);
    let act = if v.busy {
        Act::None
    } else if kind.obeys() {
        Act::Vpn(VpnAct::Turn)
    } else {
        Act::Vpn(VpnAct::OpenApp)
    };
    ui.button(q.cut_right(w).center(w, 34.0), None, label, if on || v.busy { Kind2::Normal } else { Kind2::Primary }, act);
    if on && kind.obeys() && !v.busy {
        q.cut_right(6.0);
        ui.icon_button(q.cut_right(32.0).center(32.0, 32.0), g::REFRESH, tr("Connect again"), Act::Vpn(VpnAct::Again)).tip = Some(tr("Connect again").into());
    }
    q.cut_right(8.0);
    let title = if on { tr("Connected") } else { tr("Not connected") };
    let lines: Vec<String> = if on { v.place(&st.cfg).split(", ").filter(|l| !l.is_empty()).take(2).map(tr_any).collect() } else { vec![] };
    let mut y = q.cy() - (20.0 + lines.len() as f32 * 17.0) / 2.0;
    ui.text(title, rect(q.x, y, q.w, 20.0), 14.5, 600, c.text);
    if let Some(t) = v.since.filter(|_| on) {
        let w = ui.p.measure(title, 14.5, 600).ceil() + 8.0;
        ui.text(&lasted(t.elapsed()), rect(q.x + w, y + 1.0, q.w - w, 20.0), 12.0, 400, c.dim);
    }
    y += 20.0;
    for l in &lines {
        ui.text(l, rect(q.x, y, q.w, 17.0), 12.0, 400, c.dim);
        y += 17.0;
    }
    if on {
        let unit = st.cfg.qos.unit;
        let cards = a.cut_top(58.0);
        a.cut_top(GAP);
        for (r, (l, n, col)) in cards.columns(2, 10.0).into_iter().zip([(tr("Download"), v.rate.0, c.accent), (tr("Upload"), v.rate.1, c.good)]) {
            ui.card(r);
            ui.p.circle(r.x + 17.0, r.y + 18.0, 4.0, col);
            ui.text(l, rect(r.x + 28.0, r.y + 8.0, r.w - 34.0, 18.0), 12.0, 400, c.dim);
            ui.text(&format_live_rate(n, unit), rect(r.x + 14.0, r.y + 27.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
        }
        let r = a.cut_top(44.0);
        a.cut_top(GAP);
        ui.card(r);
        let mut q = r.inset(14.0, 0.0);
        ui.text(tr("Your address"), q.cut_left(ui.p.measure(tr("Your address"), 12.5, 400).ceil() + 10.0), 12.5, 400, c.dim);
        match &v.address {
            Some((ip, _)) => {
                let covered = st.cfg.vpn.hide_address && !v.uncovered;
                let eye = q.cut_right(32.0).center(32.0, 32.0);
                if st.cfg.vpn.hide_address {
                    let tip = if covered { tr("Show") } else { tr("Hide") };
                    ui.icon_button(eye, if covered { g::EYE } else { g::HIDE }, tip, Act::Vpn(VpnAct::Uncover)).tip = Some(tip.into());
                }
                let s = if covered { "•••• ••••".to_string() } else { ip.clone() };
                ui.right(&s, q, 13.0, 600, c.text);
                ui.spot(q, tr("Copy the address"), 10.0, Act::CopyText(ip.clone())).tip = Some(tr("Copy the address").into());
            }
            None => {
                let label = if v.looking { tr("One moment…") } else { tr("Look it up") };
                let w = ui.button_width(false, label);
                ui.button(q.cut_right(w).center(w, 32.0), None, label, Kind2::Normal, if v.looking { Act::None } else { Act::Vpn(VpnAct::LookUp) }).tip = Some(tr("Asks Cloudflare once").into());
            }
        }
    }
    if !v.error.is_empty() {
        let r = a.cut_top(40.0);
        a.cut_top(GAP);
        ui.p.fill(r, 12.0, c.bad.alpha(0.14));
        let short = ui.p.measure(&v.error, 12.0, 400) < r.w - 26.0;
        ui.para(&v.error, r.inset(12.0, if short { 11.0 } else { 4.0 }), 12.0, c.text);
    }
    let chips = chips(st);
    if !chips.is_empty() {
        let names: Vec<&str> = chips.iter().map(|c| c.0.name()).collect();
        let h = chip_places(&names, a.w, about).1;
        let (places, _) = chip_places(&names, a.w, |n| (ui.p.measure(n, 12.5, 600) + 24.0).min(about(n)));
        let at = a.cut_top(h);
        a.cut_top(GAP);
        for ((k, on), p) in chips.into_iter().zip(places) {
            let b = p.offset(at.x, at.y);
            ui.p.fill(b, 10.0, if on { c.accent } else { c.track });
            ui.center(k.name(), b, 12.5, 600, if on { c.on_accent } else { c.text });
            ui.spot(b, k.name(), 10.0, Act::Vpn(VpnAct::Pick(k)));
        }
    }
    if let Some((text, label, act)) = hint(st) {
        let r = a.cut_top(112.0);
        a.cut_top(GAP);
        ui.card(r);
        let mut q = r.inset(14.0, 8.0);
        let b = q.cut_bottom(32.0);
        ui.para(text, q, 12.0, c.dim);
        let w = ui.button_width(false, label);
        ui.button(rect(b.x, b.y, w, 32.0), None, label, Kind2::Normal, act);
    }
    if !v.places.is_empty() {
        if v.places.len() > 6 {
            ui.field(a.cut_top(36.0), Field::VpnSearch, tr("Where to"), Some(g::SEARCH), 13.0);
            a.cut_top(8.0);
        }
        let n = shown(st).len();
        if n == 0 {
            ui.center(tr("Nothing found"), a.cut_top(ROW), 13.0, 400, c.dim);
        } else {
            ui.out.body = Some((a, n as f32 * ROW));
        }
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let Some(kind) = st.vpn.kind(&st.cfg) else { return };
    let here = if st.vpn.connected(&st.cfg) { st.vpn.place(&st.cfg) } else { String::new() };
    for p in shown(st) {
        let r = a.cut_top(ROW).inset(0.0, 2.0);
        let (name, sub) = (tr_any(&p.name), tr_any(&p.sub));
        let on = !here.is_empty() && here.split(", ").any(|h| h == p.name || h == p.id);
        ui.card(r);
        ui.spot(r, &name, 14.0, Act::Vpn(VpnAct::Go(p.clone()))).detail = sub.clone();
        let mut q = r.inset(12.0, 0.0);
        let liked = st.cfg.vpn.is_favourite(kind, &p.id);
        let tip = if liked { tr("No longer a favourite") } else { tr("Keep at the top") };
        let star = q.cut_right(30.0).center(30.0, 30.0);
        ui.p.icon(g::STAR, star, 14.0, if liked { c.accent } else { c.faint });
        ui.spot(star, tip, 15.0, Act::Vpn(VpnAct::Favourite(p.clone()))).tip = Some(tip.into());
        if on {
            ui.p.icon(g::CHECK, q.cut_right(20.0), 13.0, c.good);
        }
        if !p.code.is_empty() {
            let b = q.cut_left(30.0).center(30.0, 20.0);
            ui.p.fill(b, 6.0, c.track);
            ui.center(&p.code, b, 10.5, 600, c.dim);
            q.cut_left(10.0);
        }
        if !sub.is_empty() && sub != name {
            let w = (ui.p.measure(&sub, 12.0, 400).ceil() + 2.0).min(q.w * 0.6);
            ui.right(&sub, q.cut_right(w), 12.0, 400, c.dim);
            q.cut_right(8.0);
        }
        ui.text(&name, q, 13.0, 500, c.text);
    }
}
/// Countries have a name in every language; what the apps call their cities and servers stays.
fn tr_any(s: &str) -> String {
    let known = smooth_core::vpn::COUNTRIES
        .iter()
        .find(|c| c.1 == s)
        .map(|c| c.1)
        .or_else(|| ["No exit node", "All traffic, with the usual DNS", "All traffic, with private DNS", "Only DNS, without a tunnel"].into_iter().find(|k| *k == s));
    known.map_or_else(|| s.to_string(), |k| tr(k).into())
}
/// What the pill says: two letters of the country, or nothing.
pub fn code(st: &State) -> String {
    if st.cfg.vpn.show_country {
        st.vpn.code(&st.cfg)
    } else {
        String::new()
    }
}
pub fn told(st: &State) -> String {
    let Some(kind) = st.vpn.kind(&st.cfg) else { return tr("No VPN found on this PC").into() };
    let on = st.vpn.connected(&st.cfg);
    let land = country(&st.vpn.code(&st.cfg)).map(|c| format!(", {}", tr(c))).unwrap_or_default();
    format!("{}: {}{land}", kind.name(), if on { tr("Connected") } else { tr("Not connected") })
}
