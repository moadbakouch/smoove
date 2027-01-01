//! The wallpaper pill when it is open: clean grid, direct apply on click, per-thumbnail settings, and slim live playback bar.
use crate::live::{to_place, to_zoom, Reel};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::rgb;
use smooth_core::i18n::tr;
use smooth_core::live::{lies, Film, Fit, On, SPEEDS};
use smooth_core::{rect, Rect};
use smooth_platform::wallpaper::WallpaperFit;

const ROW: f32 = 88.0;
const PREVIEW: f32 = 180.0;
/// A label and what is set below it.
const SETTING: f32 = 62.0;
/// Slim playback card: scrubber + transport controls only (no filename or status clutter).
const CARD: f32 = 74.0;

pub fn height(st: &State) -> f32 {
    if st.film_edit().is_some() {
        640.0
    } else if st.image_edit().is_some() {
        460.0
    } else if st.cfg.wallpaper.films.is_empty() {
        440.0
    } else {
        530.0
    }
}
fn time(secs: f64) -> String {
    smooth_core::preview::format_media_time((secs.max(0.0) * 1000.0) as u64)
}
fn percent(v: f32) -> String {
    format!("{} %", (v * 100.0).round())
}

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    if let Some((f, runs)) = st.film_edit() {
        return edit(ui, a, f, runs);
    }
    if let Some((path, fit, on)) = st.image_edit() {
        return edit_image(ui, a, path, fit, on);
    }

    // Compact header: Wallpaper + optional reset folder + folder picker + settings gear.
    let mut head = a.cut_top(28.0);
    a.cut_top(8.0);
    let gear = head.cut_right(28.0).center(28.0, 28.0);
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::OpenSetting(Page::Look, "Wallpaper")).tip = Some(tr("Settings").into());
    head.cut_right(4.0);
    let folder = st.cfg.wallpaper.folder.as_str();
    let fold_tip =
        if folder.is_empty() { tr("Choose folder…").to_string() } else { std::path::Path::new(folder).file_name().map_or_else(|| folder.to_string(), |n| n.to_string_lossy().into_owned()) };
    let fold_btn = head.cut_right(28.0).center(28.0, 28.0);
    ui.icon_button(fold_btn, g::FOLDER, tr("Choose folder…"), Act::Film(Reel::Folder)).tip = Some(fold_tip);
    if !folder.is_empty() {
        head.cut_right(4.0);
        let reset = head.cut_right(28.0).center(28.0, 28.0);
        ui.icon_button(reset, g::RESTART, tr("Use the usual folders"), Act::Film(Reel::NoFolder)).tip = Some(tr("Use the usual folders").into());
    }
    ui.text(tr("Wallpaper"), head, 15.0, 600, ui.c.text);

    if let Some(f) = st.film(ui.ctx.monitor) {
        player(ui, a.cut_top(CARD), f);
        a.cut_top(10.0);
    }

    if st.wallpapers.is_empty() {
        ui.empty(a, g::PICTURE, tr("No pictures or videos here"), tr("Choose a folder that has some."));
    } else {
        ui.out.body = Some((a, st.wallpapers.len().div_ceil(3) as f32 * ROW));
    }
}

