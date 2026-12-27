//! Post-update interactive feature tour for Smoove 0.4.0:
//! introduces App Folders, Flow-Launcher-style Smart Search, and the rebuilt Workspaces system.
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const SIZE: (f32, f32) = (600.0, 470.0);
pub const STEPS: u8 = 5;

pub fn draw(ui: &mut Ui, step: u8) {
    let step = step.min(STEPS - 1);
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(30.0, 26.0);

    // Top row: version badge on the left, Skip always visible on the right.
    let mut top = a.cut_top(28.0);
    let skip_lbl = tr("Skip");
    let skip_w = ui.p.measure(skip_lbl, 12.5, 600) + 24.0;
    ui.button(top.cut_right(skip_w), None, skip_lbl, Kind::Quiet, Act::TourSkip);

    let pill_lbl = format!("{} 0.4", tr("What's new in"));
    let pill_w = ui.p.measure(&pill_lbl, 11.5, 600) + 20.0;
    let badge_r = top.cut_left(pill_w).center(pill_w, 24.0);
    ui.p.fill(badge_r, 12.0, c.accent.alpha(0.16));
    ui.center(&pill_lbl, badge_r, 11.5, 600, c.accent);
    a.cut_top(12.0);

    // Bottom navigation footer: clickable step dots on left, Back + Next/Done on right.
    let mut foot = a.cut_bottom(38.0);
    a.cut_bottom(12.0);
    let mut dx = foot.x;
    for i in 0..STEPS {
        let on = i == step;
        let w = if on { 22.0 } else { 8.0 };
        let dot_r = rect(dx, foot.cy() - 4.0, w, 8.0);
        ui.p.fill(dot_r, 4.0, if on { c.accent } else { c.track });
        let hit = rect(dx - 3.0, foot.y + 4.0, w + 6.0, foot.h - 8.0);
        let lbl = tr("Step {}").replace("{}", &(i + 1).to_string());
        let s = ui.spot(hit, &lbl, 8.0, Act::Open(What::Tour(i)));
        s.role = Role::Radio(on);
        s.glow = Some(8.0);
        dx += w + 7.0;
    }

    let next_lbl = match step {
        0 => tr("Start tour"),
        s if s + 1 >= STEPS => tr("Finish"),
        _ => tr("Next"),
    };
    let next_w = (ui.p.measure(next_lbl, 13.0, 600) + 36.0).max(116.0);
    let next_act = if step + 1 < STEPS { Act::Open(What::Tour(step + 1)) } else { Act::TourSkip };
    ui.button(foot.cut_right(next_w), None, next_lbl, Kind::Primary, next_act);
    if step > 0 {
        foot.cut_right(8.0);
        let back_w = (ui.p.measure(tr("Back"), 13.0, 600) + 28.0).max(84.0);
        ui.button(foot.cut_right(back_w), None, tr("Back"), Kind::Normal, Act::Open(What::Tour(step - 1)));
    }

    match step {
        0 => draw_overview(ui, a),
        1 => draw_folders(ui, a),
        2 => draw_smart_search(ui, a),
        3 => draw_workspaces(ui, a),
        _ => draw_ready(ui, a),
    }
    let _ = st;
}

