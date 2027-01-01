//! Phone Mirroring (Android only): the bundled `scrcpy` and `adb`, with
//! - phones found on the Wi-Fi by themselves, the step from USB to Wi-Fi, and a short guide
//! - a place for the PIN of a locked phone (masked, never saved)
//! - buttons for the phone: Home, Back, Recents, Power, volume, notifications, sending files
//! - quality: resolution, bitrate, frames, sound, screen off, stay awake, on top
//! - every keyboard shortcut of `scrcpy`
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::lanshare::SCRCPY_SHORTCUTS;
use smooth_core::{rect, Rect};
use smooth_platform::scrcpy::MirrorSize;

const HEAD: f32 = 34.0;
const GAP: f32 = 8.0;
const ROW: f32 = 32.0;
/// Phones shown of those connected, and of those found on the Wi-Fi.
const MOST: usize = 3;
const SHORTCUT: f32 = 30.0;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Status,
    Wireless,
    Guide,
    Unlock,
    Phones,
    Remote,
    Found,
    Nobody,
    Size,
    Quality,
    Options,
}
impl Part {
    fn height(self, st: &State) -> f32 {
        let rows = |n: usize, h: f32| 22.0 + n.min(MOST) as f32 * (h + 6.0) - 6.0;
        match self {
            Part::Status => ROW,
            Part::Wireless => 20.0 + 22.0 + 6.0 + ROW * 2.0 + 6.0,
            Part::Guide => 20.0 + 4.0 * 34.0,
            Part::Unlock => 20.0 + 34.0 + 6.0 + ROW,
            Part::Phones => rows(st.adb_devices.len(), 52.0),
            Part::Remote => ROW * 2.0 + 6.0,
            Part::Found => rows(st.adb_mdns.len(), 46.0),
            Part::Nobody => 128.0,
            Part::Size | Part::Quality => ROW,
            Part::Options => ROW * 2.0 + 6.0,
        }
    }
}
fn parts(st: &State) -> Vec<Part> {
    let phone = !st.adb_devices.is_empty();
    let all = [
        (Part::Status, !st.phone_status.is_empty()),
        (Part::Wireless, st.phone_wireless_open),
        (Part::Guide, st.phone_guide_open),
        (Part::Unlock, phone && (st.phone_unlock_open || st.adb_devices.iter().any(|d| d.locked))),
        (Part::Phones, phone),
        (Part::Nobody, !phone),
        (Part::Found, !st.adb_mdns.is_empty()),
        (Part::Remote, phone),
        (Part::Size, phone),
        (Part::Quality, true),
        (Part::Options, true),
    ];
    all.into_iter().filter(|p| p.1).map(|p| p.0).collect()
}

