//! Pure-Rust generators for Smoove's own cursors (A5), system sounds (A6), lock screen gradient (A7),
//! and folder icons (A8). Zero external binary assets, zero licensing issues.
use crate::match_win::readable_accent;

/// Cursor roles written under `HKCU\Control Panel\Cursors`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorRole {
    Arrow,
    Hand,
    IBeam,
    Wait,
    AppStarting,
    SizeNS,
    SizeWE,
    SizeNWSE,
    SizeNESW,
    SizeAll,
    No,
    Help,
    Crosshair,
    UpArrow,
}

impl CursorRole {
    pub const ALL: [CursorRole; 14] = [
        Self::Arrow,
        Self::Hand,
        Self::IBeam,
        Self::Wait,
        Self::AppStarting,
        Self::SizeNS,
        Self::SizeWE,
        Self::SizeNWSE,
        Self::SizeNESW,
        Self::SizeAll,
        Self::No,
        Self::Help,
        Self::Crosshair,
        Self::UpArrow,
    ];

    pub const fn reg_name(self) -> &'static str {
        match self {
            Self::Arrow => "Arrow",
            Self::Hand => "Hand",
            Self::IBeam => "IBeam",
            Self::Wait => "Wait",
            Self::AppStarting => "AppStarting",
            Self::SizeNS => "SizeNS",
            Self::SizeWE => "SizeWE",
            Self::SizeNWSE => "SizeNWSE",
            Self::SizeNESW => "SizeNESW",
            Self::SizeAll => "SizeAll",
            Self::No => "No",
            Self::Help => "Help",
            Self::Crosshair => "Crosshair",
            Self::UpArrow => "UpArrow",
        }
    }

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Arrow => "arrow.cur",
            Self::Hand => "hand.cur",
            Self::IBeam => "ibeam.cur",
            Self::Wait => "wait.ani",
            Self::AppStarting => "appstarting.ani",
            Self::SizeNS => "sizens.cur",
            Self::SizeWE => "sizewe.cur",
            Self::SizeNWSE => "sizenwse.cur",
            Self::SizeNESW => "sizenesw.cur",
            Self::SizeAll => "sizeall.cur",
            Self::No => "no.cur",
            Self::Help => "help.cur",
            Self::Crosshair => "crosshair.cur",
            Self::UpArrow => "uparrow.cur",
        }
    }

    pub const fn animated(self) -> bool {
        matches!(self, Self::Wait | Self::AppStarting)
    }
}

fn unpack_rgb(rgb: u32) -> (u8, u8, u8) {
    (((rgb >> 16) & 0xFF) as u8, ((rgb >> 8) & 0xFF) as u8, (rgb & 0xFF) as u8)
}

/// Signed distance to a line segment `a..b`.
fn dist_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (vx, vy) = (bx - ax, by - ay);
    let (wx, wy) = (px - ax, py - ay);
    let len2 = vx * vx + vy * vy;
    let t = if len2 < 1e-6 { 0.0 } else { ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0) };
    (px - (ax + vx * t)).hypot(py - (ay + vy * t))
}

/// Signed distance to a triangle (negative inside, positive outside).
fn sd_triangle(px: f32, py: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let d = dist_seg(px, py, a.0, a.1, b.0, b.1).min(dist_seg(px, py, b.0, b.1, c.0, c.1)).min(dist_seg(px, py, c.0, c.1, a.0, a.1));
    let cross = |p1: (f32, f32), p2: (f32, f32)| (px - p2.0) * (p1.1 - p2.1) - (p1.0 - p2.0) * (py - p2.1);
    let d1 = cross(a, b);
    let d2 = cross(b, c);
    let d3 = cross(c, a);
    let inside = (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0) || (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0);
    if inside {
        -d
    } else {
        d
    }
}

fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn blend(dst: &mut [u8; 4], src: [u8; 4]) {
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        return;
    }
    for i in 0..3 {
        let c = (src[i] as f32 * sa + dst[i] as f32 * da * (1.0 - sa)) / out_a;
        dst[i] = c.round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// Encode a 32-bit RGBA buffer (`size`×`size`, top-down `[R, G, B, A]`) as a Windows `.cur` or `.ico` file.
fn encode_icon_or_cursor(rgba: &[u8], size: u32, is_cursor: bool, hot_x: u16, hot_y: u16) -> Vec<u8> {
    let dib_header = 40u32;
    let xor_bytes = size * size * 4;
    let and_stride = size.div_ceil(32) * 4;
    let and_bytes = and_stride * size;
    let img_size = dib_header + xor_bytes + and_bytes;
    let offset: u32 = 6 + 16;

    let mut out = Vec::with_capacity(offset as usize + img_size as usize);
    // ICONDIR
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(if is_cursor { 2u16 } else { 1u16 }).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    // ICONDIRENTRY
    out.push(if size >= 256 { 0 } else { size as u8 });
    out.push(if size >= 256 { 0 } else { size as u8 });
    out.push(0);
    out.push(0);
    out.extend_from_slice(&(if is_cursor { hot_x } else { 1 }).to_le_bytes());
    out.extend_from_slice(&(if is_cursor { hot_y } else { 32 }).to_le_bytes());
    out.extend_from_slice(&img_size.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    // BITMAPINFOHEADER (bottom-up, height = 2 * size for XOR + AND)
    out.extend_from_slice(&dib_header.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(xor_bytes + and_bytes).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    // XOR bitmap: bottom-up BGRA
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.push(rgba[i + 2]);
            out.push(rgba[i + 1]);
            out.push(rgba[i]);
            out.push(rgba[i + 3]);
        }
    }
    // AND mask: bottom-up 1bpp (1 = transparent when alpha == 0)
    for y in (0..size).rev() {
        let mut row = vec![0u8; and_stride as usize];
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            if rgba[i + 3] < 16 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

fn render_cursor_rgba(role: CursorRole, accent_rgb: u32, dark: bool, frame: usize, total_frames: usize) -> (Vec<u8>, u16, u16) {
    let size = 32u32;
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let (ar, ag, ab) = unpack_rgb(readable_accent(accent_rgb));
    let fill = [ar, ag, ab, 255];
    let edge = if dark { [248, 248, 252, 245] } else { [20, 22, 30, 245] };
    let shadow = [0, 0, 0, 75];

    let mut paint_sd = |sd_fn: &dyn Fn(f32, f32) -> f32| {
        for y in 0..size {
            for x in 0..size {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let idx = ((y * size + x) * 4) as usize;
                let mut pix = [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]];
                let d_sh = sd_fn(px - 1.0, py - 1.4);
                let sh_a = (1.6 - d_sh).clamp(0.0, 1.0) * (shadow[3] as f32 / 255.0);
                if sh_a > 0.0 {
                    blend(&mut pix, [0, 0, 0, (sh_a * 255.0) as u8]);
                }
                let d = sd_fn(px, py);
                let out_a = (1.6 - d).clamp(0.0, 1.0);
                if out_a > 0.0 {
                    blend(&mut pix, [edge[0], edge[1], edge[2], (out_a * edge[3] as f32) as u8]);
                }
                let in_a = (0.3 - d).clamp(0.0, 1.0);
                if in_a > 0.0 {
                    blend(&mut pix, [fill[0], fill[1], fill[2], (in_a * 255.0) as u8]);
                }
                buf[idx..idx + 4].copy_from_slice(&pix);
            }
        }
    };

    let arrow_sd = |px: f32, py: f32| {
        let head = sd_triangle(px, py, (4.0, 3.0), (4.0, 23.0), (19.0, 17.5));
        let stem = dist_seg(px, py, 10.5, 16.5, 14.5, 25.5) - 1.8;
        head.min(stem)
    };

    let (hx, hy) = match role {
        CursorRole::Arrow => {
            paint_sd(&arrow_sd);
            (4, 3)
        }
        CursorRole::Hand => {
            paint_sd(&|px, py| {
                let finger = dist_seg(px, py, 12.0, 4.0, 12.0, 16.0) - 2.2;
                let palm = sd_round_box(px, py, 15.5, 19.5, 6.2, 6.2, 4.0);
                let thumb = dist_seg(px, py, 9.0, 18.0, 12.0, 21.0) - 2.0;
                finger.min(palm).min(thumb)
            });
            (12, 4)
        }
        CursorRole::IBeam => {
            paint_sd(&|px, py| {
                let bar = dist_seg(px, py, 16.0, 5.0, 16.0, 27.0) - 1.2;
                let top = dist_seg(px, py, 12.0, 5.0, 20.0, 5.0) - 1.1;
                let bot = dist_seg(px, py, 12.0, 27.0, 20.0, 27.0) - 1.1;
                bar.min(top).min(bot)
            });
            (16, 16)
        }
        CursorRole::Wait => {
            let phase = (frame as f32 / total_frames.max(1) as f32) * std::f32::consts::TAU;
            paint_sd(&|px, py| {
                let (dx, dy) = (px - 16.0, py - 16.0);
                let r = dx.hypot(dy);
                let ang = dy.atan2(dx);
                let diff = (ang - phase).rem_euclid(std::f32::consts::TAU);
                let arc = (r - 9.0).abs() - 2.1;
                if diff < std::f32::consts::TAU * 0.72 {
                    arc
                } else {
                    arc.max(4.0)
                }
            });
            (16, 16)
        }
        CursorRole::AppStarting => {
            paint_sd(&arrow_sd);
            let phase = (frame as f32 / total_frames.max(1) as f32) * std::f32::consts::TAU;
            paint_sd(&|px, py| {
                let (dx, dy) = (px - 23.0, py - 23.0);
                let r = dx.hypot(dy);
                let ang = dy.atan2(dx);
                let diff = (ang - phase).rem_euclid(std::f32::consts::TAU);
                let arc = (r - 5.2).abs() - 1.4;
                if diff < std::f32::consts::TAU * 0.72 {
                    arc
                } else {
                    arc.max(4.0)
                }
            });
            (4, 3)
        }
        CursorRole::SizeNS => {
            paint_sd(&|px, py| {
                let shaft = dist_seg(px, py, 16.0, 6.0, 16.0, 26.0) - 1.3;
                let t1 = sd_triangle(px, py, (16.0, 3.0), (11.5, 9.0), (20.5, 9.0));
                let t2 = sd_triangle(px, py, (16.0, 29.0), (11.5, 23.0), (20.5, 23.0));
                shaft.min(t1).min(t2)
            });
            (16, 16)
        }
        CursorRole::SizeWE => {
            paint_sd(&|px, py| {
                let shaft = dist_seg(px, py, 6.0, 16.0, 26.0, 16.0) - 1.3;
                let t1 = sd_triangle(px, py, (3.0, 16.0), (9.0, 11.5), (9.0, 20.5));
                let t2 = sd_triangle(px, py, (29.0, 16.0), (23.0, 11.5), (23.0, 20.5));
                shaft.min(t1).min(t2)
            });
            (16, 16)
        }
        CursorRole::SizeNWSE => {
            paint_sd(&|px, py| {
                let shaft = dist_seg(px, py, 7.0, 7.0, 25.0, 25.0) - 1.3;
                let t1 = sd_triangle(px, py, (5.0, 5.0), (13.0, 5.5), (5.5, 13.0));
                let t2 = sd_triangle(px, py, (27.0, 27.0), (19.0, 26.5), (26.5, 19.0));
                shaft.min(t1).min(t2)
            });
            (16, 16)
        }
        CursorRole::SizeNESW => {
            paint_sd(&|px, py| {
                let shaft = dist_seg(px, py, 25.0, 7.0, 7.0, 25.0) - 1.3;
                let t1 = sd_triangle(px, py, (27.0, 5.0), (19.0, 5.5), (26.5, 13.0));
                let t2 = sd_triangle(px, py, (5.0, 27.0), (13.0, 26.5), (5.5, 19.0));
                shaft.min(t1).min(t2)
            });
            (16, 16)
        }
        CursorRole::SizeAll => {
            paint_sd(&|px, py| {
                let v = dist_seg(px, py, 16.0, 7.0, 16.0, 25.0) - 1.2;
                let h = dist_seg(px, py, 7.0, 16.0, 25.0, 16.0) - 1.2;
                let c = (px - 16.0).hypot(py - 16.0) - 3.0;
                v.min(h).min(c)
            });
            (16, 16)
        }
        CursorRole::No => {
            paint_sd(&|px, py| {
                let ring = ((px - 16.0).hypot(py - 16.0) - 9.0).abs() - 1.8;
                let slash = dist_seg(px, py, 9.5, 9.5, 22.5, 22.5) - 1.6;
                ring.min(slash)
            });
            (16, 16)
        }
        CursorRole::Help => {
            paint_sd(&arrow_sd);
            paint_sd(&|px, py| (px - 22.5).hypot(py - 22.5) - 4.8);
            (4, 3)
        }
        CursorRole::Crosshair => {
            paint_sd(&|px, py| {
                let v = dist_seg(px, py, 16.0, 5.0, 16.0, 27.0) - 1.0;
                let h = dist_seg(px, py, 5.0, 16.0, 27.0, 16.0) - 1.0;
                v.min(h)
            });
            (16, 16)
        }
        CursorRole::UpArrow => {
            paint_sd(&|px, py| {
                let shaft = dist_seg(px, py, 16.0, 10.0, 16.0, 28.0) - 1.6;
                let head = sd_triangle(px, py, (16.0, 4.0), (10.0, 13.0), (22.0, 13.0));
                shaft.min(head)
            });
            (16, 4)
        }
    };
    (buf, hx, hy)
}

/// Generate a complete `.cur` (or animated `.ani`) cursor binary for `role` in `accent_rgb`.
pub fn cursor_bytes(role: CursorRole, accent_rgb: u32, dark: bool) -> Vec<u8> {
    if !role.animated() {
        let (rgba, hx, hy) = render_cursor_rgba(role, accent_rgb, dark, 0, 1);
        return encode_icon_or_cursor(&rgba, 32, true, hx, hy);
    }
    let frames = 12usize;
    let curs: Vec<Vec<u8>> = (0..frames)
        .map(|f| {
            let (rgba, hx, hy) = render_cursor_rgba(role, accent_rgb, dark, f, frames);
            encode_icon_or_cursor(&rgba, 32, true, hx, hy)
        })
        .collect();
    encode_ani(&curs, 4)
}

/// Pack multiple `.cur` frames into a standard Windows `RIFF ACON` `.ani` file (`jif_rate` in 1/60 s).
fn encode_ani(frames: &[Vec<u8>], jif_rate: u32) -> Vec<u8> {
    let mut fram_body = Vec::new();
    fram_body.extend_from_slice(b"fram");
    for f in frames {
        fram_body.extend_from_slice(b"icon");
        fram_body.extend_from_slice(&(f.len() as u32).to_le_bytes());
        fram_body.extend_from_slice(f);
        if f.len() % 2 == 1 {
            fram_body.push(0);
        }
    }
    let mut anih = Vec::with_capacity(36);
    anih.extend_from_slice(&36u32.to_le_bytes()); // cbSize
    anih.extend_from_slice(&(frames.len() as u32).to_le_bytes()); // nFrames
    anih.extend_from_slice(&(frames.len() as u32).to_le_bytes()); // nSteps
    anih.extend_from_slice(&0u32.to_le_bytes()); // cx
    anih.extend_from_slice(&0u32.to_le_bytes()); // cy
    anih.extend_from_slice(&0u32.to_le_bytes()); // cBitCount
    anih.extend_from_slice(&1u32.to_le_bytes()); // cPlanes
    anih.extend_from_slice(&jif_rate.to_le_bytes()); // iDispRate
    anih.extend_from_slice(&1u32.to_le_bytes()); // bfAttributes (AF_ICON = 1)

    let riff_payload = 4 + (8 + anih.len()) + (8 + fram_body.len());
    let mut out = Vec::with_capacity(8 + riff_payload);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(riff_payload as u32).to_le_bytes());
    out.extend_from_slice(b"ACON");
    out.extend_from_slice(b"anih");
    out.extend_from_slice(&(anih.len() as u32).to_le_bytes());
    out.extend_from_slice(&anih);
    out.extend_from_slice(b"LIST");
    out.extend_from_slice(&(fram_body.len() as u32).to_le_bytes());
    out.extend_from_slice(&fram_body);
    out
}

// ---------------------------------------------------------------------------
// A6: Original Smoove system sounds (pure 44.1 kHz 16-bit mono PCM WAV)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundEvent {
    Notification,
    Asterisk,
    Exclamation,
    Hand,
    Question,
    DeviceConnect,
    DeviceDisconnect,
}

