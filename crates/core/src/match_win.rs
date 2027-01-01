//! Reversible Windows theming ledger ("Match Windows to Smoove").
//!
//! Every part (A1–A8) stores its own backup entry inside `match_windows.json` before touching
//! Windows, marks `done = true` only after writing, and on undo restores only values that still
//! match what Smoove wrote — so anything the user changed in Windows since stays untouched.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Each independently undoable part of *Match Windows to Smoove*.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    Accent,
    Theme,
    Borders,
    TitleBars,
    Pointers,
    Sounds,
    LockScreen,
    Folders,
    /// Windows' own gestures with three and four fingers.
    Trackpad,
}

impl Part {
    pub const ALL: [Part; 9] = [Part::Accent, Part::Theme, Part::Borders, Part::TitleBars, Part::Pointers, Part::Sounds, Part::LockScreen, Part::Folders, Part::Trackpad];

    pub const fn key(self) -> &'static str {
        match self {
            Part::Accent => "accent",
            Part::Theme => "theme",
            Part::Borders => "borders",
            Part::TitleBars => "title-bars",
            Part::Pointers => "pointers",
            Part::Sounds => "sounds",
            Part::LockScreen => "lock-screen",
            Part::Folders => "folders",
            Part::Trackpad => "trackpad",
        }
    }
}

/// Typed HKCU registry value supported by the backup/undo ledger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "val", rename_all = "kebab-case")]
pub enum RegValue {
    Dword(u32),
    String(String),
    ExpandString(String),
    Binary(Vec<u8>),
}

/// One registry value changed by Smoove, with its original value (`None` if absent before).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegEntry {
    pub key: String,
    pub name: String,
    pub was: Option<RegValue>,
    pub now: RegValue,
}

/// One file changed or created by Smoove, with its original bytes (`None` if absent before).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub was: Option<Vec<u8>>,
    pub now: Vec<u8>,
}

/// Desired registry change before planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegTarget {
    pub key: String,
    pub name: String,
    pub now: RegValue,
}

/// Desired file change before planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    pub path: String,
    pub now: Vec<u8>,
}

/// Backup record for a single [`Part`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartBackup {
    /// Whether the writes finished. `false` means an earlier run was interrupted mid-apply.
    pub done: bool,
    pub reg: Vec<RegEntry>,
    pub files: Vec<FileEntry>,
    /// Extra per-part metadata (e.g. original lock screen file path).
    pub meta: BTreeMap<String, String>,
}

impl PartBackup {
    /// Plan a fresh backup from desired registry & file targets, skipping entries already matching.
    pub fn plan(targets: &[RegTarget], files: &[FileTarget], read_reg: impl Fn(&str, &str) -> Option<RegValue>, read_file: impl Fn(&str) -> Option<Vec<u8>>) -> Self {
        let mut reg = Vec::new();
        for t in targets {
            let was = read_reg(&t.key, &t.name);
            if was.as_ref() != Some(&t.now) {
                reg.push(RegEntry { key: t.key.clone(), name: t.name.clone(), was, now: t.now.clone() });
            }
        }
        let mut file_entries = Vec::new();
        for f in files {
            let was = read_file(&f.path);
            if was.as_ref() != Some(&f.now) {
                file_entries.push(FileEntry { path: f.path.clone(), was, now: f.now.clone() });
            }
        }
        Self { done: false, reg, files: file_entries, meta: BTreeMap::new() }
    }

    /// Update an already-active part with new desired values (e.g. accent color changed after wallpaper switch)
    /// while **preserving the original pre-Smoove `was` values**!
    pub fn update_targets(&mut self, targets: &[RegTarget], read_reg: impl Fn(&str, &str) -> Option<RegValue>) {
        for t in targets {
            if let Some(existing) = self.reg.iter_mut().find(|e| e.key.eq_ignore_ascii_case(&t.key) && e.name.eq_ignore_ascii_case(&t.name)) {
                existing.now = t.now.clone();
            } else {
                let was = read_reg(&t.key, &t.name);
                if was.as_ref() != Some(&t.now) {
                    self.reg.push(RegEntry { key: t.key.clone(), name: t.name.clone(), was, now: t.now.clone() });
                }
            }
        }
    }

