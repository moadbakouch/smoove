//! First-run setup: look, live bar customizer, and Windows integration.
use super::settings::{island_icon, island_name};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Edge, Hide, Island, Theme};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const SIZE: (f32, f32) = (560.0, 560.0);
const STEPS: u8 = 4;

/// Optional bar islands offered in Step 2 ("What do you want on your bar?").
const BAR_CHOICES: [Island; 14] = [
    Island::Notifications,
    Island::Spaces,
    Island::Folders,
    Island::SmooveDrop,
    Island::Camera,
    Island::PhoneMirror,
    Island::KeepAwake,
    Island::Shelf,
    Island::Memory,
    Island::Cpu,
    Island::Network,
    Island::Ai,
    Island::Disk,
    Island::ScreenTime,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Preset {
    Minimal,
    Balanced,
    Power,
}

impl Preset {
    fn islands(self) -> &'static [Island] {
        match self {
            Self::Minimal => &[Island::Status, Island::Pill, Island::Notifications, Island::Apps],
            Self::Balanced => &[Island::Status, Island::Pill, Island::Notifications, Island::Apps, Island::Folders, Island::Spaces, Island::Memory],
            Self::Power => &[Island::Status, Island::Pill, Island::Notifications, Island::Apps, Island::Folders, Island::Spaces, Island::Cpu, Island::Memory, Island::Network, Island::Ai],
        }
    }
    fn matches(self, order: &[Island]) -> bool {
        let want = self.islands();
        want.iter().all(|i| order.contains(i)) && order.iter().all(|i| want.contains(i) || *i == Island::Folders)
    }
}

