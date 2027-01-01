//! Quick settings: what the status island grows into, and how its tiles are arranged.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Control, ControlSize};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::media;
use smooth_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 388.0;
const PAD: f32 = 14.0;
const GRID_PAD: f32 = 6.0;
const GAP: f32 = 8.0;
const FOOT_H: f32 = 42.0;
const EDIT_HINT_H: f32 = 22.0;
const TRAY_COLS: usize = 8;
/// Around a tile that is being arranged, for the button that sticks out.
pub const CARD_ROOM: f32 = 6.0;

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| !i.hidden && !i.of_windows() && i.image.is_some()).map(|(i, _)| i).collect()
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

/// Out of four columns.
fn span_of(st: &State, ctrl: Control) -> usize {
    if matches!(ctrl, Control::Brightness | Control::Volume | Control::Mixer | Control::Media | Control::Tray) {
        return 4;
    }
    match st.cfg.quick.sizes.get(&ctrl).copied().unwrap_or(ControlSize::Normal) {
        ControlSize::Wide => 2,
        ControlSize::Compact => 1,
        ControlSize::Normal => {
            if ctrl.default_wide() {
                2
            } else {
                1
            }
        }
    }
}

fn control_visible(st: &State, ctx: Ctx, ctrl: Control) -> bool {
    if st.quick_edit {
        // While editing, also those with nothing to show, so that they can be moved and removed.
        return true;
    }
    match ctrl {
        Control::Brightness => brightness(st, ctx).is_some(),
        Control::Tray => !tray(st).is_empty(),
        _ => true,
    }
}

fn mixer_height(st: &State) -> f32 {
    if st.quick_edit {
        return 88.0;
    }
    let rows = st.sound.sessions.len();
    if rows == 0 {
        68.0
    } else {
        36.0 + rows as f32 * 44.0 + 6.0
    }
}

struct GridRow {
    items: Vec<(Control, usize)>,
    height: f32,
}

fn layout_rows_for(st: &State, ctx: Ctx, controls: &[Control]) -> Vec<GridRow> {
    let mut rows: Vec<GridRow> = vec![];
    let mut cur: Vec<(Control, usize)> = vec![];
    let mut used = 0usize;
    let flush = |rows: &mut Vec<GridRow>, cur: &mut Vec<(Control, usize)>, used: &mut usize| {
        if cur.is_empty() {
            return;
        }
        let height = if cur.len() == 1 && cur[0].1 == 4 {
            match cur[0].0 {
                Control::Brightness | Control::Volume => 40.0,
                Control::Mixer => mixer_height(st),
                Control::Media => 68.0,
                Control::Tray => {
                    let n = tray(st).len().div_ceil(TRAY_COLS).max(usize::from(st.quick_edit)) as f32;
                    28.0 + n * 42.0
                }
                _ => 62.0,
            }
        } else if cur.iter().all(|(_, s)| *s == 2) {
            62.0
        } else {
            66.0
        };
        rows.push(GridRow { items: std::mem::take(cur), height });
        *used = 0;
    };
    for &ctrl in controls {
        if !control_visible(st, ctx, ctrl) {
            continue;
        }
        let s = span_of(st, ctrl);
        if used + s > 4 {
            flush(&mut rows, &mut cur, &mut used);
        }
        cur.push((ctrl, s));
        used += s;
        if used == 4 {
            flush(&mut rows, &mut cur, &mut used);
        }
    }
    flush(&mut rows, &mut cur, &mut used);
    rows
}

fn grid_width() -> f32 {
    W - 2.0 * (PAD - GRID_PAD) - 2.0 * GRID_PAD
}

fn layout_rects(st: &State, ctx: Ctx, controls: &[Control], width: f32, y0: f32) -> (Vec<(Control, usize, Rect)>, f32) {
    let rows = layout_rows_for(st, ctx, controls);
    let unit = (width - 3.0 * GAP) / 4.0;
    let mut out = Vec::with_capacity(controls.len());
    let mut y = y0;
    for (ri, row) in rows.iter().enumerate() {
        let mut x = GRID_PAD;
        for &(ctrl, span) in &row.items {
            let w = unit * span as f32 + GAP * (span.saturating_sub(1)) as f32;
            out.push((ctrl, span, rect(x, y, w, row.height)));
            x += w + GAP;
        }
        y += row.height;
        if ri + 1 < rows.len() {
            y += GAP;
        }
    }
    (out, y - y0)
}