/// Slim playback controls for the active live wallpaper (no filename or status clutter).
fn player(ui: &mut Ui, r: Rect, f: &Film) {
    let (st, c) = (ui.st, ui.c);
    ui.p.fill(r, 14.0, c.card);
    let mut a = r.inset(12.0, 8.0);

    let mut line = a.cut_top(20.0);
    let (pos, len) = st.film_keys(f).iter().find_map(|k| st.films.at.get(k)).copied().unwrap_or_default();
    let v = ui.held(&Slide::FilmSeek, if len > 0.0 { (pos / len) as f32 } else { 0.0 });
    ui.text(&time(len * v as f64), line.cut_left(42.0), 11.5, 400, c.dim);
    ui.right(&time(len), line.cut_right(42.0), 11.5, 400, c.dim);
    let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
    ui.track("film-seek", bar, |v| rect(bar.x, bar.y, 4.0 + (bar.w - 4.0) * v, 4.0), c.accent, Some((5.0, c.accent.mix(c.text, 0.3))), false, &Slide::FilmSeek, v);
    let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::FilmSeek));
    (s.role, s.glow, s.value) = (Role::Slider, None, v);

    a.cut_top(6.0);
    let mut keys = a.cut_top(32.0);
    let key = |ui: &mut Ui, r: Rect, gl, label: &str, what| ui.icon_button(r.center(32.0, 32.0), gl, label, Act::Film(what)).tip = Some(label.into());
    let (gl, label) = sound(f);
    key(ui, keys.cut_left(32.0), gl, label, Reel::Mute);
    key(ui, keys.cut_right(32.0), g::CLOSE, tr("Stop the video"), Reel::Stop);

    let cells = keys.center((7.0f32 * 38.0).min(keys.w), 32.0).columns(7, 0.0);
    let small = |ui: &mut Ui, r: Rect, t: &str, label: &str, by| {
        ui.center(t, r, 12.0, 600, ui.c.dim);
        ui.spot(r.center(36.0, 32.0), label, 16.0, Act::Film(Reel::Step(by))).tip = Some(label.into());
    };
    key(ui, cells[0], g::PREV, tr("Previous video"), Reel::Beside(-1));
    small(ui, cells[1], "−10", tr("Back 10 seconds"), -10);
    small(ui, cells[2], "−5", tr("Back 5 seconds"), -5);
    let (gl, label) = if f.stopped { (g::PLAY, tr("Play")) } else { (g::PAUSE, tr("Pause")) };
    let b = cells[3].center(32.0, 32.0);
    ui.p.fill(b, 16.0, c.accent);
    ui.p.icon(gl, b, 14.0, c.on_accent);
    ui.spot(b, label, 16.0, Act::Film(Reel::Play));
    small(ui, cells[4], "+5", tr("Forward 5 seconds"), 5);
    small(ui, cells[5], "+10", tr("Forward 10 seconds"), 10);
    key(ui, cells[6], g::NEXT, tr("Next video"), Reel::Beside(1));
}

/// Where the picture lies between two ends: a thin line, as nothing here is more or less.
fn place(ui: &mut Ui, r: Rect, v: f32, name: &str, what: Slide) {
    let (c, v) = (ui.c, ui.held(&what, v));
    let bar = rect(r.x + 7.0, r.cy() - 2.0, r.w - 14.0, 4.0);
    ui.track(name, bar, |v| rect(bar.x, bar.y, 4.0 + (bar.w - 4.0) * v, 4.0), c.accent, Some((7.0, c.accent)), false, &what, v);
    let s = ui.spot(rect(bar.x, r.y, bar.w, r.h), name, 0.0, Act::Slide(what));
    (s.role, s.glow, s.value) = (Role::Slider, None, v);
}
fn sound(f: &Film) -> (char, &'static str) {
    if f.muted {
        (g::MUTE, tr("Sound on"))
    } else {
        (g::VOLUME[2], tr("Mute"))
    }
}

/// How a film lies on the screen it is for: that screen's size, and the picture of the film if it is there already.
fn screen_of(ui: &Ui, f: &Film) -> (f32, f32) {
    let all = &ui.st.films.screens;
    let size = match &f.on {
        On::Span => {
            let edge = |low: fn(&smooth_core::live::Screen) -> i32, high: fn(&smooth_core::live::Screen) -> i32| {
                (all.iter().map(|s| high(&s.1)).max().unwrap_or(0) - all.iter().map(|s| low(&s.1)).min().unwrap_or(0)) as f32
            };
            Some((edge(|s| s.x, |s| s.x + s.w), edge(|s| s.y, |s| s.y + s.h)))
        }
        On::Screen(n) => all.iter().find(|s| s.1.name == *n).map(|s| (s.1.w as f32, s.1.h as f32)),
        On::All => all.iter().find(|s| s.0 == ui.ctx.monitor).or(all.first()).map(|s| (s.1.w as f32, s.1.h as f32)),
    };
    size.filter(|s| s.0 > 0.0 && s.1 > 0.0).unwrap_or((16.0, 9.0))
}
/// Can the picture be moved sideways, and up and down?
fn room(ui: &Ui, f: &Film) -> (bool, bool) {
    let b = ui.st.icon(&format!("film:{}", f.path));
    let film = b.map_or((16.0, 9.0), |b| (b.w as f32, b.h as f32));
    let (_, _, w, h) = lies(f, film, screen_of(ui, f));
    ((w - 1.0).abs() > 0.01, (h - 1.0).abs() > 0.01)
}