fn draw_overview(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    let mut hero = a.cut_top(52.0);
    mark(ui, hero.cut_left(44.0).center(42.0, 42.0));
    hero.cut_left(14.0);
    ui.text(tr("Welcome to Smoove 0.4"), rect(hero.x, hero.y, hero.w, 28.0), 22.0, 600, c.text);
    ui.text(tr("A quick look at the biggest new features — takes under a minute."), rect(hero.x, hero.y + 29.0, hero.w, 20.0), 13.0, 400, c.dim);
    a.cut_top(18.0);

    let cards: [(char, &str, &str, Act); 3] = [
        (g::FOLDER, tr("App Folders & Smart Search"), tr("Group games, apps, and links into clean bar menus — and find EXEs or shortcuts instantly without browsing."), Act::Open(What::Tour(1))),
        (g::SPACES, tr("Workspaces, rebuilt"), tr("Save and restore window layouts across screens reliably, launch missing apps automatically, and keep focus clean."), Act::Open(What::Tour(3))),
        (g::BELL, tr("Overhauled Notification Center"), tr("Persistent notification history, app grouping, snooze, and native inline replies built right into Smoove."), Act::Open(What::Tour(1))),
    ];

    for (glyph, title, desc, act) in cards {
        let r = a.cut_top(76.0).inset(0.0, 4.0);
        ui.card(r);
        ui.spot(r, title, 16.0, act);
        let mut q = r.inset(14.0, 10.0);
        let ico = q.cut_left(38.0).center(38.0, 38.0);
        ui.p.fill(ico, 11.0, c.accent.alpha(0.15));
        ui.p.icon(glyph, ico, 17.0, c.accent);
        q.cut_left(14.0);
        ui.p.icon(g::RIGHT, q.cut_right(18.0).center(16.0, 16.0), 12.0, c.faint);
        ui.text(title, rect(q.x, q.y + 2.0, q.w, 20.0), 14.0, 600, c.text);
        ui.para(desc, rect(q.x, q.y + 23.0, q.w, 34.0), 12.0, c.dim);
    }
}

fn draw_folders(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    title_block(ui, &mut a, tr("App Folders"), tr("Organise apps, games, shortcuts, and web links into drop-up menus on your bar."));

    // Mini visual illustration: bar pill + drop-up menu with pagination dots.
    let art = a.cut_top(134.0);
    ui.card(art);
    let mut inner = art.inset(14.0, 12.0);
    // Left side: floating drop-up menu preview.
    let menu_r = rect(inner.x + 12.0, inner.y, 210.0, 82.0);
    ui.p.fill(menu_r, 12.0, c.raised);
    ui.p.stroke(menu_r, 12.0, 1.0, c.line);
    for (idx, (gl, name, active)) in [(g::GAME, "Elden Ring", true), (g::GAME, "Rocket League", false), (g::CODE, "VS Code", false)].into_iter().enumerate() {
        let row = rect(menu_r.x + 6.0, menu_r.y + 6.0 + idx as f32 * 20.0, menu_r.w - 12.0, 18.0);
        if active {
            ui.p.fill(row, 6.0, c.accent);
        }
        ui.p.icon(gl, rect(row.x + 6.0, row.y + 2.0, 14.0, 14.0), 10.5, if active { c.on_accent } else { c.dim });
        ui.text(name, rect(row.x + 26.0, row.y, row.w - 30.0, 18.0), 11.0, if active { 600 } else { 400 }, if active { c.on_accent } else { c.text });
    }
    // Pagination dots inside preview menu.
    for i in 0..3 {
        ui.p.circle(menu_r.cx() - 10.0 + i as f32 * 10.0, menu_r.bottom() - 7.0, if i == 0 { 2.6 } else { 2.1 }, if i == 0 { c.text } else { c.faint });
    }
    // Simulated bar pill right underneath.
    let bar_r = rect(inner.x + 12.0, menu_r.bottom() + 6.0, 210.0, 24.0);
    ui.p.fill(bar_r, 12.0, c.track);
    let active_pill = rect(bar_r.x + 4.0, bar_r.y + 3.0, 74.0, 18.0);
    ui.p.fill(active_pill, 9.0, c.accent.alpha(0.22));
    ui.p.icon(g::GAME, rect(active_pill.x + 6.0, active_pill.y + 2.0, 14.0, 14.0), 10.0, c.accent);
    ui.text(tr("Games"), rect(active_pill.x + 22.0, active_pill.y, 48.0, 18.0), 10.5, 600, c.text);
    ui.p.icon(g::CODE, rect(bar_r.x + 88.0, bar_r.y + 5.0, 14.0, 14.0), 10.0, c.dim);
    ui.text("Dev", rect(bar_r.x + 106.0, bar_r.y + 3.0, 38.0, 18.0), 10.5, 400, c.dim);

    // Right side of illustration: concise bullet points.
    inner.cut_left(240.0);
    bullets(
        ui,
        inner,
        &[(g::FOLDER, tr("Hover or click any folder on the bar")), (g::BRUSH, tr("Display as Icon, Label, or Both with custom icons")), (g::KEYBOARD, tr("Scroll or use arrow keys across pages"))],
    );

    a.cut_top(14.0);
    let on_bar = st.cfg.bar.order.contains(&Island::Folders);
    let mut act_r = a.cut_top(38.0);
    let toggle_lbl = if on_bar { tr("Folders on bar") } else { tr("Show Folders on bar") };
    let tw = ui.p.measure(toggle_lbl, 13.0, 600) + 54.0;
    ui.button(
        act_r.cut_left(tw),
        Some(if on_bar { g::CHECK } else { g::ADD }),
        toggle_lbl,
        if on_bar { Kind::Normal } else { Kind::Primary },
        Act::Set(Rc::new(move |cfg| {
            if cfg.bar.order.contains(&Island::Folders) {
                cfg.bar.order.retain(|i| *i != Island::Folders);
            } else {
                let pos = cfg.bar.order.iter().position(|i| *i == Island::Apps).map_or(cfg.bar.order.len(), |i| i + 1);
                cfg.bar.order.insert(pos, Island::Folders);
            }
        })),
    );
    act_r.cut_left(10.0);
    let open_lbl = tr("Open App folders");
    let ow = ui.p.measure(open_lbl, 13.0, 600) + 54.0;
    ui.button(act_r.cut_left(ow), Some(g::FOLDER), open_lbl, Kind::Normal, Act::TourTryFolders(false));
}

