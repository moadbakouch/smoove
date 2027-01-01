//! The panels that open above the smaller islands.
use super::bar::*;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Count, Island, Seat};
use smooth_core::date::{span, DAY};
use smooth_core::i18n::{capital, plural, tr, weekday, weekday_short};
use smooth_core::spaces::Space;
use smooth_core::usage::{seats, Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform::wins::Win;

const PAD: f32 = 18.0;
const TOP: usize = 6;
/// The height of a workspace in the list.
const SPACE: f32 = 72.0;
/// One window among those of an app, where there is room for it: its name, and a picture as wide as a screen is.
pub const PREVIEW: (f32, f32) = preview_of(320.0);
const NAME: f32 = 34.0;
const fn preview_of(w: f32) -> (f32, f32) {
    (w, NAME + (w - 16.0) * 9.0 / 16.0 + 8.0)
}
const EDGE: f32 = 10.0;
const APART: f32 = 6.0;
const DOWNLOAD_CARD_H: f32 = 76.0;
/// How many windows stand in a row, and how big they can be so that all of them are seen.
fn windows_grid(st: &State, ctx: Ctx, id: &str) -> (usize, (f32, f32)) {
    let total = windows(st, ctx.monitor, id).len() + st.pairs_for_app(id, ctx.monitor).len();
    let dl_h = if st.download_info(id).is_some() { DOWNLOAD_CARD_H + APART } else { 0.0 };
    let (n, below) = (total.max(1), buttons_height(st, ctx.monitor, id));
    let mut w = PREVIEW.0;
    loop {
        let one = preview_of(w);
        let cols = (((ctx.w - 40.0 + APART) / (w + APART)) as usize).clamp(1, 4).min(n);
        let high = dl_h + n.div_ceil(cols) as f32 * (one.1 + below + APART) - APART + 2.0 * EDGE;
        if high <= ctx.h - 90.0 || w <= 150.0 {
            return (cols, one);
        }
        w -= 10.0;
    }
}

pub fn size(st: &State, ctx: Ctx, w: &What) -> (f32, f32) {
    let max = ctx.h - 90.0;
    match w {
        What::Weather => (400.0, 376.0),
        What::Windows(id) => {
            let (cols, one) = windows_grid(st, ctx, id);
            let dl_h = if st.download_info(id).is_some() { DOWNLOAD_CARD_H + APART } else { 0.0 };
            let total = windows(st, ctx.monitor, id).len() + st.pairs_for_app(id, ctx.monitor).len();
            let rows = total.max(1).div_ceil(cols) as f32;
            (cols as f32 * (one.0 + APART) - APART + 2.0 * EDGE, (dl_h + rows * (one.1 + buttons_height(st, ctx.monitor, id) + APART) - APART + 2.0 * EDGE).min(max))
        }
        What::Widget(i) => match i {
            Island::Memory => (368.0, PAD * 2.0 + 30.0 + 92.0 + 34.0 + TOP as f32 * 38.0),
            Island::Cpu => {
                let fan_h = if st.fans.is_empty() { 0.0 } else { 36.0 };
                (368.0, PAD * 2.0 + 30.0 + 92.0 + fan_h + 34.0 + TOP as f32 * 38.0)
            }
            Island::Network => {
                let apps_count = ordered_network_apps(st).len();
                let apps_h = if apps_count > 0 { 26.0 + apps_count as f32 * 44.0 } else { 0.0 };
                (384.0, (PAD * 2.0 + 30.0 + 144.0 + 66.0 + apps_h).min(max).min(560.0))
            }
            Island::Disk => (330.0, PAD * 2.0 + 34.0 + st.stats.disks.len().max(1) as f32 * 72.0 + 40.0),
            Island::Ai => (404.0, (PAD * 2.0 + 34.0 + if plans(st).next().is_none() { 210.0 } else { plans_height(st) - 10.0 }).min(max).min(620.0)),
            Island::ScreenTime => (350.0, PAD * 2.0 + 40.0 + 60.0 + 118.0 + 8.0 + 6.0 * 38.0),
            Island::Wallpaper => (440.0, 460.0f32.min(max)),
            Island::Spaces => {
                let stage_warn = if st.cfg.bar.stage.enabled { 56.0 } else { 0.0 };
                let bar_row = if st.space_bringing.is_some() { 44.0 } else { 0.0 };
                (416.0, (PAD * 2.0 + 34.0 + 34.0 + stage_warn + bar_row + 48.0 + if st.spaces.is_empty() { 114.0 } else { st.spaces.len() as f32 * SPACE }).min(max).min(620.0))
            }
            Island::Apps => {
                let n = st.dock_on(ctx.monitor).len().saturating_sub(ctx.apps).max(1);
                (n.min(5) as f32 * 84.0 + 24.0, (n.div_ceil(5) as f32 * 86.0 + 24.0).min(max))
            }
            Island::SmooveDrop => (420.0, (PAD * 2.0 + super::smoovedrop::panel_height(st)).min(max)),
            Island::Camera => (420.0, (PAD * 2.0 + super::camera::PANEL_H).min(max)),
            Island::PhoneMirror => (420.0, (PAD * 2.0 + super::phone_mirror::panel_height(st)).min(max)),
            Island::KeepAwake => (372.0, 224.0 + if st.keep_awake { 68.0 } else { 0.0 }),
            Island::Shelf => (420.0, (PAD * 2.0 + super::shelf::panel_height(st)).min(max)),
            _ => (300.0, 200.0),
        },
        _ => (300.0, 200.0),
    }
}

pub fn windows<'s>(st: &'s State, monitor: isize, id: &str) -> Vec<&'s Win> {
    st.windows_on(id, monitor)
}

/// Processes ordered strictly high-to-low by memory or CPU, or locked to the hovered snapshot order while hovered.
pub fn ordered_top_processes(st: &State, memory: bool) -> Vec<smooth_platform::stats::Process> {
    let mut live = st.top.clone();
    live.sort_by(|a, b| if memory { b.memory.cmp(&a.memory).then_with(|| a.exe.cmp(&b.exe)) } else { b.cpu.total_cmp(&a.cpu).then_with(|| b.memory.cmp(&a.memory)).then_with(|| a.exe.cmp(&b.exe)) });
    if st.stats_pill_hovered && !st.frozen_proc_order.is_empty() {
        let mut out = Vec::with_capacity(TOP);
        for key in &st.frozen_proc_order {
            if let Some(p) = live.iter().find(|p| p.exe.eq_ignore_ascii_case(key)) {
                out.push(p.clone());
            }
        }
        out.truncate(TOP);
        return out;
    }
    live.truncate(TOP);
    live
}

/// Active network apps ordered strictly high-to-low by live bandwidth, or locked to the hovered snapshot order while hovered.
pub fn ordered_network_apps(st: &State) -> Vec<smooth_platform::stats::NetApp> {
    let mut live = st.net_apps.clone();
    if let Some(top) = &st.net_top {
        if !live.iter().any(|a| a.exe.eq_ignore_ascii_case(&top.exe)) {
            live.push(top.clone());
        }
    }
    live.sort_by(|a, b| b.rate_bps.total_cmp(&a.rate_bps).then_with(|| a.exe.cmp(&b.exe)));
    if st.stats_pill_hovered && !st.frozen_net_order.is_empty() {
        let mut out = Vec::with_capacity(5);
        for key in &st.frozen_net_order {
            if let Some(a) = live.iter().find(|a| a.exe.eq_ignore_ascii_case(key)) {
                out.push(a.clone());
            }
        }
        out.truncate(5);
        return out;
    }
    live.truncate(5);
    live
}
fn title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    title_settings(ui, a, s, right, None);
}
fn title_settings(ui: &mut Ui, a: &mut Rect, s: &str, right: &str, page: Option<Page>) {
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    if let Some(p) = page {
        let b = h.cut_right(28.0);
        ui.icon_button(rect(b.x, b.cy() - 14.0, 28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(p)));
        h.cut_right(4.0);
    }
    if !right.is_empty() {
        let w = ui.p.measure(right, 12.5, 400) + 4.0;
        ui.right(right, h.cut_right(w), 12.5, 400, ui.c.dim);
    }
    ui.text(s, h, 15.0, 600, ui.c.text);
}