fn edit(ui: &mut Ui, mut a: Rect, f: &Film, runs: bool) {
    let c = ui.c;
    let mut head = a.cut_top(32.0);
    ui.icon_button(head.cut_left(32.0), g::BACK, tr("Back"), Act::Film(Reel::Back));
    head.cut_left(8.0);
    ui.text(tr("Wallpaper options"), head, 15.0, 600, c.text);
    a.cut_top(8.0);
    // The screen, and the film on it as it will be.
    let (sw, sh) = screen_of(ui, f);
    let all = a.cut_top(PREVIEW);
    a.cut_top(12.0);
    let k = (all.w / sw).min(all.h / sh);
    let r = all.center(sw * k, sh * k);
    ui.p.fill(r, 10.0, rgb(0x000000));
    match ui.st.icon(&format!("film:{}", f.path)) {
        Some(b) => {
            let (x, y, w, h) = lies(f, (b.w as f32, b.h as f32), (sw, sh));
            ui.p.image_at(&b, rect(r.x + x * r.w, r.y + y * r.h, w * r.w, h * r.h), r, 10.0);
        }
        None => ui.p.icon(g::FILM, r, 30.0, rgb(0xffffff).alpha(0.5)),
    }
    if f.on == On::Span {
        let s = &ui.st.films.screens;
        let (x, y) = (s.iter().map(|s| s.1.x).min().unwrap_or(0), s.iter().map(|s| s.1.y).min().unwrap_or(0));
        for (_, s) in s {
            ui.p.stroke(rect(r.x + (s.x - x) as f32 * k, r.y + (s.y - y) as f32 * k, s.w as f32 * k, s.h as f32 * k).inset(1.0, 1.0), 4.0, 2.0, rgb(0xffffff).alpha(0.7));
        }
    }
    ui.p.stroke(r, 10.0, 1.0, c.line);
    let mut foot = a.cut_bottom(36.0);
    a.cut_bottom(10.0);
    if runs {
        let half = foot.cut_left((foot.w - 8.0) / 2.0);
        foot.cut_left(8.0);
        ui.button(half, None, tr("Stop the video"), Kind::Normal, Act::Film(Reel::Stop));
        ui.button(foot, None, tr("Done"), Kind::Primary, Act::Film(Reel::Back));
    } else {
        ui.button(foot, None, tr("Set as wallpaper"), Kind::Primary, Act::Film(Reel::Put));
    }
    ui.out.body = Some((a, settings_height(ui, f)));
}

