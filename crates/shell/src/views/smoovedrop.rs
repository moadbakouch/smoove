//! SmooveDrop UI: clean LAN file & clipboard sharing with direct multi-file drag-and-drop.
use crate::state::*;
use crate::ui::{bytes, *};
use smooth_compose::painter::Painter;
use smooth_core::color::Color;
use smooth_core::i18n::{plural, tr};
use smooth_core::lanshare::{encode_qr_v4_l, StoreLink, TransferDirection, TransferStatus};
use smooth_core::{rect, Rect};
use std::rc::Rc;

/// Render a scannable offline QR matrix inside a crisp white rounded card with quiet zone.
pub fn draw_qr(p: &Painter, r: Rect, link: StoreLink) {
    let Some(qr) = encode_qr_v4_l(link.url()) else { return };
    let side = r.w.min(r.h);
    let card = r.center(side, side);
    p.fill(card, 14.0, Color::WHITE);
    let quiet = (side * 0.09).max(8.0);
    let inner = card.inset(quiet, quiet);
    let cell = inner.w / qr.size as f32;
    let dark = smooth_core::color::rgb(0x111114);
    for y in 0..qr.size {
        for x in 0..qr.size {
            if qr.get(x, y) {
                p.fill(rect(inner.x + x as f32 * cell, inner.y + y as f32 * cell, cell + 0.35, cell + 0.35), 0.0, dark);
            }
        }
    }
}

