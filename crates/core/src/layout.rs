//! Where the islands go: side by side, the whole row in the middle of the screen.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// A row of islands, centred as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (row[at], (width - margin - w).max(margin));
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w, ..old };
    let mut out = vec![new];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        x += p.w + gap;
    }
    out
}

/// An island with a place of its own. `at` is 0 at the left end of the bar, 1 at the right one, and
/// says which point of it stays where it is when its width changes, so one at an end stays there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pinned<K> {
    pub kind: K,
    pub at: f32,
    pub w: f32,
    /// Its width while it is no panel: that decides who is nearest to whom.
    pub rest: f32,
    /// Who was put in place later has the higher number, and gives way to nobody with a lower one.
    pub firm: u8,
}

pub fn pin(x: f32, w: f32, width: f32, margin: f32) -> f32 {
    let room = width - 2.0 * margin - w;
    if room < 1.0 {
        0.5
    } else {
        ((x - margin) / room).clamp(0.0, 1.0)
    }
}
fn unpin(at: f32, w: f32, width: f32, margin: f32) -> f32 {
    margin + at * (width - 2.0 * margin - w).max(0.0)
}

/// How near an island has to come to an end of the bar to be drawn there.
const END_PULL: f32 = 12.0;
/// The middle reaches further, and holds an island still while it is within `MIDDLE_HOLD`.
const MIDDLE_PULL: f32 = 36.0;
const MIDDLE_HOLD: f32 = 20.0;

/// Where a dragged island is drawn, and where it goes when it is let go there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub x: f32,
    /// The end or the middle it is close enough to.
    pub to: Option<f32>,
    pub middle: bool,
}

/// The ends and the middle of the bar attract an island of width `w` whose left side the pointer has
/// at `x`. It never jumps on the way: the nearer it is, the less it leaves them.
pub fn pull(x: f32, w: f32, width: f32, margin: f32) -> Pull {
    let (first, middle, last) = (margin, (width - w) / 2.0, width - margin - w);
    // An island nearly as wide as the bar has its ends close to each other, so they share what is between them.
    let ends = END_PULL.min(middle - first);
    if let Some(end) = [first, last].into_iter().find(|e| (e - x).abs() < ends) {
        return Pull { x: end + (x - end) * (x - end).abs() / ends, to: Some(end), middle: false };
    }
    let reach = MIDDLE_PULL.min(middle - first - ends);
    let (off, hold) = (x - middle, reach * MIDDLE_HOLD / MIDDLE_PULL);
    if off.abs() >= reach {
        return Pull { x, to: None, middle: false };
    }
    let left = ((off.abs() - hold).max(0.0) * reach / (reach - hold)).copysign(off);
    let near = left.abs() < END_PULL;
    Pull { x: middle + left, to: near.then_some(middle), middle: near }
}