/// Where a dragged tile would go. The real layout is tried for every place, or tiles of different widths would jump to and fro.
pub fn drop_index(st: &State, ctx: Ctx, ctrl: Control, center: (f32, f32)) -> Option<usize> {
    let cur_idx = st.cfg.quick.controls.iter().position(|c| *c == ctrl)?;
    let without: Vec<Control> = st.cfg.quick.controls.iter().copied().filter(|c| *c != ctrl).collect();
    let w = grid_width();
    let y0 = GRID_PAD + if st.quick_edit { EDIT_HINT_H + 6.0 } else { 0.0 };

    let mut best: Option<(usize, f32)> = None;
    for cand in 0..=without.len() {
        let mut sim = without.clone();
        sim.insert(cand, ctrl);
        let (rects, _) = layout_rects(st, ctx, &sim, w, y0);
        if let Some((_, _, r)) = rects.into_iter().find(|(c, _, _)| *c == ctrl) {
            let mut dist = (r.cx() - center.0).hypot((r.cy() - center.1) * 1.15);
            if cand == cur_idx {
                dist -= 16.0;
            }
            if best.is_none_or(|(_, b)| dist < b) {
                best = Some((cand, dist));
            }
        }
    }
    best.map(|(i, _)| i)
}

fn control_label(ctrl: Control) -> &'static str {
    match ctrl {
        Control::Network => tr("Network"),
        Control::Bluetooth => "Bluetooth",
        Control::Sound => tr("Sound"),
        Control::Power => tr("Power"),
        Control::Brightness => tr("Brightness"),
        Control::Volume => tr("Volume"),
        Control::Mixer => tr("Volume mixer"),
        Control::Media => tr("Now playing"),
        Control::Quiet => tr("Quiet"),
        Control::Focus => tr("Focus"),
        Control::Theme => tr("Theme"),
        Control::Screenshot => tr("Screenshot"),
        Control::ColorPicker => tr("Colour picker"),
        Control::NightLight => tr("Night light"),
        Control::Cast => tr("Cast"),
        Control::Accessibility => tr("Accessibility"),
        Control::Clipboard => tr("Clipboard"),
        Control::StageManager => tr("StageFlow"),
        Control::ShowDesktop => tr("Show desktop"),
        Control::Settings => tr("Settings"),
        Control::Tray => tr("In the background"),
        Control::SmooveDrop => "SmooveDrop",
        Control::Camera => tr("Camera Mirror"),
        Control::PhoneMirror => tr("Phone Mirroring"),
        Control::KeepAwake => tr("Keep awake"),
        Control::Pomodoro => tr("Pomodoro"),
    }
}

fn control_desc(ctrl: Control) -> &'static str {
    match ctrl {
        Control::Network => tr("Wi-Fi and network status"),
        Control::Bluetooth => tr("Toggle and paired devices"),
        Control::Sound => tr("Output device and quick mute"),
        Control::Power => tr("Battery and power plan"),
        Control::Brightness => tr("Screen brightness slider"),
        Control::Volume => tr("Master volume slider"),
        Control::Mixer => tr("Per-app volume sliders right in Control Center"),
        Control::Media => tr("Compact music playback controls"),
        Control::Quiet => tr("Do not disturb toggle"),
        Control::Focus => tr("Start or stop a focus session"),
        Control::Theme => tr("Switch dark and light mode"),
        Control::Screenshot => tr("Capture the screen"),
        Control::ColorPicker => tr("Sample any colour on screen"),
        Control::NightLight => tr("Warmer colours at night"),
        Control::Cast => tr("Connect to wireless displays"),
        Control::Accessibility => tr("Windows accessibility options"),
        Control::Clipboard => tr("Open clipboard history"),
        Control::StageManager => tr("Focus on one app or group at a time"),
        Control::ShowDesktop => tr("Hide or restore open windows"),
        Control::Settings => tr("Open Smoove settings"),
        Control::Tray => tr("Apps running in the background"),
        Control::SmooveDrop => tr("Share files & text on your Wi-Fi"),
        Control::Camera => tr("Live webcam mirror inside Smoove"),
        Control::PhoneMirror => tr("Mirror your Android phone screen"),
        Control::KeepAwake => tr("Keep screen and PC awake"),
        Control::Pomodoro => tr("Start a 25-minute focus cycle"),
    }
}

fn control_glyph(ctrl: Control) -> char {
    match ctrl {
        Control::Network => g::WIFI[4],
        Control::Bluetooth => g::BLUETOOTH,
        Control::Sound => g::SPEAKER,
        Control::Power => g::SPEED,
        Control::Brightness => g::SUN,
        Control::Volume => g::VOLUME[3],
        Control::Mixer => g::HEADPHONES,
        Control::Media => g::PLAY,
        Control::Quiet => g::BELL,
        Control::Focus => g::FOCUS,
        Control::Theme => g::BRUSH,
        Control::Screenshot => g::PICTURE,
        Control::ColorPicker => g::PICKER,
        Control::NightLight => g::NIGHT,
        Control::Cast => g::CAST,
        Control::Accessibility => g::ACCESS,
        Control::Clipboard => g::STASH,
        Control::StageManager => g::SPACES,
        Control::ShowDesktop => g::WINDOW,
        Control::Settings => g::SETTINGS,
        Control::Tray => g::APPS,
        Control::SmooveDrop => g::DROP,
        Control::Camera => g::CAMERA,
        Control::PhoneMirror => g::PHONE,
        Control::KeepAwake => g::PLUG[1],
        Control::Pomodoro => g::TIMER,
    }
}

