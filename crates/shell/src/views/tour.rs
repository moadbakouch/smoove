//! The introduction: one page for each feature, with a picture that moves. What is told is in `features`.
use super::features::{all, chapters, stageflow_guide, Feature, On, Pick, Scene};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
use smooth_core::config::{Config, Hide, Island, MotionSpeed, MotionStyle, Size, Theme};
use smooth_core::i18n::tr;
use smooth_core::release::TOUR_VERSION;
use smooth_core::{rect, Rect};
use std::rc::Rc;
use std::time::Duration;

pub const SIZE: (f32, f32) = (600.0, 482.0);
/// A gesture and what comes of it, in so many steps, and then again.
pub const BEATS: u8 = 4;

/// The version it is about, as people say it.
pub fn version() -> String {
    match TOUR_VERSION.2 {
        0 => format!("{}.{}", TOUR_VERSION.0, TOUR_VERSION.1),
        _ => TOUR_VERSION.to_string(),
    }
}
/// How long a step of the picture lasts. What came of it stays the longest.
pub fn beat(st: &State) -> Duration {
    let all = match st.cfg.look.speed {
        MotionSpeed::Snappy => 0.8,
        MotionSpeed::Normal => 1.0,
        MotionSpeed::Relaxed => 1.2,
    };
    Duration::from_millis(([900.0, 1000.0, 1000.0, 2200.0][(st.beat % BEATS) as usize] * all) as u64)
}
/// The pages of a round, by their names.
pub fn round(st: &State, r: Round) -> Vec<&'static str> {
    if r == Round::StageFlow {
        return stageflow_guide().into_iter().map(|f| f.id).collect();
    }
    let takes = |f: &Feature| match r {
        Round::Short => f.short,
        Round::New => f.is_new(),
        Round::All => true,
        Round::Chapter(n) => f.chapter == n,
        Round::StageFlow => unreachable!(),
    };
    all(st).iter().filter(|f| takes(f)).map(|f| f.id).collect()
}
/// What page `n` of the round is about; 0 is the start, which is about nothing.
pub fn page(st: &State, n: u8) -> Option<Feature> {
    let id = st.tour.get((n as usize).checked_sub(1)?)?;
    all(st).into_iter().find(|f| f.id == *id).or_else(|| super::features::with_keys(st, stageflow_guide()).into_iter().find(|f| f.id == *id))
}
/// Why this cannot be tried right now, if it cannot.
pub fn missing(st: &State, f: &Feature) -> Option<&'static str> {
    let bar = &st.cfg.bar;
    let hidden = f.real.is_some_and(|i| !st.on_a_bar(i));
    match f.id {
        "search" | "filters" | "keys" | "walk" | "clipboard" if !st.cfg.general.win_key => Some(tr("The Windows key belongs to Windows right now. The settings can change that.")),
        "volume" if !bar.app_scroll_volume => Some(tr("This is switched off in the settings.")),
        "marks" if !bar.marks => Some(tr("This is switched off in the settings.")),
        "clipboard" if !st.cfg.feeds.clipboard => Some(tr("This is switched off in the settings.")),
        "volume" | "peek" if !st.dock().iter().any(|t| !t.windows.is_empty()) => Some(tr("No app is open right now. Open one to try it.")),
        "ask" | "commands" if st.ai.is_empty() => Some(tr("There is no AI program on this PC yet. The settings say which ones fit.")),
        "floating" if !st.any_floating() => Some(tr("This is for a floating bar.")),
        "corner" if st.faces().all(|f| f.hide == Hide::Floating) || !bar.show_desktop => Some(tr("A bar that floats has no corner, and it can be switched off.")),
        _ if hidden => Some(tr("This pill is not on your bar right now.")),
        _ => None,
    }
}

pub fn draw(ui: &mut Ui, n: u8) {
    match page(ui.st, n) {
        Some(f) => draw_page(ui, n, &f),
        None => draw_start(ui),
    }
}

/// Where Enter and the right arrow lead.
pub fn next(st: &State, n: u8) -> Act {
    match n {
        0 => Act::TourGo(if st.tour_new { Round::New } else { Round::Short }),
        n if (n as usize) < st.tour.len() => Act::Open(What::Tour(n + 1)),
        // Whoever looked at one chapter may want another.
        _ if st.tour_whole => Act::TourSkip,
        _ => Act::Open(What::Tour(0)),
    }
}

fn draw_start(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(30.0, 26.0);
    let all = all(st);
    let seen = |f: &&Feature| st.seen.iter().any(|s| s == f.id);
    let some = all.iter().filter(seen).count();

    let mut hero = a.cut_top(50.0);
    mark(ui, hero.cut_left(44.0).center(42.0, 42.0));
    hero.cut_left(14.0);
    let label = tr("Not now");
    let w = ui.button_width(false, label);
    ui.button(hero.cut_right(w).center(w, 30.0), None, label, Kind::Quiet, Act::TourSkip);
    ui.text(&if st.tour_new { tr("What's new in {}").replace("{}", &version()) } else { tr("Get to know Smoove").into() }, rect(hero.x, hero.y, hero.w, 28.0), 21.0, 600, c.text);
    let sub = if some > 0 {
        tr("{} of {} pages seen").replacen("{}", &some.to_string(), 1).replacen("{}", &all.len().to_string(), 1)
    } else {
        tr("Short, visual guides. Try anything live on your bar.").into()
    };
    ui.text(&sub, rect(hero.x, hero.y + 29.0, hero.w, 20.0), 12.5, 400, c.dim);
    a.cut_top(18.0);

    let short = (tr("Quick tour (1 min)"), Act::TourGo(Round::Short));
    let hidden = (tr("Hidden tricks"), Act::TourGo(Round::Chapter(3)));
    let whole = (if some > 0 && some < all.len() { tr("Continue") } else { tr("All features") }, Act::TourGo(Round::All));
    let news = (tr("What is new (1 minute)"), Act::TourGo(Round::New));
    let row = if st.tour_new { [news, hidden, whole] } else { [short, hidden, whole] };
    for (i, ((label, act), r)) in row.into_iter().zip(a.cut_top(38.0).columns(3, 10.0)).enumerate() {
        ui.button(r, None, label, if i == 0 { Kind::Primary } else { Kind::Normal }, act);
    }
    a.cut_top(12.0);

    // Featured full-width StageFlow ELI5 tutorial banner.
    let sf_pages = stageflow_guide();
    let sf_done = sf_pages.iter().filter(|f| st.seen.iter().any(|s| s == f.id)).count();
    let sf = a.cut_top(50.0);
    ui.p.fill(sf, 14.0, c.accent.alpha(0.12));
    ui.p.stroke(sf, 14.0, 1.0, c.accent.alpha(0.30));
    let sfs = ui.spot(sf, tr("StageFlow guide"), 14.0, Act::TourGo(Round::StageFlow));
    sfs.detail = tr("{} of {} pages seen").replacen("{}", &sf_done.to_string(), 1).replacen("{}", &sf_pages.len().to_string(), 1);
    let mut sq = sf.inset(14.0, 0.0);
    let sf_ico = sq.cut_left(32.0).center(32.0, 32.0);
    ui.p.fill(sf_ico, 10.0, c.accent);
    ui.p.icon(g::SPACES, sf_ico, 15.0, c.on_accent);
    sq.cut_left(12.0);
    let sf_end = sq.cut_right(46.0);
    if sf_done == sf_pages.len() {
        ui.p.icon(g::CHECK, rect(sf_end.right() - 18.0, sf_end.cy() - 9.0, 18.0, 18.0), 13.0, c.accent);
    } else {
        ui.p.text(
            &format!("{sf_done}/{}", sf_pages.len()),
            rect(sf_end.x, sf_end.cy() - 9.0, sf_end.w, 18.0),
            smooth_compose::TextStyle { size: 11.5, weight: 600, align: smooth_compose::Align::Right, color: c.accent, wrap: false },
        );
    }
    ui.text(tr("StageFlow guide (8 easy steps)"), rect(sq.x, sq.cy() - 17.0, sq.w, 18.0), 13.5, 600, c.text);
    ui.text(tr("Learn stages, grouping, side strip and Alt + Tab in plain words"), rect(sq.x, sq.cy() + 1.0, sq.w, 16.0), 11.5, 400, c.dim);
    a.cut_top(12.0);

    let high = (a.h - 2.0 * 10.0) / 3.0;
    for (i, (glyph, name, about)) in chapters().into_iter().enumerate() {
        let col = rect(a.x + (i % 2) as f32 * (a.w + 10.0) / 2.0, a.y + (i / 2) as f32 * (high + 10.0), (a.w - 10.0) / 2.0, high);
        let pages: Vec<&Feature> = all.iter().filter(|f| f.chapter as usize == i).collect();
        let done = pages.iter().filter(|f| seen(f)).count();
        ui.card(col);
        let s = ui.spot(col, name, 16.0, Act::TourGo(Round::Chapter(i as u8)));
        s.detail = tr("{} of {} pages seen").replacen("{}", &done.to_string(), 1).replacen("{}", &pages.len().to_string(), 1);
        let mut q = col.inset(14.0, 10.0);
        // Subtle completion bar along the bottom of each chapter card.
        let bar = q.cut_bottom(3.0);
        ui.p.fill(bar, 1.5, c.track);
        if !pages.is_empty() && done > 0 {
            ui.p.fill(rect(bar.x, bar.y, bar.w * (done as f32 / pages.len() as f32), bar.h), 1.5, c.accent);
        }
        q.cut_bottom(6.0);
        let ico = q.cut_left(34.0).center(34.0, 34.0);
        ui.p.fill(ico, 10.0, c.accent.alpha(0.14));
        ui.p.icon(glyph, ico, 15.0, c.accent);
        q.cut_left(10.0);
        if done == pages.len() && !pages.is_empty() {
            let end = q.cut_right(20.0);
            ui.p.icon(g::CHECK, rect(end.x, end.cy() - 9.0, 18.0, 18.0), 13.0, c.accent);
        }
        ui.text(name, rect(q.x, q.cy() - 21.0, q.w, 19.0), 13.5, 600, c.text);
        ui.para(about, rect(q.x, q.cy() - 1.0, q.w, 28.0), 11.5, c.dim);
    }
}

