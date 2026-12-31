//! Phone Mirroring (Android only) panel — uses the privately bundled `scrcpy` + `adb` tools
//! with USB and 1-click Wireless ADB pairing (zero console windows, zero external installs).
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub fn panel_height(st: &State) -> f32 {
    let mut h = 92.0; // header + quick toggles
    if st.phone_wireless_open {
        h += 108.0;
    }
    if !st.phone_status.is_empty() {
        h += 36.0;
    }
    if st.adb_devices.is_empty() {
        h += 126.0;
    } else {
        h += st.adb_devices.len().min(3) as f32 * 56.0 + 22.0;
    }
    h.clamp(240.0, 480.0)
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);

    // Header
    let mut head = a.cut_top(32.0);
    ui.p.icon(g::PHONE, head.cut_left(22.0), 17.0, if st.adb_devices.is_empty() { c.dim } else { c.accent });
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::REFRESH, tr("Refresh Android devices"), Act::PhoneRefresh);
    head.cut_right(4.0);
    let wl_lbl = tr("Wireless");
    let ww = ui.p.measure(wl_lbl, 11.5, 600) + 22.0;
    ui.button(head.cut_right(ww).center(ww, 26.0), None, wl_lbl, if st.phone_wireless_open { Kind::Primary } else { Kind::Normal }, Act::PhoneWirelessToggle);
    ui.text(tr("Phone Mirroring (Android only)"), head, 13.5, 600, c.text);
    a.cut_top(8.0);

    // Status line (e.g. pairing result / error)
    if !st.phone_status.is_empty() {
        let sr = a.cut_top(28.0);
        ui.p.fill(sr, 9.0, c.well);
        ui.text(&st.phone_status, sr.inset(10.0, 0.0), 11.5, 500, c.dim);
        a.cut_top(8.0);
    }

    // Collapsible Wireless ADB pairing card (Android 11+, zero drivers!)
    if st.phone_wireless_open {
        let card = a.cut_top(100.0);
        ui.card(card);
        let mut q = card.inset(10.0, 8.0);
        ui.text(tr("Wireless Debugging (Android 11+, no USB driver needed)"), q.cut_top(16.0), 11.0, 600, c.dim);
        q.cut_top(6.0);
        let mut row1 = q.cut_top(30.0);
        ui.button(row1.cut_right(82.0), None, tr("Connect"), Kind::Normal, Act::PhoneConnect);
        row1.cut_right(6.0);
        ui.field(row1, Field::PhoneIpPort, "192.168.1.x:port", None, 12.0);
        q.cut_top(6.0);
        let mut row2 = q.cut_top(30.0);
        ui.button(row2.cut_right(82.0), None, tr("Pair"), Kind::Primary, Act::PhonePair);
        row2.cut_right(6.0);
        ui.field(row2, Field::PhoneCode, tr("6-digit pairing code"), None, 12.0);
        a.cut_top(8.0);
    }

    // Quick preset toggles at bottom
    let mut toggles = a.cut_bottom(30.0);
    let p = &st.phone_preset;
    let chips = [
        (tr("Audio"), p.audio, Act::PhoneToggleAudio),
        (tr("Screen off"), p.turn_screen_off, Act::PhoneToggleScreenOff),
        (tr("Stay awake"), p.stay_awake, Act::PhoneToggleStayAwake),
        (tr("On top"), p.always_on_top, Act::PhoneToggleTop),
    ];
    for (lbl, on, act) in chips {
        let cw = (ui.p.measure(lbl, 11.0, 600) + 18.0).min(toggles.w);
        if cw < 30.0 {
            break;
        }
        let cr = toggles.cut_left(cw).center(cw, 26.0);
        ui.p.fill(cr, 9.0, if on { c.accent.alpha(0.20) } else { c.well });
        if on {
            ui.p.stroke(cr, 9.0, 1.0, c.accent.alpha(0.55));
        }
        ui.center(lbl, cr, 11.0, if on { 600 } else { 400 }, if on { c.accent } else { c.dim });
        ui.spot(cr, lbl, 9.0, act).role = Role::Toggle(on);
        toggles.cut_left(5.0);
    }
    a.cut_bottom(8.0);

    // Connected devices list
    if st.adb_devices.is_empty() {
        ui.card(a);
        let mut q = a.inset(14.0, 12.0);
        ui.center(tr("No Android phone connected"), q.cut_top(22.0), 13.0, 600, c.text);
        q.cut_top(4.0);
        ui.center(tr("Plug in via USB with USB Debugging on, or click Wireless above"), q.cut_top(18.0), 11.5, 400, c.dim);
        q.cut_top(10.0);
        ui.button(q.cut_top(30.0).center(160.0, 30.0), Some(g::REFRESH), tr("Check again"), Kind::Normal, Act::PhoneRefresh);
    } else {
        ui.text(tr("Connected Android devices"), a.cut_top(16.0), 11.0, 600, c.dim);
        a.cut_top(4.0);
        for dev in st.adb_devices.iter().take(3) {
            let r = a.cut_top(50.0);
            ui.card(r);
            let mut q = r.inset(10.0, 8.0);
            let ico = q.cut_left(28.0).center(26.0, 26.0);
            ui.p.circle(ico.cx(), ico.cy(), 13.0, c.good.alpha(0.18));
            ui.p.icon(g::PHONE, ico, 13.5, c.good);
            q.cut_left(8.0);
            ui.button(q.cut_right(86.0).center(86.0, 28.0), Some(g::PLAY), tr("Mirror"), Kind::Primary, Act::PhoneLaunch(Some(dev.serial.clone())));
            q.cut_right(8.0);
            ui.text(&dev.model, rect(q.x, q.y + 1.0, q.w, 18.0), 13.0, 600, c.text);
            let kind = if dev.wireless { tr("Wi-Fi") } else { tr("USB") };
            ui.text(&format!("{kind} · {}", dev.serial), rect(q.x, q.y + 19.0, q.w, 15.0), 11.0, 400, c.dim);
            a.cut_top(6.0);
        }
    }
}