pub fn panel_height(st: &State) -> f32 {
    if !st.cfg.lan_share.enabled {
        return 164.0;
    }
    if st.lan_qr.is_some() {
        return 350.0;
    }
    let mut h = 50.0;
    if !st.lan_staged.is_empty() {
        h += 44.0;
    }
    if st.lan_offer.is_some() {
        h += 104.0;
    }
    if st.lan_transfer.is_some() {
        h += 90.0;
    }
    if !st.lan_error.is_empty() {
        h += 42.0;
    }
    if st.lan_peers.is_empty() {
        h += 126.0;
    } else {
        h += (st.lan_peers.len().min(4) as f32) * 58.0;
    }
    h.max(180.0)
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);

    // Header: icon + PC alias (click to rename) + Refresh + Mobile QR + Settings gear.
    let mut head = a.cut_top(34.0);
    let ico = head.cut_left(26.0).center(22.0, 22.0);
    ui.p.icon(g::DROP, ico, 17.0, if st.cfg.lan_share.enabled { c.accent } else { c.dim });
    head.cut_left(6.0);

    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::OpenSetting(Page::Devices, "SmooveDrop")).tip = Some(tr("Settings").into());
    head.cut_right(4.0);
    let qr_on = st.lan_qr.is_some();
    let qr_btn = head.cut_right(30.0).center(28.0, 28.0);
    if qr_on {
        ui.p.fill(qr_btn, 10.0, c.accent.alpha(0.22));
    }
    ui.icon_button(qr_btn, g::QR, tr("Get mobile app (QR)"), Act::SmooveDropQr(if qr_on { None } else { Some(StoreLink::Ios) })).tip = Some(tr("Mobile QR").into());
    if st.cfg.lan_share.enabled {
        head.cut_right(4.0);
        ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::REFRESH, tr("Refresh nearby devices"), Act::SmooveDropRefresh).tip = Some(tr("Refresh nearby devices").into());
    }

    if st.lan_renaming {
        let mut edit_r = head.inset(2.0, 1.0);
        ui.button(edit_r.cut_right(ui.button_width(false, tr("Save"))), None, tr("Save"), Kind::Primary, Act::Submit(Field::SmooveDropAlias));
        edit_r.cut_right(4.0);
        ui.field(edit_r, Field::SmooveDropAlias, tr("Device name"), None, 13.0);
    } else {
        let alias = if st.cfg.lan_share.alias.trim().is_empty() { "Smoove PC" } else { st.cfg.lan_share.alias.trim() };
        ui.text("SmooveDrop", rect(head.x, head.y, head.w, 19.0), 14.5, 600, c.text);
        ui.text(alias, rect(head.x, head.y + 18.0, head.w, 15.0), 11.5, 400, c.dim);
        let s = ui.spot(head, tr("Rename this PC"), 8.0, Act::SmooveDropRenameToggle);
        s.glow = None;
        s.tip = Some(tr("Rename this PC").into());
    }

    a.cut_top(10.0);

    // Offline Mobile App QR popover
    if let Some(link) = st.lan_qr {
        let items = [
            (tr("iOS").into(), link == StoreLink::Ios, Act::SmooveDropQr(Some(StoreLink::Ios))),
            (tr("Android").into(), link == StoreLink::Android, Act::SmooveDropQr(Some(StoreLink::Android))),
            (tr("All").into(), link == StoreLink::All, Act::SmooveDropQr(Some(StoreLink::All))),
        ];
        ui.segments(a.cut_top(34.0), &items);
        a.cut_top(10.0);
        let qr_box = a.cut_top(196.0);
        draw_qr(ui.p, qr_box, link);
        a.cut_top(8.0);
        ui.center(tr("Scan with your phone camera"), a.cut_top(18.0), 11.5, 400, c.dim);
        a.cut_top(8.0);
        ui.button(a.cut_top(32.0).center(140.0, 32.0), None, tr("Back"), Kind::Normal, Act::SmooveDropQr(None));
        return;
    }

    // Disabled state — 1-click turn on.
    if !st.cfg.lan_share.enabled {
        let card = a.cut_top(120.0);
        ui.card(card);
        let mut q = card.inset(16.0, 14.0);
        ui.text(tr("Share files on your Wi-Fi"), q.cut_top(22.0), 14.0, 600, c.text);
        q.cut_top(4.0);
        let h = ui.para(tr("Send files and clipboard text with phones and PCs nearby."), q, 12.0, c.dim);
        q.cut_top(h + 14.0);
        let mut btns = q.cut_top(32.0);
        ui.button(btns.cut_left(ui.button_width(true, tr("Turn on SmooveDrop"))), Some(g::SEND), tr("Turn on SmooveDrop"), Kind::Primary, Act::Set(Rc::new(|c| c.lan_share.enabled = true)));
        btns.cut_left(8.0);
        ui.button(btns.cut_left(ui.button_width(true, tr("Mobile QR"))), Some(g::QR), tr("Mobile QR"), Kind::Normal, Act::SmooveDropQr(Some(StoreLink::Ios)));
        return;
    }

    // Staged files dropped onto SmooveDrop waiting for device pick.
    if !st.lan_staged.is_empty() {
        let bar = a.cut_top(36.0);
        ui.p.fill(bar, 12.0, c.accent.alpha(0.16));
        ui.p.stroke(bar, 12.0, 1.0, c.accent.alpha(0.55));
        let mut q = bar.inset(10.0, 0.0);
        ui.icon_button(q.cut_right(26.0).center(24.0, 24.0), g::CLOSE, tr("Cancel"), Act::SmooveDropClearStaged);
        q.cut_right(4.0);
        let count = plural(st.lan_staged.len() as u64, "file", "files", ["fichier", "fichiers"]);
        let msg = tr("{} ready, click a device to send").replace("{}", &count);
        ui.text(&msg, q, 12.0, 600, c.text);
        a.cut_top(8.0);
    }

    // Error banner
    if !st.lan_error.is_empty() {
        let er = a.cut_top(34.0);
        ui.p.fill(er, 10.0, c.warn.alpha(0.16));
        ui.text(&st.lan_error, er.inset(10.0, 0.0), 11.5, 500, c.warn);
        a.cut_top(8.0);
    }

    // Incoming transfer Accept / Decline card
    if let Some(offer) = &st.lan_offer {
        let card = a.cut_top(96.0);
        ui.p.fill(card, 14.0, c.accent.alpha(0.14));
        ui.p.stroke(card, 14.0, 1.0, c.accent.alpha(0.45));
        let mut q = card.inset(12.0, 10.0);
        let summary = format!("{} · {} ({})", offer.sender_alias, plural(offer.files.len() as u64, "file", "files", ["fichier", "fichiers"]), bytes(offer.total_bytes));
        ui.text(&summary, q.cut_top(20.0), 13.0, 600, c.text);
        let first_name = offer.files.first().map(|f| f.name.as_str()).unwrap_or("");
        ui.text(first_name, q.cut_top(16.0), 11.5, 400, c.dim);
        q.cut_top(6.0);
        let mut btns = q.cut_top(32.0);
        let w = ui.button_width(true, tr("Accept")).max(ui.button_width(true, tr("Decline")));
        ui.button(btns.cut_left(w), Some(g::CHECK), tr("Accept"), Kind::Primary, Act::SmooveDropOfferRespond(offer.session_id.clone(), true));
        btns.cut_left(8.0);
        ui.button(btns.cut_left(w), Some(g::CLOSE), tr("Decline"), Kind::Normal, Act::SmooveDropOfferRespond(offer.session_id.clone(), false));
        a.cut_top(8.0);
    }

    // Active / Completed Transfer progress card
    if let Some(tr_state) = &st.lan_transfer {
        let card = a.cut_top(82.0);
        ui.card(card);
        let mut q = card.inset(12.0, 9.0);
        let mut top = q.cut_top(20.0);
        let dir_lbl = match tr_state.direction {
            TransferDirection::Send => tr("Sending to"),
            TransferDirection::Receive => tr("Receiving from"),
        };
        let status_lbl = match &tr_state.status {
            TransferStatus::PendingAccept => tr("Waiting for accept…").to_string(),
            TransferStatus::Active => smooth_core::qos::format_live_rate(tr_state.speed_bps, st.cfg.qos.unit),
            TransferStatus::Done => tr("Done").to_string(),
            TransferStatus::Rejected => tr("Declined").to_string(),
            TransferStatus::Cancelled => tr("Cancelled").to_string(),
            TransferStatus::Error(e) => e.clone(),
        };
        let sw = ui.p.measure(&status_lbl, 11.5, 600) + 6.0;
        ui.right(&status_lbl, top.cut_right(sw), 11.5, 600, if tr_state.status == TransferStatus::Done { c.good } else { c.accent });
        ui.text(&format!("{dir_lbl} {}", tr_state.peer_alias), top, 12.5, 600, c.text);
        q.cut_top(4.0);
        let bar = q.cut_top(6.0);
        ui.p.fill(bar, 3.0, c.track);
        let fill_w = (bar.w * tr_state.fraction()).max(6.0);
        ui.p.fill(rect(bar.x, bar.y, fill_w, bar.h), 3.0, if tr_state.status == TransferStatus::Done { c.good } else { c.accent });
        q.cut_top(6.0);
        let mut bot = q.cut_top(30.0);
        if tr_state.status == TransferStatus::Active || tr_state.status == TransferStatus::PendingAccept {
            ui.button(bot.cut_right(ui.button_width(false, tr("Cancel"))), None, tr("Cancel"), Kind::Quiet, Act::SmooveDropCancel(tr_state.session_id.clone()));
        } else if tr_state.status == TransferStatus::Done && !tr_state.saved_dir.is_empty() {
            ui.button(bot.cut_right(ui.button_width(false, tr("Open folder"))), None, tr("Open folder"), Kind::Normal, Act::SmooveDropOpenFolder(tr_state.saved_dir.clone()));
        }
        ui.text(&tr_state.current_file, bot, 11.0, 400, c.dim);
        a.cut_top(8.0);
    }

    // Nearby devices list
    let drop_over = matches!(&st.drop_target, Some(DropHighlight::SmooveDrop(_)));
    if st.lan_peers.is_empty() {
        let card = a;
        if drop_over {
            ui.p.fill(card, 16.0, c.accent.alpha(0.14));
            ui.p.stroke(card, 16.0, 1.5, c.accent);
        } else {
            ui.card(card);
        }
        let mut q = card.inset(14.0, 14.0);
        ui.center(tr("No devices nearby"), q.cut_top(22.0), 13.0, 600, c.text);
        q.cut_top(4.0);
        ui.center(tr("Open LocalSend on your phone on the same Wi-Fi"), q.cut_top(18.0), 11.5, 400, c.dim);
        q.cut_top(12.0);
        let row = q.cut_top(32.0);
        if !st.admin_helper {
            ui.button(row.center(ui.button_width(true, tr("Open Windows Firewall (once)")), 32.0), Some(g::SHIELD), tr("Open Windows Firewall (once)"), Kind::Normal, Act::AdminHelperInstall);
        } else {
            let (x, y) = (ui.button_width(true, tr("Scan again")), ui.button_width(true, tr("Fix Public Wi-Fi")));
            let mut btns = row.center(x + 8.0 + y, 32.0);
            ui.button(btns.cut_left(x), Some(g::REFRESH), tr("Scan again"), Kind::Normal, Act::SmooveDropRefresh);
            btns.cut_left(8.0);
            ui.button(btns, Some(g::SHIELD), tr("Fix Public Wi-Fi"), Kind::Normal, Act::SmooveDropFixFirewall);
        }
    } else {
        for peer in st.lan_peers.iter().take(4) {
            let r = a.cut_top(52.0);
            let lit = match &st.drop_target {
                Some(DropHighlight::SmooveDrop(Some(fp))) => fp == &peer.fingerprint,
                Some(DropHighlight::SmooveDrop(None)) => st.lan_peers.len() == 1,
                _ => false,
            };
            if lit {
                ui.p.fill(r, 16.0, c.accent.alpha(0.18));
                ui.p.stroke(r, 16.0, 1.5, c.accent);
            } else {
                ui.card(r);
            }
            // Full-card target spot so dropping files anywhere on the peer card sends straight to this peer.
            ui.spot(r, &peer.alias, 16.0, Act::SmooveDropPeerSend(peer.fingerprint.clone())).glow = None;

            let mut q = r.inset(10.0, 8.0);
            let glyph = if peer.device_type.eq_ignore_ascii_case("mobile") { g::PHONE } else { g::SCREEN };
            let ico_r = q.cut_left(30.0).center(28.0, 28.0);
            ui.p.circle(ico_r.cx(), ico_r.cy(), 14.0, c.accent.alpha(0.16));
            ui.p.icon(glyph, ico_r, 14.0, c.accent);
            q.cut_left(8.0);

            let w = ui.button_width(true, tr("Send"));
            ui.button(q.cut_right(w).center(w, 32.0), Some(g::SEND), tr("Send"), Kind::Primary, Act::SmooveDropPeerSend(peer.fingerprint.clone()));
            q.cut_right(5.0);
            ui.icon_button(q.cut_right(32.0).center(32.0, 32.0), g::STASH, tr("Send clipboard"), Act::SmooveDropSendClipboard(peer.fingerprint.clone())).tip = Some(tr("Send clipboard").into());
            q.cut_right(6.0);

            ui.text(&peer.alias, rect(q.x, q.y + 1.0, q.w, 18.0), 13.0, 600, c.text);
            ui.text(&peer.device_model, rect(q.x, q.y + 19.0, q.w, 16.0), 11.0, 400, c.dim);
            a.cut_top(6.0);
        }
    }
}
