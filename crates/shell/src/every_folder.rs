//! A folder has to open out of its pill whatever is chosen in the settings: thousands of combinations of them, on many screens.
//! What goes wrong is gathered first, so that one run shows all of it.
use crate::layout::{self, MARGIN};
use crate::overlay::grows_from;
use crate::state::*;
use crate::ui::Ctx;
use crate::views::{self, bar, folders::menu_page};
use smooth_core::config::*;
use smooth_core::folders::{self, FolderItem, FolderLayout, FolderView};
use smooth_core::tasks::Task;
use smooth_core::{rect, Rect};
use std::collections::BTreeMap;

/// The same row of numbers every time.
pub struct Dice(pub u64);
impl Dice {
    pub fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n
    }
    pub fn of<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.roll(v.len())].clone()
    }
}
#[derive(Default)]
pub struct Wrong(BTreeMap<&'static str, (usize, String)>);
impl Wrong {
    pub fn check(&mut self, ok: bool, what: &'static str, how: impl FnOnce() -> String) {
        if !ok {
            let e = self.0.entry(what).or_insert_with(|| (0, how()));
            e.0 += 1;
        }
    }
    pub fn end(self, tried: usize) {
        let all: Vec<_> = self.0.iter().map(|(w, (n, e))| format!("\n  {n:>6}× {w}\n          {e}")).collect();
        assert!(all.is_empty(), "{} things go wrong in {tried} tries:{}", all.len(), all.concat());
    }
}
const NAMES: &[&str] = &["Games", "", "   ", "W", "A folder with a name that is far too long for any pill", "Żółć i gęśla jaźń", "🎮🎲"];
const GRIDS: &[(u8, u8)] = &[(2, 1), (3, 3), (4, 4), (5, 2), (2, 8), (8, 1), (8, 8)];

fn fill(st: &mut State, id: u64, n: usize) {
    for i in 0..n {
        folders::add_item(&mut st.folders, id, FolderItem { name: format!("{} {i}", NAMES[i % NAMES.len()]), target: format!(r"C:\Apps\app{i}.exe"), ..Default::default() });
    }
}
fn state() -> State {
    State::new(Config::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false })
}
/// Any settings, any screen, any folders.
fn any(d: &mut Dice) -> (State, Ctx, Vec<u64>) {
    let mut st = state();
    let (w, h) = d.of(&[(1920.0, 1080.0), (2560.0, 1440.0), (3840.0, 1080.0), (1366.0, 768.0), (1280.0, 720.0), (1080.0, 1920.0), (800.0, 1280.0), (800.0, 600.0)]);
    let k = d.of(&[1.0, 1.25, 1.5]) * d.of(&[Size::Small, Size::Normal, Size::Large, Size::Larger]).factor();
    let ctx = Ctx { apps: 0, monitor: 1, w: (w / k).floor(), h: (h / k).floor() };
    let b = &mut st.cfg.bar;
    b.face.edge = d.of(&[Edge::Bottom, Edge::Top]);
    b.face.pill_size = d.of(&[0.8, 1.0, 1.35]);
    b.face.pill_width = d.of(&[0.0, 140.0, 560.0]);
    b.face.apps_width = d.of(&[0.0, 90.0, 333.0, 2000.0]);
    b.face.gap = d.of(&[0.0, 8.0, 60.0]);
    b.face.free = d.roll(2) == 0;
    b.launcher = d.roll(4) == 0;
    (b.face.hide, b.face.folded) = (d.of(smooth_core::config::Hide::ALL), d.roll(2) == 0);
    b.icon_hover = d.roll(2) == 0;
    b.magnify = d.roll(2) == 0;
    b.face.order = Island::ALL.to_vec();
    for i in (1..b.face.order.len()).rev() {
        b.face.order.swap(i, d.roll(i + 1));
    }
    let keep = 1 + d.roll(b.face.order.len());
    b.face.order.truncate(keep);
    if !b.face.order.contains(&Island::Folders) {
        b.face.order.insert(d.roll(keep + 1), Island::Folders);
    }
    for i in b.face.order.clone() {
        if d.roll(2) == 0 {
            b.face.spots.insert(i, d.roll(101) as f32 / 100.0);
            b.face.placed.push(i);
        }
    }
    // Or all of that is only on this screen, and the other one has something else.
    let others = smooth_core::config::Face { edge: d.of(&[Edge::Left, Edge::Right, Edge::Top]), hide: d.of(smooth_core::config::Hide::ALL), ..Default::default() };
    (st.named, st.primary_monitor, st.monitor_count) = (vec![(1, "one".into()), (2, "two".into())], 1, 2);
    match d.roll(3) {
        0 => _ = st.cfg.bar.screens.insert("two".into(), others),
        1 => {
            let own = std::mem::replace(&mut st.cfg.bar.face, others);
            st.cfg.bar.screens.insert("one".into(), own);
        }
        _ => {}
    }
    st.cfg.look.corners = d.of(&[0.0, 0.5, 1.0]);
    st.cfg.alerts.center = d.of(&[NotesPlace::Pill, NotesPlace::Home]);
    st.cfg.search.style = d.of(&[StartStyle::Panel, StartStyle::Pill]);
    let on_bar: Vec<u64> = (0..1 + d.roll(6)).map(|_| folders::add_folder(&mut st.folders, d.of(NAMES))).collect();
    for &id in &on_bar {
        folders::set_folder_view(&mut st.folders, id, d.of(&[FolderView::Icon, FolderView::Label, FolderView::Both]));
        let (c, r) = d.of(GRIDS);
        folders::set_layout(&mut st.folders, id, d.of(&[FolderLayout::List, FolderLayout::Grid]), c, r);
        fill(&mut st, id, d.of(&[0, 1, 2, 5, 9, 17, 70]));
        for _ in 0..d.roll(3) {
            let sub = folders::add_folder(&mut st.folders, d.of(NAMES));
            folders::set_parent(&mut st.folders, sub, id);
            let (c, r) = d.of(GRIDS);
            folders::set_layout(&mut st.folders, sub, d.of(&[FolderLayout::List, FolderLayout::Grid]), c, r);
            fill(&mut st, sub, d.of(&[0, 1, 5, 40]));
        }
    }
    (st, ctx, on_bar)
}
fn told(st: &State, ctx: &Ctx, id: u64) -> String {
    let (b, f) = (st.face(1), st.folder(id).unwrap());
    format!(
        "{}x{} {:?} free {} gap {} pill {}/{} folders {} of {:?}: {:?} {:?} {}x{} with {}",
        ctx.w,
        ctx.h,
        b.edge,
        b.free,
        b.gap,
        b.pill_size,
        b.pill_width,
        st.folders.len(),
        b.order,
        f.view,
        f.layout,
        f.cols,
        f.rows,
        f.items.len()
    )
}