fn edit_image(ui: &mut Ui, mut a: Rect, path: &str, fit: WallpaperFit, on: Option<&str>) {
    let c = ui.c;
    let mut head = a.cut_top(32.0);
    ui.icon_button(head.cut_left(32.0), g::BACK, tr("Back"), Act::Film(Reel::Back));
    head.cut_left(8.0);
    ui.text(tr("Wallpaper options"), head, 15.0, 600, c.text);
    a.cut_top(8.0);

    let all = a.cut_top(PREVIEW);
    a.cut_top(12.0);
    let r = all.center((all.h * 16.0 / 9.0).min(all.w), all.h);
    ui.p.fill(r, 10.0, rgb(0x000000));
    match ui.st.icon(&format!("wall:{path}")) {
        Some(b) => ui.p.image(&b, r, 10.0, 1.0),
        None => ui.p.icon(g::PICTURE, r, 30.0, rgb(0xffffff).alpha(0.5)),
    }
    ui.p.stroke(r, 10.0, 1.0, c.line);

    let foot = a.cut_bottom(36.0);
    a.cut_bottom(10.0);
    ui.button(foot, None, tr("Set as wallpaper"), Kind::Primary, Act::Film(Reel::ImageApply));

    ui.text(tr("Framing"), a.cut_top(20.0), 12.5, 600, c.dim);
    a.cut_top(4.0);
    let row1 = [(tr("Fill"), WallpaperFit::Fill), (tr("Fit"), WallpaperFit::Fit), (tr("Stretch"), WallpaperFit::Stretch)];
    ui.segments(a.cut_top(32.0), &row1.map(|(l, x)| (l.to_string(), fit == x, Act::Film(Reel::ImageFit(x)))));
    a.cut_top(6.0);
    let row2 = [(tr("Tile"), WallpaperFit::Tile), (tr("Center"), WallpaperFit::Center), (tr("Span"), WallpaperFit::Span)];
    ui.segments(a.cut_top(32.0), &row2.map(|(l, x)| (l.to_string(), fit == x, Act::Film(Reel::ImageFit(x)))));

    let screens = &ui.st.films.screens;
    if screens.len() > 1 {
        a.cut_top(12.0);
        ui.text(tr("Screen"), a.cut_top(20.0), 12.5, 600, c.dim);
        a.cut_top(4.0);
        let few = screens.len() < 4;
        let mut v = vec![(tr("All screens").to_string(), on.is_none(), Act::Film(Reel::ImageOn(None)))];
        v.extend(screens.iter().enumerate().map(|(i, s)| {
            let label = if few { format!("{} {}", tr("Screen"), i + 1) } else { (i + 1).to_string() };
            (label, on == Some(s.1.name.as_str()), Act::Film(Reel::ImageOn(Some(s.1.name.clone()))))
        }));
        ui.segments(a.cut_top(32.0), &v);
    }
}

fn settings_height(ui: &Ui, f: &Film) -> f32 {
    let (x, y) = room(ui, f);
    let n = 3 + (f.fit != Fit::Stretch) as usize + x as usize + y as usize + (ui.st.films.screens.len() > 1) as usize;
    n as f32 * SETTING + 50.0
}

pub fn body(ui: &mut Ui) {
    let a = ui.p.area();
    match ui.st.film_edit() {
        Some((f, _)) => settings(ui, a, f),
        None if ui.st.image_edit().is_none() => list(ui, a),
        None => {}
    }
}
fn settings(ui: &mut Ui, mut a: Rect, f: &Film) {
    let c = ui.c;
    let mut row = |ui: &mut Ui, name: &str, value: &str| {
        let mut r = a.cut_top(SETTING);
        let mut h = r.cut_top(20.0);
        if !value.is_empty() {
            ui.right(value, h.cut_right(60.0), 12.0, 400, c.dim);
        }
        ui.text(name, h, 12.5, 600, c.dim);
        r.cut_top(2.0);
        r.cut_top(32.0)
    };
    let r = row(ui, tr("Framing"), "");
    let fits = [(tr("Fill"), Fit::Fill), (tr("Fit"), Fit::Whole), (tr("Stretch"), Fit::Stretch)];
    ui.segments(r, &fits.map(|(l, x)| (l.to_string(), f.fit == x, Act::Film(Reel::Fit(x)))));
    if f.fit != Fit::Stretch {
        let r = row(ui, tr("Zoom"), &percent(f.zoom));
        ui.slider(r, to_zoom(f.zoom), Some(g::ZOOM), tr("Zoom"), Slide::FilmZoom);
    }
    let (x, y) = room(ui, f);
    if x {
        let r = row(ui, tr("Left or right"), "");
        place(ui, r, to_place(f.x), tr("Left or right"), Slide::FilmX);
    }
    if y {
        let r = row(ui, tr("Up or down"), "");
        place(ui, r, to_place(f.y), tr("Up or down"), Slide::FilmY);
    }
    let screens = &ui.st.films.screens;
    if screens.len() > 1 {
        let r = row(ui, tr("Screen"), "");
        let few = screens.len() < 4;
        let mut v = vec![(tr("All screens").to_string(), f.on == On::All, Act::Film(Reel::On(On::All))), (tr("Across all").to_string(), f.on == On::Span, Act::Film(Reel::On(On::Span)))];
        v.extend(screens.iter().enumerate().map(|(i, s)| {
            let on = On::Screen(s.1.name.clone());
            (if few { format!("{} {}", tr("Screen"), i + 1) } else { (i + 1).to_string() }, f.on == on, Act::Film(Reel::On(on)))
        }));
        ui.segments(r, &v);
    }
    let r = row(ui, tr("Speed"), "");
    ui.segments(r, &SPEEDS.map(|s| (format!("{s}×"), (f.speed - s).abs() < 0.01, Act::Film(Reel::Speed(s)))));
    let mut r = row(ui, tr("Sound"), &if f.muted { tr("Off").to_string() } else { percent(f.volume) });
    let (gl, label) = sound(f);
    ui.icon_button(r.cut_left(32.0), gl, label, Act::Film(Reel::Mute)).tip = Some(label.into());
    r.cut_left(8.0);
    ui.slider(r, if f.muted { 0.0 } else { f.volume }, None, tr("Volume"), Slide::FilmVolume);
    let mut r = a.cut_top(44.0);
    ui.toggle(r, 2.0, 12.0, f.again, tr("Repeat"), Act::Film(Reel::Again));
    r.cut_right(54.0);
    ui.text(tr("Repeat"), rect(r.x + 2.0, r.y + 3.0, r.w, 20.0), 13.0, 600, c.text);
    ui.text(tr("Off: the next video of the folder follows"), rect(r.x + 2.0, r.y + 22.0, r.w, 17.0), 11.5, 400, c.dim);
}

