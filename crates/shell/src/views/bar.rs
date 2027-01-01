//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Count, Detail, Island};
use smooth_core::date::{clock_seconds, countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::{rect, Rect};
use smooth_platform::buttons::Progress;

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
pub const SLOT: f32 = 42.0;
/// The most one app gets when the pill of the apps was made wider.
const WIDE_SLOT: f32 = 84.0;
const ICON: f32 = 26.0;
/// The least that is left of a title.
const LEAST: f32 = 40.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);
/// The volume of one app, above its icon.
pub const APP_MIXER_SIZE: (f32, f32) = (52.0, 174.0);

pub fn app_volume(ui: &mut Ui) {
    let Some(m) = &ui.st.app_mixer else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(8.0, 10.0);
    let v = if m.muted { 0.0 } else { m.volume.clamp(0.0, 1.0) };
    ui.center(&percent(v), a.cut_top(18.0), 11.5, 600, if m.muted { c.dim } else { c.text });
    a.cut_top(8.0);
    let icon_hit = a.cut_bottom(28.0);
    let icon_r = icon_hit.center(24.0, 24.0);
    a.cut_bottom(8.0);
    let track = a.center(20.0, a.h.max(40.0));
    let q = track.w / 2.0;
    let fill = |v: f32| {
        let h = if v > 0.0 { track.w + (track.h - track.w) * v } else { 0.0 };
        rect(track.x, track.bottom() - h, track.w, h)
    };
    ui.track(&m.app, track, fill, c.accent, None, false, &Slide::AppMixer(m.exe.clone()), v);
    let s = ui.spot(rect(a.x, track.y, a.w, track.h), &ui.st.app_name(&m.app), q, Act::Slide(Slide::AppMixer(m.exe.clone())));
    s.role = Role::Slider;
    s.glow = None;
    s.value = v;
    if m.muted {
        ui.p.icon(g::MUTE, icon_r, 16.0, c.dim);
    } else {
        let key = ui.st.cfg.bar.icons.get(&m.app).unwrap_or(&m.app);
        ui.picture(&IconRef::App(key.clone()), icon_r);
    }
    ui.spot(icon_hit, if m.muted { tr("Unmute") } else { tr("Mute") }, 10.0, Act::MuteApp(m.exe.clone(), !m.muted));
}

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
    /// In a pill of fixed width: what is left for the part of it that gives way.
    room: Option<f32>,
    /// The room for one app.
    slot: f32,
    /// The screen.
    on: isize,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    /// The width of the part that gives way. `natural`: what it would like; `grows`: takes more too.
    fn elastic(&self, natural: f32, grows: bool) -> f32 {
        match self.room {
            None => natural,
            Some(r) if grows => r.max(LEAST),
            Some(r) => r.max(LEAST).min(natural),
        }
    }
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn pill_in_apps(st: &State, on: isize) -> bool {
    !st.face(on).order.contains(&Island::Pill)
}
pub fn pill_h(st: &State, on: isize) -> f32 {
    if pill_in_apps(st, on) {
        H
    } else {
        (PILL_H * st.face(on).pill_size).round()
    }
}
pub fn inline_pill_width(st: &State, sh: &Shared, on: isize) -> f32 {
    if !pill_in_apps(st, on) {
        return 0.0;
    }
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: H, room: None, slot: SLOT, on };
    inline_pill(&mut f, st);
    f.x.ceil()
}
/// Start, the apps when `shown` of them have room, and a button for the others or to choose some.
fn app_slots(st: &State, monitor: isize, shown: usize) -> usize {
    let n = st.dock_on(monitor).len();
    1 + n.min(shown) + (n > shown || n == 0 && st.cfg.bar.launcher) as usize
}
/// How wide the pill of the apps is when it was made as wide as `want` and `shown` of them have room.
pub fn apps_width(st: &State, sh: &Shared, monitor: isize, shown: usize, want: f32) -> f32 {
    let (fixed, slots) = (10.0 + inline_pill_width(st, sh, monitor), app_slots(st, monitor, shown) as f32);
    want.min(fixed + slots * WIDE_SLOT).max(fixed + slots * SLOT)
}
/// What a pill can be resized to by its edges: the least, what it takes by itself, and the most.
pub fn widths(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32, f32) {
    if i == Island::Apps {
        let all = st.dock_on(ctx.monitor).len();
        return (apps_width(st, sh, ctx.monitor, 0, 0.0), apps_width(st, sh, ctx.monitor, all, 0.0), apps_width(st, sh, ctx.monitor, all, f32::MAX));
    }
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: PILL_H, room: None, slot: SLOT, on: ctx.monitor };
    island(&mut f, st, ctx, i);
    (least_pill(st, sh, ctx.monitor), f.x.ceil(), smooth_core::config::PILL_WIDTH.1)
}
/// Natural vertical length of `Island::Apps` for `count` visible apps (ignoring manual `apps_width`).
pub fn natural_vertical_apps_len(st: &State, monitor: isize, count: usize) -> f32 {
    10.0 + app_slots(st, monitor, count) as f32 * SLOT
}

/// How long the pill is on the side of the screen.
fn side_len(p: &Pill) -> f32 {
    match p {
        Pill::Volume => 132.0,
        Pill::Media => 108.0,
        Pill::Code => 96.0,
        Pill::Timer | Pill::Shutdown | Pill::Next(_) | Pill::Lock => 76.0,
        Pill::Shot => 60.0,
        Pill::Idle | Pill::Toast => 54.0,
    }
}
/// Natural vertical length of a resizable island (`Apps` or `Pill`), ignoring manual `apps_width`/`pill_width`
/// so edge-resize snapping never feeds back into itself.
pub fn natural_vertical_len(st: &State, ctx: Ctx, i: Island) -> f32 {
    match i {
        Island::Apps => natural_vertical_apps_len(st, ctx.monitor, st.dock_on(ctx.monitor).len()),
        Island::Pill => side_len(&st.pill()),
        _ => 52.0,
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    if st.face(ctx.monitor).edge.vertical() {
        let thick = pill_h(st, ctx.monitor).max(H);
        let len = match i {
            Island::Apps => natural_vertical_apps_len(st, ctx.monitor, ctx.apps),
            Island::Folders => {
                let top = smooth_core::folders::inside(&st.folders, 0).count();
                (10.0 + top.max(1) as f32 * 38.0).min(240.0)
            }
            Island::Status => {
                let pinned_n = pinned_tray_indices(st).len().min(8);
                let tray_h = if pinned_n > 0 { pinned_n as f32 * 28.0 + 7.0 } else { 0.0 };
                tray_h + if st.battery.is_some() { 152.0 } else { 128.0 }
            }
            Island::Pill => {
                let nat = side_len(&st.pill());
                if st.face(ctx.monitor).pill_width > 0.0 {
                    st.face(ctx.monitor).pill_width.clamp(54.0, 260.0).max(nat)
                } else {
                    nat
                }
            }
            Island::Notifications => 44.0,
            _ => 52.0,
        };
        return (thick, len);
    }
    let h = if i == Island::Pill { pill_height(st, ctx.monitor) } else { H };
    if i == Island::Pill && st.face(ctx.monitor).pill_width > 0.0 {
        return (fixed_pill(st, sh, ctx.monitor, st.face(ctx.monitor).pill_width).2, h);
    }
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h, room: None, slot: SLOT, on: ctx.monitor };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
/// The least a pill of a chosen width can do with, on a screen too narrow for more.
pub fn least_pill(st: &State, sh: &Shared, on: isize) -> f32 {
    fixed_pill(st, sh, on, smooth_core::config::PILL_WIDTH.0).2
}
/// A pill as wide as `want`: where its content starts, what is left for the part that
/// gives way, and the width. Only what cannot be made shorter makes it wider.
fn fixed_pill(st: &State, sh: &Shared, on: isize, want: f32) -> (f32, f32, f32) {
    let with = |room| {
        let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: PILL_H, room: Some(room), slot: SLOT, on };
        pill(&mut f, st);
        f.x.ceil()
    };
    let room = (want - (with(0.0) - LEAST)).max(0.0);
    let w = with(room);
    (((want - w) / 2.0).max(0.0).floor(), room, w.max(want))
}
fn pill_height(st: &State, on: isize) -> f32 {
    match st.pill() {
        Pill::Toast => (62.0 * st.face(on).pill_size).round(),
        _ => pill_h(st, on),
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i, ctx.monitor) {
        let a = ui.p.area();
        let round = super::radius(st, &What::Island(i), a.h);
        let s = ui.spot(a, &whole.0, 0.0, whole.1);
        s.glow = Some(round);
        s.alt = Act::Open(What::Menu(super::menu::of(st, i, ctx.monitor)));
        if i == Island::Folders && !st.cfg.bar.icon_hover {
            s.glow = None;
        }
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| Take::Kept(s.id)).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = (i == Island::Ai && st.cfg.ai.detail == Detail::Rings).then(|| s.detail.clone());
        // Draining perimeter progress ring around the Main Pill body for Shutdown & timed Keep Awake!
        if i == Island::Pill {
            draw_pill_timer_border(ui, a, round);
        }
    }
    if st.face(ctx.monitor).edge.vertical() {
        draw_vertical(ui, i);
        return;
    }
    let (x, room) = if i == Island::Pill && st.face(ctx.monitor).pill_width > 0.0 {
        // It may have got less than the settings say.
        let (x, room, _) = fixed_pill(st, sh, ctx.monitor, st.face(ctx.monitor).pill_width.min(ui.p.area().w));
        (x, Some(room))
    } else {
        (0.0, None)
    };
    let slot = SLOT;
    island(&mut Flow { ui: Some(ui), sh, c, x, h, room, slot, on: ctx.monitor }, st, ctx, i);
}

