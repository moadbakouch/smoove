//! Setting the taskbar of Windows to match, and knowing how to put it back: what is written, and what was there before.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Values under `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced`, as *Settings → Personalisation → Taskbar* writes them.
pub const WISHES: [(&str, u32); 6] = [
    // In the middle.
    ("TaskbarAl", 1),
    // Neither badges nor flashing.
    ("TaskbarBadges", 0),
    ("TaskbarFlashing", 0),
    // On one screen only.
    ("MMTaskbarEnabled", 0),
    // No button for sharing a window.
    ("TaskbarSn", 0),
    // The far corner shows the desktop.
    ("TaskbarSd", 1),
];
/// The bit of the taskbar's state that says it hides itself.
pub const HIDES: u32 = 1;

/// What one value was before, and what it became.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Was {
    /// `None`: it was not set.
    pub was: Option<u32>,
    pub now: u32,
}

/// The file `windows.json`. While it is there, Windows is set to match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    /// Whether the values have been written. If not, something came in between.
    pub done: bool,
    /// The state of the taskbar, as Windows gives it.
    pub taskbar: Option<u32>,
    pub values: BTreeMap<String, Was>,
}
impl Before {
    pub fn read(text: &str) -> Option<Before> {
        serde_json::from_str(text).ok()
    }
    /// What has to change, given how things are. What is right already is left alone, and then is not ours to put back either.
    pub fn plan(now: impl Fn(&str) -> Option<u32>, taskbar: Option<u32>) -> Before {
        let values = WISHES.iter().map(|(k, v)| (k.to_string(), Was { was: now(k), now: *v })).filter(|(_, w)| w.was != Some(w.now)).collect();
        Before { done: false, taskbar, values }
    }
    /// The values to put back; `None` means to delete one. What somebody has changed in Windows since stays as they want it.
    pub fn undo(&self, now: impl Fn(&str) -> Option<u32>) -> Vec<(String, Option<u32>)> {
        self.values.iter().filter(|(k, w)| now(k) == Some(w.now)).map(|(k, w)| (k.clone(), w.was)).collect()
    }
    /// The state the taskbar goes back to, if it still hides itself because of us.
    pub fn undo_taskbar(&self, now: u32) -> Option<u32> {
        self.taskbar.filter(|was| now & HIDES != 0 && was & HIDES == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type Reg = BTreeMap<String, u32>;
    fn write(r: &mut Reg, b: &Before) {
        r.extend(b.values.iter().map(|(k, w)| (k.clone(), w.now)));
    }
    fn undo(r: &mut Reg, b: &Before) {
        for (k, v) in b.undo(|k| r.get(k).copied()) {
            match v {
                Some(v) => drop(r.insert(k, v)),
                None => drop(r.remove(&k)),
            }
        }
    }
    fn reg(v: &[(&str, u32)]) -> Reg {
        v.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn everything_goes_back_as_it_was() {
        for before in [
            reg(&[]),
            reg(&[("TaskbarAl", 0), ("TaskbarBadges", 1), ("Other", 7)]),
            reg(&[("TaskbarSd", 0), ("MMTaskbarEnabled", 1), ("TaskbarSn", 0)]),
            WISHES.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        ] {
            let mut r = before.clone();
            let b = Before::plan(|k| r.get(k).copied(), Some(0));
            write(&mut r, &b);
            assert!(WISHES.iter().all(|(k, v)| r.get(*k) == Some(v)));
            // Through the file and back.
            let b: Before = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
            undo(&mut r, &b);
            assert_eq!(r, before);
        }
    }
    #[test]
    fn what_is_right_already_is_left_alone() {
        let r: Reg = WISHES.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        assert!(Before::plan(|k| r.get(k).copied(), None).values.is_empty());
        let b = Before::plan(|k| r.get(k).copied().filter(|_| k != "TaskbarSd"), None);
        assert_eq!(b.values, BTreeMap::from([("TaskbarSd".to_string(), Was { was: None, now: 1 })]));
    }
    #[test]
    fn what_was_changed_since_stays() {
        let mut r = reg(&[("TaskbarAl", 0)]);
        let b = Before::plan(|k| r.get(k).copied(), None);
        write(&mut r, &b);
        r.insert("TaskbarBadges".into(), 1);
        r.remove("TaskbarSd");
        undo(&mut r, &b);
        assert_eq!(r, reg(&[("TaskbarAl", 0), ("TaskbarBadges", 1)]));
    }
    #[test]
    fn the_taskbar_shows_itself_again_only_if_it_did_before() {
        let b = |taskbar| Before { taskbar, ..Default::default() };
        assert_eq!((b(Some(0)).undo_taskbar(1), b(Some(2)).undo_taskbar(3)), (Some(0), Some(2)));
        assert_eq!(b(Some(1)).undo_taskbar(1), None, "it hid itself anyway");
        assert_eq!(b(Some(0)).undo_taskbar(0), None, "somebody has changed it since");
        assert_eq!(b(None).undo_taskbar(1), None);
    }
    #[test]
    fn a_file_with_less_in_it_can_be_read() {
        assert_eq!(serde_json::from_str::<Before>("{}").unwrap(), Before::default());
        assert!(serde_json::from_str::<Before>("[1").is_err());
    }
}