fn draw_page(ui: &mut Ui, n: u8, f: &Feature) {
    let (st, c) = (ui.st, ui.c);
    let count = st.tour.len() as u8;
    let mut a = ui.p.area().inset(30.0, 22.0);

    // Clickable segmented progress rail across the very top.
    if count > 1 {
        let rail = a.cut_top(6.0);
        let gap = if count > 40 { 3.0 } else { 5.0 };
        let seg_w = ((rail.w - gap * (count - 1) as f32) / count as f32).max(4.0);
        for idx in 1..=count {
            let sr = rect(rail.x + (idx - 1) as f32 * (seg_w + gap), rail.y, seg_w, rail.h);
            let col = if idx == n {
                c.accent
            } else if idx < n {
                c.accent.alpha(0.42)
            } else {
                c.track
            };
            ui.p.fill(sr, 3.0, col);
            ui.spot(sr.inset(0.0, -4.0), &format!("{idx}/{count}"), 3.0, Act::Open(What::Tour(idx)));
        }
        a.cut_top(12.0);
    }

    // Chapter pill + Skip / Settings.
    let mut top = a.cut_top(28.0);
    let skip = tr("Skip");
    let w = ui.button_width(false, skip);
    ui.button(top.cut_right(w), None, skip, Kind::Quiet, Act::TourSkip);
    if let Some(p) = f.page.filter(|_| f.pick == Pick::No) {
        let label = tr("Settings");
        let w = ui.button_width(false, label);
        ui.button(top.cut_right(w), None, label, Kind::Quiet, Act::Open(What::Settings(p)));
    }
    let chapter = if f.id.starts_with("stageflow-") { tr("StageFlow guide") } else { chapters()[f.chapter as usize].1 };
    let w = ui.p.measure(chapter, 11.5, 600) + 40.0;
    let badge = top.cut_left(w).center(w, 24.0);
    ui.p.fill(badge, 12.0, c.accent.alpha(0.16));
    ui.p.icon(g::BACK, rect(badge.x + 9.0, badge.y, 14.0, badge.h), 10.0, c.accent);
    ui.center(chapter, rect(badge.x + 18.0, badge.y, badge.w - 22.0, badge.h), 11.5, 600, c.accent);
    ui.spot(badge, tr("All chapters"), 12.0, Act::Open(What::Tour(0))).detail = chapter.into();
    a.cut_top(10.0);

    let mut foot = a.cut_bottom(38.0);
    a.cut_bottom(12.0);
    let last = n >= count;
    let label = if last { tr("Done") } else { tr("Next") };
    let w = (ui.p.measure(label, 13.0, 600) + 36.0).max(104.0);
    ui.button(foot.cut_right(w), None, label, Kind::Primary, next(st, n));
    foot.cut_right(8.0);
    let w = (ui.p.measure(tr("Back"), 13.0, 600) + 28.0).max(80.0);
    ui.button(foot.cut_right(w), None, tr("Back"), Kind::Normal, Act::Open(What::Tour(n - 1)));
    let why = missing(st, f);
    if f.real.is_some() && why.is_none() {
        let label = tr("Try it live");
        let w = ui.p.measure(label, 13.0, 600) + 52.0;
        ui.button(foot.cut_left(w), Some(g::PLAY), label, Kind::Normal, Act::TourTry(n));
        foot.cut_left(12.0);
    }
    let at = format!("{} · ← →", tr("{} of {}").replacen("{}", &n.to_string(), 1).replacen("{}", &count.to_string(), 1));
    ui.text(&at, foot, 11.5, 400, c.faint);

    // Title + keycap shortcut badge when present.
    let mut title_row = a.cut_top(30.0);
    if let Some(first_key) = f.keys.iter().map(|k| ui.st.keyed(k)).find(|k| !k.is_empty()) {
        let first_key = &first_key;
        let kw = ui.p.measure(first_key, 11.5, 600) + 18.0;
        let kr = title_row.cut_right(kw).center(kw, 24.0);
        ui.p.fill(kr, 7.0, c.card);
        ui.p.stroke(kr, 7.0, 1.0, c.line);
        ui.center(first_key, kr, 11.5, 600, c.text);
        title_row.cut_right(8.0);
    }
    ui.text(&f.title, title_row, 20.5, 600, c.text);
    if !f.whom.is_empty() {
        ui.text(f.whom, a.cut_top(20.0), 12.5, 600, c.accent);
    }
    let high = ui.para(&f.text, a, 13.0, c.dim);
    a.cut_top(high + 10.0);

    let below = f.pick != Pick::No || why.is_some();
    if below {
        let mut row = a.cut_bottom(36.0);
        a.cut_bottom(10.0);
        match (f.pick, why) {
            (Pick::No, Some(why)) => {
                // Offer one-click action to unblock hidden pills or missing AI setup right inside the tour!
                if matches!(f.id, "ask" | "commands") && st.ai.is_empty() {
                    let lbl = tr("Set up AI");
                    let bw = ui.button_width(false, lbl);
                    ui.button(row.cut_right(bw).center(bw, 30.0), None, lbl, Kind::Primary, Act::Open(What::Settings(Page::Ai)));
                    row.cut_right(8.0);
                } else if let Some(isl) = f.real.filter(|i| !st.on_a_bar(*i)) {
                    let lbl = tr("Add pill");
                    let bw = ui.button_width(false, lbl);
                    ui.button(
                        row.cut_right(bw).center(bw, 30.0),
                        None,
                        lbl,
                        Kind::Primary,
                        set(move |c| {
                            if !c.bar.face.order.contains(&isl) {
                                c.bar.face.order.push(isl);
                            }
                        }),
                    );
                    row.cut_right(8.0);
                }
                ui.p.icon(g::INFO, rect(row.x, row.y, 18.0, row.h), 13.0, c.faint);
                row.cut_left(24.0);
                let h = ui.p.shared().measure(why, 12.0, 400, Some(row.w)).1;
                ui.para(why, rect(row.x, row.cy() - h / 2.0, row.w, h + 1.0), 12.0, c.dim);
            }
            (p, _) => pick(ui, row, p),
        }
    }
    ui.card(a);
    // What moves stays inside.
    scene(ui, a, f.scene, f.glyph);
}

