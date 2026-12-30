//! Alt+Tab: live pictures of every window, numbered, filtered by typing.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::rect;

const PAD: f32 = 16.0;
const HEAD: f32 = 32.0;
const ICON_TITLE_H: f32 = 34.0;

/// Columns and tile size for `n` windows on this screen (Live Previews mode).
fn grid(n: usize, ctx: Ctx) -> (usize, f32, f32) {
    let n = n.max(1);
    let room = (ctx.w * 0.86 - 2.0 * PAD, ctx.h * 0.74 - 2.0 * PAD);
    let tile = |cols: usize| (room.0 / cols as f32).min(330.0).min((room.1 / n.div_ceil(cols) as f32 - HEAD) * 1.6);
    // As big as possible while everything fits. Several ways to do that: rather wide than tall, and full rows.
    let most = (1..=n.min(9)).map(tile).fold(0.0, f32::max);
    let shape = |cols: usize| {
        let rows = n.div_ceil(cols);
        let wide = cols as f32 * most / (rows as f32 * (most / 1.6 + HEAD));
        (wide / 2.2).ln().abs() + 0.3 * (cols * rows - n) as f32
    };
    let cols = (1..=n.min(9)).filter(|c| tile(*c) > most - 0.5).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
    (cols, most, most / 1.6 + HEAD)
}