pub fn draw(ui: &mut Ui, w: &What) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let i = match w {
        What::Weather => return weather(ui, a),
        What::Windows(id) => return app_windows(ui, id),
        What::Carried(h) => {
            if let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) {
                preview(ui, w, ui.p.area(), false, vec![]);
            }
            return;
        }
        What::Widget(i) => *i,
        _ => return,
    };
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            title_settings(ui, &mut a, tr("Memory"), &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)), Some(Page::Bar));
            big(ui, &mut a, v, tr("in use"));
            top(ui, a, true);
        }
        Island::Cpu => {
            title_settings(ui, &mut a, tr("Processor"), "", Some(Page::Bar));
            let mut r = a.cut_top(80.0);
            a.cut_top(12.0);
            ui.card(r);
            r = r.inset(14.0, 12.0);
            ui.text(&percent(st.stats.cpu), r.cut_left(86.0), 26.0, 600, c.text);
            let mut h: Vec<f32> = st.cpu.iter().copied().collect();
            while h.len() < 60 {
                h.insert(0, 0.0);
            }
            ui.p.chart(r, &h, 2.0, load_color(&c, st.stats.cpu), true);
            if !st.fans.is_empty() {
                let mut fr = a.cut_top(28.0);
                a.cut_top(8.0);
                for fan in st.fans.iter().take(3) {
                    if let Some(rpm) = fan.rpm {
                        let lbl = format!("{} {} RPM", fan.name, rpm);
                        let w = (ui.p.measure(&lbl, 11.0, 500) + 16.0).min(fr.w);
                        let pill = fr.cut_left(w);
                        ui.p.fill(pill, 10.0, c.well);
                        ui.center(&lbl, pill, 11.0, 500, c.dim);
                        fr.cut_left(6.0);
                    }
                }
            }
            top(ui, a, false);
        }
        Island::Network => {
            let unit = st.cfg.qos.unit;
            let right_lbl = match &st.vpn {
                Some(v) => format!("{} · {}", v.provider, if st.net.name.is_empty() { tr("VPN") } else { &st.net.name }),
                None => {
                    if st.net.name.is_empty() {
                        tr("Not connected").into()
                    } else {
                        st.net.name.clone()
                    }
                }
            };
            title_settings(ui, &mut a, tr("Network"), &right_lbl, Some(Page::Tools));
            let r = a.cut_top(132.0);
            a.cut_top(12.0);
            ui.card(r);
            let peak = st.traffic.iter().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
            for (k, col) in [(0, c.accent), (1, c.good)] {
                let mut h: Vec<f32> = st.traffic.iter().map(|t| if k == 0 { t.0 } else { t.1 } / peak).collect();
                while h.len() < 60 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(r.inset(12.0, 16.0), &h, 2.0, col, k == 0);
            }
            ui.right(&smooth_core::qos::format_live_rate(peak as f64, unit), rect(r.x, r.y + 5.0, r.w - 10.0, 14.0), 10.5, 400, c.faint);
            let cards = a.cut_top(66.0);
            for (r, (l, v, col)) in cards.columns(2, 10.0).into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
                ui.card(r);
                ui.p.circle(r.x + 17.0, r.y + 21.0, 4.0, col);
                ui.text(l, rect(r.x + 28.0, r.y + 11.0, r.w - 34.0, 18.0), 12.0, 400, c.dim);
                ui.text(&smooth_core::qos::format_live_rate(v, unit), rect(r.x + 14.0, r.y + 31.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
            }
            let apps = ordered_network_apps(st);
            if !apps.is_empty() {
                a.cut_top(10.0);
                let mut hdr = a.cut_top(16.0);
                ui.text(tr("Active network apps"), hdr.cut_left(hdr.w), 11.5, 600, c.dim);
                let own = std::process::id();
                let kw = end_task_width(ui);
                for app in apps {
                    a.cut_top(6.0);
                    let row = a.cut_top(38.0);
                    ui.card(row);
                    let mut inner = row.inset(10.0, 0.0);
                    ui.picture(&IconRef::App(app.exe.clone()), inner.cut_left(22.0).center(20.0, 20.0));
                    inner.cut_left(8.0);
                    let killable = smooth_core::stats::can_end_process_exe(&app.exe) && app.pids.iter().any(|&(pid, _)| pid > 4 && pid != own);
                    if killable {
                        let kr = inner.cut_right(kw).center(kw, 24.0);
                        end_task_button(ui, kr, &st.app_name(&app.exe), app.exe.clone(), app.pids.clone());
                        inner.cut_right(6.0);
                    }
                    if app.rate_bps > 1024.0 {
                        let spd = smooth_core::qos::format_live_rate(app.rate_bps, unit);
                        let sw = ui.p.measure(&spd, 11.5, 600) + 6.0;
                        ui.right(&spd, inner.cut_right(sw), 11.5, 600, c.accent);
                        inner.cut_right(4.0);
                    }
                    ui.text(&st.app_name(&app.exe), inner, 12.5, 500, c.text);
                }
            }
        }
        Island::Disk => {
            title_settings(ui, &mut a, tr("Disks"), "", Some(Page::Bar));
            a.cut_top(4.0);
            for d in &st.stats.disks {
                let r = a.cut_top(72.0).inset(0.0, 4.0);
                ui.card(r);
                let mut q = r.inset(14.0, 11.0);
                let name = if d.label.is_empty() { format!("{} {}:", tr("Disk"), d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
                let mut t = q.cut_top(20.0);
                ui.right(&format!("{} {}", bytes(d.free), tr("free")), t.cut_right(110.0), 12.0, 400, c.dim);
                ui.text(&name, t, 13.0, 600, c.text);
                let b = rect(q.x, q.bottom() - 10.0, q.w, 7.0);
                let v = 1.0 - d.free as f32 / d.total.max(1) as f32;
                ui.p.fill(b, 3.5, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(7.0), b.h), 3.5, disk_color(&c, d));
                ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", d.letter)));
            }
            a.cut_top(6.0);
            ui.button(a.cut_top(34.0), None, tr("Free up space"), Kind::Normal, Act::Url("ms-settings:storagesense".into()));
        }
        Island::Ai => limits(ui, a),
        Island::ScreenTime => screen(ui, a),
        Island::Wallpaper => {
            title_settings(ui, &mut a, tr("Wallpaper"), "", Some(Page::Look));
            a.cut_top(4.0);
            let foot = a.cut_bottom(34.0);
            a.cut_bottom(10.0);
            ui.button(foot, None, tr("Personalisation"), Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
            ui.out.body = Some((a, st.wallpapers.len().div_ceil(3) as f32 * 88.0));
        }
        Island::SmooveDrop => super::smoovedrop::draw_panel(ui, a),
        Island::Camera => super::camera::draw_panel(ui, a),
        Island::PhoneMirror => super::phone_mirror::draw_panel(ui, a),
        Island::Shelf => super::shelf::draw_panel(ui, a),
        Island::KeepAwake => {
            use smooth_core::shutdown as sd;
            title_settings(ui, &mut a, tr("Keep awake"), "", Some(Page::Tools));
            a.cut_top(4.0);
            if st.keep_awake {
                let r = a.cut_top(54.0);
                a.cut_top(14.0);
                ui.card(r);
                let mut q = r.inset(12.0, 0.0);
                let ring = q.cut_left(30.0);
                let frac = st.keep_awake_until.map_or(1.0, |u| {
                    let left = u.saturating_duration_since(std::time::Instant::now()).as_secs_f32();
                    (left / st.keep_awake_total.max(1) as f32).clamp(0.0, 1.0)
                });
                ui.p.ring(ring.cx(), ring.cy(), 12.0, 3.0, frac, c.accent, c.track);
                super::bar::draw_plug_icon(ui.p, ring.center(13.0, 13.0), c.accent, true);
                q.cut_left(10.0);
                let sw = ui.p.measure(tr("Stop"), 13.0, 600) + 28.0;
                ui.button(q.cut_right(sw).center(sw, 32.0), None, tr("Stop"), Kind::Normal, Act::KeepAwakeFor(0));
                q.cut_right(8.0);
                let mid = q.cy();
                let status = super::bar::keep_awake_left_text(st).unwrap_or_else(|| tr("Indefinite").into());
                ui.text(&status, rect(q.x, mid - 19.0, q.w, 20.0), 14.5, 600, c.text);
                ui.text(tr("keeping your PC awake"), rect(q.x, mid + 1.0, q.w, 17.0), 12.0, 400, c.dim);
            }
            // Type-in minutes box + live "until HH:MM" readout (matches Shut down in).
            let mut row = a.cut_top(44.0);
            let field = row.cut_left(96.0);
            let on = st.field == Some(Field::KeepAwake);
            ui.p.fill(field, 13.0, if on { c.raised } else { c.well });
            let sp = ui.spot(field, tr("Minutes"), 13.0, Act::Field(Field::KeepAwake));
            sp.role = Role::Field;
            sp.glow = None;
            ui.edit(field.inset(14.0, 0.0), Field::KeepAwake, "", 20.0);
            if st.draft(Field::KeepAwake).is_empty() {
                ui.text(&st.keep_awake_pick.to_string(), field.inset(14.0, 0.0), 20.0, 600, if on { c.faint } else { c.text });
            }
            row.cut_left(12.0);
            let typed = st.draft(Field::KeepAwake).trim();
            let wrong = !typed.is_empty() && sd::minutes(typed).is_none();
            if wrong {
                ui.para(tr("From 1 minute to 24 hours, like 45 or 1h30"), rect(row.x, row.cy() - 17.0, row.w, 34.0), 12.0, c.dim);
            } else {
                ui.text(tr("minutes"), rect(row.x, row.cy() - 19.0, row.w, 20.0), 13.5, 600, c.text);
                let at = st.clock((st.now / 60 + st.keep_awake_pick).rem_euclid(1440));
                ui.text(&tr("until {}").replace("{}", &at), rect(row.x, row.cy() + 1.0, row.w, 17.0), 12.0, 400, c.dim);
            }
            a.cut_top(12.0);
            ui.slider(a.cut_top(32.0), sd::to_slider(st.keep_awake_pick), Some(g::TIMER), tr("Keep awake"), Slide::KeepAwake);
            a.cut_top(14.0);
            let mut btns = Rect { h: 38.0, ..a };
            let indef_on = st.keep_awake && st.keep_awake_until.is_none();
            let indef_lbl = if indef_on { tr("Indefinite (On)") } else { tr("Indefinite") };
            let iw = ui.button_width(false, indef_lbl).min(btns.w * 0.44);
            ui.button(btns.cut_right(iw), None, indef_lbl, if indef_on { Kind::Primary } else { Kind::Normal }, Act::KeepAwakeFor(u64::MAX));
            btns.cut_right(8.0);
            if wrong {
                ui.p.fill(btns, 14.0, c.well);
                ui.center(tr("Keep awake for…"), btns, 13.0, 600, c.faint);
            } else {
                let secs = (st.keep_awake_pick.clamp(1, sd::MOST) * 60) as u64;
                let time = span(secs as i64);
                let label = if st.keep_awake && st.keep_awake_until.is_some() { tr("Change to {}") } else { tr("Keep awake for {}") }.replace("{}", &time);
                ui.button(btns, None, &label, Kind::Primary, Act::KeepAwakeFor(secs));
            }
        }
        Island::Spaces => {
            let mut head = a.cut_top(28.0);
            a.cut_top(6.0);
            if !st.cfg.bar.order.contains(&Island::Spaces) {
                let lbl = tr("Show on bar");
                let w = ui.p.measure(lbl, 13.0, 600) + 30.0;
                ui.button(head.cut_right(w).center(w, 26.0), None, lbl, Kind::Normal, Act::SpacesShowOnBar);
                head.cut_right(6.0);
            }
            ui.text(tr("Workspaces"), head, 15.0, 600, c.text);

            // Compact option row: optionally minimize unrelated windows when switching workspaces.
            let opt_r = a.cut_top(28.0);
            a.cut_top(6.0);
            let hide_others = st.cfg.bar.space_hide_others;
            ui.text(tr("Minimize other windows when switching"), rect(opt_r.x, opt_r.y, opt_r.w - 48.0, opt_r.h), 12.0, 400, c.dim);
            ui.toggle(opt_r, 0.0, 12.0, hide_others, tr("Minimize other windows when switching"), Act::Set(std::rc::Rc::new(|c| c.bar.space_hide_others ^= true)));

            let stage_on = st.cfg.bar.stage.enabled;
            if stage_on {
                let warn_r = a.cut_top(48.0);
                a.cut_top(8.0);
                ui.p.fill(warn_r, 12.0, c.warn.alpha(0.14));
                ui.p.stroke(warn_r, 12.0, 1.0, c.warn.alpha(0.45));
                let mut wr = warn_r.inset(11.0, 7.0);
                ui.p.icon(g::INFO, wr.cut_left(22.0), 15.0, c.warn);
                wr.cut_left(6.0);
                ui.p.text(
                    tr("StageFlow is on. Opening a workspace will turn it off, and saving is disabled."),
                    wr,
                    smooth_compose::TextStyle { size: 11.8, weight: 500, align: smooth_compose::Align::Left, color: c.text, wrap: true },
                );
            }

            if let Some((bid, done, total)) = st.space_bringing {
                let prog_r = a.cut_top(38.0);
                a.cut_top(6.0);
                ui.p.fill(prog_r, 11.0, c.accent.alpha(0.14));
                ui.p.stroke(prog_r, 11.0, 1.0, c.accent.alpha(0.45));
                let mut pr = prog_r.inset(10.0, 0.0);
                let cw = ui.p.measure(tr("Cancel"), 13.0, 600) + 26.0;
                ui.button(pr.cut_right(cw).center(cw, 26.0), None, tr("Cancel"), Kind::Normal, Act::SpaceCancel);
                pr.cut_right(8.0);
                let name = st.spaces.iter().find(|s| s.id == bid).map_or(tr("Workspace"), |s| s.name.as_str());
                let msg = format!("{} {} ({done}/{total})", tr("Opening"), name);
                ui.text(&msg, pr, 12.5, 600, c.text);
            }

            let mut foot = a.cut_bottom(48.0);
            foot.cut_top(12.0);
            if stage_on {
                // Saving a workspace is disabled while StageFlow is active so tucked windows are never saved broken.
                ui.p.fill(foot, 11.0, c.well);
                ui.p.stroke(foot, 11.0, 1.0, c.line.alpha(c.line.a * 0.5));
                ui.center(tr("Turn off StageFlow to save a workspace"), foot, 12.0, 500, c.faint);
                let ds = ui.spot(foot, tr("Turn off StageFlow to save a workspace"), 11.0, Act::None);
                ds.glow = None;
                ds.tip = Some(tr("Turn off StageFlow to save a workspace").into());
            } else {
                let label = tr("Save what is open");
                let w = ui.p.measure(label, 13.0, 600) + 32.0;
                ui.button(foot.cut_right(w), None, label, Kind::Primary, Act::Submit(Field::SpaceName));
                foot.cut_right(8.0);
                ui.field(foot, Field::SpaceName, tr("Name"), None, 13.0);
            }
            if st.spaces.is_empty() {
                ui.empty(a, g::SPACES, tr("Arrange your windows, then save them"), tr("One click brings them all back"));
            } else {
                ui.out.body = Some((a, st.spaces.len() as f32 * SPACE));
            }
        }
        Island::Apps => {
            let dock = st.dock_on(ui.ctx.monitor);
            let rest = &dock[ui.ctx.apps.min(dock.len())..];
            for (n, t) in rest.iter().enumerate() {
                let r = rect(12.0 + (n % 5) as f32 * 84.0, 12.0 + (n / 5) as f32 * 86.0, 84.0, 86.0).inset(2.0, 2.0);
                let name = st.app_name(&t.id);
                let s = ui.spot(r, &name, 14.0, Act::App(t.id.clone()));
                s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
                (s.drag, s.pic) = (Some(t.id.clone()), Some(t.id.clone()));
                let draw = match st.icon(st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id)) {
                    Some(b) => Drawn::Icon(b, 1.0),
                    None => Drawn::Letter(name.clone()),
                };
                let (progress, draw) = super::bar::marked(ui, t, draw);
                ui.out.sprites.push(Sprite { key: t.id.clone(), r: rect(r.cx() - 18.0, r.y + 12.0, 36.0, 36.0), draw, magnify: false });
                ui.center(&name, rect(r.x + 4.0, r.bottom() - 26.0, r.w - 8.0, 18.0), 11.5, 400, c.text);
                if !t.windows.is_empty() && !st.cfg.bar.launcher {
                    let col = if st.alert(t) { c.warn } else { c.accent };
                    super::bar::under_icon(ui, &t.id, (r.cx(), r.y + 51.0), 36.0, 6.0, col, progress);
                }
            }
        }
        _ => {}
    }
}

