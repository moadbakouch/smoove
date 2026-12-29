//! C5: Screenshot selection (`Win + Shift + S`) geometry, mode state, and software BGRA annotation tools.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnipMode {
    #[default]
    Area,
    Window,
    Screen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnipTool {
    #[default]
    None,
    Pen,
    Arrow,
    Blur,
    Crop,
}

/// Physical pixel rectangle inside a capture buffer (x, y relative to capture origin).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnipRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl SnipRect {
    /// Normalize a drag from `(x0, y0)` to `(x1, y1)` and clamp within `[0..max_w, 0..max_h]`.
    pub fn from_drag(x0: i32, y0: i32, x1: i32, y1: i32, max_w: i32, max_h: i32) -> Self {
        let l = x0.min(x1).clamp(0, max_w);
        let t = y0.min(y1).clamp(0, max_h);
        let r = x0.max(x1).clamp(0, max_w);
        let b = y0.max(y1).clamp(0, max_h);
        Self { x: l, y: t, w: (r - l).max(0), h: (b - t).max(0) }
    }

    pub fn is_valid(self) -> bool {
        self.w >= 4 && self.h >= 4
    }

    pub fn size_label(self) -> String {
        format!("{} × {}", self.w, self.h)
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

/// Crop a top-down 32-bit BGRA buffer to `r`.
pub fn crop_bgra(src: &[u8], sw: u32, sh: u32, r: SnipRect) -> Option<(u32, u32, Vec<u8>)> {
    if !r.is_valid() || sw == 0 || sh == 0 {
        return None;
    }
    let x0 = r.x.clamp(0, sw as i32) as usize;
    let y0 = r.y.clamp(0, sh as i32) as usize;
    let x1 = (r.x + r.w).clamp(0, sw as i32) as usize;
    let y1 = (r.y + r.h).clamp(0, sh as i32) as usize;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let dw = x1 - x0;
    let dh = y1 - y0;
    let mut out = vec![0u8; dw * dh * 4];
    for row in 0..dh {
        let s_off = ((y0 + row) * sw as usize + x0) * 4;
        let d_off = row * dw * 4;
        out[d_off..d_off + dw * 4].copy_from_slice(&src[s_off..s_off + dw * 4]);
    }
    Some((dw as u32, dh as u32, out))
}

/// Draw a smooth thick line segment onto a 32-bit BGRA buffer.
pub fn draw_line_bgra(buf: &mut [u8], w: u32, h: u32, from: (i32, i32), to: (i32, i32), radius: i32, bgra: [u8; 4]) {
    let (x0, y0) = from;
    let (x1, y1) = to;
    let dx = (x1 - x0) as f32;
    let dy = (y1 - y0) as f32;
    let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    let r2 = radius * radius;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = (x0 as f32 + dx * t).round() as i32;
        let cy = (y0 as f32 + dy * t).round() as i32;
        for oy in -radius..=radius {
            let py = cy + oy;
            if py < 0 || py >= h as i32 {
                continue;
            }
            for ox in -radius..=radius {
                if ox * ox + oy * oy > r2 {
                    continue;
                }
                let px = cx + ox;
                if px < 0 || px >= w as i32 {
                    continue;
                }
                let off = (py as usize * w as usize + px as usize) * 4;
                buf[off..off + 4].copy_from_slice(&bgra);
            }
        }
    }
}

/// Draw an arrow from `from` to `to` onto a 32-bit BGRA buffer.
pub fn draw_arrow_bgra(buf: &mut [u8], w: u32, h: u32, from: (i32, i32), to: (i32, i32), radius: i32, bgra: [u8; 4]) {
    let (x0, y0) = from;
    let (x1, y1) = to;
    draw_line_bgra(buf, w, h, from, to, radius, bgra);
    let dx = (x1 - x0) as f32;
    let dy = (y1 - y0) as f32;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 4.0 {
        return;
    }
    let angle = dy.atan2(dx);
    let head = (len * 0.24).clamp(12.0, 26.0);
    for spread in [-0.48f32, 0.48f32] {
        let a = angle + std::f32::consts::PI + spread;
        let hx = (x1 as f32 + head * a.cos()).round() as i32;
        let hy = (y1 as f32 + head * a.sin()).round() as i32;
        draw_line_bgra(buf, w, h, to, (hx, hy), radius, bgra);
    }
}

/// Pixelate/mosaic blur a rectangle inside a 32-bit BGRA buffer (irreversible redaction for sensitive text).
pub fn blur_rect_bgra(buf: &mut [u8], w: u32, h: u32, r: SnipRect, block: usize) {
    let block = block.max(4);
    let x0 = r.x.clamp(0, w as i32) as usize;
    let y0 = r.y.clamp(0, h as i32) as usize;
    let x1 = (r.x + r.w).clamp(0, w as i32) as usize;
    let y1 = (r.y + r.h).clamp(0, h as i32) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let mut by = y0;
    while by < y1 {
        let by1 = (by + block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let bx1 = (bx + block).min(x1);
            let mut sum = [0u64; 4];
            let mut n = 0u64;
            for py in by..by1 {
                for px in bx..bx1 {
                    let off = (py * w as usize + px) * 4;
                    for c in 0..4 {
                        sum[c] += buf[off + c] as u64;
                    }
                    n += 1;
                }
            }
            let avg = [(sum[0] / n.max(1)) as u8, (sum[1] / n.max(1)) as u8, (sum[2] / n.max(1)) as u8, 255];
            for py in by..by1 {
                for px in bx..bx1 {
                    let off = (py * w as usize + px) * 4;
                    buf[off..off + 4].copy_from_slice(&avg);
                }
            }
            bx = bx1;
        }
        by = by1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_clamps_drag() {
        let r = SnipRect::from_drag(300, 200, -10, 50, 1920, 1080);
        assert_eq!(r, SnipRect { x: 0, y: 50, w: 300, h: 150 });
        assert!(r.is_valid());
        assert_eq!(r.size_label(), "300 × 150");
    }

    #[test]
    fn crop_pen_arrow_and_blur_work_cleanly() {
        let mut buf = vec![0u8; 64 * 64 * 4];
        draw_arrow_bgra(&mut buf, 64, 64, (8, 8), (48, 48), 2, [0, 0, 255, 255]);
        assert!(buf.as_chunks::<4>().0.contains(&[0, 0, 255, 255]));
        blur_rect_bgra(&mut buf, 64, 64, SnipRect { x: 4, y: 4, w: 48, h: 48 }, 8);
        let (cw, ch, cropped) = crop_bgra(&buf, 64, 64, SnipRect { x: 10, y: 10, w: 20, h: 16 }).unwrap();
        assert_eq!((cw, ch, cropped.len()), (20, 16, 20 * 16 * 4));
    }
}
