//! The panel of the temperatures, with the fans right below them.
use super::bar::load_color;
use super::widgets::title_settings;
use crate::fans::{FanAct, Work};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{Color, Palette};
use smooth_core::config::Island;
use smooth_core::fans::{risk, Chip, Fan, Preset, Risk, HEAT};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const GAP: f32 = 10.0;
const FAN: f32 = 130.0;
const NOTE: f32 = 40.0;
const POINT: f32 = 34.0;

/// From calm to alarming.
fn color(c: &Palette, t: f32) -> Color {
    if t >= 85.0 {
        c.bad
    } else if t >= 70.0 {
        load_color(c, 0.9)
    } else {
        c.text
    }
}
fn outer_only(st: &State) -> bool {
    st.fans.cpu().is_none()
}
/// What is in the way of the fans, and the way out of it.
fn trouble(st: &State) -> Option<(&'static str, &'static str)> {
    if st.fans.left {
        return Some((tr("Your graphics card kept a fixed speed from the last time. Allow Smoove to give it back."), tr("Allow")));
    }
    if !st.cfg.fans.active() {
        return None;
    }
    let card = |r: &smooth_core::fans::Rule| r.id.starts_with("nv:") && r.preset != Preset::Auto;
    match st.fans.work {
        Work::On if st.fans.lost(&st.cfg) => Some((tr("LibreHardwareMonitor is gone, so nobody looks after the fans of the board. Start it again, or restart the PC."), "")),
        Work::On if st.fans.small && st.cfg.fans.rules.iter().any(card) => Some((tr("Your fan settings wait. Windows has to allow them once after each start."), tr("Allow"))),
        Work::Waits | Work::Off => Some((tr("Your fan settings wait. Windows has to allow them once after each start."), tr("Allow"))),
        Work::Refused => Some((tr("The fans did not take it, so they go back to automatic."), tr("Try again"))),
        Work::Stalled => Some((tr("A fan stood still at your speed, so all go back to automatic. Choose a higher one."), tr("Try again"))),
        _ => None,
    }
}
fn fan_height(st: &State, f: &Fan) -> f32 {
    let r = st.cfg.fans.rule(&f.id);
    let open = st.fans.open.as_ref() == Some(&f.id);
    if !f.obeys {
        return 84.0 + NOTE;
    }
    FAN + if risk(&r).is_some() { NOTE } else { 0.0 } + if open { 26.0 + 4.0 * POINT } else { 0.0 }
}
fn fans_height(st: &State) -> f32 {
    st.fans.now.fans.iter().map(|f| fan_height(st, f) + GAP).sum::<f32>()
}
pub fn height(st: &State) -> f32 {
    let mut h = 30.0 + 96.0 + GAP;
    if outer_only(st) {
        h += 62.0 + GAP;
    }
    if st.fans.ask.is_some() {
        return h + 196.0;
    }
    if trouble(st).is_some() {
        h += 62.0 + GAP;
    }
    (h + if st.fans.now.fans.is_empty() { 60.0 } else { fans_height(st) - GAP }).max(160.0)
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    title_settings(ui, &mut a, tr("Temperatures and fans"), "", Some((Page::Tools, "Temperatures and fans")));
    let r = a.cut_top(96.0);
    a.cut_top(GAP);
    let outer = st.fans.now.of(Chip::Outer);
    let cpu = if outer_only(st) && outer.is_some() { (tr("Outer processor"), outer) } else { (tr("Processor"), st.fans.cpu()) };
    for (k, (r, (name, t))) in r.columns(2, GAP).into_iter().zip([cpu, (tr("Graphics card"), st.fans.gpu())]).enumerate() {
        ui.card(r);
        ui.text(name, rect(r.x + 14.0, r.y + 10.0, r.w - 28.0, 18.0), 12.0, 400, c.dim);
        let label = t.map_or("?".into(), |t| format!("{t:.0} °C"));
        ui.text(&label, rect(r.x + 14.0, r.y + 28.0, r.w - 28.0, 28.0), 21.0, 600, t.map_or(c.dim, |t| color(&c, t)));
        let past: Vec<f32> = st.fans.past.iter().map(|p| if k == 0 { p.0 } else { p.1 }).map(|t| ((t - 25.0) / 75.0).clamp(0.0, 1.0)).collect();
        if t.is_some() && past.len() > 1 {
            ui.p.chart(rect(r.x + 14.0, r.y + 62.0, r.w - 28.0, 24.0), &past, 1.6, t.filter(|t| *t >= 70.0).map_or(c.accent, |t| color(&c, t)), true);
        }
    }
    if outer_only(st) {
        let r = a.cut_top(62.0);
        a.cut_top(GAP);
        ui.para(
            tr("Without a driver, only the outer part of the processor can be read. The cores can be much hotter. While LibreHardwareMonitor runs with its web server on, they show up here."),
            r.inset(4.0, 0.0),
            12.0,
            c.dim,
        );
    }
    if st.fans.ask.is_some() {
        return warning(ui, a);
    }
    if let Some((text, label)) = trouble(st) {
        let r = a.cut_top(62.0);
        a.cut_top(GAP);
        ui.card(r);
        let mut q = r.inset(14.0, 6.0);
        if !label.is_empty() {
            let w = ui.button_width(false, label);
            ui.button(q.cut_right(w).center(w, 32.0), None, label, Kind::Primary, Act::Fan(FanAct::Start));
            q.cut_right(10.0);
        }
        ui.para(text, q, 12.0, c.text);
    }
    if st.fans.now.fans.is_empty() {
        ui.center(tr("No fans can be read on this PC"), a.cut_top(50.0), 13.0, 400, c.dim);
    } else {
        ui.out.body = Some((a, fans_height(st) - GAP));
    }
}
/// Before anything is changed for the first time.
fn warning(ui: &mut Ui, a: Rect) {
    let c = ui.c;
    ui.p.fill(a, 16.0, c.bad.alpha(0.14));
    let mut q = a.inset(14.0, 12.0);
    let mut foot = q.cut_bottom(32.0);
    ui.text(tr("Please read this first"), q.cut_top(22.0), 14.0, 600, c.text);
    ui.para(
        tr("Fans that turn too slowly can make your PC overheat, slow down or break. Smoove asks for full speed when it gets too hot, and gives the fans back when it closes. If a fan stays slow after that, restart the PC. You change them at your own risk. Windows will ask for permission."),
        q,
        12.5,
        c.text,
    );
    let label = tr("I understand");
    let w = ui.button_width(false, label);
    ui.button(foot.cut_right(w), None, label, Kind::Normal, Act::Fan(FanAct::Accept));
    foot.cut_right(8.0);
    let label = tr("Leave it");
    let w = ui.button_width(false, label);
    ui.button(foot.cut_right(w), None, label, Kind::Primary, Act::Fan(FanAct::Decline));
}