fn space(ui: &mut Ui, r: Rect, s: &Space) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    if st.space_now == Some(s.id) && st.space_edit != Some(s.id) && st.space_doomed != Some(s.id) {
        ui.p.stroke(r, 16.0, 1.2, c.accent.alpha(0.65));
    }
    let mut a = r.inset(14.0, 0.0);
    if st.space_edit == Some(s.id) {
        ui.icon_button(a.cut_right(32.0).center(32.0, 32.0), g::CHECK, tr("Save"), Act::Submit(Field::SpaceRename));
        a.cut_right(8.0);
        return ui.field(a.center(a.w, 34.0), Field::SpaceRename, tr("Name"), None, 13.0);
    }
    if st.space_doomed == Some(s.id) {
        for (label, kind, act) in [(tr("Delete"), Kind::Primary, Act::SpaceDelete(s.id, true)), (tr("Cancel"), Kind::Normal, Act::SpaceKeep)] {
            let w = ui.p.measure(label, 13.0, 600) + 28.0;
            ui.button(a.cut_right(w).center(w, 32.0), None, label, kind, act);
            a.cut_right(8.0);
        }
        return ui.text(&tr("Delete {}?").replace("{}", &s.name), a, 13.0, 400, c.text);
    }
    let n = s.windows.len();
    let windows = plural(n as u64, "window", "windows", ["fenêtre", "fenêtres"]);
    let stage_on = st.cfg.bar.stage.enabled;
    let card_spot = ui.spot(r, &format!("{}, {windows}", s.name), 16.0, Act::SpaceOpen(s.id));
    if stage_on {
        card_spot.tip = Some(tr("Opening this workspace will turn off StageFlow").into());
    }
    for (glyph, label, act) in [(g::DELETE, tr("Delete"), Act::SpaceDelete(s.id, false)), (g::EDIT, tr("Rename"), Act::SpaceRename(Some(s.id)))] {
        let b = a.cut_right(32.0).center(30.0, 30.0);
        ui.icon_button(b, glyph, label, act).tip = Some(label.into());
    }
    let save_b = a.cut_right(32.0).center(30.0, 30.0);
    if stage_on {
        ui.p.icon(g::SAVE, save_b, 14.0, c.faint.alpha(0.45));
        let ds = ui.spot(save_b, tr("Turn off StageFlow to save a workspace"), 9.0, Act::None);
        ds.glow = None;
        ds.tip = Some(tr("Turn off StageFlow to save a workspace").into());
    } else {
        ui.icon_button(save_b, g::SAVE, tr("Save what is open here"), Act::SpaceUpdate(s.id)).tip = Some(tr("Save what is open here").into());
    }
    a.cut_right(8.0);
    let on = st.space_now == Some(s.id);
    ui.text(&s.name, rect(a.x, r.y + 10.0, a.w, 20.0), 13.5, 600, if on { c.accent } else { c.text });
    let mut row = rect(a.x, r.y + 33.0, a.w, 20.0);
    let apps = crate::spaces::apps_of(s);
    let fit = ((row.w - 70.0) / 25.0).max(1.0) as usize;
    for id in apps.iter().take(fit) {
        ui.picture(&IconRef::App(st.cfg.bar.icons.get(*id).cloned().unwrap_or(id.to_string())), row.cut_left(20.0));
        row.cut_left(5.0);
    }
    row.cut_left(3.0);
    ui.text(&windows, row, 12.0, 400, c.dim);
}

