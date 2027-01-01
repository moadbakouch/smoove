//! The File Shelf (`shelf.json`): what is dropped here waits until it is needed somewhere else. Files, folders, links and texts.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// So many that nobody gets there by hand; the list still has to be written down and drawn.
pub const MAX_SHELF_ITEMS: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShelfItem {
    pub id: u64,
    /// Of a file or a folder, or the address of a link. Empty for a text.
    pub path: String,
    pub name: String,
    pub added_at: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    File,
    Link,
    Text,
}

impl ShelfItem {
    pub fn kind(&self) -> ShelfKind {
        if !self.text.is_empty() {
            ShelfKind::Text
        } else if link(&self.path).is_some() {
            ShelfKind::Link
        } else {
            ShelfKind::File
        }
    }
    /// A place of Windows that is not on a disk, such as an app or the Recycle Bin.
    pub fn of_windows(&self) -> bool {
        self.path.starts_with("::") || self.path.to_ascii_lowercase().starts_with("shell:")
    }
}

/// The address, when the text is nothing else.
pub fn link(t: &str) -> Option<&str> {
    let t = t.trim();
    let low = t.get(..t.len().min(8)).unwrap_or_default().to_ascii_lowercase();
    ((low.starts_with("https://") || low.starts_with("http://")) && t.len() > 10 && !t.contains(char::is_whitespace)).then_some(t)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub items: Vec<ShelfItem>,
    next_id: u64,
}

impl Shelf {
    /// Newest first. What is there already is not kept twice. Says how many are new.
    pub fn add_paths(&mut self, paths: &[String], now: i64) -> usize {
        let mut added = 0;
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(l) = link(trimmed) {
                added += self.add_link(l, "", now) as usize;
                continue;
            }
            let norm = trimmed.replace('/', "\\");
            let name = Path::new(&norm).file_name().and_then(|n| n.to_str()).filter(|s| !s.is_empty()).unwrap_or(&norm).to_string();
            added += self.add(ShelfItem { path: norm, name, added_at: now, ..Default::default() }) as usize;
        }
        added
    }
    /// `title`: what the page calls itself, if that is known.
    pub fn add_link(&mut self, url: &str, title: &str, now: i64) -> bool {
        let Some(url) = link(url) else { return false };
        let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or(url);
        let host = host.rsplit('@').next().unwrap_or(host).trim_start_matches("www.");
        let name = if title.trim().is_empty() { host } else { title.trim() };
        self.add(ShelfItem { path: url.into(), name: name.into(), added_at: now, ..Default::default() })
    }
    /// A text, or a link if it is nothing else.
    pub fn add_text(&mut self, text: &str, now: i64) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        if link(text).is_some() {
            return self.add_link(text, "", now);
        }
        // Somebody may have dropped a book.
        let text: String = text.chars().take(200_000).collect();
        let name = text.trim_start().chars().take(200).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        self.add(ShelfItem { name, text, added_at: now, ..Default::default() })
    }
    fn add(&mut self, i: ShelfItem) -> bool {
        let same = |o: &ShelfItem| if i.text.is_empty() { o.text.is_empty() && o.path.eq_ignore_ascii_case(&i.path) } else { o.text == i.text };
        // What is there may exist nowhere else, so nothing makes way.
        if self.full() || self.items.iter().any(same) {
            return false;
        }
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.items.insert(0, ShelfItem { id: self.next_id, ..i });
        true
    }
    pub fn full(&self) -> bool {
        self.items.len() >= MAX_SHELF_ITEMS
    }

    /// Says what was there.
    pub fn remove(&mut self, id: u64) -> Option<ShelfItem> {
        let at = self.items.iter().position(|i| i.id == id)?;
        Some(self.items.remove(at))
    }
    pub fn clear(&mut self) -> Vec<ShelfItem> {
        std::mem::take(&mut self.items)
    }

    /// The files and folders, to take them all at once.
    pub fn paths(&self) -> Vec<String> {
        self.items.iter().filter(|i| i.kind() == ShelfKind::File).map(|i| i.path.clone()).collect()
    }
}