pub fn panel_height(st: &State) -> f32 {
    if st.phone_shortcuts_open {
        return 490.0;
    }
    HEAD + parts(st).into_iter().map(|p| GAP + p.height(st)).sum::<f32>()
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(HEAD);
    let active = !st.adb_devices.is_empty() || st.wins.iter().any(|w| w.title.contains("Phone Mirroring"));
    ui.p.icon(g::PHONE, head.cut_left(22.0), 17.0, if active { c.accent } else { c.dim });
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(ROW).center(ROW, ROW), g::REFRESH, tr("Refresh Android devices"), Act::PhoneRefresh).tip = Some(tr("Refresh Android devices").into());
    for (label, on, act) in [(tr("Shortcuts"), st.phone_shortcuts_open, Act::PhoneShortcutsToggle), (tr("Wireless"), st.phone_wireless_open, Act::PhoneWirelessToggle)] {
        head.cut_right(4.0);
        let w = ui.button_width(false, label);
        ui.button(head.cut_right(w).center(w, ROW), None, label, if on { Kind::Primary } else { Kind::Normal }, act);
    }
    ui.text(tr("Phone Mirroring"), head, 14.0, 600, c.text);

    if st.phone_shortcuts_open {
        a.cut_top(GAP);
        let mut foot = a.cut_bottom(ROW);
        let w = ui.button_width(false, tr("Back"));
        ui.button(foot.cut_right(w), None, tr("Back"), Kind::Normal, Act::PhoneShortcutsToggle);
        ui.text(tr("Official scrcpy shortcuts (MOD: Alt)"), foot, 12.0, 400, c.dim);
        a.cut_bottom(GAP);
        ui.out.body = Some((a, SCRCPY_SHORTCUTS.len() as f32 * SHORTCUT));
        return;
    }
    let mut all = parts(st);
    // On a small screen not everything fits: what explains goes first, and the buttons stay.
    for extra in [Part::Guide, Part::Status, Part::Nobody, Part::Size] {
        if all.iter().map(|p| GAP + p.height(st)).sum::<f32>() > a.h + 1.0 {
            all.retain(|p| *p != extra);
        }
    }
    for p in all {
        a.cut_top(GAP);
        let r = a.cut_top(p.height(st));
        match p {
            Part::Status => {
                ui.p.fill(r, 10.0, c.well);
                ui.text(&st.phone_status, r.inset(12.0, 0.0), 12.0, 400, c.dim);
            }
            Part::Wireless => wireless(ui, r),
            Part::Guide => guide(ui, r),
            Part::Unlock => unlock(ui, r),
            Part::Phones => phones(ui, r),
            Part::Found => found(ui, r),
            Part::Nobody => nobody(ui, r),
            Part::Remote => remote(ui, r),
            Part::Size => {
                let mut r = r;
                let small = r.cut_right(3.0 * 72.0);
                ui.text(tr("Window size"), r, 12.5, 400, c.dim);
                for (r, (label, size)) in small.columns(3, 6.0).into_iter().zip([("S", MirrorSize::Compact), ("M", MirrorSize::Medium), ("L", MirrorSize::Large)]) {
                    ui.button(r, None, label, Kind::Normal, Act::PhoneResize(size)).label = format!("{} {label}", tr("Resize mirror window"));
                }
            }
            Part::Quality => {
                let q = &st.phone_preset;
                let all = [(format!("{}p", q.max_size), Act::PhoneCycleRes), (format!("{} Mbps", q.bitrate_mbps), Act::PhoneCycleBitrate), (format!("{} FPS", q.max_fps), Act::PhoneCycleFps)];
                for (r, (label, act)) in r.columns(3, 6.0).into_iter().zip(all) {
                    ui.button(r, None, &label, Kind::Normal, act);
                }
            }
            Part::Options => options(ui, r),
        }
    }
}

/// The shortcuts, one under the other.
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if !st.phone_shortcuts_open {
        return;
    }
    let mut a = ui.p.area();
    for s in SCRCPY_SHORTCUTS {
        let mut r = a.cut_top(SHORTCUT);
        let w = ui.p.measure(s.keys, 12.0, 600) + 16.0;
        let key = r.cut_left(130.0).center(130.0, 24.0);
        let key = rect(key.x, key.y, w, key.h);
        ui.p.fill(key, 7.0, c.well);
        ui.center(s.keys, key, 12.0, 600, c.accent);
        ui.text(tr(s.label), r, 13.0, 400, c.text);
    }
}

/// The address and the code of a phone, and how to find them.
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
    ui.text(tr("Wireless Debugging (Android 11+)"), top, 12.5, 600, c.dim);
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
        tr("Tip: turn Stay awake on so Alt+Tab never dims the mirror."),
    ];
    for (n, s) in lines.into_iter().enumerate() {
        ui.para(s, a.cut_top(34.0), 12.0, if n < 3 { c.text } else { c.dim });
    }
}

fn unlock(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let Some(serial) = ui.st.adb_devices.first().map(|d| d.serial.clone()) else { return };
    ui.p.fill(r, 14.0, c.warn.alpha(0.12));
    ui.p.stroke(r, 14.0, 1.0, c.warn.alpha(0.40));
    let mut a = r.inset(12.0, 10.0);
    ui.para(tr("Phone locked. Android hides its lock screen, so enter the PIN here:"), a.cut_top(34.0), 12.0, c.warn);
    a.cut_top(6.0);
    let w = ui.button_width(false, tr("Unlock"));
    ui.button(a.cut_right(w), None, tr("Unlock"), Kind::Primary, Act::PhoneUnlockSend(serial));
    a.cut_right(6.0);
    ui.field(a, Field::PhoneUnlockPin, tr("PIN or password (never saved)"), None, 13.0);
}

