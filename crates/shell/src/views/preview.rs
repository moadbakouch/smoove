//! C4: *Smoove Preview* — glass QuickLook-style file viewer (images with zoom, text/code with
//! accent highlighting & line numbers, Markdown, archives/folders, fonts, audio/video, cloud-only guard).
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::i18n::{plural, tr};
use smooth_core::preview::{self, LineStyle, PreviewContent, PreviewPayload};
use smooth_core::{rect, Rect};

const PAD: f32 = 16.0;
const HEAD_H: f32 = 42.0;
const FOOT_H: f32 = 24.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let max_w = (ctx.w * 0.80).clamp(480.0, 960.0);
    let max_h = (ctx.h * 0.80).clamp(360.0, 740.0);
    if let Some(pv) = &st.preview {
        match &pv.content {
            PreviewContent::Image { w, h, .. } | PreviewContent::Pdf { w, h, .. } if *w > 0 && *h > 0 => {
                let aspect = *w as f32 / (*h as f32).max(1.0);
                let body_h = (max_h - PAD * 2.0 - HEAD_H - FOOT_H - 18.0).min((*h as f32).max(240.0));
                let body_w = (body_h * aspect).clamp(420.0, max_w - PAD * 2.0);
                return ((body_w + PAD * 2.0).min(max_w), (body_h + PAD * 2.0 + HEAD_H + FOOT_H + 18.0).min(max_h));
            }
            PreviewContent::Media { is_video: true, .. } => {
                let (vw, vh) = st.preview_image.as_ref().filter(|b| b.w > 0 && b.h > 0).map_or((16.0, 9.0), |b| (b.w as f32, b.h as f32));
                let aspect = vw / vh.max(1.0);
                let avail_w = max_w - PAD * 2.0 - 24.0;
                let avail_h = max_h - PAD * 2.0 - HEAD_H - FOOT_H - 76.0;
                let (body_w, body_h) = if avail_w / aspect <= avail_h { (avail_w, avail_w / aspect) } else { (avail_h * aspect, avail_h) };
                return ((body_w + PAD * 2.0 + 24.0).clamp(480.0, max_w), (body_h + PAD * 2.0 + HEAD_H + FOOT_H + 76.0).clamp(360.0, max_h));
            }
            PreviewContent::CloudOnly => return (480.0f32.min(max_w), 260.0),
            PreviewContent::Font { .. } => return (600.0f32.min(max_w), 360.0),
            _ => {}
        }
    }
    (720.0f32.min(max_w), 540.0f32.min(max_h))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    let Some(pv) = &st.preview else {
        ui.empty(a, g::FILE, tr("Loading preview…"), "");
        return;
    };

    // Header: file name, kind, size, and action buttons (Open, Open with, Share, Pin, Close).
    let mut head = a.cut_top(HEAD_H);
    ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::CLOSE, tr("Close"), Act::PreviewClose);
    let pin_gl = if st.preview_pinned { g::UNPIN } else { g::PIN };
    let pin_lbl = if st.preview_pinned { tr("Unpin") } else { tr("Pin") };
    let pb = ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), pin_gl, pin_lbl, Act::PreviewPin);
    pb.tip = Some(pin_lbl.into());
    let sb = ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::SEND, tr("Share into an app on the bar"), Act::PreviewShare);
    sb.tip = Some(tr("Share into an app on the bar").into());
    let ow = ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::APPS, tr("Open with…"), Act::PreviewOpenWith);
    ow.tip = Some(tr("Open with…").into());
    head.cut_right(6.0);
    ui.button(head.cut_right(72.0).center(72.0, 30.0), None, tr("Open"), Kind::Primary, Act::PreviewOpen);
    head.cut_right(10.0);

    ui.text(&pv.name, rect(head.x, head.y, head.w, 22.0), 14.5, 600, c.text);
    let meta = format!("{} · {}", pv.kind_label, bytes(pv.size));
    ui.text(&meta, rect(head.x, head.y + 21.0, head.w, 17.0), 11.5, 400, c.dim);

    a.cut_top(10.0);
    let mut foot = a.cut_bottom(FOOT_H);
    a.cut_bottom(8.0);

    // Footer: file counter / nav arrows + keyboard hints.
    if st.preview_list.len() > 1 {
        let idx = st.preview_idx + 1;
        let total = st.preview_list.len();
        ui.icon_button(foot.cut_right(26.0).center(24.0, 24.0), g::RIGHT, tr("Next"), Act::PreviewStep(1));
        ui.icon_button(foot.cut_right(26.0).center(24.0, 24.0), g::LEFT, tr("Previous"), Act::PreviewStep(-1));
        let counter = format!("{idx} / {total}");
        let cw = ui.p.measure(&counter, 11.5, 600) + 12.0;
        ui.right(&counter, foot.cut_right(cw), 11.5, 600, c.dim);
    }
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + C", tr("Copy")), ("Esc", tr("Close"))] {
        let k = foot.cut_left(ui.p.measure(tr(key), 11.0, 600) + 12.0);
        ui.p.fill(k, 6.0, c.track);
        ui.center(tr(key), k, 11.0, 600, c.dim);
        foot.cut_left(6.0);
        let w = ui.p.measure(what, 11.5, 400) + 14.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }

    // Content surface.
    ui.p.fill(a, 14.0, c.well);
    let inner = a.inset(12.0, 12.0);
    match &pv.content {
        PreviewContent::CloudOnly => {
            ui.empty(inner, g::DOWNLOAD, tr("This file is only in the cloud"), tr("Open it to download from your cloud drive"));
        }
        PreviewContent::Image { .. } => {
            if let Some(bmp) = &st.preview_image {
                draw_zoomed_image(ui, bmp, inner, st.preview_zoom);
                draw_zoom_pill(ui, inner, st.preview_zoom);
            } else {
                ui.p.icon(g::PICTURE, inner, 36.0, c.faint);
            }
        }
        PreviewContent::Pdf { page, total_pages, .. } => {
            if let Some(bmp) = &st.preview_image {
                draw_zoomed_image(ui, bmp, inner, st.preview_zoom);
                if *total_pages > 1 {
                    let lbl = format!("{} / {}", *page + 1, *total_pages);
                    let pill = rect(inner.x + 6.0, inner.bottom() - 30.0, 126.0, 26.0);
                    ui.p.fill(pill, 10.0, c.card);
                    ui.icon_button(rect(pill.x + 2.0, pill.y + 1.0, 24.0, 24.0), g::LEFT, tr("Previous page"), Act::PreviewPdfPage(-1));
                    ui.center(&lbl, rect(pill.x + 26.0, pill.y, 74.0, 26.0), 11.5, 600, c.text);
                    ui.icon_button(rect(pill.right() - 26.0, pill.y + 1.0, 24.0, 24.0), g::RIGHT, tr("Next page"), Act::PreviewPdfPage(1));
                }
                draw_zoom_pill(ui, inner, st.preview_zoom);
            } else {
                ui.p.icon(g::FILE, inner, 36.0, c.faint);
            }
        }
        PreviewContent::Text { text, truncated, .. } => {
            let lines = text.lines().count().clamp(1, 1500);
            let extra = if *truncated { 22.0 } else { 0.0 };
            ui.out.body = Some((inner, lines as f32 * 20.0 + 16.0 + extra));
        }
        PreviewContent::Markdown { text, .. } => {
            let lines = text.lines().count().clamp(1, 1200);
            ui.out.body = Some((inner, lines as f32 * 24.0 + 16.0));
        }
        PreviewContent::Entries { items, total_count, total_bytes } => {
            let mut body_a = inner;
            let summary = format!("{} · {}", plural(*total_count as u64, "item", "items", ["élément", "éléments"]), bytes(*total_bytes));
            ui.text(&summary, body_a.cut_top(24.0), 12.0, 600, c.dim);
            body_a.cut_top(4.0);
            ui.out.body = Some((body_a, items.len().max(1) as f32 * 28.0 + 8.0));
        }
        PreviewContent::Font { sample_name } => {
            let mut r = inner;
            ui.text(sample_name, r.cut_top(26.0), 16.0, 600, c.accent);
            r.cut_top(12.0);
            let pangram = "The quick brown fox jumps over the lazy dog 0123456789";
            for sz in [14.0f32, 19.0, 26.0, 34.0] {
                ui.text(pangram, r.cut_top(sz + 14.0), sz, 400, c.text);
                r.cut_top(6.0);
            }
        }
        PreviewContent::Media { is_video, .. } => {
            let mut r = inner;
            let mut ctrl = r.cut_bottom(46.0);
            r.cut_bottom(8.0);
            if st.preview_media_error.is_some() {
                let note = r.cut_bottom(24.0);
                ui.center(tr("Cannot play this format here. Click Open."), note, 11.5, 500, c.dim);
            }
            if let Some(bmp) = &st.preview_image {
                draw_zoomed_image(ui, bmp, r, 1.0);
            } else {
                ui.p.icon(if *is_video { g::PLAY } else { g::MUSIC }, r, 48.0, c.accent);
            }
            let click = ui.spot(r, if st.preview_playing { tr("Pause") } else { tr("Play") }, 8.0, Act::PreviewMediaToggle);
            click.glow = None;
            // Glass transport bar: Play/Pause, elapsed, seek scrubber, duration, Mute, Volume slider.
            ui.p.fill(ctrl, 12.0, c.card);
            ctrl = ctrl.inset(8.0, 4.0);
            let (gl, lbl) = if st.preview_playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
            ui.icon_button(ctrl.cut_left(34.0).center(32.0, 32.0), gl, lbl, Act::PreviewMediaToggle);
            ctrl.cut_left(6.0);

            // Volume slider + mute button on the right.
            let vol_box = ctrl.cut_right(76.0);
            let vol_bar = rect(vol_box.x, vol_box.cy() - 2.0, vol_box.w, 4.0);
            let vol_v = ui.held(&Slide::PreviewVolume, if st.preview_media_muted { 0.0 } else { st.preview_media_vol });
            ui.track("pv-vol", vol_bar, |v| rect(vol_bar.x, vol_bar.y, 4.0 + (vol_bar.w - 4.0) * v, 4.0), c.accent, Some((5.0, c.accent.mix(c.text, 0.3))), false, &Slide::PreviewVolume, vol_v);
            let vs = ui.spot(vol_box, tr("Volume"), 0.0, Act::Slide(Slide::PreviewVolume));
            vs.role = Role::Slider;
            vs.glow = None;
            vs.value = vol_v;
            ctrl.cut_right(4.0);
            let mgl = if st.preview_media_muted || st.preview_media_vol <= 0.01 { g::MUTE } else { g::VOLUME[2] };
            ui.icon_button(ctrl.cut_right(32.0).center(30.0, 30.0), mgl, tr("Mute"), Act::PreviewMediaMute);
            ctrl.cut_right(8.0);

            // Time labels + interactive seek bar in the middle.
            let pos_str = preview::format_media_time(st.preview_media_pos);
            let dur_str = preview::format_media_time(st.preview_media_dur);
            ui.text(&pos_str, ctrl.cut_left(44.0), 11.5, 600, c.dim);
            ui.right(&dur_str, ctrl.cut_right(44.0), 11.5, 600, c.dim);
            let seek_area = ctrl.inset(6.0, 0.0);
            let frac = if st.preview_media_dur > 0 { (st.preview_media_pos as f32 / st.preview_media_dur as f32).clamp(0.0, 1.0) } else { 0.0 };
            let sv = ui.held(&Slide::PreviewSeek, frac);
            let bar = rect(seek_area.x, seek_area.cy() - 2.0, seek_area.w, 4.0);
            ui.track("pv-seek", bar, |v| rect(bar.x, bar.y, 4.0 + (bar.w - 4.0) * v, 4.0), c.accent, Some((5.5, c.accent.mix(c.text, 0.3))), false, &Slide::PreviewSeek, sv);
            let ss = ui.spot(seek_area, tr("Position"), 0.0, Act::Slide(Slide::PreviewSeek));
            ss.role = Role::Slider;
            ss.glow = None;
            ss.value = sv;
        }
        PreviewContent::Thumb { .. } => {
            if let Some(bmp) = &st.preview_image {
                draw_zoomed_image(ui, bmp, inner, 1.0);
            } else {
                ui.empty(inner, g::FILE, &pv.name, &meta);
            }
        }
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(pv) = &st.preview else { return };
    let mut a = ui.p.area();
    match &pv.content {
        PreviewContent::Text { text, truncated, .. } => {
            for (idx, line) in text.lines().take(1500).enumerate() {
                let mut row = a.cut_top(20.0);
                let num = format!("{:>4}", idx + 1);
                ui.text(&num, row.cut_left(40.0), 12.0, 400, c.faint);
                row.cut_left(8.0);
                let col = match preview::classify_code_line(line) {
                    LineStyle::Comment => c.dim,
                    LineStyle::Keyword => c.accent,
                    _ => c.text,
                };
                let clean = line.replace('\t', "    ");
                ui.p.text(&clean, row, TextStyle { size: 12.5, weight: 400, align: Align::Left, color: col, wrap: false });
            }
            if *truncated {
                ui.text(tr("Showing the first 64 KB"), a.cut_top(22.0), 11.5, 400, c.dim);
            }
        }
        PreviewContent::Markdown { text, .. } => {
            for line in text.lines().take(1200) {
                let (style, clean) = preview::parse_markdown_line(line);
                let row = a.cut_top(24.0);
                let (sz, wt, col) = match style {
                    LineStyle::Heading => (16.0, 600, c.accent),
                    LineStyle::Bullet => (13.0, 400, c.text),
                    _ => (13.0, 400, c.text),
                };
                ui.text(&clean, row, sz, wt, col);
            }
        }
        PreviewContent::Entries { items, .. } => {
            for item in items {
                let mut row = a.cut_top(28.0);
                ui.p.icon(if item.is_dir { g::FOLDER } else { g::FILE }, row.cut_left(20.0), 13.0, if item.is_dir { c.accent } else { c.dim });
                row.cut_left(8.0);
                if !item.is_dir {
                    let sz = bytes(item.size);
                    let w = ui.p.measure(&sz, 11.5, 400) + 8.0;
                    ui.right(&sz, row.cut_right(w), 11.5, 400, c.dim);
                }
                ui.text(&item.name, row, 12.5, 400, c.text);
            }
        }
        _ => {}
    }
}