impl SoundEvent {
    pub const ALL: [SoundEvent; 7] = [Self::Notification, Self::Asterisk, Self::Exclamation, Self::Hand, Self::Question, Self::DeviceConnect, Self::DeviceDisconnect];

    pub const fn reg_subkey(self) -> &'static str {
        match self {
            Self::Notification => r"AppEvents\Schemes\Apps\.Default\Notification.Default\.Current",
            Self::Asterisk => r"AppEvents\Schemes\Apps\.Default\SystemAsterisk\.Current",
            Self::Exclamation => r"AppEvents\Schemes\Apps\.Default\SystemExclamation\.Current",
            Self::Hand => r"AppEvents\Schemes\Apps\.Default\SystemHand\.Current",
            Self::Question => r"AppEvents\Schemes\Apps\.Default\SystemQuestion\.Current",
            Self::DeviceConnect => r"AppEvents\Schemes\Apps\.Default\DeviceConnect\.Current",
            Self::DeviceDisconnect => r"AppEvents\Schemes\Apps\.Default\DeviceDisconnect\.Current",
        }
    }

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Notification => "notification.wav",
            Self::Asterisk => "asterisk.wav",
            Self::Exclamation => "exclamation.wav",
            Self::Hand => "hand.wav",
            Self::Question => "question.wav",
            Self::DeviceConnect => "connect.wav",
            Self::DeviceDisconnect => "disconnect.wav",
        }
    }
}

