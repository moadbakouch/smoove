//! Phone Mirroring (Android only) studio — privately bundled `scrcpy` + `adb` with:
//! - Auto-discovered Wireless Debugging (mDNS) + 1-click USB → Wi-Fi handoff + 3-step visual guide
//! - Lock-screen / black-screen PIN Unlock banner (masked, never saved) + Stay Awake tip
//! - Live Remote Controls (Home, Back, Recents, Power, Vol±, Notifications, Push File/APK, Aspect-Locked Resize)
//! - Quality presets (Resolution, Bitrate, FPS, Audio, Screen off, Stay awake, On top)
//! - Complete official GitHub `Genymobile/scrcpy` keyboard shortcuts reference drawer.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::lanshare::SCRCPY_SHORTCUTS;
use smooth_core::{rect, Rect};
use smooth_platform::scrcpy::MirrorSize;

pub fn panel_height(st: &State) -> f32 {
    if st.phone_shortcuts_open {
        return 490.0;
    }
    let mut h = 128.0; // header + quality chips + preset toggles
    if st.phone_wireless_open {
        h += 108.0;
    }
    if st.phone_guide_open {
        h += 96.0;
    }
    if !st.phone_status.is_empty() {
        h += 34.0;
    }
    let any_locked = st.adb_devices.iter().any(|d| d.locked);
    if !st.adb_devices.is_empty() && (st.phone_unlock_open || any_locked) {
        h += 76.0;
    }
    if !st.adb_devices.is_empty() {
        h += 78.0; // live remote controls + resize snaps
        h += st.adb_devices.len().min(2) as f32 * 56.0 + 22.0;
    } else {
        h += 116.0;
    }
    if !st.adb_mdns.is_empty() {
        h += st.adb_mdns.len().min(2) as f32 * 44.0 + 24.0;
    }
    h.clamp(280.0, 560.0)
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);

    // Header
    let mut head = a.cut_top(32.0);
    let active = !st.adb_devices.is_empty() || st.wins.iter().any(|w| w.title.contains("Phone Mirroring"));
    ui.p.icon(g::PHONE, head.cut_left(22.0), 17.0, if active { c.accent } else { c.dim });
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(28.0).center(26.0, 26.0), g::REFRESH, tr("Refresh Android devices"), Act::PhoneRefresh);
    head.cut_right(4.0);
    let sc_lbl = tr("Shortcuts");
    let sw = ui.p.measure(sc_lbl, 11.0, 600) + 18.0;
    ui.button(head.cut_right(sw).center(sw, 26.0), None, sc_lbl, if st.phone_shortcuts_open { Kind::Primary } else { Kind::Normal }, Act::PhoneShortcutsToggle);
    head.cut_right(4.0);
    let wl_lbl = tr("Wireless");
    let ww = ui.p.measure(wl_lbl, 11.0, 600) + 18.0;
    ui.button(head.cut_right(ww).center(ww, 26.0), None, wl_lbl, if st.phone_wireless_open { Kind::Primary } else { Kind::Normal }, Act::PhoneWirelessToggle);
    ui.text(tr("Phone Mirroring"), head, 13.5, 600, c.text);
    a.cut_top(6.0);

    // Full Official GitHub Shortcuts Drawer
    if st.phone_shortcuts_open {
        let mut foot = a.cut_bottom(30.0);
        ui.button(foot.cut_right(90.0), None, tr("Back"), Kind::Normal, Act::PhoneShortcutsToggle);
        ui.text(tr("Official scrcpy shortcuts (MOD: Alt)"), foot, 11.0, 500, c.dim);
        a.cut_bottom(6.0);
        ui.card(a);
        let q = a.inset(10.0, 8.0);
        let cols = q.columns(2, 10.0);
        let half = SCRCPY_SHORTCUTS.len().div_ceil(2);
        for (ci, col_r) in cols.into_iter().enumerate() {
            let mut cr = col_r;
            let slice = if ci == 0 { &SCRCPY_SHORTCUTS[..half] } else { &SCRCPY_SHORTCUTS[half..] };
            for sc in slice {
                if cr.h < 22.0 {
                    break;
                }
                let mut row = cr.cut_top(23.0);
                let kw = (ui.p.measure(sc.keys, 10.0, 600) + 10.0).min(104.0);
                let kr = row.cut_left(kw).center(kw, 19.0);
                ui.p.fill(kr, 5.0, c.well);
                ui.center(sc.keys, kr, 10.0, 600, c.accent);
                row.cut_left(6.0);
                ui.text(tr(sc.label), row, 11.0, 400, c.text);
                cr.cut_top(3.0);
            }
        }
        return;
    }

    // Status line
    if !st.phone_status.is_empty() {
        let sr = a.cut_top(26.0);
        ui.p.fill(sr, 9.0, c.well);
        ui.text(&st.phone_status, sr.inset(10.0, 0.0), 11.0, 500, c.dim);
        a.cut_top(6.0);
    }

    // Collapsible Wireless ADB pairing + 3-step guide toggle
    if st.phone_wireless_open {
        let card = a.cut_top(100.0);
        ui.card(card);
        let mut q = card.inset(10.0, 8.0);
        let mut top = q.cut_top(18.0);
        let glbl = if st.phone_guide_open { tr("Hide guide") } else { tr("How to enable?") };
        let gw = ui.p.measure(glbl, 10.5, 600) + 14.0;
        ui.button(top.cut_right(gw), None, glbl, Kind::Quiet, Act::PhoneGuideToggle);
        ui.text(tr("Wireless Debugging (Android 11+, no driver)"), top, 11.0, 600, c.dim);
        q.cut_top(5.0);
        let mut row1 = q.cut_top(29.0);
        ui.button(row1.cut_right(76.0), None, tr("Connect"), Kind::Normal, Act::PhoneConnect);
        row1.cut_right(6.0);
        ui.field(row1, Field::PhoneIpPort, "192.168.1.x:port", None, 11.5);
        q.cut_top(5.0);
        let mut row2 = q.cut_top(29.0);
        ui.button(row2.cut_right(76.0), None, tr("Pair"), Kind::Primary, Act::PhonePair);
        row2.cut_right(6.0);
        ui.field(row2, Field::PhoneCode, tr("6-digit pairing code"), None, 11.5);
        a.cut_top(6.0);
    }

    if st.phone_guide_open {
        let gcard = a.cut_top(88.0);
        ui.p.fill(gcard, 12.0, c.well);
        let mut gq = gcard.inset(10.0, 7.0);
        ui.text(tr("1. Phone Settings → About phone → tap Build number 7×"), gq.cut_top(18.0), 11.0, 500, c.text);
        ui.text(tr("2. Developer options → turn on Wireless debugging"), gq.cut_top(18.0), 11.0, 500, c.text);
        ui.text(tr("3. Tap Pair device with pairing code, or plug USB once & click Wi-Fi"), gq.cut_top(18.0), 11.0, 500, c.dim);
        ui.text(tr("Tip: turn Stay awake on so Alt+Tab never dims the mirror."), gq.cut_top(18.0), 10.5, 400, c.faint);
        a.cut_top(6.0);
    }

    // Bottom quality & option chips (2 compact rows)
    let mut opts = a.cut_bottom(28.0);
    let p = &st.phone_preset;
    let chips = [
        (tr("Audio"), p.audio, Act::PhoneToggleAudio),
        (tr("Screen off"), p.turn_screen_off, Act::PhoneToggleScreenOff),
        (tr("Stay awake"), p.stay_awake, Act::PhoneToggleStayAwake),
        (tr("On top"), p.always_on_top, Act::PhoneToggleTop),
    ];
    for (lbl, on, act) in chips {
        let cw = (ui.p.measure(lbl, 10.5, 600) + 16.0).min(opts.w);
        if cw < 28.0 {
            break;
        }
        let cr = opts.cut_left(cw).center(cw, 24.0);
        ui.p.fill(cr, 8.0, if on { c.accent.alpha(0.20) } else { c.well });
        if on {
            ui.p.stroke(cr, 8.0, 1.0, c.accent.alpha(0.55));
        }
        ui.center(lbl, cr, 10.5, if on { 600 } else { 400 }, if on { c.accent } else { c.dim });
        ui.spot(cr, lbl, 8.0, act).role = Role::Toggle(on);
        opts.cut_left(5.0);
    }
    a.cut_bottom(4.0);

    // Quality chips (Resolution, Bitrate, FPS) + Window Resize snaps
    let mut qual = a.cut_bottom(26.0);
    let q_items = [(format!("{}p", p.max_size), Act::PhoneCycleRes), (format!("{} Mbps", p.bitrate_mbps), Act::PhoneCycleBitrate), (format!("{} FPS", p.max_fps), Act::PhoneCycleFps)];
    for (lbl, act) in q_items {
        let w = ui.p.measure(&lbl, 10.5, 600) + 14.0;
        let r = qual.cut_left(w).center(w, 23.0);
        ui.p.fill(r, 7.0, c.well);
        ui.center(&lbl, r, 10.5, 600, c.dim);
        ui.spot(r, &lbl, 7.0, act);
        qual.cut_left(4.0);
    }
    // Aspect-locked mirror window resize snaps on the right
    for (lbl, sz) in [("L", MirrorSize::Large), ("M", MirrorSize::Medium), ("S", MirrorSize::Compact)] {
        let r = qual.cut_right(26.0).center(24.0, 23.0);
        ui.p.fill(r, 7.0, c.well);
        ui.center(lbl, r, 10.5, 600, c.text);
        ui.spot(r, tr("Resize mirror window"), 7.0, Act::PhoneResize(sz));
        qual.cut_right(3.0);
    }
    a.cut_bottom(8.0);

    // Lock-screen / Black-screen PIN Unlock banner
    let first_serial = st.adb_devices.first().map(|d| d.serial.clone());
    let any_locked = st.adb_devices.iter().any(|d| d.locked);
    if let Some(serial) = first_serial.as_ref().filter(|_| st.phone_unlock_open || any_locked) {
        let ucard = a.cut_top(70.0);
        ui.p.fill(ucard, 12.0, c.warn.alpha(0.12));
        ui.p.stroke(ucard, 12.0, 1.0, c.warn.alpha(0.40));
        let mut uq = ucard.inset(10.0, 7.0);
        ui.text(tr("Phone locked — Android hides lockscreen (black screen). Enter PIN to unlock:"), uq.cut_top(18.0), 11.0, 600, c.warn);
        uq.cut_top(6.0);
        let mut urow = uq.cut_top(28.0);
        ui.button(urow.cut_right(82.0), None, tr("Unlock"), Kind::Primary, Act::PhoneUnlockSend(serial.clone()));
        urow.cut_right(6.0);
        ui.field(urow, Field::PhoneUnlockPin, tr("Phone PIN or password (never saved)"), None, 11.5);
        a.cut_top(6.0);
    }

    // Companion Remote Controls toolbar when a phone is connected
    if let Some(serial) = &first_serial {
        let bar = a.cut_top(34.0);
        ui.card(bar);
        let mut bq = bar.inset(6.0, 4.0);
        let actions: [(&str, Act); 8] = [
            (tr("Back"), Act::PhoneKey(serial.clone(), 4)),
            (tr("Home"), Act::PhoneKey(serial.clone(), 3)),
            (tr("Apps"), Act::PhoneKey(serial.clone(), 187)),
            (tr("Power"), Act::PhoneKey(serial.clone(), 26)),
            ("Vol-", Act::PhoneKey(serial.clone(), 25)),
            ("Vol+", Act::PhoneKey(serial.clone(), 24)),
            (tr("Shade"), Act::PhoneNotifications(serial.clone())),
            (tr("Send file"), Act::PhonePushFiles(serial.clone())),
        ];
        let each = ((bq.w - 7.0 * 3.0) / actions.len() as f32).max(32.0);
        for (lbl, act) in actions {
            let r = bq.cut_left(each).center(each, 24.0);
            ui.p.fill(r, 7.0, c.well);
            ui.center(lbl, r, 10.0, 600, c.text);
            ui.spot(r, lbl, 7.0, act);
            bq.cut_left(3.0);
        }
        a.cut_top(6.0);
    }

    // Auto-discovered Wireless Debugging mDNS phones
    if !st.adb_mdns.is_empty() {
        ui.text(tr("Detected on Wi-Fi (auto-discovered)"), a.cut_top(16.0), 10.5, 600, c.accent);
        a.cut_top(4.0);
        for md in st.adb_mdns.iter().take(2) {
            let r = a.cut_top(38.0);
            ui.card(r);
            let mut q = r.inset(10.0, 6.0);
            let lbl = if md.pairing { tr("Use to pair") } else { tr("Connect") };
            ui.button(q.cut_right(86.0).center(86.0, 24.0), None, lbl, Kind::Normal, Act::PhoneMdnsConnect(md.ip_port.clone(), md.pairing));
            q.cut_right(6.0);
            ui.text(&format!("{} · {}", md.name, md.ip_port), q, 11.5, 500, c.text);
            a.cut_top(4.0);
        }
    }

    // Connected devices list
    if st.adb_devices.is_empty() {
        ui.card(a);
        let mut q = a.inset(14.0, 10.0);
        ui.center(tr("No Android phone connected"), q.cut_top(20.0), 13.0, 600, c.text);
        q.cut_top(3.0);
        ui.center(tr("Plug in via USB with USB Debugging on, or enable Wireless Debugging"), q.cut_top(16.0), 11.0, 400, c.dim);
        q.cut_top(8.0);
        let mut btns = q.cut_top(28.0).center(290.0, 28.0);
        ui.button(btns.cut_left(136.0), Some(g::REFRESH), tr("Check again"), Kind::Normal, Act::PhoneRefresh);
        btns.cut_left(8.0);
        ui.button(btns, None, tr("Setup guide"), Kind::Quiet, Act::PhoneGuideToggle);
    } else {
        ui.text(tr("Connected Android devices"), a.cut_top(16.0), 11.0, 600, c.dim);
        a.cut_top(4.0);
        for dev in st.adb_devices.iter().take(2) {
            let r = a.cut_top(50.0);
            ui.card(r);
            let mut q = r.inset(10.0, 8.0);
            let ico = q.cut_left(28.0).center(26.0, 26.0);
            ui.p.circle(ico.cx(), ico.cy(), 13.0, if dev.locked { c.warn.alpha(0.18) } else { c.good.alpha(0.18) });
            ui.p.icon(if dev.locked { g::LOCK } else { g::PHONE }, ico, 13.5, if dev.locked { c.warn } else { c.good });
            q.cut_left(8.0);
            ui.button(q.cut_right(76.0).center(76.0, 28.0), Some(g::PLAY), tr("Mirror"), Kind::Primary, Act::PhoneLaunch(Some(dev.serial.clone())));
            q.cut_right(5.0);
            if !dev.wireless {
                ui.button(q.cut_right(74.0).center(74.0, 28.0), None, tr("Wi-Fi"), Kind::Normal, Act::PhoneUsbToWifi(dev.serial.clone()));
                q.cut_right(5.0);
            }
            ui.button(q.cut_right(30.0).center(28.0, 28.0), Some(g::LOCK), tr("Unlock PIN"), Kind::Quiet, Act::PhoneUnlockToggle);
            q.cut_right(4.0);
            ui.text(&dev.model, rect(q.x, q.y + 1.0, q.w, 18.0), 13.0, 600, c.text);
            let kind = if dev.wireless {
                tr("Wi-Fi")
            } else if dev.has_wifi {
                tr("USB + Wi-Fi")
            } else {
                tr("USB")
            };
            let lock_txt = if dev.locked { format!(" · {}", tr("Locked")) } else { String::new() };
            ui.text(&format!("{kind} · {}{lock_txt}", dev.serial), rect(q.x, q.y + 19.0, q.w, 15.0), 11.0, 400, c.dim);
            a.cut_top(6.0);
        }
    }
}