fn main_body_height(st: &State, ctx: Ctx) -> f32 {
    let hint = if st.quick_edit { EDIT_HINT_H + 6.0 } else { 0.0 };
    let (_, grid_h) = layout_rects(st, ctx, &st.cfg.quick.controls, grid_width(), GRID_PAD + hint);
    GRID_PAD * 2.0 + hint + grid_h
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let body_h = main_body_height(st, ctx);
            (PAD - GRID_PAD) + body_h + 6.0 + FOOT_H + PAD
        }
        Quick::Add => {
            let avail = Control::ALL.iter().filter(|c| !st.cfg.quick.controls.contains(c)).count();
            (PAD * 2.0 + 48.0 + (avail.max(1) as f32 * 58.0).max(120.0)).min(540.0)
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 48.0 + st.sound.sessions.len().max(1) as f32 * 56.0).min(620.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main_chrome(ui),
        Quick::Add => add_controls(ui, a),
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 48.0 + st.sound.sessions.len().max(1) as f32 * 56.0));
        }
        Quick::Power => power(ui, a),
    }
}

fn main_chrome(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let edit = st.quick_edit;
    let mut full = ui.p.area();
    let mut foot = full.cut_bottom(FOOT_H + PAD).inset(PAD, 0.0);
    foot.cut_bottom(PAD);
    ui.p.fill(rect(foot.x, foot.y, foot.w, 1.0), 0.0, c.line);
    foot.cut_top(6.0);

    if edit {
        let done_w = ui.p.measure(tr("Done"), 13.0, 600) + 28.0;
        ui.button(foot.cut_right(done_w).center(done_w, 32.0), None, tr("Done"), Kind::Primary, Act::QuickEdit(false));
        foot.cut_right(6.0);
        let reset_w = ui.button_width(false, tr("Reset"));
        ui.button(foot.cut_right(reset_w).center(reset_w, 32.0), None, tr("Reset"), Kind::Quiet, Act::QuickReset);
        foot.cut_right(6.0);
        ui.button(foot.center(foot.w, 32.0), Some(g::ADD), tr("Add a Control"), Kind::Normal, Act::Open(What::Quick(Quick::Add)));
    } else {
        ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
        ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Bar)));
        ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
        let edit_btn = foot.cut_left(34.0).center(32.0, 32.0);
        ui.icon_button(edit_btn, g::EDIT, tr("Edit Controls"), Act::QuickEdit(true)).tip = Some(tr("Edit Controls").into());
        foot.cut_left(6.0);
        if let Some(b) = &st.battery {
            ui.p.icon(battery_glyph(b), foot.cut_left(22.0), 17.0, c.text);
            foot.cut_left(5.0);
            let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
            ui.text(&format!("{}%{left}", b.percent), foot, 12.0, 400, c.dim);
        } else if let Some(m) = st.in_use.microphone.first() {
            ui.p.icon(g::MIC, foot.cut_left(18.0), 14.0, c.warn);
            foot.cut_left(5.0);
            ui.text(&format!("{} {}", st.app_name(m), tr("is listening")), foot, 12.0, 400, c.dim);
        }
    }

    // Room for the badges, which stick out.
    full.cut_top(PAD - GRID_PAD);
    full.cut_bottom(6.0);
    let body_area = full.inset(PAD - GRID_PAD, 0.0);
    ui.out.body = Some((body_area, main_body_height(st, ui.ctx)));
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A wide tile (2 columns): left icon + label switches, right arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>, interactive: bool) {
    let c = ui.c;
    ui.p.fill(r, 17.0, if on { c.accent.alpha(0.24) } else { c.card });
    if interactive {
        let s = ui.spot(r, &format!("{title}: {sub}"), 17.0, act);
        s.role = Role::Toggle(on);
    }
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more.filter(|_| interactive) {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: {}", tr("more")), 17.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act, interactive: bool) {
    let c = ui.c;
    let lit = on == Some(true);
    ui.p.fill(r, 15.0, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 10.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 23.0, r.w - 6.0, 16.0), 10.5, 400, if lit { c.on_accent } else { c.dim });
    if interactive {
        let s = ui.spot(r, label, 15.0, act);
        if let Some(v) = on {
            s.role = Role::Toggle(v);
        }
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn draw_slider_pill(ui: &mut Ui, r: Rect, v: f32, glyph: char, label: &str, slide: Option<Slide>) {
    let v = v.clamp(0.0, 1.0);
    let c = ui.c;
    let at = slide.as_ref().map_or(v, |s| ui.held(s, v));
    if let Some(slide) = slide {
        ui.slider(r, v, Some(glyph), label, slide);
    } else {
        let q = r.h / 2.0;
        ui.p.fill(r, q, c.track);
        ui.p.fill(rect(r.x, r.y, (r.h + (r.w - r.h) * v).max(r.h), r.h), q, c.accent);
        ui.p.icon(glyph, rect(r.x, r.y, r.h, r.h), (r.h * 0.44).min(17.0), c.on_accent);
    }
    let fill_w = (r.h + (r.w - r.h) * at).max(r.h);
    let col = if fill_w > r.w - 42.0 { c.on_accent.alpha(0.85) } else { c.dim };
    ui.right(&percent(v), rect(r.right() - 52.0, r.y, 38.0, r.h), 11.5, 600, col);
}

fn draw_mixer_card(ui: &mut Ui, r: Rect, interactive: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.p.fill(r, 16.0, c.card);
    let mut a = r.inset(12.0, 8.0);
    let mut hdr = a.cut_top(24.0);
    if !interactive {
        hdr.cut_left(14.0);
    }
    ui.p.icon(g::HEADPHONES, hdr.cut_left(16.0), 13.0, c.accent);
    hdr.cut_left(7.0);
    if interactive {
        let more_w = ui.p.measure(tr("Sound"), 11.5, 600) + 18.0;
        let more_r = hdr.cut_right(more_w);
        let mut mi = more_r;
        ui.p.icon(g::RIGHT, mi.cut_right(10.0), 9.5, c.dim);
        ui.right(tr("Sound"), mi, 11.5, 600, c.dim);
        ui.spot(more_r.inset(-4.0, -2.0), tr("Sound"), 8.0, Act::Open(What::Quick(Quick::Sound)));
    }
    ui.text(tr("Volume mixer"), hdr, 12.5, 600, c.text);

    if !interactive {
        a.cut_top(6.0);
        for fill in [0.76f32, 0.48] {
            let mut row = a.cut_top(20.0);
            ui.p.circle(row.x + 8.0, row.cy(), 6.0, c.track);
            row.cut_left(22.0);
            let b = rect(row.x, row.cy() - 3.0, row.w - 6.0, 6.0);
            ui.p.fill(b, 3.0, c.track);
            ui.p.fill(rect(b.x, b.y, b.w * fill, 6.0), 3.0, c.accent.alpha(0.8));
            a.cut_top(4.0);
        }
        return;
    }

    a.cut_top(4.0);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(26.0), 12.0, 400, c.faint);
        return;
    }
    for s in &st.sound.sessions {
        let mut row = a.cut_top(44.0).inset(0.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let ico = row.cut_left(28.0).center(24.0, 24.0);
        if s.muted {
            ui.p.icon(g::MUTE, ico, 15.0, c.dim);
        } else if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, ico, 15.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), ico);
        }
        ui.spot(ico.inset(-2.0, -2.0), &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 8.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        row.cut_left(10.0);
        let mut top = row.cut_top(18.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(48.0), 11.0, 600, c.dim);
        ui.text(&name, top, 12.0, 600, c.text);
        let line = row.cut_top(18.0);
        let v = if s.muted { 0.0 } else { s.volume };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.track(&s.exe, b, |v| rect(b.x, b.y, 6.0 + (b.w - 12.0).max(0.0) * v, 6.0), c.accent, Some((6.5, c.accent.mix(c.text, 0.35))), false, &Slide::App(s.exe.clone()), v);
        let sp = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        sp.role = Role::Slider;
        sp.glow = None;
        sp.value = v;
    }
}