fn draw_smart_search(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    title_block(ui, &mut a, tr("Smart Search in Folders"), tr("Find games and apps in your folders like Flow Launcher — no manual browsing."));

    // Mini visual illustration: Smart Search box + EXE/Shortcut priority + All files fallback.
    let art = a.cut_top(142.0);
    ui.card(art);
    let mut inner = art.inset(14.0, 12.0);
    let box_r = rect(inner.x, inner.y, 246.0, 118.0);
    // Search input mock
    let field_r = rect(box_r.x, box_r.y, box_r.w, 26.0);
    ui.p.fill(field_r, 8.0, c.raised);
    ui.p.stroke(field_r, 8.0, 1.0, c.accent.alpha(0.6));
    ui.p.icon(g::SEARCH, rect(field_r.x + 6.0, field_r.y + 5.0, 16.0, 16.0), 11.0, c.accent);
    ui.text("elden ring", rect(field_r.x + 26.0, field_r.y, 120.0, 26.0), 11.5, 400, c.text);
    // Mode chip inside mock
    let mode_r = rect(field_r.right() - 86.0, field_r.y + 4.0, 82.0, 18.0);
    ui.p.fill(mode_r, 6.0, c.accent.alpha(0.18));
    ui.center(tr("Apps & EXEs"), mode_r, 9.5, 600, c.accent);

    // Ranked hit mocks
    for (idx, (title, sub, badge, hi)) in [("Elden Ring", r"D:\Games\Elden Ring\Game", "EXE", true), ("Elden Ring", r"Desktop", tr("Shortcut"), false)].into_iter().enumerate() {
        let rr = rect(box_r.x, field_r.bottom() + 6.0 + idx as f32 * 30.0, box_r.w, 27.0);
        if hi {
            ui.p.fill(rr, 7.0, c.raised);
        }
        ui.p.icon(g::GAME, rect(rr.x + 6.0, rr.y + 6.0, 15.0, 15.0), 11.0, if hi { c.accent } else { c.dim });
        ui.text(title, rect(rr.x + 26.0, rr.y + 2.0, 140.0, 13.0), 11.0, 600, c.text);
        ui.text(sub, rect(rr.x + 26.0, rr.y + 14.0, 150.0, 11.0), 9.5, 400, c.faint);
        let br = rect(rr.right() - 52.0, rr.y + 5.0, 46.0, 16.0);
        ui.p.fill(br, 5.0, c.track);
        ui.center(badge, br, 9.0, 600, c.dim);
    }
    // Fallback hint bar
    let fb_r = rect(box_r.x, box_r.bottom() - 20.0, 124.0, 19.0);
    ui.p.fill(fb_r, 6.0, c.track);
    ui.center(tr("Search in files"), fb_r, 9.5, 600, c.dim);

    inner.cut_left(262.0);
    bullets(
        ui,
        inner,
        &[
            (g::BOLT, tr("Finds installed apps, EXEs & shortcuts first")),
            (g::GAME, tr("Matches game folder names, initials & typos")),
            (g::FILE, tr("Switch to All files anytime for docs or scripts")),
        ],
    );

    a.cut_top(14.0);
    let mut act_r = a.cut_top(38.0);
    let try_lbl = tr("Try Smart Search");
    let tw = ui.p.measure(try_lbl, 13.0, 600) + 54.0;
    ui.button(act_r.cut_left(tw), Some(g::SEARCH), try_lbl, Kind::Primary, Act::TourTryFolders(true));
}