    /// Take out what is not wanted any more, so that it can go back to how it was.
    pub fn let_go(&mut self, targets: &[RegTarget]) -> PartBackup {
        let wanted = |e: &RegEntry| targets.iter().any(|t| t.key.eq_ignore_ascii_case(&e.key) && t.name.eq_ignore_ascii_case(&e.name));
        let (stay, go) = std::mem::take(&mut self.reg).into_iter().partition(wanted);
        self.reg = stay;
        PartBackup { done: true, reg: go, ..Default::default() }
    }

    /// Registry restorations to apply: returns `(key, name, restore_to)` ONLY for entries whose current
    /// Windows value still equals `now` (anything the user edited since stays untouched).
    pub fn undo_reg(&self, read_reg: impl Fn(&str, &str) -> Option<RegValue>) -> Vec<(String, String, Option<RegValue>)> {
        self.reg.iter().filter(|e| read_reg(&e.key, &e.name).as_ref() == Some(&e.now)).map(|e| (e.key.clone(), e.name.clone(), e.was.clone())).collect()
    }

    /// File restorations to apply: returns `(path, restore_to)` ONLY for files whose current content
    /// still equals `now`.
    pub fn undo_files(&self, read_file: impl Fn(&str) -> Option<Vec<u8>>) -> Vec<(String, Option<Vec<u8>>)> {
        self.files.iter().filter(|f| read_file(&f.path).as_ref() == Some(&f.now)).map(|f| (f.path.clone(), f.was.clone())).collect()
    }
}

/// Complete `match_windows.json` ledger holding independent backups for every active part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MatchBackup {
    pub parts: BTreeMap<String, PartBackup>,
}

impl MatchBackup {
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn get(&self, part: Part) -> Option<&PartBackup> {
        self.parts.get(part.key())
    }

    pub fn get_mut(&mut self, part: Part) -> Option<&mut PartBackup> {
        self.parts.get_mut(part.key())
    }

    pub fn insert(&mut self, part: Part, backup: PartBackup) {
        self.parts.insert(part.key().to_string(), backup);
    }