/// What the pill tells on the side of the screen, in a narrow column. `false`: nothing at the moment.
fn side_pill(ui: &mut Ui, mut a: Rect) -> bool {
    let (st, c) = (ui.st, ui.c);
    let a_ring = |ui: &mut Ui, a: &mut Rect, v: f32, glyph: char| {
        let r = a.cut_top(30.0);
        ui.p.ring(r.cx(), r.cy(), 13.0, 2.6, v, c.accent, c.track);
        ui.p.icon(glyph, r, 11.0, c.dim);
    };
    a = a.center(a.w - 4.0, side_len(&st.pill()) - 16.0);
    match st.pill() {
        Pill::Timer => {
            let Some(t) = &st.timer else { return false };
            let secs = t.left().as_secs() as i64;
            a_ring(ui, &mut a, t.left().as_secs_f32() / t.total.max(1) as f32, if t.focus { g::FOCUS } else { g::TIMER });
            a.cut_top(6.0);
            ui.center(&format!("{}:{:02}", secs / 60, secs % 60), a.cut_top(20.0), 12.0, 600, if t.focus { c.accent } else { c.text });
        }
        Pill::Shutdown => {
            let Some(t) = &st.shutdown else { return false };
            a_ring(ui, &mut a, t.left().as_secs_f32() / t.total.max(1) as f32, g::POWER);
            a.cut_top(6.0);
            ui.center(&super::shutdown::left(t), a.cut_top(20.0), 12.0, 600, c.warn);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume.clamp(0.0, 1.0) };
            ui.p.icon(volume_glyph(st), a.cut_top(20.0), 15.0, c.text);
            ui.center(&percent(v), a.cut_bottom(18.0), 11.0, 600, c.text);
            let r = a.inset(0.0, 6.0);
            let b = r.center(6.0, r.h);
            ui.p.fill(b, 3.0, c.track);
            ui.p.fill(rect(b.x, b.bottom() - b.h * v, b.w, b.h * v), 3.0, c.accent);
        }
        Pill::Lock => {
            let Some((caps, on, _)) = st.lock_pill else { return false };
            ui.p.icon(g::LOCK, a.cut_top(24.0), 15.0, if on { c.accent } else { c.dim });
            ui.center(if caps { "Caps" } else { "Num" }, a.cut_top(18.0), 11.0, 600, c.text);
            ui.center(if on { tr("On") } else { tr("Off") }, a.cut_top(18.0), 11.0, 600, if on { c.accent } else { c.dim });
        }
        Pill::Code => {
            let Some(k) = &st.code else { return false };
            ui.p.icon(g::KEY, a.cut_top(20.0), 13.0, c.dim);
            let n = k.digits.chars().count();
            let (one, two): (String, String) = (k.digits.chars().take(n.div_ceil(2)).collect(), k.digits.chars().skip(n.div_ceil(2)).collect());
            ui.center(&one, a.cut_top(20.0), 14.0, 600, c.text);
            ui.center(&two, a.cut_top(20.0), 14.0, 600, c.text);
            ui.p.icon(if k.copied { g::CHECK } else { g::COPY }, a.cut_top(20.0), 12.0, if k.copied { c.good } else { c.dim });
        }
        Pill::Shot => {
            let r = a.center(36.0, 36.0);
            let big = st.shot.and_then(|s| st.stash.get(s.id)).and_then(|i| st.icon(&format!("{}{}", crate::icons::BIG, i.face()?)));
            match big {
                Some(b) => {
                    ui.p.image(&b, r, SHOT_ROUND, 1.0);
                    ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                }
                None => ui.p.icon(g::PICTURE, r, 16.0, c.dim),
            }
        }
        Pill::Next(i) => {
            let min = (st.events[i].start - st.now + 59) / 60;
            ui.p.icon(g::CALENDAR, a.cut_top(26.0), 15.0, c.accent);
            if min > 0 {
                ui.center(&min.to_string(), a.cut_top(18.0), 13.0, 600, c.text);
                ui.center("min", a.cut_top(14.0), 10.5, 400, c.dim);
            } else {
                ui.center(tr("now"), a.cut_top(20.0), 11.0, 600, c.text);
            }
        }
        // Words do not fit in here: a message shows as a banner.
        Pill::Toast | Pill::Media | Pill::Idle => return false,
    }
    true
}