/// Every island at its own place, moved no further than it takes to keep `gap` between them. `first`
/// stays and the others step aside. Who does not fit is left out, the furthest from it first.
pub fn free<K: Copy + PartialEq>(items: &[Pinned<K>], first: Option<K>, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let centre = |i: &Pinned<K>| unpin(i.at, i.rest, width, margin) + i.rest / 2.0;
    let mut list = items.to_vec();
    // Not by their middles: those move with the width, and two neighbours would trade places because one of them has more to
    // say. `at` orders islands that stand next to each other the same way, whatever they are as wide as.
    list.sort_by(|a, b| a.at.total_cmp(&b.at));
    let total = |l: &[Pinned<K>]| l.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let room = width - 2.0 * margin;
    // The gap may have been chosen so that they just fit; a rounding error is no reason to leave one out.
    while list.len() > 1 && total(&list) > room + 0.1 {
        let mid = list.iter().find(|i| Some(i.kind) == first).map_or(width / 2.0, centre);
        let far = |i: &Pinned<K>| (centre(i) - mid).abs();
        let out = (0..list.len()).filter(|k| Some(list[*k].kind) != first).max_by(|a, b| far(&list[*a]).total_cmp(&far(&list[*b])));
        list.remove(out.unwrap_or(0));
    }
    // With the widths taken out, "do not overlap" becomes "do not go back", and those that would are
    // drawn together at their mean.
    let mut before = 0.0;
    let mut runs: Vec<(f64, f64, usize)> = vec![];
    for i in &list {
        let weight = 1e3f64.powi(if Some(i.kind) == first { 40 } else { i.firm.min(39) as i32 });
        let mut run = ((unpin(i.at, i.w, width, margin) - before) as f64, weight, 1);
        while let Some(p) = runs.last().copied().filter(|p| p.0 > run.0) {
            runs.pop();
            run = ((p.0 * p.1 + run.0 * run.1) / (p.1 + run.1), p.1 + run.1, p.2 + run.2);
        }
        runs.push(run);
        before += i.w + gap;
    }
    let last = (margin + room - total(&list)).max(margin);
    let starts = runs.iter().flat_map(|r| std::iter::repeat_n((r.0 as f32).clamp(margin, last).round(), r.2));
    let mut before = 0.0;
    list.iter()
        .zip(starts)
        .map(|(i, x)| {
            let p = Placed { kind: i.kind, x: x + before, w: i.w };
            before += i.w + gap;
            p
        })
        .collect()
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

/// Tight bounding box `(x, y, w, h)` covering `boxes`, clamped to `0..w` and `0..h`.
/// Empty input yields `(0, 0, 1, 1)` so an input window stays tiny and never spans the screen.
pub fn input_bounds(boxes: &[(i32, i32, i32, i32, i32)], w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (mw, mh) = (w.max(0), h.max(0));
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(l, t, r, b, _) in boxes {
        let (l, t, r, b) = (l.clamp(0, mw), t.clamp(0, mh), r.clamp(0, mw), b.clamp(0, mh));
        if r > l && b > t {
            min_x = min_x.min(l);
            min_y = min_y.min(t);
            max_x = max_x.max(r);
            max_y = max_y.max(b);
        }
    }
    if min_x < max_x && min_y < max_y {
        (min_x, min_y, max_x - min_x, max_y - min_y)
    } else {
        (0, 0, 1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neighbours_never_trade_places_because_of_their_width() {
        // Side by side with these widths, and then with any others.
        let (width, margin) = (1000.0, 8.0);
        for old in [[40.0, 300.0, 60.0], [300.0, 40.0, 40.0], [90.0, 90.0, 500.0]] {
            for start in [8.0, 200.0, 400.0] {
                let mut x = start;
                let ats = old.map(|w| {
                    let at = pin(x, w, width, margin);
                    x += w;
                    at
                });
                for new in [[40.0; 3], [400.0, 30.0, 30.0], [30.0, 400.0, 30.0], [30.0, 30.0, 400.0]] {
                    let items: Vec<_> = (0..3).map(|i| Pinned { kind: i, at: ats[i], w: new[i], rest: new[i], firm: 0 }).collect();
                    let p = free(&items, None, width, 0.0, margin);
                    assert_eq!(p.iter().map(|p| p.kind).collect::<Vec<_>>(), [0, 1, 2], "{old:?} at {start} -> {new:?}");
                }
            }
        }
    }
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    fn own(kind: char, at: f32, w: f32) -> Pinned<char> {
        Pinned { kind, at, w, rest: w, firm: 0 }
    }
    #[test]
    fn who_was_pushed_goes_back() {
        let x = |items: &[Pinned<char>], width: f32| free(items, None, width, 8.0, 8.0).iter().map(|p| (p.kind, p.x)).collect::<Vec<_>>();
        let mut items = [own('l', 0.36, 180.0), own('m', 0.5, 200.0), own('r', 0.62, 160.0)];
        items[1].firm = 1;
        let before = x(&items, 1920.0);
        // The middle one shows a song: it stays in the middle and pushes both, as far as it takes.
        items[1].w = 520.0;
        let wide = x(&items, 1920.0);
        assert_eq!((wide[0].1, wide[1].1, wide[2].1), (700.0 - 8.0 - 180.0, 700.0, 1228.0));
        // A display too narrow for them changes nothing for the others.
        let _ = x(&items, 700.0);
        items[1].w = 200.0;
        assert_eq!(x(&items, 1920.0), before);
    }
    #[test]
    fn who_was_put_there_last_stays() {
        let mut items = [own('a', 0.5, 200.0), own('b', 0.50001, 200.0), own('c', 0.55, 200.0)];
        (items[0].firm, items[1].firm, items[2].firm) = (1, 2, 3);
        let p = free(&items, None, 1920.0, 8.0, 8.0);
        let c = unpin(0.55, 200.0, 1920.0, 8.0).round();
        assert_eq!((p[2].kind, p[2].x, p[1].x, p[0].x), ('c', c, c - 208.0, c - 416.0));
        items[2].at = 0.9;
        let p = free(&items, None, 1920.0, 8.0, 8.0);
        assert_eq!((p[1].kind, p[1].x, p[0].x), ('b', 860.0, 652.0), "and it is back in the middle");
    }
    #[test]
    fn everyone_stays_where_it_was_put() {
        let p = free(&[own('m', 0.5, 200.0), own('r', 1.0, 100.0), own('l', 0.0, 300.0)], None, 1920.0, 8.0, 8.0);
        assert_eq!(p.iter().map(|p| (p.kind, p.x)).collect::<Vec<_>>(), [('l', 8.0), ('m', 860.0), ('r', 1812.0)]);
        // Wider or narrower, the ends stay at the ends and the middle in the middle.
        let p = free(&[own('l', 0.0, 500.0), own('m', 0.5, 90.0), own('r', 1.0, 260.0)], None, 1920.0, 8.0, 8.0);
        assert_eq!((p[0].x, p[1].x + 45.0, p[2].x + 260.0), (8.0, 960.0, 1912.0));
        for (x, w) in [(8.0, 300.0), (700.0, 220.0), (1812.0, 100.0)] {
            assert!((unpin(pin(x, w, 1920.0, 8.0), w, 1920.0, 8.0) - x).abs() < 0.01);
        }
    }
    #[test]
    fn they_step_aside_and_never_overlap() {
        let mut items = [own('a', 0.45, 200.0), own('b', 0.5, 200.0), own('c', 0.55, 200.0)];
        assert!(even(&free(&items, None, 1920.0, 8.0, 8.0)));
        let held = free(&items, Some('b'), 1920.0, 8.0, 8.0);
        assert!(even(&held) && held[1].x == 860.0, "{held:?}");
        // One that turns into a panel keeps its place in the order.
        items[0].w = 900.0;
        let p = free(&items, Some('a'), 1920.0, 8.0, 8.0);
        assert!(p.iter().map(|p| p.kind).eq("abc".chars()) && even(&p) && p[2].x + p[2].w <= 1912.0, "{p:?}");
        // What cannot fit at all goes, but not the one it is about.
        let p = free(&items, Some('a'), 1000.0, 8.0, 8.0);
        assert!(p.len() == 1 && p[0].kind == 'a');
        assert_eq!(free::<char>(&[], None, 1000.0, 8.0, 8.0), []);
    }
    #[test]
    fn the_middle_holds_what_comes_near() {
        let at = |x: f32| pull(x, 200.0, 1920.0, 8.0);
        for off in [-20.0, -7.0, 0.0, 13.0, 20.0] {
            assert_eq!(at(860.0 + off), Pull { x: 860.0, to: Some(860.0), middle: true }, "{off}");
        }
        // Let go a little further out it still goes there, and beyond that it stays where it is.
        assert!(at(884.0).x > 860.0 && at(884.0).to == Some(860.0));
        assert!(at(890.0).to.is_none());
        assert_eq!(at(897.0), Pull { x: 897.0, to: None, middle: false });
        assert_eq!((at(8.0).to, at(1715.0).to, at(8.0).middle), (Some(8.0), Some(1712.0), false));
    }
    #[test]
    fn a_pulled_island_never_jumps_or_turns_back() {
        for w in [60.0, 200.0, 1500.0, 1850.0, 1890.0, 1904.0] {
            let mut was = pull(-20.0, w, 1920.0, 8.0).x;
            for step in 1..19400 {
                let x = pull(-20.0 + step as f32 / 10.0, w, 1920.0, 8.0).x;
                assert!(x >= was - 0.01 && x - was < 0.5, "{was} to {x}, {w} wide");
                was = x;
            }
        }
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
    }
    #[test]
    fn input_bounds_tightly_wraps_active_regions() {
        assert_eq!(input_bounds(&[], 1920, 1080), (0, 0, 1, 1));
        assert_eq!(input_bounds(&[(500, 500, 500, 520, 0), (-50, -50, -10, -10, 0)], 1920, 1080), (0, 0, 1, 1));
        let bar_and_panel = [(400, 1020, 1520, 1080, 20), (760, 420, 1160, 1020, 24)];
        let b = input_bounds(&bar_and_panel, 1920, 1080);
        assert_eq!(b, (400, 420, 1120, 660));
        assert!(b.2 < 1920 && b.3 < 1080);
        assert_eq!(input_bounds(&[(-40, 1030, 2000, 1120, 18)], 1920, 1080), (0, 1030, 1920, 50));
    }
}