fn list(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let screen = st.films.screens.iter().find(|s| s.0 == ui.ctx.monitor).map_or("", |s| s.1.name.as_str());
    let here = st.cfg.wallpaper.at(screen).map(|i| st.cfg.wallpaper.films[i].path.as_str());
    for row in st.wallpapers.chunks(3) {
        for (p, r) in row.iter().zip(a.cut_top(ROW).columns(3, 8.0)) {
            let r = rect(r.x, r.y, r.w, r.h - 8.0);
            let film = st.films.moving.contains(p);
            let on = *p == here.unwrap_or(&st.wallpaper_now);
            // Clicking any wallpaper (video or image) applies it directly.
            let act = if film { Act::Film(Reel::PlayPath(p.clone())) } else { Act::Wallpaper(p.clone()) };
            let s = ui.spot(r, tr("Wallpaper"), 12.0, act);
            s.role = Role::Radio(on);

            // Settings gear button overlaid in the top-right corner of every thumbnail (videos and images).
            let gear_r = rect(r.right() - 28.0, r.y + 6.0, 22.0, 22.0);
            let gear_act = if film { Act::Film(Reel::Choose(p.clone())) } else { Act::Film(Reel::ImageEdit(p.clone())) };
            ui.spot(gear_r, tr("Wallpaper options"), 11.0, gear_act).tip = Some(tr("Options").into());

            // Out of sight there is nothing to load or to draw.
            if !ui.p.sees(r) {
                continue;
            }
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.p.fill(r, 12.0, c.card),
            }
            if film {
                let m = rect(r.x + 6.0, r.y + 6.0, 22.0, 22.0);
                ui.p.fill(m, 11.0, rgb(0x000000).alpha(0.55));
                ui.p.icon(g::PLAY, m, 10.5, rgb(0xffffff));
            }
            ui.p.fill(gear_r, 11.0, rgb(0x000000).alpha(0.55));
            ui.p.icon(g::SETTINGS, gear_r, 11.5, rgb(0xffffff));
            if on {
                ui.p.stroke(r.inset(1.0, 1.0), 11.0, 2.0, c.accent);
                let mark = rect(r.right() - 24.0, r.bottom() - 24.0, 18.0, 18.0);
                ui.p.circle(mark.cx(), mark.cy(), 9.0, c.accent);
                ui.p.icon(g::CHECK, mark, 10.0, c.on_accent);
            }
        }
    }
}