/// Vertical stack renderer for all islands when the bar sits on `Edge::Left` or `Edge::Right`.
fn draw_vertical(ui: &mut Ui, i: Island) {
    let (st, ctx, c) = (ui.st, ui.ctx, ui.c);
    let mut a = ui.p.area();
    match i {
        Island::Apps => {
            a.cut_top(5.0);
            let start_r = a.cut_top(SLOT);
            let sa = start_r.center(34.0, 34.0);
            ui.out.sprites.push(Sprite { key: START.into(), r: sa.center(ICON, ICON), draw: Drawn::Mark, magnify: false });
            let s = ui.spot(sa, tr("Start"), 11.0, Act::Toggle(What::Start));
            s.alt = Act::Open(What::Menu(Menu::Home));
            s.pic = Some(START.into());
            if !st.cfg.bar.icon_hover {
                s.glow = None;
            }
            let (dock, plain) = (st.dock_on(ctx.monitor), st.cfg.bar.launcher);
            if dock.is_empty() && plain {
                let r = a.cut_top(SLOT);
                let s = ui.icon_button(r.center(34.0, 34.0), g::ADD, tr("Choose apps"), Act::Open(What::BarApps));
                s.tip = Some(tr("Choose apps").into());
            }
            let n = dock.len().min(ctx.apps);
            let on_right = st.face(ctx.monitor).edge == smooth_core::config::Edge::Right;
            for t in &dock[..n] {
                let r = a.cut_top(SLOT);
                let name = st.app_name(&t.id);
                let wins_here = st.windows_on(&t.id, ctx.monitor);
                let everywhere = st.monitor_count <= 1 || !st.cfg.bar.all_screens || ctx.monitor == 0 || st.cfg.bar.apps_on == smooth_core::config::AppsOn::Everywhere;
                let count = if everywhere { t.windows.len() } else { wins_here.len() };
                let on = if everywhere { t.windows.contains(&st.active) } else { wins_here.iter().any(|w| w.hwnd == st.active) };
                let alert = st.alert(t);
                let open = if count == 0 { String::new() } else { format!(", {}", plural(count as u64, "window", "windows", ["fenêtre", "fenêtres"])) };
                let s = ui.spot(r.center(36.0, 36.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
                s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
                s.tip = Some(name.clone());
                s.drag = Some(t.id.clone());
                s.pic = s.drag.clone();
                if !st.cfg.bar.icon_hover {
                    s.glow = None;
                }
                let icon = rect(r.cx() - ICON / 2.0, r.cy() - ICON / 2.0, ICON, ICON);
                let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
                let draw = match ui.st.icon(key) {
                    Some(b) => Drawn::Icon(b, 1.0),
                    None => Drawn::Letter(name),
                };
                let (_progress, draw) = marked(ui, t, draw);
                ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: false });
                if count > 0 && !plain {
                    let h = if on {
                        16.0
                    } else if count > 1 {
                        9.0
                    } else {
                        4.0
                    };
                    let col = if alert {
                        c.warn
                    } else if on {
                        c.accent
                    } else {
                        c.faint
                    };
                    let x = if on_right { r.right() - 5.0 } else { r.x + 2.0 };
                    ui.p.fill(rect(x, r.cy() - h / 2.0, 3.0, h), 1.5, col);
                }
            }
            if n < dock.len() {
                let r = a.cut_top(SLOT);
                let more = dock.len() - n;
                let s = ui.spot(r.center(34.0, 34.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
                s.tip = Some(format!("+{more}"));
                ui.center(&format!("+{more}"), r, 11.5, 600, c.dim);
            }
        }
        Island::Folders => {
            a.cut_top(5.0);
            let roots: Vec<_> = smooth_core::folders::inside(&st.folders, 0).collect();
            if roots.is_empty() {
                let r = a.cut_top(38.0);
                let s = ui.icon_button(r.center(34.0, 34.0), g::FOLDER, tr("App folders"), Act::Open(What::Folders));
                s.tip = Some(tr("App folders").into());
            } else {
                for f in roots {
                    if a.h < 34.0 {
                        break;
                    }
                    let r = a.cut_top(38.0);
                    let name = folder_name(f);
                    let s = ui.spot(r.center(34.0, 34.0), name, 10.0, Act::Toggle(What::FolderMenu(f.id)));
                    s.tip = Some(name.to_string());
                    s.alt = Act::Open(What::Menu(Menu::Folder(f.id)));
                    match crate::ui::icon_for_folder(&f.icon) {
                        IconRef::Glyph(gl) => ui.p.icon(gl, r.center(22.0, 22.0), 16.0, c.text),
                        other => ui.picture(&other, r.center(20.0, 20.0)),
                    }
                }
            }
        }
        Island::Status => {
            a.cut_top(8.0);
            let pinned = pinned_tray_indices(st);
            if !pinned.is_empty() {
                for idx in pinned.into_iter().take(8) {
                    let row = a.cut_top(28.0);
                    let t = &st.tray[idx];
                    let pin_key = format!("tray:{}", t.pin_key());
                    let name = if t.tip.is_empty() { tr("App in the background").to_string() } else { t.tip.replace(['\r', '\n'], " ") };
                    let s = ui.spot(row.center(30.0, 26.0), &name, 8.0, Act::Tray(idx));
                    s.alt = Act::TrayMenu(idx);
                    s.drag = Some(pin_key.clone());
                    s.pic = Some(pin_key.clone());
                    if !st.cfg.bar.icon_hover {
                        s.glow = None;
                    }
                    s.tip = Some(format!("{name} · {}", tr("Drag off or Shift+right-click to unpin")));
                    let draw = match st.icon(&format!("tray:{idx}")) {
                        Some(b) => Drawn::Icon(b, 1.0),
                        None => Drawn::Glyph(g::APPS, 14.0, c.dim),
                    };
                    ui.out.sprites.push(Sprite { key: pin_key, r: row.center(16.0, 16.0), draw, magnify: false });
                }
                a.cut_top(4.0);
                let div = a.cut_top(1.0);
                ui.p.fill(rect(div.x + 10.0, div.y, (div.w - 20.0).max(0.0), 1.0), 0.5, c.line);
                a.cut_top(2.0);
            }
            let icons_h = if st.battery.is_some() { 66.0 } else { 44.0 };
            let mut top_r = a.cut_top(icons_h);
            let s_quick = ui.spot(top_r, tr("Quick settings"), 10.0, Act::Toggle(What::Quick(Quick::Main)));
            s_quick.alt = Act::Open(What::Menu(Menu::Quick));
            ui.p.icon(net_glyph(st), top_r.cut_top(22.0), 13.5, if st.net.name.is_empty() { c.dim } else { c.text });
            ui.p.icon(volume_glyph(st), top_r.cut_top(22.0), 13.5, if st.sound.muted { c.dim } else { c.text });
            if let Some(b) = &st.battery {
                let col = if b.percent <= 10 && !b.plugged { c.bad } else { c.text };
                ui.p.icon(battery_glyph(b), top_r.cut_top(22.0), 14.0, col);
            }
            // Subtle separator between system controls and the clock at the bottom.
            a.cut_top(4.0);
            let div = a.cut_top(1.0);
            ui.p.fill(rect(div.x + 10.0, div.y, (div.w - 20.0).max(0.0), 1.0), 0.5, c.line);
            a.cut_top(6.0);
            // Clock sits cleanly at the very bottom (the last element in the vertical Status pill).
            let mut clk_r = a.inset(2.0, 0.0);
            let s_clock = ui.spot(clk_r, tr("Calendar"), 10.0, Act::Toggle(What::Calendar));
            s_clock.alt = Act::Open(What::Menu(Menu::Clock));
            let hour = (st.now / 3600).rem_euclid(24);
            let min = (st.now / 60).rem_euclid(60);
            let h24 = match st.cfg.general.clock {
                smooth_core::config::Clock::Auto => st.look.h24,
                smooth_core::config::Clock::H24 => true,
                smooth_core::config::Clock::H12 => false,
            };
            let hh = if h24 {
                format!("{hour:02}")
            } else {
                format!(
                    "{:02}",
                    match hour % 12 {
                        0 => 12,
                        x => x,
                    }
                )
            };
            let mm = format!("{min:02}");
            ui.center(&hh, clk_r.cut_top(20.0), 14.5, 600, c.text);
            ui.center(&mm, clk_r.cut_top(18.0), 13.5, 500, c.dim);
        }
        Island::Pill => {
            if st.pill() == Pill::Media {
                a.cut_top(8.0);
                let art_r = a.cut_top(38.0).center(34.0, 34.0);
                let col = music_color(st);
                if let Some((_, bmp, _)) = &st.cover {
                    ui.p.image(bmp, art_r, 9.0, 1.0);
                } else {
                    ui.p.fill(art_r, 9.0, col.alpha(0.22));
                    ui.p.icon(g::PLAY, art_r, 15.0, col);
                }
                a.cut_top(6.0);
                let wave_r = a.cut_top(28.0).center(26.0, 22.0);
                ui.out.wave = Some((wave_r, col));
                if st.timer.is_some() {
                    ui.p.circle(a.cx(), a.bottom() - 7.0, 3.0, c.accent);
                }
            } else if !side_pill(ui, a) {
                // Start has the house already, if it is there.
                if st.face(ctx.monitor).order.contains(&Island::Apps) {
                    ui.p.circle(a.cx(), a.cy(), 4.5, c.accent);
                } else {
                    let icon = a.center(26.0, 26.0);
                    house(ui.p, &c, icon);
                    door(ui.p, &c, doorway(icon));
                }
                if st.unread() > 0 {
                    ui.p.circle(a.cx(), a.bottom() - 8.0, 3.0, c.warn);
                }
            }
        }
        Island::Notifications => {
            let n = st.unread();
            let col = if st.cfg.alerts.do_not_disturb {
                c.dim
            } else if n > 0 {
                c.accent
            } else {
                c.text
            };
            ui.p.icon(g::BELL, a.center(22.0, 22.0), 15.0, col);
            if n > 0 && !st.cfg.alerts.do_not_disturb {
                ui.p.circle(a.cx() + 8.0, a.cy() - 7.0, 3.5, c.accent);
            }
        }
        Island::Cpu
        | Island::Memory
        | Island::Disk
        | Island::Network
        | Island::Ai
        | Island::ScreenTime
        | Island::Spaces
        | Island::Wallpaper
        | Island::SmooveDrop
        | Island::Camera
        | Island::PhoneMirror
        | Island::KeepAwake
        | Island::Shelf
        | Island::Vpn
        | Island::Fans => {
            if i == Island::KeepAwake {
                let col = if st.keep_awake { c.accent } else { c.dim };
                if let Some(left) = keep_awake_left_text(st) {
                    a.cut_top(6.0);
                    ui.p.icon(g::PLUG[st.keep_awake as usize], a.cut_top(18.0).center(16.0, 16.0), 15.0, col);
                    ui.center(&left, a.cut_top(16.0), 9.5, 600, col);
                } else {
                    ui.p.icon(g::PLUG[st.keep_awake as usize], a.center(18.0, 18.0), 15.0, col);
                }
                return;
            }
            if i == Island::SmooveDrop {
                let active_tr = st.lan_transfer.as_ref().filter(|t| t.status == smooth_core::lanshare::TransferStatus::Active);
                let ico_r = a.center(22.0, 22.0);
                ui.p.icon(g::DROP, ico_r, 15.5, if st.cfg.lan_share.enabled { c.accent } else { c.dim });
                if let Some(tr_s) = active_tr {
                    ui.p.ring(a.cx(), a.cy(), 16.0, 2.2, tr_s.fraction(), c.accent, c.track);
                } else if !st.lan_peers.is_empty() {
                    ui.p.circle(a.cx() + 10.0, a.cy() - 9.0, 3.0, c.good);
                }
                return;
            }
            let mem = st.stats.mem_used as f32 / st.stats.mem_total.max(1) as f32;
            let (glyph, label, col) = match i {
                Island::Cpu => (g::CPU, percent(st.stats.cpu), load_color(&c, st.stats.cpu)),
                Island::Memory => (g::MEMORY, percent(mem), load_color(&c, mem)),
                Island::Disk => {
                    let frac = st.stats.disks.first().map_or(0.0, |d| 1.0 - d.free as f32 / d.total.max(1) as f32);
                    (g::DISK, percent(frac), c.text)
                }
                Island::Network => (net_glyph(st), smooth_core::qos::format_live_rate(st.stats.down.max(st.stats.up), st.cfg.qos.unit), c.accent),
                Island::Ai => {
                    let pct = on_bar(st).next().map(|(_, w)| percent(st.cfg.ai.shown(w.used / 100.0))).unwrap_or_else(|| "AI".into());
                    (g::BOLT, pct, c.accent)
                }
                Island::ScreenTime => (g::CLOCK, span(st.screen.total(Date::of(st.now))), c.text),
                Island::Spaces => (g::SPACES, st.spaces.len().to_string(), c.text),
                Island::Fans => (g::DEGREES, st.fans.cpu().into_iter().chain(st.fans.gpu()).reduce(f32::max).map_or(String::new(), |t| format!("{t:.0}°")), c.text),
                Island::Vpn => (g::SHIELD, super::vpn::code(st), if st.vpn.connected(&st.cfg) { c.good } else { c.dim }),
                Island::Camera => (g::CAMERA, String::new(), if st.camera_frame.is_some() { c.accent } else { c.dim }),
                Island::PhoneMirror => {
                    let active = !st.adb_devices.is_empty() || st.wins.iter().any(|w| w.title.contains("Phone Mirroring"));
                    let badge = if st.adb_devices.len() > 1 { st.adb_devices.len().to_string() } else { String::new() };
                    (g::PHONE, badge, if active { c.accent } else { c.dim })
                }
                Island::Shelf => (g::FOLDER, if st.shelf.items.is_empty() { String::new() } else { st.shelf.items.len().to_string() }, if st.shelf.items.is_empty() { c.dim } else { c.accent }),
                _ => (g::PICTURE, String::new(), c.text),
            };
            if label.is_empty() {
                ui.p.icon(glyph, a.center(22.0, 22.0), 15.0, col);
            } else {
                a.cut_top(6.0);
                ui.p.icon(glyph, a.cut_top(18.0), 14.0, col);
                ui.center(&label, a.cut_top(16.0), 10.0, 600, c.dim);
            }
        }
    }
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Notifications => {
            if st.cfg.alerts.do_not_disturb {
                tr("Do not disturb").into()
            } else if st.unread() > 0 {
                st.unread().to_string()
            } else {
                tr("No notifications").into()
            }
        }
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| format!("{}: {} {}", d.letter, bytes(d.free), tr("free"))),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::Vpn => super::vpn::told(st),
        Island::Fans => crate::fans::told(st),
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        Island::Spaces if st.cfg.bar.stage.enabled && st.spaces.iter().any(|s| s.stage.is_none()) => tr("Opening a workspace will turn off StageFlow").into(),
        Island::SmooveDrop => {
            if let Some(tr_s) = st.lan_transfer.as_ref().filter(|t| t.status == smooth_core::lanshare::TransferStatus::Active) {
                format!("{} {}%", tr_s.peer_alias, (tr_s.fraction() * 100.0).round() as u32)
            } else if !st.lan_peers.is_empty() {
                format!("{} {}", st.lan_peers.len(), tr("nearby"))
            } else {
                String::new()
            }
        }
        Island::KeepAwake => {
            if st.keep_awake {
                tr("On").into()
            } else {
                tr("Off").into()
            }
        }
        Island::PhoneMirror => {
            if st.adb_devices.is_empty() {
                String::new()
            } else {
                st.adb_devices[0].model.clone()
            }
        }
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island, on: isize) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.pill_toast()?;
                (format!("{}: {}. {}", t.note.app, t.note.title, t.note.body), Act::ToastOpen(t.seq))
            }
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} · {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            Pill::Shutdown => (tr("Shuts down in {}").replace("{}", &super::shutdown::left(st.shutdown.as_ref()?)), Act::Toggle(What::Shutdown)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Notifications => Some((tr("Notifications").to_string(), Act::Toggle(What::Notifications))),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::ScreenTime => w("Screen time"),
        Island::Spaces => w("Workspaces"),
        Island::Wallpaper => w("Wallpaper"),
        Island::SmooveDrop => Some(("SmooveDrop".into(), Act::Toggle(What::Widget(Island::SmooveDrop)))),
        Island::Camera => w("Camera Mirror"),
        Island::PhoneMirror => Some((tr("Phone Mirroring").into(), Act::PhoneQuickLaunch)),
        Island::KeepAwake => w("Keep awake"),
        Island::Vpn => w("VPN"),
        Island::Fans => w("Temperatures and fans"),
        Island::Shelf => w("File Shelf"),
        Island::Folders if st.folders.is_empty() => Some((tr("App folders").to_string(), Act::Open(What::Folders))),
        Island::Folders => only_folder(st, on).map(|f| (folder_name(f).to_string(), Act::Toggle(What::FolderMenu(f.id)))),
        Island::Status | Island::Apps => None,
    }
}
/// The folder on the bar, if there is just one. Then the whole island stands for it.
pub fn only_folder(st: &State, on: isize) -> Option<&smooth_core::folders::Folder> {
    let mut all = smooth_core::folders::inside(&st.folders, 0);
    all.next().filter(|_| all.next().is_none() && st.face(on).order.contains(&Island::Folders))
}
fn folder_name(f: &smooth_core::folders::Folder) -> &str {
    if f.name.trim().is_empty() {
        tr("Folder")
    } else {
        &f.name
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// A disk is there to be filled: only little room that is left is worth a warning, and a tenth of a large
/// one is not little.
pub fn disk_color(c: &Palette, d: &smooth_platform::stats::Disk) -> Color {
    const GB: u64 = 1 << 30;
    let left = d.free as f64 / d.total.max(1) as f64;
    if left < 0.10 && d.free < 10 * GB {
        c.bad
    } else if left < 0.15 && d.free < 30 * GB {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

fn gauge(f: &mut Flow, v: f32, col: Color, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, col, c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Folders => return folders(f, st),
        Island::Notifications => {
            let dnd = st.cfg.alerts.do_not_disturb;
            let n = st.unread();
            if n == 0 {
                f.x = (f.h - 20.0) / 2.0;
                f.add(20.0, |ui, r| ui.p.icon(if dnd { g::MOON } else { g::BELL }, r, 15.0, if dnd { c.accent } else { c.dim }));
                f.x += (f.h - 20.0) / 2.0;
                return;
            }
            f.gap(13.0);
            f.icon(if dnd { g::MOON } else { g::BELL }, 15.0, if dnd { c.dim } else { c.accent });
            f.gap(6.0);
            f.text(&n.to_string(), 13.0, 600, if dnd { c.dim } else { c.text });
            f.gap(14.0);
            return;
        }
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, menu: Menu, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(menu));
                    s.detail = detail;
                }
            };
            if st.cfg.weather.show_on_bar {
                if let Some(w) = &st.weather {
                    chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), Menu::Weather, &mut |f| {
                        f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                        f.gap(5.0);
                        f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                    });
                }
            }
            if let Some(active) = smooth_core::kbd::active(&st.kbd_layouts, st.kbd_current) {
                let code = smooth_core::kbd::short_code(&active.tag);
                let full = smooth_core::kbd::list_label(active, &st.kbd_layouts);
                chunk(f, tr("Keyboard language"), full, Act::Open(What::Menu(Menu::Keyboard)), Menu::Keyboard, &mut |f| {
                    f.text(&code, 12.5, 600, c.text);
                });
            }
            let pinned = pinned_tray_indices(st);
            let has_pinned = !pinned.is_empty();
            for idx in pinned.into_iter().take(12) {
                f.add(28.0, |ui, r| {
                    let t = &st.tray[idx];
                    let pin_key = format!("tray:{}", t.pin_key());
                    let name = if t.tip.is_empty() { tr("App in the background").to_string() } else { t.tip.replace(['\r', '\n'], " ") };
                    let q = r.center(26.0, 30.0);
                    let s = ui.spot(q, &name, 10.0, Act::Tray(idx));
                    s.alt = Act::TrayMenu(idx);
                    s.drag = Some(pin_key.clone());
                    s.pic = Some(pin_key.clone());
                    if !st.cfg.bar.icon_hover {
                        s.glow = None;
                    }
                    s.tip = Some(format!("{name} · {}", tr("Drag off or Shift+right-click to unpin")));
                    let draw = match st.icon(&format!("tray:{idx}")) {
                        Some(b) => Drawn::Icon(b, 1.0),
                        None => Drawn::Glyph(g::APPS, 14.0, c.dim),
                    };
                    ui.out.sprites.push(Sprite { key: pin_key, r: q.center(16.0, 16.0), draw, magnify: false });
                });
            }
            if has_pinned {
                f.gap(2.0);
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), Menu::Quick, &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                if st.vpn.connected(&st.cfg) {
                    f.icon(g::SHIELD, 13.0, c.accent);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                f.gap(8.0);
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(6.0);
                    f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            let (label, target) = if st.cfg.general.clock_calendar { (tr("Calendar"), What::Calendar) } else { (tr("Home"), What::Home) };
            chunk(f, label, now, Act::Toggle(target), Menu::Clock, &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                let (time, widest) = if st.cfg.general.seconds { (clock_seconds(st.now, st.h24()), clock_seconds(20 * 3600, st.h24())) } else { (st.clock(minutes(st.now)), st.clock(20 * 60)) };
                f.sized(&time, &widest, 13.5, 600, c.text);
            });
            if let Some(s) = f.ui.as_mut().and_then(|ui| ui.out.spots.last_mut()).filter(|_| !st.places.is_empty()) {
                let there = st.elsewhere().into_iter().map(|(n, t)| format!("{n} {t}")).collect::<Vec<_>>().join("  ·  ");
                s.detail = format!("{}, {there}", s.detail);
                s.tip = Some(there);
            }
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, load_color(&c, v), g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
            gauge(f, v, disk_color(&c, &d), g::DISK);
            f.gap(8.0);
            f.text(&bytes(d.free), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("free"), 12.5, 400, c.dim);
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.sized(&smooth_core::qos::format_live_rate(v, st.cfg.qos.unit), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // Crisp side-by-side rings for every enabled provider on the bar (Claude, Antigravity/Gemini, Codex, custom) —
                // never capped at 2–3 unreadable concentric dots!
                f.gap(2.0);
                for (_, w) in on_bar(st) {
                    let v = w.used / 100.0;
                    if any {
                        f.gap(6.0);
                    }
                    any = true;
                    f.add(18.0, |ui, r| {
                        ui.p.ring(r.cx(), r.cy(), 7.5, 2.6, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.accent.mix(c.dim, 0.35) }, load_track(&c, v));
                    });
                }
                f.gap(12.0);
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Fans => {
            f.icon(g::DEGREES, 15.0, c.dim);
            let outer = st.fans.now.of(smooth_core::fans::Chip::Outer).filter(|_| st.fans.cpu().is_none());
            let all = [("CPU", st.fans.cpu()), ("SoC", outer), ("GPU", st.fans.gpu())];
            for (name, t) in all.into_iter().filter_map(|(n, t)| Some((n, t?))) {
                f.gap(8.0);
                f.text(name, 11.0, 500, c.dim);
                f.gap(4.0);
                f.sized(&format!("{t:.0}°"), "88°", 13.0, 600, if t >= 85.0 { c.bad } else { c.text });
            }
        }
        Island::Vpn => {
            let on = st.vpn.connected(&st.cfg);
            f.add(18.0, move |ui, r| {
                let c = ui.c;
                ui.p.icon(g::SHIELD, r, 15.0, if on { c.text } else { c.dim });
                ui.p.circle(r.right() - 2.5, r.cy() + 6.0, 3.0, if on { c.good } else { c.faint });
            });
            let label = if st.vpn.busy { "…".to_string() } else { super::vpn::code(st) };
            if !label.is_empty() {
                f.gap(6.0);
                f.text(&label, 13.0, 600, c.text);
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Spaces => {
            let label = if let Some((bid, done, total)) = st.space_bringing {
                let name = st.spaces.iter().find(|s| s.id == bid).map_or(tr("Workspaces"), |s| &s.name);
                format!("{name} {done}/{total}")
            } else {
                st.spaces.iter().find(|s| Some(s.id) == st.space_now).map_or(tr("Workspaces"), |s| &s.name).to_string()
            };
            f.icon(g::SPACES, 15.0, if st.space_bringing.is_some() { c.accent } else { c.dim });
            f.gap(8.0);
            let w = f.sh.measure(&label, 13.0, 600, None).0.min(160.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&label, r, 13.0, 600, c.text));
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                // Its corners run along those of the pill around it.
                let (k, outer) = (st.cfg.look.corners.max(0.01), super::radius(st, &What::Island(Island::Wallpaper), r.h));
                let r = r.inset(0.0, 5.0);
                let round = ((outer - 5.0) / k).clamp(0.0, r.h / 2.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, round, 1.0),
                    None => ui.p.fill(r, round, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        Island::SmooveDrop => {
            f.x = 0.0;
            f.gap(11.0);
            let active_tr = st.lan_transfer.as_ref().filter(|t| t.status == smooth_core::lanshare::TransferStatus::Active);
            f.add(20.0, |ui, r| {
                ui.p.icon(g::DROP, r.center(18.0, 18.0), 15.5, if st.cfg.lan_share.enabled { c.accent } else { c.dim });
            });
            if let Some(tr_s) = active_tr {
                f.gap(6.0);
                f.text(&format!("{}%", (tr_s.fraction() * 100.0).round() as u32), 12.5, 600, c.accent);
            } else if !st.lan_peers.is_empty() {
                f.gap(6.0);
                f.text(&st.lan_peers.len().to_string(), 12.5, 600, c.good);
            }
            f.gap(11.0);
            return;
        }
        Island::Camera => {
            f.x = 0.0;
            f.gap(11.0);
            f.icon(g::CAMERA, 15.0, if st.camera_frame.is_some() { c.accent } else { c.dim });
            f.gap(11.0);
            return;
        }
        Island::PhoneMirror => {
            let active = !st.adb_devices.is_empty() || st.wins.iter().any(|w| w.title.contains("Phone Mirroring"));
            f.x = 0.0;
            f.gap(11.0);
            f.icon(g::PHONE, 15.0, if active { c.accent } else { c.dim });
            if st.adb_devices.len() > 1 {
                f.gap(6.0);
                f.text(&st.adb_devices.len().to_string(), 12.5, 600, c.accent);
            }
            f.gap(11.0);
            return;
        }
        Island::KeepAwake => {
            let col = if st.keep_awake { c.accent } else { c.dim };
            f.x = 0.0;
            f.gap(11.0);
            f.add(18.0, |ui, r| ui.p.icon(g::PLUG[st.keep_awake as usize], r.center(17.0, 17.0), 15.0, col));
            if let Some(left) = keep_awake_left_text(st) {
                f.gap(6.0);
                f.text(&left, 12.0, 600, col);
            } else if st.keep_awake {
                f.gap(6.0);
                f.text(tr("Awake"), 12.0, 600, col);
            }
            f.gap(11.0);
            return;
        }
        Island::Shelf => {
            let has = !st.shelf.items.is_empty();
            f.x = 0.0;
            f.gap(11.0);
            f.icon(g::FOLDER, 15.0, if has { c.accent } else { c.dim });
            if has {
                f.gap(6.0);
                f.text(&st.shelf.items.len().to_string(), 12.5, 600, c.accent);
            }
            f.gap(11.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}

fn folders(f: &mut Flow, st: &State) {
    let c = f.c;
    if st.folders.is_empty() {
        f.add(38.0, |ui, r| {
            ui.p.icon(g::FOLDER, r.center(34.0, 32.0), 15.0, c.dim);
        });
        return;
    }
    let alone = only_folder(st, f.on).is_some();
    f.gap(5.0);
    for (idx, folder) in smooth_core::folders::inside(&st.folders, 0).enumerate() {
        if idx > 0 {
            f.gap(3.0);
        }
        let (weight, fg, icon_fg) = (400, c.dim.mix(c.text, 0.72), c.dim.mix(c.text, 0.55));
        let label = folder_name(folder);
        let text_w = f.sh.measure(label, 13.0, weight, None).0.min(120.0).ceil() + 1.0;
        let pill_w = match folder.view {
            smooth_core::folders::FolderView::Icon => 34.0,
            smooth_core::folders::FolderView::Label => 12.0 + text_w + 12.0,
            smooth_core::folders::FolderView::Both => 10.0 + 16.0 + 6.0 + text_w + 11.0,
        };
        f.add(pill_w, |ui, r| {
            let pill_r = rect(r.x, (r.h - 32.0) / 2.0, r.w, 32.0);
            if !alone {
                let s = ui.spot(pill_r, label, 11.0, Act::Toggle(What::FolderMenu(folder.id)));
                s.alt = Act::Open(What::Menu(Menu::Folder(folder.id)));
                if !st.cfg.bar.icon_hover {
                    s.glow = None;
                }
            }
            match folder.view {
                smooth_core::folders::FolderView::Icon => match icon_for_folder(&folder.icon) {
                    IconRef::Glyph(gl) => ui.p.icon(gl, pill_r, 15.0, icon_fg),
                    other => ui.picture(&other, pill_r.center(18.0, 18.0)),
                },
                smooth_core::folders::FolderView::Label => {
                    ui.center(label, pill_r.inset(10.0, 0.0), 13.0, weight, fg);
                }
                smooth_core::folders::FolderView::Both => {
                    let mut inner = pill_r.inset(10.0, 0.0);
                    let icon_box = inner.cut_left(16.0).center(16.0, 16.0);
                    match icon_for_folder(&folder.icon) {
                        IconRef::Glyph(gl) => ui.p.icon(gl, icon_box, 14.0, icon_fg),
                        other => ui.picture(&other, icon_box),
                    }
                    inner.cut_left(6.0);
                    ui.text(label, inner, 13.0, weight, fg);
                }
            }
        });
    }
    f.gap(5.0);
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let (c, slot) = (f.c, f.slot);
    f.gap(5.0);
    f.add(slot, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(ICON, ICON).offset(0.0, -1.0), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Home));
        s.pic = Some(START.into());
        if !st.cfg.bar.icon_hover {
            s.glow = None;
        }
    });
    let (dock, plain) = (st.dock_on(ctx.monitor), st.cfg.bar.launcher);
    if dock.is_empty() && plain {
        f.add(slot, |ui, r| {
            let s = ui.icon_button(r.center(36.0, 32.0), g::ADD, tr("Choose apps"), Act::Open(What::BarApps));
            s.tip = Some(tr("Choose apps").into());
        });
    }
    let n = dock.len().min(ctx.apps);
    for t in &dock[..n] {
        f.add(slot, |ui, r| {
            let name = st.app_name(&t.id);
            let wins_here = st.windows_on(&t.id, ctx.monitor);
            let count =
                if st.monitor_count <= 1 || !st.cfg.bar.all_screens || ctx.monitor == 0 || st.cfg.bar.apps_on == smooth_core::config::AppsOn::Everywhere { t.windows.len() } else { wins_here.len() };
            let on = if st.monitor_count <= 1 || !st.cfg.bar.all_screens || ctx.monitor == 0 || st.cfg.bar.apps_on == smooth_core::config::AppsOn::Everywhere {
                t.windows.contains(&st.active)
            } else {
                wins_here.iter().any(|w| w.hwnd == st.active)
            };
            let alert = st.alert(t);
            let open = if count == 0 { String::new() } else { format!(", {}", plural(count as u64, "window", "windows", ["fenêtre", "fenêtres"])) };
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            if !st.cfg.bar.icon_hover {
                s.glow = None;
            }
            let icon = rect(r.cx() - ICON / 2.0, r.cy() - ICON / 2.0 - 1.0, ICON, ICON);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            let (progress, draw) = marked(ui, t, draw);
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if count > 0 && !plain {
                let w = if on {
                    16.0
                } else if count > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                under_icon(ui, &t.id, (r.cx(), r.bottom() - 6.0), 26.0, w, col, progress);
            }
        });
    }
    if n < dock.len() {
        f.add(slot, |ui, r| {
            let alert = !plain && dock[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            let s = ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
            if !st.cfg.bar.icon_hover {
                s.glow = None;
            }
        });
    }
    if pill_in_apps(st, ctx.monitor) {
        inline_pill(f, st);
    }
    f.gap(5.0);
}

/// The icon with the small picture its program puts on it. Its words go to the spot made last, which is that of the app.
pub fn marked(ui: &mut Ui, t: &smooth_core::tasks::Task, draw: Drawn) -> (Progress, Drawn) {
    let (progress, badge, words) = ui.st.mark(t);
    if let Some(s) = ui.out.spots.last_mut().filter(|_| !words.is_empty()) {
        s.detail = words;
    }
    (progress, badge.map_or(draw.clone(), |b| Drawn::Badged(Box::new(draw), b)))
}
/// The mark of a running app. While it is busy with something, the mark grows into a line that fills.
pub fn under_icon(ui: &mut Ui, id: &str, (x, y): (f32, f32), wide: f32, w: f32, col: Color, p: Progress) {
    let c = ui.c;
    let (from, w, col) = match p {
        Progress::None => (x - w / 2.0, w, col),
        // No beginning and no end.
        Progress::Unknown => (x - wide * 0.2, wide * 0.4, c.accent),
        Progress::Normal(v) => (x - wide / 2.0, (wide * v).max(3.4), c.accent),
        Progress::Paused(v) => (x - wide / 2.0, (wide * v).max(3.4), c.warn),
        Progress::Error(v) => (x - wide / 2.0, (wide * v).max(3.4), c.bad),
    };
    ui.out.sprites.push(Sprite { key: format!("dot:{id}"), r: rect(from, y, w, 3.4), draw: Drawn::Dot(col), magnify: false });
    if p != Progress::None {
        // After the line, because the later one lies below.
        ui.out.sprites.push(Sprite { key: format!("track:{id}"), r: rect(x - wide / 2.0, y, wide, 3.4), draw: Drawn::Dot(c.track), magnify: false });
    }
}

/// What the pill would show, inside the apps, when there is no pill.
fn inline_pill(f: &mut Flow, st: &State) {
    let c = f.c;
    f.gap(4.0);
    f.add(1.0, |ui, r| ui.p.fill(rect(r.x, r.cy() - 10.0, 1.0, 20.0), 0.5, c.line));
    f.gap(4.0);
    let start_x = f.x;
    let mut cover = None;
    match st.pill() {
        Pill::Idle => {
            f.add(34.0, |ui, r| {
                ui.p.circle(r.cx(), r.cy(), 4.0, c.accent);
            });
        }
        Pill::Media => {
            if let Some(t) = &st.track {
                f.gap(4.0);
                cover = Some(f.x);
                f.add(24.0, |ui, r| {
                    let r = r.center(24.0, 24.0);
                    match &st.cover {
                        Some(k) => ui.p.image(&k.1, r, 7.0, 1.0),
                        None => ui.picture(&IconRef::App(t.app.clone()), r),
                    }
                });
                f.gap(8.0);
                let w = f.sh.measure(&t.title, 12.5, 600, None).0.clamp(48.0, 150.0).ceil() + 2.0;
                f.add(w, |ui, r| {
                    let full = ui.p.measure(&t.title, 12.5, 600);
                    let style = Ui::style(12.5, 600, c.text, Align::Left);
                    if full > r.w && st.cfg.look.marquee && st.animations() {
                        ui.out.marquee = Some((r, t.title.clone(), style));
                    } else {
                        ui.p.text(&t.title, r, style);
                    }
                });
                f.gap(8.0);
                f.add(22.0, |ui, r| ui.out.wave = Some((r.center(22.0, 16.0), music_color(st))));
                f.gap(8.0);
            }
        }
        Pill::Lock => {
            if let Some((caps, on, _)) = st.lock_pill {
                let name = if caps { tr("Caps Lock") } else { tr("Num Lock") };
                let state = if on { tr("On") } else { tr("Off") };
                f.gap(8.0);
                f.icon(g::LOCK, 13.5, if on { c.accent } else { c.dim });
                f.gap(7.0);
                f.text(name, 12.5, 600, c.text);
                f.gap(6.0);
                f.text(state, 12.0, 600, if on { c.accent } else { c.dim });
                f.gap(8.0);
            }
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume.clamp(0.0, 1.0) };
            f.gap(8.0);
            f.icon(volume_glyph(st), 15.0, c.text);
            f.gap(8.0);
            f.add(84.0, |ui, r| {
                let b = rect(r.x, r.cy() - 2.5, r.w, 5.0);
                ui.level("volume", b, rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 5.0 } else { 0.0 }), b.h), c.accent, None, false);
            });
            f.gap(8.0);
            f.sized(&percent(v), "100%", 12.5, 600, c.text);
            f.gap(8.0);
        }
        Pill::Timer => {
            if let Some(t) = &st.timer {
                let left = t.left().as_secs_f32();
                f.gap(6.0);
                f.add(22.0, |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 9.5, 2.4, left / t.total.max(1) as f32, c.accent, c.track);
                    ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 9.5, c.dim);
                });
                f.gap(7.0);
                f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 13.0, 600, c.text);
                f.gap(8.0);
            }
        }
        Pill::Shutdown => {
            if let Some(s) = &st.shutdown {
                f.gap(6.0);
                f.add(22.0, |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 9.5, 2.4, s.left().as_secs_f32() / s.total.max(1) as f32, c.accent, c.track);
                    ui.p.icon(g::POWER, r, 9.0, c.dim);
                });
                f.gap(7.0);
                f.sized(&super::shutdown::left(s), if s.close() { "4:59" } else { "" }, 13.0, 600, c.text);
                f.gap(8.0);
            }
        }
        Pill::Code => {
            if let Some(k) = &st.code {
                f.gap(8.0);
                f.icon(g::KEY, 13.0, c.dim);
                f.gap(7.0);
                f.text(&spaced(&k.digits), 14.0, 600, c.text);
                f.gap(7.0);
                f.icon(if k.copied { g::CHECK } else { g::COPY }, 13.0, if k.copied { c.good } else { c.dim });
                f.gap(8.0);
            }
        }
        Pill::Shot => {
            if let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st, f.on)?))) {
                f.gap(4.0);
                f.add(place.w, |ui, r| {
                    let r = r.center(place.w, place.h);
                    match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                        Some(b) if !shot.away => {
                            ui.p.image(&b, r, 8.0, 1.0);
                            ui.p.stroke(r, 8.0, 1.0, c.line);
                        }
                        _ => ui.p.fill(r, 8.0, c.track),
                    }
                });
                f.gap(8.0);
                f.text(tr("Screenshot"), 12.5, 600, c.text);
                f.gap(8.0);
            }
        }
        Pill::Toast => {
            if let Some(Toast { note: n, to, .. }) = st.pill_toast() {
                f.gap(6.0);
                match to {
                    To::Clip(p) => f.add(40.0, |ui, r| ui.film(p, r.center(40.0, 23.0), 6.0)),
                    _ => f.add(24.0, |ui, r| ui.sender(n, r.center(24.0, 24.0))),
                }
                f.gap(8.0);
                let title = if n.title.is_empty() { &n.app } else { &n.title };
                let w = f.sh.measure(title, 12.5, 600, None).0.clamp(60.0, 170.0).ceil() + 2.0;
                f.add(w, |ui, r| ui.text(title, r, 12.5, 600, c.text));
                f.gap(8.0);
            }
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(8.0);
            f.icon(g::CALENDAR, 14.0, c.accent);
            f.gap(7.0);
            let w = f.sh.measure(&e.title, 12.5, 600, None).0.min(130.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 12.5, 600, c.text));
            f.gap(6.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.0, 400, c.dim);
            f.gap(8.0);
        }
    }
    let end_x = f.x;
    if let (Some(ui), Some((label, act))) = (&mut f.ui, whole(st, Island::Pill, f.on)) {
        let r = rect(start_x, 3.0, (end_x - start_x).max(28.0), f.h - 6.0);
        let s = ui.spot(r, &label, (r.h / 2.0).min(14.0), act);
        s.alt = Act::Open(What::Menu(super::menu::main_pill(st)));
        s.take = st.shot.map(|s| Take::Kept(s.id)).filter(|_| st.pill() == Pill::Shot);
        // Over the big one, so it comes after it.
        if let Some(x) = cover {
            player(ui, rect(x, 0.0, 24.0, f.h).center(28.0, 28.0));
        }
    }
    fold_away(f, st, 0.0);
}