fn draw_zoom_pill(ui: &mut Ui, inner: Rect, zoom: f32) {
    let c = ui.c;
    let z = format!("{}%", (zoom * 100.0).round() as u32);
    let pill = rect(inner.right() - 122.0, inner.bottom() - 30.0, 116.0, 26.0);
    ui.p.fill(pill, 10.0, c.card);
    ui.icon_button(rect(pill.x + 2.0, pill.y + 1.0, 24.0, 24.0), g::LEFT, tr("Zoom out"), Act::PreviewZoom(-1));
    ui.center(&z, rect(pill.x + 26.0, pill.y, 64.0, 26.0), 11.5, 600, c.text);
    ui.icon_button(rect(pill.right() - 26.0, pill.y + 1.0, 24.0, 24.0), g::RIGHT, tr("Zoom in"), Act::PreviewZoom(1));
}

fn draw_zoomed_image(ui: &mut Ui, bmp: &smooth_compose::Bitmap, a: Rect, zoom: f32) {
    let (w, h) = (bmp.w as f32, bmp.h as f32);
    let fit = (a.w / w.max(1.0)).min(a.h / h.max(1.0)).min(1.5) * zoom.clamp(0.5, 4.0);
    let r = a.center((w * fit).round(), (h * fit).round());
    ui.p.clip(a);
    ui.p.image(bmp, r, 8.0, 1.0);
    ui.p.unclip();
}

/// Build a sample `PreviewPayload` for `--render preview`.
pub fn sample_payload() -> PreviewPayload {
    PreviewPayload {
        path: r"C:\Projects\smoove\main.rs".into(),
        name: "main.rs".into(),
        kind: preview::PreviewKind::Code,
        kind_label: "Text".into(),
        size: 1482,
        modified: 0,
        content: PreviewContent::Text {
            text: "// Smoove Preview: instant Spacebar viewer\npub fn greet(name: &str) -> String {\n    let msg = format!(\"Hello, {name}!\");\n    msg\n}\n\nfn main() {\n    println!(\"{}\", greet(\"Smoove 1.0\"));\n}\n".into(),
            ext: "rs".into(),
            truncated: false,
        },
    }
}