fn draw_media_card(ui: &mut Ui, r: Rect, interactive: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.p.fill(r, 16.0, c.card);
    let mut a = r.inset(12.0, 10.0);
    let art = a.cut_left(46.0).center(46.0, 46.0);
    match &st.cover {
        Some((_, b, _)) => ui.p.image(b, art, 10.0, 1.0),
        None => {
            ui.p.fill(art, 10.0, c.track);
            ui.p.icon(g::PLAY, art, 16.0, c.dim);
        }
    }
    a.cut_left(10.0);
    let playing = st.track.as_ref().is_some_and(|t| t.playing);
    if interactive {
        let mut ctl = a.cut_right(94.0);
        let next = ctl.cut_right(28.0).center(28.0, 28.0);
        let play = ctl.cut_right(36.0).center(32.0, 32.0);
        let prev = ctl.cut_right(28.0).center(28.0, 28.0);
        ui.icon_button(prev, g::PREV, tr("Previous"), Act::Media(media::Cmd::Prev));
        ui.p.circle(play.cx(), play.cy(), 15.0, c.accent);
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, play, 13.0, c.on_accent);
        ui.spot(play, if playing { tr("Pause") } else { tr("Play") }, 15.0, Act::Media(media::Cmd::Toggle));
        ui.icon_button(next, g::NEXT, tr("Next"), Act::Media(media::Cmd::Next));
        a.cut_right(6.0);
    }
    match &st.track {
        Some(t) => {
            if interactive {
                let label = tr("Open {}").replace("{}", &st.media_name(&t.app));
                for q in [a, art] {
                    ui.spot(q, &label, 10.0, Act::Player).glow = None;
                }
            }
            ui.text(&t.title, rect(a.x, a.cy() - 18.0, a.w, 19.0), 13.0, 600, c.text);
            ui.text(&t.artist, rect(a.x, a.cy() + 2.0, a.w, 16.0), 11.5, 400, c.dim);
        }
        None => {
            ui.text(tr("Now playing"), rect(a.x, a.cy() - 17.0, a.w, 18.0), 13.0, 600, c.text);
            ui.text(tr("Nothing is playing"), rect(a.x, a.cy() + 2.0, a.w, 16.0), 11.5, 400, c.faint);
        }
    }
}