/// The cover, or the icon of the player: it leads to the app that plays.
fn player(ui: &mut Ui, r: Rect) {
    if let Some(t) = &ui.st.track {
        let label = tr("Open {}").replace("{}", &ui.st.media_name(&t.app));
        ui.spot(r, &label, 9.0, Act::Player).glow = None;
    }
}

pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State, on: isize) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let s = if pill_in_apps(st, on) { 0.82 } else { st.face(on).pill_size };
    let sh = (SHOT_H * s).round();
    let w = (sh * p.w as f32 / p.h.max(1) as f32).clamp(sh, (64.0 * s).round()).round();
    Some(rect(SHOT_GAP, ((pill_h(st, on) - sh) / 2.0).round(), w, sh))
}

fn pill(f: &mut Flow, st: &State) {
    // When SmooveDrop has an active transfer and progress is routed to the Pill, show live progress cleanly inside the Main Pill!
    if st.cfg.lan_share.progress.show_in_pill() {
        if let Some(tr_s) = st.lan_transfer.as_ref().filter(|t| t.status == smooth_core::lanshare::TransferStatus::Active) {
            let c = f.c;
            let frac = tr_s.fraction();
            f.gap(12.0);
            f.add(20.0, |ui, r| {
                ui.p.icon(g::DROP, r.center(18.0, 18.0), 15.5, c.accent);
            });
            f.gap(7.0);
            f.text(&format!("{} {}%", tr_s.peer_alias, (frac * 100.0).round() as u32), 12.5, 600, c.text);
            f.gap(8.0);
            f.add(44.0, |ui, r| {
                let b = rect(r.x, r.cy() - 2.5, r.w, 5.0);
                ui.p.fill(b, 2.5, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * frac).max(5.0), b.h), 2.5, c.accent);
            });
            f.gap(12.0);
            fold_away(f, st, 8.0);
            return;
        }
    }
    face(f, st);
    // What only looks in for a moment has no use for it.
    if !matches!(st.pill(), Pill::Toast | Pill::Shot | Pill::Code | Pill::Volume | Pill::Lock) {
        fold_away(f, st, 8.0);
    }
}
/// The small arrow that folds a floating bar.
fn fold_away(f: &mut Flow, st: &State, back: f32) {
    if !st.floating(f.on) || st.face(f.on).folded {
        return;
    }
    // The end of the pill has room to spare.
    f.x -= back;
    f.add(24.0, |ui, r| {
        let glyph = match ui.st.face(ui.ctx.monitor).edge {
            smooth_core::config::Edge::Bottom => g::DOWN,
            smooth_core::config::Edge::Top => g::UP,
            smooth_core::config::Edge::Left => g::LEFT,
            smooth_core::config::Edge::Right => g::RIGHT,
        };
        ui.p.icon(glyph, r, 10.0, ui.c.dim);
        let s = ui.spot(r.center(24.0, 28.0), tr("Hide the bar"), 9.0, Act::Fold);
        s.tip = Some(tr("Hide the bar").into());
        s.alt = Act::Open(What::Menu(super::menu::main_pill(st)));
    });
    f.gap(back);
}
/// The one button that is left of a folded bar.
pub fn folded(ui: &mut Ui) {
    let a = ui.p.area();
    house(ui.p, &ui.c, a.center(a.h * 0.58, a.h * 0.58));
    door(ui.p, &ui.c, doorway(a.center(a.h * 0.58, a.h * 0.58)));
    let round = super::radius(ui.st, &What::Folded, a.h);
    let s = ui.spot(a, tr("Show the bar"), 0.0, Act::Fold);
    s.glow = Some(round);
    s.alt = Act::Open(What::Menu(Menu::Folded));
}
fn face(f: &mut Flow, st: &State) {
    let c = f.c;
    let s = st.face(f.on).pill_size;
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add((8.0 * s).round(), |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5 * s, c.accent));
            f.gap((9.0 * s).round());
            let hello = greeting(st);
            let w = f.elastic(f.sh.measure(&hello, 13.5 * s, 600, None).0.ceil() + 1.0, false);
            f.add(w, |ui, r| ui.text(&hello, r, 13.5 * s, 600, c.text));
            f.gap(20.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            let art = (30.0 * s).round();
            f.gap((8.0 * s).round());
            f.add(art, |ui, r| {
                let r = r.center(art, art);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, (9.0 * s).round(), 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
                player(ui, r);
            });
            f.gap((10.0 * s).round());
            let w = f.sh.measure(&t.title, 13.0 * s, 600, None).0.max(f.sh.measure(&t.artist, 11.5 * s, 400, None).0).ceil() + 2.0;
            let shown = f.elastic(w.clamp(60.0, 210.0), true);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0 * s, 600);
                let (th, sh) = (18.0 * s, 16.0 * s);
                let top = r.cy() - (th + sh) / 2.0;
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, top, r.w, th), Some(rect(r.x, top + th, r.w, sh))) };
                let style = Ui::style(13.0 * s, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.animations() {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5 * s, 400, c.dim);
                }
            });
            f.gap((14.0 * s).round());
            let (ww, wh) = ((26.0 * s).round(), (20.0 * s).round());
            f.add(ww, |ui, r| ui.out.wave = Some((r.center(ww, wh), music_color(st))));
            f.gap((16.0 * s).round());
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap((10.0 * s).round());
            f.add((28.0 * s).round(), |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0 * s, 3.0 * s, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0 * s, c.dim);
            });
            f.gap((10.0 * s).round());
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0 * s, 600, c.text);
            f.gap((8.0 * s).round());
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5 * s,
                400,
                c.dim,
            );
            f.gap((10.0 * s).round());
            let btn = (30.0 * s).round();
            f.add(btn, |ui, r| {
                let r = r.center(btn, btn);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap((8.0 * s).round());
        }
        Pill::Shutdown => {
            let Some(t) = &st.shutdown else { return };
            f.gap((10.0 * s).round());
            f.add((28.0 * s).round(), |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0 * s, 3.0 * s, t.left().as_secs_f32() / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(g::POWER, r, 10.5 * s, c.dim);
            });
            f.gap((10.0 * s).round());
            f.sized(&super::shutdown::left(t), if t.close() { "4:59" } else { "" }, 15.0 * s, 600, c.text);
            f.gap((8.0 * s).round());
            f.text(tr("until shutdown"), 12.5 * s, 400, c.dim);
            f.gap((16.0 * s).round());
        }
        Pill::Toast => {
            let Some(t) = st.pill_toast() else { return };
            let Toast { seq, note: n, .. } = t;
            let clip = if let To::Clip(p) = &t.to { Some(p) } else { None };
            let ico = (if clip.is_some() { 60.0 } else { 32.0 } * s).round();
            f.gap((16.0 * s).round());
            f.add(ico, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if clip.is_some() => ui.film(clip.map_or("", |p| p), r.center(r.w, (34.0 * s).round()), 8.0 * s),
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center((34.0 * s).round(), (34.0 * s).round())),
                Some(picked) => ui.p.fill(r.center((30.0 * s).round(), (30.0 * s).round()), (9.0 * s).round(), picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center((26.0 * s).round(), (26.0 * s).round())),
                None => ui.p.icon(g::BELL, r, 20.0 * s, c.dim),
            });
            f.gap((13.0 * s).round());
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5 * s, 600, None).0.max(f.sh.measure(&body, 12.5 * s, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            let w = f.elastic(w, true);
            f.add(w, |ui, r| {
                let (th, sh) = (20.0 * s, 18.0 * s);
                let top = r.cy() - (th + sh) / 2.0;
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, top, r.w, th), 13.5 * s, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, top + th, r.w, sh), 12.5 * s, 400, c.dim);
            });
            f.gap((8.0 * s).round());
            let btn = (30.0 * s).round();
            if let Some((label, act)) = st.answers(t).into_iter().next() {
                let doing = st.progress(t);
                let w = f.sh.measure(label, 13.0, 600, None).0.ceil() + 28.0;
                f.add(w, |ui, r| {
                    let r = r.center(w, btn);
                    match doing {
                        Some((v, _)) => ui.progress(r, v, &percent(v)),
                        None => drop(ui.button(r, None, label, Kind::Primary, act)),
                    }
                });
                f.gap((6.0 * s).round());
            }
            f.add(btn, |ui, r| {
                ui.icon_button(r.center((28.0 * s).round(), (28.0 * s).round()), g::CLOSE, tr("Dismiss"), Act::ToastDismiss(*seq));
            });
            f.gap((12.0 * s).round());
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st, f.on)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap((11.0 * s).round());
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0 * s, 600, None).0.max(f.sh.measure(sub, 11.5 * s, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                let (th, sh) = (18.0 * s, 16.0 * s);
                let top = r.cy() - (th + sh) / 2.0;
                ui.text(title, rect(r.x, top, r.w, th), 13.0 * s, 600, c.text);
                ui.text(sub, rect(r.x, top + th, r.w, sh), 11.5 * s, 400, c.dim);
            });
            f.gap((20.0 * s).round());
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap((18.0 * s).round());
            f.icon(g::KEY, 14.0 * s, c.dim);
            f.gap((9.0 * s).round());
            f.text(&spaced(&k.digits), 16.0 * s, 600, c.text);
            f.gap((10.0 * s).round());
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0 * s, if k.copied { c.good } else { c.dim });
            f.gap((18.0 * s).round());
        }
        Pill::Lock => {
            let Some((caps, on, _)) = st.lock_pill else { return };
            let name = if caps { tr("Caps Lock") } else { tr("Num Lock") };
            let state = if on { tr("On") } else { tr("Off") };
            f.gap((16.0 * s).round());
            f.icon(g::LOCK, 15.0 * s, if on { c.accent } else { c.dim });
            f.gap((10.0 * s).round());
            f.text(name, 13.0 * s, 600, c.text);
            f.gap((8.0 * s).round());
            f.text(state, 12.5 * s, 600, if on { c.accent } else { c.dim });
            f.gap((16.0 * s).round());
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume.clamp(0.0, 1.0) };
            f.gap((16.0 * s).round());
            f.icon(volume_glyph(st), 16.0 * s, c.text);
            f.gap((12.0 * s).round());
            let bh = (6.0 * s).round().max(4.0);
            f.add(f.elastic(130.0, true), |ui, r| {
                let b = rect(r.x, r.cy() - bh / 2.0, r.w, bh);
                ui.level("volume", b, rect(b.x, b.y, (b.w * v).max(if v > 0.0 { bh } else { 0.0 }), b.h), c.accent, None, false);
            });
            f.gap((12.0 * s).round());
            f.sized(&percent(v), "100%", 13.0 * s, 600, c.text);
            f.gap((16.0 * s).round());
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap((16.0 * s).round());
            f.icon(g::CALENDAR, 15.0 * s, c.accent);
            f.gap((10.0 * s).round());
            let w = f.sh.measure(&e.title, 13.0 * s, 600, None).0.ceil() + 1.0;
            let w = f.elastic(if f.room.is_some() { w } else { w.min(210.0) }, false);
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0 * s, 600, c.text));
            f.gap((8.0 * s).round());
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5 * s, 400, c.dim);
            f.gap((18.0 * s).round());
        }
    }
}

