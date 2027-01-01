//! BoringNotch-style live Camera Mirror view.
//!
//! Webcam hardware is ONLY opened while this panel is visible and released immediately on close.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::Rect;

pub const PANEL_H: f32 = 290.0;

pub fn draw_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);

    // Header row: green live dot + active camera name + Flip + Switch camera
    let mut head = a.cut_top(34.0);
    let live = st.camera_frame.is_some();
    ui.p.circle(head.x + 7.0, head.cy(), 4.5, if live { c.good } else { c.dim });
    head.cut_left(18.0);

    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::OpenSetting(Page::Devices, "Camera Mirror")).tip = Some(tr("Settings").into());
    head.cut_right(4.0);
    let flip_lbl = if st.cfg.camera.mirrored { tr("Mirrored") } else { tr("Natural") };
    let fw = ui.button_width(true, flip_lbl);
    ui.button(head.cut_right(fw).center(fw, 32.0), Some(g::FLIP), flip_lbl, Kind::Normal, Act::CameraFlip);
    if st.camera_devices.len() > 1 {
        head.cut_right(6.0);
        ui.icon_button(head.cut_right(32.0).center(32.0, 32.0), g::REFRESH, tr("Switch camera"), Act::CameraNext);
    }

    let cam_name = st.camera_devices.get(st.camera_index).map(|d| d.name.as_str()).unwrap_or_else(|| tr("Camera Mirror"));
    ui.text(cam_name, head, 13.5, 600, c.text);
    a.cut_top(8.0);

    // Live 16:9 video preview card
    let video = a;
    ui.p.fill(video, 16.0, c.well);
    if let Some(bmp) = &st.camera_frame {
        ui.p.image(bmp, video, 16.0, 1.0);
        ui.p.stroke(video, 16.0, 1.0, c.line);
    } else if !st.camera_error.is_empty() {
        let mut q = video.inset(16.0, 24.0);
        ui.p.icon(g::CAMERA, q.cut_top(36.0), 26.0, c.dim);
        q.cut_top(8.0);
        ui.center(&st.camera_error, q.cut_top(22.0), 13.0, 600, c.text);
        q.cut_top(12.0);
        ui.button(q.cut_top(32.0).center(210.0, 32.0), Some(g::SETTINGS), tr("Camera privacy settings"), Kind::Normal, Act::Url("ms-settings:privacy-webcam".into()));
    } else {
        let mut q = video.center(220.0, 56.0);
        ui.p.icon(g::CAMERA, q.cut_top(28.0), 22.0, c.accent);
        ui.center(tr("Starting camera…"), q.cut_top(22.0), 12.5, 500, c.dim);
    }
}