fn draw_control(ui: &mut Ui, ctrl: Control, r: Rect, span: usize, interactive: bool) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    match ctrl {
        Control::Network => {
            let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
            let (glyph, title, sub, on, act, more) = match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    (if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
                }
                w => (
                    net_glyph(st),
                    tr("Network"),
                    name,
                    n.online,
                    if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
                    w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
                ),
            };
            if span >= 2 {
                wide(ui, r, glyph, title, sub, on, act, more, interactive);
            } else {
                small(ui, r, glyph, title, Some(on), more.unwrap_or(act), interactive);
            }
        }
        Control::Bluetooth => {
            let bt = n.bluetooth.unwrap_or(false);
            let sub = match n.devices.iter().find(|d| d.connected) {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !bt => tr("Off"),
                Some(d) => &d.name,
                None => tr("On"),
            };
            let more = n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth)));
            if span >= 2 {
                wide(ui, r, g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), more, interactive);
            } else {
                small(ui, r, g::BLUETOOTH, "Bluetooth", Some(bt), Act::Bluetooth(!bt), interactive);
            }
        }
        Control::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            let glyph = if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER };
            let on = !st.sound.muted && out.is_some();
            if span >= 2 {
                wide(ui, r, glyph, tr("Sound"), out.map_or(tr("No output"), |d| &d.name), on, Act::Mute, Some(Act::Open(What::Quick(Quick::Sound))), interactive);
            } else {
                small(ui, r, glyph, tr("Sound"), Some(on), Act::Open(What::Quick(Quick::Sound)), interactive);
            }
        }
        Control::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            let glyph = if saver { g::LEAF } else { g::SPEED };
            if span >= 2 {
                wide(ui, r, glyph, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))), interactive);
            } else {
                small(ui, r, glyph, tr("Power"), Some(saver), Act::Open(What::Quick(Quick::Power)), interactive);
            }
        }
        Control::Brightness => {
            if let Some(s) = brightness(st, ui.ctx) {
                draw_slider_pill(ui, r, s.level, g::SUN, tr("Brightness"), interactive.then_some(Slide::Brightness(s.monitor)));
            } else {
                draw_slider_pill(ui, r, 0.7, g::SUN, tr("Brightness"), None);
            }
        }
        Control::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            draw_slider_pill(ui, r, v, volume_glyph(st), tr("Volume"), interactive.then_some(Slide::Volume));
        }
        Control::Mixer => draw_mixer_card(ui, r, interactive),
        Control::Media => draw_media_card(ui, r, interactive),
        Control::Tray => {
            let icons = tray(st);
            let mut a = r;
            if !interactive {
                ui.p.fill(r, 16.0, c.card);
            }
            let title_r = a.cut_top(28.0);
            ui.text(tr("In the background"), rect(title_r.x + if interactive { 4.0 } else { 22.0 }, title_r.y, title_r.w - 24.0, title_r.h), 12.5, 600, c.dim);
            if interactive {
                for row in icons.chunks(TRAY_COLS) {
                    for (i, cell) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                        let t = &st.tray[*i];
                        let q = cell.center(38.0, 38.0);
                        let pinned = st.cfg.bar.pinned_tray.contains(&t.pin_key());
                        let name = if t.tip.is_empty() { tr("App in the background").to_string() } else { t.tip.replace(['\r', '\n'], " ") };
                        let tip = if pinned {
                            format!("{name} · {}", tr("Pinned to bar (drag off bar or Shift+right-click to unpin)"))
                        } else {
                            format!("{name} · {}", tr("Drag to bar or Shift+right-click to pin"))
                        };
                        let s = ui.spot(q, &name, 11.0, Act::Tray(*i));
                        s.alt = Act::TrayMenu(*i);
                        s.drag = Some(format!("tray:{}", t.pin_key()));
                        s.tip = Some(tip);
                        ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
                        if pinned {
                            ui.p.circle(q.cx(), q.bottom() - 4.0, 2.2, c.accent);
                        }
                    }
                }
            } else {
                for row in icons.chunks(TRAY_COLS) {
                    for (i, cell) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                        ui.picture(&IconRef::File(format!("tray:{i}")), cell.center(16.0, 16.0));
                    }
                }
            }
        }
        _ => {
            let focus = st.timer.as_ref().is_some_and(|t| t.focus);
            let (glyph, label, sub, on, act): (char, &str, &str, Option<bool>, Act) = match ctrl {
                Control::Quiet => {
                    (g::BELL, tr("Quiet"), if st.cfg.alerts.do_not_disturb { tr("On") } else { tr("Off") }, Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true)))
                }
                Control::Focus => (g::FOCUS, tr("Focus"), if focus { tr("On") } else { tr("Off") }, Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
                Control::Theme => {
                    let dark = c.dark;
                    (
                        g::BRUSH,
                        if dark { tr("Dark") } else { tr("Light") },
                        tr("Theme"),
                        Some(dark),
                        Act::Set(Rc::new(move |cfg| cfg.look.theme = if dark { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark })),
                    )
                }
                Control::Screenshot => (g::PICTURE, tr("Screenshot"), "", None, Act::Url("ms-screenclip:".into())),
                Control::ColorPicker => (g::PICKER, tr("Colour picker"), "", None, Act::ColorPicker),
                Control::NightLight => (g::NIGHT, tr("Night light"), if st.night_light { tr("On") } else { tr("Off") }, Some(st.night_light), Act::NightLight),
                Control::Cast => (g::CAST, tr("Cast"), "", None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
                Control::Accessibility => (g::ACCESS, tr("Accessibility"), "", None, Act::Url("ms-settings:easeofaccess".into())),
                Control::Clipboard => (g::STASH, tr("Clipboard"), "", None, Act::Open(What::Clips)),
                Control::StageManager => (g::SPACES, tr("StageFlow"), "", Some(st.cfg.bar.stage.enabled), Act::StageToggle),
                Control::ShowDesktop => (g::WINDOW, tr("Show desktop"), "", None, Act::ShowDesktop),
                Control::Settings => (g::SETTINGS, tr("Settings"), "", None, Act::Open(What::Settings(Page::General))),
                Control::SmooveDrop => (
                    g::DROP,
                    "SmooveDrop",
                    if st.cfg.lan_share.enabled { tr("On") } else { tr("Off") },
                    Some(st.cfg.lan_share.enabled),
                    Act::Open(What::Widget(smooth_core::config::Island::SmooveDrop)),
                ),
                Control::Camera => (g::CAMERA, tr("Camera Mirror"), "", Some(st.camera_frame.is_some()), Act::Open(What::Widget(smooth_core::config::Island::Camera))),
                Control::PhoneMirror => (
                    g::PHONE,
                    tr("Phone Mirroring"),
                    if st.adb_devices.is_empty() { tr("Android") } else { &st.adb_devices[0].model },
                    Some(!st.adb_devices.is_empty()),
                    Act::Open(What::Widget(smooth_core::config::Island::PhoneMirror)),
                ),
                Control::KeepAwake => (g::PLUG[st.keep_awake as usize], tr("Keep awake"), if st.keep_awake { tr("On") } else { tr("Off") }, Some(st.keep_awake), Act::KeepAwakeToggle),
                Control::Pomodoro => {
                    (g::TIMER, tr("Pomodoro"), if st.timer.as_ref().is_some_and(|t| t.focus) { tr("Running") } else { "25 min" }, Some(st.timer.as_ref().is_some_and(|t| t.focus)), Act::PomodoroStart)
                }
                _ => return,
            };
            if span >= 2 {
                wide(ui, r, glyph, label, sub, on == Some(true), act, None, interactive);
            } else {
                small(ui, r, glyph, label, on, act, interactive);
            }
        }
    }
}