/// What the keys of the phone do.
fn remote(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let Some(serial) = ui.st.adb_devices.first().map(|d| d.serial.clone()) else { return };
    let key = |k| Act::PhoneKey(serial.clone(), k);
    let rows = [
        [(tr("Back"), key(4)), (tr("Home"), key(3)), (tr("Apps"), key(187)), (tr("Power"), key(26))],
        [("Vol -", key(25)), ("Vol +", key(24)), (tr("Shade"), Act::PhoneNotifications(serial.clone())), (tr("Send file"), Act::PhonePushFiles(serial.clone()))],
    ];
    let mut a = r;
    for row in rows {
        for (r, (label, act)) in a.cut_top(ROW).columns(4, 6.0).into_iter().zip(row) {
            ui.p.fill(r, 11.0, c.track);
            ui.center(label, r.inset(3.0, 0.0), 12.0, 600, c.text);
            ui.spot(r, label, 11.0, act);
        }
        a.cut_top(6.0);
    }
}

/// Phones that were found on the Wi-Fi.
fn found(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.text(tr("Detected on Wi-Fi (auto-discovered)"), a.cut_top(22.0), 12.5, 600, c.dim);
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
    let hint = tr("Plug in via USB with USB Debugging on, or enable Wireless Debugging");
    ui.middle(hint, a.cut_top(34.0), 12.0, c.dim);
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
    ui.text(tr("Connected Android devices"), a.cut_top(22.0), 12.5, 600, c.dim);
    for d in st.adb_devices.iter().take(MOST) {
        let r = a.cut_top(52.0);
        a.cut_top(6.0);
        ui.card(r);
        let mut q = r.inset(12.0, 0.0);
        let (glyph, col) = if d.locked { (g::LOCK, c.warn) } else { (g::PHONE, c.good) };
        let ico = q.cut_left(28.0).center(28.0, 28.0);
        ui.p.circle(ico.cx(), ico.cy(), 14.0, col.alpha(0.18));
        ui.p.icon(glyph, ico, 14.0, col);
        q.cut_left(10.0);
        let w = ui.button_width(true, tr("Mirror"));
        ui.button(q.cut_right(w).center(w, ROW), Some(g::PLAY), tr("Mirror"), Kind::Primary, Act::PhoneLaunch(Some(d.serial.clone())));
        if !d.wireless {
            q.cut_right(6.0);
            let w = ui.button_width(false, tr("Wi-Fi"));
            ui.button(q.cut_right(w).center(w, ROW), None, tr("Wi-Fi"), Kind::Normal, Act::PhoneUsbToWifi(d.serial.clone()));
        }
        q.cut_right(2.0);
        ui.icon_button(q.cut_right(ROW).center(ROW, ROW), g::LOCK, tr("Unlock PIN"), Act::PhoneUnlockToggle).tip = Some(tr("Unlock PIN").into());
        q.cut_right(4.0);
        let how = match (d.wireless, d.has_wifi) {
            (true, _) => tr("Wi-Fi"),
            (_, true) => tr("USB + Wi-Fi"),
            _ => tr("USB"),
        };
        ui.text(&d.model, rect(q.x, q.cy() - 19.0, q.w, 20.0), 13.5, 600, c.text);
        ui.text(&format!("{how} · {}", if d.locked { tr("Locked") } else { &d.serial }), rect(q.x, q.cy() + 2.0, q.w, 16.0), 11.5, 400, c.dim);
    }
}

fn options(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let p = &ui.st.phone_preset;
    let all = [
        (tr("Audio"), p.audio, Act::PhoneToggleAudio),
        (tr("Screen off"), p.turn_screen_off, Act::PhoneToggleScreenOff),
        (tr("Stay awake"), p.stay_awake, Act::PhoneToggleStayAwake),
        (tr("On top"), p.always_on_top, Act::PhoneToggleTop),
    ];
    let mut a = r;
    for pair in all.chunks(2) {
        for (r, (label, on, act)) in a.cut_top(ROW).columns(2, 6.0).into_iter().zip(pair) {
            ui.p.fill(r, 11.0, if *on { c.accent.alpha(0.20) } else { c.well });
            if *on {
                ui.p.stroke(r, 11.0, 1.0, c.accent.alpha(0.55));
            }
            ui.center(label, r.inset(6.0, 0.0), 12.5, if *on { 600 } else { 400 }, if *on { c.accent } else { c.dim });
            ui.spot(r, label, 11.0, act.clone()).role = Role::Toggle(*on);
        }
        a.cut_top(6.0);
    }
}
