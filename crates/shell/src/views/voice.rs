//! Standalone floating voice pill and shared hardware-accelerated accent border glow.
use crate::state::*;
use crate::ui::*;
use smooth_compose::Painter;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub const SIZE: (f32, f32) = (440.0, 118.0);

/// Compute a vibrant, theme-aware glow accent (auto-boosts near-white accents on Light theme).
pub fn glow_accent(accent: Color, dark: bool) -> Color {
    let luma = 0.2126 * accent.r + 0.7152 * accent.g + 0.0722 * accent.b;
    if !dark && luma > 0.78 {
        // Near-white `#f0f0f0` on Light theme -> cool luminous slate-indigo so the border stays crisp.
        rgb(0x4f6bed)
    } else if dark && luma < 0.18 {
        rgb(0x7aa2f7)
    } else {
        accent
    }
}

/// Draw the fluid wall-clock rotating border glow + bottom radiance around `box_rect`.
/// Uses only Direct2D linear gradient strokes & fills (zero CPU blur, 60–360 Hz smooth).
pub fn draw_accent_glow(p: &Painter, box_rect: Rect, radius: f32, accent: Color, dark: bool, phase: f32, energy: f32) {
    let base = glow_accent(accent, dark);
    let e = energy.clamp(0.0, 1.0);
    let bright = Color { r: (base.r + 0.25).min(1.0), g: (base.g + 0.25).min(1.0), b: (base.b + 0.25).min(1.0), a: 1.0 };
    let soft = base.alpha(0.18 + e * 0.14);
    let mid = base.alpha(0.42 + e * 0.26);
    let peak = bright.alpha(0.88 + e * 0.12);

    // 1. Soft bottom radiance inside the lower edge of the pill/panel.
    let rad_h = (box_rect.h * 0.42).clamp(16.0, 44.0);
    let bottom_band = rect(box_rect.x + 2.0, box_rect.bottom() - rad_h, (box_rect.w - 4.0).max(0.0), rad_h);
    p.fill_gradient(bottom_band, radius.min(rad_h * 0.5), &[(0.0, base.alpha(0.0)), (0.55, base.alpha(0.07 + e * 0.08)), (1.0, base.alpha(0.22 + e * 0.18))], false);

    // 2. Layered outer soft bloom strokes (expanding slightly inward/outward).
    let outer_stops = [(0.0, soft), (0.35, mid), (0.55, base.alpha(0.52 + e * 0.22)), (0.8, soft), (1.0, base.alpha(0.08))];
    p.stroke_gradient_angle(box_rect, radius, 5.0 + e * 2.5, &outer_stops, phase);

    // 3. Crisp rotating primary border rim.
    let rim_stops = [(0.0, base.alpha(0.28)), (0.30, peak), (0.50, base.alpha(0.85)), (0.75, base.alpha(0.25)), (1.0, peak)];
    p.stroke_gradient_angle(box_rect, radius, 2.0, &rim_stops, phase + 0.6);
}

pub fn size(_st: &State, ctx: Ctx) -> (f32, f32) {
    (SIZE.0.min(ctx.w - 24.0), SIZE.1)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let phase = st.voice_glow;
    let energy = match st.voice_phase {
        VoicePhase::Listening { .. } => (0.25 + st.voice_level * 0.75).clamp(0.0, 1.0),
        VoicePhase::Thinking => 0.55 + 0.25 * (phase * 2.0).sin().abs(),
        VoicePhase::Done(_) => 0.4,
        VoicePhase::Error(_) => 0.2,
        VoicePhase::Idle => 0.0,
    };

    // Hovering live text caption above the pill.
    let caption = if !st.voice_text.trim().is_empty() {
        st.voice_text.as_str()
    } else {
        match &st.voice_phase {
            VoicePhase::Listening { latched: true } => tr("Speak freely — stops automatically"),
            VoicePhase::Listening { latched: false } => tr("Listening… release to send"),
            VoicePhase::Thinking => tr("Understanding…"),
            VoicePhase::Done(msg) => msg.as_str(),
            VoicePhase::Error(err) => err.as_str(),
            VoicePhase::Idle => "",
        }
    };
    let top = rect(a.x + 12.0, a.y + 4.0, (a.w - 24.0).max(0.0), 34.0);
    if !caption.is_empty() {
        let cap_col = match st.voice_phase {
            VoicePhase::Error(_) => c.bad,
            _ => c.text,
        };
        ui.center(caption, top, 14.0, 600, cap_col);
    }

    // Floating pill body at the bottom of the surface.
    let pill_w = (a.w - 24.0).clamp(240.0, 380.0);
    let pill_h = 54.0;
    let pill = rect(a.x + (a.w - pill_w) * 0.5, a.bottom() - pill_h - 10.0, pill_w, pill_h);
    let r = pill_h * 0.5;
    ui.p.fill(pill, r, c.card.alpha(0.92));

    let glow_col = match st.voice_phase {
        VoicePhase::Error(_) => c.bad,
        VoicePhase::Done(_) => c.good,
        _ => c.accent,
    };
    draw_accent_glow(ui.p, pill, r, glow_col, st.pal.dark, phase, energy);

    let mut inner = pill.inset(16.0, 0.0);
    // Animated 5-bar live voice waveform on the left.
    let wave_box = inner.cut_left(34.0);
    let bar_col = glow_accent(glow_col, st.pal.dark);
    for i in 0..5 {
        let f = i as f32;
        let wave = match st.voice_phase {
            VoicePhase::Listening { .. } => {
                let s = (phase * 4.2 + f * 1.15).sin().abs();
                let amp = (0.22 + st.voice_level * 0.78).clamp(0.22, 1.0);
                (6.0 + 18.0 * amp * (0.4 + 0.6 * s)).clamp(5.0, 24.0)
            }
            VoicePhase::Thinking => 6.0 + 12.0 * (phase * 3.0 + f * 0.8).sin().abs(),
            _ => 6.0,
        };
        let bx = wave_box.x + f * 6.5;
        let by = wave_box.y + (wave_box.h - wave) * 0.5;
        ui.p.fill(rect(bx, by, 3.5, wave), 2.0, bar_col);
    }

    inner.cut_left(10.0);

    // Cancel / Stop button on the right.
    let btn = inner.cut_right(32.0).center(30.0, 30.0);
    let act = if st.voice_phase.listening() { Act::VoiceStop } else { Act::VoiceCancel };
    let tip = if st.voice_phase.listening() { tr("Send now") } else { tr("Cancel") };
    let glyph = if st.voice_phase.listening() { g::SEND } else { g::CLOSE };
    ui.spot(btn, tip, 15.0, act);
    ui.p.icon(glyph, btn, 13.0, c.text);

    // Status text inside the pill.
    let status = match &st.voice_phase {
        VoicePhase::Listening { latched: true } => tr("Listening · Hands-free"),
        VoicePhase::Listening { latched: false } => tr("Listening · Hold Win"),
        VoicePhase::Thinking => tr("Thinking…"),
        VoicePhase::Done(_) => tr("Done"),
        VoicePhase::Error(_) => tr("Voice"),
        VoicePhase::Idle => tr("Voice"),
    };
    ui.text(status, inner, 13.5, 500, c.dim);
}