fn big(ui: &mut Ui, a: &mut Rect, v: f32, what: &str) {
    let c = ui.c;
    let r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    let mut q = r.inset(16.0, 0.0);
    let ring = q.cut_left(56.0);
    ui.p.ring(ring.cx(), ring.cy(), 24.0, 6.0, v, load_color(&c, v), c.track);
    q.cut_left(16.0);
    ui.text(&percent(v), rect(q.x, q.cy() - 25.0, q.w, 32.0), 26.0, 600, c.text);
    ui.text(what, rect(q.x, q.cy() + 7.0, q.w, 18.0), 12.5, 400, c.dim);
}

/// Small loads with a digit after the point, or everything would be 0%.
fn share(v: f32) -> String {
    let p = v * 100.0;
    let s = if p < 9.95 { format!("{p:.1}%") } else { format!("{p:.0}%") };
    if smooth_core::i18n::french() {
        s.replace('.', ",")
    } else {
        s
    }
}
/// Width of the themed one-click End task pill (`× End`).
fn end_task_width(ui: &Ui) -> f32 {
    (ui.p.measure(tr("End"), 11.5, 600) + 32.0).ceil().max(54.0)
}
/// Theme-matched red-tinted pill button (`× End`) used across CPU, Memory, and Network widgets.
fn end_task_button(ui: &mut Ui, r: Rect, name: &str, exe: String, pids: Vec<(u32, u64)>) {
    let c = ui.c;
    ui.p.fill(r, 8.0, c.bad.alpha(0.14));
    ui.p.stroke(r, 8.0, 1.0, c.bad.alpha(0.32));
    let mut q = r.inset(7.0, 0.0);
    ui.p.icon(g::CLOSE, q.cut_left(11.0), 9.0, c.bad);
    q.cut_left(4.0);
    ui.text(tr("End"), q, 11.5, 600, c.bad);
    let s = ui.spot(r, &format!("{} {name}", tr("End task")), 8.0, Act::EndExe(exe, pids));
    s.tip = Some(tr("End task").into());
}
fn top(ui: &mut Ui, mut a: Rect, memory: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.text(if memory { tr("Takes the most memory") } else { tr("Works the hardest") }, a.cut_top(28.0), 12.5, 600, c.dim);
    a.cut_top(6.0);
    let own = std::process::id();
    let kw = end_task_width(ui);
    for p in ordered_top_processes(st, memory) {
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(p.exe.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        let kill_r = r.cut_right(kw).center(kw, 28.0);
        let killable = smooth_core::stats::can_end_process_exe(&p.exe) && p.pids.iter().any(|&(pid, _)| pid > 4 && pid != own);
        if killable {
            let name = st.app_name(&p.exe);
            end_task_button(ui, kill_r, &name, p.exe.clone(), p.pids.clone());
        }
        r.cut_right(8.0);
        ui.right(&if memory { bytes(p.memory) } else { share(p.cpu) }, r.cut_right(68.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&p.exe), r, 13.0, 400, c.text);
    }
}

fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let mut h = a.cut_top(64.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(60.0), Ui::style(42.0, 400, c.text, smooth_compose::Align::Left));
    h.cut_left(8.0);
    ui.text(&degrees(st, w.temp), h.cut_left(84.0), 38.0, 600, c.text);
    let gear = h.cut_right(28.0);
    ui.icon_button(rect(gear.x, gear.y + 6.0, 28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Feeds)));
    h.cut_right(6.0);
    ui.right(town, rect(h.x, h.y + 10.0, h.w, 22.0), 15.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 32.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(8.0);
    let row = a.cut_top(24.0).columns(3, 4.0);
    for (r, (l, v)) in row.into_iter().zip([(tr("Feels like"), degrees(st, w.feels)), (tr("Wind"), format!("{:.0} km/h", w.wind)), (tr("Humidity"), format!("{:.0}%", w.humidity))]) {
        let lw = ui.p.measure(l, 12.0, 400) + 5.0;
        ui.text(l, r, 12.0, 400, c.faint);
        ui.text(&v, rect(r.x + lw, r.y, r.w - lw, r.h), 12.0, 600, c.dim);
    }
    a.cut_top(10.0);
    let hours = a.cut_top(92.0);
    ui.card(hours);
    for (r, (h, t, s, rain)) in hours.inset(8.0, 8.0).columns(7, 0.0).into_iter().zip(w.hours.iter().step_by(2)) {
        ui.center(&st.clock(*h as i64 * 60), rect(r.x, r.y, r.w, 16.0), 10.8, 400, c.faint);
        ui.p.text(sky_glyph(*s, (6..21).contains(h)), rect(r.x, r.y + 18.0, r.w, 24.0), Ui::style(17.0, 400, c.text, smooth_compose::Align::Center));
        ui.center(&degrees(st, *t), rect(r.x, r.y + 43.0, r.w, 18.0), 13.0, 600, c.text);
        ui.center(&if *rain >= 10.0 { format!("{rain:.0}%") } else { String::new() }, rect(r.x, r.y + 61.0, r.w, 14.0), 10.5, 400, c.accent);
    }
    a.cut_top(10.0);
    let (lo, hi) = w.days.iter().take(5).fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.1), m.1.max(d.2)));
    for (n, (d, l, h, s)) in w.days.iter().take(5).enumerate() {
        let mut r = a.cut_top(27.0);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.weekday())) };
        ui.text(&name, r.cut_left(108.0), 13.0, 400, c.text);
        ui.p.text(sky_glyph(*s, true), r.cut_left(34.0), Ui::style(15.0, 400, c.text, smooth_compose::Align::Center));
        ui.right(&degrees(st, *l), r.cut_left(38.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, *h), r.cut_right(36.0), 12.5, 600, c.text);
        let b = rect(r.x + 10.0, r.cy() - 2.5, r.w - 14.0, 5.0);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, 2.5, c.track);
        ui.p.fill_gradient(rect(b.x + b.w * (l - lo) / k, b.y, (b.w * (h - l) / k).max(5.0), 5.0), 2.5, &[(0.0, c.accent), (1.0, c.warn)], true);
    }
}
pub(super) fn sky_name(s: smooth_core::feeds::Sky) -> &'static str {
    use smooth_core::feeds::Sky::*;
    match s {
        Clear => tr("Clear"),
        Partly => tr("Partly cloudy"),
        Cloudy => tr("Cloudy"),
        Fog => tr("Fog"),
        Rain => tr("Rain"),
        Snow => tr("Snow"),
        Storm => tr("Storm"),
    }
}