/// A file name that another program gave, as a name Windows takes and that stays in the folder it is put in.
pub fn safe_name(raw: &str) -> Option<String> {
    const LONG: usize = 150;
    let clean: String = raw.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    if clean.is_empty() {
        return None;
    }
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.chars().count() <= 12 => (s, Some(e)),
        _ => (clean, None),
    };
    let mut stem: String = stem.chars().take(LONG).collect();
    // These names mean devices, whatever comes after the dot.
    let first = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p: &str| first.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    if matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT") {
        stem.insert(0, '_');
    }
    Some(ext.map_or_else(|| stem.trim_end_matches(['.', ' ']).to_string(), |e| format!("{stem}.{e}")))
}
/// The same for a name with folders in it. `None` for one that would lead out of them.
pub fn safe_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in raw.split(['\\', '/']).filter(|p| !p.is_empty() && *p != ".") {
        if part.trim() == ".." {
            return None;
        }
        out.push(safe_name(part)?);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Remaining fraction (`1.0` -> `0.0`) for timed Keep Awake or Shutdown border progress ring.
pub fn timer_ring_fraction(remaining_secs: f32, total_secs: u64) -> f32 {
    if total_secs == 0 {
        return 0.0;
    }
    (remaining_secs / total_secs as f32).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_deduplicates_orders_newest_first_and_removes() {
        let mut s = Shelf::default();
        assert_eq!(s.add_paths(&[r"C:\Docs\a.pdf".into(), r"C:\Docs\b.png".into(), r"c:\docs\a.pdf".into()], 100), 2);
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items[0].name, "b.png");
        assert_eq!(s.items[1].name, "a.pdf");
        let id = s.items[0].id;
        assert_eq!(s.remove(id).unwrap().name, "b.png");
        assert!(s.remove(id).is_none());
        assert_eq!(s.paths(), vec![r"C:\Docs\a.pdf"]);
        assert_eq!(s.clear().len(), 1);
        assert!(s.items.is_empty());
        assert!((timer_ring_fraction(450.0, 900) - 0.5).abs() < 0.001);
        assert_eq!(timer_ring_fraction(10.0, 0), 0.0);
    }
    #[test]
    fn links_and_texts_are_kept_as_what_they_are() {
        let mut s = Shelf::default();
        assert!(s.add_link("https://www.example.com/a/b?c=1", "", 1) && s.add_link("https://example.org/x", " A page ", 1));
        assert!(!s.add_link("javascript:alert(1)", "", 1) && !s.add_text("  \n", 1));
        assert!(s.add_text("  two\n words ", 1) && !s.add_text("  two\n words ", 2));
        assert!(!s.add_text("https://example.org/x", 2), "the same as the link");
        assert_eq!(s.add_paths(&["https://example.net/file.zip".into(), r"::{645FF040-5081-101B-9F08-00AA002F954E}".into()], 3), 2);
        let all: Vec<_> = s.items.iter().map(|i| (i.kind(), i.name.as_str())).collect();
        assert_eq!(
            all,
            [
                (ShelfKind::File, "::{645FF040-5081-101B-9F08-00AA002F954E}"),
                (ShelfKind::Link, "example.net"),
                (ShelfKind::Text, "two words"),
                (ShelfKind::Link, "A page"),
                (ShelfKind::Link, "example.com")
            ]
        );
        assert!(s.items[0].of_windows() && !s.items[1].of_windows());
        assert_eq!(s.paths().len(), 1);
    }
    #[test]
    fn a_shelf_of_an_older_version_is_read() {
        let s: Shelf = serde_json::from_str(r#"{"items":[{"id":3,"path":"C:\\a.txt","name":"a.txt","added_at":5}],"next_id":3}"#).unwrap();
        assert_eq!((s.items[0].kind(), s.items[0].name.as_str()), (ShelfKind::File, "a.txt"));
    }
    #[test]
    fn many_items_stay() {
        let mut s = Shelf::default();
        let all: Vec<String> = (0..300).map(|i| format!(r"C:\{i}.txt")).collect();
        assert_eq!((s.add_paths(&all, 1), s.items.len()), (300, 300));
    }
    #[test]
    fn names_of_others_stay_in_their_folder() {
        for bad in ["..", r"..\..\evil.exe", r"a\..\..\b", "", r"\\", "...", "a/../b"] {
            assert_eq!(safe_path(bad), None, "{bad}");
        }
        for (raw, name) in [
            (r"C:\Windows\x.dll", r"C_\Windows\x.dll"),
            (r"\\server\share\x", r"server\share\x"),
            ("photo.jpg", "photo.jpg"),
            (r"Trip\day 1\a?.jpg", r"Trip\day 1\a_.jpg"),
            ("x.exe:stream", "x.exe_stream"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("com10.txt", "com10.txt"),
            ("name. . ", "name"),
            (".gitignore", ".gitignore"),
            ("a\u{0}b.txt", "a_b.txt"),
        ] {
            assert_eq!(safe_path(raw), Some(PathBuf::from(name)), "{raw}");
        }
        let long = safe_name(&format!("{}.jpeg", "é".repeat(400))).unwrap();
        assert!(long.chars().count() == 155 && long.ends_with(".jpeg"));
    }
}
