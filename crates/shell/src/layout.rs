//! Where the islands of one screen go.
use crate::state::{State, What};
use crate::ui::Ctx;
use crate::views::{self, banner, bar};
use smooth_compose::painter::Shared;
use smooth_core::config::{AlertPlace, Edge, Island, NotesPlace, StartStyle};
use smooth_core::layout::{fit_apps, free, grow, in_order, pin, rewritten, row, Glide, Item, Pinned, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const MARGIN: f32 = 8.0;
/// Distance between the bar and its anchored screen edge (`0..=48 px`, default `8 px`).
pub fn edge_gap(st: &State, on: isize) -> f32 {
    st.face(on).edge_gap.clamp(0.0, smooth_core::config::MAX_EDGE_GAP)
}
/// The strip kept free for the bar.
pub fn strip(st: &State, on: isize) -> f32 {
    bar::pill_h(st, on).max(bar::H) + edge_gap(st, on) + MARGIN - 4.0
}

/// The line that shows where the middle is while a pill snaps to it: past the bar, on the side of the screen.
pub fn guide(st: &State, ctx: Ctx) -> Rect {
    const LONG: f32 = 28.0;
    let beside = edge_gap(st, ctx.monitor) + bar::pill_h(st, ctx.monitor).max(bar::H) + 6.0;
    match st.face(ctx.monitor).edge {
        Edge::Bottom => rect(ctx.w / 2.0 - 1.0, ctx.h - beside - LONG, 2.0, LONG),
        Edge::Top => rect(ctx.w / 2.0 - 1.0, beside, 2.0, LONG),
        Edge::Left => rect(beside, ctx.h / 2.0 - 1.0, LONG, 2.0),
        Edge::Right => rect(ctx.w - beside - LONG, ctx.h / 2.0 - 1.0, LONG, 2.0),
    }
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx) -> Vec<(Island, Rect)> {
    with_panel(st, sh, ctx, None)
}
/// Freely placed islands that were never moved stand where the row has them. Give them that place for good, before the row changes
/// and takes them along.
pub fn settle(st: &mut State, sh: &Shared, mut ctx: Ctx) {
    st.face_mut(ctx.monitor).free = false;
    let row = islands(st, sh, &mut ctx);
    st.face_mut(ctx.monitor).free = true;
    let vertical = st.face(ctx.monitor).edge.vertical();
    for (i, r) in row {
        let (pos, len, span) = if vertical { (r.y, r.h, ctx.h) } else { (r.x, r.w, ctx.w) };
        st.face_mut(ctx.monitor).spots.entry(i).or_insert_with(|| pin(pos, len, span, MARGIN));
    }
}
/// `who` has been taken into the hand.
pub fn take(st: &mut State, sh: &Shared, mut ctx: Ctx, who: Island) {
    st.glide = None;
    // Those without a place of their own would move with the row when this one is taken out of it.
    settle(st, sh, ctx);
    let vertical = st.face(ctx.monitor).edge.vertical();
    let span = if vertical { ctx.h } else { ctx.w };
    // Not what is on the screen: a panel that has just been closed is still there.
    let seen: Vec<_> = islands(st, sh, &mut ctx).iter().map(|(i, r)| along(vertical, *i, r)).collect();
    let others: Vec<_> = seen
        .iter()
        .filter(|p| p.kind != who)
        .map(|p| Pinned { kind: p.kind, at: st.face(ctx.monitor).spots.get(&p.kind).copied().unwrap_or_else(|| pin(p.x, p.w, span, MARGIN)), w: p.w, rest: p.w, firm: firm(st, ctx.monitor, p.kind) })
        .collect();
    st.glide = Some((ctx.monitor, Glide::new(who, &seen, free(&others, None, span, st.face(ctx.monitor).gap, MARGIN))));
}
/// It was let go in the place kept for it, and everybody stays where they are seen now.
pub fn put_down(st: &mut State, sh: &Shared, mut ctx: Ctx) {
    let Some((_, g)) = &mut st.glide else { return };
    g.land();
    let seen = islands(st, sh, &mut ctx);
    let Some((_, g)) = st.glide.take() else { return };
    settle(st, sh, ctx);
    let vertical = st.face(ctx.monitor).edge.vertical();
    let span = if vertical { ctx.h } else { ctx.w };
    let row: Vec<_> = seen.iter().map(|(i, r)| (along(vertical, *i, r), st.face(ctx.monitor).spots.get(i).copied().unwrap_or(0.5))).collect();
    let Some(k) = row.iter().position(|p| p.0.kind == g.who) else { return };
    // A hair beside the middle, so that whoever has that as well stays on the side it went to.
    let hair = [0.0, 0.01, -0.01].map(|by| {
        let at = pin(g.x + by, row[k].0.w, span, MARGIN);
        (at, rewritten(&row, k, at, span, MARGIN))
    });
    let Some((at, others)) = hair.into_iter().min_by_key(|h| h.1.len()) else { return };
    st.face_mut(ctx.monitor).spots.extend(others);
    st.face_mut(ctx.monitor).spots.insert(g.who, at);
    st.face_mut(ctx.monitor).placed.retain(|p| *p != g.who);
    st.face_mut(ctx.monitor).placed.push(g.who);
}
fn along(vertical: bool, kind: Island, r: &Rect) -> Placed<Island> {
    if vertical {
        Placed { kind, x: r.y, w: r.h }
    } else {
        Placed { kind, x: r.x, w: r.w }
    }
}
/// Who was put in place later gives way to nobody who was there before.
fn firm(st: &State, on: isize, i: Island) -> u8 {
    st.face(on).placed.iter().position(|p| *p == i).map_or(0, |n| n as u8 + 1)
}
/// This close to the width it takes by itself, a pill goes back to that.
const EDGE_PULL: f32 = 8.0;
/// One edge of a pill was pulled outwards by `by`, or pushed in, since it stood at `from`.
pub fn resize(st: &mut State, sh: &Shared, mut ctx: Ctx, who: Island, right: bool, from: Rect, by: f32) {
    let vertical = st.face(ctx.monitor).edge.vertical();
    let span = if vertical { ctx.h } else { ctx.w };
    let from_pos = if vertical { from.y } else { from.x };
    let from_len = if vertical { from.h } else { from.w };
    let from_end = if vertical { from.bottom() } else { from.right() };
    // The row stays in the middle and grows to both sides, so for the edge to be where the pointer is it takes twice as much.
    // A pill with a place of its own keeps its other edge there.
    let (by, most) = if st.face(ctx.monitor).free { (by, if right { span - MARGIN - from_pos } else { from_end - MARGIN }) } else { (by * 2.0, f32::MAX) };
    let (least, own, wide) = if vertical {
        let nat = bar::natural_vertical_len(st, ctx, who);
        if who == Island::Apps {
            (10.0 + bar::SLOT, nat, (span - 2.0 * MARGIN).max(nat))
        } else {
            (54.0, nat, 260.0)
        }
    } else if who == Island::Apps {
        let (least, own, _) = bar::widths(st, sh, ctx, who);
        (least, own, (span - 2.0 * MARGIN).max(own))
    } else {
        bar::widths(st, sh, ctx, who)
    };
    let want = (from_len + by).min(most).min(wide).max(least.min(own)).round();
    // By itself it may be narrower than any width that can be chosen.
    let back = (want - own).abs() < EDGE_PULL || want < (own + least) / 2.0 && own < least;
    if who == Island::Apps {
        st.face_mut(ctx.monitor).apps_auto_fit = back;
    }
    *width(st, ctx.monitor, who) = if back { 0.0 } else { want.max(least) };
    // Where there is no room for that, going back to it would only take some away.
    if back && want >= from_len && islands(st, sh, &mut ctx).iter().any(|p| p.0 == who && (if vertical { p.1.h } else { p.1.w }) < from_len - 1.0) {
        if who == Island::Apps {
            st.face_mut(ctx.monitor).apps_auto_fit = false;
        }
        *width(st, ctx.monitor, who) = want.max(least);
    }
    if st.face(ctx.monitor).free {
        st.lead = Some(who);
        if let Some((_, r)) = islands(st, sh, &mut ctx).into_iter().find(|p| p.0 == who) {
            let r_len = if vertical { r.h } else { r.w };
            let start = if right { from_pos } else { from_end - r_len };
            st.face_mut(ctx.monitor).spots.insert(who, pin(start, r_len, span, MARGIN));
        }
    }
}
/// The edge was let go.
pub fn resized(st: &mut State, sh: &Shared, mut ctx: Ctx, who: Island) {
    let vertical = st.face(ctx.monitor).edge.vertical();
    // For `Island::Apps`, `apps_width` is a dynamic maximum cap (shrinks when fewer apps are open,
    // grows up to this cap as apps open, then shows `•••`), so preserve the dragged cap as-is.
    if who != Island::Apps {
        let got = islands(st, sh, &mut ctx).into_iter().find(|p| p.0 == who).map_or(0.0, |p| if vertical { p.1.h } else { p.1.w });
        let w = width(st, ctx.monitor, who);
        if *w > 0.0 {
            *w = got;
        }
    }
    if st.lead.take().is_some() {
        st.face_mut(ctx.monitor).placed.retain(|p| *p != who);
        st.face_mut(ctx.monitor).placed.push(who);
    }
}
fn width(st: &mut State, on: isize, who: Island) -> &mut f32 {
    if who == Island::Apps {
        &mut st.face_mut(on).apps_width
    } else {
        &mut st.face_mut(on).pill_width
    }
}
/// An island that has turned into a panel.
#[derive(Clone, Copy)]
struct Grown {
    who: Island,
    size: (f32, f32),
    /// Where on the island somebody clicked, if that matters.
    over: Option<f32>,
}
impl Grown {
    /// Its left edge, how wide it gets, and what of that counts for its place among the others.
    fn width(&self, p: &Placed<Island>) -> (f32, f32, f32) {
        let w = self.size.0;
        if w >= p.w {
            return (p.x, w, p.w);
        }
        let middle = self.over.unwrap_or(p.x + p.w / 2.0);
        ((middle - w / 2.0).clamp(p.x, p.x + p.w - w), w, w)
    }
}
/// `grown`: the others make room for it.
fn with_panel(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<Grown>) -> Vec<(Island, Rect)> {
    let vertical = st.face(ctx.monitor).edge.vertical();
    let span = if vertical { ctx.h } else { ctx.w };
    let gap = st.face(ctx.monitor).gap;
    let focus_filter = st.focus_active() && st.cfg.home.focus_hide_pills;
    let home_i = crate::overlay::home_island(st, ctx.monitor);
    let order: Vec<Island> = st
        .face(ctx.monitor)
        .order
        .iter()
        .copied()
        .filter(|i| *i != Island::Notifications || st.cfg.alerts.center == NotesPlace::Pill)
        .filter(|i| !focus_filter || matches!(i, Island::Pill | Island::Apps | Island::Status) || *i == home_i)
        .collect();
    let mid = order.iter().position(|i| *i == Island::Pill).or_else(|| order.iter().position(|i| *i == Island::Apps)).unwrap_or(0);
    let main_len = |i: Island, ctx: Ctx| {
        let s = bar::size(st, sh, ctx, i);
        if vertical {
            s.1
        } else {
            s.0
        }
    };
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { main_len(*i, *ctx) } }).collect();
    // The apps take what the others leave.
    let n = st.dock_on(ctx.monitor).len();
    let inline = if vertical { 0.0 } else { bar::inline_pill_width(st, sh, ctx.monitor) };
    let dock = order.contains(&Island::Apps);
    // When `apps_auto_fit` is enabled, keep compact SLOT spacing (no stretched empty gaps) and stop cleanly
    // before colliding with neighboring pills when free-positioned.
    let neighbor_cap = if st.face(ctx.monitor).apps_auto_fit && st.face(ctx.monitor).free && dock {
        if let Some(&apps_at) = st.face(ctx.monitor).spots.get(&Island::Apps) {
            let apps_c = MARGIN + apps_at * (span - 2.0 * MARGIN);
            let mut left_bound = MARGIN;
            let mut right_bound = span - MARGIN;
            for it in items.iter().filter(|it| it.kind != Island::Apps) {
                if let Some(&at) = st.face(ctx.monitor).spots.get(&it.kind) {
                    let pos = MARGIN + at * (span - 2.0 * MARGIN - it.w).max(0.0);
                    let mid_n = pos + it.w * 0.5;
                    if mid_n < apps_c {
                        left_bound = left_bound.max(pos + it.w + gap);
                    } else if mid_n > apps_c {
                        right_bound = right_bound.min(pos - gap);
                    }
                }
            }
            (right_bound - left_bound).max(10.0 + bar::SLOT * 2.0 + inline)
        } else {
            f32::MAX
        }
    } else {
        f32::MAX
    };
    let want = if st.face(ctx.monitor).apps_auto_fit { f32::MAX } else { Some(st.face(ctx.monitor).apps_width).filter(|w| *w > 0.0).unwrap_or(f32::MAX) };
    let mut left;
    loop {
        // Start, and a button to choose apps where there are none.
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + gap).sum();
        let (least, room) = (10.0 + bar::SLOT * if n == 0 && st.cfg.bar.launcher { 2.0 } else { 1.0 } + inline, span - MARGIN * 2.0 - others);
        left = room;
        ctx.apps = fit_apps(n, bar::SLOT, least, room.min(want));
        let min_apps_len = if vertical { bar::natural_vertical_apps_len(st, ctx.monitor, ctx.apps) } else { bar::apps_width(st, sh, ctx.monitor, ctx.apps, 0.0) };
        // Made narrow on purpose, they need no more than that.
        if room >= 0.0 && !dock || ctx.apps >= n.min(4).min(fit_apps(n, bar::SLOT, least, want)) && room >= least.max(min_apps_len) {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed() && i.kind != Island::Pill).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    if st.face(ctx.monitor).apps_auto_fit && neighbor_cap < left {
        let least = 10.0 + bar::SLOT * if n == 0 && st.cfg.bar.launcher { 2.0 } else { 1.0 } + inline;
        ctx.apps = fit_apps(n, bar::SLOT, least, neighbor_cap);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        // Dynamic max-width cap: always use compact natural size for `ctx.apps` so the pill shrinks
        // when apps close, grows slot-by-slot as apps open, and stops at the last dragged edge with `•••`.
        if vertical {
            i.w = bar::natural_vertical_apps_len(st, ctx.monitor, ctx.apps);
        } else {
            i.w = main_len(Island::Apps, *ctx);
        }
    }
    // Nobody is left to give up a place, so a pill of a chosen width has to be content with less.
    let over = items.iter().map(|i| i.w + gap).sum::<f32>() - gap - (span - MARGIN * 2.0);
    if !vertical {
        if let Some(p) = items.iter_mut().find(|i| i.kind == Island::Pill && over > 0.0 && st.face(ctx.monitor).pill_width > 0.0) {
            // But never with less than it would take by itself.
            let (least, own, _) = bar::widths(st, sh, *ctx, Island::Pill);
            p.w = (p.w - over).floor().max(least).max(own.min(p.w));
        }
    }
    // Then they move together, and on the smallest of screens the clock and the bell go as well.
    let room = span - MARGIN * 2.0;
    let wide = |v: &[Item<Island>]| v.iter().map(|i| i.w).sum::<f32>();
    for out in [Island::Notifications, Island::Status] {
        if wide(&items) > room && items.len() > 1 {
            items.retain(|i| i.kind != out);
        }
    }
    let gap = gap.min((room - wide(&items)) / (items.len().max(2) - 1) as f32).max(0.0);
    let mut placed = row(&items, span, gap);
    let grown_main = |g: Grown| if vertical { g.size.1 } else { g.size.0 };
    if st.face(ctx.monitor).free {
        // Who has not been moved yet stands where it would in the row.
        let own: Vec<_> = placed
            .iter()
            .map(|p| {
                let at = st.face(ctx.monitor).spots.get(&p.kind).copied().unwrap_or_else(|| pin(p.x, p.w, span, MARGIN));
                Pinned { kind: p.kind, at, w: p.w, rest: p.w, firm: firm(st, ctx.monitor, p.kind) }
            })
            .collect();
        placed = match st.glide.as_ref().filter(|g| g.0 == ctx.monitor && own.iter().any(|i| i.kind == g.1.who)) {
            Some((_, g)) => {
                let mut own = own;
                for i in own.iter_mut().filter(|i| i.kind == g.who) {
                    i.at = pin(g.x, i.w, span, MARGIN);
                }
                own.sort_by(|a, b| a.at.total_cmp(&b.at));
                own.sort_by_key(|i| match i.kind {
                    k if g.before.contains(&k) => 0,
                    k if k == g.who => 1,
                    _ => 2,
                });
                in_order(own, Some(g.who), span, gap, MARGIN)
            }
            None => free(&own, st.lead, span, gap, MARGIN),
        };
        if let Some(g) = grown {
            let own: Vec<_> = placed
                .iter()
                .map(|p| {
                    let (x, w, rest) = if p.kind != g.who {
                        (p.x, p.w, p.w)
                    } else if vertical {
                        let gl = grown_main(g).min(span - 2.0 * MARGIN).max(p.w);
                        (p.x, gl, p.w)
                    } else {
                        g.width(p)
                    };
                    Pinned { kind: p.kind, at: pin(x, rest, span, MARGIN), w, rest, firm: firm(st, ctx.monitor, p.kind) }
                })
                .collect();
            placed = free(&own, Some(g.who), span, gap, MARGIN);
        }
    } else if let Some(g) = grown {
        let gl = grown_main(g);
        let at = order.iter().position(|o| *o == g.who).unwrap_or(mid);
        let side = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        let hold = if vertical { side } else { placed.iter().find(|p| p.kind == g.who && gl < p.w).map_or(side, |p| (g.width(p).0 - p.x) / (p.w - gl)) };
        placed = grow(&placed, g.who, gl, hold, span, gap, MARGIN);
    }
    let eg = edge_gap(st, ctx.monitor);
    let ph = bar::pill_h(st, ctx.monitor);
    let anchor = ph.max(bar::H);
    if vertical {
        let right = st.face(ctx.monitor).edge == Edge::Right;
        let line_x = if right { ctx.w - eg - anchor / 2.0 } else { eg + anchor / 2.0 };
        let max_w = (ctx.w - eg - MARGIN).max(anchor);
        let place = |p: Placed<Island>| {
            let w = match grown {
                Some(g) if g.who == p.kind => g.size.0.min(max_w),
                _ => anchor,
            };
            let h = match grown {
                Some(g) if g.who == p.kind => g.size.1.min((ctx.h - 2.0 * MARGIN).max(p.w)),
                _ => p.w,
            };
            let x = (if right { line_x + anchor / 2.0 - w } else { line_x - anchor / 2.0 }).clamp(MARGIN, (ctx.w - MARGIN - w).max(MARGIN));
            let y = p.x.clamp(MARGIN, (ctx.h - MARGIN - h).max(MARGIN));
            (p.kind, rect(x, y, w, h))
        };
        return placed.into_iter().map(place).collect();
    }
    let bottom = st.face(ctx.monitor).edge == Edge::Bottom;
    let line = if bottom { ctx.h - eg - anchor / 2.0 } else { eg + anchor / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { ph } else { bar::H };
        let h = match grown {
            Some(g) if g.who == p.kind => g.size.1,
            _ if p.kind == Island::Pill => bar::size(st, sh, *ctx, Island::Pill).1,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// The button of a folded bar, at `at` along the edge like a pill with a place of its own, or where the middle of the pill was.
pub fn button(st: &State, ctx: Ctx, at: Option<f32>, pill: f32) -> Rect {
    let d = bar::pill_h(st, ctx.monitor);
    let eg = edge_gap(st, ctx.monitor);
    let beside = (d.max(bar::H) - d) / 2.0 + eg;
    if st.face(ctx.monitor).edge.vertical() {
        let room = (ctx.h - 2.0 * MARGIN - d).max(0.0);
        let y = at.map_or(pill - d / 2.0, |a| MARGIN + a.clamp(0.0, 1.0) * room).clamp(MARGIN, MARGIN + room);
        let x = if st.face(ctx.monitor).edge == Edge::Right { ctx.w - beside - d } else { beside };
        return rect(x, y, d, d);
    }
    let room = (ctx.w - 2.0 * MARGIN - d).max(0.0);
    let x = at.map_or(pill - d / 2.0, |a| MARGIN + a.clamp(0.0, 1.0) * room).clamp(MARGIN, MARGIN + room);
    rect(x, if st.face(ctx.monitor).edge == Edge::Bottom { ctx.h - beside - d } else { beside }, d, d)
}

/// The same with a panel open, and the island it has grown out of. On a screen that has no room for that island there is none:
/// then the panel floats. `from`: what was clicked for it.
pub fn opened(st: &State, sh: &Shared, ctx: &mut Ctx, open: Option<(&What, Rect)>) -> (Vec<(Island, Rect)>, Option<Island>) {
    let rest = islands(st, sh, ctx);
    let what = open.map(|o| o.0);
    let from = what.and_then(|w| crate::overlay::grows_from(st, w, ctx.monitor)).filter(|i| rest.iter().any(|r| r.0 == *i));
    match (from, what) {
        (Some(i), Some(w)) => {
            let size = views::size(st, sh, *ctx, w);
            let over = open.map(|o| o.1).filter(|r| r.w > 0.0).map(|r| if st.face(ctx.monitor).edge.vertical() { r.cy() } else { r.cx() });
            (with_panel(st, sh, ctx, Some(Grown { who: i, size, over })), Some(i))
        }
        _ => (rest, None),
    }
}
/// Where something goes that has no island. `magnified`: `from` is an app that reaches above the bar.
pub fn floating(st: &State, sh: &Shared, ctx: Ctx, what: &What, from: Rect, magnified: bool) -> Rect {
    let s = views::size(st, sh, ctx, what);
    match what {
        What::Start | What::StartApps if st.start_style() == StartStyle::Pill => spotlight(ctx, s),
        What::Voice => {
            let eg = edge_gap(st, ctx.monitor);
            let bar_h = bar::pill_h(st, ctx.monitor).max(bar::H);
            let x = ((ctx.w - s.0) * 0.5).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
            let y = if st.face(ctx.monitor).edge == Edge::Bottom {
                (ctx.h - eg - bar_h - s.1 - 18.0).clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN))
            } else {
                (ctx.h - s.1 - 36.0).clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN))
            };
            rect(x, y, s.0, s.1)
        }
        w if crate::overlay::in_the_middle(st, w) => middle(ctx, s),
        What::Menu(_) => at(st, ctx, from.x, from.y, s),
        What::FolderMenu(_) => {
            let bar_h = bar::pill_h(st, ctx.monitor).max(bar::H);
            let eg = edge_gap(st, ctx.monitor);
            let anchor = match st.face(ctx.monitor).edge {
                Edge::Bottom => {
                    let (x, w) = if from == Rect::default() { (ctx.w / 2.0, 0.0) } else { (from.x, from.w) };
                    rect(x, ctx.h - eg - bar_h, w, bar_h)
                }
                Edge::Top => {
                    let (x, w) = if from == Rect::default() { (ctx.w / 2.0, 0.0) } else { (from.x, from.w) };
                    rect(x, eg, w, bar_h)
                }
                Edge::Left => {
                    let (y, h) = if from == Rect::default() { (ctx.h / 2.0, 0.0) } else { (from.y, from.h) };
                    rect(eg, y, bar_h, h)
                }
                Edge::Right => {
                    let (y, h) = if from == Rect::default() { (ctx.h / 2.0, 0.0) } else { (from.y, from.h) };
                    rect(ctx.w - eg - bar_h, y, bar_h, h)
                }
            };
            smooth_core::folders::menu_rect(st.face(ctx.monitor).edge, ctx.w, ctx.h, eg.max(MARGIN), bar_h, anchor, s, 4.0)
        }
        What::Tip(_) | What::AppVolume => above(st, ctx, from, s, if magnified { 19.0 } else { 9.0 }),
        _ => above(st, ctx, from, s, 10.0),
    }
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let eg = edge_gap(st, ctx.monitor);
    let bar_h = bar::pill_h(st, ctx.monitor).max(bar::H);
    match st.face(ctx.monitor).edge {
        Edge::Bottom | Edge::Top => {
            let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
            let bottom = ctx.h - eg - bar_h;
            let y = if st.face(ctx.monitor).edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(eg + bar_h - 3.0) + gap };
            rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
        }
        Edge::Left => {
            let y = (from.cy() - s.1 / 2.0).clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN));
            let x = from.right().max(eg + bar_h - 3.0) + gap;
            rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), y, s.0, s.1)
        }
        Edge::Right => {
            let y = (from.cy() - s.1 / 2.0).clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN));
            let right_lim = ctx.w - eg - bar_h;
            let x = from.x.min(right_lim + 3.0) - gap - s.0;
            rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), y, s.0, s.1)
        }
    }
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bar_strip = strip(st, ctx.monitor);
    match st.face(ctx.monitor).edge {
        Edge::Bottom if y > ctx.h - bar_strip => return above(st, ctx, rect(x, ctx.h - bar_strip, 0.0, 0.0), s, 4.0),
        Edge::Top if y < bar_strip => return above(st, ctx, rect(x, bar_strip, 0.0, 0.0), s, 4.0),
        Edge::Left if x < bar_strip => return above(st, ctx, rect(bar_strip, y, 0.0, 0.0), s, 4.0),
        Edge::Right if x > ctx.w - bar_strip => return above(st, ctx, rect(ctx.w - bar_strip, y, 0.0, 0.0), s, 4.0),
        _ => {}
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}
/// The search field stays where it is while results grow below it.
pub fn spotlight(ctx: Ctx, s: (f32, f32)) -> Rect {
    let x = ((ctx.w - s.0) / 2.0).round().max(MARGIN);
    let y = ((ctx.h - 460.0) / 2.0).clamp(MARGIN + 24.0, (ctx.h - s.1 - MARGIN).max(MARGIN)).round();
    rect(x, y, s.0, s.1)
}
pub fn banners(st: &State, sh: &Shared, ctx: Ctx, ids: &[u64]) -> Vec<(u64, Rect)> {
    let place = match st.cfg.alerts.place {
        AlertPlace::BottomRight | AlertPlace::TopCenter | AlertPlace::BottomCenter => st.cfg.alerts.place,
        _ => AlertPlace::TopRight,
    };
    let bar_clear = edge_gap(st, ctx.monitor) + bar::pill_h(st, ctx.monitor).max(bar::H) + 12.0;
    let top_clear = if st.face(ctx.monitor).edge == Edge::Top { bar_clear } else { banner::MARGIN_TOP };
    let bottom_clear = if st.face(ctx.monitor).edge == Edge::Bottom { bar_clear } else { banner::MARGIN_TOP };
    let left_clear = if st.face(ctx.monitor).edge == Edge::Left { bar_clear } else { banner::MARGIN_X };
    let right_clear = if st.face(ctx.monitor).edge == Edge::Right { bar_clear } else { banner::MARGIN_X };
    let x_for = |w: f32| match place {
        AlertPlace::TopCenter | AlertPlace::BottomCenter => ((ctx.w - w) / 2.0).clamp(left_clear, (ctx.w - w - right_clear).max(left_clear)),
        _ => (ctx.w - w - right_clear).max(left_clear),
    };
    let from_bottom = matches!(place, AlertPlace::BottomRight | AlertPlace::BottomCenter);
    let mut out = Vec::with_capacity(ids.len());
    if from_bottom {
        let mut bottom = ctx.h - bottom_clear;
        for &id in ids {
            let (w, h) = banner::size(st, sh, id);
            let y = (bottom - h).max(top_clear);
            out.push((id, rect(x_for(w), y, w, h)));
            bottom = y - banner::GAP;
        }
    } else {
        let mut y = top_clear;
        let max_bottom = (ctx.h - bottom_clear).max(top_clear);
        for &id in ids {
            let (w, h) = banner::size(st, sh, id);
            let y_clamped = if y + h > max_bottom { (max_bottom - h).max(top_clear) } else { y };
            out.push((id, rect(x_for(w), y_clamped, w, h)));
            y = y_clamped + h + banner::GAP;
        }
    }
    out
}
/// In the very corner on the same edge as the bar, so it can be hit without looking and never stretches `input` full-screen when the bar is at the top.
pub fn desktop(ctx: Ctx, edge: Edge) -> Rect {
    match edge {
        Edge::Top => rect((ctx.w - 14.0).max(0.0), 0.0, 14.0, 44.0),
        Edge::Bottom => rect((ctx.w - 14.0).max(0.0), (ctx.h - 44.0).max(0.0), 14.0, 44.0),
        Edge::Left => rect(0.0, (ctx.h - 44.0).max(0.0), 14.0, 44.0),
        Edge::Right => rect((ctx.w - 14.0).max(0.0), (ctx.h - 44.0).max(0.0), 14.0, 44.0),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    pub fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    /// Found through the search of the open pill, for example: what it comes from is then as tall as the screen.
    #[test]
    fn a_folder_opened_from_a_tall_panel_is_as_tall_as_its_page() {
        use smooth_core::folders::*;
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom] {
            for (w, h) in [(1366.0, 768.0), (1920.0, 1080.0), (1080.0, 1920.0)] {
                let (ctx, mut st) = screen(w, h);
                st.cfg.bar.face.edge = edge;
                let top = add_folder(&mut st.folders, "Games");
                let inside = add_folder(&mut st.folders, "Old ones");
                assert!(set_parent(&mut st.folders, inside, top));
                for i in 0..30 {
                    add_item(&mut st.folders, inside, FolderItem { name: format!("Game {i}"), target: format!(r"C:\g{i}.exe"), ..Default::default() });
                }
                let what = What::FolderMenu(inside);
                let tall = rect(w / 2.0 - 228.0, MARGIN, 456.0, h - MARGIN * 2.0);
                let r = floating(&st, &sh, ctx, &what, tall, false);
                assert_eq!((r.w, r.h), views::size(&st, &sh, ctx, &what), "{edge:?} {w}x{h}: {r:?}");
                assert!(r.y >= MARGIN && r.bottom() <= h - MARGIN, "{edge:?} {w}x{h}: {r:?}");
                assert!((r.cx() - tall.cx()).abs() <= 1.0, "it still opens over what was clicked: {r:?}");
            }
        }
    }
    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = with_panel(&st, &sh, &mut ctx, grown.map(|(who, size)| Grown { who, size, over: None }));
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.face.order = Island::ALL.to_vec();
        st.cfg.alerts.center = NotesPlace::Pill;
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx);
            for must in [Island::Pill, Island::Notifications, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
    #[test]
    fn banners_stack_in_the_top_right_corner() {
        let sh = shared();
        let (ctx, mut st) = screen(1920.0, 1080.0);
        let soon = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let note = |id, body: &str| smooth_platform::notify::Note { id, uid: id as u64, app: "Mail".into(), title: "Olek".into(), body: body.into(), ..Default::default() };
        let a = st.push_toast(note(1, "Short"), soon, crate::state::To::Sender).seq;
        let b = st.push_toast(note(2, "A longer message that wraps cleanly across two lines in the banner."), soon, crate::state::To::Sender).seq;
        let placed = banners(&st, &sh, ctx, &[b, a]);
        assert_eq!(placed.len(), 2);
        assert_eq!(placed[0].1.right(), ctx.w - banner::MARGIN_X);
        assert_eq!(placed[0].1.y, banner::MARGIN_TOP);
        assert!(placed[1].1.y > placed[0].1.bottom());
        st.cfg.bar.face.edge = Edge::Top;
        let below_bar = banners(&st, &sh, ctx, &[b]);
        assert!(below_bar[0].1.y >= MARGIN + bar::PILL_H);

        // Top middle: centered horizontally, clears bar when bar is on top.
        st.cfg.alerts.place = AlertPlace::TopCenter;
        st.cfg.bar.face.edge = Edge::Bottom;
        let tc_bot = banners(&st, &sh, ctx, &[b, a]);
        assert!((tc_bot[0].1.cx() - ctx.w / 2.0).abs() <= 1.0);
        assert_eq!(tc_bot[0].1.y, banner::MARGIN_TOP);
        assert!(tc_bot[1].1.y > tc_bot[0].1.bottom());
        st.cfg.bar.face.edge = Edge::Top;
        let tc_top = banners(&st, &sh, ctx, &[b, a]);
        assert!((tc_top[0].1.cx() - ctx.w / 2.0).abs() <= 1.0);
        assert!(tc_top[0].1.y >= MARGIN + bar::PILL_H);

        // Bottom right & Bottom middle: stack upwards, clear bar when bar is on bottom.
        for place in [AlertPlace::BottomRight, AlertPlace::BottomCenter] {
            st.cfg.alerts.place = place;
            st.cfg.bar.face.edge = Edge::Bottom;
            let over_bar = banners(&st, &sh, ctx, &[b, a]);
            assert!(over_bar[0].1.bottom() <= ctx.h - (MARGIN + bar::PILL_H));
            assert!(over_bar[1].1.bottom() < over_bar[0].1.y);
            st.cfg.bar.face.edge = Edge::Top;
            let at_edge = banners(&st, &sh, ctx, &[b, a]);
            assert_eq!(at_edge[0].1.bottom(), ctx.h - banner::MARGIN_TOP);
            assert!(at_edge[1].1.y >= MARGIN + bar::PILL_H);
            if place == AlertPlace::BottomCenter {
                assert!((at_edge[0].1.cx() - ctx.w / 2.0).abs() <= 1.0);
            } else {
                assert_eq!(at_edge[0].1.right(), ctx.w - banner::MARGIN_X);
            }
        }
    }
    #[test]
    fn spotlight_search_stays_anchored_when_expanding() {
        let ctx = screen(1920.0, 1080.0).0;
        let pill = spotlight(ctx, (560.0, 58.0));
        let expanded = spotlight(ctx, (780.0, 450.0));
        assert_eq!(pill.y, expanded.y);
        assert!((pill.cx() - ctx.w / 2.0).abs() <= 1.0);
        assert!((expanded.cx() - ctx.w / 2.0).abs() <= 1.0);
    }
    #[test]
    fn notifications_island_follows_center_setting() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        assert!(!islands(&st, &sh, &mut ctx).iter().any(|i| i.0 == Island::Notifications));
        st.cfg.alerts.center = NotesPlace::Pill;
        assert!(islands(&st, &sh, &mut ctx).iter().any(|i| i.0 == Island::Notifications));
    }
    #[test]
    fn resized_pill_stays_inside_screen_on_both_edges() {
        let sh = shared();
        for edge in [Edge::Bottom, Edge::Top] {
            for size in [0.8, 1.0, 1.35] {
                for width in [0.0, 200.0, 560.0] {
                    let (mut ctx, mut st) = screen(1920.0, 1080.0);
                    st.cfg.bar.face.edge = edge;
                    st.cfg.bar.face.pill_size = size;
                    st.cfg.bar.face.pill_width = width;
                    let placed = islands(&st, &sh, &mut ctx);
                    let pill = placed.iter().find(|i| i.0 == Island::Pill).unwrap().1;
                    assert!(pill.y >= 0.0 && pill.bottom() <= ctx.h, "edge={edge:?} size={size} width={width} pill={pill:?}");
                    assert!((pill.h - bar::pill_h(&st, 0)).abs() <= 0.5);
                    assert!(width == 0.0 || pill.w == width, "asked for {width}, got {}", pill.w);
                }
            }
        }
    }
    #[test]
    fn a_resized_pill_snaps_back_to_its_own_width() {
        let sh = shared();
        for free in [false, true] {
            let who = Island::Pill;
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.face.free = free;
            let at = |st: &State, ctx: &mut Ctx| islands(st, &sh, ctx).into_iter().find(|p| p.0 == who).unwrap().1;
            let own = at(&st, &mut ctx);
            resize(&mut st, &sh, ctx, who, true, own, 60.0);
            resized(&mut st, &sh, ctx, who);
            let wide = at(&st, &mut ctx);
            assert!(wide.w > own.w + 50.0, "{who:?} free {free}: {own:?} {wide:?}");
            assert!(!free || (wide.x - own.x).abs() <= 1.0, "the other edge stays: {own:?} {wide:?}");
            let back = (own.w - wide.w + 5.0) / if free { 1.0 } else { 2.0 };
            resize(&mut st, &sh, ctx, who, true, wide, back);
            resized(&mut st, &sh, ctx, who);
            assert_eq!((*width(&mut st, 0, who), at(&st, &mut ctx).w), (0.0, own.w), "{who:?} free {free}");
        }
    }
    #[test]
    fn dynamic_apps_pill_shrinks_and_caps_at_last_dragged_edge() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        // Start with 6 open apps and drag narrower to cap at ~3 apps + overflow dots.
        st.tasks = (0..6).map(|i| smooth_core::tasks::Task { id: format!("app{i}"), pinned: false, windows: vec![i + 1] }).collect();
        let full = islands(&st, &sh, &mut ctx).into_iter().find(|p| p.0 == Island::Apps).unwrap().1;
        resize(&mut st, &sh, ctx, Island::Apps, true, full, -45.0);
        resized(&mut st, &sh, ctx, Island::Apps);
        let capped = islands(&st, &sh, &mut ctx).into_iter().find(|p| p.0 == Island::Apps).unwrap().1;
        assert!(capped.w < full.w, "dragging narrower caps the pill: full={} capped={}", full.w, capped.w);
        assert!(ctx.apps < 6, "overflow dots appear when apps exceed cap: shown={}", ctx.apps);
        let cap_w = st.cfg.bar.face.apps_width;
        assert!(cap_w > 0.0);

        // Close apps down to 1: pill shrinks dynamically with zero empty space.
        st.tasks.truncate(1);
        let shrunk = islands(&st, &sh, &mut ctx).into_iter().find(|p| p.0 == Island::Apps).unwrap().1;
        assert!(shrunk.w < capped.w, "pill must shrink when fewer apps are open: shrunk={} capped={}", shrunk.w, capped.w);
        assert_eq!(ctx.apps, 1);

        // Open 8 apps: pill grows back and stops at the last dragged cap with overflow dots!
        st.tasks = (0..8).map(|i| smooth_core::tasks::Task { id: format!("app{i}"), pinned: false, windows: vec![i + 1] }).collect();
        let regrown = islands(&st, &sh, &mut ctx).into_iter().find(|p| p.0 == Island::Apps).unwrap().1;
        assert!((regrown.w - capped.w).abs() <= 1.0, "must stop at last dragged cap: regrown={} capped={}", regrown.w, capped.w);
        assert!(ctx.apps < 8, "overflow dots must reappear at cap: shown={}", ctx.apps);
    }
    #[test]
    fn focus_mode_hides_non_task_pills_and_restores_them() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.face.order = vec![Island::Memory, Island::Cpu, Island::Pill, Island::Apps, Island::Ai, Island::Status];
        st.cfg.home.focus_hide_pills = true;
        st.timer = Some(crate::state::Timer { total: 1500, ends: std::time::Instant::now() + std::time::Duration::from_secs(1500), paused: None, focus: true });
        let during: Vec<Island> = islands(&st, &sh, &mut ctx).into_iter().map(|(i, _)| i).collect();
        assert_eq!(during, vec![Island::Pill, Island::Apps, Island::Status]);
        st.timer = None;
        let after: Vec<Island> = islands(&st, &sh, &mut ctx).into_iter().map(|(i, _)| i).collect();
        assert!(after.contains(&Island::Memory) && after.contains(&Island::Cpu) && after.contains(&Island::Ai));
    }
    #[test]
    fn free_islands_leave_the_space_between_them_empty() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.face.order = vec![Island::Apps, Island::Pill, Island::Status];
        let row = islands(&st, &sh, &mut ctx);
        st.cfg.bar.face.free = true;
        // Nothing moves until somebody moves it.
        for (a, b) in row.iter().zip(islands(&st, &sh, &mut ctx)) {
            assert!(a.0 == b.0 && (a.1.x - b.1.x).abs() <= 1.0, "{a:?} {b:?}");
        }
        st.cfg.bar.face.spots = [(Island::Status, 0.0), (Island::Pill, 0.5), (Island::Apps, 1.0)].into();
        let v = islands(&st, &sh, &mut ctx);
        assert_eq!((v[0].0, v[0].1.x, v[2].0, v[2].1.right()), (Island::Status, MARGIN, Island::Apps, ctx.w - MARGIN));
        assert!((v[1].1.cx() - ctx.w / 2.0).abs() <= 1.0 && v[1].1.x - v[0].1.right() > 200.0);
        // A panel at the left end opens to the right, and the others stay.
        let open = with_panel(&st, &sh, &mut ctx, Some(Grown { who: Island::Status, size: (384.0, 500.0), over: None }));
        assert_eq!((open[0].1.x, open[0].1.w, open[1].1, open[2].1), (MARGIN, 384.0, v[1].1, v[2].1));
    }
    #[test]
    fn a_crowded_display_does_not_move_the_others() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.face.free = true;
        st.cfg.bar.face.spots = [(Island::Status, 0.62), (Island::Pill, 0.5), (Island::Apps, 0.3)].into();
        st.cfg.bar.face.placed = vec![Island::Apps, Island::Status, Island::Pill];
        let before = islands(&st, &sh, &mut ctx);
        // Something large opens, and there is a narrow display too.
        let (mut narrow, _) = screen(1080.0, 1920.0);
        islands(&st, &sh, &mut narrow);
        let open = with_panel(&st, &sh, &mut ctx, Some(Grown { who: Island::Pill, size: (900.0, 500.0), over: None }));
        let of = |v: &[(Island, Rect)], i: Island| v.iter().find(|p| p.0 == i).unwrap().1;
        assert!(of(&open, Island::Status).x > of(&before, Island::Status).x + 50.0);
        assert!((of(&open, Island::Pill).cx() - 960.0).abs() <= 1.0, "it stays in the middle");
        assert_eq!(islands(&st, &sh, &mut ctx), before);
    }
    #[test]
    fn the_guide_stands_over_the_middle_beside_the_bar() {
        let sh = shared();
        for edge in [Edge::Bottom, Edge::Top] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.face.edge = edge;
            let g = guide(&st, ctx);
            assert!(g.cx() == ctx.w / 2.0 && g.y >= 0.0 && g.bottom() <= ctx.h);
            for (_, r) in islands(&st, &sh, &mut ctx) {
                assert!(g.bottom() <= r.y || g.y >= r.bottom(), "{edge:?} {g:?} {r:?}");
            }
        }
    }
    #[test]
    fn bar_works_cleanly_without_separate_pill() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.face.order.retain(|i| *i != Island::Pill);
        let placed = islands(&st, &sh, &mut ctx);
        assert!(!placed.iter().any(|i| i.0 == Island::Pill));
        let apps = placed.iter().find(|i| i.0 == Island::Apps).unwrap().1;
        assert!(apps.w > bar::SLOT + 20.0, "apps island embeds inline pill segment");
        assert!(apps.y >= 0.0 && apps.bottom() <= ctx.h);
    }
    #[test]
    fn folders_island_fits_on_bar_on_both_edges() {
        let sh = shared();
        for populated in [false, true] {
            for edge in [Edge::Bottom, Edge::Top] {
                let (mut ctx, mut st) = screen(1920.0, 1080.0);
                st.cfg.bar.face.edge = edge;
                if populated {
                    smooth_core::folders::add_folder(&mut st.folders, "Work");
                    smooth_core::folders::add_folder(&mut st.folders, "Games");
                }
                let placed = islands(&st, &sh, &mut ctx);
                let folders = placed.iter().find(|i| i.0 == Island::Folders).unwrap().1;
                assert!(folders.w > 0.0 && folders.h == bar::H);
                assert!(folders.x >= MARGIN && folders.right() <= ctx.w - MARGIN);
                assert!(folders.y >= 0.0 && folders.bottom() <= ctx.h);
            }
        }
    }
    #[test]
    fn the_button_of_a_folded_bar_stays_on_the_screen() {
        for edge in [Edge::Bottom, Edge::Top] {
            for pill in [0.8, 1.0, 1.35] {
                for w in [400.0, 1080.0, 3840.0] {
                    let (ctx, mut st) = screen(w, 800.0);
                    (st.cfg.bar.face.edge, st.cfg.bar.face.pill_size) = (edge, pill);
                    let before = st.cfg.clone();
                    for at in [None, Some(-1.0), Some(0.0), Some(0.3), Some(1.0), Some(9.0)] {
                        for x in [0.0, w / 2.0, w] {
                            let b = button(&st, ctx, at, x);
                            assert!(b.w == b.h && b.x >= MARGIN - 0.01 && b.right() <= w - MARGIN + 0.01 && b.y >= MARGIN - 0.01 && b.bottom() <= 800.0 - MARGIN + 0.01, "{b:?}");
                        }
                    }
                    let mid = button(&st, ctx, None, w / 2.0);
                    assert!((mid.cx() - w / 2.0).abs() < 0.01, "where the pill was");
                    // Dropped there, it is there.
                    assert!((button(&st, ctx, Some(pin(mid.x, mid.w, w, MARGIN)), 0.0).x - mid.x).abs() < 0.01);
                    assert_eq!(st.cfg, before);
                }
            }
        }
    }
}