/// Synthesize a gentle, modern glass chime WAV for `event`.
pub fn sound_wav(event: SoundEvent) -> Vec<u8> {
    let notes: &[(f32, f32, f32)] = match event {
        // (start_sec, freq_hz, dur_sec)
        SoundEvent::Notification => &[(0.0, 587.33, 0.14), (0.09, 880.0, 0.24)],
        SoundEvent::Asterisk => &[(0.0, 659.25, 0.18)],
        SoundEvent::Exclamation => &[(0.0, 523.25, 0.12), (0.11, 523.25, 0.18)],
        SoundEvent::Hand => &[(0.0, 220.0, 0.18), (0.04, 196.0, 0.20)],
        SoundEvent::Question => &[(0.0, 440.0, 0.12), (0.09, 659.25, 0.18)],
        SoundEvent::DeviceConnect => &[(0.0, 523.25, 0.10), (0.08, 783.99, 0.16)],
        SoundEvent::DeviceDisconnect => &[(0.0, 659.25, 0.10), (0.08, 392.0, 0.18)],
    };
    let sr = 44_100u32;
    let total_sec = notes.iter().map(|(s, _, d)| s + d).fold(0.25f32, f32::max);
    let len = (total_sec * sr as f32) as usize;
    let mut pcm = vec![0i16; len];
    for (i, sample) in pcm.iter_mut().enumerate() {
        let t = i as f32 / sr as f32;
        let mut acc = 0.0f32;
        for &(start, freq, dur) in notes {
            if t >= start && t < start + dur {
                let lt = t - start;
                let env = (lt / 0.012).min(1.0) * (-lt * 6.0 / dur).exp();
                let w = std::f32::consts::TAU * freq * lt;
                acc += env * (w.sin() * 0.72 + (w * 2.0).sin() * 0.18 + (w * 3.0).sin() * 0.06);
            }
        }
        *sample = (acc.clamp(-1.0, 1.0) * 14_000.0) as i16;
    }
    encode_wav_pcm16(&pcm, sr)
}