/// What a limit is on, in words.
pub fn window_name(w: &Window) -> String {
    match w.length / DAY {
        _ if !w.label.is_empty() => &w.label,
        _ if w.length == 0 => tr("Limit"),
        0 | 1 => tr("Session"),
        2..=10 => tr("Week"),
        _ => tr("Month"),
    }
    .to_string()
}
/// The accounts of the panel.
fn plans(st: &State) -> impl Iterator<Item = &Plan> {
    st.accounts.iter().zip(seats(&st.cfg.ai, &st.accounts)).filter(|x| x.1 != Seat::Hidden).map(|x| x.0)
}
const HEAD: f32 = 30.0;
const LIMIT: f32 = 44.0;
const LINE: f32 = 20.0;
/// The worst that is about to happen to an account.
fn trouble(p: &Plan, now: i64) -> Option<String> {
    let soon = p.windows.iter().filter(|w| w.used < 99.5).filter_map(|w| Some((w.runs_out(now)?, w)));
    soon.min_by_key(|s| s.0).map(|(s, w)| format!("{}: {} {}", window_name(w), tr("at this pace runs out in"), span(s)))
}
fn plan_height(p: &Plan, now: i64) -> f32 {
    let lines = trouble(p, now).is_some() as u8 + (p.spare > 0) as u8;
    26.0 + HEAD + p.windows.len() as f32 * LIMIT + lines as f32 * LINE + 10.0
}
fn plans_height(st: &State) -> f32 {
    plans(st).map(|p| plan_height(p, utc(st))).sum()
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let gear = rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0);
    let refresh = rect(gear.x - 32.0, a.y - 3.0, 30.0, 30.0);
    let what = if st.cfg.ai.count == Count::Left { tr("what is left") } else { tr("what is used") };
    let w = ui.p.measure(tr("AI limits"), 15.0, 600) + 9.0;
    ui.text(what, rect(a.x + w, a.y + 1.0, a.w - w - 62.0, 24.0), 12.5, 400, ui.c.faint);
    title(ui, &mut a, tr("AI limits"), "");
    ui.icon_button(refresh, g::RESTART, tr("Refresh limits"), Act::LimitsRefresh).tip = Some(tr("Refresh limits").into());
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai)));
    a.cut_top(4.0);
    if plans(st).next().is_none() {
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::BOLT, tr("No numbers yet"), tr("Choose where they should come from"));
        ui.button(foot, None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        return;
    }
    ui.out.body = Some((a, plans_height(st)));
}
fn plan(ui: &mut Ui, r: Rect, p: &Plan) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    ui.card(r);
    let mut q = r.inset(15.0, 13.0);
    let mut h = q.cut_top(HEAD).inset(0.0, 1.0);
    h.h = 22.0;
    // The program of that service lends its icon, if it is here.
    let app = st.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&p.maker)).or_else(|| st.apps.iter().find(|a| a.name.starts_with(&p.maker)));
    let icon = h.cut_left(22.0);
    match app {
        Some(a) => ui.picture(&IconRef::App(a.id.clone()), icon),
        None => letter(ui.p, &c, &p.maker, icon),
    }
    h.cut_left(9.0);
    if now - p.seen > 1800 {
        let old = format!("{} {}", tr("Last seen"), span(now - p.seen));
        let w = ui.p.measure(&old, 11.5, 400) + 4.0;
        ui.right(&old, h.cut_right(w), 11.5, 400, c.faint);
    }
    let w = ui.p.measure(&p.name, 14.0, 600).min(h.w) + 7.0;
    ui.text(&p.name, h.cut_left(w), 14.0, 600, c.text);
    if p.name != p.maker {
        ui.text(&p.maker, h, 12.0, 400, c.faint);
    }
    for w in &p.windows {
        let mut l = q.cut_top(LIMIT);
        let w = w.current(now);
        let v = w.used / 100.0;
        let shown = st.cfg.ai.shown(v);
        let mut t = l.cut_top(20.0);
        ui.right(&percent(shown), t.cut_right(42.0), 13.0, 600, if v > 0.8 { load_color(&c, v) } else { c.text });
        let left = w.resets_at - now;
        let when = match left {
            _ if w.resets_at == 0 => String::new(),
            1.. => format!("{} {}", tr("resets in"), span(left)),
            _ => tr("just reset").into(),
        };
        let long = ui.p.measure(&when, 12.0, 400) + 6.0;
        ui.right(&when, t.cut_right(long), 12.0, 400, c.faint);
        ui.text(&window_name(&w), t, 13.0, 400, c.dim);
        let bar = rect(l.x, l.y + 5.0, l.w, 7.0);
        ui.p.fill(bar, 3.5, load_track(&c, v));
        if shown > 0.0 {
            ui.p.fill(rect(bar.x, bar.y, (bar.w * shown.min(1.0)).max(7.0), 7.0), 3.5, load_color(&c, v));
        }
        // Where an even pace would be by now.
        if let Some(g) = w.gone(now) {
            let x = bar.x + bar.w * st.cfg.ai.shown(g);
            ui.p.fill(rect(x.clamp(bar.x + 1.0, bar.right() - 3.0), bar.y - 2.0, 2.0, 11.0), 1.0, c.text.alpha(0.55));
        }
    }
    if let Some(t) = trouble(p, now) {
        ui.text(&t, q.cut_top(LINE), 12.0, 400, c.warn);
    }
    if p.spare > 0 {
        ui.text(&plural(p.spare as u64, "reset left to use", "resets left to use", ["remise à zéro disponible", "remises à zéro disponibles"]), q.cut_top(LINE), 12.0, 400, c.dim);
    }
}

fn screen(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let day = today.add(st.screen_day);
    let mut h = a.cut_top(34.0);
    a.cut_top(6.0);
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Privacy)));
    h.cut_right(2.0);
    if st.screen_day < 0 {
        ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Next day"), Act::ScreenDay(st.screen_day + 1));
    } else {
        h.cut_right(30.0);
    }
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Previous day"), Act::ScreenDay(st.screen_day - 1));
    let name = match st.screen_day {
        0 => tr("Today").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => smooth_core::i18n::long_date(day),
    };
    ui.text(tr("Screen time"), h, 15.0, 600, c.text);
    let mut t = a.cut_top(60.0);
    ui.text(&span(st.screen.total(day)), rect(t.x, t.y, t.w, 34.0), 28.0, 600, c.text);
    ui.text(&name, rect(t.x, t.y + 35.0, t.w, 18.0), 12.5, 400, c.dim);
    t = a.cut_top(118.0);
    a.cut_top(8.0);
    let first = day.week_start(st.cfg.general.week_starts_monday);
    let week: Vec<_> = (0..7).map(|i| first.add(i)).collect();
    let max = week.iter().map(|d| st.screen.total(*d)).max().unwrap_or(0).max(3600) as f32;
    for (d, r) in week.into_iter().zip(t.columns(7, 8.0)) {
        let v = st.screen.total(d) as f32 / max;
        let bar = rect(r.x + 4.0, r.y, r.w - 8.0, r.h - 24.0);
        ui.p.fill(bar, 8.0, c.card);
        let q = rect(bar.x, bar.bottom() - (bar.h * v).max(if v > 0.0 { 8.0 } else { 0.0 }), bar.w, (bar.h * v).max(8.0));
        if v > 0.0 {
            ui.p.fill(q, 8.0, if d == day { c.accent } else { c.accent.alpha(0.38) });
        }
        ui.center(
            weekday_short(d.weekday()).trim_end_matches('.'),
            rect(r.x - 4.0, r.bottom() - 19.0, r.w + 8.0, 16.0),
            11.0,
            if d == day { 600 } else { 400 },
            if d == day { c.text } else { c.faint },
        );
        if d <= today {
            ui.spot(r, &format!("{}: {}", weekday(d.weekday()), span(st.screen.total(d))), 9.0, Act::ScreenDay(d.days() - today.days())).role = Role::Radio(d == day);
        }
    }
    let top = st.screen.top(day, 6);
    if top.is_empty() {
        ui.text(tr("Nothing recorded that day"), a.cut_top(38.0), 13.0, 400, c.faint);
    }
    for (id, s) in top {
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(id.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&span(s), r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&id), r, 13.0, 400, c.text);
    }
}

/// The buttons that a window brings itself, such as mute and deafen in a call.
fn own_buttons(st: &State, w: isize) -> impl Iterator<Item = &smooth_platform::buttons::Button> {
    st.app_buttons.get(&w).into_iter().flatten().filter(|b| b.visible())
}
/// The room for them below the pictures. All windows of an app get the same, so the pictures stay in line.
fn buttons_height(st: &State, monitor: isize, id: &str) -> f32 {
    if windows(st, monitor, id).iter().any(|w| own_buttons(st, w.hwnd).next().is_some()) {
        34.0
    } else {
        0.0
    }
}