pub fn draw(ui: &mut Ui, step: u8) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(32.0, 28.0);
    let mut foot = a.cut_bottom(40.0);
    for i in 0..STEPS {
        let on = i == step;
        let x = foot.x + i as f32 * 13.0 + if i > step { 14.0 } else { 0.0 };
        ui.p.fill(rect(x, foot.cy() - 3.5, if on { 21.0 } else { 7.0 }, 7.0), 3.5, if on { c.accent } else { c.track });
    }
    let next = foot.cut_right(158.0);
    match step {
        0 => {
            mark(ui, rect(a.x, a.y, 44.0, 44.0));
            a.cut_top(62.0);
            ui.text(&format!("{} {}", tr("This is"), smooth_core::APP), a.cut_top(36.0), 26.0, 600, c.text);
            a.cut_top(6.0);
            let h = ui.para(tr("A floating bar instead of the taskbar, and one pill in the middle that turns into whatever you need: music, search, notes, a timer."), a, 14.0, c.dim);
            a.cut_top(h + 22.0);
            for (gl, t) in [
                (g::KEYBOARD, tr("The Windows key opens Start and search")),
                (g::DOCK, tr("Pick your bar pills in the next step and watch it change live")),
                (g::SHIELD, tr("No account, no tracking, everything stays on this PC")),
                (g::RESTART, tr("Quit at any time and your taskbar comes back")),
            ] {
                let mut r = a.cut_top(32.0);
                ui.p.icon(gl, r.cut_left(20.0), 15.0, c.accent);
                r.cut_left(12.0);
                ui.text(t, r, 13.5, 400, c.text);
            }
            ui.button(next, None, tr("Set up my bar"), Kind::Primary, Act::Open(What::Welcome(1)));
        }
        1 => {
            head(ui, &mut a, tr("How should it look?"), tr("Watch your bar update live as you pick."));
            ui.text(tr("Theme"), a.cut_top(24.0), 12.5, 600, c.dim);
            let t = st.cfg.look.theme;
            let set = |t: Theme| Act::Set(Rc::new(move |c| c.look.theme = t));
            ui.segments(
                a.cut_top(42.0),
                &[(tr("Dark").into(), t == Theme::Dark, set(Theme::Dark)), (tr("Light").into(), t == Theme::Light, set(Theme::Light)), (tr("Like Windows").into(), t == Theme::Auto, set(Theme::Auto))],
            );
            a.cut_top(16.0);
            ui.text(tr("Place on the screen"), a.cut_top(24.0), 12.5, 600, c.dim);
            let e = st.cfg.bar.edge;
            let set = |e: Edge| Act::Set(Rc::new(move |c| c.bar.edge = e));
            ui.segments(
                a.cut_top(42.0),
                &[
                    (tr("Bottom").into(), e == Edge::Bottom, set(Edge::Bottom)),
                    (tr("Top").into(), e == Edge::Top, set(Edge::Top)),
                    (tr("Left").into(), e == Edge::Left, set(Edge::Left)),
                    (tr("Right").into(), e == Edge::Right, set(Edge::Right)),
                ],
            );
            a.cut_top(16.0);
            ui.text(tr("Hide by itself"), a.cut_top(24.0), 12.5, 600, c.dim);
            let h = st.cfg.bar.hide;
            let set = |h: Hide| Act::Set(Rc::new(move |c| c.bar.hide = h));
            let choices = [(tr("Never"), Hide::Never), (tr("When in the way"), Hide::Covered), (tr("Always"), Hide::Always), (tr("Floating"), Hide::Floating)];
            ui.segments(a.cut_top(42.0), &choices.map(|(t, x)| (t.into(), h == x, set(x))));
            a.cut_top(6.0);
            let hint = match h {
                Hide::Never => tr("The bar is always there."),
                Hide::Floating => tr("It lies on top of your apps. Ctrl + Alt + B hides it and brings it back."),
                _ => tr("Touch the edge of the screen to bring it back"),
            };
            ui.text(hint, a.cut_top(24.0), 12.0, 400, c.dim);
            ui.button(foot.cut_right(100.0).inset(6.0, 0.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Welcome(0)));
            ui.button(next, None, tr("Continue"), Kind::Primary, Act::Open(What::Welcome(2)));
        }
        2 => {
            head(ui, &mut a, tr("What do you want on your bar?"), tr("Click any preset or pill — your bar updates live."));
            let order = &st.cfg.bar.order;
            let has_folders = !st.folders.is_empty();
            let set_preset = |p: Preset| {
                Act::Set(Rc::new(move |c| {
                    c.bar.order = p.islands().to_vec();
                    if has_folders && !c.bar.order.contains(&Island::Folders) {
                        let pos = c.bar.order.iter().position(|i| *i == Island::Apps).map_or(c.bar.order.len(), |i| i + 1);
                        c.bar.order.insert(pos, Island::Folders);
                    }
                    c.repair();
                }))
            };
            ui.segments(
                a.cut_top(38.0),
                &[
                    (tr("Minimal").into(), Preset::Minimal.matches(order), set_preset(Preset::Minimal)),
                    (tr("Balanced").into(), Preset::Balanced.matches(order), set_preset(Preset::Balanced)),
                    (tr("Power user").into(), Preset::Power.matches(order), set_preset(Preset::Power)),
                ],
            );
            a.cut_top(14.0);
            // 2-column live toggle grid of bar pills.
            const COLS: usize = 2;
            const GAP: f32 = 6.0;
            const TILE_H: f32 = 34.0;
            let tile_w = (a.w - GAP) / COLS as f32;
            for (idx, island) in BAR_CHOICES.into_iter().enumerate() {
                let col = (idx % COLS) as f32;
                let row = (idx / COLS) as f32;
                let r = rect(a.x + col * (tile_w + GAP), a.y + row * (TILE_H + GAP), tile_w, TILE_H);
                let on = order.contains(&island);
                let name = island_name(island);
                let act = Act::Set(Rc::new(move |c| {
                    if on {
                        c.bar.order.retain(|x| *x != island);
                    } else if !c.bar.order.contains(&island) {
                        c.bar.order.push(island);
                    }
                    c.repair();
                }));
                let bg = if on { c.accent.alpha(0.16) } else { c.card };
                let border = if on { c.accent.alpha(0.55) } else { c.line };
                ui.p.fill(r, 10.0, bg);
                ui.p.stroke(r, 10.0, 1.0, border);
                ui.spot(r, name, 10.0, act).role = Role::Toggle(on);
                let mut q = r.inset(10.0, 0.0);
                if island == Island::SmooveDrop {
                    let ico = q.cut_left(20.0).center(16.0, 16.0);
                    super::smoovedrop::draw_smoovedrop_icon(ui.p, ico, if on { c.accent } else { c.dim }, None);
                } else {
                    ui.p.icon(island_icon(island), q.cut_left(20.0), 14.0, if on { c.accent } else { c.dim });
                }
                q.cut_left(7.0);
                if on {
                    ui.p.icon(g::CHECK, q.cut_right(16.0), 12.0, c.accent);
                }
                ui.text(name, q, 12.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
            }
            let grid_h = ((BAR_CHOICES.len() + 1) / COLS) as f32 * (TILE_H + GAP);
            a.cut_top(grid_h + 4.0);
            ui.text(tr("Drag any pill along the bar later to put it wherever you like."), a.cut_top(20.0), 12.0, 400, c.faint);
            ui.button(foot.cut_right(100.0).inset(6.0, 0.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Welcome(1)));
            ui.button(next, None, tr("Continue"), Kind::Primary, Act::Open(What::Welcome(3)));
        }
        _ => {
            head(ui, &mut a, tr("How deep should it go?"), tr("Everything here can be undone with one click."));
            let g = &st.cfg.general;
            type Row<'a> = (&'a str, &'a str, bool, Act);
            let mut rows: Vec<Row> = vec![
                (tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), g.replace_taskbar, Act::Set(Rc::new(|c| c.general.replace_taskbar ^= true))),
                (
                    tr("Quiet Windows taskbar"),
                    tr("Hides it by itself, without badges or flashing, on one screen only"),
                    g.quiet_windows && g.replace_taskbar,
                    // It says nothing without the one above.
                    Act::Set(Rc::new(|c| {
                        c.general.quiet_windows = !(c.general.quiet_windows && c.general.replace_taskbar);
                        c.general.replace_taskbar |= c.general.quiet_windows;
                    })),
                ),
                (tr("Windows key and Alt+Tab"), tr("Open Start and the window switcher from here"), g.win_key && g.alt_tab, {
                    let on = !(g.win_key && g.alt_tab);
                    Act::Set(Rc::new(move |c| (c.general.win_key, c.general.alt_tab) = (on, on)))
                }),
                (tr("Start with Windows"), tr("Be there right after signing in"), st.autostart, Act::Autostart(!st.autostart)),
            ];
            if st.can_install {
                rows.push((tr("Install to your apps"), tr("Copies Smoove to your user apps folder so deleting the download will not remove it"), st.want_install, Act::ToggleInstall));
            }
            let row_h = if rows.len() > 4 { 56.0 } else { 60.0 };
            for (t, s, on, act) in rows {
                let r = a.cut_top(row_h).inset(0.0, 3.0);
                ui.card(r);
                let pad = 16.0;
                let q = r.inset(pad, 0.0);
                ui.text(t, rect(q.x, q.y + 6.0, q.w - 60.0, 20.0), 13.5, 600, c.text);
                ui.text(s, rect(q.x, q.y + 25.0, q.w - 60.0, 18.0), 12.0, 400, c.dim);
                ui.toggle(r, pad, 16.0, on, t, act);
            }
            ui.button(next, None, tr("Show me around"), Kind::Primary, Act::Open(What::Tour(0)));
            foot.cut_right(6.0);
            ui.button(foot.cut_right(96.0), None, tr("Start"), Kind::Normal, Act::Close);
            ui.button(foot.cut_right(90.0).inset(6.0, 0.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Welcome(2)));
        }
    }
}
fn head(ui: &mut Ui, a: &mut Rect, title: &str, sub: &str) {
    ui.text(title, a.cut_top(34.0), 23.0, 600, ui.c.text);
    ui.text(sub, a.cut_top(22.0), 13.5, 400, ui.c.dim);
    a.cut_top(14.0);
}
/// The mark of the app: the house of Start, as large as `r`.
pub fn mark(ui: &Ui, r: Rect) {
    let whole = r.center(r.w * 1.3, r.h * 1.3);
    house(ui.p, &ui.c, whole);
    door(ui.p, &ui.c, doorway(whole));
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Config;

    #[test]
    fn welcome_presets_produce_valid_repaired_bar_order() {
        for p in [Preset::Minimal, Preset::Balanced, Preset::Power] {
            let mut cfg = Config::default();
            cfg.bar.order = p.islands().to_vec();
            cfg.repair();
            assert!(cfg.bar.order.contains(&Island::Status));
            assert!(cfg.bar.order.contains(&Island::Apps));
            assert!(p.matches(&cfg.bar.order));
        }
    }
}