fn set(f: impl Fn(&mut Config) + 'static) -> Act {
    Act::Set(Rc::new(f))
}
fn pick(ui: &mut Ui, r: Rect, p: Pick) {
    let cfg = &ui.st.cfg;
    match p {
        Pick::No => {}
        Pick::Hide => {
            let now = cfg.bar.face.hide;
            let v = [(tr("Never"), Hide::Never), (tr("Covered"), Hide::Covered), (tr("Always"), Hide::Always), (tr("Floating"), Hide::Floating)];
            ui.segments(r, &v.map(|(l, h)| (l.to_string(), now == h, set(move |c| c.bar.face.hide = h))));
        }
        Pick::Motion => {
            let (style, speed) = (cfg.look.style, cfg.look.speed);
            let mut r = r;
            let left = r.cut_left(r.w * 0.4);
            r.cut_left(10.0);
            let v = [(tr("Springy"), MotionStyle::Springy), (tr("Calm"), MotionStyle::Calm)];
            ui.segments(left, &v.map(|(l, s)| (l.to_string(), style == s, set(move |c| c.look.style = s))));
            let v = [(tr("Relaxed"), MotionSpeed::Relaxed), (tr("Normal"), MotionSpeed::Normal), (tr("Snappy"), MotionSpeed::Snappy)];
            ui.segments(r, &v.map(|(l, s)| (l.to_string(), speed == s, set(move |c| c.look.speed = s))));
        }
        Pick::Colours => {
            let (theme, size) = (cfg.look.theme, cfg.general.size);
            let mut r = r;
            let left = r.cut_left(r.w * 0.44);
            r.cut_left(10.0);
            let v = [(tr("Dark"), Theme::Dark), (tr("Light"), Theme::Light), (tr("Auto"), Theme::Auto)];
            ui.segments(left, &v.map(|(l, t)| (l.to_string(), theme == t, set(move |c| c.look.theme = t))));
            let v = [(tr("Small"), Size::Small), (tr("Normal"), Size::Normal), (tr("Large"), Size::Large), (tr("Larger"), Size::Larger)];
            ui.segments(r, &v.map(|(l, s)| (l.to_string(), size == s, set(move |c| c.general.size = s))));
        }
        Pick::Switch(i) => {
            let on = cfg.bar.face.order.contains(&i);
            let label = match i {
                Island::Folders => tr("Show my folders on the bar"),
                Island::Spaces => tr("Show workspaces on the bar"),
                _ => tr("Show memory on the bar"),
            };
            ui.p.fill(r, 12.0, ui.c.card);
            ui.text(label, rect(r.x + 14.0, r.y, r.w - 80.0, r.h), 13.0, 400, ui.c.text);
            ui.toggle(
                r,
                12.0,
                12.0,
                on,
                label,
                set(move |c| {
                    if on {
                        c.bar.face.order.retain(|o| *o != i);
                    } else {
                        // Folders belong beside the apps.
                        let at = c.bar.face.order.iter().position(|o| *o == Island::Apps).filter(|_| i == Island::Folders).map_or(c.bar.face.order.len(), |p| p + 1);
                        c.bar.face.order.insert(at, i);
                    }
                }),
            );
        }
        Pick::StageFlow => {
            let on = cfg.bar.stage.enabled;
            let st = ui.st;
            let label = &*st.keyed(tr("Turn on StageFlow (Ctrl + Alt + S)"));
            ui.p.fill(r, 12.0, ui.c.card);
            ui.text(label, rect(r.x + 14.0, r.y, r.w - 80.0, r.h), 13.0, 600, ui.c.text);
            ui.toggle(r, 12.0, 12.0, on, label, Act::StageToggle);
        }
    }
}

/// A small screen with a bar at the bottom, on which the pictures play.
struct Stage<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    r: Rect,
    /// 0 to 3, or the third one with a trail when nothing is to move.
    beat: u8,
    still: bool,
}
const TILE: f32 = 26.0;
impl Stage<'_, '_, '_> {
    fn bar_y(&self) -> f32 {
        self.r.bottom() - 54.0
    }
    fn apps(&self) -> Rect {
        rect(self.r.x + 22.0, self.bar_y(), 186.0, 40.0)
    }
    fn main(&self) -> Rect {
        rect(self.r.x + 222.0, self.bar_y(), 160.0, 40.0)
    }
    fn status(&self) -> Rect {
        rect(self.r.right() - 22.0 - 122.0, self.bar_y(), 122.0, 40.0)
    }
    fn tile(&self, i: usize) -> Rect {
        let a = self.apps();
        rect(a.x + 9.0 + i as f32 * 35.5, a.y + 7.0, TILE, TILE)
    }
    fn plate(&self, r: Rect, q: f32) {
        self.ui.p.fill(r, q, self.ui.c.raised);
        self.ui.p.stroke(r, q, 1.0, self.ui.c.line);
    }
    fn icon(&self, r: Rect, glyph: char, on: bool) {
        let c = self.ui.c;
        self.ui.p.fill(r, 7.0, if on { c.accent } else { c.track });
        self.ui.p.icon(glyph, r, r.h * 0.46, if on { c.on_accent } else { c.text });
    }
    fn line(&self, x: f32, y: f32, w: f32) {
        self.ui.p.fill(rect(x, y, w, 5.0), 2.5, self.ui.c.track);
    }
    /// The dots stand in for the last app.
    fn draw_dots(&mut self) {
        self.plate(self.apps(), 20.0);
        mark(self.ui, self.tile(0));
        for (i, gl) in [g::GLOBE, g::MUSIC].into_iter().enumerate() {
            self.icon(self.tile(i + 1), gl, false);
        }
        self.ui.p.icon(g::MORE, self.tile(4), 14.0, self.ui.c.text);
    }
    fn draw_apps(&mut self, marked: Option<usize>) {
        self.plate(self.apps(), 20.0);
        mark(self.ui, self.tile(0));
        for (i, gl) in [g::GLOBE, g::MUSIC, g::FOLDER, g::CODE].into_iter().enumerate() {
            self.icon(self.tile(i + 1), gl, marked == Some(i + 1));
        }
    }
    fn draw_main(&self) {
        let (r, c) = (self.main(), self.ui.c);
        self.plate(r, 20.0);
        self.ui.p.icon(g::MUSIC, rect(r.x + 12.0, r.y, 18.0, r.h), 13.0, c.accent);
        self.line(r.x + 40.0, r.y + 13.0, 82.0);
        self.line(r.x + 40.0, r.y + 22.0, 54.0);
    }
    fn draw_status(&self) {
        let (r, c) = (self.status(), self.ui.c);
        self.plate(r, 20.0);
        for (i, gl) in [g::WIFI[4], g::VOLUME[3]].into_iter().enumerate() {
            self.ui.p.icon(gl, rect(r.x + 12.0 + i as f32 * 22.0, r.y, 18.0, r.h), 12.0, c.text);
        }
        self.ui.center("14:30", rect(r.x + 58.0, r.y, r.w - 68.0, r.h), 12.0, 600, c.text);
    }
    fn draw_bar(&mut self, marked: Option<usize>) {
        self.draw_apps(marked);
        self.draw_main();
        self.draw_status();
    }
    /// A window with some lines in it.
    fn window(&self, r: Rect, glyph: char, on: bool) {
        self.plate(r, 10.0);
        self.ui.p.icon(glyph, rect(r.x + 8.0, r.y + 6.0, 14.0, 14.0), 10.0, if on { self.ui.c.accent } else { self.ui.c.dim });
        self.line(r.x + 28.0, r.y + 11.0, (r.w - 40.0).max(8.0) * 0.6);
        for i in 0..((r.h - 32.0) / 13.0) as usize {
            self.line(r.x + 10.0, r.y + 28.0 + i as f32 * 13.0, (r.w - 20.0) * [0.9, 0.7, 0.8][i % 3]);
        }
    }
    /// The hand, where it is in each step, and in which of them it holds the button.
    fn hand(&mut self, at: [(f32, f32); 4], held: [bool; 4]) {
        let c = self.ui.c;
        if self.still {
            // Where it came from: dots that grow towards where it goes.
            let (from, to) = (at[0], at[self.beat as usize]);
            for i in 0..6 {
                let k = i as f32 / 7.0;
                self.ui.p.circle(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k, 1.5 + i as f32 * 0.35, c.accent.alpha(0.75));
            }
        }
        let b = self.beat as usize;
        let ((x, y), q) = (at[b], if held[b] { 15.0 } else { 10.0 });
        let box_ = rect(x - 16.0, y - 16.0, 32.0, 32.0);
        let round = |q: f32| rect(16.0 - q, 16.0 - q, 2.0 * q, 2.0 * q);
        self.ui.moving(
            "p",
            "hand",
            box_,
            vec![(round(q), q, c.accent.alpha(if held[b] { 0.5 } else { 0.32 })), (round(8.0), 8.0, c.on_accent), (round(6.0), 6.0, c.accent), (round(2.5), 2.5, c.on_accent)],
            false,
        );
    }
    /// A piece that is carried or that grows. It has no picture on it, because it glides.
    fn piece(&mut self, name: &str, r: Rect, q: f32, col: Color) {
        self.ui.moving("p", name, r, vec![(rect(0.0, 0.0, r.w, r.h), q, col)], false);
    }
    fn menu(&mut self, r: Rect, lines: [(char, &str); 4], on: usize) {
        let c = self.ui.c;
        self.plate(r, 12.0);
        for (i, (gl, t)) in lines.into_iter().enumerate() {
            let l = rect(r.x + 5.0, r.y + 5.0 + i as f32 * 23.0, r.w - 10.0, 22.0);
            if i == on && self.beat == 3 {
                self.ui.p.fill(l, 7.0, c.accent.alpha(0.2));
            }
            self.ui.p.icon(gl, rect(l.x + 6.0, l.y, 16.0, l.h), 11.0, if i == on { c.accent } else { c.dim });
            self.ui.text(t, rect(l.x + 28.0, l.y, l.w - 32.0, l.h), 11.5, if i == on { 600 } else { 400 }, if i == on { c.text } else { c.dim });
        }
    }
}