fn card_radius(r: Rect) -> f32 {
    if r.h <= 42.0 {
        r.h / 2.0
    } else {
        16.0
    }
}
fn remove_button(r: Rect) -> Rect {
    rect(r.x - 4.0, r.y - 4.0, 20.0, 20.0)
}
fn resize_button(r: Rect) -> Rect {
    rect(r.right() - 22.0, r.bottom() - 22.0, 20.0, 20.0)
}
/// The tiles while they are arranged: how many columns, where on the page, and whether it is on the pointer. Each is a layer of its own.
pub fn cards(st: &State, ctx: Ctx, w: f32, h: f32) -> Vec<(Control, usize, Rect, bool)> {
    if !st.quick_edit {
        return vec![];
    }
    let (rects, _) = layout_rects(st, ctx, &st.cfg.quick.controls, w - 2.0 * GRID_PAD, GRID_PAD + EDIT_HINT_H + 6.0);
    let place = |(ctrl, span, r): (Control, usize, Rect)| match st.quick_drag.filter(|d| d.ctrl == ctrl) {
        Some(d) => {
            let x = (d.pos.0 - d.grab.0).clamp(GRID_PAD, (w - GRID_PAD - r.w).max(GRID_PAD));
            let y = (d.pos.1 - d.grab.1).clamp(GRID_PAD, (h - GRID_PAD - r.h).max(GRID_PAD));
            (ctrl, span, rect(x, y, r.w, r.h), true)
        }
        None => (ctrl, span, r, false),
    };
    rects.into_iter().map(place).collect()
}
/// One of them, at `r`.
pub fn card(ui: &mut Ui, ctrl: Control, span: usize, r: Rect, held: bool) {
    let c = ui.c;
    let radius = card_radius(r);
    ui.plain = true;
    if held {
        ui.p.fill(r, radius, c.solid);
    }
    draw_control(ui, ctrl, r, span, false);
    if held {
        return ui.p.stroke(r, radius, 1.8, c.accent);
    }
    ui.p.stroke(r, radius, 1.3, c.accent.alpha(0.5));
    let rm = remove_button(r);
    ui.p.circle(rm.cx(), rm.cy(), 9.5, c.bad);
    ui.p.fill(rect(rm.cx() - 4.5, rm.cy() - 1.0, 9.0, 2.0), 1.0, smooth_core::color::Color::WHITE);
    if ctrl.resizable() {
        let rz = resize_button(r);
        ui.p.fill(rect(rz.right() - 12.0, rz.bottom() - 4.5, 10.0, 2.5), 1.25, c.text.alpha(0.78));
        ui.p.fill(rect(rz.right() - 4.5, rz.bottom() - 12.0, 2.5, 10.0), 1.25, c.text.alpha(0.78));
    }
}
/// Where a tile is taken, resized and removed.
fn edit_spots(ui: &mut Ui, ctrl: Control, r: Rect) {
    // First, so that the buttons on top get the click. No light on it: it would wash over the whole tile.
    let s = ui.spot(r, control_label(ctrl), card_radius(r), Act::None);
    s.drag = Some(format!("qc:{}", ctrl.key()));
    s.glow = None;
    let s = ui.spot(remove_button(r).inset(-2.0, -2.0), &format!("{} {}", tr("Remove"), control_label(ctrl)), 11.0, Act::QuickRemove(ctrl));
    s.tip = Some(tr("Remove").into());
    if ctrl.resizable() {
        let s = ui.spot(resize_button(r), tr("Resize"), 8.0, Act::QuickResize(ctrl));
        s.tip = Some(tr("Resize").into());
    }
}