    pub fn remove(&mut self, part: Part) -> Option<PartBackup> {
        self.parts.remove(part.key())
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Colour helpers for A1 (Accent), A3 (DWM Borders), A4 (DWM Title Bars)
// ---------------------------------------------------------------------------

fn rgb_to_hsl(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let mut h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h.rem_euclid(1.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s < 1e-5 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let r = (hue(h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (hue(h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue(h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    (r, g, b)
}

/// Pack `0xRRGGBB` from `(r, g, b)`.
pub const fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Clamp overly bright or overly dark accents so Windows buttons, links, and focus rings stay readable.
pub fn readable_accent(rgb: u32) -> u32 {
    let (h, s, l) = rgb_to_hsl(rgb);
    let l = l.clamp(0.32, 0.64);
    let s = if s > 0.05 { s.clamp(0.28, 0.92) } else { s };
    let (r, g, b) = hsl_to_rgb(h, s, l);
    pack_rgb(r, g, b)
}

/// Convert `0xRRGGBB` to Win32 `COLORREF` (`0x00BBGGRR`, used by `DWMWA_BORDER_COLOR` / `DWMWA_CAPTION_COLOR`).
pub const fn colorref_bgr(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    (b << 16) | (g << 8) | r
}

/// Convert `0xRRGGBB` to Windows `0xFFBBGGRR` (`AccentColor`, `AccentColorMenu`, `StartColorMenu`).
pub const fn abgr(rgb: u32) -> u32 {
    0xFF00_0000 | colorref_bgr(rgb)
}

/// Convert `0xRRGGBB` to Windows `0xC4RRGGBB` (`DWM\ColorizationColor` / `ColorizationAfterglow`).
pub const fn dwm_argb(rgb: u32) -> u32 {
    0xC400_0000 | (rgb & 0x00FF_FFFF)
}

/// Compute Windows 11's 32-byte `AccentPalette` (8 × `[R, G, B, 0x00]` shades from Light3 down to Dark3 + muted accent).
pub fn accent_palette(rgb: u32) -> [u8; 32] {
    let base = readable_accent(rgb);
    let (h, s, l) = rgb_to_hsl(base);
    // Light3, Light2, Light1, Base, Dark1, Dark2, Dark3, Extra dark
    let targets = [
        (s * 0.92, (l + 0.30).min(0.88)),
        (s * 0.96, (l + 0.20).min(0.80)),
        (s, (l + 0.10).min(0.72)),
        (s, l),
        (s, (l - 0.10).max(0.22)),
        (s * 0.96, (l - 0.19).max(0.15)),
        (s * 0.90, (l - 0.28).max(0.09)),
        (s * 0.65, (l - 0.20).max(0.14)),
    ];
    let mut out = [0u8; 32];
    for (idx, (ts, tl)) in targets.into_iter().enumerate() {
        let (r, g, b) = hsl_to_rgb(h, ts, tl);
        out[idx * 4] = r;
        out[idx * 4 + 1] = g;
        out[idx * 4 + 2] = b;
        out[idx * 4 + 3] = 0x00;
    }
    out
}

/// Quiet tinted border colour (`COLORREF`) for inactive windows under A3.
pub fn muted_border_bgr(rgb: u32, dark: bool) -> u32 {
    let (h, s, _) = rgb_to_hsl(rgb);
    let (r, g, b) = if dark { hsl_to_rgb(h, (s * 0.25).min(0.22), 0.26) } else { hsl_to_rgb(h, (s * 0.22).min(0.20), 0.76) };
    colorref_bgr(pack_rgb(r, g, b))
}

/// Title bar colour (`COLORREF`) matching Smoove's light/dark theme under A4.
pub fn caption_bgr(dark: bool, glass_rgb: Option<u32>) -> u32 {
    if let Some(rgb) = glass_rgb {
        let (h, s, _) = rgb_to_hsl(rgb);
        let (r, g, b) = if dark { hsl_to_rgb(h, (s * 0.28).min(0.24), 0.14) } else { hsl_to_rgb(h, (s * 0.20).min(0.18), 0.94) };
        return colorref_bgr(pack_rgb(r, g, b));
    }
    if dark {
        colorref_bgr(0x1C1E26)
    } else {
        colorref_bgr(0xF3F4F8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_all_reg_types_and_files_and_respect_user_changes() {
        let mut reg: BTreeMap<(String, String), RegValue> = BTreeMap::from([
            (("Themes".into(), "AppsUseLightTheme".into()), RegValue::Dword(1)),
            (("Cursors".into(), "Arrow".into()), RegValue::ExpandString(r"%SystemRoot%\arrow.cur".into())),
            (("Accent".into(), "AccentPalette".into()), RegValue::Binary(vec![1, 2, 3, 4])),
        ]);
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::from([(r"C:\Folder\desktop.ini".into(), b"old".to_vec())]);

        let targets = vec![
            RegTarget { key: "Themes".into(), name: "AppsUseLightTheme".into(), now: RegValue::Dword(0) },
            RegTarget { key: "Themes".into(), name: "SystemUsesLightTheme".into(), now: RegValue::Dword(0) },
            RegTarget { key: "Cursors".into(), name: "Arrow".into(), now: RegValue::String(r"C:\Smoove\arrow.cur".into()) },
            RegTarget { key: "Accent".into(), name: "AccentPalette".into(), now: RegValue::Binary(vec![9, 8, 7, 6]) },
        ];
        let file_targets = vec![FileTarget { path: r"C:\Folder\desktop.ini".into(), now: b"new".to_vec() }, FileTarget { path: r"C:\Other\desktop.ini".into(), now: b"created".to_vec() }];

        let mut backup = PartBackup::plan(&targets, &file_targets, |k, n| reg.get(&(k.into(), n.into())).cloned(), |p| files.get(p).cloned());
        assert!(!backup.done);
        // Apply changes.
        for e in &backup.reg {
            reg.insert((e.key.clone(), e.name.clone()), e.now.clone());
        }
        for f in &backup.files {
            files.insert(f.path.clone(), f.now.clone());
        }
        backup.done = true;

        // Persist and reload via MatchBackup.
        let mut ledger = MatchBackup::default();
        ledger.insert(Part::Accent, backup);
        let json = serde_json::to_string(&ledger).unwrap();
        let loaded = MatchBackup::read(&json).unwrap();
        let part = loaded.get(Part::Accent).unwrap();

        // Simulate user manually editing AppsUseLightTheme in Windows Settings.
        reg.insert(("Themes".into(), "AppsUseLightTheme".into()), RegValue::Dword(1));

        for (k, n, v) in part.undo_reg(|k, n| reg.get(&(k.into(), n.into())).cloned()) {
            match v {
                Some(v) => drop(reg.insert((k, n), v)),
                None => drop(reg.remove(&(k, n))),
            }
        }
        for (p, v) in part.undo_files(|p| files.get(p).cloned()) {
            match v {
                Some(b) => drop(files.insert(p, b)),
                None => drop(files.remove(&p)),
            }
        }

        // Original values restored; created keys/files deleted; user's manual change kept.
        assert_eq!(reg.get(&("Themes".into(), "AppsUseLightTheme".into())), Some(&RegValue::Dword(1)));
        assert_eq!(reg.get(&("Themes".into(), "SystemUsesLightTheme".into())), None);
        assert_eq!(reg.get(&("Cursors".into(), "Arrow".into())), Some(&RegValue::ExpandString(r"%SystemRoot%\arrow.cur".into())));
        assert_eq!(reg.get(&("Accent".into(), "AccentPalette".into())), Some(&RegValue::Binary(vec![1, 2, 3, 4])));
        assert_eq!(files.get(r"C:\Folder\desktop.ini"), Some(&b"old".to_vec()));
        assert_eq!(files.get(r"C:\Other\desktop.ini"), None);
    }

    #[test]
    fn updating_accent_preserves_original_was_value() {
        let mut reg: BTreeMap<(String, String), RegValue> = BTreeMap::from([("DWM".into(), "AccentColor".into())].map(|k| (k, RegValue::Dword(0xFF112233))));
        let t1 = vec![RegTarget { key: "DWM".into(), name: "AccentColor".into(), now: RegValue::Dword(0xFF445566) }];
        let mut backup = PartBackup::plan(&t1, &[], |k, n| reg.get(&(k.into(), n.into())).cloned(), |_| None);
        reg.insert(("DWM".into(), "AccentColor".into()), RegValue::Dword(0xFF445566));
        backup.done = true;

        // Wallpaper changes → second accent written. Original `was` (0xFF112233) MUST stay intact!
        let t2 = vec![RegTarget { key: "DWM".into(), name: "AccentColor".into(), now: RegValue::Dword(0xFF778899) }];
        backup.update_targets(&t2, |k, n| reg.get(&(k.into(), n.into())).cloned());
        reg.insert(("DWM".into(), "AccentColor".into()), RegValue::Dword(0xFF778899));

        assert_eq!(backup.reg.len(), 1);
        assert_eq!(backup.reg[0].was, Some(RegValue::Dword(0xFF112233)));
        assert_eq!(backup.reg[0].now, RegValue::Dword(0xFF778899));
        let undo = backup.undo_reg(|k, n| reg.get(&(k.into(), n.into())).cloned());
        assert_eq!(undo, vec![("DWM".into(), "AccentColor".into(), Some(RegValue::Dword(0xFF112233)))]);
    }

    #[test]
    fn accent_palette_is_ordered_light_to_dark_and_readable() {
        // Pure white and pure black are corrected into readable midtones.
        let white = readable_accent(0xFFFFFF);
        let black = readable_accent(0x000000);
        assert_ne!(white, 0xFFFFFF);
        assert_ne!(black, 0x000000);

        let pal = accent_palette(0x7AA2F7);
        assert_eq!(pal.len(), 32);
        // Light3 (index 0) must be lighter than Base (index 3), which must be lighter than Dark3 (index 6).
        let lum = |i: usize| pal[i * 4] as u32 + pal[i * 4 + 1] as u32 + pal[i * 4 + 2] as u32;
        assert!(lum(0) > lum(3));
        assert!(lum(3) > lum(6));
        assert_eq!(colorref_bgr(0x112233), 0x00332211);
        assert_eq!(abgr(0x112233), 0xFF332211);
    }
}
