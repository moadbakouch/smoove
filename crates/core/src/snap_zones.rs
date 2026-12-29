//! C6: Window Zones (`Shift + drag`) — landscape and upright/portrait layouts, hit-testing, and DPI-scaled gaps.
use crate::config::ZoneLayout;
use crate::{rect, Rect};

/// Compute physical-pixel zone rectangles inside a monitor's `work` area.
/// Automatically chooses stacked layouts on upright/portrait monitors (`work.h > work.w`).
pub fn zones_for(work: Rect, layout: ZoneLayout, gap: f32) -> Vec<Rect> {
    let g = gap.max(0.0);
    let inner = rect(work.x + g, work.y + g, (work.w - 2.0 * g).max(1.0), (work.h - 2.0 * g).max(1.0));
    let portrait = work.h > work.w;
    let cols = |weights: &[f32]| -> Vec<Rect> {
        let sum: f32 = weights.iter().sum::<f32>().max(0.001);
        let avail = (inner.w - g * (weights.len().saturating_sub(1) as f32)).max(1.0);
        let mut x = inner.x;
        let mut out = Vec::with_capacity(weights.len());
        for (i, &w) in weights.iter().enumerate() {
            let cw = if i + 1 == weights.len() { (inner.right() - x).max(1.0) } else { (avail * (w / sum)).round() };
            out.push(rect(x, inner.y, cw, inner.h));
            x += cw + g;
        }
        out
    };
    let rows = |weights: &[f32]| -> Vec<Rect> {
        let sum: f32 = weights.iter().sum::<f32>().max(0.001);
        let avail = (inner.h - g * (weights.len().saturating_sub(1) as f32)).max(1.0);
        let mut y = inner.y;
        let mut out = Vec::with_capacity(weights.len());
        for (i, &w) in weights.iter().enumerate() {
            let ch = if i + 1 == weights.len() { (inner.bottom() - y).max(1.0) } else { (avail * (w / sum)).round() };
            out.push(rect(inner.x, y, inner.w, ch));
            y += ch + g;
        }
        out
    };
    match (layout, portrait) {
        (ZoneLayout::Halves, false) => cols(&[1.0, 1.0]),
        (ZoneLayout::Halves, true) => rows(&[1.0, 1.0]),
        (ZoneLayout::Thirds, false) => cols(&[1.0, 1.0, 1.0]),
        (ZoneLayout::Thirds, true) => rows(&[1.0, 1.0, 1.0]),
        (ZoneLayout::Quarters, false) => {
            let half_w = ((inner.w - g) / 2.0).round();
            let half_h = ((inner.h - g) / 2.0).round();
            let rw = (inner.w - g - half_w).max(1.0);
            let bh = (inner.h - g - half_h).max(1.0);
            vec![
                rect(inner.x, inner.y, half_w, half_h),
                rect(inner.x + half_w + g, inner.y, rw, half_h),
                rect(inner.x, inner.y + half_h + g, half_w, bh),
                rect(inner.x + half_w + g, inner.y + half_h + g, rw, bh),
            ]
        }
        (ZoneLayout::Quarters, true) => {
            // Upright: 1 large top + 2 bottom side-by-side + 1 bottom strip (or 2x2).
            let half_w = ((inner.w - g) / 2.0).round();
            let rw = (inner.w - g - half_w).max(1.0);
            let top_h = ((inner.h - g) * 0.55).round();
            let bot_h = (inner.h - g - top_h).max(1.0);
            vec![rect(inner.x, inner.y, inner.w, top_h), rect(inner.x, inner.y + top_h + g, half_w, bot_h), rect(inner.x + half_w + g, inner.y + top_h + g, rw, bot_h)]
        }
        (ZoneLayout::Priority, false) => cols(&[0.25, 0.5, 0.25]),
        (ZoneLayout::Priority, true) => rows(&[0.25, 0.5, 0.25]),
        (ZoneLayout::Focus, false) => {
            let main_w = ((inner.w - g) * 0.66).round();
            let side_w = (inner.w - g - main_w).max(1.0);
            let half_h = ((inner.h - g) / 2.0).round();
            let bot_h = (inner.h - g - half_h).max(1.0);
            vec![rect(inner.x, inner.y, main_w, inner.h), rect(inner.x + main_w + g, inner.y, side_w, half_h), rect(inner.x + main_w + g, inner.y + half_h + g, side_w, bot_h)]
        }
        (ZoneLayout::Focus, true) => rows(&[0.64, 0.36]),
    }
}

/// Return the index of the zone containing cursor position `(px, py)` (in physical screen pixels).
pub fn hit_test(zones: &[Rect], px: f32, py: f32) -> Option<usize> {
    zones.iter().position(|z| z.contains(px, py))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_and_portrait_layouts_stay_within_work_area() {
        let land = rect(0.0, 0.0, 1920.0, 1040.0);
        let port = rect(1920.0, 0.0, 1080.0, 1880.0);
        for work in [land, port] {
            for layout in ZoneLayout::ALL {
                let zs = zones_for(work, *layout, 8.0);
                assert!(zs.len() >= 2, "{layout:?}");
                for z in &zs {
                    assert!(z.x >= work.x && z.y >= work.y && z.right() <= work.right() + 0.5 && z.bottom() <= work.bottom() + 0.5);
                    assert!(z.w > 50.0 && z.h > 50.0);
                }
            }
        }
        // Upright Halves stacks vertically instead of horizontally.
        let p_halves = zones_for(port, ZoneLayout::Halves, 8.0);
        assert!(p_halves[1].y > p_halves[0].y && (p_halves[0].x - p_halves[1].x).abs() < 1.0);
    }

    #[test]
    fn hit_test_picks_exact_zone() {
        let zs = zones_for(rect(0.0, 0.0, 1920.0, 1080.0), ZoneLayout::Thirds, 10.0);
        assert_eq!(hit_test(&zs, 100.0, 500.0), Some(0));
        assert_eq!(hit_test(&zs, 960.0, 500.0), Some(1));
        assert_eq!(hit_test(&zs, 1800.0, 500.0), Some(2));
        assert_eq!(hit_test(&zs, -5.0, 500.0), None);
    }
}