fn main_body(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if !st.quick_edit {
        let (rects, _) = layout_rects(st, ui.ctx, &st.cfg.quick.controls, a.w - 2.0 * GRID_PAD, GRID_PAD);
        return rects.into_iter().for_each(|(ctrl, span, r)| draw_control(ui, ctrl, r, span, true));
    }
    ui.center(tr("Drag controls to arrange · click corner to resize"), rect(GRID_PAD, GRID_PAD, a.w - 2.0 * GRID_PAD, EDIT_HINT_H), 11.5, 400, c.faint);
    let (rects, _) = layout_rects(st, ui.ctx, &st.cfg.quick.controls, a.w - 2.0 * GRID_PAD, GRID_PAD + EDIT_HINT_H + 6.0);
    for (ctrl, _, r) in rects {
        if st.quick_drag.is_some_and(|d| d.ctrl == ctrl) {
            // Where it would go.
            ui.p.fill(r, card_radius(r), c.accent.alpha(0.14));
            ui.p.stroke(r, card_radius(r), 1.6, c.accent.alpha(0.72));
        }
        edit_spots(ui, ctrl, r);
    }
    if st.flat {
        let mut all = cards(st, ui.ctx, a.w, a.h);
        all.sort_by_key(|x| x.3);
        all.into_iter().for_each(|(ctrl, span, r, held)| card(ui, ctrl, span, r, held));
    }
}