/// Remaining formatted duration for a timed Keep Awake session (`MM:SS` or `1h05`).
pub fn keep_awake_left_text(st: &State) -> Option<String> {
    if !st.keep_awake {
        return None;
    }
    let until = st.keep_awake_until?;
    let secs = until.saturating_duration_since(std::time::Instant::now()).as_secs();
    if secs >= 3600 {
        Some(format!("{}h{:02}", secs / 3600, (secs % 3600) / 60))
    } else {
        Some(format!("{}:{:02}", secs / 60, secs % 60))
    }
}

/// Draining perimeter progress stroke around the Main Pill body for Shutdown or timed Keep Awake.
fn draw_pill_timer_border(ui: &mut Ui, a: Rect, round: f32) {
    let st = ui.st;
    let (frac, col) = if let Some(s) = &st.shutdown {
        let f = smooth_core::shelf::timer_ring_fraction(s.left().as_secs_f32(), s.total.max(1) as u64);
        (f, ui.c.warn)
    } else if let (true, Some(until)) = (st.keep_awake, st.keep_awake_until) {
        let left = until.saturating_duration_since(std::time::Instant::now()).as_secs_f32();
        let f = smooth_core::shelf::timer_ring_fraction(left, st.keep_awake_total.max(1));
        (f, ui.c.accent)
    } else {
        return;
    };
    if frac > 0.002 {
        ui.p.pill_progress(a.inset(1.25, 1.25), (round - 1.25).max(0.0), 2.5, frac, col, col.alpha(0.18));
    }
}

/// Indices of live visible tray icons pinned by the user, ordered by `cfg.bar.pinned_tray`.
pub fn pinned_tray_indices(st: &State) -> Vec<usize> {
    let mut out = Vec::new();
    for key in &st.cfg.bar.pinned_tray {
        if let Some(idx) = st.tray.iter().position(|t| !t.hidden && !t.of_windows() && t.image.is_some() && t.pin_key() == *key) {
            if !out.contains(&idx) {
                out.push(idx);
            }
        }
    }
    out
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_large_disk_may_be_nearly_full() {
        let c = smooth_core::color::Palette::new(true, smooth_core::color::rgb(0x336699), 0.7);
        let of = |free: u64, total: u64| super::disk_color(&c, &smooth_platform::stats::Disk { letter: 'C', label: String::new(), free: free << 30, total: total << 30 });
        assert_eq!((of(116, 931), of(120, 1862), of(200, 477)), (c.accent, c.accent, c.accent));
        assert_eq!((of(25, 238), of(6, 238), of(6, 32)), (c.warn, c.bad, c.accent));
    }
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