fn draw_workspaces(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    title_block(ui, &mut a, tr("Workspaces, rebuilt"), tr("Save arranged windows across your monitors and restore everything in one click."));

    // Mini visual illustration: dual monitor layout snapping into place.
    let art = a.cut_top(134.0);
    ui.card(art);
    let mut inner = art.inset(14.0, 12.0);
    let m1 = rect(inner.x + 4.0, inner.y + 8.0, 114.0, 74.0);
    let m2 = rect(m1.right() + 10.0, inner.y + 8.0, 96.0, 74.0);
    for mon in [m1, m2] {
        ui.p.fill(mon, 8.0, c.track);
        ui.p.stroke(mon, 8.0, 1.0, c.line);
    }
    // Windows snapped inside monitor 1 & monitor 2.
    ui.p.fill(rect(m1.x + 5.0, m1.y + 5.0, 50.0, 64.0), 5.0, c.accent.alpha(0.32));
    ui.p.fill(rect(m1.x + 59.0, m1.y + 5.0, 50.0, 30.0), 5.0, c.raised);
    ui.p.fill(rect(m1.x + 59.0, m1.y + 39.0, 50.0, 30.0), 5.0, c.raised);
    ui.p.fill(rect(m2.x + 5.0, m2.y + 5.0, 86.0, 64.0), 5.0, c.accent.alpha(0.22));
    ui.center("1", rect(m1.x, m1.bottom() + 4.0, m1.w, 16.0), 10.5, 600, c.dim);
    ui.center("2", rect(m2.x, m2.bottom() + 4.0, m2.w, 16.0), 10.5, 600, c.dim);

    inner.cut_left(240.0);
    bullets(
        ui,
        inner,
        &[(g::SCREEN, tr("Accurate multi-monitor & maximized restore")), (g::APPS, tr("Auto-launches closed apps with live progress")), (g::HIDE, tr("Optional toggle to minimize other windows"))],
    );

    a.cut_top(14.0);
    let on_bar = st.cfg.bar.order.contains(&Island::Spaces);
    let mut act_r = a.cut_top(38.0);
    let toggle_lbl = if on_bar { tr("Workspaces on bar") } else { tr("Show Workspaces on bar") };
    let tw = ui.p.measure(toggle_lbl, 13.0, 600) + 54.0;
    ui.button(
        act_r.cut_left(tw),
        Some(if on_bar { g::CHECK } else { g::ADD }),
        toggle_lbl,
        if on_bar { Kind::Normal } else { Kind::Primary },
        Act::Set(Rc::new(move |cfg| {
            if cfg.bar.order.contains(&Island::Spaces) {
                cfg.bar.order.retain(|i| *i != Island::Spaces);
            } else {
                cfg.bar.order.push(Island::Spaces);
            }
        })),
    );
    act_r.cut_left(10.0);
    let open_lbl = tr("Open Workspaces");
    let ow = ui.p.measure(open_lbl, 13.0, 600) + 54.0;
    ui.button(act_r.cut_left(ow), Some(g::SPACES), open_lbl, Kind::Normal, Act::TourTrySpaces);
}