/// Columns and square tile size for macOS-style icon-only Alt + Tab switcher.
fn icon_grid(n: usize, ctx: Ctx) -> (usize, f32) {
    let n = n.max(1);
    let max_w = (ctx.w * 0.84 - 2.0 * PAD).max(160.0);
    let max_h = (ctx.h * 0.64 - 2.0 * PAD - ICON_TITLE_H).max(96.0);
    let max_cols = (max_w / 92.0).floor().clamp(1.0, 10.0) as usize;
    let cols = n.min(max_cols).max(1);
    let rows = n.div_ceil(cols);
    let tile = (max_w / cols as f32).min(max_h / rows as f32).clamp(64.0, 96.0).floor();
    (cols, tile)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let stage_mode = st.stage_switcher_active();
    let n = if stage_mode { st.switch_stages.len() } else { st.switch.len() + st.switcher_pairs().len() };
    let header = if stage_mode { 32.0 } else { 0.0 };
    let filter = if st.draft(Field::Filter).is_empty() { 0.0 } else { 40.0 };
    if n == 0 {
        return (380.0, 130.0 + header + filter);
    }
    if st.cfg.general.switcher_style == smooth_core::config::SwitcherStyle::Icons {
        let (cols, tile) = icon_grid(n, ctx);
        let rows = n.div_ceil(cols);
        return ((cols as f32 * tile + 2.0 * PAD).max(280.0), rows as f32 * tile + ICON_TITLE_H + 2.0 * PAD + header + filter);
    }
    let (cols, w, h) = grid(n, ctx);
    ((cols as f32 * w + 2.0 * PAD).max(320.0), n.div_ceil(cols) as f32 * h + 2.0 * PAD + header + filter)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let stage_mode = st.stage_switcher_active();
    if stage_mode {
        let mut hdr = a.cut_top(26.0);
        a.cut_top(6.0);
        let badge_txt = tr("StageFlow");
        let bw = ui.p.measure(badge_txt, 11.5, 600) + 20.0;
        let badge = hdr.cut_left(bw).center(bw, 22.0);
        ui.p.fill(badge, 11.0, c.accent.alpha(0.18));
        ui.center(badge_txt, badge, 11.5, 600, c.accent);
        hdr.cut_left(8.0);
        ui.text(tr("Switching stages"), hdr, 12.0, 500, c.dim);
    }
    if !st.draft(Field::Filter).is_empty() {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        ui.p.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
    if st.cfg.general.switcher_style == smooth_core::config::SwitcherStyle::Icons {
        draw_icons(ui, a, stage_mode);
        return;
    }
    if stage_mode {
        draw_stages(ui, a);
        return;
    }
    let pairs = st.switcher_pairs();
    let total = st.switch.len() + pairs.len();
    if total == 0 {
        return ui.empty(a, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let (cols, w, h) = grid(total, ui.ctx);
    let left = a.cx() - cols as f32 * w / 2.0;
    let mut closers = vec![];
    for (i, hwnd) in st.switch.iter().enumerate() {
        let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
        let id = st.owner.get(hwnd).cloned().unwrap_or_default();
        let r = rect(left + (i % cols) as f32 * w, a.y + (i / cols) as f32 * h, w, h).inset(4.0, 4.0);
        let on = i == st.selected;
        if on {
            ui.p.stroke(r, 16.0, 2.0, c.accent);
        }
        let s = ui.spot(r, &win.title, 16.0, Act::Window(*hwnd));
        s.role = Role::Radio(on);
        s.glow = None;
        let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 14.0, 22.0);
        ui.picture(&IconRef::App(id.clone()), t.cut_left(18.0).center(17.0, 17.0));
        t.cut_left(7.0);
        // Small tiles keep the room for the name, and only the chosen one has it.
        let roomy = r.w >= 130.0;
        if on || roomy {
            closers.push((t.cut_right(24.0).center(24.0, 24.0), *hwnd, &win.title));
        }
        if i < 9 && (roomy || !on) {
            ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
        }
        ui.text(&win.title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
        ui.p.fill(shot, 11.0, c.card);
        if win.minimized {
            // The window manager keeps the last picture of it, which covers this. One that was never open has none.
            ui.picture(&IconRef::App(id), shot.center(48.0, 48.0));
        }
        ui.out.thumbs.push((*hwnd, shot));
    }
    // Paired window tiles come after all single windows so quick Alt + Tab still goes to the last window.
    for (k, p) in pairs.iter().enumerate() {
        let i = st.switch.len() + k;
        let r = rect(left + (i % cols) as f32 * w, a.y + (i / cols) as f32 * h, w, h).inset(4.0, 4.0);
        let on = i == st.selected;
        if on {
            ui.p.stroke(r, 16.0, 2.0, c.accent);
        }
        let title = st.pair_title(p);
        let s = ui.spot(r, &title, 16.0, Act::Pair(p.a, p.b));
        s.role = Role::Radio(on);
        s.glow = None;
        let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 20.0, 22.0);
        if let Some(id_a) = st.owner.get(&p.a) {
            ui.picture(&IconRef::App(id_a.clone()), t.cut_left(16.0).center(15.0, 15.0));
            t.cut_left(3.0);
        }
        if let Some(id_b) = st.owner.get(&p.b) {
            ui.picture(&IconRef::App(id_b.clone()), t.cut_left(16.0).center(15.0, 15.0));
            t.cut_left(6.0);
        }
        let roomy = r.w >= 130.0;
        if i < 9 && (roomy || !on) {
            ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
        }
        ui.text(&title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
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
    // After all the tiles, because what comes later lies on top.
    for (r, hwnd, title) in closers {
        ui.icon_button(r, g::CLOSE, &format!("{} {title}", tr("Close")), Act::CloseWindow(hwnd));
    }
}

fn draw_stages(ui: &mut Ui, a: smooth_core::Rect) {
    let (st, c) = (ui.st, ui.c);
    let total = st.switch_stages.len();
    if total == 0 {
        return ui.empty(a, g::SPACES, tr("No stages"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let (cols, w, h) = grid(total, ui.ctx);
    let left = a.cx() - cols as f32 * w / 2.0;
    let mut closers: Vec<(smooth_core::Rect, Act, String)> = vec![];

    for (i, item) in st.switch_stages.iter().enumerate() {
        let r = rect(left + (i % cols) as f32 * w, a.y + (i / cols) as f32 * h, w, h).inset(4.0, 4.0);
        let on = i == st.selected;
        if on {
            ui.p.stroke(r, 16.0, 2.0, c.accent);
        }
        match item {
            SwitchStage::Group { monitor, group_id, windows } => {
                let title = st.stage_title(windows);
                let s = ui.spot(r, &title, 16.0, Act::StageSwitch(*monitor, *group_id));
                s.role = Role::Radio(on);
                s.glow = None;
                let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 14.0, 22.0);
                let app_ids = st.stage_app_ids(windows);
                for (ai, aid) in app_ids.iter().take(3).enumerate() {
                    if ai > 0 {
                        t.cut_left(3.0);
                    }
                    ui.picture(&IconRef::App(aid.clone()), t.cut_left(16.0).center(16.0, 16.0));
                }
                t.cut_left(7.0);
                let roomy = r.w >= 130.0;
                if on || roomy {
                    closers.push((t.cut_right(24.0).center(24.0, 24.0), Act::StageCloseGroup(*group_id), title.clone()));
                }
                if i < 9 && (roomy || !on) {
                    ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
                }
                ui.text(&title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });

                let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
                ui.p.fill(shot, 11.0, c.card);
                // Show up to 3 live DWM thumbnails cleanly arranged inside the stage card!
                let show: Vec<isize> = windows.iter().rev().take(3).copied().collect();
                match show.as_slice() {
                    [only] => {
                        if st.wins.iter().any(|w| w.hwnd == *only && w.minimized) {
                            if let Some(aid) = app_ids.first() {
                                ui.picture(&IconRef::App(aid.clone()), shot.center(48.0, 48.0));
                            }
                        }
                        ui.out.thumbs.push((*only, shot));
                    }
                    [first, second] => {
                        let half = (shot.w - 4.0) / 2.0;
                        ui.out.thumbs.push((*first, rect(shot.x, shot.y, half, shot.h)));
                        ui.out.thumbs.push((*second, rect(shot.x + half + 4.0, shot.y, half, shot.h)));
                    }
                    [first, second, third] => {
                        let left_w = ((shot.w - 4.0) * 0.56).round();
                        let right_w = shot.w - left_w - 4.0;
                        let half_h = (shot.h - 4.0) / 2.0;
                        ui.out.thumbs.push((*first, rect(shot.x, shot.y, left_w, shot.h)));
                        ui.out.thumbs.push((*second, rect(shot.x + left_w + 4.0, shot.y, right_w, half_h)));
                        ui.out.thumbs.push((*third, rect(shot.x + left_w + 4.0, shot.y + half_h + 4.0, right_w, half_h)));
                    }
                    _ => {}
                }
            }
            SwitchStage::Floating(hwnd) => {
                let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
                let id = st.owner.get(hwnd).cloned().unwrap_or_default();
                let s = ui.spot(r, &win.title, 16.0, Act::Window(*hwnd));
                s.role = Role::Radio(on);
                s.glow = None;
                let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 14.0, 22.0);
                ui.picture(&IconRef::App(id.clone()), t.cut_left(18.0).center(17.0, 17.0));
                t.cut_left(7.0);
                let roomy = r.w >= 130.0;
                if on || roomy {
                    closers.push((t.cut_right(24.0).center(24.0, 24.0), Act::CloseWindow(*hwnd), win.title.clone()));
                }
                if i < 9 && (roomy || !on) {
                    ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
                }
                ui.text(&win.title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
                let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
                ui.p.fill(shot, 11.0, c.card);
                if win.minimized {
                    ui.picture(&IconRef::App(id), shot.center(48.0, 48.0));
                }
                ui.out.thumbs.push((*hwnd, shot));
            }
        }
    }
    for (r, act, title) in closers {
        ui.icon_button(r, g::CLOSE, &format!("{} {title}", tr("Close")), act);
    }
}

/// Paint 1, 2, or 3 crisp app icons inside a macOS-style square switcher tile.
fn draw_icon_cluster(ui: &mut Ui, r: smooth_core::Rect, apps: &[String]) {
    let icon_sz = (r.w - 24.0).clamp(38.0, 56.0);
    match apps {
        [] => {}
        [only] => {
            ui.picture(&IconRef::App(only.clone()), r.center(icon_sz, icon_sz));
        }
        [first, second] => {
            let sub = (icon_sz * 0.72).round();
            let shift = (icon_sz * 0.19).round();
            let back = rect(r.cx() - sub * 0.5 - shift, r.cy() - sub * 0.5 - shift * 0.7, sub, sub);
            let front = rect(r.cx() - sub * 0.5 + shift, r.cy() - sub * 0.5 + shift * 0.7, sub, sub);
            ui.picture(&IconRef::App(second.clone()), back);
            ui.picture(&IconRef::App(first.clone()), front);
        }
        many => {
            let sub = (icon_sz * 0.62).round();
            let dx = (icon_sz * 0.24).round();
            let dy = (icon_sz * 0.14).round();
            let positions = [(r.cx() - sub * 0.5 - dx, r.cy() - sub * 0.5 - dy), (r.cx() - sub * 0.5 + dx, r.cy() - sub * 0.5 - dy), (r.cx() - sub * 0.5, r.cy() - sub * 0.5 + dy)];
            for (aid, (x, y)) in many.iter().take(3).rev().zip(positions) {
                ui.picture(&IconRef::App(aid.clone()), rect(x, y, sub, sub));
            }
        }
    }
}

/// macOS-style icon-only Alt + Tab switcher (zero DWM thumbnail overhead; works with StageFlow & Window Pairs).
fn draw_icons(ui: &mut Ui, a: smooth_core::Rect, stage_mode: bool) {
    let (st, c) = (ui.st, ui.c);
    struct IconEntry {
        orig_idx: usize,
        apps: Vec<String>,
        title: String,
        act: Act,
        close: Option<Act>,
    }
    let mut entries: Vec<IconEntry> = Vec::new();
    if stage_mode {
        for (orig_idx, item) in st.switch_stages.iter().enumerate() {
            match item {
                SwitchStage::Group { monitor, group_id, windows } => {
                    entries.push(IconEntry {
                        orig_idx,
                        apps: st.stage_app_ids(windows),
                        title: st.stage_title(windows),
                        act: Act::StageSwitch(*monitor, *group_id),
                        close: Some(Act::StageCloseGroup(*group_id)),
                    });
                }
                SwitchStage::Floating(hwnd) => {
                    let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
                    let id = st.owner.get(hwnd).cloned().unwrap_or_default();
                    entries.push(IconEntry { orig_idx, apps: vec![id], title: win.title.clone(), act: Act::Window(*hwnd), close: Some(Act::CloseWindow(*hwnd)) });
                }
            }
        }
    } else {
        for (orig_idx, hwnd) in st.switch.iter().enumerate() {
            let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
            let id = st.owner.get(hwnd).cloned().unwrap_or_default();
            entries.push(IconEntry { orig_idx, apps: vec![id], title: win.title.clone(), act: Act::Window(*hwnd), close: Some(Act::CloseWindow(*hwnd)) });
        }
        let pair_base = st.switch.len();
        for (pi, p) in st.switcher_pairs().into_iter().enumerate() {
            let mut apps = Vec::new();
            if let Some(a_id) = st.owner.get(&p.a) {
                apps.push(a_id.clone());
            }
            if let Some(b_id) = st.owner.get(&p.b) {
                if !apps.iter().any(|x| x.eq_ignore_ascii_case(b_id)) {
                    apps.push(b_id.clone());
                }
            }
            entries.push(IconEntry { orig_idx: pair_base + pi, apps, title: st.pair_title(p), act: Act::Pair(p.a, p.b), close: None });
        }
    }
    if entries.is_empty() {
        let icon = if stage_mode { g::SPACES } else { g::WINDOW };
        let label = if stage_mode { tr("No stages") } else { tr("No windows") };
        return ui.empty(a, icon, label, if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let (cols, tile) = icon_grid(entries.len(), ui.ctx);
    let rows = entries.len().div_ceil(cols);
    let left = a.cx() - cols as f32 * tile / 2.0;
    let mut selected_title = String::new();
    let mut selected_close: Option<(smooth_core::Rect, Act, String)> = None;

    for (i, entry) in entries.into_iter().enumerate() {
        let r = rect(left + (i % cols) as f32 * tile, a.y + (i / cols) as f32 * tile, tile, tile).inset(4.0, 4.0);
        let on = entry.orig_idx == st.selected;
        if on {
            ui.p.fill(r, 18.0, c.accent.alpha(0.20));
            ui.p.stroke(r, 18.0, 2.0, c.accent);
            selected_title = entry.title.clone();
            if let Some(close_act) = entry.close {
                selected_close = Some((rect(r.right() - 24.0, r.y + 4.0, 20.0, 20.0), close_act, entry.title.clone()));
            }
        }
        let s = ui.spot(r, &entry.title, 18.0, entry.act);
        s.role = Role::Radio(on);
        s.glow = None;
        draw_icon_cluster(ui, r, &entry.apps);
        if i < 9 {
            ui.center(&(i + 1).to_string(), rect(r.x + 5.0, r.y + 4.0, 14.0, 14.0), 10.0, 600, if on { c.accent } else { c.faint });
        }
    }
    if let Some((cr, act, title)) = selected_close {
        ui.icon_button(cr, g::CLOSE, &format!("{} {title}", tr("Close")), act);
    }
    let title_r = rect(a.x + 8.0, a.y + rows as f32 * tile + 6.0, a.w - 16.0, ICON_TITLE_H - 8.0);
    if !selected_title.is_empty() {
        ui.center(&selected_title, title_r, 13.5, 600, c.text);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn test_gfx() -> std::rc::Rc<smooth_compose::Gfx> {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread, kept alive for the thread's lifetime.
        thread_local! {
            static QUEUE: std::cell::OnceCell<windows::System::DispatcherQueueController> = const { std::cell::OnceCell::new() };
        }
        QUEUE.with(|q| {
            q.get_or_init(|| {
                let opts = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
                unsafe { CreateDispatcherQueueController(opts) }.unwrap()
            });
        });
        smooth_compose::Gfx::new().unwrap()
    }

    #[test]
    fn minimized_windows_have_a_picture_too() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        for (hwnd, minimized) in [(1, false), (2, true)] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Files".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized, monitor: 0 });
            st.switch.push(hwnd);
        }
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let (w, h) = size(&st, ctx);
        let mut shown = vec![];
        let gfx = test_gfx();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
                shown = ui.out.thumbs.iter().map(|t| t.0).collect();
            })
        })
        .unwrap();
        assert_eq!(shown, [1, 2]);
    }

    #[test]
    fn selection_border_is_painted_in_place_without_animated_ring() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        for hwnd in [1, 2] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Files".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: 0 });
            st.switch.push(hwnd);
        }
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let (w, h) = size(&st, ctx);
        let (pw, ph) = (w.ceil() as u32, h.ceil() as u32);
        let gfx = test_gfx();
        for sel in [0, 1] {
            st.selected = sel;
            let mut out = Out::default();
            let bgra = gfx
                .offscreen(pw, ph, 1.0, |p| {
                    p.inner(rect(0.0, 0.0, w, h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        draw(&mut ui);
                        out = ui.out;
                    })
                })
                .unwrap();
            assert!(out.ring.is_none(), "switcher should not use the animated gliding ring");
            assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Window(_))).count(), 2);
            let alpha_at = |r: smooth_core::Rect| {
                let (x, y) = (r.cx().round() as u32, (r.y + 1.0).round() as u32);
                bgra[((y * pw + x) * 4 + 3) as usize]
            };
            assert!(alpha_at(out.spots[sel].r) > 200, "selected tile border should be painted");
            assert_eq!(alpha_at(out.spots[1 - sel].r), 0, "unselected tile should have no border");
        }
    }

    /// One X on every tile that has room, one on the chosen tile in any case, and each on top of its own tile.
    #[test]
    fn a_tile_has_one_button_that_closes_it() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let gfx = test_gfx();
        for n in [1usize, 2, 7, 12, 30, 59] {
            for sel in [0, n - 1] {
                let mut st = State::new(Default::default(), look);
                for hwnd in 1..=n as isize {
                    st.wins.push(smooth_platform::wins::Win { hwnd, title: format!("Window {hwnd}"), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: 0 });
                    st.switch.push(hwnd);
                }
                st.selected = sel;
                let (w, h) = size(&st, ctx);
                let mut spots = vec![];
                gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                    p.inner(rect(0.0, 0.0, w, h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        draw(&mut ui);
                        spots = std::mem::take(&mut ui.out.spots);
                    })
                })
                .unwrap();
                let roomy = grid(n, ctx).1 - 8.0 >= 130.0;
                for (i, hwnd) in st.switch.iter().enumerate() {
                    let tile = spots.iter().position(|s| matches!(s.act, Act::Window(x) if x == *hwnd)).unwrap();
                    let mine: Vec<usize> = (0..spots.len()).filter(|k| matches!(spots[*k].act, Act::CloseWindow(x) if x == *hwnd)).collect();
                    assert_eq!(mine.len(), (roomy || i == sel) as usize, "{n} windows, tile {i}");
                    for x in mine {
                        let (x, t) = (spots[x].r, spots[tile].r);
                        assert!(x.x >= t.x && x.y >= t.y && x.right() <= t.right() && x.bottom() <= t.bottom(), "{n} windows, tile {i}");
                    }
                }
                let first = spots.iter().position(|s| matches!(s.act, Act::CloseWindow(_))).unwrap();
                assert!(spots[first..].iter().all(|s| matches!(s.act, Act::CloseWindow(_))));
            }
        }
    }

    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..60 {
                let (cols, tw, th) = grid(n, ctx);
                assert!(cols as f32 * tw + 2.0 * PAD <= w && n.div_ceil(cols) as f32 * th + 2.0 * PAD <= h * 0.8, "{n} on {w}x{h}");
                assert!(tw > 40.0, "{n} on {w}x{h}: {tw}");
            }
        }
    }

    #[test]
    fn wide_rather_than_tall() {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let cols = |n| grid(n, ctx).0;
        assert_eq!((cols(1), cols(2), cols(3), cols(4)), (1, 2, 3, 2));
        assert_eq!((cols(5), cols(6), cols(7), cols(8), cols(9)), (3, 3, 4, 4, 3));
    }

    #[test]
    fn stageflow_switcher_renders_single_and_bundled_stage_tiles() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.stage.enabled = true;
        for (hwnd, title, app) in [(10, "Notes", "Notes"), (11, "Browser", "Browser"), (12, "Code", "Code"), (13, "Spotify", "Spotify")] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: title.into(), aumid: String::new(), exe: String::new(), pid: hwnd as u32, minimized: false, monitor: 0 });
            st.owner.insert(hwnd, app.into());
        }
        st.switch_stages = vec![SwitchStage::Group { monitor: 0, group_id: 1, windows: vec![10, 11] }, SwitchStage::Group { monitor: 0, group_id: 2, windows: vec![12] }, SwitchStage::Floating(13)];
        st.selected = 0;
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let (w, h) = size(&st, ctx);
        let mut out = Out::default();
        let gfx = test_gfx();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
                out = ui.out;
            })
        })
        .unwrap();
        // Group 1 has 2 windows (back-to-front [10, 11] -> frontmost 11 first), Group 2 has 12, Floating has 13.
        let thumb_hwnds: Vec<isize> = out.thumbs.iter().map(|t| t.0).collect();
        assert_eq!(thumb_hwnds, [11, 10, 12, 13]);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::StageSwitch(0, 1))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::StageSwitch(0, 2))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Window(13))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::StageCloseGroup(1))));
    }

    #[test]
    fn icons_only_switcher_renders_zero_thumbs_for_windows_and_stageflow() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let gfx = test_gfx();
        for stage_on in [false, true] {
            let mut st = State::new(Default::default(), look);
            st.cfg.general.switcher_style = smooth_core::config::SwitcherStyle::Icons;
            st.cfg.bar.stage.enabled = stage_on;
            for (hwnd, title, app) in [(10, "Notes", "Notes"), (11, "Browser", "Browser"), (12, "Code", "Code")] {
                st.wins.push(smooth_platform::wins::Win { hwnd, title: title.into(), aumid: String::new(), exe: String::new(), pid: hwnd as u32, minimized: false, monitor: 0 });
                st.owner.insert(hwnd, app.into());
                st.switch.push(hwnd);
            }
            if stage_on {
                st.switch_stages = vec![SwitchStage::Group { monitor: 0, group_id: 1, windows: vec![10, 11] }, SwitchStage::Group { monitor: 0, group_id: 2, windows: vec![12] }];
            }
            st.selected = 0;
            let (w, h) = size(&st, ctx);
            let mut out = Out::default();
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui);
                    out = ui.out;
                })
            })
            .unwrap();
            assert!(out.thumbs.is_empty(), "Icons-only switcher must register zero DWM thumbnails (stage_on={stage_on})");
            if stage_on {
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::StageSwitch(0, 1))));
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::StageCloseGroup(1))));
            } else {
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::Window(10))));
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::CloseWindow(10))));
            }
        }
    }
}