fn name(p: Preset) -> &'static str {
    match p {
        Preset::Auto => "Auto",
        Preset::Silent => tr("Silent"),
        Preset::Balanced => tr("Medium"),
        Preset::Fast => tr("Fast"),
        Preset::Max => "Max",
        Preset::Manual => tr("By hand"),
        Preset::Curve => tr("Curve"),
    }
}
pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for f in &st.fans.now.fans {
        let r = a.cut_top(fan_height(st, f));
        a.cut_top(GAP);
        fan(ui, r, f);
    }
}
fn fan(ui: &mut Ui, r: Rect, f: &Fan) {
    let (st, c) = (ui.st, ui.c);
    let rule = st.cfg.fans.rule(&f.id);
    ui.card(r);
    let mut q = r.inset(14.0, 10.0);
    let mut head = q.cut_top(28.0);
    if f.obeys {
        let open = st.fans.open.as_ref() == Some(&f.id);
        ui.icon_button(head.cut_right(28.0).center(28.0, 28.0), if open { g::UP } else { g::EDIT }, tr("Draw a curve"), Act::Fan(FanAct::Curve(f.id.clone()))).tip = Some(tr("Draw a curve").into());
        head.cut_right(6.0);
    }
    let mut rpm = f.rpm.iter().map(u32::to_string).collect::<Vec<_>>().join(" · ") + " RPM";
    if st.cfg.fans.accepted && f.obeys && matches!(rule.preset, Preset::Manual | Preset::Curve) {
        rpm = format!("{} · {rpm}", name(rule.preset));
    }
    let w = ui.p.measure(&rpm, 12.0, 400).ceil() + 2.0;
    ui.right(&rpm, head.cut_right(w), 12.0, 400, c.dim);
    head.cut_right(8.0);
    ui.text(&f.name, head, 13.5, 600, c.text);
    q.cut_top(4.0);
    // The temperature that decides, the speed, and how much that is.
    let mut line = q.cut_top(28.0);
    let t = f.temp.map_or("?".into(), |t| format!("{t:.0} °C"));
    ui.text(&t, line.cut_left(50.0), 13.0, 600, f.temp.map_or(c.dim, |t| color(&c, t)));
    let now = if rule.preset == Preset::Manual && st.cfg.fans.accepted { Some(rule.percent.max(f.slowest())) } else { f.percent };
    ui.right(&now.map_or("?".into(), |p| format!("{p}%")), line.cut_right(46.0), 13.0, 600, c.text);
    line.cut_right(6.0);
    let v = now.unwrap_or_default() as f32 / 100.0;
    if f.obeys {
        ui.slider(line.center(line.w, 24.0), v, None, tr("Fan speed"), Slide::FanSpeed(f.key()));
    } else {
        let b = line.center(line.w, 8.0);
        ui.p.fill(b, 4.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(8.0), b.h), 4.0, c.dim);
        q.cut_top(6.0);
        ui.para(tr("Can only be read here. Use the program of its maker to change it."), q, 12.0, c.dim);
        return;
    }
    q.cut_top(8.0);
    let on = if st.cfg.fans.accepted { rule.preset } else { Preset::Auto };
    let all: Vec<_> = Preset::SHOWN.into_iter().map(|p| (name(p).to_string(), on == p, Act::Fan(FanAct::Preset(f.id.clone(), p)))).collect();
    ui.segments(q.cut_top(34.0), &all);
    if let Some(k) = risk(&rule).filter(|_| st.cfg.fans.accepted) {
        q.cut_top(6.0);
        let text = match k {
            Risk::Slow => tr("It stays this slow even when it gets warm. Only the emergency limit makes it faster."),
            Risk::Weak => tr("This is little air for a hot chip. At 80 °C, 70 % or more is safer."),
        };
        ui.para(text, q.cut_top(NOTE - 6.0), 12.0, c.bad);
    }
    if st.fans.open.as_ref() == Some(&f.id) {
        q.cut_top(8.0);
        let h = q.cut_top(18.0);
        let half = h.columns(2, 12.0);
        ui.text(tr("From this temperature"), half[0], 11.5, 400, c.dim);
        ui.text(tr("This speed"), half[1], 11.5, 400, c.dim);
        for (k, (t, p)) in rule.curve.into_iter().enumerate() {
            let both = q.cut_top(POINT).inset(0.0, 5.0).columns(2, 12.0);
            for (k2, mut b) in both.into_iter().enumerate() {
                let (v, label, slide, what) = if k2 == 0 {
                    ((t.saturating_sub(HEAT.0)) as f32 / (HEAT.1 - HEAT.0) as f32, format!("{t} °C"), Slide::CurveHeat(k as u8), tr("From this temperature"))
                } else {
                    (p as f32 / 100.0, format!("{p}%"), Slide::CurveSpeed(k as u8), tr("This speed"))
                };
                ui.right(&label, b.cut_right(44.0), 12.0, 600, c.text);
                b.cut_right(6.0);
                ui.slider(b.center(b.w, 22.0), v, None, what, slide);
            }
        }
    }
}
/// In the panel of the processor: how hot it is, and the way to the fans.
pub fn line(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    ui.card(r);
    ui.spot(r, tr("Temperatures and fans"), 14.0, Act::Open(What::Widget(Island::Fans))).detail = crate::fans::told(ui.st);
    let mut q = r.inset(12.0, 0.0);
    ui.p.icon(g::DEGREES, q.cut_left(20.0), 15.0, c.dim);
    q.cut_left(8.0);
    ui.p.icon(g::RIGHT, q.cut_right(16.0), 11.0, c.dim);
    ui.text(&crate::fans::told(ui.st), q, 12.5, 500, c.text);
}