fn draw_ready(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    title_block(ui, &mut a, tr("You're ready to go"), tr("Toggle what you want on your bar right here, or jump straight in."));

    let folders_on = st.cfg.bar.order.contains(&Island::Folders);
    let spaces_on = st.cfg.bar.order.contains(&Island::Spaces);
    let rows: [(char, &str, &str, bool, Act); 2] = [
        (
            g::FOLDER,
            tr("App folders"),
            tr("Show custom app folders on the bar"),
            folders_on,
            Act::Set(Rc::new(move |cfg| {
                if cfg.bar.order.contains(&Island::Folders) {
                    cfg.bar.order.retain(|i| *i != Island::Folders);
                } else {
                    let pos = cfg.bar.order.iter().position(|i| *i == Island::Apps).map_or(cfg.bar.order.len(), |i| i + 1);
                    cfg.bar.order.insert(pos, Island::Folders);
                }
            })),
        ),
        (
            g::SPACES,
            tr("Workspaces"),
            tr("Show the Workspaces switcher pill on the bar"),
            spaces_on,
            Act::Set(Rc::new(move |cfg| {
                if cfg.bar.order.contains(&Island::Spaces) {
                    cfg.bar.order.retain(|i| *i != Island::Spaces);
                } else {
                    cfg.bar.order.push(Island::Spaces);
                }
            })),
        ),
    ];

    for (glyph, title, sub, on, act) in rows {
        let r = a.cut_top(62.0).inset(0.0, 4.0);
        ui.card(r);
        let pad = 14.0;
        let mut q = r.inset(pad, 0.0);
        ui.p.icon(glyph, q.cut_left(24.0).center(20.0, 20.0), 16.0, if on { c.accent } else { c.dim });
        q.cut_left(12.0);
        ui.text(title, rect(q.x, q.y + 8.0, q.w - 60.0, 20.0), 13.5, 600, c.text);
        ui.text(sub, rect(q.x, q.y + 28.0, q.w - 60.0, 18.0), 12.0, 400, c.dim);
        ui.toggle(r, pad, 16.0, on, title, act);
    }

    a.cut_top(12.0);
    let mut quick = a.cut_top(36.0);
    let fw = ui.p.measure(tr("Open App folders"), 13.0, 600) + 54.0;
    ui.button(quick.cut_left(fw), Some(g::FOLDER), tr("Open App folders"), Kind::Normal, Act::TourTryFolders(false));
    quick.cut_left(8.0);
    let sw = ui.p.measure(tr("Open Workspaces"), 13.0, 600) + 54.0;
    ui.button(quick.cut_left(sw), Some(g::SPACES), tr("Open Workspaces"), Kind::Normal, Act::TourTrySpaces);

    a.cut_top(16.0);
    ui.para(tr("Tip: right-click the bar anytime for Workspaces and Folders, or replay this tour from Settings → About."), a, 12.0, c.faint);
}

fn title_block(ui: &mut Ui, a: &mut Rect, title: &str, sub: &str) {
    ui.text(title, a.cut_top(32.0), 21.0, 600, ui.c.text);
    let h = ui.para(sub, *a, 13.0, ui.c.dim);
    a.cut_top(h + 14.0);
}

fn bullets(ui: &Ui, mut r: Rect, items: &[(char, &str)]) {
    let c = ui.c;
    let step_h = (r.h / items.len().max(1) as f32).min(38.0);
    for &(glyph, text) in items {
        let mut row = r.cut_top(step_h);
        ui.p.icon(glyph, rect(row.x, row.y + 3.0, 18.0, 18.0), 13.0, c.accent);
        row.cut_left(24.0);
        ui.para(text, rect(row.x, row.y + 1.0, row.w, row.h), 12.0, c.text);
    }
}
