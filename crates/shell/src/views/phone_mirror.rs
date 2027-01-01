//! Ultra-minimal Phone Mirroring view: connected phone + Mirror + Wireless + Screen off / Stay awake / On top.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const HEAD: f32 = 34.0;
const GAP: f32 = 8.0;
const ROW: f32 = 32.0;
/// Phones shown of those connected, and of those found on the Wi-Fi.
const MOST: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Wireless,
    Guide,
    Phones,
    Found,
    Nobody,
    Options,
}
impl Part {
    fn height(self, st: &State) -> f32 {
        let rows = |n: usize, h: f32| n.min(MOST) as f32 * (h + 6.0) - 6.0;
        match self {
            Part::Wireless => 20.0 + 22.0 + 6.0 + ROW * 2.0 + 6.0,
            Part::Guide => 20.0 + 3.0 * 32.0,
            Part::Phones => rows(st.adb_devices.len(), 52.0),
            Part::Found => 22.0 + rows(st.adb_mdns.len(), 46.0),
            Part::Nobody => 112.0,
            Part::Options => ROW,
        }
    }
}
fn parts(st: &State) -> Vec<Part> {
    let phone = !st.adb_devices.is_empty();
    let all =
        [(Part::Wireless, st.phone_wireless_open), (Part::Guide, st.phone_guide_open), (Part::Phones, phone), (Part::Nobody, !phone), (Part::Found, !st.adb_mdns.is_empty()), (Part::Options, true)];
    all.into_iter().filter(|p| p.1).map(|p| p.0).collect()
}

pub fn panel_height(st: &State) -> f32 {
    HEAD + parts(st).into_iter().map(|p| GAP + p.height(st)).sum::<f32>()
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(HEAD);
    let active = !st.adb_devices.is_empty() || st.wins.iter().any(|w| w.title.contains("Phone Mirroring"));
    ui.p.icon(g::PHONE, head.cut_left(22.0), 17.0, if active { c.accent } else { c.dim });
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(ROW).center(ROW, ROW), g::SETTINGS, tr("Settings"), Act::OpenSetting(Page::Devices, "Phone Mirroring")).tip = Some(tr("Settings").into());
    head.cut_right(2.0);
    ui.icon_button(head.cut_right(ROW).center(ROW, ROW), g::REFRESH, tr("Refresh Android devices"), Act::PhoneRefresh).tip = Some(tr("Refresh Android devices").into());
    head.cut_right(4.0);
    let wl = tr("Wireless");
    let ww = ui.button_width(false, wl);
    ui.button(head.cut_right(ww).center(ww, ROW), None, wl, if st.phone_wireless_open { Kind::Primary } else { Kind::Normal }, Act::PhoneWirelessToggle);
    ui.text(tr("Phone Mirroring"), head, 14.0, 600, c.text);

    let mut all = parts(st);
    for extra in [Part::Guide, Part::Nobody] {
        if all.iter().map(|p| GAP + p.height(st)).sum::<f32>() > a.h + 1.0 {
            all.retain(|p| *p != extra);
        }
    }
    for p in all {
        a.cut_top(GAP);
        let r = a.cut_top(p.height(st));
        match p {
            Part::Wireless => wireless(ui, r),
            Part::Guide => guide(ui, r),
            Part::Phones => phones(ui, r),
            Part::Found => found(ui, r),
            Part::Nobody => nobody(ui, r),
            Part::Options => options(ui, r),
        }
    }
}

pub fn body(_ui: &mut Ui) {}

/// Wireless pairing & connect fields.
fn wireless(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(12.0, 10.0);
    let mut top = a.cut_top(22.0);
    let label = if st.phone_guide_open { tr("Hide guide") } else { tr("How to enable?") };
    let w = ui.p.measure(label, 12.5, 600) + 16.0;
    let more = top.cut_right(w);
    ui.center(label, more, 12.5, 600, c.accent);
    ui.spot(more, label, 8.0, Act::PhoneGuideToggle);
    ui.text(tr("Wireless Debugging"), top, 12.5, 600, c.dim);
    let w = ui.button_width(false, tr("Connect")).max(ui.button_width(false, tr("Pair")));
    for (field, hint, label, kind, act) in
        [(Field::PhoneIpPort, "192.168.1.x:port", tr("Connect"), Kind::Normal, Act::PhoneConnect), (Field::PhoneCode, tr("6-digit pairing code"), tr("Pair"), Kind::Primary, Act::PhonePair)]
    {
        a.cut_top(6.0);
        let mut row = a.cut_top(ROW);
        ui.button(row.cut_right(w), None, label, kind, act);
        row.cut_right(6.0);
        ui.field(row, field, hint, None, 13.0);
    }
}