/// The tiles that are not there yet.
fn add_controls(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    let done_w = ui.button_width(false, tr("Done"));
    ui.button(h.cut_right(done_w).center(done_w, 28.0), None, tr("Done"), Kind::Primary, Act::Open(What::Quick(Quick::Main)));
    ui.text(tr("Add a Control"), h, 15.0, 600, ui.c.text);

    let avail: Vec<Control> = Control::ALL.iter().copied().filter(|c| !st.cfg.quick.controls.contains(c)).collect();
    if avail.is_empty() {
        ui.empty(a, g::CHECK, tr("All controls are already added"), "");
        return;
    }
    ui.out.body = Some((a, avail.len() as f32 * 58.0));
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on && st.controllers.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() && st.controllers.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        let ctrl_h = if st.controllers.is_empty() { 0.0 } else { 24.0 + st.controllers.len() as f32 * 52.0 + 8.0 };
        ui.out.body = Some((a, ctrl_h + st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", smooth_core::date::span(m as i64 * 60), tr("left")))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Main => main_body(ui, a),
        Quick::Add => {
            for &ctrl in Control::ALL.iter().filter(|c| !st.cfg.quick.controls.contains(c)) {
                let r = a.cut_top(58.0).inset(0.0, 3.0);
                ui.p.fill(r, 14.0, c.card);
                let mut q = r.inset(12.0, 0.0);
                let ico = q.cut_left(32.0).center(30.0, 30.0);
                ui.p.circle(ico.cx(), ico.cy(), 15.0, c.accent.alpha(0.16));
                ui.p.icon(control_glyph(ctrl), ico, 14.5, c.accent);
                q.cut_left(10.0);
                let add = q.cut_right(28.0).center(26.0, 26.0);
                ui.p.circle(add.cx(), add.cy(), 12.0, c.accent.alpha(0.2));
                ui.p.icon(g::ADD, add, 12.0, c.accent);
                q.cut_right(6.0);
                ui.text(control_label(ctrl), rect(q.x, q.y + 8.0, q.w, 19.0), 13.0, 600, c.text);
                ui.text(control_desc(ctrl), rect(q.x, q.y + 27.0, q.w, 16.0), 11.5, 400, c.faint);
                ui.spot(r, control_label(ctrl), 14.0, Act::QuickAdd(ctrl));
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 12.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            if !st.controllers.is_empty() {
                ui.text(tr("Controllers"), a.cut_top(24.0).inset(12.0, 0.0), 11.5, 600, c.dim);
                for ctrl in &st.controllers {
                    let r = a.cut_top(52.0).inset(8.0, 3.0);
                    ui.card(r);
                    let mut q = r.inset(10.0, 6.0);
                    ui.p.icon(g::GAME, q.cut_left(22.0), 16.0, c.accent);
                    q.cut_left(10.0);
                    if let Some(pct) = ctrl.battery {
                        let col = if pct <= 15 {
                            c.bad
                        } else if pct <= 30 {
                            c.warn
                        } else {
                            c.good
                        };
                        let mut br = q.cut_right(54.0);
                        ui.right(&format!("{pct}%"), br.cut_top(18.0), 12.0, 600, col);
                        let bar = rect(br.x + 8.0, br.y + 4.0, br.w - 8.0, 5.0);
                        ui.p.fill(bar, 2.5, c.track);
                        ui.p.fill(rect(bar.x, bar.y, (bar.w * (pct as f32 / 100.0)).max(5.0), bar.h), 2.5, col);
                    }
                    ui.text(&ctrl.name, rect(q.x, q.y + 1.0, q.w, 18.0), 13.0, 600, c.text);
                    let sub = match ctrl.connection {
                        smooth_platform::controllers::ConnectionKind::Bluetooth => "Bluetooth",
                        smooth_platform::controllers::ConnectionKind::Usb => tr("USB"),
                    };
                    ui.text(sub, rect(q.x, q.y + 19.0, q.w, 15.0), 11.0, 400, c.dim);
                }
                a.cut_top(8.0);
            }
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(12.0, 2.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), r.cut_right(44.0), 12.5, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                ui.text(if d.connected { tr("Connected") } else { tr("Paired") }, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Sound => {
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            let mut hdr = a.cut_top(30.0);
            let pinned = st.cfg.quick.controls.contains(&Control::Mixer);
            let pin_lbl = if pinned { tr("Pinned") } else { tr("Pin to panel") };
            let pin_w = ui.p.measure(pin_lbl, 13.0, 600) + 46.0;
            let pin_r = hdr.cut_right(pin_w).center(pin_w, 28.0);
            ui.button(pin_r, Some(if pinned { g::CHECK } else { g::PIN }), pin_lbl, if pinned { Kind::Primary } else { Kind::Normal }, Act::QuickPinMixer);
            ui.text(tr("Volume mixer"), hdr.inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(6.0);
            if st.sound.sessions.is_empty() {
                ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
            }
            for s in &st.sound.sessions {
                let mut r = a.cut_top(56.0).inset(4.0, 2.0);
                let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
                let i = r.cut_left(32.0).center(30.0, 30.0);
                if s.exe.is_empty() {
                    ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
                } else {
                    ui.picture(&IconRef::App(s.exe.clone()), i);
                }
                ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
                r.cut_left(12.0);
                let mut top = r.cut_top(24.0);
                ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
                ui.text(&name, top, 12.5, 600, c.text);
                let line = r.cut_top(18.0);
                let v = if s.muted { 0.0 } else { s.volume };
                let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
                ui.track(&s.exe, b, |v| rect(b.x, b.y, 6.0 + (b.w - 12.0).max(0.0) * v, 6.0), c.accent, Some((7.0, c.accent.mix(c.text, 0.35))), false, &Slide::App(s.exe.clone()), v);
                let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                s.role = Role::Slider;
                s.glow = None;
                s.value = v;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brightness_never_controls_a_different_screen() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
        assert!(brightness(&st, ctx).is_none());
        st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
        assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
    }

    #[test]
    fn dragging_mixer_right_under_brightness_places_it_there() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        st.quick_edit = true;
        st.cfg.quick.controls.push(Control::Mixer);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let y0 = GRID_PAD + EDIT_HINT_H + 6.0;
        let (rects, _) = layout_rects(&st, ctx, &st.cfg.quick.controls, grid_width(), y0);
        let bright_r = rects.iter().find(|(c, _, _)| *c == Control::Brightness).unwrap().2;
        let bright_idx = st.cfg.quick.controls.iter().position(|c| *c == Control::Brightness).unwrap();
        let target = drop_index(&st, ctx, Control::Mixer, (bright_r.cx(), bright_r.bottom() + 44.0)).unwrap();
        assert_eq!(target, bright_idx + 1);
    }
}
