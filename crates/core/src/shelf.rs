//! BoringNotch-style persistent File Shelf (`shelf.json`): drop files/folders here to hold them
//! temporarily across apps, drag them straight out into browsers/Discord/Explorer, or beam them via SmooveDrop.
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_SHELF_ITEMS: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfItem {
    pub id: u64,
    pub path: String,
    pub name: String,
    pub added_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub items: Vec<ShelfItem>,
    next_id: u64,
}

impl Shelf {
    pub fn add_paths(&mut self, paths: &[String], now: i64) -> usize {
        let mut added = 0usize;
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let norm = trimmed.replace('/', "\\");
            if self.items.iter().any(|i| i.path.eq_ignore_ascii_case(&norm)) {
                continue;
            }
            self.next_id = self.next_id.saturating_add(1).max(1);
            let name = Path::new(&norm).file_name().and_then(|n| n.to_str()).filter(|s| !s.is_empty()).unwrap_or(&norm).to_string();
            self.items.insert(0, ShelfItem { id: self.next_id, path: norm, name, added_at: now });
            added += 1;
        }
        self.items.truncate(MAX_SHELF_ITEMS);
        added
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn paths(&self) -> Vec<String> {
        self.items.iter().map(|i| i.path.clone()).collect()
    }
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
        assert!(s.remove(id));
        assert_eq!(s.items.len(), 1);
        assert_eq!(s.paths(), vec![r"C:\Docs\a.pdf"]);
        s.clear();
        assert!(s.items.is_empty());
        assert!((timer_ring_fraction(450.0, 900) - 0.5).abs() < 0.001);
        assert_eq!(timer_ring_fraction(10.0, 0), 0.0);
    }
}