fn encode_wav_pcm16(samples: &[i16], sr: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// A7: Lock screen gradient BMP (1920x1080 24-bit BMP, fast & dependency-free)
// ---------------------------------------------------------------------------

/// Render a smooth 24-bit BMP lock screen wallpaper in Smoove's theme & accent colours.
pub fn lock_screen_bmp(accent_rgb: u32, dark: bool, width: u32, height: u32) -> Vec<u8> {
    let (ar, ag, ab) = unpack_rgb(readable_accent(accent_rgb));
    let (br, bg, bb) = if dark { (14.0f32, 16.0f32, 22.0f32) } else { (236.0f32, 240.0f32, 248.0f32) };
    let row_bytes = (width * 3).div_ceil(4) * 4;
    let img_bytes = row_bytes * height;
    let file_size = 54 + img_bytes;

    let mut out = Vec::with_capacity(file_size as usize);
    // BITMAPFILEHEADER
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    // BITMAPINFOHEADER
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&img_bytes.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    let mut row = vec![0u8; row_bytes as usize];
    for y in (0..height).rev() {
        let ny = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let nx = x as f32 / width.max(1) as f32;
            // Soft dual radial glow in Smoove's accent colour.
            let g1 = (1.0 - ((nx - 0.25) * 1.3).hypot((ny - 0.30) * 1.5)).clamp(0.0, 1.0).powi(2);
            let g2 = (1.0 - ((nx - 0.78) * 1.4).hypot((ny - 0.72) * 1.4)).clamp(0.0, 1.0).powi(2);
            let mix = (g1 * 0.42 + g2 * 0.26).clamp(0.0, 0.65);
            let r = (br * (1.0 - mix) + ar as f32 * mix).round().clamp(0.0, 255.0) as u8;
            let g = (bg * (1.0 - mix) + ag as f32 * mix).round().clamp(0.0, 255.0) as u8;
            let b = (bb * (1.0 - mix) + ab as f32 * mix).round().clamp(0.0, 255.0) as u8;
            let i = (x * 3) as usize;
            row[i] = b;
            row[i + 1] = g;
            row[i + 2] = r;
        }
        out.extend_from_slice(&row);
    }
    out
}