/// All windows of one app, as live pictures.
fn app_windows(ui: &mut Ui, id: &str) {
    let (st, c) = (ui.st, ui.c);
    let list = windows(st, ui.ctx.monitor, id);
    let below = buttons_height(st, ui.ctx.monitor, id);
    // A player that brings its own buttons does not need ours as well.
    let media = st.media_controls.iter().filter(|_| below == 0.0).find(|m| (m.can_toggle || m.can_prev || m.can_next) && media_source_matches(st, id, &list, &m.app));
    let audio = app_audio_session(st, id, &list);
    let mut controls = Vec::new();
    if let Some(m) = media {
        if m.can_prev {
            controls.push((g::PREV, tr("Previous"), Act::MediaFor(m.app.clone(), smooth_platform::media::Transport::Prev)));
        }
        if m.can_toggle {
            controls.push((if m.playing { g::PAUSE } else { g::PLAY }, if m.playing { tr("Pause") } else { tr("Play") }, Act::MediaFor(m.app.clone(), smooth_platform::media::Transport::Toggle)));
        }
        if m.can_next {
            controls.push((g::NEXT, tr("Next"), Act::MediaFor(m.app.clone(), smooth_platform::media::Transport::Next)));
        }
    }
    if let Some(session) = audio {
        controls.push((if session.muted { g::MUTE } else { g::VOLUME[3] }, if session.muted { tr("Unmute app") } else { tr("Mute app") }, Act::MuteApp(session.exe.clone(), !session.muted)));
    }

    let (cols, one) = windows_grid(st, ui.ctx, id);
    let mut top_y = EDGE;
    if let Some(dl) = st.download_info(id) {
        let card_w = cols as f32 * (one.0 + APART) - APART;
        let card_r = rect(EDGE, top_y, card_w, DOWNLOAD_CARD_H);
        draw_download_card(ui, card_r, &dl);
        top_y += DOWNLOAD_CARD_H + APART;
    }
    for (n, w) in list.iter().enumerate() {
        let r = rect(EDGE + (n % cols) as f32 * (one.0 + APART), top_y + (n / cols) as f32 * (one.1 + below + APART), one.0, one.1);
        let on = w.hwnd == st.active;
        // Which one of them is in front. A single one needs no frame.
        if on && list.len() > 1 {
            ui.p.fill(rect(r.x, r.y, r.w, r.h + below), 15.0, c.accent.alpha(0.18));
        }
        ui.spot(r, &w.title, 15.0, Act::Window(w.hwnd)).role = Role::Radio(on);
        // Each has the only button that closes it. All windows at once are in the menu of the app.
        // What belongs to the whole app stands beside the one at the top right.
        let more = if n + 1 == cols.min(list.len()) { std::mem::take(&mut controls) } else { vec![] };
        preview(ui, w, r, true, more);
        let own: Vec<_> = own_buttons(st, w.hwnd).collect();
        let row = rect(r.x, r.bottom(), r.w, below).center(own.len() as f32 * 32.0, 28.0);
        for (b, q) in own.iter().zip(row.columns(own.len().max(1), 0.0)) {
            let q = q.center(30.0, 28.0);
            if b.enabled() {
                let s = ui.spot(q, &b.tip, 11.0, Act::AppButton(w.hwnd, b.id));
                s.tip = Some(b.tip.clone()).filter(|t| !t.is_empty());
            }
            if let Some(i) = st.icon(&format!("button:{}:{}", w.hwnd, b.id)) {
                ui.p.image_fit(&i, q.center(16.0, 16.0), if b.enabled() { 1.0 } else { 0.4 });
            }
        }
    }
    let pairs = st.pairs_for_app(id, ui.ctx.monitor);
    for (k, p) in pairs.iter().enumerate() {
        let n = list.len() + k;
        let r = rect(EDGE + (n % cols) as f32 * (one.0 + APART), top_y + (n / cols) as f32 * (one.1 + below + APART), one.0, one.1);
        let title = st.pair_title(p);
        ui.spot(r, &title, 15.0, Act::Pair(p.a, p.b));
        let h = rect(r.x + 10.0, r.y + 3.0, r.w - 20.0, 28.0);
        ui.text(&title, h, 12.5, 600, ui.c.text);
        let shot = rect(r.x + 8.0, r.y + NAME, r.w - 16.0, r.h - NAME - 8.0);
        ui.p.fill(shot, 11.0, c.card);
        let (ra, rb) = match p.split {
            smooth_core::pairs::Split::SideBySide => {
                let half = (shot.w - 3.0) / 2.0;
                (rect(shot.x, shot.y, half, shot.h), rect(shot.x + half + 3.0, shot.y, half, shot.h))
            }
            smooth_core::pairs::Split::Stacked => {
                let half = (shot.h - 3.0) / 2.0;
                (rect(shot.x, shot.y, shot.w, half), rect(shot.x, shot.y + half + 3.0, shot.w, half))
            }
        };
        ui.out.thumbs.push((p.a, ra));
        ui.out.thumbs.push((p.b, rb));
    }
}

/// Whether two names mean one program: the same id, or the same file without its folder and `.exe`.
fn same_media_app(source: &str, candidate: &str) -> bool {
    if source.is_empty() || candidate.is_empty() {
        return false;
    }
    if source.eq_ignore_ascii_case(candidate) {
        return true;
    }
    let stem = |s: &str| {
        let base = s.rsplit(['\\', '/']).next().unwrap_or(s).to_ascii_lowercase();
        base.strip_suffix(".exe").unwrap_or(&base).to_string()
    };
    stem(source) == stem(candidate)
}

pub fn media_source_matches(st: &State, id: &str, windows: &[&Win], source: &str) -> bool {
    same_media_app(source, id)
        || st.app(id).is_some_and(|app| same_media_app(source, &app.id) || same_media_app(source, &app.target))
        || windows.iter().any(|w| same_media_app(source, &w.aumid) || same_media_app(source, &w.exe))
}

fn app_audio_session<'a>(st: &'a State, id: &str, windows: &[&Win]) -> Option<&'a smooth_platform::audio::Session> {
    st.sound.sessions.iter().find(|s| same_media_app(&s.exe, id) || st.app(id).is_some_and(|app| same_media_app(&s.exe, &app.target)) || windows.iter().any(|w| same_media_app(&s.exe, &w.exe)))
}

/// Sleek live download / background progress summary card shown at the top of an app's hover preview.
fn draw_download_card(ui: &mut Ui, r: Rect, dl: &smooth_core::downloads::DownloadInfo) {
    use smooth_core::downloads::{format_eta, DownloadStatus};
    let c = ui.c;
    ui.p.fill(r, 14.0, c.card);
    let col = match dl.status {
        DownloadStatus::Active | DownloadStatus::Indeterminate => c.accent,
        DownloadStatus::Paused => c.warn,
        DownloadStatus::Error => c.bad,
    };
    ui.p.stroke(r, 14.0, 1.0, col.alpha(0.38));
    let mut inner = r.inset(12.0, 9.0);

    // Row 1: status icon + filename/operation + percentage on the right.
    let mut head = inner.cut_top(20.0);
    let icon_glyph = match dl.status {
        DownloadStatus::Paused => g::PAUSE,
        DownloadStatus::Error => g::CLOSE,
        _ => g::DOWNLOAD,
    };
    ui.p.icon(icon_glyph, head.cut_left(18.0), 13.5, col);
    head.cut_left(6.0);
    let right_lbl = match dl.fraction {
        Some(f) => percent(f),
        None => tr("In progress").into(),
    };
    let rw = ui.p.measure(&right_lbl, 12.5, 600) + 6.0;
    ui.right(&right_lbl, head.cut_right(rw), 12.5, 600, col);
    let title = if !dl.name.is_empty() {
        dl.name.as_str()
    } else {
        match dl.status {
            DownloadStatus::Paused => tr("Download paused"),
            DownloadStatus::Error => tr("Download interrupted"),
            _ => tr("Downloading…"),
        }
    };
    ui.text(title, head, 12.5, 600, c.text);

    // Row 2: rounded progress bar.
    inner.cut_top(8.0);
    let bar = inner.cut_top(6.0);
    ui.p.fill(bar, 3.0, c.track);
    match dl.fraction {
        Some(f) => {
            let fw = (bar.w * f.clamp(0.0, 1.0)).max(6.0);
            ui.p.fill(rect(bar.x, bar.y, fw, bar.h), 3.0, col);
        }
        None => {
            let fw = (bar.w * 0.38).max(24.0);
            ui.p.fill(rect(bar.x + (bar.w - fw) * 0.5, bar.y, fw, bar.h), 3.0, col.alpha(0.85));
        }
    }

    // Row 3: live telemetry (bytes / total · speed · ETA).
    inner.cut_top(7.0);
    let mut parts: Vec<String> = Vec::new();
    match (dl.bytes_done, dl.bytes_total) {
        (Some(d), Some(t)) => parts.push(format!("{} / {}", bytes(d), bytes(t))),
        (Some(d), None) => parts.push(bytes(d)),
        _ => {}
    }
    if let Some(spd) = dl.speed_bps {
        parts.push(speed(spd));
    }
    if let Some(eta) = dl.eta_secs {
        parts.push(format_eta(eta, smooth_core::i18n::french()));
    }
    if parts.is_empty() {
        parts.push(match dl.status {
            DownloadStatus::Paused => tr("Paused").into(),
            DownloadStatus::Error => tr("Error").into(),
            DownloadStatus::Indeterminate => tr("Working…").into(),
            DownloadStatus::Active => tr("Downloading…").into(),
        });
    }
    ui.text(&parts.join(" · "), inner, 11.5, 400, c.dim);
}