fn guide(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    ui.p.fill(r, 14.0, c.well);
    let mut a = r.inset(12.0, 10.0);
    let lines = [
        tr("1. Phone Settings → About phone → tap Build number 7×"),
        tr("2. Developer options → turn on Wireless debugging"),
        tr("3. Tap Pair device with pairing code, or plug USB once & click Wi-Fi"),
    ];
    for s in lines {
        ui.para(s, a.cut_top(32.0), 12.0, c.text);
    }
}

/// Phones found on Wi-Fi.
fn found(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.text(tr("Detected on Wi-Fi"), a.cut_top(22.0), 12.5, 600, c.dim);
    for p in st.adb_mdns.iter().take(MOST) {
        let r = a.cut_top(46.0);
        a.cut_top(6.0);
        ui.card(r);
        let mut q = r.inset(12.0, 0.0);
        let label = if p.pairing { tr("Use to pair") } else { tr("Connect") };
        let w = ui.button_width(false, label);
        ui.button(q.cut_right(w).center(w, ROW), None, label, Kind::Normal, Act::PhoneMdnsConnect(p.ip_port.clone(), p.pairing));
        q.cut_right(8.0);
        ui.text(&p.name, rect(q.x, q.cy() - 18.0, q.w, 19.0), 13.0, 600, c.text);
        ui.text(&p.ip_port, rect(q.x, q.cy() + 1.0, q.w, 16.0), 11.5, 400, c.dim);
    }
}

fn nobody(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    ui.card(r);
    let mut a = r.inset(14.0, 12.0);
    ui.center(tr("No Android phone connected"), a.cut_top(20.0), 13.5, 600, c.text);
    a.cut_top(4.0);
    let hint = tr("Connect via USB or Wireless Debugging");
    ui.middle(hint, a.cut_top(24.0), 12.0, c.dim);
    a.cut_top(10.0);
    let (again, how) = (tr("Check again"), tr("Setup guide"));
    let (x, y) = (ui.button_width(true, again), ui.button_width(false, how));
    let mut row = a.cut_top(ROW).center(x + 8.0 + y, ROW);
    ui.button(row.cut_left(x), Some(g::REFRESH), again, Kind::Normal, Act::PhoneRefresh);
    row.cut_left(8.0);
    ui.button(row, None, how, Kind::Quiet, Act::PhoneGuideToggle);
}

fn phones(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for d in st.adb_devices.iter().take(MOST) {
        let r = a.cut_top(52.0);
        a.cut_top(6.0);
        let lit = match &st.drop_target {
            Some(DropHighlight::Phone(Some(s))) => s == &d.serial,
            Some(DropHighlight::Phone(None)) => st.adb_devices.len() == 1,
            _ => false,
        };
        if lit {
            ui.p.fill(r, 16.0, c.accent.alpha(0.18));
            ui.p.stroke(r, 16.0, 1.5, c.accent);
        } else {
            ui.card(r);
        }
        // Full-card drop target spot (placed before buttons so Mirror / Wi-Fi buttons stay clickable on top).
        ui.spot(r, &d.model, 16.0, Act::PhoneLaunch(Some(d.serial.clone()))).glow = None;

        let mut q = r.inset(12.0, 0.0);
        let ico = q.cut_left(28.0).center(28.0, 28.0);
        ui.p.circle(ico.cx(), ico.cy(), 14.0, c.accent.alpha(0.16));
        ui.p.icon(g::PHONE, ico, 14.0, c.accent);
        q.cut_left(10.0);
        let w = ui.button_width(true, tr("Mirror"));
        ui.button(q.cut_right(w).center(w, ROW), Some(g::PLAY), tr("Mirror"), Kind::Primary, Act::PhoneLaunch(Some(d.serial.clone())));
        if !d.wireless {
            q.cut_right(6.0);
            let w = ui.button_width(false, tr("Wi-Fi"));
            ui.button(q.cut_right(w).center(w, ROW), None, tr("Wi-Fi"), Kind::Normal, Act::PhoneUsbToWifi(d.serial.clone()));
        }
        q.cut_right(6.0);
        ui.text(&d.model, q, 13.5, 600, c.text);
    }
}

/// Only the 3 essential toggles: Screen off, Stay awake, On top.
fn options(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let p = &ui.st.phone_preset;
    let all = [(tr("Screen off"), p.turn_screen_off, Act::PhoneToggleScreenOff), (tr("Stay awake"), p.stay_awake, Act::PhoneToggleStayAwake), (tr("On top"), p.always_on_top, Act::PhoneToggleTop)];
    for (r, (label, on, act)) in r.columns(3, 6.0).into_iter().zip(all) {
        ui.p.fill(r, 11.0, if on { c.accent.alpha(0.20) } else { c.well });
        if on {
            ui.p.stroke(r, 11.0, 1.0, c.accent.alpha(0.55));
        }
        ui.center(label, r.inset(6.0, 0.0), 12.5, if on { 600 } else { 400 }, if on { c.accent } else { c.dim });
        ui.spot(r, label, 11.0, act).role = Role::Toggle(on);
    }
}