// ---------------------------------------------------------------------------
// A8: Folder icons (`.ico` + `desktop.ini` + sensitive-folder check)
// ---------------------------------------------------------------------------

/// Generate a crisp 64×64 rounded folder `.ico` tinted in Smoove's accent colour.
pub fn folder_ico(accent_rgb: u32, dark: bool) -> Vec<u8> {
    let size = 64u32;
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let (ar, ag, ab) = unpack_rgb(readable_accent(accent_rgb));
    let back = [(ar as f32 * 0.78) as u8, (ag as f32 * 0.78) as u8, (ab as f32 * 0.78) as u8];
    let front = [ar, ag, ab];
    let hi = if dark {
        [((ar as u16 + 40).min(255)) as u8, ((ag as u16 + 40).min(255)) as u8, ((ab as u16 + 40).min(255)) as u8]
    } else {
        [((ar as u16 + 24).min(255)) as u8, ((ag as u16 + 24).min(255)) as u8, ((ab as u16 + 24).min(255)) as u8]
    };
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let idx = ((y * size + x) * 4) as usize;
            let mut pix = [0u8; 4];
            let tab = sd_round_box(px, py, 19.0, 16.0, 13.0, 6.0, 4.0);
            let body_back = sd_round_box(px, py, 32.0, 35.0, 26.0, 20.0, 6.0);
            let d_back = tab.min(body_back);
            let ba = (0.7 - d_back).clamp(0.0, 1.0);
            if ba > 0.0 {
                blend(&mut pix, [back[0], back[1], back[2], (ba * 255.0) as u8]);
            }
            let d_front = sd_round_box(px, py, 32.0, 38.0, 26.0, 17.5, 6.0);
            let fa = (0.7 - d_front).clamp(0.0, 1.0);
            if fa > 0.0 {
                let t = ((py - 20.0) / 36.0).clamp(0.0, 1.0);
                let r = (hi[0] as f32 * (1.0 - t) + front[0] as f32 * t) as u8;
                let g = (hi[1] as f32 * (1.0 - t) + front[1] as f32 * t) as u8;
                let b = (hi[2] as f32 * (1.0 - t) + front[2] as f32 * t) as u8;
                blend(&mut pix, [r, g, b, (fa * 255.0) as u8]);
            }
            buf[idx..idx + 4].copy_from_slice(&pix);
        }
    }
    encode_icon_or_cursor(&buf, size, false, 0, 0)
}