/// The name of a window and what it looks like now. `closes`: with a button for that.
fn preview(ui: &mut Ui, w: &Win, r: Rect, closes: bool, more: Vec<(char, &'static str, Act)>) {
    let mut h = rect(r.x + 10.0, r.y + 3.0, r.w - 14.0, 28.0);
    let x = h.cut_right(26.0);
    if closes {
        ui.icon_button(x.center(24.0, 24.0), g::CLOSE, &format!("{} {}", tr("Close"), w.title), Act::CloseWindow(w.hwnd));
    }
    for (glyph, label, act) in more.into_iter().rev() {
        ui.icon_button(h.cut_right(27.0).center(24.0, 24.0), glyph, label, act);
    }
    h.cut_right(4.0);
    let app = ui.st.owner.get(&w.hwnd).map(|id| ui.st.app_name(id)).unwrap_or_default();
    ui.text(if w.title.is_empty() { &app } else { &w.title }, h, 12.5, 600, ui.c.text);
    let shot = rect(r.x + 8.0, r.y + NAME, r.w - 16.0, r.h - NAME - 8.0);
    ui.p.fill(shot, 9.0, ui.c.card);
    if !w.minimized {
        ui.out.thumbs.push((w.hwnd, shot));
    } else if let Some(id) = ui.st.owner.get(&w.hwnd) {
        ui.picture(&IconRef::App(id.clone()), shot.center(40.0, 40.0));
    }
}

pub fn body(ui: &mut Ui, w: &What) {
    let st = ui.st;
    let mut a = ui.p.area();
    if *w == What::Widget(Island::Ai) {
        let all: Vec<_> = plans(st).cloned().collect();
        for p in &all {
            let r = a.cut_top(plan_height(p, utc(st)));
            plan(ui, rect(r.x, r.y, r.w, r.h - 10.0), p);
        }
        return;
    }
    if *w == What::Widget(Island::Spaces) {
        for s in &st.spaces {
            space(ui, a.cut_top(SPACE).inset(0.0, 4.0), s);
        }
        return;
    }
    if *w == What::Widget(Island::Shelf) {
        return super::shelf::body(ui);
    }
    if *w == What::Widget(Island::PhoneMirror) {
        return super::phone_mirror::body(ui);
    }
    if *w != What::Widget(Island::Wallpaper) {
        return;
    }
    for row in st.wallpapers.chunks(3) {
        for (p, r) in row.iter().zip(a.cut_top(88.0).columns(3, 8.0)) {
            let r = rect(r.x, r.y, r.w, r.h - 8.0);
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.p.fill(r, 12.0, ui.c.card),
            }
            let (name, on) = (smooth_platform::util::file_stem(p), *p == st.wallpaper_now);
            if on {
                ui.p.stroke(r.inset(1.0, 1.0), 11.0, 2.0, ui.c.accent);
                let mark = rect(r.right() - 24.0, r.bottom() - 24.0, 18.0, 18.0);
                ui.p.circle(mark.cx(), mark.cy(), 9.0, ui.c.accent);
                ui.p.icon(g::CHECK, mark, 10.0, ui.c.on_accent);
            }
            let s = ui.spot(r, &name, 12.0, Act::Wallpaper(p.clone()));
            s.role = Role::Radio(on);
            s.tip = Some(name);
        }
    }
}

#[cfg(test)]
mod app_media_tests {
    use super::*;