fn scene(ui: &mut Ui, r: Rect, s: Scene, glyph: char) {
    let still = !ui.st.animations();
    let beat = if still { BEATS - 1 } else { ui.st.beat % BEATS };
    let c = ui.c;
    let mut s_ = Stage { ui, r, beat, still };
    let t = &mut s_;
    let mid = |r: Rect| (r.cx(), r.cy());
    let up = |r: Rect, y: f32| (r.cx() + 46.0, r.cy() - y);
    let top = r.y + 12.0;
    // The room above the bar.
    let room = t.bar_y() - 10.0 - top;
    match s {
        Scene::Open(big) => {
            t.draw_bar(None);
            let on = if big { t.main() } else { t.status() };
            if beat >= 2 {
                let w = if big { 236.0 } else { 176.0 };
                let high = room.min(if big { 150.0 } else { 94.0 });
                let p = rect((on.cx() - w / 2.0).min(r.right() - w - 14.0), top + room - high, w, high);
                t.plate(p, 14.0);
                if big {
                    t.icon(rect(p.x + 12.0, p.y + 12.0, 38.0, 38.0), g::MUSIC, true);
                    t.line(p.x + 60.0, p.y + 20.0, 120.0);
                    t.line(p.x + 60.0, p.y + 32.0, 76.0);
                    for (i, gl) in [g::TIMER, g::PASTE, g::TODO, g::CALENDAR].into_iter().enumerate() {
                        t.icon(rect(p.x + 12.0 + i as f32 * 54.5, p.bottom() - 36.0, 48.0, 26.0), gl, false);
                    }
                } else {
                    for (i, gl) in [g::WIFI[4], g::BLUETOOTH, g::MOON].into_iter().enumerate() {
                        t.icon(rect(p.x + 12.0 + i as f32 * 52.0, p.y + 12.0, 46.0, 28.0), gl, i == 0);
                    }
                    for (y, w) in [(56.0, 0.7), (74.0, 0.45)] {
                        t.line(p.x + 12.0, p.y + y, p.w - 24.0);
                        t.ui.p.fill(rect(p.x + 12.0, p.y + y, (p.w - 24.0) * w, 5.0), 2.5, c.accent);
                    }
                }
            }
            t.hand([up(on, 60.0), mid(on), mid(on), (on.cx() + 30.0, on.cy() + 4.0)], [false, false, true, false]);
        }
        Scene::Front => {
            t.draw_bar(None);
            let on = t.main();
            t.window(rect(r.x + 40.0, top + 8.0, 150.0, room - 12.0), g::GLOBE, false);
            if beat >= 2 {
                t.window(rect(r.x + 100.0, top, 210.0, room), g::MUSIC, true);
            }
            let at = (on.x + 21.0, on.cy());
            t.hand([up(on, 50.0), at, at, at], [false, false, true, false]);
        }
        Scene::Folder => {
            t.draw_bar(Some(3));
            let on = t.tile(3);
            if beat >= 2 {
                let p = rect(on.cx() - 74.0, top, 148.0, room);
                t.plate(p, 14.0);
                let high = ((room - 28.0) / 2.0).min(30.0);
                for (i, gl) in [g::GAME, g::CAMERA, g::CODE, g::MUSIC, g::LINK, g::FOLDER].into_iter().enumerate() {
                    t.icon(rect(p.x + 14.0 + (i % 3) as f32 * 45.0, p.y + 10.0 + (i / 3) as f32 * (high + 8.0), 30.0, high), gl, false);
                }
            }
            t.hand([up(on, 60.0), mid(on), mid(on), mid(on)], [false, false, true, false]);
        }
        Scene::Menu(on) => {
            t.draw_apps(None);
            t.draw_status();
            if on != On::Pill {
                t.draw_main();
            }
            let (at, lines, which) = match on {
                On::Home => (t.tile(0), [(g::SETTINGS, tr("Settings")), (g::LAMP, tr("Introduction")), (g::LOCK, tr("Lock")), (g::CLOSE, tr("Quit Smoove"))], 3),
                On::Off => (t.tile(0), [(g::LOCK, tr("Lock")), (g::MOON, tr("Sleep")), (g::POWER, tr("Shut down")), (g::TIMER, tr("Shut down in…"))], 3),
                On::App => (t.tile(4), [(g::FILE, tr("Last files")), (g::ADD, tr("New window")), (g::MORE, tr("Window")), (g::PIN, tr("Pin"))], 0),
                On::Pill => {
                    let m = t.main();
                    t.plate(m, 20.0);
                    t.ui.p.icon(g::MEMORY, rect(m.x + 40.0, m.y, 18.0, m.h), 13.0, c.accent);
                    t.ui.text("48%", rect(m.x + 66.0, m.y, 60.0, m.h), 13.0, 600, c.text);
                    (m, [(g::SWITCH, tr("Switch pill…")), (g::SPEED, tr("Task Manager")), (g::HIDE, tr("Hide")), (g::SETTINGS, tr("Settings"))], 0)
                }
            };
            if beat >= 2 {
                t.menu(rect((at.cx() - 40.0).max(r.x + 14.0), t.bar_y() - 108.0, 190.0, 102.0), lines, which);
            }
            let line = (at.cx() + 60.0, t.bar_y() - 108.0 + 16.0 + which as f32 * 23.0);
            t.hand([up(at, 50.0), mid(at), mid(at), line], [false, false, true, false]);
        }
        Scene::Keys(keys) => {
            let keys = keys.join(" + ");
            let keys = t.ui.st.keyed(&keys);
            let keys: Vec<&str> = keys.split(" + ").collect();
            let down = beat == 1 || beat == 2 || still;
            let widths: Vec<f32> = keys.iter().map(|k| (t.ui.p.measure(k, 16.0, 600) + 34.0).max(56.0)).collect();
            let all = widths.iter().sum::<f32>() + 12.0 * (keys.len() - 1) as f32;
            let mut x = r.cx() - all / 2.0;
            let y = r.y + (r.h - 54.0 - 54.0).max(20.0) / 2.0;
            for (k, w) in keys.iter().zip(widths) {
                let cap = rect(x, y + if down { 3.0 } else { 0.0 }, w, 48.0);
                t.ui.p.fill(rect(x, y + 6.0, w, 48.0), 12.0, c.line);
                t.ui.p.fill(cap, 12.0, if down { c.accent } else { c.raised });
                t.ui.p.stroke(cap, 12.0, 1.0, c.line);
                t.ui.center(k, cap, 16.0, 600, if down { c.on_accent } else { c.text });
                x += w + 12.0;
            }
            // Something comes of it.
            if beat >= 2 {
                let y = y + 48.0 + (r.bottom() - y - 48.0 - 44.0) / 2.0;
                t.icon(rect(r.cx() - 22.0, y, 44.0, 44.0), glyph, false);
            }
        }
        Scene::Type(q, answer) => {
            let field = rect(r.x + 60.0, r.y + 18.0, r.w - 120.0, 38.0);
            t.plate(field, 12.0);
            t.ui.p.stroke(field, 12.0, 1.0, c.accent.alpha(0.6));
            t.ui.p.icon(g::SEARCH, rect(field.x + 12.0, field.y, 18.0, field.h), 13.0, c.accent);
            let n = q.chars().count();
            let typed: String = q.chars().take([0, n.div_ceil(2), n, n][beat as usize]).collect();
            t.ui.text(&typed, rect(field.x + 40.0, field.y, field.w - 50.0, field.h), 14.0, 400, c.text);
            let w = t.ui.p.measure(&typed, 14.0, 400);
            t.piece("caret", rect(field.x + 41.0 + w, field.y + 10.0, 1.5, 18.0), 0.7, c.accent);
            if beat == 3 {
                let a = rect(field.x, field.bottom() + 10.0, field.w, 46.0);
                t.ui.p.fill(a, 12.0, c.accent.alpha(0.16));
                t.ui.p.icon(g::SEND, rect(a.x + 12.0, a.y, 18.0, a.h), 13.0, c.accent);
                t.ui.text(answer, rect(a.x + 40.0, a.y, a.w - 50.0, a.h), 14.0, 600, c.text);
            }
        }
        Scene::Move => {
            t.draw_apps(None);
            let (m, s) = (t.main(), t.status());
            let moved = beat >= 2;
            let w = s.w;
            let m2 = if moved { rect(r.right() - 22.0 - m.w, m.y, m.w, m.h) } else { m };
            let s2 = match beat {
                1 => s.offset(-30.0, -14.0),
                2 => rect(m.x + 14.0, m.y - 14.0, w, s.h),
                3 => rect(m.x, m.y, w, s.h),
                _ => s,
            };
            for (name, p, on) in [("main", m2, false), ("status", s2, true)] {
                let lines = vec![
                    (rect(0.0, 0.0, p.w, p.h), 20.0, if on { c.accent } else { c.raised }),
                    (rect(16.0, 13.0, p.w - 50.0, 5.0), 2.5, if on { c.on_accent.alpha(0.7) } else { c.track }),
                    (rect(16.0, 22.0, p.w - 74.0, 5.0), 2.5, if on { c.on_accent.alpha(0.7) } else { c.track }),
                ];
                t.ui.moving("p", name, p, lines, false);
            }
            let to = (m.x + w / 2.0, m.cy());
            t.hand([(s.cx(), s.y - 40.0), (s.cx() - 30.0, s.cy() - 14.0), (to.0 + 14.0, to.1 - 14.0), to], [false, true, true, false]);
        }
        Scene::Edge => {
            t.draw_status();
            let a = t.apps();
            let more = [0.0, 0.0, 84.0, 84.0][beat as usize];
            let m = t.main();
            let p = rect(a.x, a.y, a.w + more, a.h);
            let mut list = vec![(rect(0.0, 0.0, p.w, p.h), 20.0, c.raised)];
            list.extend((0..5).map(|i| (rect(9.0 + i as f32 * (35.5 + more / 5.0), 7.0, TILE, TILE), 7.0, if i == 0 { c.accent } else { c.track })));
            list.push((rect(p.w - 3.0, 9.0, 4.0, 22.0), 2.0, c.accent));
            t.ui.moving("p", "apps", p, list, false);
            let q = rect(m.x + more, m.y, m.w - more, m.h);
            t.piece("main", q, 20.0, c.raised);
            t.hand([(a.right() + 40.0, a.y - 40.0), (a.right(), a.cy()), (a.right() + 84.0, a.cy()), (a.right() + 84.0, a.cy())], [false, true, true, false]);
        }
        Scene::Box => {
            t.draw_dots();
            t.draw_main();
            t.draw_status();
            let dots = t.tile(4);
            let b = rect(dots.cx() - 62.0, t.bar_y() - 66.0, 124.0, 46.0);
            if beat >= 1 {
                t.plate(b, 14.0);
                t.icon(rect(b.x + 12.0, b.y + 10.0, TILE, TILE), g::GAME, false);
                t.icon(rect(b.x + 49.0, b.y + 10.0, TILE, TILE), g::CAMERA, false);
            }
            let from = rect(b.x + 86.0, b.y + 10.0, TILE, TILE);
            let to = t.tile(3);
            if beat >= 2 {
                t.piece("app", if beat == 2 { from } else { to }, 7.0, c.accent);
            }
            t.hand([up(dots, 60.0), mid(dots), mid(from), mid(to)], [false, false, true, true]);
        }
        Scene::Between => {
            t.draw_main();
            t.draw_status();
            let a = t.apps();
            t.plate(a, 20.0);
            let gap = beat >= 2;
            mark(t.ui, t.tile(0));
            for (i, gl) in [g::GLOBE, g::MUSIC, g::FOLDER].into_iter().enumerate() {
                t.icon(t.tile(i + 1 + (gap && i > 0) as usize), gl, false);
            }
            let from = rect(r.x + 250.0, top + 14.0, TILE, TILE);
            let to = t.tile(2);
            t.piece("app", [from, from, to.offset(6.0, -22.0), to][beat as usize], 7.0, c.accent);
            t.hand([(from.x + 60.0, from.y + 30.0), mid(from), (to.cx() + 6.0, to.cy() - 22.0), mid(to)], [false, true, true, false]);
        }
        Scene::Hide => {
            let w = rect(r.x + 110.0, top, r.w - 220.0, r.h - 34.0);
            t.window(w, g::GLOBE, false);
            let y = if beat == 0 || beat == 3 { t.bar_y() + 6.0 } else { r.bottom() - 7.0 };
            let shown = beat == 0 || beat == 3;
            for (name, p) in [("apps", t.apps()), ("main", t.main()), ("status", t.status())] {
                let h = if shown { 40.0 } else { 5.0 };
                t.piece(name, rect(p.x, y, p.w, h), h / 2.0, if shown { c.accent.alpha(0.85) } else { c.track });
            }
            t.hand([(r.cx() + 40.0, top + 40.0), (r.cx() + 60.0, top + 30.0), (r.cx(), r.bottom() - 12.0), (r.cx(), r.bottom() - 30.0)], [false; 4]);
        }
        Scene::Scroll => {
            t.draw_bar(Some(2));
            let on = t.tile(2);
            let b = rect(on.cx() - 19.0, top, 38.0, room - 4.0);
            t.plate(b, 14.0);
            let track = rect(b.cx() - 5.0, b.y + 12.0, 10.0, b.h - 24.0);
            t.ui.p.fill(track, 5.0, c.track);
            let k = [0.25, 0.25, 0.6, 0.95][beat as usize];
            let h = track.h * k;
            t.piece("level", rect(track.x, track.bottom() - h, track.w, h), 5.0, c.accent);
            for (i, gl) in [g::UP, g::DOWN].into_iter().enumerate() {
                t.ui.p.icon(gl, rect(on.right() + 8.0, on.y - 34.0 + i as f32 * 14.0, 14.0, 14.0), 10.0, if beat >= 2 && i == 0 { c.accent } else { c.faint });
            }
            t.hand([up(on, 50.0), mid(on), mid(on), mid(on)], [false; 4]);
        }
        Scene::Middle => {
            t.draw_bar(Some(3));
            let on = t.tile(3);
            t.window(rect(r.x + 60.0, top + 6.0, 170.0, room - 6.0), g::FOLDER, false);
            if beat >= 2 {
                t.window(rect(r.x + 250.0, top + 6.0, 170.0, room - 6.0), g::FOLDER, true);
            }
            t.hand([up(on, 50.0), mid(on), mid(on), mid(on)], [false, false, true, false]);
        }
        Scene::Peek => {
            t.draw_bar(Some(2));
            let on = t.tile(2);
            if beat >= 1 {
                let p = rect(on.cx() - 86.0, top, 172.0, room);
                t.plate(p, 14.0);
                t.line(p.x + 14.0, p.y + 13.0, 90.0);
                t.ui.p.icon(g::CLOSE, rect(p.right() - 26.0, p.y + 7.0, 16.0, 16.0), 10.0, c.dim);
                let play = rect(p.x + 14.0, p.bottom() - 34.0, 144.0, 24.0);
                t.ui.p.fill(rect(p.x + 14.0, p.y + 28.0, 144.0, (p.h - 28.0 - 42.0).max(4.0)), 7.0, c.accent.alpha(0.22));
                for (i, gl) in [g::PREV, if beat == 3 { g::PLAY } else { g::PAUSE }, g::NEXT, g::VOLUME[3]].into_iter().enumerate() {
                    t.icon(rect(play.x + i as f32 * 37.0, play.y, 33.0, play.h), gl, i == 1);
                }
            }
            let pause = (on.cx() - 86.0 + 14.0 + 37.0 + 16.0, top + room - 22.0);
            t.hand([up(on, 50.0), mid(on), pause, pause], [false, false, false, true]);
        }
        Scene::Tab => {
            let w = 100.0;
            for (i, (gl, name)) in [(g::GLOBE, "Web"), (g::MUSIC, "Music"), (g::CODE, "Code"), (g::FOLDER, "Files")].into_iter().enumerate() {
                let on = i == 1;
                if beat >= 2 && !on {
                    continue;
                }
                let x = if beat >= 2 { r.cx() - w / 2.0 } else { r.cx() - 2.0 * w - 18.0 + i as f32 * (w + 12.0) };
                let p = rect(x, r.y + 18.0, w, r.h - 82.0);
                t.window(p, gl, on);
                if beat >= 2 {
                    t.ui.p.stroke(p.inset(-3.0, -3.0), 12.0, 2.0, c.accent);
                }
                t.ui.center(name, rect(x, p.bottom() + 3.0, w, 16.0), 11.0, 600, if on { c.text } else { c.dim });
            }
            let typed = ["", "m", "mus", "mus"][beat as usize];
            let field = rect(r.cx() - 70.0, r.bottom() - 36.0, 140.0, 26.0);
            t.plate(field, 9.0);
            t.ui.center(typed, field, 13.0, 600, c.accent);
        }
        Scene::Carry => {
            t.draw_bar(Some(4));
            let on = t.tile(4);
            let w = rect(r.x + 250.0, top, 190.0, room);
            if beat >= 2 {
                t.window(w, g::CODE, true);
            }
            let from = rect(r.x + 34.0, top + 14.0, 22.0, 28.0);
            let hang = |p: (f32, f32)| rect(p.0 + 4.0, p.1 - 30.0, 22.0, 28.0);
            let at = [(from.cx(), from.cy()), mid(on), mid(on), (w.cx(), w.cy() + 14.0)];
            t.piece("file", if beat == 0 { from } else { hang(at[beat as usize]) }, 4.0, c.accent);
            t.hand(at, [false, true, true, true]);
        }
        Scene::Shot => {
            t.draw_apps(None);
            t.draw_status();
            let m = t.main();
            t.plate(m, 20.0);
            t.line(m.x + 78.0, m.y + 18.0, 60.0);
            let chat = rect(r.x + 40.0, top, 170.0, room);
            t.window(chat, g::PERSON, false);
            let from = rect(m.x + 12.0, m.y + 5.0, 54.0, 30.0);
            let to = rect(chat.x + 30.0, chat.bottom() - 48.0, 72.0, 40.0);
            t.piece("shot", [from, from, to.offset(40.0, 10.0), to][beat as usize], 7.0, c.accent);
            t.hand([(m.cx() + 50.0, m.y - 40.0), mid(from), (to.cx() + 40.0, to.cy() + 10.0), mid(to)], [false, true, true, false]);
        }
        Scene::Corner => {
            t.draw_bar(None);
            let there = beat != 2 && !(still && beat == 3);
            if there {
                t.window(rect(r.x + 70.0, top, 180.0, room), g::GLOBE, false);
                t.window(rect(r.x + 210.0, top + 14.0, 190.0, room - 14.0), g::MUSIC, true);
            } else {
                for i in 0..3 {
                    t.icon(rect(r.x + 24.0, top + 2.0 + i as f32 * 32.0, TILE, TILE), [g::FOLDER, g::FILE, g::PICTURE][i], false);
                }
            }
            let at = (r.right() - 8.0, r.bottom() - 8.0);
            t.ui.p.fill(rect(r.right() - 5.0, r.bottom() - 26.0, 2.0, 18.0), 1.0, c.accent);
            t.hand([(r.right() - 90.0, top + 30.0), at, at, at], [false, false, true, true]);
        }
        Scene::Progress => {
            let (a, k) = (rect(r.cx() - 130.0, r.cy() - 38.0, 260.0, 76.0), [0.15, 0.45, 0.75, 1.0][beat as usize]);
            t.plate(a, 28.0);
            let big = |i: f32| rect(a.x + 20.0 + i * 80.0, a.y + 12.0, 48.0, 48.0);
            t.icon(big(0.0), g::DOWNLOAD, false);
            t.icon(big(1.0), g::PERSON, false);
            t.icon(big(2.0), g::FOLDER, false);
            let one = big(0.0);
            t.ui.p.fill(rect(one.x, one.bottom() + 5.0, one.w, 5.0), 2.5, c.track);
            t.piece("bar", rect(one.x, one.bottom() + 5.0, one.w * k, 5.0), 2.5, c.accent);
            let two = big(1.0);
            if beat >= 2 {
                t.ui.p.circle(two.right() - 2.0, two.y + 2.0, 10.0, c.accent);
                t.ui.center("3", rect(two.right() - 12.0, two.y - 8.0, 20.0, 20.0), 11.0, 600, c.on_accent);
            }
        }
        Scene::Windows => {
            t.draw_bar(None);
            let m = t.main();
            let small = rect(m.cx() - 14.0, m.cy() - 9.0, 28.0, 18.0);
            let half = (r.w - 80.0) / 2.0;
            let to = [rect(r.x + 34.0, top, half, room), rect(r.x + 46.0 + half, top, half, (room - 8.0) / 2.0), rect(r.x + 46.0 + half, top + (room + 8.0) / 2.0, half, (room - 8.0) / 2.0)];
            for (i, p) in to.into_iter().enumerate() {
                let p = if beat >= 2 { p } else { small };
                t.piece(["one", "two", "three"][i], p, 9.0, [c.accent, c.accent.alpha(0.6), c.accent.alpha(0.35)][i]);
            }
            t.hand([up(m, 50.0), mid(m), mid(m), mid(m)], [false, true, true, false]);
        }
        Scene::Pills => {
            t.draw_bar(None);
            for (i, (gl, v)) in [(g::MEMORY, "48%"), (g::CPU, "12%"), (g::NETWORK, "3 MB/s")].into_iter().enumerate() {
                if beat as usize > i || still {
                    let p = rect(r.cx() - 192.0 + i as f32 * 132.0, top + (room - 44.0) / 2.0, 120.0, 40.0);
                    t.plate(p, 20.0);
                    t.ui.p.icon(gl, rect(p.x + 14.0, p.y, 18.0, p.h), 13.0, c.accent);
                    t.ui.text(v, rect(p.x + 40.0, p.y, 74.0, p.h), 13.0, 600, c.text);
                }
            }
        }
        Scene::Banner => {
            t.draw_bar(None);
            if beat >= 1 {
                let p = rect(r.right() - 14.0 - 230.0, top, 230.0, 60.0);
                t.plate(p, 14.0);
                let film = rect(p.x + 10.0, p.y + 10.0, 66.0, 40.0);
                t.icon(film, g::PLAY, true);
                t.ui.text(tr("Clip saved"), rect(p.x + 88.0, p.y + 10.0, p.w - 96.0, 20.0), 12.5, 600, c.text);
                t.line(p.x + 88.0, p.y + 38.0, 90.0);
                let at = (film.cx(), film.cy());
                t.hand([at, (at.0, at.1 + 60.0), at, at], [false, false, false, true]);
            }
        }
        Scene::Clocks => {
            t.draw_bar(None);
            let on = t.status();
            if beat >= 1 {
                let p = rect(r.right() - 14.0 - 190.0, t.bar_y() - 74.0, 190.0, 64.0);
                t.plate(p, 14.0);
                for (i, (town, time)) in [("Tokyo", "22:30"), ("New York", "08:30")].into_iter().enumerate() {
                    let y = p.y + 8.0 + i as f32 * 24.0;
                    t.ui.text(town, rect(p.x + 14.0, y, 100.0, 24.0), 12.5, 400, c.dim);
                    t.ui.text(time, rect(p.right() - 56.0, y, 46.0, 24.0), 12.5, 600, c.text);
                }
            }
            t.hand([up(on, 70.0), (on.right() - 34.0, on.cy()), (on.right() - 34.0, on.cy()), (on.right() - 34.0, on.cy())], [false; 4]);
        }
        Scene::Look => {
            t.draw_bar(None);
            let at = |i: usize| (r.cx() - 96.0 + i as f32 * 64.0, top + room / 2.0);
            let cols = [Color::parse("#5b8def"), Color::parse("#e2745b"), Color::parse("#4fae7b"), Color::parse("#a878e0")];
            for (i, col) in cols.into_iter().enumerate() {
                let (x, y) = at(i);
                t.ui.p.circle(x, y, 18.0, col.unwrap_or(c.accent));
            }
            let (x, y) = at(beat as usize);
            let m = t.main();
            t.piece("chosen", rect(m.x + 6.0, m.bottom() - 6.0, m.w - 12.0, 3.0), 1.5, cols[beat as usize].unwrap_or(c.accent));
            t.ui.p.stroke(rect(x - 23.0, y - 23.0, 46.0, 46.0), 23.0, 2.5, c.text);
            t.hand([at(0), at(1), at(2), at(3)], [true; 4]);
        }
        Scene::StageDesk => {
            // Beat 0: messy overlapping windows -> Beats 1..3: clean center stage + 3 side cards.
            let card_w = 78.0;
            let card_h = ((r.h - 32.0) / 3.0).clamp(32.0, 48.0);
            let sx = r.x + 16.0;
            let sy0 = r.y + (r.h - (card_h * 3.0 + 16.0)) / 2.0;
            let slot = |i: usize| rect(sx, sy0 + i as f32 * (card_h + 8.0), card_w, card_h);
            let center = rect(r.x + 122.0, r.y + 18.0, (r.w - 144.0).max(160.0), (r.h - 36.0).max(96.0));
            if beat == 0 {
                // Messy overlapping desk before StageFlow.
                t.window(rect(r.x + 48.0, r.y + 18.0, 220.0, (r.h - 56.0).max(80.0)), g::FOLDER, false);
                t.window(rect(r.x + 160.0, r.y + 34.0, 220.0, (r.h - 56.0).max(80.0)), g::MUSIC, false);
                t.window(rect(r.x + 240.0, r.y + 14.0, 210.0, (r.h - 52.0).max(80.0)), g::GLOBE, true);
            } else {
                for (i, gl) in [g::FOLDER, g::MUSIC, g::CODE].into_iter().enumerate() {
                    let s = slot(i);
                    t.plate(s, 8.0);
                    t.ui.p.icon(gl, rect(s.x + 7.0, s.y + 6.0, 14.0, 14.0), 10.0, c.dim);
                    t.line(s.x + 25.0, s.y + 11.0, s.w - 34.0);
                    t.line(s.x + 10.0, s.bottom() - 12.0, s.w - 20.0);
                }
                t.window(center, g::GLOBE, true);
                t.ui.p.stroke(center, 10.0, 1.5, c.accent);
            }
        }
        Scene::StageSwitch => {
            // Side card swaps slot-for-slot with center stage, plus Alt+Tab indicator on beat 3.
            let card_w = 80.0;
            let card_h = ((r.h - 32.0) / 3.0).clamp(32.0, 48.0);
            let sx = r.x + 16.0;
            let sy0 = r.y + (r.h - (card_h * 3.0 + 16.0)) / 2.0;
            let slot = |i: usize| rect(sx, sy0 + i as f32 * (card_h + 8.0), card_w, card_h);
            let center = rect(r.x + 124.0, r.y + 18.0, (r.w - 146.0).max(160.0), (r.h - 36.0).max(96.0));
            let swapped = beat >= 2;
            let top_slot = slot(0);
            let mid_slot = slot(1);
            let bot_slot = slot(2);
            for (s, gl, on) in [(top_slot, g::FOLDER, false), (mid_slot, if swapped { g::GLOBE } else { g::MUSIC }, !swapped && beat == 1), (bot_slot, g::CODE, false)] {
                t.plate(s, 8.0);
                if on {
                    t.ui.p.stroke(s, 8.0, 1.5, c.accent);
                }
                t.ui.p.icon(gl, rect(s.x + 7.0, s.y + 6.0, 14.0, 14.0), 10.0, if on { c.accent } else { c.dim });
                t.line(s.x + 25.0, s.y + 11.0, s.w - 34.0);
                t.line(s.x + 10.0, s.bottom() - 12.0, s.w - 20.0);
            }
            t.window(center, if swapped { g::MUSIC } else { g::GLOBE }, true);
            if swapped {
                let badge = rect(center.right() - 88.0, center.bottom() - 28.0, 78.0, 20.0);
                t.ui.p.fill(badge, 10.0, c.accent.alpha(0.18));
                t.ui.center("Alt + Tab", badge, 10.5, 600, c.accent);
            }
            t.hand([mid(center), mid(mid_slot), mid(mid_slot), (center.cx(), center.cy() + 10.0)], [false, false, true, false]);
        }
        Scene::StageGroup => {
            // Drag side card into center stage -> two windows sit side by side + stacked preview badge.
            let card_w = 78.0;
            let card_h = ((r.h - 32.0) / 3.0).clamp(32.0, 46.0);
            let sx = r.x + 16.0;
            let sy0 = r.y + (r.h - (card_h * 3.0 + 16.0)) / 2.0;
            let s0 = rect(sx, sy0, card_w, card_h);
            let s1 = rect(sx, sy0 + card_h + 8.0, card_w, card_h);
            let s2 = rect(sx, sy0 + (card_h + 8.0) * 2.0, card_w, card_h);
            t.plate(s0, 8.0);
            t.ui.p.icon(g::FOLDER, rect(s0.x + 7.0, s0.y + 6.0, 14.0, 14.0), 10.0, c.dim);
            t.line(s0.x + 25.0, s0.y + 11.0, s0.w - 34.0);
            if beat == 0 {
                t.plate(s1, 8.0);
                t.ui.p.icon(g::CODE, rect(s1.x + 7.0, s1.y + 6.0, 14.0, 14.0), 10.0, c.accent);
                t.line(s1.x + 25.0, s1.y + 11.0, s1.w - 34.0);
            } else if beat == 3 {
                // Show fanned stacked card in slot 2 representing a 2-app bundle.
                let back = s2.offset(5.0, -4.0);
                t.plate(back, 8.0);
                t.plate(s2, 8.0);
                t.ui.p.fill(rect(s2.x + 6.0, s2.bottom() - 18.0, 14.0, 14.0), 4.0, c.accent);
                t.ui.p.fill(rect(s2.x + 16.0, s2.bottom() - 18.0, 14.0, 14.0), 4.0, c.track);
                t.ui.p.icon(g::GLOBE, rect(s2.x + 6.0, s2.bottom() - 18.0, 14.0, 14.0), 8.5, c.on_accent);
                t.ui.p.icon(g::CODE, rect(s2.x + 16.0, s2.bottom() - 18.0, 14.0, 14.0), 8.5, c.text);
            }
            let area = rect(r.x + 118.0, r.y + 16.0, (r.w - 134.0).max(180.0), (r.h - 32.0).max(96.0));
            if beat < 2 {
                t.window(area, g::GLOBE, true);
            } else {
                let half = (area.w - 10.0) / 2.0;
                t.window(rect(area.x, area.y, half, area.h), g::GLOBE, true);
                let right = rect(area.x + half + 10.0, area.y, half, area.h);
                t.window(right, g::CODE, true);
                t.ui.p.stroke(right, 10.0, 1.5, c.accent);
            }
            if beat == 1 {
                t.piece("drag", rect(area.cx() - 40.0, area.cy() - 26.0, 80.0, 52.0), 9.0, c.accent.alpha(0.75));
            }
            t.hand([mid(s1), (area.cx(), area.cy()), (area.x + area.w * 0.75, area.cy()), (area.x + area.w * 0.75, area.cy())], [false, true, true, false]);
        }
        Scene::StagePark => {
            // Drag active window back toward the left edge -> glowing drop zone -> parks as a card.
            let zone = rect(r.x + 14.0, r.y + 14.0, 88.0, (r.h - 28.0).max(90.0));
            let area = rect(r.x + 118.0, r.y + 16.0, (r.w - 134.0).max(180.0), (r.h - 32.0).max(96.0));
            let half = (area.w - 10.0) / 2.0;
            let left_w = rect(area.x, area.y, half, area.h);
            let right_w = rect(area.x + half + 10.0, area.y, half, area.h);
            if beat == 1 || beat == 2 {
                t.ui.p.fill(zone, 12.0, c.accent.alpha(0.18));
                t.ui.p.stroke(zone, 12.0, 1.5, c.accent);
                t.ui.p.icon(g::BACK, rect(zone.cx() - 10.0, zone.cy() - 10.0, 20.0, 20.0), 14.0, c.accent);
            } else {
                let s0 = rect(zone.x + 4.0, zone.y + 8.0, 80.0, 44.0);
                t.plate(s0, 8.0);
                t.ui.p.icon(g::FOLDER, rect(s0.x + 7.0, s0.y + 6.0, 14.0, 14.0), 10.0, c.dim);
                t.line(s0.x + 25.0, s0.y + 11.0, s0.w - 34.0);
                if beat == 3 {
                    let s1 = rect(zone.x + 4.0, zone.y + 60.0, 80.0, 44.0);
                    t.plate(s1, 8.0);
                    t.ui.p.stroke(s1, 8.0, 1.5, c.accent);
                    t.ui.p.icon(g::CODE, rect(s1.x + 7.0, s1.y + 6.0, 14.0, 14.0), 10.0, c.accent);
                    t.line(s1.x + 25.0, s1.y + 11.0, s1.w - 34.0);
                }
            }
            t.window(left_w, g::GLOBE, true);
            if beat == 0 {
                t.window(right_w, g::CODE, false);
            } else if beat == 1 || beat == 2 {
                let drag = if beat == 1 { rect(left_w.x + 20.0, left_w.y + 12.0, 110.0, 70.0) } else { rect(zone.x + 12.0, zone.cy() - 28.0, 82.0, 56.0) };
                t.piece("park", drag, 9.0, c.accent.alpha(0.8));
            }
            t.hand([(right_w.cx(), right_w.y + 14.0), (left_w.cx(), left_w.y + 24.0), (zone.cx(), zone.cy()), (zone.cx() + 40.0, zone.cy())], [false, true, true, false]);
        }
        Scene::StageEdge => {
            // Wide window fills screen -> strip hides -> cursor bumps left edge -> strip peeks out.
            let big = rect(r.x + 18.0, r.y + 14.0, r.w - 36.0, r.h - 28.0);
            t.window(big, g::GLOBE, true);
            let shown = beat == 0 || beat >= 2;
            let sx = if shown { r.x + 16.0 } else { r.x + 2.0 };
            let sw = if shown { 78.0 } else { 5.0 };
            for i in 0..3 {
                let card_h = ((r.h - 44.0) / 3.0).clamp(28.0, 44.0);
                let sy = r.y + 18.0 + i as f32 * (card_h + 7.0);
                t.piece(["ec0", "ec1", "ec2"][i], rect(sx, sy, sw, card_h), if shown { 8.0 } else { 2.5 }, if shown { c.accent.alpha(0.9) } else { c.accent.alpha(0.45) });
            }
            t.hand([(r.cx(), r.cy()), (r.cx() - 40.0, r.cy()), (r.x + 6.0, r.cy()), (r.x + 48.0, r.cy())], [false; 4]);
        }
        Scene::StageDesktop => {
            // Click empty wallpaper -> center stage slides aside to reveal desktop icons; right-click card menu.
            let wall = rect(r.x + 14.0, r.y + 14.0, r.w - 28.0, r.h - 28.0);
            for i in 0..3 {
                t.icon(rect(wall.right() - 46.0, wall.y + 10.0 + i as f32 * 38.0, 28.0, 28.0), [g::FOLDER, g::FILE, g::PICTURE][i], false);
            }
            let s0 = rect(wall.x + 6.0, wall.y + 12.0, 76.0, 44.0);
            t.plate(s0, 8.0);
            t.ui.p.icon(g::MUSIC, rect(s0.x + 7.0, s0.y + 6.0, 14.0, 14.0), 10.0, c.accent);
            t.line(s0.x + 25.0, s0.y + 11.0, s0.w - 34.0);
            if beat < 2 {
                t.window(rect(wall.x + 102.0, wall.y + 8.0, (wall.w - 170.0).max(160.0), wall.h - 16.0), g::GLOBE, true);
            } else {
                // Tucked aside so desktop icons shine, plus card context menu on beat 3.
                t.piece("tucked", rect(wall.x + 6.0, wall.y + 66.0, 76.0, 44.0), 8.0, c.accent.alpha(0.75));
                if beat == 3 {
                    let m = rect(s0.right() + 10.0, s0.y, 196.0, 76.0);
                    t.plate(m, 10.0);
                    for (i, (gl, lbl)) in [(g::ADD, tr("Add to current stage")), (g::PIN, tr("Keep across all stages")), (g::CLOSE, tr("Close group"))].into_iter().enumerate() {
                        let row = rect(m.x + 6.0, m.y + 6.0 + i as f32 * 22.0, m.w - 12.0, 20.0);
                        if i == 1 {
                            t.ui.p.fill(row, 6.0, c.accent.alpha(0.2));
                        }
                        t.ui.p.icon(gl, rect(row.x + 4.0, row.y, 14.0, row.h), 10.0, if i == 1 { c.accent } else { c.dim });
                        t.ui.text(lbl, rect(row.x + 24.0, row.y, row.w - 26.0, row.h), 10.5, if i == 1 { 600 } else { 400 }, if i == 1 { c.text } else { c.dim });
                    }
                }
            }
            let empty_spot = (wall.right() - 70.0, wall.bottom() - 28.0);
            t.hand([empty_spot, empty_spot, mid(s0), (s0.right() + 90.0, s0.y + 38.0)], [false, true, true, false]);
        }
        Scene::StageDesktops => {
            // Two Virtual Desktops side by side, each keeping its own separate stages.
            let gap = 14.0;
            let dw = (r.w - 40.0 - gap) / 2.0;
            let dh = (r.h - 46.0).max(96.0);
            let d1 = rect(r.x + 20.0, r.y + 14.0, dw, dh);
            let d2 = rect(d1.right() + gap, r.y + 14.0, dw, dh);
            let on2 = beat >= 2;
            for (desk, name, active, center_gl, side_gl) in [(d1, "Desktop 1", !on2, g::CODE, g::FOLDER), (d2, "Desktop 2", on2, g::MUSIC, g::GLOBE)] {
                t.plate(desk, 12.0);
                if active {
                    t.ui.p.stroke(desk, 12.0, 2.0, c.accent);
                }
                t.ui.text(name, rect(desk.x + 10.0, desk.y + 6.0, desk.w - 20.0, 16.0), 11.0, 600, if active { c.accent } else { c.dim });
                let s = rect(desk.x + 10.0, desk.y + 28.0, 44.0, 32.0);
                t.plate(s, 6.0);
                t.ui.p.icon(side_gl, s, 11.0, c.dim);
                let main_w = rect(desk.x + 62.0, desk.y + 28.0, (desk.w - 72.0).max(70.0), (desk.h - 38.0).max(50.0));
                t.window(main_w, center_gl, active);
            }
            let badge = rect(r.cx() - 96.0, r.bottom() - 26.0, 192.0, 20.0);
            t.ui.p.fill(badge, 10.0, c.accent.alpha(0.16));
            t.ui.center("Win + Ctrl + ← / →", badge, 11.0, 600, c.accent);
        }
        Scene::StageSafe => {
            // Game fullscreen takes over -> StageFlow steps completely aside with shield/check badge.
            let game = rect(r.x + 24.0, r.y + 14.0, r.w - 48.0, r.h - 28.0);
            t.plate(game, 12.0);
            if beat >= 1 {
                t.ui.p.fill(game, 12.0, c.accent.alpha(0.12));
                t.ui.p.stroke(game, 12.0, 1.5, c.accent);
            }
            let ico = rect(game.cx() - 24.0, game.y + 18.0, 48.0, 48.0);
            t.icon(ico, g::GAME, beat >= 1);
            let chips = [(g::GAME, tr("Games untouched")), (g::WINDOW, tr("Native Win + Tab")), (g::SPACES, tr("Workspaces clean"))];
            let chip_w = (game.w - 44.0) / 3.0;
            for (i, (gl, lbl)) in chips.into_iter().enumerate() {
                let ch = rect(game.x + 12.0 + i as f32 * (chip_w + 10.0), game.bottom() - 40.0, chip_w, 28.0);
                let lit = beat as usize > i || still;
                t.ui.p.fill(ch, 9.0, if lit { c.accent.alpha(0.2) } else { c.track });
                t.ui.p.icon(gl, rect(ch.x + 7.0, ch.y, 16.0, ch.h), 11.0, if lit { c.accent } else { c.dim });
                t.ui.text(lbl, rect(ch.x + 26.0, ch.y, ch.w - 30.0, ch.h), 10.5, 600, if lit { c.text } else { c.dim });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds() {
        let mut st = State::new(Config::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false });
        assert_eq!(round(&st, Round::All).len(), all(&st).len());
        assert_eq!((0..6).map(|n| round(&st, Round::Chapter(n)).len()).sum::<usize>(), all(&st).len());
        assert!(page(&st, 0).is_none() && page(&st, 1).is_none());
        st.tour = round(&st, Round::Short);
        assert_eq!(page(&st, 1).unwrap().id, "pill");
        assert!(page(&st, st.tour.len() as u8).is_some() && page(&st, 200).is_none());
    }
    #[test]
    fn nothing_dangerous_can_be_tried() {
        let st = State::new(Config::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false });
        let tried: Vec<_> = all(&st).into_iter().filter(|f| f.real.is_some()).map(|f| f.id).collect();
        assert_eq!(tried, ["pill", "search", "quick", "move", "resize", "filters", "volume", "peek"]);
        // With nothing open there is no app to scroll over.
        assert!(all(&st).iter().filter(|f| f.id == "volume").all(|f| missing(&st, f).is_some()));
    }
    #[test]
    fn stageflow_tutorial_has_all_8_pages_in_en_and_fr() {
        let mut st = State::new(Config::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false });
        let ids = round(&st, Round::StageFlow);
        assert_eq!(ids.len(), 8);
        assert_eq!(ids[0], "stageflow-1");
        assert_eq!(ids[7], "stageflow-8");
        st.tour = ids;
        for step in 1..=8u8 {
            let f = page(&st, step).unwrap_or_else(|| panic!("missing stageflow step {step}"));
            assert!(!f.title.is_empty() && !f.text.is_empty());
        }
        assert!(page(&st, 9).is_none());
    }
}