/// Generate a crisp 64×64 smartphone + wireless remote cast `.ico` for Smoove's Phone Mirroring shortcut.
pub fn phone_mirror_ico() -> Vec<u8> {
    let size = 64u32;
    let mut buf = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let idx = ((y * size + x) * 4) as usize;
            let mut pix = [0u8; 4];
            // Rounded app tile backdrop (deep slate-blue gradient)
            let d_bg = sd_round_box(px, py, 32.0, 32.0, 28.0, 28.0, 12.0);
            let bga = (0.7 - d_bg).clamp(0.0, 1.0);
            if bga > 0.0 {
                let t = (py / 64.0).clamp(0.0, 1.0);
                let r = (24.0 * (1.0 - t) + 18.0 * t) as u8;
                let g = (38.0 * (1.0 - t) + 26.0 * t) as u8;
                let b = (66.0 * (1.0 - t) + 48.0 * t) as u8;
                blend(&mut pix, [r, g, b, (bga * 255.0) as u8]);
            }
            // Phone bezel (left-center)
            let d_phone = sd_round_box(px, py, 24.5, 34.0, 12.5, 20.5, 4.5);
            let pa = (0.7 - d_phone).clamp(0.0, 1.0);
            if pa > 0.0 {
                blend(&mut pix, [235, 242, 255, (pa * 255.0) as u8]);
            }
            // Glowing screen inside phone
            let d_scr = sd_round_box(px, py, 24.5, 34.0, 9.8, 16.2, 2.6);
            let sa = (0.7 - d_scr).clamp(0.0, 1.0);
            if sa > 0.0 {
                let t = ((py - 18.0) / 32.0).clamp(0.0, 1.0);
                let r = (88.0 * (1.0 - t) + 56.0 * t) as u8;
                let g = (196.0 * (1.0 - t) + 124.0 * t) as u8;
                let b = (255.0 * (1.0 - t) + 246.0 * t) as u8;
                blend(&mut pix, [r, g, b, (sa * 255.0) as u8]);
            }
            // Wireless remote waves radiating to the right of the phone
            let (ox, oy) = (37.5f32, 29.0f32);
            let dx = px - ox;
            let dy = py - oy;
            if dx > 0.0 && dy.abs() <= dx * 1.15 {
                let dist = (dx * dx + dy * dy).sqrt();
                for radius in [6.5f32, 12.0, 17.5] {
                    let ring = (dist - radius).abs() - 1.35;
                    let wa = (0.7 - ring).clamp(0.0, 1.0);
                    if wa > 0.0 {
                        blend(&mut pix, [110, 231, 183, (wa * 255.0) as u8]);
                    }
                }
            }
            buf[idx..idx + 4].copy_from_slice(&pix);
        }
    }
    encode_icon_or_cursor(&buf, size, false, 0, 0)
}

/// Whether `folder_path` looks like a Git repo or cloud-synced folder (never write `desktop.ini` there automatically).
pub fn is_sensitive_folder(folder_path: &str, has_git_dir: bool) -> bool {
    if has_git_dir {
        return true;
    }
    let low = folder_path.replace('/', "\\").to_ascii_lowercase();
    ["\\onedrive", "\\dropbox", "\\google drive", "\\iclouddrive", "\\.git"].iter().any(|k| low.contains(k))
}

/// Windows `desktop.ini` payload pointing Explorer to `icon_path`.
pub fn desktop_ini_bytes(icon_path: &str) -> Vec<u8> {
    format!("[.ShellClassInfo]\r\nIconResource={icon_path},0\r\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_cursors_and_animated_ani() {
        for role in CursorRole::ALL {
            let b = cursor_bytes(role, 0x7AA2F7, true);
            assert!(b.len() > 200, "{role:?} too small");
            if role.animated() {
                assert_eq!(&b[0..4], b"RIFF");
                assert_eq!(&b[8..12], b"ACON");
            } else {
                assert_eq!(&b[0..4], &[0, 0, 2, 0]);
            }
        }
    }

    #[test]
    fn generates_valid_wav_sounds_and_bmp_and_folder_ico() {
        for ev in SoundEvent::ALL {
            let wav = sound_wav(ev);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert!(wav.len() > 10_000);
        }
        let bmp = lock_screen_bmp(0x7AA2F7, true, 64, 36);
        assert_eq!(&bmp[0..2], b"BM");
        let ico = folder_ico(0x7AA2F7, true);
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        let pm_ico = phone_mirror_ico();
        assert_eq!(&pm_ico[0..4], &[0, 0, 1, 0]);
        assert!(is_sensitive_folder(r"C:\Users\Me\OneDrive\Docs", false));
        assert!(is_sensitive_folder(r"C:\Code\Repo", true));
        assert!(!is_sensitive_folder(r"C:\Users\Me\Downloads", false));
    }
}