#[test]
fn opens_out_of_its_pill_with_any_settings() {
    let (sh, mut d, mut bad) = (layout::tests::shared(), Dice(0), Wrong::default());
    // More of them, and others: SMOOVE_TRIES=60000 SMOOVE_SEED=7
    let given = |k: &str, or: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let tries = given("SMOOVE_TRIES", 3000) as usize;
    d.0 = given("SMOOVE_SEED", 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    for _ in 0..tries {
        let (mut st, mut ctx, on_bar) = any(&mut d);
        let id = d.of(&on_bar);
        if d.roll(2) == 0 {
            st.active_folder = Some(id);
            st.folder_at = folders::inside(&st.folders, id).next().map(|f| f.id);
        }
        let what = What::FolderMenu(id);
        let rest = layout::islands(&st, &sh, &mut ctx);
        // Somebody clicks one of the folders, wherever that is on the island.
        let clicked = rest.iter().find(|r| r.0 == Island::Folders).map_or(Rect::default(), |r| {
            let w = r.1.w / on_bar.len() as f32;
            rect(r.1.x + w * d.roll(on_bar.len()) as f32, r.1.y, w, r.1.h)
        });
        let (places, grown) = layout::opened(&st, &sh, &mut ctx, Some((&what, clicked)));
        let say = || told(&st, &ctx, id);
        let pill = rest.iter().find(|r| r.0 == Island::Folders).map(|r| r.1);
        bad.check(grows_from(&st, &what, 0) == Some(Island::Folders), "it does not belong to its island", say);
        bad.check(pill.is_some() == grown.is_some(), "it opens out of the pill only if there is one", say);
        let r = match pill {
            Some(p) => {
                let r = places.iter().find(|r| r.0 == Island::Folders).map(|r| r.1);
                bad.check(r.is_some(), "the open folder is nowhere", say);
                let r = r.unwrap_or_default();
                let same_edge = if st.face(1).edge == Edge::Bottom { (r.bottom() - p.bottom()).abs() } else { (r.y - p.y).abs() };
                bad.check(same_edge < 0.5, "it does not stand where its pill stood", || format!("{p:?} -> {r:?} {}", say()));
                // As close to the pill as the screen lets it.
                let held = clicked.cx() >= r.x - 1.0 && clicked.cx() <= r.right() + 1.0;
                bad.check(held, "it opens beside what was clicked", || format!("{p:?} -> {r:?} {}", say()));
                bad.check((r.w, r.h) == views::size(&st, &sh, ctx, &what), "it is not as large as its page", || format!("{r:?} {}", say()));
                r
            }
            None => layout::floating(&st, &sh, ctx, &what, Rect::default(), false),
        };
        bad.check(r.w > 0.0 && r.h > 0.0, "it has no size", say);
        bad.check(r.x >= 0.0 && r.right() <= ctx.w + 0.5, "it leaves the screen at the side", || format!("{r:?} {}", say()));
        bad.check(r.y >= 0.0 && r.bottom() <= ctx.h + 0.5, "it leaves the screen above or below", || format!("{r:?} {}", say()));
        let mut line: Vec<Rect> = places.iter().map(|p| p.1).collect();
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        bad.check(line.windows(2).all(|w| w[0].right() <= w[1].x + 1.0), "pills lie on each other", || format!("{places:?} {}", say()));
        let (all, _) = layout::opened(&st, &sh, &mut ctx.clone(), None);
        bad.check(all == rest, "closed again, the bar is different", say);
        bad.check(all.iter().all(|p| p.1.x >= -0.5 && p.1.right() <= ctx.w + 0.5), "the bar itself leaves the screen", || format!("{all:?} {}", say()));
    }
    bad.end(tries);
}

/// A pill that turns into another one: nobody else moves further than its new width makes them.
#[test]
fn a_switched_pill_stands_where_the_other_stood() {
    let (sh, mut d, mut bad) = (layout::tests::shared(), Dice(0xfeed), Wrong::default());
    let (tries, mut switched, mut swapped) = (6000, 0, 0);
    for _ in 0..tries {
        let (mut st, mut ctx, _) = any(&mut d);
        if st.face(1).free {
            layout::settle(&mut st, &sh, ctx);
        }
        let old = layout::islands(&st, &sh, &mut ctx);
        let Some((a, was)) = old.iter().find(|p| p.0.info()).copied() else { continue };
        let b = d.of(&Island::INFO);
        let both = st.face(1).order.contains(&b);
        let before = st.face(1).clone();
        if !st.face_mut(1).switch(a, b) {
            bad.check(a == b, "it did not switch", || format!("{a:?} -> {b:?}"));
            continue;
        }
        switched += 1;
        swapped += both as usize;
        let new = layout::islands(&st, &sh, &mut ctx);
        let (screen, free) = ((ctx.w, ctx.h), st.face(1).free);
        let say = || format!("{a:?} -> {b:?} on {screen:?}, free {free}: {old:?} -> {new:?}");
        bad.check(new.iter().all(|p| p.1.x >= -0.5 && p.1.right() <= ctx.w + 0.5), "something leaves the screen", say);
        let mut line: Vec<Rect> = new.iter().map(|p| p.1).collect();
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        bad.check(line.windows(2).all(|w| w[0].right() <= w[1].x + 1.0), "pills lie on each other", say);
        // With everybody still there, they stand in the same row, and it is where the other one was.
        let row = |v: &[(Island, Rect)]| {
            let mut v = v.to_vec();
            v.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
            v.into_iter().map(|p| p.0).collect::<Vec<_>>()
        };
        let named: Vec<Island> = row(&old).into_iter().map(|i| crate::overlay::other_name(i, a, b)).collect();
        if new.len() == old.len() && named.iter().all(|i| new.iter().any(|p| p.0 == *i)) {
            bad.check(row(&new) == named, "the row is a different one", say);
            let now = new.iter().find(|p| p.0 == b).unwrap().1;
            let widths = |v: &[(Island, Rect)]| v.iter().map(|p| p.1.w).sum::<f32>();
            let room = (widths(&new) - widths(&old)).abs() + (now.w - was.w).abs() + 2.0;
            // In a tight free row the others may still push it along.
            bad.check(free || (now.cx() - was.cx()).abs() <= room, "it stands somewhere else", say);
        }
        // Back again, it is as it was.
        st.face_mut(1).switch(b, a);
        if both || !before.spots.contains_key(&b) && !before.placed.contains(&b) {
            bad.check(layout::islands(&st, &sh, &mut ctx) == old, "there and back is not the same", say);
        }
    }
    assert!(switched > 2000 && swapped > 500, "{switched} {swapped}");
    bad.end(tries);
}

#[test]
fn every_page_of_every_grid_can_be_used() {
    let gfx = views::switcher::tests::test_gfx();
    let sh = &gfx.shared;
    let (mut d, mut bad, mut tried) = (Dice(77), Wrong::default(), 0);
    let looks = GRIDS.iter().map(|g| (FolderLayout::Grid, *g)).chain([(FolderLayout::List, (3, 3))]);
    for (look, (cols, rows)) in looks {
        for n in [0usize, 1, 3, 8, 9, 33, 90] {
            for (w, h) in [(1920.0, 1080.0), (900.0, 420.0), (420.0, 700.0)] {
                for inside in [false, true] {
                    let mut st = state();
                    st.face_mut(1).pill_size = d.of(&[0.8, 1.0, 1.35]);
                    let top = folders::add_folder(&mut st.folders, d.of(NAMES));
                    let sub = folders::add_folder(&mut st.folders, d.of(NAMES));
                    folders::set_parent(&mut st.folders, sub, top);
                    let shown = if inside { sub } else { top };
                    folders::set_layout(&mut st.folders, shown, look, cols, rows);
                    fill(&mut st, shown, n);
                    (st.active_folder, st.folder_at) = (Some(top), inside.then_some(sub));
                    let ctx = Ctx { apps: 0, monitor: 1, w, h };
                    let what = What::FolderMenu(top);
                    let pages = menu_page(&st, &ctx, top).unwrap().slice.total_pages;
                    for page in [0, 1, pages / 2, pages - 1].into_iter().filter(|p| *p < pages).collect::<std::collections::BTreeSet<_>>() {
                        tried += 1;
                        st.folder_page = page;
                        let s = views::size(&st, sh, ctx, &what);
                        let say = || format!("{look:?} {cols}x{rows}, {n} in it, page {page} of {pages}, {w}x{h}, inside {inside}, size {s:?}");
                        let area = rect(0.0, 0.0, s.0, s.1);
                        let mut out = None;
                        gfx.offscreen(s.0.ceil() as u32, s.1.ceil() as u32, 1.0, |p| out = Some(crate::render::view(p, &st, ctx, &what, area))).unwrap();
                        let out = out.unwrap();
                        let p = menu_page(&st, &ctx, top).unwrap();
                        let entries: Vec<&crate::ui::Spot> = out.spots.iter().filter(|s| s.drag.is_some()).collect();
                        bad.check(entries.len() == p.slice.end - p.slice.start, "not everything on the page is there", say);
                        bad.check(
                            out.spots.iter().all(|s| s.r.x >= -0.5 && s.r.y >= -0.5 && s.r.right() <= area.w + 0.5 && s.r.bottom() <= area.h + 0.5),
                            "something can only be clicked outside of the panel",
                            || format!("{:?} {}", out.spots.iter().map(|s| s.r).find(|r| r.right() > area.w + 0.5 || r.bottom() > area.h + 0.5), say()),
                        );
                        let over = |a: Rect, b: Rect| a.x + 0.5 < b.right() && b.x + 0.5 < a.right() && a.y + 0.5 < b.bottom() && b.y + 0.5 < a.bottom();
                        bad.check((0..out.spots.len()).all(|i| (0..i).all(|k| !over(out.spots[i].r, out.spots[k].r))), "two things are in the same place", say);
                        bad.check(out.spots.iter().all(|s| !matches!(s.alt, Act::None)), "the right button does nothing on something", say);
                        bad.check(entries.iter().all(|s| s.r.w >= 24.0 && s.r.h >= 24.0), "something is too small to be hit", say);
                        bad.check(!inside || out.spots.iter().any(|s| matches!(s.act, Act::FolderEnter(id) if id == top)), "there is no way back", say);
                        bad.check(s.1 + bar::H + MARGIN <= h, "it is taller than the screen has room", say);
                    }
                }
            }
        }
    }
    bad.end(tried);
}

#[test]
fn a_pill_can_be_resized_by_either_edge() {
    let given = |k: &str, or: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let tries = given("SMOOVE_TRIES", 1500) as usize;
    let sh = layout::tests::shared();
    let (mut d, mut bad) = (Dice(given("SMOOVE_SEED", 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), Wrong::default());
    for _ in 0..tries {
        let (mut st, mut ctx, _) = any(&mut d);
        let n = d.of(&[0, 1, 3, 12, 40]);
        st.tasks = (0..n).map(|i| Task { id: format!("app{i}"), pinned: true, windows: vec![] }).collect();
        let who = d.of(&[Island::Apps, Island::Pill]);
        if st.face(1).free {
            layout::settle(&mut st, &sh, ctx);
        }
        let old = layout::islands(&st, &sh, &mut ctx);
        let Some(from) = old.iter().find(|p| p.0 == who).map(|p| p.1) else { continue };
        let (right, by) = (d.roll(2) == 0, d.roll(1200) as f32 - 600.0);
        let (least, own, most) = bar::widths(&st, &sh, ctx, who);
        // What is there when nobody has chosen a width.
        let chosen = st.face(1).apps_width;
        if who == Island::Apps {
            st.face_mut(1).apps_width = 0.0;
        }
        let usual = layout::islands(&st, &sh, &mut ctx.clone());
        st.face_mut(1).apps_width = chosen;
        layout::resize(&mut st, &sh, ctx, who, right, from, by);
        let new = layout::islands(&st, &sh, &mut ctx);
        let (b, k) = (st.face(1).clone(), if st.face(1).free { 1.0 } else { 2.0 });
        let say = || format!("{who:?} right {right} by {by} of {least}/{own}/{most} {n} apps on {} free {} gap {} order {:?}: {old:?} -> {new:?}", ctx.w, b.free, b.gap, b.order);
        let now = new.iter().find(|p| p.0 == who).map(|p| p.1);
        bad.check(now.is_some(), "it is gone", say);
        let now = now.unwrap_or_default();
        bad.check(new.iter().all(|p| p.1.x >= -0.5 && p.1.right() <= ctx.w + 0.5), "it pushes the bar off the screen", say);
        bad.check(now.w >= least.min(from.w).min(own) - 1.0 && now.w <= most.max(from.w) + 1.0, "it is too narrow or too wide", say);
        bad.check(by <= 0.0 || now.w >= from.w - 9.0, "pulled out, it became narrower", say);
        bad.check(by >= 0.0 || now.w <= from.w + 9.0, "pushed in, it became wider", say);
        // With room on all sides the edge is where the pointer is.
        let want = from.w + by * k;
        let far = if b.free {
            if right {
                ctx.w - layout::MARGIN - from.x
            } else {
                from.right() - layout::MARGIN
            }
        } else {
            f32::MAX
        };
        // The narrowest screens give up the clock first.
        let easy = ctx.w > 500.0 && old.len() == new.len() && want < far && want > least + 1.0 && want < most - 1.0 && (want - own).abs() > 9.0;
        let others: f32 = new.iter().filter(|p| p.0 != who).map(|p| p.1.w + b.gap).sum();
        let room = ctx.w - 2.0 * layout::MARGIN - others;
        if easy && want < room - 1.0 {
            if who == Island::Apps {
                // Apps pill is a dynamic max-width cap with compact discrete icon slots (never stretches empty space).
                bad.check(now.w <= want.min(own) + 1.5, "apps exceeded cap", say);
            } else {
                bad.check((now.w - want).abs() <= 1.5, "it does not follow the pointer", say);
            }
        }
        if easy && who == Island::Pill && new.len() == 1 && want < room - 1.0 {
            let edge = |r: Rect| if right { r.right() } else { r.x };
            let to = edge(from) + if right { by } else { -by };
            if to > layout::MARGIN && to < ctx.w - layout::MARGIN {
                bad.check((edge(now) - to).abs() <= 2.0, "its edge is not where the pointer is", say);
            }
        }
        for p in old.iter().filter(|p| by > 0.0 && usual.iter().any(|u| u.0 == p.0)) {
            bad.check(who == Island::Pill || new.iter().any(|q| q.0 == p.0), "wider apps push a pill off the bar", say);
        }
        layout::resized(&mut st, &sh, ctx, who);
        let after = layout::islands(&st, &sh, &mut ctx.clone());
        let w = after.iter().find(|p| p.0 == who).map_or(0.0, |p| p.1.w);
        bad.check((w - now.w).abs() <= 1.0, "let go, it has another width", || format!("{w} {}", say()));
    }
    bad.end(tries);
}