    /// One X for a window, wherever it is, and none that stands above it.
    #[test]
    fn a_window_has_one_button_that_closes_it() {
        let gfx = crate::views::switcher::tests::test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        for (n, sound) in [(1, false), (1, true), (3, true), (6, false)] {
            let mut st = State::new(Default::default(), look);
            for hwnd in 1..=n {
                st.wins.push(Win { hwnd, title: format!("Window {hwnd}"), aumid: String::new(), exe: "Notes.exe".into(), pid: 1, minimized: false, monitor: 1 });
                st.owner.insert(hwnd, "Notes".into());
            }
            if sound {
                st.sound.sessions.push(smooth_platform::audio::Session { exe: "Notes.exe".into(), volume: 0.6, muted: false, playing: true });
            }
            let (ctx, what) = (Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 }, What::Windows("Notes".into()));
            let s = size(&st, ctx, &what);
            let mut out = None;
            gfx.offscreen(s.0.ceil() as u32, s.1.ceil() as u32, 1.0, |p| out = Some(crate::render::view(p, &st, ctx, &what, rect(0.0, 0.0, s.0, s.1)))).unwrap();
            let spots = out.unwrap().spots;
            let count = |f: &dyn Fn(&Act) -> bool| spots.iter().filter(|s| f(&s.act)).count();
            assert_eq!(count(&|a| matches!(a, Act::CloseWindow(_))), n as usize);
            assert_eq!(count(&|a| matches!(a, Act::CloseApp(_))), 0);
            assert_eq!(count(&|a| matches!(a, Act::MuteApp(..))), sound as usize);
        }
    }
    /// However many windows there are, on every screen.
    #[test]
    fn every_window_has_its_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        for (w, h, most) in [(1920.0, 1080.0, 12), (2560.0, 1440.0, 16), (1080.0, 1920.0, 15), (1280.0, 720.0, 12), (656.0, 369.0, 4)] {
            let mut st = State::new(Default::default(), look);
            let mut last = f32::MAX;
            for hwnd in 1..=most {
                st.wins.push(Win { hwnd, title: String::new(), aumid: String::new(), exe: "Notes.exe".into(), pid: 1, minimized: false, monitor: 1 });
                st.owner.insert(hwnd, "Notes".into());
                let ctx = Ctx { apps: 0, monitor: 1, w, h };
                let ((cols, one), all) = (windows_grid(&st, ctx, "Notes"), size(&st, ctx, &What::Windows("Notes".into())));
                let rows = (hwnd as usize).div_ceil(cols) as f32;
                assert!(all.0 <= w && rows * (one.1 + APART) - APART + 2.0 * EDGE <= h - 90.0 + 0.5, "{hwnd} on {w}×{h}: {cols} of {one:?}");
                assert!(one.0 <= last, "one more never makes them bigger");
                last = one.0;
            }
        }
    }
    #[test]
    fn matches_media_ids_and_executable_paths() {
        assert!(same_media_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0"));
        assert!(same_media_app("Spotify.exe", r"C:\Program Files\Spotify\Spotify.exe"));
        assert!(same_media_app("Spotify", r"C:\Program Files\Spotify\Spotify.exe"));
        assert!(!same_media_app("SpotifyWebHelper.exe", "Spotify.exe"));
        assert!(!same_media_app("", ""));
    }

    #[test]
    fn workspaces_disables_saving_and_warns_when_stage_manager_is_on() {
        let gfx = crate::views::switcher::tests::test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut cfg = smooth_core::config::Config::default();
        cfg.bar.stage.enabled = true;
        let mut st = State::new(cfg, look);
        st.spaces.push(Space { id: 1, name: "Coding".into(), windows: vec![] });
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        let what = What::Widget(Island::Spaces);
        let s = size(&st, ctx, &what);
        let mut out = None;
        gfx.offscreen(s.0.ceil() as u32, s.1.ceil() as u32, 1.0, |p| out = Some(crate::render::view(p, &st, ctx, &what, rect(0.0, 0.0, s.0, s.1)))).unwrap();
        let spots = out.unwrap().spots;
        assert!(!spots.iter().any(|sp| matches!(sp.act, Act::Submit(Field::SpaceName))), "Save button must be disabled while Stage Manager is on");
        assert!(!spots.iter().any(|sp| matches!(sp.act, Act::SpaceUpdate(_))), "Workspace overwrite must be disabled while Stage Manager is on");
    }

    #[test]
    fn network_and_download_preview_cards_size_and_render_cleanly() {
        let gfx = crate::views::switcher::tests::test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };

        // Network flyout grows cleanly when a >1 MB/s top app is present.
        let s_idle = size(&st, ctx, &What::Widget(Island::Network));
        st.net_top = Some(smooth_platform::stats::NetApp { exe: r"C:\Program Files\Brave\brave.exe".into(), pids: vec![(4242, 1)], rate_bps: 1.5 * 1024.0 * 1024.0 });
        let s_busy = size(&st, ctx, &What::Widget(Island::Network));
        assert!(s_busy.1 > s_idle.1 + 60.0);
        gfx.offscreen(s_busy.0.ceil() as u32, s_busy.1.ceil() as u32, 1.0, |p| {
            let _ = crate::render::view(p, &st, ctx, &What::Widget(Island::Network), rect(0.0, 0.0, s_busy.0, s_busy.1));
        })
        .unwrap();

        // App hover preview grows cleanly to show the live download card.
        st.wins.push(Win { hwnd: 77, title: "Archive.rar - Brave".into(), aumid: String::new(), exe: r"C:\Program Files\Brave\brave.exe".into(), pid: 42, minimized: true, monitor: 1 });
        st.owner.insert(77, "brave".into());
        st.tasks.push(smooth_core::tasks::Task { id: "brave".into(), windows: vec![77], pinned: false });
        let s_no_dl = size(&st, ctx, &What::Windows("brave".into()));
        st.marks.insert(77, (smooth_platform::buttons::Mark { progress: smooth_platform::buttons::Progress::Normal(0.42), badge: None, text: String::new() }, None));
        let s_dl = size(&st, ctx, &What::Windows("brave".into()));
        assert!(s_dl.1 > s_no_dl.1 + 60.0);
        gfx.offscreen(s_dl.0.ceil() as u32, s_dl.1.ceil() as u32, 1.0, |p| {
            let _ = crate::render::view(p, &st, ctx, &What::Windows("brave".into()), rect(0.0, 0.0, s_dl.0, s_dl.1));
        })
        .unwrap();
    }

    #[test]
    fn cpu_and_memory_pills_offer_one_click_end_task_for_apps_only() {
        let gfx = crate::views::switcher::tests::test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        st.top = vec![
            smooth_platform::stats::Process { exe: r"C:\Program Files\Brave\brave.exe".into(), pids: vec![(4242, 1), (4243, 2)], cpu: 0.35, memory: 900 << 20 },
            smooth_platform::stats::Process { exe: r"C:\Windows\explorer.exe".into(), pids: vec![(1200, 1)], cpu: 0.08, memory: 200 << 20 },
            smooth_platform::stats::Process { exe: r"C:\Users\me\Smoove\smoove.exe".into(), pids: vec![(std::process::id(), 1)], cpu: 0.01, memory: 40 << 20 },
        ];
        st.net_top = Some(smooth_platform::stats::NetApp { exe: r"C:\Program Files\Brave\brave.exe".into(), pids: vec![(4242, 1)], rate_bps: 12_500_000.0 });
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        for island in [Island::Cpu, Island::Memory, Island::Network] {
            let what = What::Widget(island);
            let s = size(&st, ctx, &what);
            let mut out = None;
            gfx.offscreen(s.0.ceil() as u32, s.1.ceil() as u32, 1.0, |p| {
                out = Some(crate::render::view(p, &st, ctx, &what, rect(0.0, 0.0, s.0, s.1)));
            })
            .unwrap();
            let spots = out.unwrap().spots;
            let kills: Vec<&String> = spots
                .iter()
                .filter_map(|sp| match &sp.act {
                    Act::EndExe(exe, _) => Some(exe),
                    _ => None,
                })
                .collect();
            assert_eq!(kills.len(), 1, "only user app should get one-click End task in {island:?}");
            assert!(kills[0].ends_with("brave.exe"));
        }
    }

    #[test]
    fn v16_smoovedrop_camera_phone_network_and_all_bar_edges_render_cleanly() {
        use smooth_core::config::{Edge, Theme};
        use smooth_core::lanshare::{IncomingOffer, LanTransfer, Peer, StoreLink, TransferDirection, TransferFile, TransferStatus};

        let gfx = crate::views::switcher::tests::test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };

        // Populate rich v1.6 live state (SmooveDrop peer + offer + active transfer, Camera frame, Phone device, Protected game + normal app, VPN, Controller).
        st.cfg.lan_share.enabled = true;
        st.lan_peers.push(Peer {
            alias: "iPhone 16 Pro".into(),
            device_model: "iPhone".into(),
            device_type: "mobile".into(),
            fingerprint: "fp-iphone".into(),
            ip: "192.168.1.22".into(),
            port: 53317,
            https: true,
        });
        st.lan_offer = Some(IncomingOffer {
            session_id: "s1".into(),
            sender_alias: "iPhone 16 Pro".into(),
            sender_model: "iPhone".into(),
            files: vec![TransferFile { id: "f1".into(), name: "IMG_1024.JPG".into(), size: 4_200_000, mime: "image/jpeg".into(), preview: None }],
            total_bytes: 4_200_000,
        });
        st.lan_transfer = Some(LanTransfer {
            session_id: "s1".into(),
            direction: TransferDirection::Receive,
            peer_alias: "iPhone 16 Pro".into(),
            peer_model: "iPhone".into(),
            files: vec![],
            current_file: "IMG_1024.JPG".into(),
            bytes_done: 2_100_000,
            bytes_total: 4_200_000,
            speed_bps: 18_500_000.0,
            status: TransferStatus::Active,
            saved_dir: "C:\\Downloads".into(),
        });
        st.camera_frame = Some(smooth_compose::painter::Bitmap::new(64, 36, vec![200u8; 64 * 36 * 4]));
        st.adb_devices.push(smooth_platform::scrcpy::AdbDevice {
            serial: "R58M1234".into(),
            hw_serial: "R58M1234".into(),
            model: "Galaxy S24".into(),
            wireless: false,
            has_wifi: false,
            locked: false,
        });
        st.phone_wireless_open = true;
        st.vpn = Some(smooth_platform::system_tools::VpnStatus { name: "Tailscale".into(), provider: "Tailscale".into() });
        st.fans.push(smooth_platform::system_tools::FanSensor { name: "CPU Fan".into(), rpm: Some(1240), temp_c: None });
        st.net_apps = vec![
            smooth_platform::stats::NetApp { exe: r"C:\Program Files\Brave\brave.exe".into(), pids: vec![(100, 1)], rate_bps: 5_000_000.0 },
            smooth_platform::stats::NetApp { exe: r"C:\Program Files\Riot Vanguard\vgc.exe".into(), pids: vec![(200, 2)], rate_bps: 100_000.0 },
        ];
        st.controllers.push(smooth_platform::controllers::ControllerInfo {
            id: "bt-ps5".into(),
            name: "DualSense Wireless Controller".into(),
            kind: smooth_platform::controllers::ControllerKind::Ps5DualSense,
            connection: smooth_platform::controllers::ConnectionKind::Bluetooth,
            battery: Some(82),
        });

        // 1. Render SmooveDrop (normal + QR), Camera, PhoneMirror, KeepAwake, Network, Cpu, Quick Bluetooth, Welcome(2), and all 4 Home tabs.
        for what in [
            What::Widget(Island::SmooveDrop),
            What::Widget(Island::Camera),
            What::Widget(Island::PhoneMirror),
            What::Widget(Island::KeepAwake),
            What::Widget(Island::Network),
            What::Widget(Island::Cpu),
            What::Quick(Quick::Bluetooth),
            What::Welcome(2),
        ] {
            let s = crate::views::size(&st, &gfx.shared, ctx, &what);
            gfx.offscreen(s.0.ceil().max(1.0) as u32, s.1.ceil().max(1.0) as u32, 1.0, |p| {
                let _ = crate::render::view(p, &st, ctx, &what, rect(0.0, 0.0, s.0, s.1));
            })
            .unwrap();
        }
        st.lan_qr = Some(StoreLink::Ios);
        let s_qr = crate::views::size(&st, &gfx.shared, ctx, &What::Widget(Island::SmooveDrop));
        gfx.offscreen(s_qr.0.ceil() as u32, s_qr.1.ceil() as u32, 1.0, |p| {
            let _ = crate::render::view(p, &st, ctx, &What::Widget(Island::SmooveDrop), rect(0.0, 0.0, s_qr.0, s_qr.1));
        })
        .unwrap();
        st.lan_qr = None;

        for tab in [HomeTab::Home, HomeTab::Camera, HomeTab::SmooveDrop, HomeTab::Phone] {
            st.home_tab = tab;
            let s = crate::views::size(&st, &gfx.shared, ctx, &What::Home);
            gfx.offscreen(s.0.ceil() as u32, s.1.ceil() as u32, 1.0, |p| {
                let _ = crate::render::view(p, &st, ctx, &What::Home, rect(0.0, 0.0, s.0, s.1));
            })
            .unwrap();
        }

        // 2. Render all 4 new bar pills + Pill + Status across all 4 screen edges and Dark/Light + Reduce Motion.
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            for theme in [Theme::Dark, Theme::Light] {
                st.cfg.bar.edge = edge;
                st.cfg.look.theme = theme;
                st.cfg.look.reduce_motion = theme == Theme::Light;
                for island in [Island::Pill, Island::Status, Island::SmooveDrop, Island::Camera, Island::PhoneMirror, Island::KeepAwake] {
                    let what = What::Island(island);
                    let s = crate::views::size(&st, &gfx.shared, ctx, &what);
                    assert!(s.0 > 10.0 && s.1 > 10.0, "{island:?} on {edge:?} must have non-zero size");
                    gfx.offscreen(s.0.ceil() as u32, s.1.ceil() as u32, 1.0, |p| {
                        let _ = crate::render::view(p, &st, ctx, &what, rect(0.0, 0.0, s.0, s.1));
                    })
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn stats_pills_sort_high_to_low_and_freeze_order_while_hovered() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        st.top = vec![
            smooth_platform::stats::Process { exe: "low.exe".into(), pids: vec![(10, 1)], cpu: 0.05, memory: 100 << 20 },
            smooth_platform::stats::Process { exe: "high.exe".into(), pids: vec![(20, 2)], cpu: 0.50, memory: 900 << 20 },
        ];
        // Sorted strictly high-to-low when not hovered.
        let unhovered = ordered_top_processes(&st, false);
        assert_eq!(unhovered[0].exe, "high.exe");
        assert_eq!(unhovered[1].exe, "low.exe");

        // Snapshot frozen order on hover, then flip live CPU values: row order stays locked while numbers update!
        st.stats_pill_hovered = true;
        st.frozen_proc_order = unhovered.iter().map(|p| p.exe.to_ascii_lowercase()).collect();
        st.top[0].cpu = 0.85;
        st.top[1].cpu = 0.02;
        let hovered = ordered_top_processes(&st, false);
        assert_eq!(hovered[0].exe, "high.exe");
        assert!((hovered[0].cpu - 0.02).abs() < 1e-6);
        assert_eq!(hovered[1].exe, "low.exe");
        assert!((hovered[1].cpu - 0.85).abs() < 1e-6);

        // Same for Network apps (high-to-low + hover-frozen).
        st.net_apps = vec![
            smooth_platform::stats::NetApp { exe: "a.exe".into(), pids: vec![(1, 1)], rate_bps: 200_000.0 },
            smooth_platform::stats::NetApp { exe: "b.exe".into(), pids: vec![(2, 2)], rate_bps: 9_000_000.0 },
        ];
        st.stats_pill_hovered = false;
        let net_unhovered = ordered_network_apps(&st);
        assert_eq!(net_unhovered[0].exe, "b.exe");
        st.stats_pill_hovered = true;
        st.frozen_net_order = net_unhovered.iter().map(|a| a.exe.to_ascii_lowercase()).collect();
        st.net_apps[0].rate_bps = 50_000_000.0;
        let net_hovered = ordered_network_apps(&st);
        assert_eq!(net_hovered[0].exe, "b.exe");
        assert_eq!(net_hovered[1].exe, "a.exe");
    }
}
