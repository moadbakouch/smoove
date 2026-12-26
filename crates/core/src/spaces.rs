//! Workspaces: which windows were open and where, to have them back later.
use crate::layout::land;
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// Front to back.
    pub windows: Vec<Kept>,
}

/// One window, in pixels from the corner of its screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub app: String,
    pub title: String,
    pub screen: String,
    /// How large that screen was.
    pub of: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

/// A screen that is there now.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub at: Rect,
    pub primary: bool,
}

impl Kept {
    pub fn new(app: &str, title: &str, place: Rect, maximized: bool, on: &Screen) -> Kept {
        Kept { app: app.into(), title: title.into(), screen: on.name.clone(), of: (on.at.w, on.at.h), x: place.x - on.at.x, y: place.y - on.at.y, w: place.w, h: place.h, maximized }
    }
    /// Where it goes now. On a screen of another size it keeps its share of it, and if its screen is
    /// gone it comes to the main one.
    pub fn place(&self, screens: &[Screen]) -> Option<Rect> {
        let same = screens.iter().find(|s| s.name == self.screen);
        let s = same.or_else(|| screens.iter().find(|s| s.primary)).or(screens.first())?;
        let (kx, ky) = if self.of.0 > 0.0 && self.of.1 > 0.0 { (s.at.w / self.of.0, s.at.h / self.of.1) } else { (1.0, 1.0) };
        let r = rect((s.at.x + self.x * kx).round(), (s.at.y + self.y * ky).round(), (self.w * kx).round(), (self.h * ky).round());
        // It may have hung over an edge on purpose, but some of it has to be there to be grabbed.
        let seen = r.right() > s.at.x + 80.0 && r.x < s.at.right() - 80.0 && r.y >= s.at.y - 20.0 && r.y < s.at.bottom() - 40.0;
        Some(if seen { r } else { land((r.w, r.h), (s.at.cx(), s.at.cy()), s.at) })
    }
}

/// Which open window takes the place of which kept one: of the same app, the one with the same title
/// if there is one. `open` are `(window, app, title)`, front to back.
pub fn assign(kept: &[Kept], open: &[(isize, &str, &str)]) -> Vec<Option<isize>> {
    let mut out = vec![None; kept.len()];
    let mut used = std::collections::HashSet::new();
    for exact in [true, false] {
        for (k, slot) in kept.iter().zip(&mut out) {
            if slot.is_none() {
                *slot = open.iter().find(|o| !used.contains(&o.0) && o.1 == k.app && (!exact || o.2 == k.title)).map(|o| o.0);
                used.extend(*slot);
            }
        }
    }
    out
}

/// A name nobody has yet.
pub fn fresh_name(base: &str, list: &[Space]) -> String {
    (1..).map(|n| format!("{base} {n}")).find(|n| list.iter().all(|s| s.name != *n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(name: &str, x: f32, w: f32, h: f32) -> Screen {
        Screen { name: name.into(), at: rect(x, 0.0, w, h), primary: x == 0.0 }
    }
    fn kept(app: &str, title: &str) -> Kept {
        Kept { app: app.into(), title: title.into(), ..Default::default() }
    }
    #[test]
    fn windows_come_back_to_their_screen() {
        let (a, b) = (screen("A", 0.0, 1920.0, 1080.0), screen("B", -1080.0, 1080.0, 1920.0));
        let r = rect(-1000.0, 300.0, 800.0, 600.0);
        let k = Kept::new("x", "t", r, false, &b);
        assert_eq!(k.place(&[a.clone(), b.clone()]), Some(r));
        // The screen moved to the other side: the window goes along.
        assert_eq!(k.place(&[a.clone(), screen("B", 1920.0, 1080.0, 1920.0)]).unwrap().x, 2000.0);
        // Without it, the main one, in full view.
        let p = k.place(std::slice::from_ref(&a)).unwrap();
        assert!(p.x >= 0.0 && p.right() <= 1920.0 && p.y >= -20.0 && p.bottom() <= 1080.0, "{p:?}");
        // Twice the pixels, twice the size.
        let half = Kept::new("x", "t", rect(960.0, 0.0, 960.0, 1080.0), false, &a);
        assert_eq!(half.place(&[screen("A", 0.0, 3840.0, 2160.0)]), Some(rect(1920.0, 0.0, 1920.0, 2160.0)));
        // Snapped windows stick out by their invisible edges.
        let snapped = rect(-7.0, 0.0, 974.0, 1087.0);
        assert_eq!(Kept::new("x", "t", snapped, false, &a).place(&[a]), Some(snapped));
        assert_eq!(k.place(&[]), None);
    }
    #[test]
    fn every_window_is_used_once() {
        let k = [kept("web", "Mail"), kept("web", "News"), kept("code", "main.rs"), kept("chat", "")];
        let open = [(1, "web", "Something else"), (2, "web", "Mail"), (3, "code", "lib.rs"), (4, "code", "other")];
        assert_eq!(assign(&k, &open), [Some(2), Some(1), Some(3), None]);
        assert_eq!(assign(&k, &[]), [None; 4]);
    }
    #[test]
    fn names_are_not_given_twice() {
        let s = |n: &str| Space { name: n.into(), ..Default::default() };
        assert_eq!(fresh_name("Workspace", &[s("Workspace 1"), s("Games")]), "Workspace 2");
    }
}
